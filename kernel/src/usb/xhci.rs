//! Controlador USB xHCI, conforme a especificação publicada pela Intel.
//!
//! Sem interrupções: quem espera por algo consulta a fila de eventos, e o relógio a
//! consulta a cada tique por causa do teclado e do mouse. Cada ponto de um dispositivo tem
//! no máximo uma transferência em andamento.

use crate::arch::{input, pci, timer};
use crate::mm;
use crate::pads;
use crate::sync::{Lock, Mutex, wait};
use alloc::boxed::Box;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{AtomicU64, Ordering, fence};
use usb::Setup;
use usb::hid;
use usb::pad::Model;

const CLASS_XHCI: u32 = 0x0c_03_30;

// Registradores de operação.
const COMMAND: u64 = 0;
const STATUS: u64 = 4;
const PAGE_SIZE: u64 = 8;
const RING_CONTROL: u64 = 0x18;
const CONTEXTS: u64 = 0x30;
const CONFIGURE: u64 = 0x38;
const PORTS: u64 = 0x400;

const RUN: u32 = 1;
const RESET: u32 = 1 << 1;
const HALTED: u32 = 1;
const NOT_READY: u32 = 1 << 11;

/// Blocos de 16 bytes por página de fila; o último aponta para o começo.
const LAST: usize = PAGE as usize / 16 - 1;
const EVENTS: usize = PAGE as usize / 16;

// Tipos de bloco.
const NORMAL: u32 = 1;
const SETUP: u32 = 2;
const DATA: u32 = 3;
const FINISH: u32 = 4;
const LINK: u32 = 6;
const TRANSFER_EVENT: u32 = 32;
const COMMAND_EVENT: u32 = 33;

const SUCCESS: u8 = 1;
const SHORT: u8 = 13;
pub const STALL: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// O dispositivo foi retirado.
    Gone,
    Timeout,
    /// Código do controlador.
    Failed(u8),
    NoMemory,
}
type Res<T> = Result<T, Error>;

/// Um pedido ao controlador.
#[derive(Clone, Copy)]
pub enum Order {
    EnableSlot,
    DisableSlot,
    Address,
    Configure,
    Evaluate,
    ResetEndpoint(u8),
    StopEndpoint(u8),
    /// Ponto, e onde a fila dele recomeça.
    SetDequeue(u8, u64),
}

/// Quadro que é devolvido quando ninguém mais o usa.
pub struct Frame(u64);

impl Frame {
    pub fn new() -> Res<Self> {
        mm::alloc_frame().map(Self).ok_or(Error::NoMemory)
    }
    pub fn address(&self) -> u64 {
        self.0
    }
    fn put(&self, at: usize, words: &[u32]) {
        assert!(at + words.len() * 4 <= PAGE as usize);
        for (i, w) in words.iter().enumerate() {
            // SAFETY: dentro do quadro, que é nosso.
            unsafe { mm::phys_to_virt(self.0).add(at).cast::<u32>().add(i).write_volatile(*w) };
        }
    }
    fn get(&self, at: usize) -> u32 {
        assert!(at + 4 <= PAGE as usize);
        // SAFETY: idem.
        unsafe { mm::phys_to_virt(self.0).add(at).cast::<u32>().read_volatile() }
    }
    pub fn read(&self, at: usize, buf: &mut [u8]) {
        assert!(at + buf.len() <= PAGE as usize);
        fence(Ordering::SeqCst);
        // SAFETY: idem, sem transferência em andamento neste trecho.
        unsafe { mm::phys_to_virt(self.0).add(at).copy_to_nonoverlapping(buf.as_mut_ptr(), buf.len()) };
    }
    pub fn write(&self, at: usize, data: &[u8]) {
        assert!(at + data.len() <= PAGE as usize);
        // SAFETY: idem.
        unsafe { mm::phys_to_virt(self.0).add(at).copy_from_nonoverlapping(data.as_ptr(), data.len()) };
        fence(Ordering::SeqCst);
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        mm::free_frame(self.0);
    }
}

fn split(v: u64) -> [u32; 2] {
    [v as u32, (v >> 32) as u32]
}

/// Fila de pedidos. O bit de ciclo diz ao controlador até onde ela está cheia.
struct Ring {
    frame: Frame,
    next: usize,
    cycle: u32,
}

impl Ring {
    fn new() -> Res<Self> {
        Ok(Self { frame: Frame::new()?, next: 0, cycle: 1 })
    }

    fn put(&self, i: usize, [a, b, c, d]: [u32; 4]) {
        self.frame.put(i * 16, &[a, b, c]);
        fence(Ordering::SeqCst);
        self.frame.put(i * 16 + 12, &[d]);
    }

