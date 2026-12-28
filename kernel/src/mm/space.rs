//! Espaço de endereços de um processo.

use super::{Window, alloc_frame, free_frame, kernel_root, phys_to_virt, stats};
use crate::arch::{cores, cpu};
use crate::gpu::{self, Blob, Client, Error};
use abi::{MemError, Memory, Prot, Shared, VideoError};
use alloc::vec::Vec;
use base::layout::{PAGE, USER_MIN, USER_TOP};
use base::paging::{FOREIGN, Mapper, NO_EXEC, Phys, USER, WRITE};

/// Onde começa a busca por espaço livre, para baixo.
const MMAP_TOP: u64 = 0x7f00_0000_0000;
/// Quadros que um programa nunca pode tomar, para o kernel seguir funcionando.
const RESERVED_FRAMES: u64 = 1024;

pub struct AddressSpace {
    /// Dono de toda a metade baixa; a alta é compartilhada com o kernel.
    tables: Mapper<Window>,
    next_map: u64,
    /// Contexto da placa de vídeo e onde está cada área dele. Fica aqui, e depois de
    /// `tables`, para que as áreas só voltem à placa quando nenhuma página as alcançar.
    video: Option<Client>,
    shared: Vec<(u64, Blob)>,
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

pub fn refusal(e: Error) -> VideoError {
    match e {
        Error::Unsupported => VideoError::Unsupported,
        Error::Limit => VideoError::Limit,
        Error::NoMemory => VideoError::NoMemory,
        Error::Lost | Error::Timeout => VideoError::Lost,
        Error::Refused(_) | Error::Malformed | Error::Vulkan(_) => VideoError::Refused,
    }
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
        Some(Self {
            tables,
            next_map: MMAP_TOP - u64::from(u32::from_le_bytes(shift) >> 8) * PAGE,
            video: None,
            shared: Vec::new(),
        })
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
            at = v + PAGE;
            if self.tables.lookup(v).is_some_and(|(_, bits)| bits & FOREIGN != 0) {
                continue; // a placa é só de quem a abriu
            }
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
        }
        Some(new)
    }

    pub fn open_video(&mut self) -> Result<(), VideoError> {
        if self.video.is_some() {
            return Err(VideoError::Invalid);
        }
        self.video = Some(Client::open().map_err(refusal)?);
        Ok(())
    }

    pub fn video(&mut self) -> Result<&mut Client, VideoError> {
        self.video.as_mut().ok_or(VideoError::Invalid)
    }

    pub fn close_video(&mut self) -> Result<(), VideoError> {
        self.video()?;
        for (addr, blob) in core::mem::take(&mut self.shared) {
            self.release(addr, addr + blob.len);
        }
        self.video = None;
        Ok(())
    }

    /// Mapeia no programa uma área da placa, que nunca aceita execução.
    pub fn share_video(&mut self, memory: u64, size: u64) -> Result<Shared, VideoError> {
        let blob = self.video()?.share(memory, size).map_err(refusal)?;
        let mapped = self.reserve(blob.len).ok().filter(|&at| {
            let flags = USER | WRITE | NO_EXEC | FOREIGN;
            self.shared.try_reserve(1).is_ok() && self.tables.map(at, blob.phys(), blob.len, flags, false).is_ok() || {
                self.release(at, at + blob.len);
                false
            }
        });
        let Some(addr) = mapped else {
            self.video()?.unshare(blob);
            return Err(VideoError::NoMemory);
        };
        self.shared.push((addr, blob));
        Ok(Shared { addr, resource: blob.resource })
    }

    pub fn unshare_video(&mut self, addr: u64) -> Result<(), VideoError> {
        let i = self.shared.iter().position(|s| s.0 == addr).ok_or(VideoError::Invalid)?;
        let (_, blob) = self.shared.swap_remove(i);
        self.release(addr, addr + blob.len);
        self.video()?.unshare(blob);
        Ok(())
    }

    fn release(&mut self, addr: u64, end: u64) {
        let (mut at, mut more) = (addr, true);
        while more {
            // Sem tradução antiga em cache, em nenhum núcleo, antes de o quadro mudar de
            // dono. Avisar os outros é demorado, e por isso vai de muitos em muitos. As áreas
            // da placa não têm quadro a devolver, mas também mudam de dono.
            let (mut frames, mut n) = ([None; 64], 0);
            more = false;
            while let Some(v) = self.tables.next_mapped(at, end) {
                let promised = self.tables.lazy(v).is_some();
                let frame = self.tables.unmap(v);
                at = v + PAGE;
                if promised {
                    continue;
                }
                cpu::flush_page(v);
                frames[n] = frame;
                n += 1;
                if n == frames.len() {
                    more = true;
                    break;
                }
            }
            if n > 0 {
                cores::flush_others(self.root());
            }
            frames[..n].iter().flatten().for_each(|&f| free_frame(f));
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
            f(if bits & FOREIGN != 0 { gpu::window_ptr(phys) } else { phys_to_virt(phys) }, done, n);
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
            // O hospedeiro também escreve nas áreas da placa.
            if prot.exec && self.tables.lookup(v).is_some_and(|(_, bits)| bits & FOREIGN != 0) {
                return Err(MemError::WritableCode);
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
        self.access(addr, data.len(), USER | WRITE, |p, done, n| unsafe { put(src.add(done), p, n) })
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        assert!(!cores::uses(self.root()), "espaço de endereços ainda em uso");
        self.tables.clear_low_half(&mut free_frame);
        free_frame(self.root());
    }
}
