//! Comandos sobre o computador: o que há nele, a disposição do teclado, o registro para
//! diagnóstico e como desligar.

use crate::arch::{cores, cpu, input, pci, power, serial, timer};
use crate::disk::{self, Shared};
use crate::{mm, net, println, sound, usb};
use abi::net::NetError;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use base::keyboard::Layout;
use fs::Files;

const LAYOUT_FILE: &str = "/sistema/teclado.txt";
const VOLUME_FILE: &str = "/sistema/volume.txt";
const LOG_FILE: &str = "/sistema/registro.txt";
const LAYOUTS: [(&str, Layout); 3] =
    [("internacional", Layout::International), ("americano", Layout::American), ("abnt2", Layout::Abnt2)];

/// Executa um comando deste módulo. `false` se não for um deles.
pub fn command(name: &str, rest: &str) -> bool {
    match name {
        "hardware" => hardware().iter().for_each(|l| println!("{l}")),
        "rede" => net::describe().iter().for_each(|l| println!("{l}")),
        "ping" => ping(rest),
        "teclado" => layout(rest),
        "volume" => volume(rest),
        "registro" => match save_log() {
            true => println!("Gravado em {LOG_FILE}"),
            false => println!("registro: não foi possível gravar no disco"),
        },
        "desligar" => {
            disk::close();
            power::off();
            println!("Este computador não aceitou desligar pelo sistema. Já é seguro usar o botão.");
        }
        "reiniciar" => {
            disk::close();
            power::restart()
        }
        _ => return false,
    }
    true
}

fn write(path: &str, data: &[u8]) -> bool {
    // A pasta pode já existir.
    let _ = Shared.create_dir("/sistema");
    disk::write_file(path, data).and_then(|()| Shared.sync()).is_ok()
}

fn volume(what: &str) {
    if !sound::present() {
        return println!("volume: não há placa de som com saída analógica neste computador");
    }
    let (now, muted) = sound::volume();
    match (what, what.parse()) {
        ("", _) => {}
        ("mudo", _) => sound::set_volume(now, !muted),
        (_, Ok(v @ 0..=100)) => sound::set_volume(v, false),
        _ => return println!("uso: volume 50, ou volume mudo"),
    }
    let (now, muted) = sound::volume();
    println!("Volume {now} de 100{}", if muted { ", mudo" } else { "" });
    if !what.is_empty() && !save_volume() {
        println!("volume: vale só até desligar, porque não foi possível gravar a escolha");
    }
}

fn ping(name: &str) {
    if name.is_empty() {
        return println!("uso: ping COMPUTADOR, como em: ping example.com");
    }
    let result = net::resolve(name).and_then(|ip| net::ping(ip).map(|t| (ip, t)));
    match result {
        Ok((ip, 0)) => println!("{ip} respondeu em menos de {} ms", 1000 / timer::HZ),
        Ok((ip, ticks)) => println!("{ip} respondeu em cerca de {} ms", ticks * 1000 / timer::HZ),
        Err(NetError::NoName) => println!("ping: ninguém conhece o nome {name}"),
        Err(NetError::Unreachable) => println!("ping: sem rede; veja o comando rede"),
        Err(NetError::TimedOut) => println!("ping: {name} não respondeu"),
        Err(e) => println!("ping: {e:?}"),
    }
}

fn layout(rest: &str) {
    if rest.is_empty() {
        let now = LAYOUTS.iter().find(|l| l.1 == input::layout()).map_or("", |l| l.0);
        println!("Teclado {now}. Para trocar: teclado internacional, americano ou abnt2");
        return;
    }
    let Some((name, layout)) = LAYOUTS.iter().find(|l| l.0 == rest) else {
        println!("uso: teclado internacional, teclado americano ou teclado abnt2");
        return;
    };
    input::set_layout(*layout);
    if !write(LAYOUT_FILE, name.as_bytes()) {
        println!("teclado: vale só até desligar, porque não foi possível gravar a escolha");
    }
}

/// Usa a disposição escolhida antes ou, na falta dela, a americana com teclas mortas.
pub fn load_layout() {
    let saved = disk::read_file(&mut Shared, LAYOUT_FILE, 64).unwrap_or_default();
    let chosen = LAYOUTS.iter().find(|l| l.0.as_bytes() == saved.trim_ascii());
    input::set_layout(chosen.map_or(Layout::International, |l| l.1));
}

/// O volume que ficou da última vez.
pub fn load_volume() {
    let saved = disk::read_file(&mut Shared, VOLUME_FILE, 64).unwrap_or_default();
    let text = core::str::from_utf8(&saved).unwrap_or_default();
    let mut words = text.split_whitespace();
    if let Some(volume) = words.next().and_then(|w| w.parse().ok()) {
        sound::set_volume(volume, words.next() == Some("mudo"));
    }
}

pub fn save_volume() -> bool {
    let (volume, muted) = sound::volume();
    write(VOLUME_FILE, format!("{volume}{}\n", if muted { " mudo" } else { "" }).as_bytes())
}

/// Grava o que já foi mostrado desde o início, para ser lido em outro computador.
pub fn save_log() -> bool {
    write(LOG_FILE, &serial::kept())
}

pub fn log_hardware() {
    hardware().iter().for_each(|l| crate::log!("{l}"));
}

fn hardware() -> Vec<String> {
    let kind = |class: u32| match class >> 8 {
        0x0101 => "disco IDE",
        0x0106 => "disco SATA",
        0x0104 => "RAID",
        0x0108 => "disco NVMe",
        0x0200 => "rede",
        0x0280 => "rede sem fio",
        0x0300 | 0x0302 | 0x0380 => "vídeo",
        0x0401 | 0x0403 => "som",
        0x0600 | 0x0601 | 0x0604 | 0x0680 => "placa-mãe",
        0x0c03 => "USB",
        0x0c05 => "SMBus",
        _ => "outro",
    };
    let acpi = power::acpi();
    let mut out = Vec::from([
        format!("Processador  {}, {} núcleos, {} em uso", cpu::brand(), acpi.cpus.len().max(1), cores::count()),
        format!("Memória      {} MiB", mm::stats().usable_frames / 256),
    ]);
    out.extend(pci::functions().map(|f| {
        let ((vendor, device), class) = (f.vendor_and_device(), f.class());
        format!("PCI          {vendor:04x}:{device:04x} {} ({class:06x})", kind(class))
    }));
    out.extend(usb::describe().into_iter().map(|d| format!("USB          {d}")));
    out
}
