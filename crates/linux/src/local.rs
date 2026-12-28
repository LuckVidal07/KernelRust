//! Soquetes locais (`AF_UNIX`): fluxos, pacotes e mensagens soltas entre programas da mesma
//! sandbox, com nome no disco, com nome abstrato ou sem nome, e a passagem de arquivos abertos
//! de um programa a outro.
//!
//! FAT não guarda soquetes. Um nome no disco é um arquivo vazio, que mantém a pasta, as
//! permissões e o `unlink` como em qualquer outro; a ligação entre ele e o soquete só existe na
//! memória, enquanto houver programas da sandbox.

use crate::events::{CLOEXEC, NONBLOCK, Ready};
use crate::files::Table;
use crate::memory::shm;
use crate::signals;
use crate::sockets::{flags, put_option, vector};
use crate::syscall::Errno::{self, *};
use crate::syscall::{LinuxProcess, NS, Res, pair, read_words};
use abi::fs::{FileId, FsError, Info, OpenOptions, path};
use abi::io::{self, Extras, Flight, Kind, LOCAL_CAPACITY, Locked, Open, Position, Received};
use abi::local::{Backlog, Label, Local, Name, Style};
use abi::transfer::Parts;
use abi::{Common, Memory, Services, SyscallRegs};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

pub const LOCAL: u64 = 1;
/// Tamanho de `sockaddr_un`.
const ADDRESS: usize = 110;
/// Arquivos em uma mensagem, como no Linux.
const MAX_FILES: usize = 253;
/// Arquivos enviados e ainda não recebidos, em toda a sandbox.
const MAX_FLYING: usize = 1024;
const MAX_CONTROL: u64 = 64 << 10;
/// Ligações à espera de `accept`.
const MAX_BACKLOG: usize = 4096;
/// Maior mensagem.
const MAX_MESSAGE: usize = LOCAL_CAPACITY - 32;

enum Place {
    Abstract(Name),
    /// O arquivo vazio, mantido aberto para que o número dele não passe a outro.
    File(FileId),
}

struct Bound {
    sandbox: u32,
    style: Style,
    place: Place,
    socket: Weak<Local>,
}

/// Soquetes com nome.
static NAMES: Locked<Vec<Bound>> = Locked::new(Vec::new());
/// Todos os soquetes, para achar os que só existem dentro da própria fila.
static ALL: Locked<Vec<Weak<Local>>> = Locked::new(Vec::new());
/// Arquivos a caminho, por sandbox.
static FLYING: Locked<BTreeMap<u32, Arc<AtomicUsize>>> = Locked::new(BTreeMap::new());

/// Endereço dado por um programa.
enum Address {
    /// Só a família.
    Unnamed,
    Abstract(Name),
    /// Caminho completo, e o nome como o programa o escreveu.
    Path(String, Name),
}

fn read_address(cwd: &str, at: u64, len: u64, mem: &mut dyn Memory) -> Result<Address, Errno> {
    let len = usize::try_from(len as u32).ok().filter(|n| (2..=ADDRESS).contains(n)).ok_or(Inval)?;
    let mut b = [0; ADDRESS];
    mem.read(at, &mut b[..len])?;
    if u64::from(u16::from_le_bytes([b[0], b[1]])) != LOCAL {
        return Err(Inval);
    }
    let name = &b[2..len];
    match name.first() {
        None => Ok(Address::Unnamed),
        Some(0) => Ok(Address::Abstract(name.into())),
        Some(_) => {
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            let text = core::str::from_utf8(&name[..end]).map_err(|_| Inval)?;
            let mut full = name[..end].to_vec();
            full.push(0);
            Ok(Address::Path(path::join(cwd, text), full.into()))
        }
    }
}

/// Escreve um endereço. Sem nome, só a família; sem `family`, nem ela.
fn write_address(mem: &mut dyn Memory, name: Option<&Name>, family: bool, out: u64, len_at: u64) -> Result<(), Errno> {
    if out == 0 {
        return Ok(());
    }
    let mut b = [0; 4];
    mem.read(len_at, &mut b)?;
    let room = u32::from_le_bytes(b);
    if room > i32::MAX as u32 {
        return Err(Inval);
    }
    let mut bytes = Vec::new();
    if family || name.is_some() {
        bytes.extend((LOCAL as u16).to_le_bytes());
        bytes.extend(name.iter().flat_map(|n| n.iter()));
    }
    mem.write(out, &bytes[..bytes.len().min(room as usize)])?;
    mem.write(len_at, &(bytes.len() as u32).to_le_bytes())?;
    Ok(())
}

