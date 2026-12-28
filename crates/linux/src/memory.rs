//! `mmap` e o que vem com ele, `memfd_create` e a pasta `/dev/shm`.
//!
//! Um arquivo mapeado é o próprio arquivo: com `MAP_SHARED`, todos os que o mapeiam e os que
//! o leem veem as mesmas mudanças; com `MAP_PRIVATE`, cada página é copiada no primeiro uso.
//! `/dev/shm` só existe na memória, uma para cada sandbox, e some com o último programa dela.

use crate::files::Table;
use crate::syscall::{Errno, LinuxProcess, Res, page_len, prot};
use Errno::*;
use abi::io::{Kind, Locked, Open, Position};
use abi::section::{Section, View};
use abi::{Mapping, MemError, Memory, Prot, Services, SyscallRegs};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use base::layout::{PAGE, USER_TOP};

const SHM: &str = "/dev/shm";
/// Nomes em `/dev/shm`, por sandbox.
static NAMES: Locked<BTreeMap<(u32, String), Arc<Section>>> = Locked::new(BTreeMap::new());

/// O que um caminho é em `/dev/shm`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shm {
    Folder,
    File(String),
}

pub fn shm(path: &str) -> Option<Shm> {
    match path.strip_prefix(SHM)? {
        "" => Some(Shm::Folder),
        rest => rest.strip_prefix('/').map(|name| Shm::File(name.into())),
    }
}

fn key(name: &str, sys: &dyn Services) -> (u32, String) {
    (sys.life().sandbox, name.into())
}

pub fn find(name: &str, sys: &dyn Services) -> Result<Arc<Section>, Errno> {
    NAMES.with(|n| n.get(&key(name, sys)).cloned()).ok_or(Noent)
}

/// Abre um nome, criando-o se for pedido.
pub fn open(name: &str, create: bool, exclusive: bool, sys: &dyn Services) -> Result<Arc<Section>, Errno> {
    match find(name, sys) {
        Ok(_) if create && exclusive => Err(Exist),
        Err(_) if create => {
            // Não há pastas dentro desta.
            if name.contains('/') {
                return Err(Noent);
            }
            if name.len() > 255 {
                return Err(Nametoolong);
            }
            let section = Section::memory(sys.backing(), 0);
            NAMES.with(|n| n.insert(key(name, sys), section.clone()));
            Ok(section)
        }
        r => r,
    }
}

pub fn unlink(name: &str, sys: &dyn Services) -> Res {
    let old = NAMES.with(|n| n.remove(&key(name, sys)));
    old.map(|_| 0).ok_or(Noent)
}

/// Dá outro nome. O antigo continua valendo se `keep`, e o que já houver com o novo é
/// substituído se `replace`.
pub fn rename(from: &str, to: &str, keep: bool, replace: bool, sys: &dyn Services) -> Res {
    let section = find(from, sys)?;
    if !replace && find(to, sys).is_ok() {
        return Err(Exist);
    }
    open(to, true, false, sys)?;
    if !keep {
        unlink(from, sys)?;
    }
    let old = NAMES.with(|n| n.insert(key(to, sys), section));
    drop(old);
    Ok(0)
}

/// Os programas da sandbox terminaram.
pub fn forget(sandbox: u32) {
    let gone = NAMES.with(|n| {
        let (gone, rest) = core::mem::take(n).into_iter().partition(|((s, _), _)| *s == sandbox);
        *n = rest;
        gone
    });
    drop::<BTreeMap<_, _>>(gone);
}

/// Escolhe onde pôr `len` bytes, como `mmap` pede, e deixa o lugar livre.
fn place(r: &SyscallRegs, len: u64, mem: &mut dyn Memory) -> Res {
    const FIXED: u64 = 0x10;
    const FIXED_NOREPLACE: u64 = 0x10_0000;
    let (addr, flags) = (r.rdi, r.r10);
    if flags & (FIXED | FIXED_NOREPLACE) == 0 {
        return Ok(mem.reserve(len)?);
    }
    if !addr.is_multiple_of(PAGE) {
        return Err(Inval);
    }
    if flags & FIXED_NOREPLACE == 0 {
        mem.unmap(addr, len).map_err(|_| Nomem)?;
    }
    Ok(addr)
}

/// O que mapear.
enum Source {
    /// Memória zerada só do processo.
    Own,
    Section(Mapping),
}

