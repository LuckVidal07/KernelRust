//! Dispositivos USB: descobre o que está ligado, também atrás de hubs, e entrega cada um
//! a quem sabe usá-lo.
//!
//! A tarefa do console chama `update` quando não tem o que fazer. Assim, um teclado
//! ligado com o sistema já funcionando também é reconhecido.

mod storage;
mod xhci;

use crate::arch::timer;
use crate::pads;
use crate::sync::{Mutex, wait};
use ::usb::Setup;
use ::usb::descriptor::{self, Kind};
use ::usb::{hid, pad};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
pub use storage::Disk;
use xhci::{Error, FULL, Frame, HIGH, Handle, HubInfo, LOW, Listener, Place, SUPER};

type Res<T> = Result<T, Error>;

struct Device {
    place: Place,
    handle: Handle,
    /// Portas, se for um hub.
    ports: u8,
    /// É um disco?
    drive: bool,
    /// Pontos de teclado, mouse e controle.
    listeners: Vec<u8>,
    name: String,
}

struct Tree {
    devices: Vec<Device>,
    /// Lugares em que algo está ligado mas não funcionou. Só valem até ser retirado.
    refused: Vec<Place>,
    /// Discos que ninguém pegou ainda.
    disks: Vec<Disk>,
}

static TREE: Mutex<Tree> = Mutex::new(Tree { devices: Vec::new(), refused: Vec::new(), disks: Vec::new() });

/// Inicia os controladores e reconhece o que já está ligado.
pub fn init() {
    let n = xhci::init();
    (0..n).for_each(xhci::power_ports);
    if n > 0 {
        // Tempo, pela especificação, até a energia e as conexões ficarem estáveis.
        wait(timer::HZ / 5, || false);
        TREE.lock().scan();
    }
}

/// Trabalho feito a cada tique, dentro da interrupção do relógio.
pub fn poll() {
    xhci::poll();
    xhci::repeat_keys();
}

/// Procura o que foi ligado ou retirado, de tempos em tempos.
pub fn update() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = timer::ticks();
    if xhci::count() > 0 && now >= NEXT.load(Ordering::Relaxed) {
        TREE.lock().scan();
        NEXT.store(timer::ticks() + timer::HZ / 2, Ordering::Relaxed);
    }
}

/// Discos encontrados desde a última chamada.
pub fn take_disks() -> Vec<Disk> {
    core::mem::take(&mut TREE.lock().disks)
}

/// Uma linha para cada dispositivo.
pub fn describe() -> Vec<String> {
    let speed = |s| match s {
        LOW => "1,5 Mbit/s",
        FULL => "12 Mbit/s",
        HIGH => "480 Mbit/s",
        _ => "5 Gbit/s ou mais",
    };
    TREE.lock().devices.iter().map(|d| format!("{}, {}", d.name, speed(d.place.speed))).collect()
}

// Pedidos aos hubs e recursos das portas deles.
const PORT_STATUS: u8 = 0;
const CLEAR_FEATURE: u8 = 1;
const SET_FEATURE: u8 = 3;
const GET_DESCRIPTOR: u8 = 6;
const SET_CONFIGURATION: u8 = 9;
const PORT_RESET: u16 = 4;
const PORT_POWER: u16 = 8;
const CONNECT_CHANGE: u16 = 16;
const RESET_CHANGE: u16 = 20;
const MAX_DEPTH: u8 = 5;

fn read(h: Handle, setup: Setup, frame: &Frame) -> Res<Vec<u8>> {
    let n = xhci::control(h, setup, frame)?;
    let mut b = alloc::vec![0; n];
    frame.read(0, &mut b);
    Ok(b)
}

fn port_feature(h: Handle, request: u8, feature: u16, port: u8, frame: &Frame) -> Res<()> {
    xhci::control(h, Setup::new(0x23, request, feature, port.into(), 0), frame).map(drop)
}

/// Estado de uma porta de hub e o que mudou nela.
fn port_status(h: Handle, port: u8, frame: &Frame) -> Res<(u16, u16)> {
    match *read(h, Setup::new(0xa3, PORT_STATUS, 0, port.into(), 4), frame)? {
        [a, b, c, d] => Ok((u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]))),
        _ => Err(Error::Failed(0)),
    }
}