/// Os arquivos do disco que são nomes de soquetes: o número de cada um e a posição na lista.
fn numbers(sys: &mut dyn Common) -> Vec<(u64, FileId, u32, Weak<Local>)> {
    let list: Vec<_> = NAMES.with(|n| {
        let file = |b: &Bound| match b.place {
            Place::File(id) => Some((id, b.sandbox, b.socket.clone())),
            Place::Abstract(_) => None,
        };
        n.iter().filter_map(file).collect()
    });
    list.into_iter().filter_map(|(id, s, l)| Some((sys.files().info(id).ok()?.id, id, s, l))).collect()
}

/// Este arquivo é o nome de um soquete?
pub fn is_name(info: &Info, sys: &mut dyn Common) -> bool {
    !info.directory && info.size == 0 && numbers(sys).iter().any(|n| n.0 == info.id)
}

/// Esquece os nomes cujos arquivos foram apagados.
pub fn forget_erased(sys: &mut dyn Common) {
    const ERASED: u64 = 1 << 62;
    for (_, id, ..) in numbers(sys).into_iter().filter(|n| n.0 >= ERASED) {
        NAMES.with(|n| n.retain(|b| !matches!(b.place, Place::File(f) if f == id)));
        sys.files().close(id);
    }
}

/// Os programas da sandbox terminaram.
pub fn forget(sandbox: u32, sys: &mut dyn Common) {
    let gone: Vec<_> = NAMES.with(|n| n.extract_if(.., |b| b.sandbox == sandbox).collect());
    for b in gone {
        if let Place::File(id) = b.place {
            sys.files().close(id);
        }
    }
    // Um soquete enviado por ele mesmo se manteria aberto para sempre.
    let left: Vec<_> = ALL.with(|a| {
        a.retain(|l| l.strong_count() > 0);
        a.iter().filter_map(Weak::upgrade).filter(|l| l.sandbox == sandbox).collect()
    });
    for l in left {
        let (input, queue) = l.state.with(|s| {
            let queue: Vec<_> = s.backlog.iter().flat_map(|b| b.queue.iter().cloned()).collect();
            (s.ends.input.clone(), queue)
        });
        let more = queue.iter().filter_map(|l| l.state.with(|s| s.ends.input.clone()));
        let files: Vec<_> = input.into_iter().chain(more).flat_map(|c| c.take_files()).collect();
        files.into_iter().for_each(|f| io::close(f, sys));
    }
    FLYING.with(|f| f.remove(&sandbox));
}

fn create(style: Style, sys: &dyn Services) -> Arc<Local> {
    let l = Local::new(style, sys.life().sandbox);
    ALL.with(|a| {
        if a.len() >= 64 && a.len().is_power_of_two() {
            a.retain(|l| l.strong_count() > 0);
        }
        a.push(Arc::downgrade(&l));
    });
    l
}

fn style_of(kind: u64, protocol: u64) -> Result<Style, Errno> {
    if !matches!(protocol, 0 | LOCAL) {
        return Err(Protonosupport);
    }
    match kind & !(CLOEXEC | NONBLOCK) {
        1 => Ok(Style::Stream),
        // SOCK_RAW vale como SOCK_DGRAM.
        2 | 3 => Ok(Style::Datagrams),
        5 => Ok(Style::Packets),
        _ => Err(Socktnosupport),
    }
}

fn opened(l: Arc<Local>, flags: u64) -> Arc<Open> {
    let at = Position { nonblocking: flags & NONBLOCK != 0, ..Position::default() };
    Open::new(Kind::Local(l), true, true, at)
}

/// O soquete de um endereço. Cada estilo tem os próprios nomes abstratos.
fn find(address: &Address, style: Style, sys: &mut dyn Services) -> Result<Arc<Local>, Errno> {
    let sandbox = sys.life().sandbox;
    let socket = match address {
        Address::Unnamed => return Err(Inval),
        Address::Abstract(name) => NAMES.with(|n| {
            let same = |b: &&Bound| {
                b.sandbox == sandbox && b.style == style && matches!(&b.place, Place::Abstract(a) if a == name)
            };
            n.iter().filter(same).find_map(|b| b.socket.upgrade())
        }),
        Address::Path(path, _) => {
            let number = sys.files().stat(path)?.id;
            numbers(sys).into_iter().find(|n| n.0 == number && n.2 == sandbox).and_then(|n| n.3.upgrade())
        }
    };
    socket.ok_or(Connrefused)
}

