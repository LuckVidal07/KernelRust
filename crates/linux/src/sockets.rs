//! Soquetes de internet: TCP e UDP, em IPv4 e IPv6.

use crate::events::{CLOEXEC, NONBLOCK};
use crate::local;
use crate::signals;
use crate::syscall::Errno::{self, *};
use crate::syscall::{LinuxProcess, NS, Res, read_words};
use abi::io::{Kind, Open, Position, Socket};
use abi::net::{NetError, Setting, SocketAddr};
use abi::transfer::{self, Got, Parts, Stop};
use abi::{Memory, Outcome, Services, SyscallRegs};
use alloc::sync::Arc;
use alloc::vec::Vec;

const INET: u64 = 2;
const INET6: u64 = 10;
pub const MAX_PARTS: u64 = 1024;
/// Bytes que esperam pelo programa ou pela rede, como `getsockopt` os relata.
const BUFFER: u32 = 128 << 10;

pub mod flags {
    pub const PEEK: u64 = 2;
    pub const CONTROL_CUT: u64 = 8;
    pub const TRUNCATED: u64 = 0x20;
    pub const DONT_WAIT: u64 = 0x40;
    pub const WAIT_ALL: u64 = 0x100;
    pub const ERRORS: u64 = 0x2000;
    pub const NO_SIGNAL: u64 = 0x4000;
    pub const MORE: u64 = 0x8000;
    pub const WAIT_FOR_ONE: u64 = 0x10000;
    pub const CLOEXEC: u64 = 0x4000_0000;
}

impl From<NetError> for Errno {
    fn from(e: NetError) -> Self {
        match e {
            NetError::Again => Again,
            NetError::InProgress => Inprogress,
            NetError::Already => Already,
            NetError::Connected => Isconn,
            NetError::NotConnected => Notconn,
            NetError::Refused => Connrefused,
            NetError::Reset => Connreset,
            NetError::TimedOut => Timedout,
            NetError::Unreachable => Netunreach,
            NetError::Denied => Acces,
            NetError::InUse => Addrinuse,
            NetError::NotLocal => Addrnotavail,
            NetError::WrongFamily => Afnosupport,
            NetError::Invalid => Inval,
            NetError::Unsupported => Opnotsupp,
            NetError::Closed => Pipe,
            NetError::TooLong => Msgsize,
            NetError::NoDestination => Destaddrreq,
            NetError::NoMemory => Nobufs,
            NetError::NoName => Noent,
        }
    }
}

impl From<Stop> for Errno {
    fn from(e: Stop) -> Self {
        match e {
            Stop::Wait => Again,
            Stop::Net(e) => e.into(),
            Stop::Memory(e) => e.into(),
        }
    }
}

/// Lê um endereço. `None` para a família que significa "nenhum".
fn read_address(mem: &mut dyn Memory, at: u64, len: u64) -> Result<Option<SocketAddr>, Errno> {
    if !(2..=128).contains(&len) {
        return Err(Inval);
    }
    let mut b = [0; transfer::ADDRESS];
    let b = &mut b[..(len as usize).min(transfer::ADDRESS)];
    mem.read(at, b)?;
    Ok(transfer::read_address(b, INET6 as u16)?)
}

/// Escreve um endereço no espaço que o programa ofereceu, e o tamanho dele inteiro.
fn write_address(mem: &mut dyn Memory, a: Option<SocketAddr>, out: u64, len_at: u64) -> Result<(), Errno> {
    if out == 0 {
        return Ok(());
    }
    let mut b = [0; 4];
    mem.read(len_at, &mut b)?;
    let room = u32::from_le_bytes(b);
    if room > i32::MAX as u32 {
        return Err(Inval);
    }
    let bytes = a.map_or(Vec::new(), |a| transfer::write_address(a, INET6 as u16));
    mem.write(out, &bytes[..bytes.len().min(room as usize)])?;
    mem.write(len_at, &(bytes.len() as u32).to_le_bytes())?;
    Ok(())
}