/// Reinicia o que está em uma porta de hub e devolve a velocidade dele.
fn reset_hub_port(hub: &Place, h: Handle, port: u8, frame: &Frame) -> Res<Option<u8>> {
    port_feature(h, SET_FEATURE, PORT_RESET, port, frame)?;
    let mut status = (0, 0);
    for _ in 0..50 {
        wait(2, || false);
        status = port_status(h, port, frame)?;
        if status.1 & 1 << 4 != 0 {
            break;
        }
    }
    port_feature(h, CLEAR_FEATURE, RESET_CHANGE, port, frame)?;
    wait(3, || false);
    let (status, _) = status;
    if status & 0b11 != 0b11 {
        return Ok(None);
    }
    Ok(Some(match hub.speed {
        SUPER.. => SUPER,
        _ if status & 1 << 9 != 0 => LOW,
        _ if status & 1 << 10 != 0 => HIGH,
        _ => FULL,
    }))
}

impl Tree {
    fn scan(&mut self) {
        for host in 0..xhci::count() {
            for port in 1..=xhci::port_count(host) {
                self.root_port(Place { host, port, ..Place::default() });
            }
        }
        let Ok(frame) = Frame::new() else { return };
        // Os hubs achados nesta volta entram no fim e também são vistos.
        let mut i = 0;
        while let Some(d) = self.devices.get(i) {
            let (place, handle) = (d.place, d.handle);
            for &l in &d.listeners {
                let _ = xhci::restart_listeners(handle, l);
            }
            for port in 1..=d.ports {
                if self.hub_port(&place, handle, port, &frame).is_err() {
                    break;
                }
            }
            i += 1;
        }
    }

    fn root_port(&mut self, place: Place) {
        let status = xhci::port(place.host, place.port);
        let (connected, changed) = (status & xhci::CONNECTED != 0, status & xhci::CONNECT_CHANGE != 0);
        if !self.should_open(&place, connected, changed) {
            return;
        }
        xhci::set_port(place.host, place.port, xhci::CONNECT_CHANGE);
        if changed {
            wait(timer::HZ / 10, || false);
        }
        let speed = xhci::reset_port(place.host, place.port);
        self.open(place, speed);
    }

    fn hub_port(&mut self, hub: &Place, handle: Handle, port: u8, frame: &Frame) -> Res<()> {
        let (status, change) = port_status(handle, port, frame)?;
        let place =
            Place { route: hub.route | u32::from(port) << (4 * hub.depth), depth: hub.depth + 1, speed: 0, ..*hub };
        let changed = change & 1 != 0;
        let wanted = self.should_open(&place, status & 1 != 0, changed);
        if changed {
            port_feature(handle, CLEAR_FEATURE, CONNECT_CHANGE, port, frame)?;
        }
        if !wanted {
            return Ok(());
        }
        wait(timer::HZ / 10, || false);
        let speed = reset_hub_port(hub, handle, port, frame)?;
        // Dispositivos lentos conversam por meio do hub rápido mais próximo.
        let slow = speed.is_some_and(|s| s < HIGH);
        let translator = if slow && hub.speed == HIGH { Some((handle.slot, port)) } else { hub.translator };
        self.open(Place { translator: translator.filter(|_| slow), ..place }, speed);
        Ok(())
    }

    /// Esquece o que saiu desta porta e diz se há algo novo nela.
    fn should_open(&mut self, place: &Place, connected: bool, changed: bool) -> bool {
        let same = |p: &Place| (p.host, p.port, p.route, p.depth) == (place.host, place.port, place.route, place.depth);
        if !connected || changed {
            self.remove(place);
            self.refused.retain(|p| !same(p));
        }
        connected && !self.refused.iter().any(same) && !self.devices.iter().any(|d| same(&d.place))
    }

