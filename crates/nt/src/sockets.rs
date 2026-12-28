//! Soquetes, como a nossa `ws2_32.dll` os pede, e a espera por vários deles que alguns
//! programas fazem direto pelo dispositivo `\Device\Afd`.

use crate::handles::Item;
use crate::io::{Action, Step};
use crate::syscall::{Args, NtProcess, Res, code, finish_io, read_u64};
use crate::threads::deadline;
use crate::world::Object;
use abi::io::{Kind, Open, Position, Socket};
use abi::net::{IpAddr, NetError, Setting, SocketAddr, Status};
use abi::transfer::{self, Parts, Stop};
use abi::{Memory, Outcome, Services};
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use ntabi::net::{self, Poll, PollItem, Request, event, option, poll};
use ntabi::status;

const INET6: u16 = 23;
const MAX_PARTS: u32 = 1024;
const MAX_POLL: u32 = 4096;
/// Pasta de mentira por onde se chega a `POLL` sem um soquete.
pub const DEVICE: &str = r"\Device\Afd";

/// Uma operação de rede, já lida da memória do programa.
pub struct Job {
    code: u32,
    request: Request,
    parts: Parts,
    to: Option<SocketAddr>,
    /// Área de saída e tamanho dela.
    out: (u64, u32),
    /// Soquete que recebe a conexão aceita.
    into: Option<Weak<Open>>,
    watched: Vec<(PollItem, Weak<Open>)>,
    name: String,
    v6: bool,
}

impl Job {
    fn simple(code: u32, parts: Parts, later: bool) -> Self {
        Self {
            code,
            request: Request { flags: if later { net::LATER } else { 0 }, ..Request::default() },
            parts,
            to: None,
            out: (0, 0),
            into: None,
            watched: Vec::new(),
            name: String::new(),
            v6: false,
        }
    }
    /// `read` e `write` em um soquete.
    pub fn transfer(addr: u64, len: u32, write: bool, later: bool) -> Self {
        Self::simple(if write { net::SEND } else { net::RECEIVE }, Parts(alloc::vec![(addr, len.into())]), later)
    }
    pub fn later(&self) -> bool {
        self.request.flags & net::LATER != 0
    }
}

/// `WSAEventSelect`.
pub struct Watched {
    open: Weak<Open>,
    event: u32,
    wanted: u32,
    /// O que valia na última olhada, e o contador do soquete nela.
    last: u32,
    changes: u64,
    /// Ainda não contado ao programa.
    news: u32,
    errors: [u32; 10],
    /// A conexão já foi vista.
    connected: bool,
}

pub fn status_of(e: NetError) -> u32 {
    match e {
        NetError::Again | NetError::InProgress => status::DEVICE_NOT_READY,
        NetError::Already => status::ADDRESS_ALREADY_ASSOCIATED,
        NetError::Connected => status::CONNECTION_ACTIVE,
        NetError::NotConnected => status::CONNECTION_INVALID,
        NetError::Refused => status::CONNECTION_REFUSED,
        NetError::Reset => status::CONNECTION_RESET,
        NetError::TimedOut => status::IO_TIMEOUT,
        NetError::Unreachable => status::NETWORK_UNREACHABLE,
        NetError::Denied => status::ACCESS_DENIED,
        NetError::InUse => status::ADDRESS_ALREADY_EXISTS,
        NetError::NotLocal => status::INVALID_ADDRESS_COMPONENT,
        NetError::WrongFamily => status::INVALID_ADDRESS,
        NetError::Invalid => status::INVALID_PARAMETER,
        NetError::Unsupported => status::NOT_SUPPORTED,
        NetError::Closed => status::PIPE_DISCONNECTED,
        NetError::TooLong => status::INVALID_BUFFER_SIZE,
        NetError::NoDestination => status::ADDRESS_NOT_ASSOCIATED,
        NetError::NoMemory => status::INSUFFICIENT_RESOURCES,
        NetError::NoName => status::NOT_FOUND,
    }
}