fn bind(l: &Arc<Local>, address: Address, sys: &mut dyn Services) -> Res {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let label = l.state.with(|s| s.name.clone());
    if label.with(|n| n.is_some()) {
        return match &address {
            // Pedia um nome qualquer, e já tem um.
            Address::Unnamed => Ok(0),
            Address::Path(path, _) if sys.files().stat(path).is_ok() => Err(Addrinuse),
            _ => Err(Inval),
        };
    }
    let add =
        |place| NAMES.with(|n| n.push(Bound { sandbox: l.sandbox, style: l.style, place, socket: Arc::downgrade(l) }));
    // Os nomes abstratos somem com o soquete.
    let used = |name: &Name| {
        NAMES.with(|n| {
            n.retain(|b| b.socket.strong_count() > 0 || matches!(b.place, Place::File(_)));
            n.iter().any(|b| {
                b.sandbox == l.sandbox && b.style == l.style && matches!(&b.place, Place::Abstract(a) if a == name)
            })
        })
    };
    let name = match address {
        Address::Abstract(name) if used(&name) => return Err(Addrinuse),
        Address::Abstract(name) => {
            add(Place::Abstract(name.clone()));
            name
        }
        Address::Unnamed => loop {
            let name: Name = alloc::format!("\0{:05x}", NEXT.fetch_add(1, Relaxed) & 0xf_ffff).into_bytes().into();
            if !used(&name) {
                add(Place::Abstract(name.clone()));
                break name;
            }
        },
        Address::Path(path, name) => {
            if shm(&path).is_some() || path.starts_with("/dev/") {
                return Err(Acces);
            }
            let options = OpenOptions { create: true, exclusive: true, write: true, ..OpenOptions::default() };
            let id = sys.files().open(&path, options).map_err(|e| match e {
                FsError::Exists | FsError::IsDirectory => Addrinuse,
                e => e.into(),
            })?;
            add(Place::File(id));
            name
        }
    };
    label.with(|n| *n = Some(name));
    Ok(0)
}

/// Situação para `poll`, `select` e `epoll`.
pub fn ready(l: &Local) -> Ready {
    // Como no Linux, só vale a pena avisar de novo quando três quartos estão livres.
    let writable = |c: &io::Channel| !c.has_reader() || c.room() * 4 >= LOCAL_CAPACITY * 3;
    let (ends, changes, target, queue, shut) = l.state.with(|s| {
        let target = s.target.as_ref().and_then(Weak::upgrade);
        (s.ends.clone(), s.changes, target, s.backlog.as_ref().map(|b| b.queue.len()), s.shut)
    });
    let changes = [&ends.input, &ends.output].into_iter().flatten().fold(changes, |n, c| n + c.changes());
    let has_data = |c: &io::Channel| c.available().0 > 0 || c.has_message();
    if let Some(n) = queue {
        let [ended, muted] = shut;
        return Ready { read: n > 0 || ended, ended, closed: ended && muted, changes, ..Ready::default() };
    }
    let Some(input) = ends.input else {
        return Ready { read: shut[0], write: true, ended: shut[0], closed: true, changes, ..Ready::default() };
    };
    let ended = !input.has_writer() || !input.has_reader();
    let (read, broken) = (has_data(&input) || ended, input.is_reset());
    let (write, closed) = match (l.style, &ends.output) {
        (Style::Datagrams, _) => {
            let inbox = target.and_then(|t| t.state.with(|s| s.ends.input.clone()));
            (inbox.is_none_or(|c| c.room() > 0), shut == [true; 2])
        }
        (_, Some(c)) => (writable(c), ended && (shut[1] || !c.has_reader() || !c.has_writer())),
        (_, None) => (true, true),
    };
    Ready { read, write, ended, closed, broken, changes }
}

/// `ioctl(FIONREAD)`.
pub fn available(l: &Local) -> Result<u32, Errno> {
    if l.is_listening() {
        return Err(Inval);
    }
    let input = l.state.with(|s| s.ends.input.clone());
    let (all, first) = input.map_or((0, 0), |c| c.available());
    Ok(if l.style == Style::Datagrams { first } else { all } as u32)
}

impl Table {
    /// `socket(AF_UNIX)`.
    pub fn local_socket(&mut self, kind: u64, protocol: u64, sys: &mut dyn Services) -> Res {
        self.add(opened(create(style_of(kind, protocol)?, sys), kind), kind & CLOEXEC != 0)
    }

    /// `socketpair`.
    pub fn socket_pair(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let (family, kind, protocol, out) = (r.rdi, r.rsi, r.rdx, r.r10);
        if family != LOCAL {
            return Err(if matches!(family, 2 | 10) { Opnotsupp } else { Afnosupport });
        }
        let style = style_of(kind, protocol)?;
        let (a, b) = (create(style, sys), create(style, sys));
        Local::join(&a, &b);
        for l in [&a, &b] {
            l.state.with(|s| s.peer = Some([sys.pid(), 0, 0]));
        }
        self.two([opened(a, kind), opened(b, kind)], kind & CLOEXEC != 0, out, sys)
    }
}

/// Uma leitura terminada.
struct Got {
    len: u64,
    full: u64,
    extras: Extras,
}

