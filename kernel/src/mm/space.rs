//! Espaço de endereços de um processo.

use super::{Window, alloc_frame, free_frame, kernel_root, phys_to_virt, stats};
use crate::arch::{cores, cpu};
use abi::{MemError, Memory, Prot};
use base::layout::{PAGE, USER_MIN, USER_TOP};
use base::paging::{Mapper, NO_EXEC, Phys, USER, WRITE};

/// Onde começa a busca por espaço livre, para baixo.
const MMAP_TOP: u64 = 0x7f00_0000_0000;
/// Quadros que um programa nunca pode tomar, para o kernel seguir funcionando.
const RESERVED_FRAMES: u64 = 1024;

pub struct AddressSpace {
    /// Dono de toda a metade baixa; a alta é compartilhada com o kernel.
    tables: Mapper<Window>,
    next_map: u64,
}

pub enum PageFault {
    Denied,
    NoMemory,
}

fn flags(p: Prot) -> Result<u64, MemError> {
    if p.write && p.exec {
        return Err(MemError::WritableCode);
    }
    // Sem USER, a página existe mas é inacessível ao programa.
    let user = if p.read || p.write || p.exec { USER } else { 0 };
    Ok(user | if p.write { WRITE } else { 0 } | if p.exec { 0 } else { NO_EXEC })
}

fn check(addr: u64, len: u64) -> Result<u64, MemError> {
    let end = addr.checked_add(len).ok_or(MemError::BadAddress)?;
    let ok = addr >= USER_MIN && end <= USER_TOP && (addr | len).is_multiple_of(PAGE);
    if ok { Ok(end) } else { Err(MemError::BadAddress) }
}

/// Copia da memória de um programa. As threads dele podem estar mexendo nela em outros
/// núcleos, e por isso um número alinhado é lido de uma vez só, como elas esperam de
/// contadores e travas. O lado do kernel pode não ser alinhado.
///
/// # Safety
/// Os dois trechos devem ser válidos e distintos.
unsafe fn take(user: *const u8, to: *mut u8, n: usize) {
    // SAFETY: garantido por quem chama.
    unsafe {
        match n {
            4 if user.cast::<u32>().is_aligned() => {
                to.cast::<u32>().write_unaligned(user.cast::<u32>().read_volatile());
            }
            2 if user.cast::<u16>().is_aligned() => {
                to.cast::<u16>().write_unaligned(user.cast::<u16>().read_volatile());
            }
            8 if user.cast::<u64>().is_aligned() => {
                to.cast::<u64>().write_unaligned(user.cast::<u64>().read_volatile());
            }
            _ => to.copy_from_nonoverlapping(user, n),
        }
    }
}

/// O contrário de `take`.
///
/// # Safety
/// Ver `take`.
unsafe fn put(from: *const u8, user: *mut u8, n: usize) {
    // SAFETY: garantido por quem chama.
    unsafe {
        match n {
            4 if user.cast::<u32>().is_aligned() => {
                user.cast::<u32>().write_volatile(from.cast::<u32>().read_unaligned());
            }
            2 if user.cast::<u16>().is_aligned() => {
                user.cast::<u16>().write_volatile(from.cast::<u16>().read_unaligned());
            }
            8 if user.cast::<u64>().is_aligned() => {
                user.cast::<u64>().write_volatile(from.cast::<u64>().read_unaligned());
            }
            _ => user.copy_from_nonoverlapping(from, n),
        }
    }
}

impl AddressSpace {
    pub fn new() -> Option<Self> {
        let root = alloc_frame()?;
        let window = Window;
        // SAFETY: `root` é novo e só nosso; a tabela do kernel é apenas lida, e suas
        // entradas de nível 4 não mudam depois de `mm::init`.
        let tables = unsafe {
            let kernel = &*window.table(kernel_root());
            (&mut *window.table(root))[256..].copy_from_slice(&kernel[256..]);
            Mapper::new(root, window)
        };
        let mut shift = [0; 4];
        cpu::random(&mut shift);
        Some(Self { tables, next_map: MMAP_TOP - u64::from(u32::from_le_bytes(shift) >> 8) * PAGE })
    }

    pub fn root(&self) -> u64 {
        self.tables.root
    }

    /// Cópia independente. As páginas prometidas e ainda não usadas continuam assim.
    pub fn duplicate(&mut self) -> Option<Self> {
        let mut new = Self::new()?;
        new.next_map = self.next_map;
        let mut at = 0;
        while let Some(v) = self.tables.next_mapped(at, USER_TOP) {
            let (from, bits) = match self.tables.lazy(v) {
                Some(bits) => (None, bits),
                None => self.tables.lookup(v).map(|(phys, bits)| (Some(phys), bits))?,
            };
            new.tables.map_lazy(v, bits & (USER | WRITE | NO_EXEC)).ok()?;
            if let Some(from) = from {
                new.fill(v)?;
                let (to, _) = new.tables.lookup(v)?;
                // SAFETY: dois quadros inteiros e distintos; o segundo é só deste espaço.
                unsafe { phys_to_virt(to).copy_from_nonoverlapping(phys_to_virt(from), PAGE as usize) };
            }
            at = v + PAGE;
        }
        Some(new)
    }

    fn release(&mut self, addr: u64, end: u64) {
        let (mut at, mut more) = (addr, true);
        while more {
            // Sem tradução antiga em cache, em nenhum núcleo, antes de o quadro mudar de
            // dono. Avisar os outros é demorado, e por isso vai de muitos em muitos.
            let (mut frames, mut n) = ([0; 64], 0);
            more = false;
            while let Some(v) = self.tables.next_mapped(at, end) {
                if let Some(f) = self.tables.unmap(v) {
                    cpu::flush_page(v);
                    frames[n] = f;
                    n += 1;
                }
                at = v + PAGE;
                if n == frames.len() {
                    more = true;
                    break;
                }
            }
            if n > 0 {
                cores::flush_others(self.root());
            }
            frames[..n].iter().for_each(|&f| free_frame(f));
        }
    }