fn socket(open: &Open) -> Result<&Socket, u32> {
    if let Kind::Socket(s) = &open.kind { Ok(s) } else { Err(status::OBJECT_TYPE_MISMATCH) }
}

fn read_words<const N: usize>(mem: &mut dyn Memory, at: u64) -> Result<[u32; N], u32> {
    let mut out = [0; N];
    for (i, w) in out.iter_mut().enumerate() {
        let mut b = [0; 4];
        mem.read(at.wrapping_add(i as u64 * 4), &mut b).map_err(code)?;
        *w = u32::from_le_bytes(b);
    }
    Ok(out)
}

fn read_address(mem: &mut dyn Memory, at: u64, len: u64) -> Result<Option<SocketAddr>, u32> {
    let mut b = [0; transfer::ADDRESS];
    let b = &mut b[..(len as usize).min(transfer::ADDRESS)];
    mem.read(at, b).map_err(code)?;
    transfer::read_address(b, INET6).map_err(status_of)
}

/// Escreve um endereço onde há `*len_at` bytes, e o tamanho dele.
fn write_address(mem: &mut dyn Memory, a: SocketAddr, out: u64, len_at: u64) -> Res {
    if out == 0 || len_at == 0 {
        return Ok(());
    }
    let [room] = read_words(mem, len_at)?;
    let b = transfer::write_address(a, INET6);
    if (room as usize) < b.len() {
        return Err(status::ACCESS_VIOLATION); // WSAEFAULT
    }
    mem.write(out, &b).map_err(code)?;
    mem.write(len_at, &(b.len() as u32).to_le_bytes()).map_err(code)
}

/// O que `POLL` relata de um soquete.
fn poll_events(s: &Socket, st: &Status) -> u32 {
    let on = |yes, bit| if yes { bit } else { 0 };
    let open = st.connected || !s.stream;
    let fine = st.error.is_none();
    on(st.waiting > 0, poll::RECEIVE)
        | on(open && st.write && fine, poll::SEND)
        | on(st.connected && s.stream && fine, poll::CONNECT)
        | on(st.connected && st.ended && fine, poll::DISCONNECT)
        | on(!fine && open, poll::ABORT)
        | on(!fine && !open, poll::CONNECT_FAIL)
        | on(st.listening && st.read, poll::ACCEPT)
}

impl Watched {
    /// Confere o soquete. `true` se há algo novo a contar.
    fn look(&mut self, s: &Socket, st: &Status) -> bool {
        let on = |yes, bit| if yes { bit } else { 0 };
        let failed = st.error.is_some();
        let now = on(st.waiting > 0, event::READ)
            | on((st.connected || !s.stream) && st.write && !failed, event::WRITE)
            | on(st.listening && st.read, event::ACCEPT)
            | on(s.stream && (st.connected || failed), event::CONNECT)
            // Só depois de tudo lido.
            | on(st.connected && s.stream && (st.ended && st.waiting == 0 || failed), event::CLOSE);
        // Dados ou conexões novos contam mesmo que os anteriores ainda estejam lá.
        let again = if st.changes == self.changes { 0 } else { event::READ | event::ACCEPT };
        let mut news = now & (!self.last | again) & self.wanted;
        if self.connected {
            news &= !event::CONNECT;
        }
        self.connected |= now & event::CONNECT != 0;
        (self.last, self.changes) = (now, st.changes);
        for (bit, slot) in [(event::CONNECT, 4), (event::CLOSE, 5)] {
            if news & bit != 0 {
                self.errors[slot] = st.error.map_or(0, status_of);
            }
        }
        let fresh = news & !self.news != 0;
        self.news |= news;
        fresh
    }
}