    /// Acrescenta blocos que formam um só pedido. O primeiro só passa ao controlador
    /// quando todos já estão escritos. Devolve a posição dele.
    fn push(&mut self, blocks: &[[u32; 4]]) -> usize {
        const CHAIN: u32 = 1 << 4;
        let (start, first_cycle) = (self.next, self.cycle);
        for (i, &[a, b, c, d]) in blocks.iter().enumerate() {
            let cycle = if i == 0 { self.cycle ^ 1 } else { self.cycle };
            self.put(self.next, [a, b, c, d | cycle]);
            self.next += 1;
            if self.next == LAST {
                let [low, high] = split(self.frame.address());
                self.put(LAST, [low, high, 0, LINK << 10 | 1 << 1 | d & CHAIN | self.cycle]);
                self.next = 0;
                self.cycle ^= 1;
            }
        }
        fence(Ordering::SeqCst);
        self.frame.put(start * 16 + 12, &[blocks[0][3] | first_cycle]);
        fence(Ordering::SeqCst);
        start
    }

    /// Onde o próximo pedido vai entrar, no formato do controlador.
    fn position(&self) -> u64 {
        self.frame.address() + self.next as u64 * 16 | u64::from(self.cycle)
    }
}

/// O que está em andamento em um ponto.
struct Pending {
    start: usize,
    blocks: usize,
    control: bool,
    len: usize,
    /// O que chegou, se veio menos que o pedido.
    got: Option<usize>,
}

/// Quem recebe o que chega por conta própria.
pub enum Listener {
    Keyboard(hid::Keyboard),
    Mouse,
    /// Um controle de jogo e o lugar dele em `pads`.
    Pad(Model, usize),
}

struct Endpoint {
    ring: Ring,
    max_packet: u32,
    pending: Option<Pending>,
    result: Option<Res<usize>>,
    /// Teclado, mouse ou controle, com a área dos relatórios.
    listener: Option<(Listener, Frame, usize)>,
}

struct Slot {
    /// Nunca se repete, ao contrário do número que o controlador dá.
    serial: u64,
    output: Frame,
    input: Frame,
    /// Pelo índice que o controlador usa.
    endpoints: [Option<Box<Endpoint>>; 32],
}

/// Onde o dispositivo está e como falar com ele, no formato do controlador.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub host: usize,
    /// Porta do controlador, a partir de 1.
    pub port: u8,
    /// Portas dos hubs no caminho, quatro bits para cada um.
    pub route: u32,
    /// Hubs no caminho.
    pub depth: u8,
    pub speed: u8,
    /// Hub que conversa com os dispositivos lentos: número e porta.
    pub translator: Option<(u8, u8)>,
}

pub const LOW: u8 = 2;
pub const FULL: u8 = 1;
pub const HIGH: u8 = 3;
pub const SUPER: u8 = 4;

/// O que muda no cadastro de um hub.
#[derive(Clone, Copy, Default)]
pub struct HubInfo {
    pub ports: u8,
    pub think_time: u8,
}

/// Um dispositivo aceito pelo controlador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub host: usize,
    pub slot: u8,
    serial: u64,
}

pub struct Host {
    regs: u64,
    operation: u64,
    runtime: u64,
    doorbells: u64,
    /// Bytes de cada parte de um cadastro.
    context: usize,
    commands: Ring,
    command_result: Option<(u8, u8)>,
    command_at: u64,
    events: Frame,
    next_event: usize,
    event_cycle: u32,
    pub port_count: u8,
    slots: Vec<Option<Slot>>,
    contexts: Frame,
    /// Memória que o controlador guarda para si.
    _kept: Vec<Frame>,
    /// Parou por erro próprio.
    dead: bool,
}

static HOSTS: Lock<Vec<Host>> = Lock::new(Vec::new());

fn with<R>(host: usize, f: impl FnOnce(&mut Host) -> R) -> R {
    f(&mut HOSTS.lock()[host])
}

pub fn count() -> usize {
    HOSTS.lock().len()
}

fn get(at: u64) -> u32 {
    // SAFETY: registrador dentro da área mapeada em `attach`.
    unsafe { (at as *const u32).read_volatile() }
}
fn set(at: u64, v: u32) {
    // SAFETY: idem; só este módulo usa o controlador.
    unsafe { (at as *mut u32).write_volatile(v) }
}
fn set_long(at: u64, v: u64) {
    let [low, high] = split(v);
    set(at, low);
    set(at + 4, high);
}

