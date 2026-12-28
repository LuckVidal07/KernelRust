//! Rede do kernel: soquetes como os programas os esperam, sobre a pilha TCP/IP `smoltcp`.
//!
//! Aqui não há nada que dependa do kernel, para poder testar à parte. Quem usa entrega os
//! quadros que chegaram, chama `poll` e leva os que devem sair.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod link;
mod side;

pub use abi::net::{IpAddr, NetError, Received, Setting, SocketAddr, SocketId, Status};
pub use link::FRAME;

use NetError::*;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, Ipv6Addr};
use side::Side;
use smoltcp::iface::SocketHandle;
use smoltcp::socket::dns::{self, GetQueryResultError};
use smoltcp::socket::{dhcpv4, icmp, tcp, udp};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{DnsQueryType, Icmpv4Packet, Icmpv4Repr, IpAddress, IpCidr, IpEndpoint, IpListenEndpoint};

type Res<T> = Result<T, NetError>;

/// Soquetes TCP e UDP de um grupo de programas, contando os que ainda se despedem.
const MOST_PER_SPACE: usize = 256;
const MOST: usize = 1024;
const MOST_WAITING: usize = 128;
/// Memória de uma conexão que um programa pediu e de uma que ele recebeu.
const ASKED: (usize, usize) = (256 << 10, 128 << 10);
const GIVEN: (usize, usize) = (64 << 10, 64 << 10);
const DATAGRAMS: usize = 64;
const DATAGRAM_BYTES: usize = 128 << 10;
/// Maior mensagem UDP que passa por um cabo, partida em pedaços.
const LARGEST_OUTSIDE: usize = 4096 - 28;
const LARGEST: usize = 65507;
/// Pacotes tratados em uma chamada de `poll`.
const BURST: usize = 1024;
const CONNECT_TIME: Duration = Duration::from_secs(60);
/// Sem confirmação do que foi enviado, a conexão é dada como perdida.
const SILENCE: Duration = Duration::from_secs(300);
/// Tempo para uma conexão fechada pelo programa entregar o resto e se despedir.
const FAREWELL: Duration = Duration::from_secs(60);
/// Por quanto tempo vale a resposta sobre um nome.
const NAME_TIME: Duration = Duration::from_secs(30);
const MOST_NAMES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Where {
    Cable,
    /// Um grupo de programas só alcança a si mesmo. O zero é o dos que têm permissão.
    Local(u32),
}

type Handle = (Where, SocketHandle);

enum Kind {
    /// TCP ainda sem uso.
    Idle,
    Connecting {
        h: Handle,
        since: Instant,
    },
    Open {
        h: Handle,
        no_read: bool,
        /// O fim da conexão já foi contado ao programa.
        told: bool,
    },
    Listening {
        waiting: Vec<Handle>,
        ready: VecDeque<Handle>,
        backlog: usize,
    },
    Datagram {
        handles: Vec<Handle>,
        no_read: bool,
        no_write: bool,
    },
}

/// O que já foi visto de um soquete, para saber quando algo novo acontece.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Seen {
    waiting: usize,
    ready: usize,
    write: bool,
    ended: bool,
    closed: bool,
    failed: bool,
}

struct Entry {
    space: u32,
    v6: bool,
    only_v6: bool,
    reuse: bool,
    broadcast: bool,
    no_delay: bool,
    keep_alive: bool,
    local: Option<SocketAddr>,
    peer: Option<SocketAddr>,
    error: Option<NetError>,
    kind: Kind,
    /// Uma escrita não coube: avisar quando couber.
    full: bool,
    seen: Seen,
    changes: u64,
}

enum Name {
    Asked(dns::QueryHandle),
    Known(Res<Vec<IpAddr>>, Instant),
}

/// Configuração recebida da rede.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub address: Option<(Ipv4Addr, u8)>,
    pub router: Option<Ipv4Addr>,
    pub servers: Vec<Ipv4Addr>,
}

struct Cable {
    /// `None` se o endereço foi escolhido à mão.
    dhcp: Option<SocketHandle>,
    dns: SocketHandle,
    settings: Settings,
}

pub struct Stack {
    random: fn() -> u64,
    now: Instant,
    sides: BTreeMap<Where, Side>,
    cable: Option<Cable>,
    entries: BTreeMap<u32, Entry>,
    last: u32,
    /// Conexões que o programa já largou, até quando.
    leaving: Vec<(Handle, Instant)>,
    names: Vec<(String, bool, Name)>,
    /// A configuração mudou desde a última consulta.
    fresh: bool,
    /// Última porta escolhida para um soquete.
    port: u16,
    /// Perguntas de `ping` ainda não encerradas.
    pings: usize,
}

fn from_ip(a: IpAddress) -> IpAddr {
    match a {
        IpAddress::Ipv4(a) => a.into(),
        IpAddress::Ipv6(a) => a.into(),
    }
}
fn from_end(e: IpEndpoint) -> SocketAddr {
    SocketAddr::new(from_ip(e.addr), e.port)
}
fn to_end(a: SocketAddr) -> IpEndpoint {
    IpEndpoint::new(a.ip().into(), a.port())
}
/// Como um soquete IPv6 vê um endereço IPv4.
fn widen(a: SocketAddr, v6: bool) -> SocketAddr {
    match a.ip() {
        IpAddr::V4(ip) if v6 => SocketAddr::new(ip.to_ipv6_mapped().into(), a.port()),
        _ => a,
    }
}
fn any(v6: bool) -> IpAddr {
    if v6 { Ipv6Addr::UNSPECIFIED.into() } else { Ipv4Addr::UNSPECIFIED.into() }
}

fn room(len: usize) -> Res<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| NoMemory)?;
    v.resize(len, 0);
    Ok(v)
}

