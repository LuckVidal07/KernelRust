//! Seções: memória com nome ou handle que vários processos mostram, e arquivos mapeados
//! (`NtCreateSection` e `NtMapViewOfSection`).

use crate::files::status_of;
use crate::syscall::{Args, NtProcess, Res, code, protection, read_u64};
use crate::world::Object;
use abi::io::Kind;
use abi::section::{Section, View};
use abi::{Mapping, Services};
use base::layout::{PAGE, USER_TOP, align_up};
use ntabi::{CURRENT_PROCESS, mem, status};

/// O que uma seção deixa fazer com as vistas dela.
#[derive(Clone, Copy)]
pub struct Rights {
    write: bool,
    execute: bool,
}

impl NtProcess {
    /// Vista que contém `addr`.
    pub fn section_view(&self, addr: u64) -> Option<(u64, u64)> {
        self.views.range(..=addr).next_back().map(|(&b, &l)| (b, l)).filter(|&(b, l)| addr < b + l)
    }

    /// `NtCreateSection(saída, acesso, atributos, tamanho, proteção, opções, arquivo)`.
    pub fn create_section(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        // SEC_IMAGE e SEC_LARGE_PAGES. As demais opções não mudam nada: SEC_RESERVE também
        // entrega a memória no primeiro uso, sem esperar que alguém a comprometa.
        const UNSUPPORTED: u32 = 0x100_0000 | 0x8000_0000;
        let (protect, options, file) = (a.stack(0, sys)? as u32, a.stack(1, sys)? as u32, a.stack(2, sys)?);
        let wanted = if a.0.r9 == 0 { 0 } else { read_u64(sys.memory(), a.0.r9)? };
        if options & UNSUPPORTED != 0 {
            return Err(status::NOT_SUPPORTED);
        }
        if wanted > i64::MAX as u64 {
            return Err(status::INVALID_PARAMETER);
        }
        let rights = Rights {
            write: matches!(protect, mem::READWRITE | mem::EXECUTE_READWRITE),
            execute: protection(protect)?.exec,
        };
        if protect == mem::NOACCESS {
            return Err(status::INVALID_PARAMETER);
        }
        let (view, size) = if file == 0 {
            if wanted == 0 || wanted > USER_TOP {
                return Err(status::INVALID_PARAMETER);
            }
            let size = align_up(wanted, PAGE);
            (View::new(&Section::memory(sys.backing(), size)), size)
        } else {
            let open = self.file(file)?;
            let Kind::File(id) = open.kind else { return Err(status::INVALID_FILE_FOR_SECTION) };
            if !open.read || rights.write && !open.write {
                return Err(status::ACCESS_DENIED);
            }
            let now = sys.files().info(id).map_err(status_of)?.size;
            let size = if wanted == 0 { now } else { wanted };
            if size == 0 {
                return Err(status::MAPPED_FILE_SIZE_ZERO);
            }
            if size > now {
                if !rights.write {
                    return Err(status::SECTION_TOO_BIG);
                }
                // O arquivo cresce até o tamanho da seção.
                sys.files().set_len(id, size).map_err(status_of)?;
            }
            (Section::view_file(sys.backing(), id).map_err(status_of)?, size)
        };
        self.publish(a.0.r10, a.0.r8, Object::Section { view, size, rights }, sys)
    }

    /// `NtMapViewOfSection(seção, processo, base, zeros, compromisso, posição, tamanho, herança,
    /// opções, proteção)`.
    pub fn map_view(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        if a.0.rdx != CURRENT_PROCESS {
            return Err(status::INVALID_HANDLE);
        }
        let (offset_at, len_at, protect) = (a.stack(1, sys)?, a.stack(2, sys)?, a.stack(5, sys)? as u32);
        let id = self.object(a.0.r10, sys)?;
        let (view, size, rights) = self.world.with(|w| match w.get(id)? {
            Object::Section { view, size, rights } => Ok((view.clone(), *size, *rights)),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })?;
        let m = sys.memory();
        let want = read_u64(m, a.0.r8)?;
        let offset = if offset_at == 0 { 0 } else { read_u64(m, offset_at)? };
        let len = read_u64(m, len_at)?;
        let prot = protection(protect)?;
        let private = matches!(protect, mem::WRITECOPY | mem::EXECUTE_WRITECOPY);
        if prot.exec && !rights.execute || prot.write && !private && !rights.write {
            return Err(status::ACCESS_DENIED);
        }
        if !offset.is_multiple_of(mem::GRANULARITY) || !want.is_multiple_of(mem::GRANULARITY) {
            return Err(status::MAPPED_ALIGNMENT);
        }
        let left = size.saturating_sub(offset);
        let len = if len == 0 { left } else { len };
        if len == 0 || len > left || len > USER_TOP {
            return Err(status::INVALID_VIEW_SIZE);
        }
        let len = align_up(len, PAGE);
        let base = self.choose(want, len, m)?;
        m.show(base, len, prot, Mapping { view, offset, private, writable: prot.write }).map_err(code)?;
        self.views.insert(base, len);
        m.write(a.0.r8, &base.to_le_bytes()).map_err(code)?;
        m.write(len_at, &len.to_le_bytes()).map_err(code)
    }

    /// `NtUnmapViewOfSection(processo, endereço)`.
    pub fn unmap_view(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        if a.0.r10 != CURRENT_PROCESS {
            return Err(status::INVALID_HANDLE);
        }
        let (base, len) = self.section_view(a.0.rdx).ok_or(status::NOT_MAPPED_VIEW)?;
        self.views.remove(&base);
        sys.memory().unmap(base, len).map_err(code)
    }

    /// `NtFlushVirtualMemory(processo, endereço, tamanho, bloco)`. Sem tamanho, até o fim da
    /// vista.
    pub fn flush_view(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        if a.0.r10 != CURRENT_PROCESS {
            return Err(status::INVALID_HANDLE);
        }
        let (addr, len) = (read_u64(sys.memory(), a.0.rdx)?, read_u64(sys.memory(), a.0.r8)?);
        let (base, size) = self.section_view(addr).ok_or(status::NOT_MAPPED_VIEW)?;
        let left = base + size - addr;
        let len = if len == 0 { left } else { len.min(left) };
        sys.memory().flush(addr, len).map_err(status_of)
    }
}