impl LinuxProcess {
    pub fn mmap(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const PRIVATE: u64 = 2;
        const ANONYMOUS: u64 = 0x20;
        if r.rsi == 0 {
            return Err(Inval);
        }
        let (len, prot) = (page_len(r.rsi)?, prot(r.rdx)?);
        if prot.write && prot.exec {
            return Err(Acces);
        }
        // Sem nenhum dos dois, o Linux recusa; aqui vale como privado.
        let private = r.r10 & 3 == PRIVATE || r.r10 & 3 == 0;
        let source = if r.r10 & ANONYMOUS != 0 {
            Self::zeroed(len, private, sys)
        } else {
            self.source(r, len, prot, private, sys)?
        };
        let mem = sys.memory();
        let at = place(r, len, mem)?;
        match source {
            Source::Own => mem.map(at, len, prot),
            Source::Section(m) => mem.show(at, len, prot, m),
        }
        .map_err(|e| if e == MemError::BadAddress { Nomem } else { e.into() })?;
        Ok(at)
    }

    fn zeroed(len: u64, private: bool, sys: &dyn Services) -> Source {
        if private {
            return Source::Own;
        }
        let view = View::new(&Section::memory(sys.backing(), len));
        Source::Section(Mapping { view, offset: 0, private, writable: true })
    }

    fn source(
        &mut self,
        r: &SyscallRegs,
        len: u64,
        prot: Prot,
        private: bool,
        sys: &mut dyn Services,
    ) -> Result<Source, Errno> {
        let o = self.files.open(r.r8)?;
        let offset = r.r9;
        if !offset.is_multiple_of(PAGE) || offset.checked_add(len).is_none_or(|e| e > i64::MAX as u64) {
            return Err(Inval);
        }
        let view = match &o.kind {
            Kind::Zero => return Ok(Self::zeroed(len, private, sys)),
            Kind::File(_) | Kind::Memory(_) if !o.read || !private && prot.write && !o.write => return Err(Acces),
            Kind::File(id) => Section::view_file(sys.backing(), *id)?,
            Kind::Memory(s) => View::new(s),
            _ => return Err(Nodev),
        };
        Ok(Source::Section(Mapping { view, offset, private, writable: o.write }))
    }

    /// `msync`: o que foi mudado em arquivos pela memória vai para eles.
    pub fn msync(&mut self, addr: u64, len: u64, flags: u64, sys: &mut dyn Services) -> Res {
        const ASYNC: u64 = 1;
        const INVALIDATE: u64 = 2;
        const SYNC: u64 = 4;
        if !addr.is_multiple_of(PAGE) || flags & !(ASYNC | INVALIDATE | SYNC) != 0 || flags & 5 == 5 {
            return Err(Inval);
        }
        let len = page_len(len)?;
        let end = addr.checked_add(len).filter(|&e| e <= USER_TOP).ok_or(Nomem)?;
        for at in (addr..end).step_by(PAGE as usize) {
            sys.memory().query(at).ok_or(Nomem)?;
        }
        sys.memory().flush(addr, len)?;
        if flags & SYNC != 0 {
            sys.files().sync()?;
        }
        Ok(0)
    }
}

/// `madvise`. Só MADV_DONTNEED muda algo: o conteúdo some, e a memória volta ao sistema.
pub fn advise(addr: u64, len: u64, advice: u64, mem: &mut dyn Memory) -> Res {
    const DONTNEED: u64 = 4;
    if !addr.is_multiple_of(PAGE) {
        return Err(Inval);
    }
    let len = page_len(len)?;
    let end = addr.checked_add(len).filter(|&e| e <= USER_TOP).ok_or(Nomem)?;
    if advice == DONTNEED && len > 0 {
        for at in (addr..end).step_by(PAGE as usize) {
            mem.query(at).ok_or(Nomem)?;
        }
        mem.discard(addr, len)?;
    }
    Ok(0)
}

impl Table {
    /// `memfd_create`: o nome só serviria para mostrar em `/proc`.
    pub fn memfd(&mut self, name: u64, flags: u64, sys: &mut dyn Services) -> Res {
        const CLOEXEC: u64 = 1;
        const SEALING: u64 = 2;
        const EXECUTION: u64 = 8 | 0x10;
        if flags & !(CLOEXEC | SEALING | EXECUTION) != 0 {
            return Err(Inval); // páginas enormes
        }
        crate::files::read_path(sys.memory(), name)?;
        let kind = Kind::Memory(Section::memory(sys.backing(), 0));
        self.add(Open::new(kind, true, true, Position::default()), flags & CLOEXEC != 0)
    }
}