    /// Retira o que estava em um lugar, com tudo o que vinha depois dele.
    fn remove(&mut self, place: &Place) {
        let mask = (1 << (4 * place.depth)) - 1;
        let below = |p: &Place| {
            (p.host, p.port) == (place.host, place.port) && p.depth >= place.depth && p.route & mask == place.route
        };
        // Primeiro os mais distantes.
        while let Some(i) = self.devices.iter().rposition(|d| below(&d.place)) {
            let d = self.devices.remove(i);
            crate::log!("usb: {} saiu", d.name);
            if d.drive {
                crate::println!("\nDispositivo USB retirado: {}", d.name);
            }
            self.disks.retain(|disk| !disk.belongs_to(d.handle));
            xhci::close(d.handle);
        }
    }

    fn open(&mut self, place: Place, speed: Option<u8>) {
        // Uma segunda tentativa resolve a maioria das falhas de um dispositivo recém-ligado.
        let result = speed.ok_or(Error::Failed(0)).and_then(|speed| {
            let place = Place { speed, ..place };
            self.identify(place).or_else(|e| if e == Error::Gone { Err(e) } else { self.identify(place) })
        });
        if let Err(e) = result {
            crate::log!("usb: porta {}, caminho {:x}: dispositivo recusado, {e:?}", place.port, place.route);
            self.refused.push(place);
        }
    }

    fn identify(&mut self, place: Place) -> Res<()> {
        let handle = xhci::open(&place)?;
        let result = self.set_up(place, handle);
        if result.is_err() {
            xhci::close(handle);
        }
        result
    }