/// `iovec` do programa.
pub fn vector(mem: &mut dyn Memory, iov: u64, count: u64) -> Result<Parts, Errno> {
    if count > MAX_PARTS {
        return Err(Msgsize);
    }
    let mut all = Vec::new();
    let mut total = 0u64;
    for i in 0..count {
        let [base, len] = read_words(mem, iov.checked_add(i * 16).ok_or(Fault)?)?;
        total = total.checked_add(len).filter(|&t| t <= i64::MAX as u64).ok_or(Inval)?;
        all.push((base, len));
    }
    Ok(Parts(all))
}

fn setting(level: u64, name: u64) -> Option<Setting> {
    Some(match (level, name) {
        (1, 2) => Setting::Reuse,
        (1, 6) => Setting::Broadcast,
        (1, 9) => Setting::KeepAlive,
        (6, 1) => Setting::NoDelay,
        (41, 26) => Setting::OnlyV6,
        _ => return None,
    })
}

impl LinuxProcess {
    /// As chamadas de rede, e `read` e `write` quando o arquivo é um soquete.
    pub fn socket_call(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Option<Result<Outcome, Errno>> {
        let result = match r.rax {
            41 => self.socket(r, sys),
            0 | 1 | 19 | 20 | 42..=52 | 54 | 55 | 288 | 299 | 307 => {
                let open = self.files.open(r.rdi).cloned();
                match open {
                    Ok(open) if matches!(open.kind, Kind::Socket(_) | Kind::Local(_)) => self.on_socket(r, &open, sys),
                    _ if r.rax <= 20 => return None,
                    Ok(_) => Err(Notsock),
                    Err(e) => Err(e),
                }
            }
            _ => return None,
        };
        Some(result.map(Outcome::Return))
    }

    fn socket(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const TCP: u64 = 6;
        const UDP: u64 = 17;
        let (family, kind, protocol) = (r.rdi, r.rsi, r.rdx);
        if family == local::LOCAL {
            return self.files.local_socket(kind, protocol, sys);
        }
        if !matches!(family, INET | INET6) {
            return Err(Afnosupport);
        }
        let stream = match (kind & !(CLOEXEC | NONBLOCK), protocol) {
            (1, 0 | TCP) => true,
            (2, 0 | UDP) => false,
            (1 | 2, _) => return Err(Protonosupport),
            (3, _) => return Err(Perm), // só o administrador monta pacotes à mão
            _ => return Err(Inval),
        };
        let id = sys.net().open(stream, family == INET6)?;
        self.install(Socket::new(id, stream, family == INET6), kind, sys)
    }

    fn install(&mut self, socket: Socket, flags: u64, sys: &mut dyn Services) -> Res {
        let at = Position { nonblocking: flags & NONBLOCK != 0, ..Position::default() };
        let id = socket.id;
        let result = self.files.add(Open::new(Kind::Socket(socket), true, true, at), flags & CLOEXEC != 0);
        if result.is_err() {
            sys.net().close(id);
        }
        result
    }

    fn on_socket(&mut self, r: &SyscallRegs, open: &Arc<Open>, sys: &mut dyn Services) -> Res {
        let (result, timeouts, internet) = match &open.kind {
            Kind::Socket(s) => (self.internet(r, open, s, sys), &s.timeouts, true),
            Kind::Local(l) => (self.on_local(r, open, l, sys), &l.timeouts, false),
            _ => return Err(Notsock),
        };
        if result != Err(Blocked) {
            return result;
        }
        // Prazo escolhido com SO_RCVTIMEO ou SO_SNDTIMEO.
        let sending = matches!(r.rax, 1 | 20 | 42 | 44 | 46 | 307);
        let limit = timeouts.with(|t| t[usize::from(sending)]);
        if limit == 0 || !self.expired(|_| Ok(Some(limit)), sys)? {
            return result;
        }
        match core::mem::take(&mut self.threads.of(sys).progress) {
            0 if r.rax == 42 && internet => Err(Inprogress),
            0 => Err(Again),
            n => Ok(n),
        }
    }

    fn internet(&mut self, r: &SyscallRegs, open: &Open, s: &Socket, sys: &mut dyn Services) -> Res {
        let (b, c, d) = (r.rsi, r.rdx, r.r10);
        let nonblocking = open.at.with(|p| p.nonblocking);
        let wait = |e: NetError| match e {
            NetError::Again if !nonblocking => Blocked,
            e => e.into(),
        };
        let one = || Parts(alloc::vec![(b, c)]);
        match r.rax {
            0 | 19 => {
                let parts = if r.rax == 0 { one() } else { vector(sys.memory(), b, c)? };
                Ok(self.receive_from(s, &parts, 0, nonblocking, sys)?.len)
            }
            1 | 20 => {
                let parts = if r.rax == 1 { one() } else { vector(sys.memory(), b, c)? };
                self.send_to(s, &parts, None, 0, nonblocking, sys)
            }
            42 => {
                let to = read_address(sys.memory(), b, c)?;
                match sys.net().connect(s.id, to) {
                    Ok(()) => Ok(0),
                    Err(NetError::InProgress | NetError::Already) if !nonblocking => Err(Blocked),
                    Err(e) => Err(e.into()),
                }
            }
            43 | 288 => {
                let flags = if r.rax == 288 { d } else { 0 };
                if flags & !(CLOEXEC | NONBLOCK) != 0 {
                    return Err(Inval);
                }
                let (id, from) = sys.net().accept(s.id).map_err(wait)?;
                let fd = self.install(Socket::new(id, true, s.v6), flags, sys)?;
                if let Err(e) = write_address(sys.memory(), Some(from), b, c) {
                    self.files.close(fd, sys)?;
                    return Err(e);
                }
                Ok(fd)
            }
            44 => {
                let to = if r.r8 == 0 { None } else { read_address(sys.memory(), r.r8, r.r9)? };
                self.send_to(s, &one(), to, d, nonblocking, sys)
            }
            45 => {
                let got = self.receive_from(s, &one(), d, nonblocking, sys)?;
                write_address(sys.memory(), got.from, r.r8, r.r9)?;
                Ok(if d & flags::TRUNCATED != 0 { got.full } else { got.len })
            }
            46 => self.send_message(s, b, c, nonblocking, sys),
            47 => self.receive_message(s, b, c, nonblocking, sys),
            307 => self.many(r, nonblocking, sys, |p, at, flags, quick, sys| p.send_message(s, at, flags, quick, sys)),
            299 => {
                self.many(r, nonblocking, sys, |p, at, flags, quick, sys| p.receive_message(s, at, flags, quick, sys))
            }
            48 => {
                if b > 2 {
                    return Err(Inval);
                }
                sys.net().shutdown(s.id, b != 1, b != 0)?;
                sys.notify();
                Ok(0)
            }
            49 => {
                let at = read_address(sys.memory(), b, c)?.ok_or(Afnosupport)?;
                sys.net().bind(s.id, at)?;
                Ok(0)
            }
            50 => {
                sys.net().listen(s.id, b as i32 as usize)?;
                Ok(0)
            }
            51 | 52 => {
                let net = sys.net();
                let a = if r.rax == 51 { net.local(s.id) } else { Some(net.peer(s.id).ok_or(Notconn)?) };
                write_address(sys.memory(), a, b, c)?;
                Ok(0)
            }
            54 => self.set_option(s, r, sys),
            55 => self.option(s, r, sys),
            _ => Err(Opnotsupp),
        }
    }

    /// `sendmmsg` e `recvmmsg`: só a primeira mensagem espera. `one` recebe o endereço de cada
    /// uma, as opções e se não deve esperar.
    pub fn many(
        &mut self,
        r: &SyscallRegs,
        nonblocking: bool,
        sys: &mut dyn Services,
        one: impl Fn(&mut Self, u64, u64, bool, &mut dyn Services) -> Res,
    ) -> Res {
        const HEADER: u64 = 64;
        let (flags, mut done) = (r.r10 & !flags::WAIT_FOR_ONE, 0);
        while done < r.rdx.min(MAX_PARTS) {
            let at = r.rsi.checked_add(done * HEADER).ok_or(Fault)?;
            match one(self, at, flags, nonblocking || done > 0, sys) {
                Ok(n) => sys.memory().write(at + 56, &(n as u32).to_le_bytes())?,
                Err(e) if done == 0 => return Err(e),
                Err(_) => break,
            }
            self.threads.of(sys).progress = 0;
            done += 1;
        }
        Ok(done)
    }

    /// Em fluxo, o que já foi entregue antes de uma espera fica em `progress`.
    fn send_to(
        &mut self,
        s: &Socket,
        parts: &Parts,
        to: Option<SocketAddr>,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Res {
        if flags & !(flags::DONT_WAIT | flags::NO_SIGNAL | flags::MORE) != 0 {
            return Err(Opnotsupp);
        }
        let mut done = self.threads.of(sys).progress;
        let result = transfer::send(s, parts, to, &mut done, sys);
        match result {
            Ok(n) => Ok(n),
            Err(Stop::Wait) if !nonblocking && flags & flags::DONT_WAIT == 0 => {
                self.threads.of(sys).progress = done;
                Err(Blocked)
            }
            Err(Stop::Wait) if done > 0 => Ok(done),
            Err(e) => {
                if e == Stop::Net(NetError::Closed) && s.stream && flags & flags::NO_SIGNAL == 0 {
                    self.raise(signals::PIPE, sys);
                }
                Err(e.into())
            }
        }
    }

    fn receive_from(
        &mut self,
        s: &Socket,
        parts: &Parts,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Result<Got, Errno> {
        use flags::*;
        if flags & ERRORS != 0 {
            return Err(Again); // a fila de erros está sempre vazia
        }
        if flags & !(PEEK | TRUNCATED | DONT_WAIT | WAIT_ALL | NO_SIGNAL | CLOEXEC) != 0 {
            return Err(Opnotsupp);
        }
        let mut done = self.threads.of(sys).progress;
        match transfer::receive(s, parts, flags & PEEK != 0, flags & WAIT_ALL != 0, &mut done, sys) {
            Err(Stop::Wait) if !nonblocking && flags & DONT_WAIT == 0 => {
                self.threads.of(sys).progress = done;
                Err(Blocked)
            }
            Err(Stop::Wait) if done > 0 => Ok(Got { len: done, full: done, from: None }),
            r => Ok(r?),
        }
    }

    fn send_message(&mut self, s: &Socket, at: u64, flags: u64, nonblocking: bool, sys: &mut dyn Services) -> Res {
        let [name, name_len, iov, count, control, control_len, _] = read_words(sys.memory(), at)?;
        let to = if name == 0 { None } else { read_address(sys.memory(), name, name_len & 0xffff_ffff)? };
        if control != 0 {
            check_extras(sys.memory(), control, control_len)?;
        }
        let parts = vector(sys.memory(), iov, count)?;
        self.send_to(s, &parts, to, flags, nonblocking, sys)
    }

    fn receive_message(&mut self, s: &Socket, at: u64, flags: u64, nonblocking: bool, sys: &mut dyn Services) -> Res {
        let [name, _, iov, count] = read_words(sys.memory(), at)?;
        let parts = vector(sys.memory(), iov, count)?;
        let got = self.receive_from(s, &parts, flags, nonblocking, sys)?;
        let mem = sys.memory();
        write_address(mem, got.from, name, at + 8)?;
        let cut = if got.full > got.len { flags::TRUNCATED as u32 } else { 0 };
        mem.write(at + 40, &0u64.to_le_bytes())?; // sem dados extras
        mem.write(at + 48, &cut.to_le_bytes())?;
        Ok(if flags & flags::TRUNCATED != 0 { got.full } else { got.len })
    }

    fn set_option(&mut self, s: &Socket, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let (level, name, at, len) = (r.rsi, r.rdx, r.r10, r.r8);
        if let (1, 20 | 21) = (level, name) {
            if len < 16 {
                return Err(Inval);
            }
            let ns = Self::timespec(at, 1_000_000, sys)?.ok_or(Fault)?;
            s.timeouts.with(|t| t[(name - 20) as usize] = ns);
            return Ok(0);
        }
        if len < 4 {
            return Err(Inval);
        }
        let mut b = [0; 4];
        sys.memory().read(at, &mut b)?;
        let on = b != [0; 4];
        match (level, name) {
            _ if let Some(what) = setting(level, name) => sys.net().set(s.id, what, on),
            // Pedidos sobre tamanho das filas, prioridade e tipo de serviço são sugestões, e
            // aqui não mudam nada: SNDBUF, RCVBUF, PRIORITY, QUICKACK, IP_TOS,
            // IP_MTU_DISCOVER, IPV6_MTU_DISCOVER e IPV6_TCLASS.
            (1, 7 | 8 | 12) | (6, 12) | (0, 1 | 10) | (41, 23 | 67) => {}
            // RECVERR: a fila de erros existe, e está sempre vazia. A glibc o exige.
            (0, 11) | (41, 25) => {}
            // O que já é o normal: OOBINLINE e LINGER desligados.
            (1, 10 | 13) if !on => {}
            _ => return Err(Noprotoopt),
        }
        Ok(0)
    }

    fn option(&mut self, s: &Socket, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let (level, name, out, len_at) = (r.rsi, r.rdx, r.r10, r.r8);
        let mut value = [0; 16];
        let mut len = 4;
        if let (1, 20 | 21) = (level, name) {
            let ns = s.timeouts.with(|t| t[(name - 20) as usize]);
            value = crate::syscall::pair(ns / NS, ns % NS / 1000);
            len = 16;
        } else {
            let v = match (level, name) {
                _ if let Some(what) = setting(level, name) => u32::from(sys.net().setting(s.id, what)),
                (1, 3) => 2 - u32::from(s.stream),
                (1, 4) => sys.net().take_error(s.id).map_or(0, |e| Errno::from(e) as u32),
                (1, 7 | 8) => BUFFER,
                (1, 10 | 12) | (0, 1) | (41, 67) => 0,
                (1, 13) => {
                    len = 8;
                    0
                }
                (1, 30) => sys.net().status(s.id).listening.into(),
                (1, 38) => {
                    if s.stream {
                        6
                    } else {
                        17
                    }
                }
                (1, 39) => {
                    if s.v6 {
                        INET6 as u32
                    } else {
                        INET as u32
                    }
                }
                (6, 2) => 1460, // MAXSEG
                _ => return Err(Noprotoopt),
            };
            value[..4].copy_from_slice(&v.to_le_bytes());
        }
        put_option(&value[..len], out, len_at, sys.memory())
    }
}

/// Resposta de `getsockopt`, cortada no espaço oferecido.
pub fn put_option(value: &[u8], out: u64, len_at: u64, mem: &mut dyn Memory) -> Res {
    let mut b = [0; 4];
    mem.read(len_at, &mut b)?;
    let room = u32::from_le_bytes(b);
    if room > i32::MAX as u32 {
        return Err(Inval);
    }
    let n = value.len().min(room as usize);
    mem.write(out, &value[..n])?;
    mem.write(len_at, &(n as u32).to_le_bytes())?;
    Ok(0)
}

/// Dados extras de `sendmsg`: só os que são sugestões, como o tipo de serviço e a origem
/// preferida. Os demais mudariam o resultado, e são recusados.
fn check_extras(mem: &mut dyn Memory, at: u64, len: u64) -> Result<(), Errno> {
    let mut pos = 0;
    while len.saturating_sub(pos) >= 16 {
        let [size, what] = read_words(mem, at.checked_add(pos).ok_or(Fault)?)?;
        if size < 16 || size > len - pos {
            return Err(Inval);
        }
        match (what as u32, what >> 32) {
            (0, 1 | 8) | (41, 50 | 67) => {}
            _ => return Err(Inval),
        }
        pos += size.next_multiple_of(8);
    }
    Ok(())
}