impl Host {
    /// Toma o controlador do firmware, reinicia e põe para funcionar.
    fn attach(f: pci::Function) -> Option<Self> {
        /// Bem mais do que qualquer controlador ocupa.
        const LARGEST: u32 = 1 << 20;
        let bar = f.memory_bar(0)?;
        // SAFETY: liga o acesso à memória e desliga interrupções do dispositivo. Só este
        // módulo o usa, e todos os endereços que ele recebe vêm daqui.
        unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
        let head = mm::map_device(bar, 0x20)?;
        let (doorbells, runtime) = (get(head + 0x14) & !3, get(head + 0x18) & !0x1f);
        if doorbells.max(runtime) > LARGEST {
            return None;
        }
        let size = u64::from(doorbells.max(runtime)) + 0x1000;
        let size = size.max(0x1_0000);
        let regs = mm::map_device(bar, size)?;
        let operation = regs + u64::from(get(regs) & 0xff);
        let (limits, extra, caps) = (get(regs + 4), get(regs + 8), get(regs + 0x10));

        // Capacidades: devolução pelo firmware.
        let mut at = u64::from(caps >> 16) * 4;
        for _ in 0..64 {
            if at == 0 || at + 8 > size {
                break;
            }
            let v = get(regs + at);
            if v & 0xff == 1 {
                set(regs + at, v | 1 << 24);
                wait(timer::HZ, || get(regs + at) & 1 << 16 == 0);
                // Nada mais de interrupções do firmware por causa do USB.
                set(regs + at + 4, get(regs + at + 4) & 0x000e_1fee | 0xe000_0000);
            }
            match v >> 8 & 0xff {
                0 => break,
                next => at += u64::from(next) * 4,
            }
        }
        share_ports(f);

        set(operation + COMMAND, get(operation + COMMAND) & !RUN);
        wait(timer::HZ / 10, || get(operation + STATUS) & HALTED != 0);
        set(operation + COMMAND, RESET);
        // Alguns controladores da Intel travam se consultados logo depois.
        wait(2, || false);
        let ready = || get(operation + COMMAND) & RESET == 0 && get(operation + STATUS) & NOT_READY == 0;
        if !wait(5 * timer::HZ, ready) || get(operation + PAGE_SIZE) & 1 == 0 {
            crate::log!("usb: controlador não reiniciou, estado {:#x}", get(operation + STATUS));
            return None;
        }

        let slots = limits as u8;
        let mut kept = Vec::new();
        let contexts = Frame::new().ok()?;
        let scratch = (extra >> 21 & 0x1f) << 5 | extra >> 27;
        if scratch > 0 {
            let list = Frame::new().ok()?;
            for i in 0..scratch.min(512) as usize {
                let page = Frame::new().ok()?;
                list.put(i * 8, &split(page.address()));
                kept.push(page);
            }
            contexts.put(0, &split(list.address()));
            kept.push(list);
        }
        let (events, segments) = (Frame::new().ok()?, Frame::new().ok()?);
        let [low, high] = split(events.address());
        segments.put(0, &[low, high, EVENTS as u32, 0]);
        let commands = Ring::new().ok()?;
        let wide = caps & 1 != 0;
        let used = [&events, &segments, &contexts, &commands.frame];
        if !wide && used.into_iter().chain(&kept).any(|f| f.address() >= 1 << 32) {
            return None;
        }

        set(operation + CONFIGURE, slots.into());
        set_long(operation + CONTEXTS, contexts.address());
        set_long(operation + RING_CONTROL, commands.position());
        let runtime = regs + u64::from(runtime);
        set(runtime + 0x28, 1);
        set_long(runtime + 0x38, events.address());
        set_long(runtime + 0x30, segments.address());
        kept.push(segments);
        set(operation + COMMAND, RUN);
        if !wait(timer::HZ, || get(operation + STATUS) & HALTED == 0) {
            return None;
        }
        Some(Self {
            regs,
            operation,
            runtime,
            doorbells: regs + u64::from(doorbells),
            context: if caps & 1 << 2 != 0 { 64 } else { 32 },
            commands,
            command_result: None,
            command_at: 0,
            events,
            next_event: 0,
            event_cycle: 1,
            port_count: (limits >> 24) as u8,
            slots: (0..=slots).map(|_| None).collect(),
            contexts,
            _kept: kept,
            dead: false,
        })
    }

    fn slot(&mut self, h: Handle) -> Res<&mut Slot> {
        let s = self.slots.get_mut(usize::from(h.slot)).and_then(Option::as_mut);
        s.filter(|s| s.serial == h.serial).ok_or(Error::Gone)
    }