impl Entry {
    fn new(space: u32, stream: bool, v6: bool) -> Self {
        let kind =
            if stream { Kind::Idle } else { Kind::Datagram { handles: Vec::new(), no_read: false, no_write: false } };
        Self {
            space,
            v6,
            only_v6: false,
            reuse: false,
            broadcast: false,
            no_delay: false,
            keep_alive: false,
            local: None,
            peer: None,
            error: None,
            kind,
            full: false,
            seen: Seen::default(),
            changes: 0,
        }
    }
    fn stream(&self) -> bool {
        !matches!(self.kind, Kind::Datagram { .. })
    }
    /// Endereço como a pilha o usa, se for de uma família que este soquete aceita.
    fn narrow(&self, a: SocketAddr) -> Res<SocketAddr> {
        match (self.v6, a.ip()) {
            (false, IpAddr::V4(_)) => Ok(a),
            (true, IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
                Some(_) if self.only_v6 => Err(Unreachable),
                Some(v4) => Ok(SocketAddr::new(v4.into(), a.port())),
                None => Ok(a),
            },
            _ => Err(WrongFamily),
        }
    }
    /// Aceita pacotes vindos deste endereço?
    fn accepts(&self, from: IpAddress) -> bool {
        match from {
            IpAddress::Ipv4(_) => !self.v6 || !self.only_v6,
            IpAddress::Ipv6(_) => self.v6,
        }
    }
    fn handles(&self) -> Vec<Handle> {
        match &self.kind {
            Kind::Idle => Vec::new(),
            Kind::Connecting { h, .. } | Kind::Open { h, .. } => alloc::vec![*h],
            Kind::Listening { waiting, ready, .. } => waiting.iter().chain(ready).copied().collect(),
            Kind::Datagram { handles, .. } => handles.clone(),
        }
    }
}

impl Stack {
    /// `random` deve ser imprevisível: dela dependem as portas e os números das conexões.
    pub fn new(random: fn() -> u64) -> Self {
        Self {
            port: random() as u16,
            pings: 0,
            random,
            now: Instant::ZERO,
            sides: BTreeMap::new(),
            cable: None,
            entries: BTreeMap::new(),
            last: 0,
            leaving: Vec::new(),
            names: Vec::new(),
            fresh: false,
        }
    }

    /// Passa a usar uma placa, que pede um endereço à rede assim que houver cabo.
    pub fn attach(&mut self, mac: [u8; 6]) {
        let mut side = Side::cable(mac, (self.random)(), self.now);
        let dhcp = side.sockets.add(dhcpv4::Socket::new());
        let dns = side.sockets.add(dns::Socket::new(&[], Vec::new()));
        self.sides.insert(Where::Cable, side);
        self.cable = Some(Cable { dhcp: Some(dhcp), dns, settings: Settings::default() });
    }

    /// O cabo foi ligado de novo, talvez em outra rede.
    pub fn plugged(&mut self) {
        if let (Some(c), Some(side)) = (&self.cable, self.sides.get_mut(&Where::Cable))
            && let Some(dhcp) = c.dhcp
        {
            side.sockets.get_mut::<dhcpv4::Socket>(dhcp).reset();
        }
    }

    /// Usa um endereço fixo em vez de pedir um à rede.
    pub fn configure(&mut self, settings: Settings) {
        if let (Some(c), Some(side)) = (&mut self.cable, self.sides.get_mut(&Where::Cable))
            && let Some(dhcp) = c.dhcp.take()
        {
            side.sockets.remove(dhcp);
        }
        self.apply(settings);
    }

    pub fn receive(&mut self, frame: &[u8]) {
        if let Some(side) = self.sides.get_mut(&Where::Cable) {
            side.link.receive(frame);
        }
    }

    /// Entrega os quadros que devem sair, até `send` não aceitar mais.
    pub fn transmit(&mut self, mut send: impl FnMut(&[u8]) -> bool) {
        let Some(side) = self.sides.get_mut(&Where::Cable) else { return };
        while let Some(frame) = side.link.outgoing.front() {
            if !send(frame) {
                break;
            }
            side.link.outgoing.pop_front();
        }
    }

    pub fn settings(&self) -> Option<&Settings> {
        self.cable.as_ref().map(|c| &c.settings)
    }
    /// Endereços IPv6 da placa.
    pub fn addresses_v6(&self) -> Vec<Ipv6Addr> {
        let side = self.sides.get(&Where::Cable);
        let all = side.into_iter().flat_map(|s| s.iface.ip_addrs());
        all.filter_map(|a| if let IpAddress::Ipv6(a) = a.address() { Some(a) } else { None }).collect()
    }
    /// A configuração mudou desde a última chamada?
    pub fn changed(&mut self) -> bool {
        core::mem::take(&mut self.fresh)
    }
    /// Há conexões em que algo pode chegar a qualquer momento?
    pub fn busy(&self) -> bool {
        self.pings > 0
            || !self.leaving.is_empty()
            || self.names.iter().any(|n| matches!(n.2, Name::Asked(_)))
            || self.entries.values().any(|e| match &e.kind {
                Kind::Connecting { .. } | Kind::Open { .. } => true,
                Kind::Datagram { handles, .. } => !handles.is_empty(),
                _ => false,
            })
    }