    fn set_up(&mut self, place: Place, handle: Handle) -> Res<()> {
        let frame = Frame::new()?;
        let get = |kind: u8, index: u8, language: u16, length: u16| {
            let value = u16::from(kind) << 8 | u16::from(index);
            read(handle, Setup::new(0x80, GET_DESCRIPTOR, value, language, length), &frame)
        };
        // O começo do descritor diz o tamanho do pacote para ler o resto.
        if place.speed < HIGH {
            let start = get(1, 0, 0, 8)?;
            let size = *start.get(7).ok_or(Error::Failed(0))?;
            if matches!(size, 16 | 32 | 64) {
                xhci::set_control_packet(handle, size.into())?;
            }
        }
        let bytes = get(1, 0, 0, descriptor::DEVICE_SIZE as u16)?;
        let device = descriptor::device(&bytes).ok_or(Error::Failed(0))?;
        let total = descriptor::total_length(&get(2, 0, 0, 9)?).ok_or(Error::Failed(0))?;
        let bytes = get(2, 0, 0, total.min(4096))?;
        let config = descriptor::configuration(&bytes).ok_or(Error::Failed(0))?;

        const AMERICAN_ENGLISH: u16 = 0x409;
        let text = |i: u8| if i == 0 { None } else { descriptor::text(&get(3, i, AMERICAN_ENGLISH, 255).ok()?) };
        let names: Vec<String> = device.names.into_iter().filter_map(text).filter(|t| !t.is_empty()).collect();
        let name = format!("{:04x}:{:04x} {}", device.vendor, device.product, names.join(" "));

        // O que serve de cada dispositivo. Um teclado sem fio costuma ser também um mouse.
        let main = config.interfaces.iter().filter(|i| i.alternate == 0);
        let mut points = Vec::new();
        let (mut listeners, mut drives) = (Vec::new(), Vec::new());
        let mut joystick = None;
        for i in main {
            if let Some(model) = pad::model(device.vendor, device.product, i) {
                if let (Some(e), None) = (i.endpoint(Kind::Interrupt, true), &joystick) {
                    let output = i.endpoint(Kind::Interrupt, false);
                    points.push(e);
                    points.extend(output);
                    joystick = Some((model, e, output));
                }
                continue;
            }
            match i.class {
                [3, 1, kind @ (1 | 2)] => {
                    if let Some(e) = i.endpoint(Kind::Interrupt, true) {
                        points.push(e);
                        listeners.push((i.number, e, kind == 1));
                    }
                }
                [8, 6, 0x50] => {
                    if let (Some(a), Some(b)) = (i.endpoint(Kind::Bulk, true), i.endpoint(Kind::Bulk, false)) {
                        points.extend([a, b]);
                        drives.push((i.number, a.address, b.address));
                    }
                }
                _ => {}
            }
        }
        let is_hub = device.class == 9 && place.depth < MAX_DEPTH;
        let role = match (is_hub, listeners.first(), drives.is_empty()) {
            (true, ..) => "hub",
            _ if joystick.is_some() => "controle de jogo",
            (_, Some((_, _, true)), _) => "teclado",
            (_, Some(_), _) => "mouse",
            (.., false) => "disco",
            _ => "sem driver",
        };
        let name = format!("{} ({role})", name.trim());
        crate::log!("usb: porta {}, caminho {:x}: {name}", place.port, place.route);
        let ports = if role == "sem driver" {
            0
        } else {
            xhci::control(handle, Setup::new(0, SET_CONFIGURATION, config.value.into(), 0, 0), &frame)?;
            if is_hub { start_hub(&place, handle, &frame)? } else { 0 }
        };
        if !points.is_empty() {
            xhci::configure(handle, &place, &points, None)?;
        }
        for (interface, e, keyboard) in &listeners {
            // Formato simples, e avisos só quando algo muda. Alguns recusam, sem problema.
            const SET_IDLE: u8 = 0x0a;
            const SET_PROTOCOL: u8 = 0x0b;
            for request in [SET_PROTOCOL, SET_IDLE] {
                match xhci::control(handle, Setup::new(0x21, request, 0, (*interface).into(), 0), &frame) {
                    Err(Error::Gone) => return Err(Error::Gone),
                    _ => {}
                }
            }
            let listener = if *keyboard { Listener::Keyboard(hid::Keyboard::default()) } else { Listener::Mouse };
            xhci::listen(handle, xhci::index(e.address), listener, e.max_packet)?;
        }
        for (interface, input, output) in drives {
            self.disks.extend(Disk::attach(handle, interface, input, output)?);
        }
        let mut listeners: Vec<u8> = listeners.iter().map(|l| xhci::index(l.1.address)).collect();
        if let Some((model, e, output)) = joystick
            && let Some(i) = pads::open(device.vendor, device.product)
        {
            let index = xhci::index(e.address);
            // Daqui em diante, quem devolve o lugar é `xhci::close`.
            xhci::listen(handle, index, Listener::Pad(model, i), e.max_packet).inspect_err(|_| pads::close(i))?;
            listeners.push(index);
            if let (Some(start), Some(output)) = (model.start(i), output) {
                frame.write(0, &start);
                let piece = (frame.address(), model.start_len() as u32);
                match xhci::transfer(handle, xhci::index(output.address), &[piece], timer::HZ) {
                    Err(Error::Gone) => return Err(Error::Gone),
                    // Sem o aviso de ligar, alguns não mandam nada. Que fique no registro.
                    Err(e) => crate::log!("usb: o controle recusou o primeiro aviso, {e:?}"),
                    Ok(_) => {}
                }
            }
        }
        self.devices.push(Device { place, handle, ports, drive: role == "disco", listeners, name });
        Ok(())
    }
}

/// Liga as portas de um hub e devolve quantas são.
fn start_hub(place: &Place, handle: Handle, frame: &Frame) -> Res<u8> {
    let usb3 = place.speed >= SUPER;
    if usb3 {
        const SET_DEPTH: u8 = 12;
        xhci::control(handle, Setup::new(0x20, SET_DEPTH, place.depth.into(), 0, 0), frame)?;
    }
    let kind: u16 = if usb3 { 0x2a00 } else { 0x2900 };
    let bytes = read(handle, Setup::new(0xa0, GET_DESCRIPTOR, kind, 0, if usb3 { 12 } else { 15 }), frame)?;
    let hub = descriptor::hub(&bytes).ok_or(Error::Failed(0))?;
    let think_time = if place.speed == HIGH { hub.think_time } else { 0 };
    xhci::configure(handle, place, &[], Some(HubInfo { ports: hub.ports, think_time }))?;
    for port in 1..=hub.ports {
        port_feature(handle, SET_FEATURE, PORT_POWER, port, frame)?;
    }
    wait(u64::from(hub.power_delay) / 10 + 11, || false);
    Ok(hub.ports)
}