    fn endpoint(&mut self, h: Handle, index: u8) -> Res<&mut Endpoint> {
        self.slot(h)?.endpoints[usize::from(index & 31)].as_deref_mut().ok_or(Error::Gone)
    }

    fn ring_bell(&self, slot: u8, target: u8) {
        fence(Ordering::SeqCst);
        set(self.doorbells + u64::from(slot) * 4, target.into());
    }

    /// Trata tudo o que o controlador já avisou.
    fn poll(&mut self) {
        let mut any = false;
        // O limite impede que um dispositivo que não para de avisar prenda o relógio.
        for _ in 0..EVENTS {
            let at = self.next_event * 16;
            let flags = self.events.get(at + 12);
            if flags & 1 != self.event_cycle {
                break;
            }
            fence(Ordering::SeqCst);
            let address = u64::from(self.events.get(at + 4)) << 32 | u64::from(self.events.get(at));
            let info = self.events.get(at + 8);
            any = true;
            self.next_event += 1;
            if self.next_event == EVENTS {
                self.next_event = 0;
                self.event_cycle ^= 1;
            }
            let (code, slot) = ((info >> 24) as u8, (flags >> 24) as u8);
            match flags >> 10 & 0x3f {
                COMMAND_EVENT if address == self.command_at => self.command_result = Some((code, slot)),
                TRANSFER_EVENT => {
                    let index = (flags >> 16 & 31) as u8;
                    if self.transferred(slot, index, address, code, (info & 0xff_ffff) as usize) {
                        self.ring_bell(slot, index);
                    }
                }
                _ => {}
            }
        }
        if any {
            // O bit 3 confirma que os avisos foram vistos.
            set_long(self.runtime + 0x38, self.events.address() + self.next_event as u64 * 16 | 1 << 3);
        }
        let status = get(self.operation + STATUS);
        if status == u32::MAX || status & (HALTED | 1 << 2 | 1 << 12) != 0 {
            self.dead = true;
        }
    }

    /// Uma transferência andou. `true` se outra já entrou na fila.
    fn transferred(&mut self, slot: u8, index: u8, address: u64, code: u8, left: usize) -> bool {
        let Some(Some(s)) = self.slots.get_mut(usize::from(slot)) else { return false };
        let Some(e) = s.endpoints[usize::from(index)].as_deref_mut() else { return false };
        let Some(p) = &mut e.pending else { return false };
        // Um aviso atrasado, de um pedido que já terminou, aponta para fora deste.
        let block = address.wrapping_sub(e.ring.frame.address()) as usize / 16;
        let step = (block + LAST).wrapping_sub(p.start) % LAST;
        let inside = block < LAST && step < p.blocks;
        let result = match code {
            SUCCESS | SHORT if !inside => return false,
            SUCCESS | SHORT => {
                let before = if p.control { 0 } else { step * PAGE as usize };
                let size = if p.control { p.len } else { (p.len - before).min(PAGE as usize) };
                if !p.control || step == 1 && p.blocks == 3 {
                    p.got = Some(before + size.saturating_sub(left));
                }
                if step + 1 < p.blocks && (p.control || code != SHORT) {
                    return false;
                }
                Ok(p.got.unwrap_or(p.len).min(p.len))
            }
            // Parado a pedido: quem pediu já sabe.
            26..=28 => return false,
            _ => Err(Error::Failed(code)),
        };
        e.pending = None;
        let Some((listener, frame, size)) = &mut e.listener else {
            e.result = Some(result);
            return false;
        };
        let Ok(n) = result else {
            e.result = Some(result);
            return false;
        };
        let mut whole = [0; 64];
        let n = n.min(whole.len());
        frame.read(0, &mut whole[..n]);
        let mut b: [u8; 8] = *whole.first_chunk().expect("são 64");
        match listener {
            Listener::Pad(model, i) => pads::update(*i, |old| model.read(&whole[..n], old)),
            Listener::Keyboard(k) if n >= 3 => {
                b[n.min(8)..].fill(0);
                k.report(b, timer::ticks(), input::key);
            }
            Listener::Mouse => {
                if let Some(m) = hid::mouse(&b[..n.min(8)]) {
                    input::mouse(m.dx, m.dy, m.wheel, m.buttons);
                }
            }
            Listener::Keyboard(_) => {}
        }
        let buffer = (frame.address(), *size as u32);
        e.queue(&[buffer], true);
        true
    }
}