impl NtProcess {
    /// `(handle, marcas)`: bit 0, IPv6; bit 1, fluxo; bit 2, herdado; bit 3, com operações
    /// que podem continuar depois da chamada.
    pub fn open_socket(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (v6, stream) = (a.0.rdx & 1 != 0, a.0.rdx & 2 != 0);
        self.table.with(|t| t.room())?;
        sys.memory().write(a.0.r10, &[0; 8]).map_err(code)?;
        let id = sys.net().open(stream, v6).map_err(status_of)?;
        let at = Position { overlapped: a.0.rdx & 8 != 0, ..Position::default() };
        let h = self.keep(Socket::new(id, stream, v6), at, a.0.rdx & 4 != 0);
        sys.memory().write(a.0.r10, &h.to_le_bytes()).map_err(code)
    }

    /// Quem chama já conferiu que há lugar na tabela.
    fn keep(&mut self, s: Socket, at: Position, inherit: bool) -> u64 {
        self.table.with(|t| t.insert(Item::File(Open::new(Kind::Socket(s), true, true, at)), inherit))
    }

    /// `NtDeviceIoControlFile` na rede.
    pub fn network(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (what, input) = (a.stack(1, sys)? as u32, (a.stack(2, sys)?, a.stack(3, sys)? as u32));
        let out = (a.stack(4, sys)?, a.stack(5, sys)? as u32);
        let (block, open) = (a.stack(0, sys)?, self.file(a.0.r10)?);
        let device = matches!(open.kind, Kind::Null) && open.at.with(|p| p.path == DEVICE);
        if !device && !matches!(open.kind, Kind::Socket(_)) {
            return Err(status::INVALID_DEVICE_REQUEST);
        }
        let done = |()| Outcome::Return(status::SUCCESS.into());
        let job = match what {
            net::POLL => {
                let mut job = self.read_poll(input, out, sys)?;
                // Quem usa o dispositivo diretamente o abriu para isso.
                if device && open.at.with(|p| p.overlapped) {
                    job.request.flags |= net::LATER;
                }
                job
            }
            net::RESOLVE => {
                let mut b = alloc::vec![0; (input.1 as usize).min(256)];
                sys.memory().read(input.0, &mut b).map_err(code)?;
                let (v6, name) = b.split_first().ok_or(status::INVALID_PARAMETER)?;
                let name = String::from_utf8(name.to_vec()).map_err(|_| status::NOT_FOUND)?;
                Job { v6: *v6 != 0, name, out, ..Job::simple(what, Parts(Vec::new()), false) }
            }
            net::ACCEPT | net::CONNECT | net::SEND | net::RECEIVE => self.read_request(what, input, out, sys)?,
            net::SHUTDOWN => {
                let [how, later] = read_words(sys.memory(), input.0)?;
                Job { out: (0, how), ..Job::simple(what, Parts(Vec::new()), later != 0) }
            }
            net::WATCH => return self.watch(&open, input.0, sys).map(done),
            net::EVENTS => return self.events(&open, input.0, out.0, sys).map(done),
            net::BIND => {
                let at = read_address(sys.memory(), input.0, input.1.into())?.ok_or(status::INVALID_ADDRESS)?;
                sys.net().bind(socket(&open)?.id, at).map_err(status_of)?;
                return Ok(done(()));
            }
            net::LISTEN => {
                let [backlog] = read_words(sys.memory(), input.0)?;
                sys.net().listen(socket(&open)?.id, backlog as usize).map_err(status_of)?;
                return Ok(done(()));
            }
            net::NAME => {
                let ([far], s) = (read_words(sys.memory(), input.0)?, socket(&open)?);
                let a = if far != 0 { sys.net().peer(s.id) } else { sys.net().local(s.id) };
                let a = a.ok_or(status::CONNECTION_INVALID)?;
                // Só depois de `bind` ou `connect` há um endereço local.
                if far == 0 && a.port() == 0 {
                    return Err(status::INVALID_PARAMETER);
                }
                let b = transfer::write_address(a, INET6);
                if (out.1 as usize) < b.len() {
                    return Err(status::ACCESS_VIOLATION);
                }
                sys.memory().write(out.0, &b).map_err(code)?;
                return finish_io(block, b.len() as u32, sys).map(done);
            }
            net::SET => {
                let [what, value] = read_words(sys.memory(), input.0)?;
                return set_option(&open, what, value, sys).map(done);
            }
            net::GET => {
                let [what] = read_words(sys.memory(), input.0)?;
                let v = get_option(&open, what, sys)?;
                return sys.memory().write(out.0, &v.to_le_bytes()).map_err(code).map(done);
            }
            _ => return Err(status::INVALID_DEVICE_REQUEST),
        };
        self.operate(&open, Action::Network(Arc::new(job)), (0, 0), a, sys)
    }

