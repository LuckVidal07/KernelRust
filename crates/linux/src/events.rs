//! `epoll`, `eventfd` e `timerfd`.

use crate::files::{At, Table};
use crate::syscall::{Errno, LinuxProcess, NS, Res, pair, read_words, realtime};
use Errno::*;
use abi::io::{Counter, Kind, Locked, Open, Peek, Position, Watch};
use abi::{Services, SyscallRegs};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::Cell;

/// Até este tamanho, uma escrita em um cano entra inteira ou espera.
pub const PIPE_BUF: usize = 4096;
pub const CLOEXEC: u64 = 0o2_000_000;
pub const NONBLOCK: u64 = 0o4000;
const MAX_WATCHES: usize = 1024;
/// Um `epoll` dentro de outro, até esta profundidade.
const MAX_NESTED: u32 = 4;

pub mod bits {
    pub const READ: u32 = 0x41; // IN e RDNORM
    pub const WRITE: u32 = 0x104;
    pub const ERROR: u32 = 8;
    pub const HANGUP: u32 = 0x10;
    pub const READ_HANGUP: u32 = 0x2000;
    pub const ONE_SHOT: u32 = 1 << 30;
    pub const EDGE: u32 = 1 << 31;
}

/// Situação de um descritor para `poll`, `select` e `epoll`.
#[derive(Clone, Copy, Default)]
pub struct Ready {
    pub read: bool,
    pub write: bool,
    /// Nada mais vai chegar, mas ainda se pode escrever.
    pub ended: bool,
    /// Quem escrevia foi embora.
    pub closed: bool,
    /// Quem lia foi embora.
    pub broken: bool,
    /// Muda a cada acontecimento, para `EPOLLET`.
    pub changes: u64,
}

impl Ready {
    /// O que relatar a quem pediu `wanted`.
    pub fn events(self, wanted: u32) -> u32 {
        let on = |yes, bits| if yes { bits } else { 0 };
        wanted
            & (on(self.read, bits::READ)
                | on(self.write, bits::WRITE)
                | on(self.ended || self.closed, bits::READ_HANGUP))
            | on(self.closed, bits::HANGUP)
            | on(self.broken, bits::ERROR)
    }
}

/// `alarm` recebe a hora em que um relógio visto aqui vai mudar a resposta.
pub fn ready(o: &Open, alarm: &Cell<Option<u64>>, depth: u32, sys: &mut dyn Services) -> Ready {
    match &o.kind {
        Kind::Console => Ready { read: sys.console_ready(), write: true, ..Ready::default() },
        Kind::Pipe(_) => {
            let ends = o.ends().unwrap_or_default();
            let mut b = [0; 1];
            let changes = [&ends.input, &ends.output].into_iter().flatten().map(|c| c.changes()).sum();
            let input = ends.input.map(|c| c.peek(&mut b));
            let (closed, both) = (input == Some(Peek::Closed), input.is_some() && ends.output.is_some());
            let broken = !both && ends.output.as_ref().is_some_and(|c| !c.has_reader());
            Ready {
                // Um soquete avisa do fim como de um dado; um cano, só como fim.
                read: matches!(input, Some(Peek::Data { .. })) || both && closed,
                write: ends.output.is_some_and(|c| !c.has_reader() || c.room() >= PIPE_BUF),
                closed,
                broken,
                changes,
                ended: closed,
            }
        }
        Kind::Socket(s) => {
            let st = sys.net().status(s.id);
            Ready {
                read: st.read,
                write: st.write,
                ended: st.ended,
                closed: st.closed,
                broken: st.error.is_some(),
                changes: st.changes,
            }
        }
        Kind::Counter(c) => {
            let now = sys.uptime_ns();
            let (read, write, changes, next) = c.with(|c| match c.next {
                Some(t) => {
                    let (over, every) = (now.saturating_sub(t), c.every.max(1));
                    (
                        now >= t,
                        false,
                        c.changes + over / every,
                        Some(if now < t { t } else { now + every - over % every }),
                    )
                }
                None => (c.value > 0, !c.timer && c.value < u64::MAX - 1, c.changes, None),
            });
            sooner(alarm, next);
            Ready { read, write, changes, ..Ready::default() }
        }
        Kind::Watch(list) => {
            let list: Vec<_> = list.with(|l| l.iter().map(|w| (w.open.upgrade(), w.wanted)).collect());
            let hit = |(o, wanted): (Option<Arc<Open>>, u32)| {
                o.is_some_and(|o| wanted != 0 && ready(&o, alarm, depth + 1, sys).events(wanted) != 0)
            };
            Ready {
                read: depth < MAX_NESTED && list.into_iter().any(hit),
                changes: sys.uptime_ns(),
                ..Ready::default()
            }
        }
        _ => Ready { read: true, write: true, ..Ready::default() },
    }
}

