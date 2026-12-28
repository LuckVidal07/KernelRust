//! Travas de arquivo: as de `fcntl`, que valem por processo ou por arquivo aberto, e as de
//! `flock`. São só um combinado entre os programas: ninguém é impedido de gravar.

use crate::files::{Table, number};
use crate::syscall::{Errno, Res};
use Errno::*;
use abi::Services;
use abi::io::{Kind, Locked, Open};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

#[derive(Clone)]
enum Owner {
    Process(u32),
    /// Some quando o último descritor é fechado, em qualquer processo.
    Open(Weak<Open>),
}

impl Owner {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Process(a), Self::Process(b)) => a == b,
            (Self::Open(a), Self::Open(b)) => a.ptr_eq(b),
            _ => false,
        }
    }
}

#[derive(Clone)]
struct Lock {
    /// Número do arquivo no disco.
    file: u64,
    /// De `flock`, que não enxerga as de `fcntl`.
    whole: bool,
    owner: Owner,
    write: bool,
    start: u64,
    /// Primeiro byte depois do trecho.
    end: u64,
}

static LOCKS: Locked<Vec<Lock>> = Locked::new(Vec::new());
/// Limite para todos os programas juntos.
const MOST: usize = 4096;

/// A primeira trava que impede `new`.
fn conflict(list: &[Lock], new: &Lock) -> Option<Lock> {
    let hits = |l: &&Lock| {
        l.file == new.file
            && l.whole == new.whole
            && !l.owner.is(&new.owner)
            && (l.write || new.write)
            && l.start < new.end
            && new.start < l.end
    };
    list.iter().find(hits).cloned()
}

/// Tira do dono o trecho de `area`, dividindo as travas que passam das pontas.
fn clear(list: &mut Vec<Lock>, area: &Lock) {
    let mut rest = Vec::new();
    list.retain(|l| {
        let mine = l.file == area.file && l.whole == area.whole && l.owner.is(&area.owner);
        if !mine || l.end <= area.start || area.end <= l.start {
            return true;
        }
        if l.start < area.start {
            rest.push(Lock { end: area.start, ..l.clone() });
        }
        if area.end < l.end {
            rest.push(Lock { start: area.end, ..l.clone() });
        }
        false
    });
    list.append(&mut rest);
}

fn update<R>(f: impl FnOnce(&mut Vec<Lock>) -> R) -> R {
    LOCKS.with(|list| {
        list.retain(|l| !matches!(&l.owner, Owner::Open(o) if o.strong_count() == 0));
        f(list)
    })
}

/// O processo fechou um descritor de `file`: as travas de `fcntl` dele se vão, mesmo que
/// tenha outro. As do arquivo aberto somem sozinhas. `true` se alguém pode estar esperando.
pub fn closed(pid: u32, file: u64) -> bool {
    LOCKS.with(|list| {
        let any = list.iter().any(|l| l.file == file);
        list.retain(|l| l.file != file || !l.owner.is(&Owner::Process(pid)));
        any
    })
}

pub fn any() -> bool {
    LOCKS.with(|list| !list.is_empty())
}

impl Table {
    /// `flock`.
    pub fn flock(&mut self, fd: u64, op: u64, sys: &mut dyn Services) -> Res {
        const NONBLOCKING: u64 = 4;
        let open = self.open(fd)?.clone();
        let file = number(&open, sys)?;
        let owner = Owner::Open(Arc::downgrade(&open));
        let lock = |write| Lock { file, whole: true, owner, write, start: 0, end: u64::MAX };
        let new = match op & !NONBLOCKING {
            1 => lock(false),
            2 => lock(true),
            8 => {
                update(|list| clear(list, &lock(true)));
                sys.notify();
                return Ok(0);
            }
            _ => return Err(Inval),
        };
        Self::take(new, op & NONBLOCKING == 0, sys)
    }