    fn read_request(
        &mut self,
        what: u32,
        input: (u64, u32),
        out: (u64, u32),
        sys: &mut dyn Services,
    ) -> Result<Job, u32> {
        if (input.1 as usize) < Request::SIZE {
            return Err(status::INVALID_PARAMETER);
        }
        let mut w = [0; Request::SIZE / 8];
        for (i, w) in w.iter_mut().enumerate() {
            *w = read_u64(sys.memory(), input.0.wrapping_add(i as u64 * 8))?;
        }
        let [buffers, count, name, name_len, flags_out, other, local] = w;
        let (count, flags) = (count as u32, (count >> 32) as u32);
        let request = Request { buffers, count, flags, name, name_len, flags_out, socket: other, local };
        if count > MAX_PARTS {
            return Err(status::INVALID_PARAMETER);
        }
        let mut parts = Vec::new();
        for i in 0..count {
            let at = buffers.wrapping_add(u64::from(i) * 16);
            parts.push((read_u64(sys.memory(), at.wrapping_add(8))?, read_u64(sys.memory(), at)? & 0xffff_ffff));
        }
        let to = match what {
            net::CONNECT | net::SEND if name != 0 => read_address(sys.memory(), name, name_len)?,
            _ => None,
        };
        let into = if what == net::ACCEPT && other != 0 {
            let open = self.file(other)?;
            socket(&open)?;
            Some(Arc::downgrade(&open))
        } else {
            None
        };
        Ok(Job { request, to, out, into, ..Job::simple(what, Parts(parts), false) })
    }

    fn read_poll(&mut self, input: (u64, u32), out: (u64, u32), sys: &mut dyn Services) -> Result<Job, u32> {
        let [count] = read_words(sys.memory(), input.0.wrapping_add(8))?;
        let need = size_of::<Poll>() + count as usize * size_of::<PollItem>();
        if count > MAX_POLL || (input.1 as usize) < need {
            return Err(status::INVALID_PARAMETER);
        }
        let mut watched = Vec::new();
        for i in 0..u64::from(count) {
            let at = input.0.wrapping_add(16 + i * 16);
            let handle = read_u64(sys.memory(), at)?;
            let [events] = read_words(sys.memory(), at.wrapping_add(8))?;
            let open = self.file(handle)?;
            socket(&open)?;
            watched.push((PollItem { socket: handle, events, status: 0 }, Arc::downgrade(&open)));
        }
        Ok(Job { watched, out, ..Job::simple(net::POLL, Parts(Vec::new()), false) })
    }

    /// Prazo de uma operação que ainda não pôde terminar.
    pub fn limit(&mut self, open: &Open, job: &Job, a: &Args, sys: &mut dyn Services) -> Result<Option<u64>, u32> {
        if job.code == net::POLL {
            let at = a.stack(2, sys)?;
            return if job.later() { deadline(at, sys) } else { self.until(at, sys) };
        }
        let Ok(s) = socket(open) else { return Ok(None) };
        let sending = matches!(job.code, net::SEND | net::CONNECT);
        let ns = s.timeouts.with(|t| t[usize::from(sending)]);
        if ns == 0 || job.later() || job.code == net::RESOLVE {
            return Ok(None);
        }
        let until = sys.after(ns);
        let me = sys.thread();
        Ok(*self.tries.entry(me).or_default().until.get_or_insert(Some(until)))
    }