impl Endpoint {
    /// Põe na fila uma transferência de dados. Cada pedaço, menos o último, tem uma página.
    fn queue(&mut self, pieces: &[(u64, u32)], input: bool) {
        let len: u32 = pieces.iter().map(|p| p.1).sum();
        let mut blocks = [[0; 4]; MAX_PIECES];
        let mut left = len;
        for (i, (address, size)) in pieces.iter().enumerate() {
            left -= size;
            let [low, high] = split(*address);
            // Quantos pacotes ainda faltam depois deste pedaço.
            let packets = left.div_ceil(self.max_packet).min(31);
            let end = if i + 1 == pieces.len() { 1 << 5 } else { 1 << 4 };
            blocks[i] = [low, high, size | packets << 17, NORMAL << 10 | end | u32::from(input) << 2];
        }
        let start = self.ring.push(&blocks[..pieces.len()]);
        self.start(start, pieces.len(), false, len as usize);
    }

    fn start(&mut self, start: usize, blocks: usize, control: bool, len: usize) {
        self.result = None;
        self.pending = Some(Pending { start, blocks, control, len, got: None });
    }
}
pub const MAX_PIECES: usize = 16;

/// Nos primeiros PCs com USB 3 da Intel, as portas começam ligadas ao controlador antigo.
fn share_ports(f: pci::Function) {
    let (vendor, device) = f.vendor_and_device();
    if vendor == 0x8086 && matches!(device, 0x1e31 | 0x8c31 | 0x9c31 | 0x8cb1 | 0x9cb1) {
        // SAFETY: registradores documentados pela Intel: passa ao xHCI todas as portas que
        // a placa permite.
        unsafe {
            f.write(0xd8, f.read(0xdc));
            f.write(0xd0, f.read(0xd4));
        }
    }
}

/// Procura os controladores e os inicia. Devolve quantos funcionam.
pub fn init() -> usize {
    for f in pci::functions().filter(|f| f.class() == CLASS_XHCI) {
        match Host::attach(f) {
            Some(h) => HOSTS.lock().push(h),
            None => {
                let (vendor, device) = f.vendor_and_device();
                crate::log!("usb: controlador {vendor:04x}:{device:04x} recusado");
            }
        }
    }
    count()
}

/// Trata o que chegou em todos os controladores. Pode ser chamada de interrupções.
pub fn poll() {
    HOSTS.lock().iter_mut().filter(|h| !h.dead).for_each(Host::poll);
}

/// Repete as teclas que continuam apertadas.
pub fn repeat_keys() {
    let now = timer::ticks();
    for s in HOSTS.lock().iter_mut().flat_map(|h| h.slots.iter_mut().flatten()) {
        for e in s.endpoints.iter_mut().flatten() {
            if let Some((Listener::Keyboard(k), ..)) = &mut e.listener {
                k.tick(now, input::key);
            }
        }
    }
}

/// Executa uma ordem e devolve o número do dispositivo que o controlador informou.
fn order(host: usize, slot: u8, order: Order) -> Res<u8> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _guard = BUSY.lock();
    let (kind, address, endpoint) = match order {
        Order::EnableSlot => (9, 0, 0),
        Order::DisableSlot => (10, 0, 0),
        Order::Address | Order::Configure | Order::Evaluate => {
            let input = with(host, |h| h.slots[usize::from(slot)].as_ref().map(|s| s.input.address()));
            let kind = match order {
                Order::Address => 11,
                Order::Configure => 12,
                _ => 13,
            };
            (kind, input.ok_or(Error::Gone)?, 0)
        }
        Order::ResetEndpoint(e) => (14, 0, e),
        Order::StopEndpoint(e) => (15, 0, e),
        Order::SetDequeue(e, at) => (16, at, e),
    };
    with(host, |h| {
        let [low, high] = split(address);
        let flags = kind << 10 | u32::from(endpoint) << 16 | u32::from(slot) << 24;
        h.command_result = None;
        h.command_at = h.commands.frame.address() + h.commands.next as u64 * 16;
        h.commands.push(&[[low, high, 0, flags]]);
        h.ring_bell(0, 0);
    });
    let mut done = None;
    wait(5 * timer::HZ, || {
        poll();
        let (result, dead) = with(host, |h| (h.command_result.take(), h.dead));
        done = result;
        result.is_some() || dead
    });
    match done {
        Some((SUCCESS, slot)) => Ok(slot),
        Some((code, _)) => Err(Error::Failed(code)),
        None => {
            // Sem resposta a uma ordem, nada mais neste controlador é confiável.
            crate::log!("usb: controlador {host} não respondeu");
            with(host, |h| h.dead = true);
            Err(Error::Timeout)
        }
    }
}