impl LinuxProcess {
    /// As chamadas de soquete, e `read` e `write`, em um soquete local.
    pub fn on_local(&mut self, r: &SyscallRegs, open: &Arc<Open>, l: &Arc<Local>, sys: &mut dyn Services) -> Res {
        let (b, c, d) = (r.rsi, r.rdx, r.r10);
        let nonblocking = open.at.with(|p| p.nonblocking);
        let one = || Parts(alloc::vec![(b, c)]);
        match r.rax {
            0 | 19 => {
                let parts = if r.rax == 0 { one() } else { vector(sys.memory(), b, c)? };
                if parts.is_empty() {
                    return Ok(0);
                }
                let got = self.local_receive(l, &parts, 0, nonblocking, sys)?;
                got.extras.files.into_iter().for_each(|f| io::close(f, sys));
                Ok(got.len)
            }
            1 | 20 => {
                let parts = if r.rax == 1 { one() } else { vector(sys.memory(), b, c)? };
                self.local_send(l, &parts, None, Vec::new(), 0, nonblocking, sys)
            }
            42 => self.local_connect(l, b, c, nonblocking, sys),
            43 | 288 => self.local_accept(l, r, nonblocking, sys),
            44 => {
                let to = if r.r8 == 0 { None } else { Some((r.r8, r.r9)) };
                self.local_send(l, &one(), to, Vec::new(), d, nonblocking, sys)
            }
            45 => {
                let got = self.local_receive(l, &one(), d, nonblocking, sys)?;
                got.extras.files.into_iter().for_each(|f| io::close(f, sys));
                write_address(sys.memory(), current(got.extras.from).as_ref(), false, r.r8, r.r9)?;
                Ok(if d & flags::TRUNCATED != 0 { got.full } else { got.len })
            }
            46 => self.local_send_message(l, b, c, nonblocking, sys),
            47 => self.local_receive_message(l, b, c, nonblocking, sys),
            307 => self
                .many(r, nonblocking, sys, |p, at, flags, quick, sys| p.local_send_message(l, at, flags, quick, sys)),
            299 => self.many(r, nonblocking, sys, |p, at, flags, quick, sys| {
                p.local_receive_message(l, at, flags, quick, sys)
            }),
            48 => {
                if b > 2 {
                    return Err(Inval);
                }
                l.shutdown(b != 1, b != 0);
                sys.notify();
                Ok(0)
            }
            49 => {
                let address = read_address(&self.files.cwd, b, c, sys.memory())?;
                bind(l, address, sys)
            }
            50 => {
                if l.style == Style::Datagrams {
                    return Err(Opnotsupp);
                }
                let owner = [sys.pid(), 0, 0];
                l.state.with(|s| {
                    if s.name.with(|n| n.is_none()) || s.connected {
                        return Err(Inval);
                    }
                    let limit = (b as u32 as usize).min(MAX_BACKLOG);
                    s.backlog.get_or_insert(Backlog { limit, queue: VecDeque::new() }).limit = limit;
                    (s.owner, s.peer) = (owner, Some(owner));
                    s.changes += 1;
                    Ok(0)
                })
            }
            51 => {
                let name = l.state.with(|s| s.name.clone()).with(|n| n.clone());
                write_address(sys.memory(), name.as_ref(), true, b, c)?;
                Ok(0)
            }
            52 => {
                let (connected, name) = l.state.with(|s| (s.connected, s.peer_name.clone()));
                if !connected {
                    return Err(Notconn);
                }
                let name = current(name);
                write_address(sys.memory(), name.as_ref(), true, b, c)?;
                Ok(0)
            }
            54 => self.local_set(l, r, sys),
            55 => local_get(l, r, sys.memory()),
            _ => Err(Opnotsupp),
        }
    }

    fn local_connect(&mut self, l: &Arc<Local>, at: u64, len: u64, nonblocking: bool, sys: &mut dyn Services) -> Res {
        let datagrams = l.style == Style::Datagrams;
        if datagrams && len >= 2 {
            let mut family = [0; 2];
            sys.memory().read(at, &mut family)?;
            if family == [0; 2] {
                leave(l, None, sys);
                l.state.with(|s| (s.target, s.peer_name, s.connected) = (None, None, false));
                sys.notify();
                return Ok(0);
            }
        }
        let address = read_address(&self.files.cwd, at, len, sys.memory())?;
        ensure_name(l, sys)?;
        let target = find(&address, l.style, sys)?;
        if target.style != l.style {
            return Err(Prototype);
        }
        if datagrams {
            if !accepts(&target, l) {
                return Err(Perm);
            }
            leave(l, Some(&target), sys);
            let name = target.state.with(|s| s.name.clone());
            l.state.with(|s| {
                (s.target, s.peer_name, s.connected) = (Some(Arc::downgrade(&target)), Some(name), true);
                s.changes += 1;
            });
            sys.notify();
            return Ok(0);
        }
        let (free, owner, credentials, target_name) = target.state.with(|s| {
            let b = s.backlog.as_ref().filter(|_| !s.shut[0]).ok_or(Connrefused)?;
            Ok::<_, Errno>((b.queue.len() <= b.limit, s.owner, s.credentials, s.name.with(|n| n.clone())))
        })?;
        if !free {
            return Err(if nonblocking { Again } else { Blocked });
        }
        let (connected, listening) = l.state.with(|s| (s.connected, s.backlog.is_some()));
        if listening {
            return Err(Inval);
        }
        if connected {
            return Err(Isconn);
        }
        let server = create(l.style, sys);
        Local::join(l, &server);
        let me = [sys.pid(), 0, 0];
        server.state.with(|s| {
            s.name.with(|n| *n = target_name);
            s.peer = Some(me);
            s.credentials = credentials;
        });
        l.state.with(|s| s.peer = Some(owner));
        target.state.with(|s| {
            s.changes += 1;
            if let Some(b) = &mut s.backlog {
                b.queue.push_back(server);
            }
        });
        sys.notify();
        Ok(0)
    }