fn sooner(alarm: &Cell<Option<u64>>, at: Option<u64>) {
    alarm.set([alarm.get(), at].into_iter().flatten().min());
}

fn counter(o: &Open) -> Result<&Locked<Counter>, Errno> {
    if let Kind::Counter(c) = &o.kind { Ok(c) } else { Err(Inval) }
}

impl Table {
    fn install_event(&mut self, kind: Kind, flags: u64) -> Res {
        if flags & !(CLOEXEC | NONBLOCK) != 0 {
            return Err(Inval);
        }
        let at = Position { nonblocking: flags & NONBLOCK != 0, ..Position::default() };
        self.add(Open::new(kind, true, true, at), flags & CLOEXEC != 0)
    }

    pub fn eventfd(&mut self, value: u64, flags: u64) -> Res {
        const SEMAPHORE: u64 = 1;
        let c = Counter { value: value as u32 as u64, one_by_one: flags & SEMAPHORE != 0, ..Counter::default() };
        self.install_event(Kind::Counter(Locked::new(c)), flags & !SEMAPHORE)
    }

    pub fn timerfd(&mut self, clock: u64, flags: u64) -> Res {
        let real = match clock {
            0 | 8 => true,
            1 | 7 | 9 => false,
            _ => return Err(Inval),
        };
        self.install_event(Kind::Counter(Locked::new(Counter { timer: true, real, ..Counter::default() })), flags)
    }

    /// `timerfd_settime`: (descritor, opções, novo, anterior).
    pub fn set_timer(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const ABSOLUTE: u64 = 1;
        let o = self.open(r.rdi)?.clone();
        let c = counter(&o)?;
        if !c.with(|c| c.timer) || r.rsi & !3 != 0 {
            return Err(Inval);
        }
        let [every_s, every_n, first_s, first_n] = read_words(sys.memory(), r.rdx)?;
        if every_n >= NS || first_n >= NS || (every_s | first_s) > i64::MAX as u64 {
            return Err(Inval);
        }
        let ns = |s: u64, n: u64| s.saturating_mul(NS).saturating_add(n);
        let (every, first) = (ns(every_s, every_n), ns(first_s, first_n));
        if r.r10 != 0 {
            self.timer(r.rdi, r.r10, sys)?;
        }
        let next = if first == 0 {
            None
        } else if r.rsi & ABSOLUTE == 0 {
            Some(sys.after(first))
        } else {
            let now = if c.with(|c| c.real) { realtime(sys) } else { sys.uptime_ns() };
            Some(sys.uptime_ns().saturating_add(first.saturating_sub(now)))
        };
        c.with(|c| {
            (c.next, c.every) = (next, every);
            c.changes += 1;
        });
        sys.notify();
        Ok(0)
    }