/// Portas de um controlador: o registrador de estado.
pub fn port(host: usize, port: u8) -> u32 {
    with(host, |h| if h.dead { 0 } else { get(h.operation + PORTS + u64::from(port - 1) * 16) })
}
pub fn port_count(host: usize) -> u8 {
    with(host, |h| h.port_count)
}

pub const CONNECTED: u32 = 1;
pub const ENABLED: u32 = 1 << 1;
const PORT_RESET: u32 = 1 << 4;
const POWER: u32 = 1 << 9;
pub const CONNECT_CHANGE: u32 = 1 << 17;
const RESET_CHANGE: u32 = 1 << 21;
const WARM_RESET: u32 = 1 << 31;
/// Todos os avisos de mudança, que se apagam escrevendo 1.
const CHANGES: u32 = 0x7f << 17;

pub fn set_port(host: usize, port: u8, bits: u32) {
    /// Escrever 1 nos outros bits teria efeito.
    const KEEP: u32 = 0x4e00_ffe9 & !PORT_RESET;
    with(host, |h| {
        let at = h.operation + PORTS + u64::from(port - 1) * 16;
        set(at, get(at) & KEEP | bits);
    });
}

pub fn power_ports(host: usize) {
    for p in 1..=port_count(host) {
        if port(host, p) & POWER == 0 {
            set_port(host, p, POWER);
        }
    }
}

/// Reinicia o que estiver na porta. Devolve a velocidade dele.
pub fn reset_port(host: usize, p: u8) -> Option<u8> {
    let usb3 = with(host, |h| h.is_usb3(p));
    set_port(host, p, CHANGES);
    // Em USB 3 a porta costuma se ligar sozinha.
    if !(usb3 && port(host, p) & ENABLED != 0) {
        set_port(host, p, if usb3 { WARM_RESET } else { PORT_RESET });
        let done = |v: u32| v & (RESET_CHANGE | 1 << 19) != 0 && v & PORT_RESET == 0;
        if !wait(timer::HZ, || done(port(host, p))) {
            return None;
        }
    }
    set_port(host, p, CHANGES);
    // Tempo para o dispositivo se recuperar.
    wait(3, || false);
    let v = port(host, p);
    (v & (CONNECTED | ENABLED) == CONNECTED | ENABLED).then_some((v >> 10 & 0xf) as u8)
}

impl Host {
    /// A porta é das que só falam USB 3?
    fn is_usb3(&self, port: u8) -> bool {
        let mut at = u64::from(get(self.regs + 0x10) >> 16) * 4;
        for _ in 0..64 {
            if at == 0 || at + 16 > 0x1_0000 {
                break;
            }
            let v = get(self.regs + at);
            if v & 0xff == 2 && v >> 24 >= 3 {
                let range = get(self.regs + at + 8);
                let (first, n) = (range as u8, (range >> 8) as u8);
                if port >= first && port - first < n {
                    return true;
                }
            }
            match v >> 8 & 0xff {
                0 => break,
                next => at += u64::from(next) * 4,
            }
        }
        false
    }
}

/// Índice que o controlador usa para um ponto.
pub fn index(address: u8) -> u8 {
    (address & 15) * 2 + (address >> 7)
}

/// Endereço da primeira parte de um cadastro de entrada, e as partes que ele altera.
fn describe(h: &Host, s: &Slot, place: &Place, entries: u8, hub: Option<HubInfo>) {
    let (tt_slot, tt_port) = place.translator.unwrap_or_default();
    let info = hub.unwrap_or_default();
    s.input.put(
        h.context,
        &[
            place.route | u32::from(place.speed) << 20 | u32::from(hub.is_some()) << 26 | u32::from(entries) << 27,
            u32::from(place.port) << 16 | u32::from(info.ports) << 24,
            u32::from(tt_slot) | u32::from(tt_port) << 8 | u32::from(info.think_time) << 16,
            0,
        ],
    );
}

fn describe_endpoint(h: &Host, s: &Slot, index: u8, kind: u32, burst: u32, interval: u32) {
    let Some(e) = &s.endpoints[usize::from(index)] else { return };
    let [low, high] = split(e.ring.position());
    let periodic = kind == 7 || kind == 3;
    let payload = if periodic { e.max_packet * (burst + 1) } else { 0 };
    let average = if index == 1 { 8 } else { e.max_packet.min(1024) };
    let words =
        [interval << 16, 3 << 1 | kind << 3 | burst << 8 | e.max_packet << 16, low, high, average | payload << 16];
    s.input.put(h.context * (usize::from(index) + 1), &words);
}

fn endpoint(max_packet: u16) -> Res<Box<Endpoint>> {
    Ok(Box::new(Endpoint {
        ring: Ring::new()?,
        max_packet: u32::from(max_packet).max(1),
        pending: None,
        result: None,
        listener: None,
    }))
}