    fn local_accept(&mut self, l: &Local, r: &SyscallRegs, nonblocking: bool, sys: &mut dyn Services) -> Res {
        let flags = if r.rax == 288 { r.r10 } else { 0 };
        if flags & !(CLOEXEC | NONBLOCK) != 0 {
            return Err(Inval);
        }
        if l.style == Style::Datagrams {
            return Err(Opnotsupp);
        }
        self.files.check_room()?;
        let next = l.state.with(|s| {
            let next = s.backlog.as_mut().ok_or(Inval)?.queue.pop_front();
            if next.is_none() && s.shut[0] && !nonblocking {
                return Err(Inval);
            }
            s.changes += u64::from(next.is_some());
            Ok::<_, Errno>(next)
        })?;
        let Some(next) = next else { return Err(if nonblocking { Again } else { Blocked }) };
        // Pode haver quem espere um lugar na fila.
        sys.notify();
        let name = current(next.state.with(|s| s.peer_name.clone()));
        let fd = self.files.add(opened(next, flags), flags & CLOEXEC != 0)?;
        if let Err(e) = write_address(sys.memory(), name.as_ref(), true, r.rsi, r.rdx) {
            self.files.close(fd, sys)?;
            return Err(e);
        }
        Ok(fd)
    }

    /// Envia tudo, ou uma mensagem inteira. `files` só segue com o primeiro byte.
    #[allow(clippy::too_many_arguments)]
    fn local_send(
        &mut self,
        l: &Arc<Local>,
        parts: &Parts,
        to: Option<(u64, u64)>,
        files: Vec<Arc<Open>>,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Res {
        let from = l.state.with(|s| s.name.clone());
        let mut extras = Extras { files, sender: [sys.pid(), 0, 0], from: Some(from), flight: None };
        let result = self.local_send_with(l, parts, to, &mut extras, flags, nonblocking, sys);
        extras.files.into_iter().for_each(|f| io::close(f, sys));
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn local_send_with(
        &mut self,
        l: &Arc<Local>,
        parts: &Parts,
        to: Option<(u64, u64)>,
        extras: &mut Extras,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Res {
        const RECORD: u64 = 0x80;
        const CONFIRM: u64 = 0x800;
        if flags & !(flags::DONT_WAIT | flags::NO_SIGNAL | flags::MORE | RECORD | CONFIRM) != 0 {
            return Err(Opnotsupp);
        }
        let nonblocking = nonblocking || flags & flags::DONT_WAIT != 0;
        let (output, connected, shut) = l.state.with(|s| (s.ends.output.clone(), s.connected, s.shut));
        let len = parts.len();
        if !extras.files.is_empty() {
            let total = FLYING.with(|f| f.entry(l.sandbox).or_default().clone());
            let count = extras.files.len();
            if total.fetch_add(count, Relaxed) + count > MAX_FLYING {
                total.fetch_sub(count, Relaxed);
                return Err(Toomanyrefs);
            }
            extras.flight = Some(Arc::new(Flight { total, count }));
        }
        if l.style == Style::Stream {
            if to.is_some() {
                return Err(if connected { Isconn } else { Opnotsupp });
            }
            let output = output.ok_or(Notconn)?;
            let mut done = self.threads.of(sys).progress;
            if done > 0 {
                // Já foram, com a primeira parte.
                let sent = core::mem::take(&mut extras.files);
                extras.flight = None;
                sent.into_iter().for_each(|f| io::close(f, sys));
            }
            loop {
                // Mesmo sem nada a enviar, uma ligação fechada é um erro.
                if done >= len && (len > 0 || output.has_reader() && output.has_writer() && !shut[1]) {
                    return Ok(done);
                }
                let data = match parts.gather(sys.memory(), done) {
                    Ok(data) => data,
                    Err(_) if done > 0 => return Ok(done),
                    Err(e) => return Err(e.into()),
                };
                let sent = if shut[1] { None } else { output.send(&data, extras) };
                match sent {
                    None if done > 0 => return Ok(done),
                    None => {
                        if flags & flags::NO_SIGNAL == 0 {
                            self.raise(signals::PIPE, sys);
                        }
                        return Err(Pipe);
                    }
                    Some(0) if !nonblocking => {
                        self.threads.of(sys).progress = done;
                        return Err(Blocked);
                    }
                    Some(0) => return if done > 0 { Ok(done) } else { Err(Again) },
                    Some(n) => {
                        done += n as u64;
                        sys.notify();
                    }
                }
            }
        }
        // A ordem dos erros é a do Linux: o endereço, o tamanho, um erro que ficou
        // para trás, a direção encerrada, os dados e só então o destino.
        let reset = |l: &Local| l.state.with(|s| s.ends.input.clone()).is_some_and(|c| c.take_reset());
        if l.style == Style::Packets && reset(l) {
            return Err(Connreset);
        }
        let to = match to {
            Some((at, n)) if l.style == Style::Datagrams => Some(read_address(&self.files.cwd, at, n, sys.memory())?),
            _ if l.style == Style::Packets && !connected => return Err(Notconn),
            _ => None,
        };
        ensure_name(l, sys)?;
        if len > MAX_MESSAGE as u64 {
            return Err(Msgsize);
        }
        if l.style == Style::Datagrams {
            if reset(l) {
                return Err(Connreset);
            }
            if shut[1] {
                return Err(Pipe);
            }
        }
        let mut data = Vec::new();
        while (data.len() as u64) < len {
            data.extend(parts.gather(sys.memory(), data.len() as u64)?);
        }
        let output = if l.style == Style::Packets {
            output.ok_or(Notconn)?
        } else {
            let target = match to {
                Some(address) => find(&address, l.style, sys)?,
                None => {
                    let target = l.state.with(|s| s.target.clone()).ok_or(Notconn)?;
                    target.upgrade().ok_or_else(|| {
                        leave(l, None, sys);
                        l.state.with(|s| (s.target, s.peer_name, s.connected) = (None, None, false));
                        Connrefused
                    })?
                }
            };
            if target.style != l.style {
                return Err(Prototype);
            }
            if !accepts(&target, l) {
                return Err(Perm);
            }
            target.state.with(|s| s.ends.input.clone()).ok_or(Connrefused)?
        };
        if shut[1] || !output.has_reader() || !output.has_writer() {
            return Err(Pipe);
        }
        // Uma mensagem vazia também devolve zero quando não há lugar.
        if output.room() < data.len().max(1) {
            return Err(if nonblocking { Again } else { Blocked });
        }
        output.send(&data, extras).ok_or(Pipe)?;
        sys.notify();
        Ok(len)
    }

    fn local_receive(
        &mut self,
        l: &Local,
        parts: &Parts,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Result<Got, Errno> {
        use flags::*;
        if flags & ERRORS != 0 {
            return Err(Again);
        }
        if flags & !(PEEK | TRUNCATED | DONT_WAIT | WAIT_ALL | NO_SIGNAL | CLOEXEC) != 0 {
            return Err(Opnotsupp);
        }
        let nonblocking = nonblocking || flags & DONT_WAIT != 0;
        let (input, by_sender) = l.state.with(|s| (s.ends.input.clone(), s.credentials));
        let stream = l.style == Style::Stream;
        let input = input.ok_or(if stream { Inval } else { Notconn })?;
        let (keep, len) = (flags & PEEK != 0, parts.len());
        let before = self.threads.of(sys).progress;
        if !stream && input.take_reset() {
            return Err(Connreset);
        }
        let mut got = Got { len: before, full: before, extras: Extras::default() };
        loop {
            // Com `keep`, o que já foi visto continua na fila.
            let skip = if keep { got.len as usize } else { 0 };
            let want = (len - got.len).min(LOCAL_CAPACITY as u64) as usize;
            match input.receive(want, skip, keep, by_sender) {
                Received::Data { data, full, extras, last } => {
                    let written = parts.scatter(sys.memory(), got.len, &data);
                    if !keep {
                        sys.notify();
                    }
                    if got.extras.from.is_none() {
                        got.extras = extras;
                    } else {
                        got.extras.files.extend(extras.files);
                    }
                    if let Err(e) = written {
                        got.extras.files.into_iter().for_each(|f| io::close(f, sys));
                        return Err(e.into());
                    }
                    got.len += data.len() as u64;
                    got.full = if stream { got.len } else { full as u64 };
                    if !stream || last || flags & WAIT_ALL == 0 || got.len >= len {
                        return Ok(got);
                    }
                }
                Received::Empty if !nonblocking => {
                    self.threads.of(sys).progress = if keep { 0 } else { got.len };
                    return Err(Blocked);
                }
                Received::Closed if l.style == Style::Datagrams && nonblocking => return Err(Again),
                Received::Empty if got.len == 0 => return Err(Again),
                Received::Reset if got.len == 0 => return Err(Connreset),
                _ => return Ok(got),
            }
        }
    }

    fn local_send_message(
        &mut self,
        l: &Arc<Local>,
        at: u64,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Res {
        let [name, name_len, iov, count, control, control_len] = read_words(sys.memory(), at)?;
        let parts = vector(sys.memory(), iov, count)?;
        let to = (name != 0 && name_len as u32 != 0).then_some((name, name_len));
        if l.style == Style::Packets {
            let (input, connected) = l.state.with(|s| (s.ends.input.clone(), s.ends.output.is_some()));
            if input.is_some_and(|c| c.take_reset()) {
                return Err(Connreset);
            }
            if !connected {
                return Err(Notconn);
            }
        }
        let files = if control_len == 0 { Vec::new() } else { self.attachments(control, control_len, sys)? };
        self.local_send(l, &parts, to, files, flags, nonblocking, sys)
    }

    /// Lê os dados extras de `sendmsg`: descritores a enviar e a identidade de quem envia,
    /// que só pode ser a verdadeira.
    fn attachments(&mut self, at: u64, len: u64, sys: &mut dyn Services) -> Result<Vec<Arc<Open>>, Errno> {
        const HEADER: usize = 16;
        if len > MAX_CONTROL {
            return Err(Nobufs);
        }
        let mut b = alloc::vec![0; len as usize];
        sys.memory().read(at, &mut b)?;
        let word = |i: usize| u32::from_le_bytes(core::array::from_fn(|k| b[i + k]));
        let (mut pos, mut files) = (0, Vec::new());
        while b.len() - pos >= HEADER {
            let size = u64::from(word(pos)) | u64::from(word(pos + 4)) << 32;
            let size = usize::try_from(size).ok().filter(|&s| s >= HEADER && s <= b.len() - pos).ok_or(Inval)?;
            let body = pos + HEADER..pos + size;
            match (word(pos + 8), word(pos + 12)) {
                (1, 1) => {
                    if files.len() + body.len() / 4 > MAX_FILES {
                        return Err(Inval);
                    }
                    for i in body.step_by(4).take((size - HEADER) / 4) {
                        files.push(self.files.open(word(i).into())?.clone());
                    }
                }
                (1, 2) if body.len() == 12 => {
                    let i = body.start;
                    if [word(i), word(i + 4), word(i + 8)] != [sys.pid(), 0, 0] {
                        return Err(Perm);
                    }
                }
                (1, _) => return Err(Inval),
                _ => {}
            }
            pos = (pos + size).next_multiple_of(8).min(b.len());
        }
        Ok(files)
    }

    fn local_receive_message(
        &mut self,
        l: &Local,
        at: u64,
        flags: u64,
        nonblocking: bool,
        sys: &mut dyn Services,
    ) -> Res {
        let [name, _, iov, count, control, room] = read_words(sys.memory(), at)?;
        let parts = vector(sys.memory(), iov, count)?;
        let got = self.local_receive(l, &parts, flags, nonblocking, sys)?;
        let mut marks = flags & flags::CLOEXEC;
        if got.full > got.len {
            marks |= flags::TRUNCATED;
        }
        let from = current(got.extras.from.clone());
        let show = l.state.with(|s| s.credentials) && (l.style == Style::Stream || got.extras.from.is_some());
        let room = if control == 0 { 0 } else { room.min(MAX_CONTROL) as usize };
        let (extra, whole) = self.unpack(got.extras, show, room, flags & flags::CLOEXEC != 0, sys);
        if !whole {
            marks |= flags::CONTROL_CUT;
        }
        let mem = sys.memory();
        write_address(mem, from.as_ref(), false, name, at + 8)?;
        mem.write(control, &extra)?;
        mem.write(at + 40, &(extra.len() as u64).to_le_bytes())?;
        mem.write(at + 48, &(marks as u32).to_le_bytes())?;
        Ok(if flags & flags::TRUNCATED != 0 { got.full } else { got.len })
    }

    /// Monta os dados extras de `recvmsg` em até `room` bytes, já com os descritores novos, e
    /// diz se coube tudo. O que não coube é fechado.
    fn unpack(
        &mut self,
        extras: Extras,
        credentials: bool,
        room: usize,
        cloexec: bool,
        sys: &mut dyn Services,
    ) -> (Vec<u8>, bool) {
        const HEADER: usize = 16;
        let (mut out, mut whole) = (Vec::new(), true);
        let add = |kind: u32, body: &[u8], fits: usize, out: &mut Vec<u8>| {
            out.extend(((HEADER + body.len()) as u64).to_le_bytes());
            out.extend(1u32.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(body);
            out.resize(out.len().next_multiple_of(8).min(fits), 0);
        };
        if credentials {
            let body: Vec<u8> = extras.sender.into_iter().flat_map(u32::to_le_bytes).collect();
            let fits = room.saturating_sub(HEADER).min(body.len());
            whole = fits == body.len();
            if room >= HEADER {
                add(2, &body[..fits], room, &mut out);
            }
        }
        if !extras.files.is_empty() {
            let most = room.saturating_sub(out.len()).saturating_sub(HEADER) / 4;
            let mut body = Vec::new();
            for f in extras.files {
                if body.len() / 4 < most && self.files.check_room().is_ok() {
                    if let Ok(fd) = self.files.add(f, cloexec) {
                        body.extend((fd as u32).to_le_bytes());
                    }
                } else {
                    whole = false;
                    io::close(f, sys);
                }
            }
            if !body.is_empty() {
                add(1, &body, room, &mut out);
            }
        }
        (out, whole)
    }

    fn local_set(&mut self, l: &Local, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let (level, name, at, len) = (r.rsi, r.rdx, r.r10, r.r8);
        if level != 1 {
            return Err(Opnotsupp);
        }
        if let 20 | 21 = name {
            if len < 16 {
                return Err(Inval);
            }
            let ns = Self::timespec(at, 1_000_000, sys)?.ok_or(Fault)?;
            l.timeouts.with(|t| t[(name - 20) as usize] = ns);
            return Ok(0);
        }
        if len < 4 {
            return Err(Inval);
        }
        let mut b = [0; 4];
        sys.memory().read(at, &mut b)?;
        match name {
            16 => l.state.with(|s| s.credentials = b != [0; 4]),
            // Endereço repetido, difusão, tamanho das filas, vigia, prioridade e espera ao
            // fechar não mudam nada aqui.
            2 | 6 | 7 | 8 | 9 | 10 | 12 | 13 | 15 => {}
            _ => return Err(Noprotoopt),
        }
        Ok(0)
    }
}

/// Quem mostra a identidade dos programas precisa de um nome, e ganha um se não o tem.
fn ensure_name(l: &Arc<Local>, sys: &mut dyn Services) -> Result<(), Errno> {
    let missing = l.state.with(|s| s.credentials && s.name.with(|n| n.is_none()));
    if missing {
        bind(l, Address::Unnamed, sys)?;
    }
    Ok(())
}

/// Um soquete de mensagens soltas troca de par: o que o anterior mandou se perde, e ele é
/// avisado.
fn leave(l: &Arc<Local>, new: Option<&Arc<Local>>, sys: &mut dyn Services) {
    let (old, inbox) = l.state.with(|s| (s.target.clone(), s.ends.input.clone()));
    let Some(old) = old else { return };
    if new.is_some_and(|n| core::ptr::eq(old.as_ptr(), &**n)) {
        return;
    }
    // Sem mensagens perdidas, não há o que avisar.
    let Some(inbox) = inbox.filter(|c| c.has_message()) else { return };
    let files = inbox.clear();
    files.into_iter().for_each(|f| io::close(f, sys));
    if let Some(old) = old.upgrade() {
        old.state.with(|s| {
            if let (Some(t), Some(c)) = (&s.target, &s.ends.input)
                && core::ptr::eq(t.as_ptr(), &**l)
            {
                c.reset();
            }
        });
    }
}

/// O nome que um soquete tem agora.
fn current(label: Option<Label>) -> Option<Name> {
    label.and_then(|l| l.with(|n| n.clone()))
}

/// `target` recebe mensagens soltas de `from`? Se já tem um par, só dele.
fn accepts(target: &Arc<Local>, from: &Arc<Local>) -> bool {
    target.state.with(|s| s.target.as_ref().is_none_or(|t| core::ptr::eq(t.as_ptr(), &**from)))
}

fn local_get(l: &Local, r: &SyscallRegs, mem: &mut dyn Memory) -> Res {
    if r.rsi != 1 {
        return Err(Opnotsupp);
    }
    let value = match r.rdx {
        20 | 21 => {
            let ns = l.timeouts.with(|t| t[(r.rdx - 20) as usize]);
            pair(ns / NS, ns % NS / 1000).to_vec()
        }
        13 => alloc::vec![0; 8],
        17 => {
            let peer = l.state.with(|s| s.peer).unwrap_or([0, u32::MAX, u32::MAX]);
            peer.into_iter().flat_map(u32::to_le_bytes).collect()
        }
        name => {
            let v = match name {
                3 => match l.style {
                    Style::Stream => 1,
                    Style::Datagrams => 2,
                    Style::Packets => 5,
                },
                4 => {
                    let input = l.state.with(|s| s.ends.input.clone());
                    if input.is_some_and(|c| c.take_reset()) { Connreset as u32 } else { 0 }
                }
                7 | 8 => LOCAL_CAPACITY as u32,
                2 | 6 | 9 | 10 | 12 | 15 | 38 => 0,
                16 => l.state.with(|s| s.credentials).into(),
                18 | 39 => 1,
                30 => l.is_listening().into(),
                _ => return Err(Noprotoopt),
            };
            v.to_le_bytes().to_vec()
        }
    };
    put_option(&value, r.r10, r.r8, mem)
}