    /// `timerfd_gettime`.
    pub fn timer(&mut self, fd: u64, out: u64, sys: &mut dyn Services) -> Res {
        let c = counter(self.open(fd)?)?;
        let now = sys.uptime_ns();
        let (timer, next, every) = c.with(|c| (c.timer, c.next, c.every));
        if !timer {
            return Err(Inval);
        }
        let left =
            next.map_or(0, |t| if t > now || every == 0 { t.saturating_sub(now) } else { every - (now - t) % every });
        let mut b = [0; 32];
        b[..16].copy_from_slice(&pair(every / NS, every % NS));
        b[16..].copy_from_slice(&pair(left / NS, left % NS));
        sys.memory().write(out, &b)?;
        Ok(0)
    }

    /// Leitura de `eventfd` (o valor) e `timerfd` (quantas vezes venceu).
    pub fn read_counter(&self, o: &Open, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        if len < 8 {
            return Err(Inval);
        }
        // Entre ler e descontar, ninguém mais pode mexer no contador.
        sys.memory().prepare(addr, 8);
        let now = sys.uptime_ns();
        let c = counter(o)?;
        let value = c.with(|c| match c.next {
            Some(t) if now < t => 0,
            Some(t) if c.every == 0 => u64::from(t <= now),
            Some(t) => 1 + (now - t) / c.every,
            None if c.one_by_one => c.value.min(1),
            None => c.value,
        });
        if value == 0 {
            sooner(&self.alarm, c.with(|c| c.next));
            return Err(if o.at.with(|p| p.nonblocking) { Again } else { Blocked });
        }
        sys.memory().write(addr, &value.to_le_bytes())?;
        c.with(|c| match &mut c.next {
            Some(_) if c.every == 0 => c.next = None,
            Some(t) => *t = t.saturating_add(value.saturating_mul(c.every)),
            None => c.value -= value,
        });
        c.with(|c| c.changes += 1);
        sys.notify();
        Ok(8)
    }

    pub fn write_counter(o: &Open, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        let c = counter(o)?;
        if len < 8 || c.with(|c| c.timer) {
            return Err(Inval);
        }
        let [value] = read_words(sys.memory(), addr)?;
        if value == u64::MAX {
            return Err(Inval);
        }
        let fits = c.with(|c| {
            let new = c.value.checked_add(value).filter(|&v| v < u64::MAX);
            c.value = new.unwrap_or(c.value);
            c.changes += u64::from(new.is_some());
            new.is_some()
        });
        if !fits {
            return Err(if o.at.with(|p| p.nonblocking) { Again } else { Blocked });
        }
        sys.notify();
        Ok(8)
    }

    pub fn epoll(&mut self, flags: u64) -> Res {
        self.install_event(Kind::Watch(Locked::default()), flags)
    }

    /// `epoll_ctl`.
    pub fn watch(&mut self, epoll: u64, op: u64, fd: u64, event: u64, sys: &mut dyn Services) -> Res {
        const ADD: u64 = 1;
        const DELETE: u64 = 2;
        const MODIFY: u64 = 3;
        let mut b = [0; 12];
        if op != DELETE {
            sys.memory().read(event, &mut b)?;
        }
        let wanted = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let data = u64::from_le_bytes(core::array::from_fn(|i| b[4 + i]));
        let (epoll, open) = (self.open(epoll)?.clone(), self.open(fd)?.clone());
        let Kind::Watch(list) = &epoll.kind else { return Err(Inval) };
        if Arc::ptr_eq(&epoll, &open) {
            return Err(Inval);
        }
        if let Kind::File(_) | Kind::Directory(_) | Kind::Memory(_) = open.kind {
            return Err(Perm);
        }
        // Erro e fim são sempre relatados.
        let wanted = wanted | bits::ERROR | bits::HANGUP;
        list.with(|l| {
            l.retain(|w| w.open.strong_count() > 0);
            let i = l.iter().position(|w| w.fd == fd as u32 && core::ptr::eq(w.open.as_ptr(), &*open));
            match (op, i) {
                (ADD, Some(_)) => return Err(Exist),
                (ADD, None) if l.len() >= MAX_WATCHES => return Err(Nospc),
                (ADD, None) => {
                    l.push(Watch { fd: fd as u32, open: Arc::downgrade(&open), wanted, data, seen: None });
                }
                (MODIFY, Some(i)) => (l[i].wanted, l[i].data, l[i].seen) = (wanted, data, None),
                (DELETE, Some(i)) => _ = l.remove(i),
                (MODIFY | DELETE, None) => return Err(Noent),
                _ => return Err(Inval),
            }
            Ok(())
        })?;
        sys.notify();
        Ok(0)
    }