    /// F_GETLK, F_SETLK, F_SETLKW e as versões por arquivo aberto. Não há detecção de
    /// espera em círculo.
    pub fn lock(&mut self, fd: u64, op: u64, at: u64, sys: &mut dyn Services) -> Res {
        const UNLOCK: u16 = 2;
        let open = self.open(fd)?.clone();
        let mut b = [0; 32];
        sys.memory().read(at, &mut b)?;
        let word = |o: usize| i64::from_le_bytes(core::array::from_fn(|i| b[o + i]));
        let (kind, whence) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
        let size = match &open.kind {
            Kind::File(id) => sys.files().info(*id)?.size,
            Kind::Memory(s) => s.size(),
            _ => return Err(Inval),
        };
        let file = number(&open, sys)?;
        let base = match whence {
            0 => 0,
            1 => open.at.with(|p| p.offset),
            2 => size,
            _ => return Err(Inval),
        };
        let (from, len) = (i64::try_from(base).ok().and_then(|b| b.checked_add(word(8))).ok_or(Inval)?, word(16));
        // Zero vai até o fim, por maior que o arquivo fique; negativo, para trás.
        let (start, end) = match len {
            0 => (from, i64::MAX),
            1.. => (from, from.saturating_add(len)),
            _ => (from.checked_add(len).ok_or(Inval)?, from),
        };
        let start = u64::try_from(start).map_err(|_| Inval)?;
        let end = if len == 0 { u64::MAX } else { end as u64 };
        let by_open = op >= 36;
        let owner = if by_open { Owner::Open(Arc::downgrade(&open)) } else { Owner::Process(sys.pid()) };
        self.pid = sys.pid();
        let new = Lock { file, whole: false, owner, write: kind == 1, start, end };
        if kind > UNLOCK {
            return Err(Inval);
        }
        match op {
            5 | 36 => {
                let Some(l) = update(|list| conflict(list, &new)) else {
                    sys.memory().write(at, &UNLOCK.to_le_bytes())?;
                    return Ok(0);
                };
                b[..4].copy_from_slice(&[l.write.into(), 0, 0, 0]);
                b[8..16].copy_from_slice(&l.start.to_le_bytes());
                b[16..24].copy_from_slice(&if l.end == u64::MAX { 0 } else { l.end - l.start }.to_le_bytes());
                let pid = if let Owner::Process(p) = l.owner { p as i32 } else { -1 };
                b[24..28].copy_from_slice(&pid.to_le_bytes());
                sys.memory().write(at, &b)?;
                Ok(0)
            }
            _ if kind == UNLOCK => {
                update(|list| clear(list, &new));
                sys.notify();
                Ok(0)
            }
            _ if new.write && !open.write || !new.write && !open.read => Err(Badf),
            _ => Self::take(new, matches!(op, 7 | 38), sys),
        }
    }

    fn take(new: Lock, wait: bool, sys: &mut dyn Services) -> Res {
        update(|list| {
            if conflict(list, &new).is_some() {
                return Err(if wait { Blocked } else { Again });
            }
            clear(list, &new);
            if list.len() >= MOST {
                return Err(Nolck);
            }
            list.push(new);
            Ok(0)
        })?;
        // Trocar escrita por leitura libera quem só quer ler.
        sys.notify();
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(pid: u32, write: bool, start: u64, end: u64) -> Lock {
        Lock { file: 1, whole: false, owner: Owner::Process(pid), write, start, end }
    }

    #[test]
    fn ranges() {
        let mut list = vec![lock(1, true, 10, 20), lock(2, false, 30, 40)];
        assert!(conflict(&list, &lock(2, false, 0, 10)).is_none());
        assert!(conflict(&list, &lock(2, false, 0, 11)).is_some());
        assert!(conflict(&list, &lock(1, true, 0, 30)).is_none());
        assert!(conflict(&list, &lock(1, false, 0, 99)).is_none());
        assert!(conflict(&list, &lock(1, true, 39, 99)).is_some());
        assert!(conflict(&list, &Lock { whole: true, ..lock(3, true, 0, 99) }).is_none());
        clear(&mut list, &lock(1, false, 13, 15));
        let mut left: Vec<_> = list.iter().map(|l| (l.start, l.end)).collect();
        left.sort_unstable();
        assert_eq!(left, [(10, 13), (15, 20), (30, 40)]);
        clear(&mut list, &lock(1, false, 0, u64::MAX));
        assert_eq!(list.len(), 1);
    }
}