    /// O prazo passou.
    pub fn late(&mut self, job: &Job, sys: &mut dyn Services) -> (u32, u32) {
        if job.code != net::POLL {
            return (status::IO_TIMEOUT, 0);
        }
        let _ = sys.memory().write(job.out.0.wrapping_add(8), &[0; 4]);
        (status::TIMEOUT, size_of::<Poll>() as u32)
    }

    pub fn step_network(&mut self, open: &Arc<Open>, job: &Job, done: &mut u32, sys: &mut dyn Services) -> Step {
        match self.advance(open, job, done, sys) {
            Ok((s, n)) => Step::Done(s, n),
            Err(Stop::Wait) => {
                let quick = open.at.with(|p| p.nonblocking) && !matches!(job.code, net::POLL | net::RESOLVE);
                match (quick && !job.later(), *done) {
                    (false, _) => Step::Blocked,
                    (true, 0) => Step::Done(status::DEVICE_NOT_READY, 0),
                    (true, n) => Step::Done(status::SUCCESS, n),
                }
            }
            Err(Stop::Net(e)) => Step::Done(status_of(e), 0),
            Err(Stop::Memory(e)) => Step::Done(code(e), 0),
        }
    }

    fn advance(
        &mut self,
        open: &Arc<Open>,
        job: &Job,
        done: &mut u32,
        sys: &mut dyn Services,
    ) -> Result<(u32, u32), Stop> {
        const FINE: u32 = status::SUCCESS;
        let r = &job.request;
        match job.code {
            net::POLL => return poll_all(job, sys),
            net::RESOLVE => {
                let all = sys.net().resolve(&job.name, job.v6).map_err(again)?;
                let bytes: Vec<u8> = all
                    .iter()
                    .flat_map(|ip| match ip {
                        IpAddr::V4(ip) => ip.to_ipv6_mapped().octets(),
                        IpAddr::V6(ip) => ip.octets(),
                    })
                    .take(job.out.1 as usize / 16 * 16)
                    .collect();
                sys.memory().write(job.out.0, &bytes)?;
                return Ok((FINE, bytes.len() as u32));
            }
            _ => {}
        }
        let Ok(s) = socket(open) else { return Ok((status::OBJECT_TYPE_MISMATCH, 0)) };
        match job.code {
            net::SHUTDOWN => {
                let how = job.out.1;
                if how > 2 {
                    return Err(Stop::Net(NetError::Invalid));
                }
                sys.net().shutdown(s.id, how != 1, how != 0).map_err(Stop::Net)?;
                sys.notify();
                Ok((FINE, 0))
            }
            net::CONNECT => {
                let quick = open.at.with(|p| p.nonblocking) && !job.later();
                match sys.net().connect(s.id, job.to) {
                    Ok(()) => Ok((FINE, 0)),
                    Err(NetError::InProgress | NetError::Already) if !quick => Err(Stop::Wait),
                    Err(e) => Err(Stop::Net(e)),
                }
            }
            net::SEND => {
                let mut sent = u64::from(*done);
                let result = transfer::send(s, &job.parts, job.to, &mut sent, sys);
                *done = sent as u32;
                Ok((FINE, result? as u32))
            }
            net::RECEIVE => {
                let (keep, all) = (r.flags & net::PEEK != 0, r.flags & net::WAIT_ALL != 0);
                let mut got = u64::from(*done);
                let result = transfer::receive(s, &job.parts, keep, all, &mut got, sys);
                *done = got as u32;
                let got = result?;
                let cut = got.full > got.len;
                let mem = sys.memory();
                if r.flags_out != 0 {
                    mem.write(r.flags_out, &(if cut { net::PARTIAL } else { 0 }).to_le_bytes())?;
                }
                if let Some(from) = got.from
                    && let Err(s) = write_address(mem, from, r.name, r.name_len)
                {
                    return Ok((s, 0));
                }
                self.watched.iter_mut().filter(|w| core::ptr::eq(w.open.as_ptr(), &raw const **open)).for_each(|w| {
                    // O que sobrou volta a ser novidade.
                    w.last &= !event::READ;
                });
                Ok((if cut { status::BUFFER_OVERFLOW } else { FINE }, got.len as u32))
            }
            net::ACCEPT => self.accept(open, s, job, sys),
            _ => Ok((status::INVALID_DEVICE_REQUEST, 0)),
        }
    }