    /// O que `epoll_wait` relata agora, em até `most` itens.
    fn events(&mut self, epoll: u64, most: usize, sys: &mut dyn Services) -> Result<Vec<(u32, u64)>, Errno> {
        let epoll = self.open(epoll)?.clone();
        let Kind::Watch(list) = &epoll.kind else { return Err(Inval) };
        // Ninguém mais mexe na lista durante esta chamada, que não cede a vez.
        let mut watches = list.with(core::mem::take);
        let (mut out, mut reported) = (Vec::new(), Vec::new());
        watches.retain_mut(|w| {
            let Some(open) = w.open.upgrade() else { return false };
            // Zero é o que resta de um `EPOLLONESHOT` já relatado.
            if out.len() >= most || w.wanted == 0 {
                return true;
            }
            let state = ready(&open, &self.alarm, 1, sys);
            let hits = state.events(w.wanted);
            let now = (hits, state.changes);
            if hits == 0 || w.wanted & bits::EDGE != 0 && w.seen == Some(now) {
                return true;
            }
            w.seen = Some(now);
            out.push((hits, w.data));
            if w.wanted & bits::ONE_SHOT != 0 {
                w.wanted = 0;
            }
            // Vai para o fim da lista, para que os outros também tenham vez.
            reported
                .push(core::mem::replace(w, Watch { fd: 0, open: Default::default(), wanted: 0, data: 0, seen: None }));
            false
        });
        watches.append(&mut reported);
        list.with(|l| *l = watches);
        Ok(out)
    }

    /// `socketpair`. Só a família local, em fluxo.
    pub fn socket_pair(&mut self, family: u64, kind: u64, out: u64, sys: &mut dyn Services) -> Res {
        const LOCAL: u64 = 1;
        const STREAM: u64 = 1;
        if family != LOCAL {
            return Err(Afnosupport);
        }
        if kind & !(CLOEXEC | NONBLOCK) != STREAM {
            return Err(Opnotsupp);
        }
        self.two(
            abi::io::Ends::pair(false).map(|e| {
                let at =
                    Position { nonblocking: kind & NONBLOCK != 0, path: String::from(SOCKET), ..Position::default() };
                Open::new(Kind::Pipe(Locked::new(e)), true, true, at)
            }),
            kind & CLOEXEC != 0,
            out,
            sys,
        )
    }
}

/// Marca, no lugar do caminho, os canos criados por `socketpair`.
pub const SOCKET: &str = "socket:";

impl LinuxProcess {
    /// `epoll_wait`, `epoll_pwait` e `epoll_pwait2`. A máscara de sinais é ignorada.
    pub fn epoll_wait(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let most = r.rdx as i32;
        if most <= 0 {
            return Err(Inval);
        }
        let limit = |sys: &mut dyn Services| match (r.rax, r.r10 as i32) {
            (441, _) => Self::timespec(r.r10, NS, sys),
            (_, ..0) => Ok(None),
            (_, ms) => Ok(Some(ms as u64 * 1_000_000)),
        };
        let expired = self.expired(limit, sys)?;
        let most = (most as usize).min(MAX_WATCHES);
        // Confere antes: um acontecimento relatado não se repete.
        for i in [0, most as u64 - 1] {
            sys.memory().read(r.rsi.checked_add(i * 12).ok_or(Fault)?, &mut [0; 12])?;
        }
        let found = self.files.events(r.rdi, most, sys)?;
        for (i, (events, data)) in found.iter().enumerate() {
            let mut b = [0; 12];
            b[..4].copy_from_slice(&events.to_le_bytes());
            b[4..].copy_from_slice(&data.to_le_bytes());
            sys.memory().write(r.rsi + i as u64 * 12, &b)?;
        }
        if found.is_empty() && !expired { Err(Pending) } else { Ok(found.len() as u64) }
    }