    /// Entrega o quadro de uma página prometida. `None` se ela não existe, já tem quadro
    /// ou falta memória.
    fn fill(&mut self, v: u64) -> Option<()> {
        self.tables.lazy(v)?;
        if (stats().free_frames as u64) < RESERVED_FRAMES {
            return None;
        }
        self.tables.fill(v, alloc_frame()?);
        Some(())
    }

    /// Falha de página do programa em `addr`: `Ok` se ele pode tentar de novo.
    pub fn page_in(&mut self, addr: u64, write: bool, exec: bool) -> Result<(), PageFault> {
        let page = addr & !(PAGE - 1);
        if page >= USER_TOP {
            return Err(PageFault::Denied);
        }
        let lazy = self.tables.lazy(page);
        // Outra thread pode ter chegado antes.
        let bits = lazy.or_else(|| self.tables.lookup(page).map(|l| l.1)).ok_or(PageFault::Denied)?;
        if bits & USER == 0 || write && bits & WRITE == 0 || exec && bits & NO_EXEC != 0 {
            return Err(PageFault::Denied);
        }
        if lazy.is_some() { self.fill(page).ok_or(PageFault::NoMemory) } else { Ok(()) }
    }

    /// Percorre `addr..addr+len` em trechos dentro de uma página, entregando o
    /// ponteiro do kernel para cada um. O acesso passa pela janela de RAM, nunca
    /// pelo endereço do programa, e só depois de conferir as permissões dele.
    fn access(
        &mut self,
        addr: u64,
        len: usize,
        need: u64,
        mut f: impl FnMut(*mut u8, usize, usize),
    ) -> Result<(), MemError> {
        let mut done = 0;
        while done < len {
            let v = addr.checked_add(done as u64).filter(|&v| v < USER_TOP).ok_or(MemError::BadAddress)?;
            if self.tables.lazy(v & !(PAGE - 1)).is_some() {
                self.fill(v & !(PAGE - 1)).ok_or(MemError::OutOfMemory)?;
            }
            let (phys, bits) = self.tables.lookup(v).ok_or(MemError::BadAddress)?;
            if bits & need != need {
                return Err(MemError::BadAddress);
            }
            let n = (len - done).min((PAGE - v % PAGE) as usize);
            f(phys_to_virt(phys), done, n);
            done += n;
        }
        Ok(())
    }
}

impl Memory for AddressSpace {
    fn map(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let flags = flags(prot)?;
        let end = check(addr, len)?;
        if len / PAGE + RESERVED_FRAMES > stats().free_frames as u64 {
            return Err(MemError::OutOfMemory);
        }
        if self.tables.next_mapped(addr, end).is_some() {
            return Err(MemError::Overlap);
        }
        // Só promete: cada quadro é entregue no primeiro uso. Pilhas de thread pedem
        // megabytes e usam poucas páginas.
        for v in (addr..end).step_by(PAGE as usize) {
            if self.tables.map_lazy(v, flags).is_err() {
                self.release(addr, v);
                return Err(MemError::OutOfMemory);
            }
        }
        Ok(())
    }

    fn reserve(&mut self, len: u64) -> Result<u64, MemError> {
        // Só desce, deixando uma página de guarda entre os blocos. São 47 bits de
        // endereços: um programa teria de pedir terabytes para esgotá-los.
        let len = base::layout::align_up(len.min(USER_TOP), PAGE);
        let at = self.next_map.checked_sub(len + PAGE).filter(|&a| a >= USER_MIN).ok_or(MemError::OutOfMemory)?;
        self.next_map = at;
        Ok(at)
    }

    fn is_free(&mut self, addr: u64, len: u64) -> bool {
        self.tables.next_mapped(addr, addr.saturating_add(len).min(USER_TOP)).is_none()
    }

    fn query(&mut self, addr: u64) -> Option<Prot> {
        let page = addr & !(PAGE - 1);
        if page >= USER_TOP {
            return None;
        }
        let bits = self.tables.lazy(page).or_else(|| self.tables.lookup(page).map(|l| l.1))?;
        let read = bits & USER != 0;
        Some(Prot { read, write: read && bits & WRITE != 0, exec: read && bits & NO_EXEC == 0 })
    }

    fn unmap(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        let end = check(addr, len)?;
        self.release(addr, end);
        Ok(())
    }

    fn protect(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let flags = flags(prot)?;
        let end = check(addr, len)?;
        let mut v = addr;
        while v < end {
            if self.tables.next_mapped(v, v + PAGE).is_none() {
                return Err(MemError::BadAddress);
            }
            v += PAGE;
        }
        for v in (addr..end).step_by(PAGE as usize) {
            self.tables.protect(v, flags);
            cpu::flush_page(v);
        }
        cores::flush_others(self.root());
        Ok(())
    }

    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        let out = buf.as_mut_ptr();
        // SAFETY: `access` entrega trechos válidos da janela de RAM, e `done + n`
        // nunca passa do tamanho de `buf`.
        self.access(addr, buf.len(), USER, |p, done, n| unsafe { take(p, out.add(done), n) })
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        let src = data.as_ptr();
        // SAFETY: idem, com `data`.
        self.access(addr, data.len(), USER | WRITE, |p, done, n| unsafe {
            put(src.add(done), p, n)
        })
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        assert!(!cores::uses(self.root()), "espaço de endereços ainda em uso");
        self.tables.clear_low_half(&mut free_frame);
        free_frame(self.root());
    }
}