    fn accept(&mut self, open: &Open, s: &Socket, job: &Job, sys: &mut dyn Services) -> Result<(u32, u32), Stop> {
        const FINE: (u32, u32) = (status::SUCCESS, 0);
        let r = &job.request;
        if let Some(into) = &job.into {
            // Quem fechou o soquete não quer mais a conexão.
            let Some(into) = into.upgrade() else { return Ok((status::CANCELLED, 0)) };
            let Ok(to) = socket(&into) else { return Ok((status::OBJECT_TYPE_MISMATCH, 0)) };
            let (id, from) = sys.net().accept(s.id).map_err(again)?;
            sys.net().replace(to.id, id);
            let local = sys.net().local(to.id).unwrap_or(from);
            for (at, a) in [(r.local, local), (r.name, from)] {
                sys.memory().write(at, &transfer::write_address(a, INET6))?;
            }
            return Ok(FINE);
        }
        if let Err(s) = self.table.with(|t| t.room()) {
            return Ok((s, 0));
        }
        let (id, from) = sys.net().accept(s.id).map_err(again)?;
        // Como no Windows, a conexão herda o modo de quem a aceitou.
        let at =
            open.at.with(|p| Position { nonblocking: p.nonblocking, overlapped: p.overlapped, ..Position::default() });
        let h = self.keep(Socket::new(id, true, s.v6), at, false);
        let mem = sys.memory();
        let written = mem.write(job.out.0, &h.to_le_bytes()).map_err(code);
        if let Err(s) = written.and_then(|()| write_address(sys.memory(), from, r.name, r.name_len)) {
            let _ = self.close(h, sys);
            return Ok((s, 0));
        }
        Ok(FINE)
    }

    // ---- WSAEventSelect ----

    /// Entrada: evento, ou zero, e acontecimentos.
    fn watch(&mut self, open: &Arc<Open>, input: u64, sys: &mut dyn Services) -> Res {
        let (event, wanted) = (read_u64(sys.memory(), input)?, read_u64(sys.memory(), input.wrapping_add(8))?);
        let s = socket(open)?;
        open.at.with(|p| p.nonblocking = true);
        let st = sys.net().status(s.id);
        self.watched.retain(|w| !core::ptr::eq(w.open.as_ptr(), &raw const **open));
        if wanted != 0 {
            let event = self.object(event, sys)?;
            self.watched.push(Watched {
                open: Arc::downgrade(open),
                event,
                wanted: wanted as u32,
                last: 0,
                changes: st.changes,
                news: 0,
                errors: [0; 10],
                connected: st.connected,
            });
        }
        self.look(sys);
        Ok(())
    }

    /// Confere os soquetes de `WSAEventSelect` e marca os eventos dos que têm novidades.
    pub fn look(&mut self, sys: &mut dyn Services) {
        let mut fired = Vec::new();
        self.watched.retain_mut(|w| {
            let Some(open) = w.open.upgrade() else { return false };
            let Ok(s) = socket(&open) else { return false };
            let st = sys.net().status(s.id);
            if w.look(s, &st) {
                fired.push(w.event);
            }
            true
        });
        if !fired.is_empty() {
            self.world.with(|w| {
                for id in fired {
                    if let Ok(Object::Event { set, .. }) = w.get(id) {
                        *set = true;
                    }
                }
                w.deliver(sys);
            });
        }
    }