    /// As chamadas de soquete que valem para um `socketpair`.
    pub fn on_pair(&mut self, r: &SyscallRegs, open: &Open, sys: &mut dyn Services) -> Res {
        const DONT_WAIT: u64 = 0x40;
        const NO_SIGNAL: u64 = 0x4000;
        const LOCAL: [u8; 2] = [1, 0];
        if !open.at.with(|p| p.path == SOCKET) {
            return Err(Notsock);
        }
        let ends = open.ends().ok_or(Notsock)?;
        match r.rax {
            // sendto, recvfrom, sendmsg e recvmsg, sem endereço nem dados extras.
            44..=47 => {
                let message = r.rax >= 46;
                let flags = if message { r.rdx } else { r.r10 };
                if flags & !(DONT_WAIT | NO_SIGNAL | CLOEXEC << 11) != 0 {
                    return Err(Opnotsupp);
                }
                let (iov, count) = if message {
                    let [_, _, iov, count, _, control, _] = read_words(sys.memory(), r.rsi)?;
                    if r.rax == 46 && control != 0 {
                        return Err(Opnotsupp); // enviar descritores
                    }
                    (iov, count)
                } else {
                    (0, 0)
                };
                let before = open.at.with(|p| {
                    let before = p.nonblocking;
                    p.nonblocking |= flags & DONT_WAIT != 0;
                    before
                });
                let result = match r.rax {
                    44 if flags & NO_SIGNAL != 0 => {
                        let progress = &mut self.threads.of(sys).progress;
                        self.files.write(r.rdi, r.rsi, r.rdx, At::Current, progress, sys)
                    }
                    44 => self.write(r.rdi, r.rsi, r.rdx, At::Current, sys),
                    45 => self.files.read(r.rdi, r.rsi, r.rdx, At::Current, sys),
                    _ => self.vector(r.rdi, iov, count, r.rax == 46, sys),
                };
                open.at.with(|p| p.nonblocking = before);
                if r.rax == 47 && result.is_ok() {
                    // Sem nome, sem dados extras e sem marcas.
                    sys.memory().write(r.rsi + 8, &[0; 4])?;
                    sys.memory().write(r.rsi + 40, &[0; 12])?;
                }
                result
            }
            48 => {
                if r.rsi > 2 {
                    return Err(Inval);
                }
                if r.rsi != 1
                    && let Some(c) = ends.input
                {
                    c.close_reader();
                }
                if r.rsi != 0
                    && let Some(c) = ends.output
                {
                    c.close_writer();
                }
                sys.notify();
                Ok(0)
            }
            51 | 52 => {
                let mut b = [0; 4];
                sys.memory().read(r.rdx, &mut b)?;
                let n = (u32::from_le_bytes(b) as usize).min(2);
                sys.memory().write(r.rsi, &LOCAL[..n])?;
                sys.memory().write(r.rdx, &2u32.to_le_bytes())?;
                Ok(0)
            }
            55 => {
                // Só tipo, erro e tamanhos, que são fixos.
                let value: u32 = match (r.rsi, r.rdx) {
                    (1, 3) => 1,
                    (1, 4) => 0,
                    (1, 7 | 8) => abi::io::CAPACITY as u32,
                    _ => return Err(Noprotoopt),
                };
                sys.memory().write(r.r10, &value.to_le_bytes())?;
                sys.memory().write(r.r8, &4u32.to_le_bytes())?;
                Ok(0)
            }
            54 => Err(Noprotoopt),
            _ => Err(Opnotsupp),
        }
    }
}