/// Cadastra o dispositivo que acabou de ser reiniciado e lhe dá um endereço.
pub fn open(place: &Place) -> Res<Handle> {
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let max_packet = match place.speed {
        SUPER.. => 512,
        HIGH => 64,
        _ => 8,
    };
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let mut new = Slot { serial, output: Frame::new()?, input: Frame::new()?, endpoints: [const { None }; 32] };
    new.endpoints[1] = Some(endpoint(max_packet)?);
    let slot = order(place.host, 0, Order::EnableSlot)?;
    let handle = Handle { host: place.host, slot, serial };
    let known = with(place.host, |h| {
        let Some(home) = h.slots.get_mut(usize::from(slot)) else { return false };
        *home = Some(new);
        let s = h.slots[usize::from(slot)].as_ref().unwrap();
        s.input.put(0, &[0, 0b11]);
        describe(h, s, place, 1, None);
        describe_endpoint(h, s, 1, 4, 0, 0);
        h.contexts.put(usize::from(slot) * 8, &split(s.output.address()));
        true
    });
    if !known {
        return Err(Error::Gone);
    }
    if let Err(e) = order(place.host, slot, Order::Address) {
        close(handle);
        return Err(e);
    }
    // Pela especificação USB, até 2 ms para o endereço valer.
    wait(1, || false);
    Ok(handle)
}

/// Esquece um dispositivo e devolve a memória dele.
pub fn close(h: Handle) {
    let here = with(h.host, |host| host.slot(h).is_ok() && !host.dead);
    let stopped = here && order(h.host, h.slot, Order::DisableSlot).is_ok();
    let old = with(h.host, |host| {
        host.slot(h).ok()?;
        host.contexts.put(usize::from(h.slot) * 8, &[0, 0]);
        host.slots[usize::from(h.slot)].take()
    });
    let Some(mut old) = old else { return };
    for e in old.endpoints.iter_mut().flatten() {
        match &mut e.listener {
            Some((Listener::Keyboard(k), ..)) => k.release(input::key),
            Some((Listener::Pad(_, i), ..)) => pads::close(*i),
            _ => {}
        }
    }
    if !stopped {
        // O controlador pode ainda usar esta memória: melhor perdê-la.
        core::mem::forget(old);
    }
}

/// Tamanho real do pacote de controle, que os dispositivos lentos só dizem depois.
pub fn set_control_packet(h: Handle, size: u16) -> Res<()> {
    with(h.host, |host| {
        host.endpoint(h, 1)?.max_packet = size.max(8).into();
        let host = &*host;
        let s = host.slots[usize::from(h.slot)].as_ref().ok_or(Error::Gone)?;
        s.input.put(0, &[0, 0b10]);
        describe_endpoint(host, s, 1, 4, 0, 0);
        Ok(())
    })?;
    order(h.host, h.slot, Order::Evaluate).map(drop)
}

/// Liga os pontos de uma configuração já escolhida no dispositivo, e diz se ele é um hub.
pub fn configure(h: Handle, place: &Place, points: &[usb::descriptor::Endpoint], hub: Option<HubInfo>) -> Res<()> {
    use usb::descriptor::Kind;
    let mut rings = Vec::new();
    for p in points {
        rings.push((index(p.address), endpoint(p.max_packet)?));
    }
    with(h.host, |host| {
        let s = host.slot(h)?;
        let mut added = 1;
        for (i, e) in rings {
            added |= 1 << i;
            s.endpoints[usize::from(i)] = Some(e);
        }
        let host = &*host;
        let s = host.slots[usize::from(h.slot)].as_ref().ok_or(Error::Gone)?;
        s.input.put(0, &[0, added]);
        let entries = (31 - u32::leading_zeros(added)).max(1);
        describe(host, s, place, entries as u8, hub);
        for p in points {
            let input = p.address & 0x80 != 0;
            let kind = match p.kind {
                Kind::Bulk => 2,
                Kind::Interrupt => 3,
                _ => return Err(Error::Failed(0)),
            } + if input { 4 } else { 0 };
            let every = u32::from(p.interval.max(1));
            let interval = match (p.kind, place.speed) {
                (Kind::Bulk, _) => 0,
                (_, HIGH..) => every.min(16) - 1,
                // Em milissegundos; o controlador conta em potências de 125 µs.
                _ => (every * 8).ilog2().clamp(3, 10),
            };
            describe_endpoint(host, s, index(p.address), kind, p.burst.into(), interval);
        }
        Ok(())
    })?;
    order(h.host, h.slot, Order::Configure).map(drop)
}

