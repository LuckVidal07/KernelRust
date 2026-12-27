//! Espaço de endereços de um processo.

use super::{Window, alloc_frame, free_frame, kernel_root, phys_to_virt, stats};
use crate::arch::cpu;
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

    fn release(&mut self, addr: u64, end: u64) {
        let mut at = addr;
        while let Some(v) = self.tables.next_mapped(at, end) {
            if let Some(f) = self.tables.unmap(v) {
                // Sem tradução antiga em cache antes de o quadro mudar de dono.
                cpu::flush_page(v);
                free_frame(f);
            }
            at = v + PAGE;
        }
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
        for v in (addr..end).step_by(PAGE as usize) {
            let mapped = alloc_frame().is_some_and(|f| {
                let ok = self.tables.map(v, f, PAGE, flags, false).is_ok();
                if !ok {
                    free_frame(f);
                }
                ok
            });
            if !mapped {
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
        let (_, bits) = self.tables.lookup(addr).filter(|_| addr < USER_TOP)?;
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
        Ok(())
    }

    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        let out = buf.as_mut_ptr();
        // SAFETY: `access` entrega trechos válidos da janela de RAM, e `done + n`
        // nunca passa do tamanho de `buf`.
        self.access(addr, buf.len(), USER, |p, done, n| unsafe { out.add(done).copy_from_nonoverlapping(p, n) })
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        let src = data.as_ptr();
        // SAFETY: idem, com `data`.
        self.access(addr, data.len(), USER | WRITE, |p, done, n| unsafe {
            p.copy_from_nonoverlapping(src.add(done), n)
        })
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        assert!(cpu::page_table_root() != self.root(), "espaço de endereços ainda em uso");
        self.tables.clear_low_half(&mut free_frame);
        free_frame(self.root());
    }
}
