//! A rede do computador: liga a placa à pilha TCP/IP e atende os programas.
//!
//! Sem interrupções: a rede anda a cada tique, quando um programa a usa e enquanto não há
//! nada para fazer. Nada aqui roda dentro de uma interrupção que tenha parado o kernel, e
//! nada cede a vez com a pilha em uso.

use crate::arch::{cpu, timer};
use crate::disk::{self, Shared};
use crate::process;
use crate::realtek::Card;
use crate::sandbox::Sandbox;
use abi::io::Locked;
use abi::net::{IpAddr, NetError, Network, Received, Setting, SocketAddr, SocketId, Status};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use fs::Files;
use net::Stack;

struct State {
    stack: Stack,
    card: Option<Card>,
    linked: bool,
    /// Tique em que o cabo foi conferido.
    checked: u64,
}

static STATE: Locked<Option<State>> = Locked::new(None);
/// Último tique em que passou algo pelo cabo.
static ACTIVE: AtomicU64 = AtomicU64::new(0);
/// Falta contar aos programas quem resolve nomes.
static CHANGED: AtomicBool = AtomicBool::new(true);

fn random() -> u64 {
    let mut b = [0; 8];
    if cpu::random(&mut b) {
        return u64::from_le_bytes(b);
    }
    // Sem fonte no processador, resta o relógio dele. É previsível para quem está perto.
    static LAST: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    let mut x = LAST.load(Ordering::Relaxed) ^ cpu::cycles();
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    LAST.store(x, Ordering::Relaxed);
    x
}

fn with<R>(f: impl FnOnce(&mut Stack) -> R) -> R {
    STATE.with(|s| f(&mut s.as_mut().expect("rede não iniciada").stack))
}

/// Procura a placa. Devolve o modelo dela.
pub fn init() -> Option<&'static str> {
    let mut stack = Stack::new(random);
    let card = Card::find();
    if let Some(c) = &card {
        stack.attach(c.mac);
    }
    let model = card.as_ref().map(|c| c.model);
    let linked = card.as_ref().is_some_and(Card::linked);
    STATE.with(|s| *s = Some(State { stack, card, linked, checked: 0 }));
    model
}

/// Faz a rede andar. `true` se algum programa tem novidades.
pub fn poll() -> bool {
    let now = timer::ticks();
    let news = STATE.with(|s| {
        let Some(State { stack, card, linked, checked }) = s else { return false };
        let mut moved = 0;
        if let Some(c) = card {
            if now >= *checked + timer::HZ / 2 {
                *checked = now;
                let on = c.linked();
                if on && !*linked {
                    stack.plugged();
                }
                *linked = on;
            }
            moved = c.receive(|f| stack.receive(f));
        }
        let news = stack.poll(timer::uptime_ns());
        if let Some(c) = card {
            stack.transmit(|f| {
                moved += 1;
                c.send(f)
            });
        }
        if stack.changed() {
            CHANGED.store(true, Ordering::Relaxed);
        }
        if moved > 0 {
            ACTIVE.store(now, Ordering::Relaxed);
        }
        news
    });
    if news {
        process::notify();
    }
    news
}

/// Há conversa em andamento? Então vale mais consultar a placa sem parar que dormir até o
/// próximo tique.
pub fn hot() -> bool {
    timer::ticks() < ACTIVE.load(Ordering::Relaxed) + 3
        && STATE.with(|s| s.as_ref().is_some_and(|s| s.card.is_some() && s.stack.busy()))
}

/// Trabalho que pode esperar o disco: deixa em `/etc` o que os programas Linux procuram.
pub fn update() {
    if !CHANGED.swap(false, Ordering::Relaxed) {
        return;
    }
    let _ = Shared.create_dir("/etc");
    if Shared.stat("/etc/hosts").is_err() {
        let _ = disk::write_file("/etc/hosts", b"127.0.0.1 localhost\n::1 localhost\n");
    }
    let Some(settings) = with(|s| s.settings().cloned()) else { return };
    if let Some((ip, len)) = settings.address {
        crate::log!("rede: endereço {ip}/{len}, roteador {:?}, nomes {:?}", settings.router, settings.servers);
    }
    let mut text = String::new();
    for s in &settings.servers {
        let _ = writeln!(text, "nameserver {s}");
    }
    let _ = disk::write_file("/etc/resolv.conf", text.as_bytes());
}

/// A rede como um programa a vê: sem permissão, só ele mesmo e os da mesma sandbox.
pub struct View {
    space: u32,
    sandbox: Option<Arc<Sandbox>>,
}

impl View {
    pub fn new(sandbox: Option<&Arc<Sandbox>>) -> Self {
        Self { space: sandbox.filter(|s| !s.network).map_or(0, |s| s.number), sandbox: sandbox.cloned() }
    }
    fn note<T>(&self, r: Result<T, NetError>) -> Result<T, NetError> {
        if let (Err(NetError::Denied), Some(s)) = (&r, &self.sandbox)
            && self.space != 0
        {
            s.wanted_network.store(true, Ordering::Relaxed);
        }
        r
    }
}