/// Põe um ponto parado por erro de volta a funcionar, com a fila vazia.
pub fn recover(h: Handle, index: u8) -> Res<()> {
    const HALTED: u32 = 2;
    const RUNNING: u32 = 1;
    let state = with(h.host, |host| {
        let context = host.context;
        host.slot(h).map(|s| s.output.get(context * usize::from(index)) & 7)
    })?;
    match state {
        HALTED => _ = order(h.host, h.slot, Order::ResetEndpoint(index))?,
        // Pode parar sozinho entre a consulta e a ordem.
        RUNNING => _ = order(h.host, h.slot, Order::StopEndpoint(index)),
        _ => {}
    }
    let at = with(h.host, |host| {
        let e = host.endpoint(h, index)?;
        e.pending = None;
        Ok(e.ring.position())
    })?;
    order(h.host, h.slot, Order::SetDequeue(index, at)).map(drop)
}

/// Espera o fim do que está em andamento em um ponto.
fn finish(h: Handle, index: u8, ticks: u64) -> Res<usize> {
    let mut done = None;
    wait(ticks, || {
        poll();
        done = with(h.host, |host| {
            if host.dead {
                return Some(Err(Error::Gone));
            }
            host.endpoint(h, index).map_or_else(|e| Some(Err(e)), |e| e.result.take())
        });
        done.is_some()
    });
    let result = done.unwrap_or(Err(Error::Timeout));
    if !matches!(result, Ok(_) | Err(Error::Gone)) {
        recover(h, index)?;
    }
    result
}

/// Transfere dados. Cada pedaço, menos o último, deve ter uma página inteira.
pub fn transfer(h: Handle, index: u8, pieces: &[(u64, u32)], ticks: u64) -> Res<usize> {
    with(h.host, |host| {
        host.endpoint(h, index)?.queue(pieces, index & 1 != 0);
        host.ring_bell(h.slot, index);
        Ok(())
    })?;
    finish(h, index, ticks)
}

/// Conversa de controle. `frame` recebe ou fornece os dados.
pub fn control(h: Handle, setup: Setup, frame: &Frame) -> Res<usize> {
    let (b, len) = (setup.bytes(), u32::from(setup.length));
    assert!(u64::from(len) <= PAGE);
    let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let input = setup.reads();
    let stage = match (len, input) {
        (0, _) => 0,
        (_, false) => 2,
        (_, true) => 3,
    };
    let [low, high] = split(frame.address());
    let all = [
        [word(0), word(4), 8, SETUP << 10 | 1 << 6 | stage << 16],
        [low, high, len, DATA << 10 | 1 << 2 | u32::from(input) << 16],
        // A confirmação vai no sentido contrário ao dos dados.
        [0, 0, 0, FINISH << 10 | 1 << 5 | u32::from(len == 0 || !input) << 16],
    ];
    with(h.host, |host| {
        let e = host.endpoint(h, 1)?;
        // São três pedidos independentes para o controlador.
        let start = e.ring.push(&all[..1]);
        if len > 0 {
            e.ring.push(&all[1..2]);
        }
        e.ring.push(&all[2..]);
        e.start(start, if len > 0 { 3 } else { 2 }, true, len as usize);
        host.ring_bell(h.slot, 1);
        Ok(())
    })?;
    finish(h, 1, 2 * timer::HZ)
}

/// Passa a receber os relatórios de um teclado, mouse ou controle.
pub fn listen(h: Handle, index: u8, listener: Listener, size: u16) -> Res<()> {
    let frame = Frame::new()?;
    with(h.host, |host| {
        let e = host.endpoint(h, index)?;
        let size = usize::from(size).clamp(1, 64);
        let buffer = (frame.address(), size as u32);
        e.listener = Some((listener, frame, size));
        e.queue(&[buffer], true);
        host.ring_bell(h.slot, index);
        Ok(())
    })
}

/// Recomeça a escutar os pontos que pararam por erro. Chamada fora de interrupções.
pub fn restart_listeners(h: Handle, index: u8) -> Res<()> {
    let failed =
        with(h.host, |host| host.endpoint(h, index).map(|e| e.listener.is_some() && e.result.take().is_some()))?;
    if !failed {
        return Ok(());
    }
    recover(h, index)?;
    with(h.host, |host| {
        let e = host.endpoint(h, index)?;
        let Some((_, frame, size)) = &e.listener else { return Ok(()) };
        let buffer = (frame.address(), *size as u32);
        e.queue(&[buffer], true);
        host.ring_bell(h.slot, index);
        Ok(())
    })
}