    fn tcp(&mut self, (side, h): Handle) -> &mut tcp::Socket<'static> {
        self.sides.get_mut(&side).expect("ponta em uso").sockets.get_mut(h)
    }
    fn udp(&mut self, (side, h): Handle) -> &mut udp::Socket<'static> {
        self.sides.get_mut(&side).expect("ponta em uso").sockets.get_mut(h)
    }
    fn drop_handle(&mut self, (side, h): Handle) {
        if let Some(s) = self.sides.get_mut(&side) {
            s.sockets.remove(h);
        }
    }

    fn entry(&mut self, id: SocketId) -> Res<&mut Entry> {
        self.entries.get_mut(&id.0).ok_or(Invalid)
    }

    /// A ponta local de um grupo, criada quando alguém a usa.
    fn local_side(&mut self, space: u32) -> Where {
        let at = Where::Local(space);
        let mine = self.cable.as_ref().and_then(|c| c.settings.address).filter(|_| space == 0);
        let (random, now) = (self.random, self.now);
        self.sides.entry(at).or_insert_with(|| {
            let mut side = Side::local(random(), now);
            side.iface.update_ip_addrs(|a| {
                a.extend(mine.map(|(ip, _)| IpCidr::new(ip.into(), 32)));
            });
            side
        });
        at
    }

    /// Por onde se chega a um endereço.
    fn route(&mut self, space: u32, to: IpAddr) -> Res<Where> {
        let near =
            to.is_loopback() || to.is_unspecified() || self.sides.get(&Where::Cable).is_some_and(|s| s.has(to.into()));
        match (near, space) {
            (true, 0) => Ok(self.local_side(0)),
            (true, _) if to.is_loopback() || to.is_unspecified() => Ok(self.local_side(space)),
            (_, 1..) => Err(Denied),
            (false, 0) => {
                let side = self.sides.get(&Where::Cable).ok_or(Unreachable)?;
                let global = |a: &IpCidr| match (a.address(), to) {
                    (IpAddress::Ipv4(_), IpAddr::V4(_)) => true,
                    // O endereço do cabo não serve para sair dele.
                    (IpAddress::Ipv6(a), IpAddr::V6(to)) => a.is_unicast_link_local() == to.is_unicast_link_local(),
                    _ => false,
                };
                side.iface.ip_addrs().iter().any(global).then_some(Where::Cable).ok_or(Unreachable)
            }
        }
    }

    fn count(&self, space: u32) -> usize {
        self.entries.values().filter(|e| e.space == space).map(|e| 1 + e.handles().len()).sum::<usize>()
            + self
                .leaving
                .iter()
                .filter(|(h, _)| h.0 == Where::Local(space) || space == 0 && h.0 == Where::Cable)
                .count()
    }

    pub fn open(&mut self, space: u32, stream: bool, v6: bool) -> Res<SocketId> {
        if self.count(space) >= MOST_PER_SPACE || self.entries.len() + self.leaving.len() >= MOST {
            return Err(NoMemory);
        }
        self.add(Entry::new(space, stream, v6))
    }
    fn add(&mut self, e: Entry) -> Res<SocketId> {
        loop {
            self.last = self.last.wrapping_add(1);
            if !self.entries.contains_key(&self.last) {
                self.entries.insert(self.last, e);
                return Ok(SocketId(self.last));
            }
        }
    }

    pub fn close(&mut self, id: SocketId) {
        let Some(e) = self.entries.remove(&id.0) else { return };
        let limit = self.now + FAREWELL;
        for h in e.handles() {
            if !e.stream() {
                self.drop_handle(h);
                continue;
            }
            let accepted = !matches!(e.kind, Kind::Listening { .. });
            let s = self.tcp(h);
            // O que chegou e ninguém leu se perde: o outro lado tem que saber.
            if !accepted || s.recv_queue() > 0 {
                s.abort();
            } else {
                s.close();
            }
            self.leaving.push((h, limit));
        }
        self.clean();
    }

    /// `id` passa a ser a conexão que `new` era, e a que ele tinha se fecha.
    pub fn replace(&mut self, id: SocketId, new: SocketId) {
        if let Some(e) = self.entries.remove(&new.0) {
            self.close(id);
            self.entries.insert(id.0, e);
        }
    }

    /// Retira as conexões largadas que já terminaram e as pontas sem uso.
    fn clean(&mut self) {
        let now = self.now;
        let mut left = core::mem::take(&mut self.leaving);
        left.retain(|&(h, limit)| {
            let s = self.tcp(h);
            if now >= limit || s.recv_queue() > 0 {
                s.abort();
            }
            // Ao sair de `Closed`, a pilha ainda precisa enviar um aviso, se houver a quem.
            let over = match s.state() {
                tcp::State::Closed => s.remote_endpoint().is_none() || now >= limit + Duration::from_secs(1),
                tcp::State::TimeWait => true,
                _ => false,
            };
            if over {
                self.drop_handle(h);
            }
            !over
        });
        self.leaving = left;
        let used = |space| {
            self.entries.values().any(|e| e.space == space)
                || self.leaving.iter().any(|(h, _)| h.0 == Where::Local(space))
        };
        self.sides.retain(|w, _| !matches!(w, Where::Local(n @ 1..) if !used(*n)));
    }

    /// Outro soquete já usa esta porta neste endereço?
    fn taken(&self, space: u32, stream: bool, at: SocketAddr, me: SocketId, reuse: bool) -> bool {
        self.entries.iter().any(|(&id, e)| {
            let Some(l) = e.local.filter(|l| l.port() == at.port()) else { return false };
            let l = l.ip().to_canonical();
            let overlap = l.is_unspecified() || at.ip().is_unspecified() || l == at.ip().to_canonical();
            let active = matches!(e.kind, Kind::Listening { .. } | Kind::Datagram { .. });
            id != me.0 && e.space == space && e.stream() == stream && overlap && (active || !(reuse && e.reuse))
                // Conexões aceitas usam a porta de quem as aceitou.
                && !(reuse && matches!(e.kind, Kind::Open { .. }))
        })
    }

    /// Porta livre, um pouco à frente da última. Voltar logo a uma já usada faria o outro lado,
    /// que ainda guarda a conexão antiga, ignorar a nova por vários segundos (RFC 6056, 3.3.5).
    fn free_port(&mut self, space: u32, stream: bool, ip: IpAddr, me: SocketId) -> Res<u16> {
        const FIRST: u16 = 49152;
        const STEP: u64 = 8;
        let start = self.port.wrapping_add(1 + ((self.random)() % STEP) as u16);
        let port = (0..=u16::MAX - FIRST)
            .map(|i| FIRST | start.wrapping_add(i))
            .find(|&p| !self.taken(space, stream, SocketAddr::new(ip, p), me, false))
            .ok_or(InUse)?;
        self.port = port;
        Ok(port)
    }

    pub fn bind(&mut self, id: SocketId, at: SocketAddr) -> Res<()> {
        let e = self.entry(id)?;
        let (space, stream, reuse, v6) = (e.space, e.stream(), e.reuse, e.v6);
        if e.local.is_some() || !matches!(e.kind, Kind::Idle | Kind::Datagram { .. }) {
            return Err(Invalid);
        }
        let near = e.narrow(at)?;
        let ip = near.ip();
        if !ip.is_unspecified() && !ip.is_multicast() && !ip.is_loopback() {
            let mine = self.sides.get(&Where::Cable).is_some_and(|s| s.has(ip.into()));
            if !mine {
                return Err(NotLocal);
            }
            if space != 0 {
                return Err(Denied);
            }
        }
        let port = match near.port() {
            0 => self.free_port(space, stream, ip, id)?,
            p if self.taken(space, stream, near, id, reuse) => return Err(if p == 0 { Invalid } else { InUse }),
            p => p,
        };
        let near = SocketAddr::new(ip, port);
        if !stream {
            self.bind_datagram(id, near)?;
        }
        // Um endereço vazio continua da família em que foi dado.
        let shown = if at.ip().is_unspecified() { SocketAddr::new(at.ip(), port) } else { widen(near, v6) };
        self.entry(id)?.local = Some(shown);
        Ok(())
    }

    /// Pontas em que se escuta para atender um endereço.
    fn sides_for(&mut self, space: u32, ip: IpAddr) -> Vec<Where> {
        let mut out = Vec::new();
        if ip.is_loopback() || ip.is_unspecified() {
            out.push(self.local_side(space));
        }
        if space == 0 && !ip.is_loopback() {
            if !ip.is_unspecified() {
                // Os programas daqui chegam a este endereço pela ponta local.
                out.push(self.local_side(0));
            }
            if self.cable.is_some() {
                out.push(Where::Cable);
            }
        }
        out
    }

    fn bind_datagram(&mut self, id: SocketId, at: SocketAddr) -> Res<()> {
        let space = self.entry(id)?.space;
        let ip = Some(at.ip()).filter(|ip| !ip.is_unspecified()).map(IpAddress::from);
        let mut made = Vec::new();
        for side in self.sides_for(space, at.ip()) {
            let buffer = || -> Res<udp::PacketBuffer<'static>> {
                Ok(udp::PacketBuffer::new(alloc::vec![udp::PacketMetadata::EMPTY; DATAGRAMS], room(DATAGRAM_BYTES)?))
            };
            let mut s = match (buffer(), buffer()) {
                (Ok(a), Ok(b)) => udp::Socket::new(a, b),
                _ => {
                    made.into_iter().for_each(|h| self.drop_handle(h));
                    return Err(NoMemory);
                }
            };
            s.bind(IpListenEndpoint { addr: ip, port: at.port() }).map_err(|_| Invalid)?;
            made.push((side, self.sides.get_mut(&side).expect("ponta recém-criada").sockets.add(s)));
        }
        if let Kind::Datagram { handles, .. } = &mut self.entry(id)?.kind {
            *handles = made;
        }
        Ok(())
    }

    fn new_tcp(&mut self, side: Where, (get, give): (usize, usize)) -> Res<Handle> {
        let mut s = tcp::Socket::new(tcp::SocketBuffer::new(room(get)?), tcp::SocketBuffer::new(room(give)?));
        s.set_ack_delay(None);
        Ok((side, self.sides.get_mut(&side).ok_or(Unreachable)?.sockets.add(s)))
    }
    fn tune(&mut self, id: SocketId) {
        let Some(e) = self.entries.get(&id.0) else { return };
        let (no_delay, keep) = (e.no_delay, e.keep_alive);
        if let Kind::Connecting { h, .. } | Kind::Open { h, .. } = e.kind {
            let s = self.tcp(h);
            s.set_nagle_enabled(!no_delay);
            s.set_keep_alive(keep.then_some(Duration::from_secs(75)));
        }
    }

    pub fn listen(&mut self, id: SocketId, backlog: usize) -> Res<()> {
        let e = self.entry(id)?;
        let backlog = backlog.clamp(1, MOST_WAITING);
        match &mut e.kind {
            Kind::Listening { backlog: b, .. } => {
                *b = backlog;
                return Ok(());
            }
            Kind::Idle => {}
            Kind::Datagram { .. } => return Err(Unsupported),
            _ => return Err(Invalid),
        }
        if e.local.is_none() {
            let at = SocketAddr::new(any(e.v6), 0);
            self.bind(id, at)?;
        }
        let e = self.entry(id)?;
        let (space, at) = (e.space, e.local.ok_or(Invalid)?);
        if self.taken(space, true, at, id, true) {
            return Err(InUse);
        }
        self.entry(id)?.kind = Kind::Listening { waiting: Vec::new(), ready: VecDeque::new(), backlog };
        self.replenish(id).inspect_err(|_| {
            // Sem memória, volta a ser um soquete sem uso.
            if let Some(e) = self.entries.get_mut(&id.0) {
                let old = e.handles();
                e.kind = Kind::Idle;
                old.into_iter().for_each(|h| self.drop_handle(h));
            }
        })
    }

    /// Separa as conexões que chegaram e deixa sempre alguém à espera da próxima.
    fn replenish(&mut self, id: SocketId) -> Res<()> {
        let e = self.entry(id)?;
        let (space, at) = (e.space, e.local.ok_or(Invalid)?);
        let near = SocketAddr::new(at.ip().to_canonical(), at.port());
        let Kind::Listening { waiting, ready, backlog } = &mut e.kind else { return Err(Invalid) };
        let (old, done, backlog) = (core::mem::take(waiting), core::mem::take(ready), *backlog);
        let (mut waiting, mut ready) = (Vec::new(), VecDeque::new());
        for h in done {
            // Quem desistiu antes de ser atendido, sem deixar nada, não é apresentado.
            let s = self.tcp(h);
            if s.state() == tcp::State::Closed && s.recv_queue() == 0 {
                self.drop_handle(h)
            } else {
                ready.push_back(h)
            }
        }
        for h in old {
            let s = self.tcp(h);
            let (state, from) = (s.state(), s.remote_endpoint());
            match state {
                tcp::State::Listen | tcp::State::SynReceived => waiting.push(h),
                tcp::State::Closed => self.drop_handle(h),
                _ if from.is_some_and(|f| self.entries[&id.0].accepts(f.addr)) => ready.push_back(h),
                _ => {
                    self.tcp(h).abort();
                    self.leaving.push((h, self.now));
                }
            }
        }
        let mut result = Ok(());
        for side in self.sides_for(space, near.ip()) {
            let idle = waiting.iter().any(|&h| h.0 == side && self.tcp(h).is_listening());
            if idle || waiting.len() + ready.len() >= backlog + 2 {
                continue;
            }
            let addr = Some(near.ip()).filter(|ip| !ip.is_unspecified()).map(IpAddress::from);
            match self.new_tcp(side, GIVEN) {
                Ok(h) => {
                    let _ = self.tcp(h).listen(IpListenEndpoint { addr, port: near.port() });
                    self.tcp(h).set_timeout(Some(SILENCE));
                    waiting.push(h);
                }
                Err(e) => result = Err(e),
            }
        }
        if let Kind::Listening { waiting: w, ready: r, .. } = &mut self.entry(id)?.kind {
            (*w, *r) = (waiting, ready);
        }
        result
    }

    pub fn accept(&mut self, id: SocketId) -> Res<(SocketId, SocketAddr)> {
        let e = self.entry(id)?;
        let (space, v6, no_delay, keep_alive) = (e.space, e.v6, e.no_delay, e.keep_alive);
        let h = match &mut e.kind {
            Kind::Listening { ready, .. } => ready.pop_front(),
            Kind::Datagram { .. } => return Err(Unsupported),
            _ => return Err(Invalid),
        };
        let h = h.ok_or(Again)?;
        let _ = self.replenish(id);
        let s = self.tcp(h);
        let (local, peer) = (s.local_endpoint(), s.remote_endpoint());
        let mut new = Entry::new(space, true, v6);
        new.kind = Kind::Open { h, no_read: false, told: true };
        (new.no_delay, new.keep_alive) = (no_delay, keep_alive);
        new.local = local.map(|a| widen(from_end(a), v6));
        // Quem já se foi não tem mais endereço.
        new.peer = Some(peer.map_or(SocketAddr::new(any(v6), 0), |a| widen(from_end(a), v6)));
        let peer = new.peer.ok_or(Invalid)?;
        let new = self.add(new)?;
        self.tune(new);
        self.refresh(new);
        self.refresh(id);
        Ok((new, peer))
    }

    pub fn connect(&mut self, id: SocketId, to: Option<SocketAddr>) -> Res<()> {
        let e = self.entry(id)?;
        match &mut e.kind {
            Kind::Datagram { .. } => return self.connect_datagram(id, to),
            Kind::Connecting { .. } => return Err(Already),
            Kind::Open { told, .. } => {
                return if core::mem::replace(told, true) { Err(Connected) } else { Ok(()) };
            }
            Kind::Listening { .. } => return Err(Connected),
            Kind::Idle => {}
        }
        // O fim de uma tentativa anterior é contado uma vez.
        if let Some(e) = e.error.take() {
            return Err(e);
        }
        let asked = to.ok_or(Invalid)?;
        let (space, v6) = (e.space, e.v6);
        let mut near = e.narrow(asked)?;
        if near.port() == 0 {
            return Err(Refused);
        }
        let side = self.route(space, near.ip())?;
        if near.ip().is_unspecified() {
            near.set_ip(if near.is_ipv6() { Ipv6Addr::LOCALHOST.into() } else { Ipv4Addr::LOCALHOST.into() });
        }
        let from = self.source(id, side, near.ip())?;
        let port = match self.entry(id)?.local {
            Some(l) => l.port(),
            None => self.free_port(space, true, any(false), id)?,
        };
        let h = self.new_tcp(side, ASKED)?;
        let s = self.sides.get_mut(&side).ok_or(Unreachable)?;
        let t = s.sockets.get_mut::<tcp::Socket>(h.1);
        t.set_timeout(Some(CONNECT_TIME));
        if t.connect(s.iface.context(), to_end(near), IpListenEndpoint { addr: from, port }).is_err() {
            self.drop_handle(h);
            return Err(Unreachable);
        }
        let local = t.local_endpoint().map(|a| widen(from_end(a), v6));
        let now = self.now;
        let e = self.entry(id)?;
        (e.local, e.peer) = (local, Some(widen(near, v6)));
        e.kind = Kind::Connecting { h, since: now };
        self.tune(id);
        self.refresh(id);
        Err(InProgress)
    }

    /// Endereço de onde o soquete sai por `side` até `to`: nenhum, se a pilha é quem escolhe. A
    /// família tem de ser a de `bind`, e o endereço interno não vai para o cabo.
    fn source(&mut self, id: SocketId, side: Where, to: IpAddr) -> Res<Option<IpAddress>> {
        let bound = self.entry(id)?.local.map(|l| l.ip().to_canonical());
        let Some(ip) = bound.filter(|ip| !ip.is_unspecified()) else { return Ok(None) };
        if ip.is_ipv6() != to.is_ipv6() || ip.is_loopback() && side == Where::Cable {
            return Err(Unreachable);
        }
        if !ip.is_multicast() {
            return Ok(Some(ip.into()));
        }
        // Um endereço de grupo só serve para receber.
        let own = self.sides.get(&side).and_then(|s| s.iface.get_source_address(&to.into()));
        own.map(Some).ok_or(Unreachable)
    }

    fn connect_datagram(&mut self, id: SocketId, to: Option<SocketAddr>) -> Res<()> {
        let e = self.entry(id)?;
        let Some(to) = to else {
            e.peer = None;
            return Ok(());
        };
        let (space, near, v6) = (e.space, e.narrow(to)?, e.v6);
        self.route(space, near.ip())?;
        self.ensure_bound(id)?;
        self.entry(id)?.peer = Some(widen(near, v6));
        self.refresh(id);
        Ok(())
    }

    fn ensure_bound(&mut self, id: SocketId) -> Res<()> {
        let e = self.entry(id)?;
        if e.local.is_some() {
            return Ok(());
        }
        let at = SocketAddr::new(any(e.v6), 0);
        self.bind(id, at)
    }

    pub fn send(&mut self, id: SocketId, data: &[u8], to: Option<SocketAddr>) -> Res<usize> {
        let e = self.entry(id)?;
        if let Some(error) = e.error.take() {
            return Err(error);
        }
        let h = match e.kind {
            Kind::Datagram { no_write: true, .. } => return Err(Closed),
            Kind::Datagram { .. } => return self.send_datagram(id, data, to),
            Kind::Connecting { .. } => {
                e.full = true;
                return Err(Again);
            }
            Kind::Open { h, .. } => h,
            Kind::Idle | Kind::Listening { .. } => return Err(NotConnected),
        };
        if data.is_empty() {
            return Ok(0);
        }
        let n = self.tcp(h).send_slice(data).map_err(|_| Closed)?;
        let e = self.entry(id)?;
        e.full |= n < data.len();
        self.refresh(id);
        if n == 0 { Err(Again) } else { Ok(n) }
    }

    fn send_datagram(&mut self, id: SocketId, data: &[u8], to: Option<SocketAddr>) -> Res<usize> {
        let e = self.entry(id)?;
        let to = to.or(e.peer).ok_or(NoDestination)?;
        let (mut near, space, broadcast) = (e.narrow(to)?, e.space, e.broadcast);
        if near.port() == 0 {
            return Err(Invalid);
        }
        let side = self.route(space, near.ip())?;
        if near.ip().is_unspecified() {
            near.set_ip(if near.is_ipv6() { Ipv6Addr::LOCALHOST.into() } else { Ipv4Addr::LOCALHOST.into() });
        }
        if near.ip() == IpAddr::V4(Ipv4Addr::BROADCAST) && !broadcast {
            return Err(Denied);
        }
        // Em IPv6 só quem envia pode partir uma mensagem, e a pilha não o faz.
        let most = match (side, near.ip()) {
            (Where::Local(_), _) => LARGEST,
            (_, IpAddr::V4(_)) => LARGEST_OUTSIDE,
            (_, IpAddr::V6(_)) => FRAME - 14 - 40 - 8,
        };
        if data.len() > most {
            return Err(TooLong);
        }
        self.ensure_bound(id)?;
        let from = self.source(id, side, near.ip())?;
        let e = self.entry(id)?;
        let Kind::Datagram { handles, .. } = &e.kind else { return Err(Invalid) };
        let h = *handles.iter().find(|h| h.0 == side).ok_or(Unreachable)?;
        let mut meta = udp::UdpMetadata::from(to_end(near));
        meta.local_address = from;
        match self.udp(h).send_slice(data, meta) {
            Ok(()) => Ok(data.len()),
            Err(udp::SendError::BufferFull) => {
                self.entry(id)?.full = true;
                Err(Again)
            }
            Err(udp::SendError::Unaddressable) => Err(Unreachable),
        }
    }

    pub fn receive_from(&mut self, id: SocketId, buf: &mut [u8], keep: bool) -> Res<Received> {
        let e = self.entry(id)?;
        let (v6, peer) = (e.v6, e.peer);
        if let Some(error) = e.error.take() {
            return Err(error);
        }
        match &e.kind {
            Kind::Datagram { handles, no_read, .. } => {
                let (handles, no_read) = (handles.clone(), *no_read);
                for h in handles {
                    // `refresh` já descartou o que não é para este soquete.
                    let s = self.udp(h);
                    let Ok((data, meta)) = s.peek() else { continue };
                    let n = data.len().min(buf.len());
                    buf[..n].copy_from_slice(&data[..n]);
                    let (full, from) = (data.len(), widen(from_end(meta.endpoint), v6));
                    if !keep {
                        let _ = s.recv();
                        self.refresh(id);
                    }
                    return Ok(Received { len: n, full, from: Some(from) });
                }
                if no_read { Ok(Received::default()) } else { Err(Again) }
            }
            Kind::Open { h, no_read, .. } => {
                let (h, no_read) = (*h, *no_read);
                let s = self.tcp(h);
                let got = if keep { s.peek_slice(buf) } else { s.recv_slice(buf) };
                match got {
                    Ok(0) if no_read => Ok(Received::default()),
                    Ok(0) if !buf.is_empty() => Err(Again),
                    Ok(n) => {
                        if !keep {
                            self.refresh(id);
                        }
                        Ok(Received { len: n, full: n, from: peer })
                    }
                    // Acabou bem, ou o erro já foi contado.
                    Err(_) => Ok(Received::default()),
                }
            }
            Kind::Connecting { .. } => Err(Again),
            Kind::Idle | Kind::Listening { .. } => Err(NotConnected),
        }
    }

    pub fn shutdown(&mut self, id: SocketId, read: bool, write: bool) -> Res<()> {
        let e = self.entry(id)?;
        let connected = e.peer.is_some();
        match &mut e.kind {
            Kind::Open { h, no_read, .. } => {
                *no_read |= read;
                let h = *h;
                if write {
                    self.tcp(h).close();
                }
            }
            Kind::Datagram { no_read, no_write, .. } if connected => {
                *no_read |= read;
                *no_write |= write;
            }
            _ => return Err(NotConnected),
        }
        self.refresh(id);
        Ok(())
    }

    /// Situação de agora, sem marcar nada como visto.
    fn look(&mut self, id: SocketId) -> Option<(Seen, Status)> {
        let e = self.entries.get(&id.0)?;
        let failed = e.error.is_some();
        let mut st = Status { error: e.error, changes: e.changes, ..Status::default() };
        let mut ready_count = 0;
        match &e.kind {
            // Como no Linux, um soquete sem conexão se diz pronto e encerrado.
            Kind::Idle => (st.read, st.write, st.closed) = (failed, true, true),
            Kind::Connecting { .. } => {}
            Kind::Listening { ready, .. } => {
                ready_count = ready.len();
                (st.read, st.listening) = (ready_count > 0, true);
            }
            Kind::Open { h, no_read, .. } => {
                let (h, no_read) = (*h, *no_read);
                let s = self.tcp(h);
                st.connected = true;
                st.waiting = s.recv_queue();
                st.ended = no_read || !s.may_recv();
                let sends = s.may_send();
                // Só avisa com espaço que valha a pena, para não acordar a cada pacote.
                let space = s.send_capacity() - s.send_queue();
                st.write = !sends || space >= s.send_capacity() / 4;
                st.closed = st.ended && !sends;
                st.read = st.waiting > 0 || st.ended || failed;
            }
            Kind::Datagram { handles, no_read, no_write } => {
                let (handles, no_read, no_write) = (handles.clone(), *no_read, *no_write);
                st.connected = e.peer.is_some();
                for h in &handles {
                    let s = self.udp(*h);
                    if st.waiting == 0 {
                        st.waiting = s.peek().map_or(0, |(d, _)| d.len().max(1));
                    }
                    ready_count += s.recv_queue();
                }
                st.ended = no_read;
                st.closed = no_read && no_write;
                st.read = st.waiting > 0 || no_read || failed;
                st.write = handles.iter().all(|&h| self.udp(h).can_send());
            }
        }
        let seen = Seen {
            waiting: st.waiting,
            ready: ready_count,
            write: st.write,
            ended: st.ended,
            closed: st.closed,
            failed,
        };
        Some((seen, st))
    }

    /// Atualiza o que um soquete mostra depois de algo ter andado. `true` se há novidade.
    fn refresh(&mut self, id: SocketId) -> bool {
        self.advance(id);
        let Some((new, _)) = self.look(id) else { return false };
        let Some(e) = self.entries.get_mut(&id.0) else { return false };
        let old = core::mem::replace(&mut e.seen, new);
        let room = e.full && new.write;
        let news = new.waiting > old.waiting
            || new.ready > old.ready
            || new.write && !old.write
            || new.ended && !old.ended
            || new.closed && !old.closed
            || new.failed && !old.failed
            || room;
        if news {
            e.changes += 1;
            e.full &= !room;
        }
        news
    }

    /// Passa a conexão ao estado seguinte e descarta mensagens de estranhos.
    fn advance(&mut self, id: SocketId) {
        let Some(e) = self.entries.get(&id.0) else { return };
        match &e.kind {
            &Kind::Connecting { h, since } => {
                let s = self.tcp(h);
                match s.state() {
                    tcp::State::SynSent | tcp::State::SynReceived => {}
                    tcp::State::Closed => {
                        let late = self.now >= since + CONNECT_TIME;
                        self.drop_handle(h);
                        if let Some(e) = self.entries.get_mut(&id.0) {
                            e.kind = Kind::Idle;
                            (e.local, e.peer) = (None, None);
                            e.error = Some(if late { TimedOut } else { Refused });
                        }
                    }
                    _ => {
                        s.set_timeout(Some(SILENCE));
                        if let Some(e) = self.entries.get_mut(&id.0) {
                            e.kind = Kind::Open { h, no_read: false, told: false };
                        }
                    }
                }
            }
            &Kind::Open { h, .. } => {
                let seen = e.seen.closed;
                let s = self.tcp(h);
                // Terminou sem que o outro lado se despedisse?
                let broken = s.state() == tcp::State::Closed
                    && s.recv_queue() == 0
                    && s.peek(1) == Err(tcp::RecvError::InvalidState);
                if broken
                    && !seen
                    && let Some(e) = self.entries.get_mut(&id.0)
                {
                    e.error = Some(Reset);
                }
            }
            Kind::Datagram { handles, .. } => {
                let handles = handles.clone();
                let peer = e.peer.map(|p| to_end(SocketAddr::new(p.ip().to_canonical(), p.port())));
                for h in handles {
                    while let Ok((_, meta)) = self.udp(h).peek() {
                        let from = meta.endpoint;
                        let fine = peer.is_none_or(|p| p == from) && self.entries[&id.0].accepts(from.addr);
                        if fine {
                            break;
                        }
                        let _ = self.udp(h).recv();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn status(&mut self, id: SocketId) -> Status {
        self.look(id).map(|l| l.1).unwrap_or_default()
    }
    pub fn local(&self, id: SocketId) -> Option<SocketAddr> {
        self.entries.get(&id.0).map(|e| e.local.unwrap_or(SocketAddr::new(any(e.v6), 0)))
    }
    pub fn peer(&self, id: SocketId) -> Option<SocketAddr> {
        self.entries.get(&id.0)?.peer
    }
    pub fn take_error(&mut self, id: SocketId) -> Option<NetError> {
        self.entries.get_mut(&id.0)?.error.take()
    }
    pub fn setting(&self, id: SocketId, what: Setting) -> bool {
        self.entries.get(&id.0).is_some_and(|e| match what {
            Setting::NoDelay => e.no_delay,
            Setting::KeepAlive => e.keep_alive,
            Setting::Broadcast => e.broadcast,
            Setting::Reuse => e.reuse,
            Setting::OnlyV6 => e.only_v6,
        })
    }
    pub fn set(&mut self, id: SocketId, what: Setting, on: bool) {
        let Some(e) = self.entries.get_mut(&id.0) else { return };
        *match what {
            Setting::NoDelay => &mut e.no_delay,
            Setting::KeepAlive => &mut e.keep_alive,
            Setting::Broadcast => &mut e.broadcast,
            Setting::Reuse => &mut e.reuse,
            Setting::OnlyV6 => &mut e.only_v6,
        } = on;
        self.tune(id);
    }

    pub fn resolve(&mut self, space: u32, name: &str, v6: bool) -> Res<Vec<IpAddr>> {
        let name = name.trim_end_matches('.');
        if let Ok(ip) = name.parse::<IpAddr>() {
            return if ip.is_ipv6() == v6 { Ok(alloc::vec![ip]) } else { Err(NoName) };
        }
        if name.eq_ignore_ascii_case("localhost") {
            let ip = if v6 { Ipv6Addr::LOCALHOST.into() } else { Ipv4Addr::LOCALHOST.into() };
            return Ok(alloc::vec![ip]);
        }
        if space != 0 {
            return Err(Denied);
        }
        let now = self.now;
        self.names.retain(|(.., n)| !matches!(n, Name::Known(_, limit) if now >= *limit));
        if let Some((.., n)) = self.names.iter().find(|(n, six, _)| *six == v6 && n.eq_ignore_ascii_case(name)) {
            return if let Name::Known(r, _) = n { r.clone() } else { Err(Again) };
        }
        let c = self.cable.as_ref().filter(|c| !c.settings.servers.is_empty()).ok_or(Unreachable)?;
        if self.names.len() >= MOST_NAMES {
            return Err(NoMemory);
        }
        let kind = if v6 { DnsQueryType::Aaaa } else { DnsQueryType::A };
        let side = self.sides.get_mut(&Where::Cable).ok_or(Unreachable)?;
        let query = side.sockets.get_mut::<dns::Socket>(c.dns).start_query(side.iface.context(), name, kind);
        let query = query.map_err(|_| NoName)?;
        self.names.push((name.into(), v6, Name::Asked(query)));
        Err(Again)
    }

    fn poll_names(&mut self) -> bool {
        let (Some(c), Some(side)) = (&self.cable, self.sides.get_mut(&Where::Cable)) else { return false };
        let socket = side.sockets.get_mut::<dns::Socket>(c.dns);
        let limit = self.now + NAME_TIME;
        let mut any = false;
        for (_, v6, n) in &mut self.names {
            let Name::Asked(q) = n else { continue };
            let answer = match socket.get_query_result(*q) {
                Ok(all) => {
                    let all: Vec<_> = all.into_iter().map(from_ip).filter(|a| a.is_ipv6() == *v6).collect();
                    if all.is_empty() { Err(NoName) } else { Ok(all) }
                }
                Err(GetQueryResultError::Pending) => continue,
                Err(GetQueryResultError::Failed) => Err(NoName),
            };
            *n = Name::Known(answer, limit);
            any = true;
        }
        any
    }

    /// Aplica o que a rede respondeu ao pedido de endereço.
    fn poll_dhcp(&mut self) -> bool {
        let (Some(c), Some(side)) = (&self.cable, self.sides.get_mut(&Where::Cable)) else { return false };
        let Some(dhcp) = c.dhcp else { return false };
        let new = match side.sockets.get_mut::<dhcpv4::Socket>(dhcp).poll() {
            None => return false,
            Some(dhcpv4::Event::Deconfigured) => Settings::default(),
            Some(dhcpv4::Event::Configured(d)) => Settings {
                address: Some((d.address.address(), d.address.prefix_len())),
                router: d.router,
                servers: d.dns_servers.iter().copied().collect(),
            },
        };
        self.apply(new)
    }

    fn apply(&mut self, new: Settings) -> bool {
        let (Some(c), Some(side)) = (&mut self.cable, self.sides.get_mut(&Where::Cable)) else { return false };
        if new == c.settings {
            return false;
        }
        side.iface.update_ip_addrs(|a| {
            a.retain(|a| matches!(a.address(), IpAddress::Ipv6(_)));
            a.extend(new.address.map(|(ip, len)| IpCidr::new(ip.into(), len)));
        });
        let routes = side.iface.routes_mut();
        routes.remove_default_ipv4_route();
        if let Some(r) = new.router {
            let _ = routes.add_default_ipv4_route(r);
        }
        let servers: Vec<IpAddress> = new.servers.iter().map(|&s| s.into()).collect();
        side.sockets.get_mut::<dns::Socket>(c.dns).update_servers(&servers);
        if let Some(local) = self.sides.get_mut(&Where::Local(0)) {
            local.iface.update_ip_addrs(|a| {
                a.retain(|a| from_ip(a.address()).is_loopback());
                a.extend(new.address.map(|(ip, _)| IpCidr::new(ip.into(), 32)));
            });
        }
        c.settings = new;
        self.fresh = true;
        true
    }

    /// Faz tudo andar. `true` se algo mudou para algum programa.
    pub fn poll(&mut self, now_ns: u64) -> bool {
        self.now = Instant::from_micros((now_ns / 1000) as i64);
        let now = self.now;
        let mut moved = false;
        let listeners: Vec<u32> =
            self.entries.iter().filter(|(_, e)| matches!(e.kind, Kind::Listening { .. })).map(|(&i, _)| i).collect();
        let sides: Vec<Where> = self.sides.keys().copied().collect();
        for at in sides {
            for _ in 0..BURST {
                let Some(side) = self.sides.get_mut(&at) else { break };
                match side.take(now) {
                    // No próprio computador, o que sai já é o que chega.
                    None if side.give(now) => moved = true,
                    None => break,
                    Some(false) => {}
                    Some(true) => {
                        moved = true;
                        for &l in &listeners {
                            let _ = self.replenish(SocketId(l));
                        }
                    }
                }
            }
        }
        if !moved {
            if !self.leaving.is_empty() {
                self.clean();
            }
            return false;
        }
        let mut any = self.poll_dhcp();
        any |= self.poll_names();
        for &l in &listeners {
            let _ = self.replenish(SocketId(l));
        }
        for id in self.entries.keys().copied().collect::<Vec<_>>() {
            any |= self.refresh(SocketId(id));
        }
        self.clean();
        any
    }

    /// Pergunta a um computador se ele responde. Devolve o que `pong` espera.
    pub fn ping(&mut self, to: IpAddr) -> Res<Ping> {
        let IpAddr::V4(to) = to else { return Err(WrongFamily) };
        let side = self.route(0, to.into())?;
        let buffer = || icmp::PacketBuffer::new(alloc::vec![icmp::PacketMetadata::EMPTY; 4], alloc::vec![0; 512]);
        let mut s = icmp::Socket::new(buffer(), buffer());
        let ident = (self.random)() as u16;
        s.bind(icmp::Endpoint::Ident(ident)).map_err(|_| Invalid)?;
        let repr = Icmpv4Repr::EchoRequest { ident, seq_no: 1, data: b"Fusao, um sistema em Rust" };
        let space = s.send(repr.buffer_len(), to.into()).map_err(|_| NoMemory)?;
        repr.emit(&mut Icmpv4Packet::new_unchecked(space), &Default::default());
        let h = self.sides.get_mut(&side).ok_or(Unreachable)?.sockets.add(s);
        self.pings += 1;
        Ok(Ping((side, h)))
    }
    /// A resposta chegou?
    pub fn pong(&mut self, p: &Ping) -> bool {
        let Some(side) = self.sides.get_mut(&p.0.0) else { return false };
        side.sockets.get_mut::<icmp::Socket>(p.0.1).recv().is_ok_and(|(data, _)| {
            Icmpv4Packet::new_checked(data)
                .is_ok_and(|p| matches!(Icmpv4Repr::parse(&p, &Default::default()), Ok(Icmpv4Repr::EchoReply { .. })))
        })
    }
    pub fn end_ping(&mut self, p: Ping) {
        self.pings -= 1;
        self.drop_handle(p.0);
    }
}

pub struct Ping(Handle);

#[cfg(test)]
mod tests;