impl Network for View {
    fn open(&mut self, stream: bool, v6: bool) -> Result<SocketId, NetError> {
        with(|s| s.open(self.space, stream, v6))
    }
    fn close(&mut self, id: SocketId) {
        with(|s| s.close(id));
        poll();
    }
    fn bind(&mut self, id: SocketId, at: SocketAddr) -> Result<(), NetError> {
        self.note(with(|s| s.bind(id, at)))
    }
    fn listen(&mut self, id: SocketId, backlog: usize) -> Result<(), NetError> {
        with(|s| s.listen(id, backlog))
    }
    fn accept(&mut self, id: SocketId) -> Result<(SocketId, SocketAddr), NetError> {
        with(|s| s.accept(id))
    }
    fn connect(&mut self, id: SocketId, to: Option<SocketAddr>) -> Result<(), NetError> {
        let r = with(|s| s.connect(id, to));
        if r == Err(NetError::InProgress) {
            poll();
        }
        self.note(r)
    }
    fn send(&mut self, id: SocketId, data: &[u8], to: Option<SocketAddr>) -> Result<usize, NetError> {
        let r = with(|s| s.send(id, data, to));
        poll();
        self.note(r)
    }
    fn receive(&mut self, id: SocketId, buf: &mut [u8], keep: bool) -> Result<Received, NetError> {
        with(|s| s.receive_from(id, buf, keep))
    }
    fn shutdown(&mut self, id: SocketId, read: bool, write: bool) -> Result<(), NetError> {
        let r = with(|s| s.shutdown(id, read, write));
        poll();
        r
    }
    fn replace(&mut self, id: SocketId, new: SocketId) {
        with(|s| s.replace(id, new));
    }
    fn status(&mut self, id: SocketId) -> Status {
        with(|s| s.status(id))
    }
    fn local(&mut self, id: SocketId) -> Option<SocketAddr> {
        with(|s| s.local(id))
    }
    fn peer(&mut self, id: SocketId) -> Option<SocketAddr> {
        with(|s| s.peer(id))
    }
    fn take_error(&mut self, id: SocketId) -> Option<NetError> {
        with(|s| s.take_error(id))
    }
    fn setting(&mut self, id: SocketId, what: Setting) -> bool {
        with(|s| s.setting(id, what))
    }
    fn set(&mut self, id: SocketId, what: Setting, on: bool) {
        with(|s| s.set(id, what, on));
    }
    fn resolve(&mut self, name: &str, v6: bool) -> Result<Vec<IpAddr>, NetError> {
        let r = with(|s| s.resolve(self.space, name, v6));
        if r == Err(NetError::Again) {
            poll();
        }
        self.note(r)
    }
}

/// O console pergunta um endereço e espera por ele.
pub fn resolve(name: &str) -> Result<IpAddr, NetError> {
    let mut found = Err(NetError::TimedOut);
    process::pause(10 * timer::HZ, || {
        found = with(|s| s.resolve(0, name, false)).map(|a| a[0]);
        found != Err(NetError::Again)
    });
    found
}

/// Tempo de ida e volta até um computador, em tiques de 10 ms.
pub fn ping(to: IpAddr) -> Result<u64, NetError> {
    let start = timer::ticks();
    let p = with(|s| s.ping(to))?;
    ACTIVE.store(start, Ordering::Relaxed);
    let ok = process::pause(3 * timer::HZ, || with(|s| s.pong(&p)));
    with(|s| s.end_ping(p));
    if ok { Ok(timer::ticks() - start) } else { Err(NetError::TimedOut) }
}

/// Há uma placa com cabo?
pub fn linked() -> bool {
    STATE.with(|s| s.as_ref().is_some_and(|s| s.linked))
}

/// O roteador, depois de esperar que ele dê um endereço.
pub fn router() -> Result<IpAddr, NetError> {
    let get = || with(|s| s.settings().and_then(|s| s.router));
    process::pause(10 * timer::HZ, || get().is_some());
    get().map(IpAddr::V4).ok_or(NetError::TimedOut)
}

/// Linhas que descrevem a rede.
pub fn describe() -> Vec<String> {
    let mut out = Vec::new();
    STATE.with(|s| {
        let Some(s) = s else { return };
        let Some(c) = &s.card else {
            out.push("Nenhuma placa de rede conhecida. Programas só conversam entre si.".into());
            return;
        };
        let [a, b, c1, d, e, f] = c.mac;
        out.push(alloc::format!("Placa      {}, {a:02x}:{b:02x}:{c1:02x}:{d:02x}:{e:02x}:{f:02x}", c.model));
        out.push(alloc::format!("Cabo       {}", if s.linked { "ligado" } else { "sem sinal" }));
        let Some(n) = s.stack.settings() else { return };
        match n.address {
            Some((ip, len)) => out.push(alloc::format!("Endereço   {ip}/{len}")),
            None => out.push("Endereço   nenhum ainda, pedindo ao roteador".into()),
        }
        for ip in s.stack.addresses_v6() {
            out.push(alloc::format!("Endereço   {ip}"));
        }
        if let Some(r) = n.router {
            out.push(alloc::format!("Roteador   {r}"));
        }
        for s in &n.servers {
            out.push(alloc::format!("Nomes      {s}"));
        }
    });
    out
}