    /// `WSAEnumNetworkEvents`.
    fn events(&mut self, open: &Arc<Open>, input: u64, out: u64, sys: &mut dyn Services) -> Res {
        socket(open)?;
        let event = read_u64(sys.memory(), input)?;
        self.look(sys);
        if event != 0 {
            let id = self.object(event, sys)?;
            self.world.with(|w| match w.get(id)? {
                Object::Event { set, .. } => {
                    *set = false;
                    Ok(())
                }
                _ => Err(status::OBJECT_TYPE_MISMATCH),
            })?;
        }
        let mut words = [0; 11];
        if let Some(w) = self.watched.iter_mut().find(|w| core::ptr::eq(w.open.as_ptr(), &raw const **open)) {
            words[0] = core::mem::take(&mut w.news);
            words[1..].copy_from_slice(&core::mem::take(&mut w.errors));
        }
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        sys.memory().write(out, &bytes).map_err(code)
    }
}

fn again(e: NetError) -> Stop {
    if e == NetError::Again { Stop::Wait } else { Stop::Net(e) }
}

fn poll_all(job: &Job, sys: &mut dyn Services) -> Result<(u32, u32), Stop> {
    let mut hits = Vec::new();
    for (item, open) in &job.watched {
        let found = match open.upgrade() {
            Some(open) => socket(&open).map_or(0, |s| poll_events(s, &sys.net().status(s.id))),
            None => poll::CLOSED,
        } & item.events;
        if found != 0 {
            hits.push((item.socket, found));
        }
    }
    if hits.is_empty() {
        return Err(Stop::Wait);
    }
    let mut b = Vec::new();
    b.extend(0u64.to_le_bytes());
    b.extend((hits.len() as u32).to_le_bytes());
    b.extend([0; 4]);
    for (h, events) in hits {
        b.extend(h.to_le_bytes());
        b.extend(events.to_le_bytes());
        b.extend([0; 4]);
    }
    let n = b.len().min(job.out.1 as usize);
    sys.memory().write(job.out.0, &b[..n])?;
    Ok((status::SUCCESS, n as u32))
}

fn setting(what: u32) -> Option<Setting> {
    Some(match what {
        option::REUSE => Setting::Reuse,
        option::BROADCAST => Setting::Broadcast,
        option::KEEP_ALIVE => Setting::KeepAlive,
        option::NO_DELAY => Setting::NoDelay,
        option::ONLY_V6 => Setting::OnlyV6,
        _ => return None,
    })
}

fn set_option(open: &Open, what: u32, value: u32, sys: &mut dyn Services) -> Res {
    let s = socket(open)?;
    match what {
        option::NONBLOCKING => open.at.with(|p| p.nonblocking = value != 0),
        option::RECEIVE_TIME | option::SEND_TIME => {
            let i = usize::from(what == option::SEND_TIME);
            s.timeouts.with(|t| t[i] = u64::from(value) * 1_000_000);
        }
        _ => sys.net().set(s.id, setting(what).ok_or(status::NOT_SUPPORTED)?, value != 0),
    }
    Ok(())
}

fn get_option(open: &Open, what: u32, sys: &mut dyn Services) -> Result<u32, u32> {
    let s = socket(open)?;
    let time = |i: usize| s.timeouts.with(|t| (t[i] / 1_000_000) as u32);
    if let Some(what) = setting(what) {
        return Ok(sys.net().setting(s.id, what).into());
    }
    Ok(match what {
        option::NONBLOCKING => open.at.with(|p| p.nonblocking).into(),
        option::RECEIVE_TIME => time(0),
        option::SEND_TIME => time(1),
        option::ERROR => sys.net().take_error(s.id).map_or(0, status_of),
        option::STREAM => s.stream.into(),
        option::V6 => s.v6.into(),
        option::LISTENING => sys.net().status(s.id).listening.into(),
        option::WAITING => sys.net().status(s.id).waiting as u32,
        option::CONNECTED => sys.net().status(s.id).connected.into(),
        _ => return Err(status::NOT_SUPPORTED),
    })
}
