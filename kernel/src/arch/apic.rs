//! Controladores de interrupção: o APIC local, que também marca o tempo, e os I/O
//! APICs, que trazem o teclado, o mouse e a serial. O 8259 antigo fica calado, porque
//! PCs atuais podem nem tê-lo.

use super::cpu::{outb, rdmsr, wrmsr};
use super::power;
use crate::mm;
use core::sync::atomic::{AtomicU64, Ordering};

/// Vetor da linha 0. As linhas antigas ocupam os 16 a partir deste.
pub const FIRST: u8 = 32;
/// Não pede confirmação.
pub const SPURIOUS_VECTOR: u32 = 0xff;

const APIC_BASE: u32 = 0x1b;
const ID: u32 = 0x20;
const PRIORITY: u32 = 0x80;
const END: u32 = 0xb0;
const SPURIOUS: u32 = 0xf0;
const IN_SERVICE: u32 = 0x100;
const COMMAND: u32 = 0x300;
const LVT_TIMER: u32 = 0x320;
const LVT_LINT0: u32 = 0x350;
const COUNT_START: u32 = 0x380;
const COUNT_NOW: u32 = 0x390;
const DIVIDE: u32 = 0x3e0;
const MASKED: u32 = 1 << 16;
const PERIODIC: u32 = 1 << 17;
const BY_16: u32 = 3;

/// Endereço dos registradores, ou zero no modo x2APIC, em que são MSRs.
static REGISTERS: AtomicU64 = AtomicU64::new(0);

fn read(reg: u32) -> u32 {
    match REGISTERS.load(Ordering::Relaxed) {
        // SAFETY: registrador do APIC local, no modo em que o firmware o deixou.
        0 => unsafe { rdmsr(0x800 + (reg >> 4)) as u32 },
        // SAFETY: área mapeada em `init`.
        at => unsafe { ((at + u64::from(reg)) as *const u32).read_volatile() },
    }
}

fn write(reg: u32, v: u32) {
    match REGISTERS.load(Ordering::Relaxed) {
        // SAFETY: ver `read`; só este módulo os altera.
        0 => unsafe { wrmsr(0x800 + (reg >> 4), v.into()) },
        // SAFETY: idem.
        at => unsafe { ((at + u64::from(reg)) as *mut u32).write_volatile(v) },
    }
}

pub fn init() {
    // SAFETY: inicialização documentada do 8259, com interrupções desligadas. Suas linhas
    // vão para vetores fora das exceções e ficam todas bloqueadas.
    unsafe {
        for (command, data, vector, wiring) in [(0x20, 0x21, 0xf0, 4), (0xa0, 0xa1, 0xf8, 2)] {
            outb(command, 0x11);
            outb(data, vector);
            outb(data, wiring);
            outb(data, 0x01);
            outb(data, 0xff);
        }
    }
    // SAFETY: todo processador x86_64 tem APIC local; só o liga, sem trocar de modo.
    let base = unsafe {
        let base = rdmsr(APIC_BASE) | 1 << 11;
        wrmsr(APIC_BASE, base);
        base
    };
    if base & 1 << 10 == 0 {
        let at = mm::map_device(base & 0xf_ffff_f000, 0x1000).expect("mapear o APIC local");
        REGISTERS.store(at, Ordering::Relaxed);
    }
    write(LVT_TIMER, MASKED);
    write(LVT_LINT0, MASKED);
    write(PRIORITY, 0);
    write(SPURIOUS, 1 << 8 | SPURIOUS_VECTOR);
    // Confirma o que o firmware tenha deixado em andamento: bloquearia o relógio.
    for _ in 0..256 {
        if (0..8).all(|i| read(IN_SERVICE + i * 0x10) == 0) {
            break;
        }
        end();
    }
    mask_all();
    rest_others();
    for irq in [1, 4, 12] {
        route(irq);
    }
}

/// Põe os outros núcleos à espera, dentro do próprio processador. O firmware os deixa em
/// um laço na memória dele, que em alguns casos gira sem parar.
fn rest_others() {
    const INIT: u32 = 5 << 8;
    const ASSERT: u32 = 1 << 14;
    const ALL_BUT_ME: u32 = 3 << 18;
    write(COMMAND, ALL_BUT_ME | ASSERT | INIT);
}

/// Confirma a interrupção em andamento.
pub fn end() {
    write(END, 0);
}

/// Conta livremente, para medir a velocidade. Devolve o que já contou.
pub fn count_from_start() {
    write(DIVIDE, BY_16);
    write(LVT_TIMER, MASKED | u32::from(FIRST));
    write(COUNT_START, u32::MAX);
}
pub fn counted() -> u32 {
    u32::MAX - read(COUNT_NOW)
}

/// Uma interrupção no vetor `FIRST` a cada `count`.
pub fn start_timer(count: u32) {
    write(DIVIDE, BY_16);
    write(LVT_TIMER, PERIODIC | u32::from(FIRST));
    write(COUNT_START, count);
}

/// Um I/O APIC mapeado.
#[derive(Clone, Copy)]
struct Chip(u64);

impl Chip {
    fn open(address: u32) -> Option<Self> {
        mm::map_device(address.into(), 0x20).map(Self)
    }
    fn select(self, reg: u32) -> *mut u32 {
        // SAFETY: escolhe o registrador que a janela mostra. Só `init` usa isto, com
        // interrupções desligadas.
        unsafe { (self.0 as *mut u32).write_volatile(reg) };
        (self.0 + 0x10) as *mut u32
    }
    fn get(self, reg: u32) -> u32 {
        // SAFETY: ver `select`.
        unsafe { self.select(reg).read_volatile() }
    }
    fn set(self, reg: u32, v: u32) {
        // SAFETY: ver `select`.
        unsafe { self.select(reg).write_volatile(v) }
    }
    fn entries(self) -> u32 {
        (self.get(1) >> 16 & 0xff) + 1
    }
}

/// Bloqueia tudo o que o firmware tenha ligado. Uma interrupção sem dono não teria quem a
/// atendesse.
fn mask_all() {
    for chip in power::acpi().io_apics.iter().filter_map(|a| Chip::open(a.address)) {
        for i in 0..chip.entries() {
            chip.set(0x10 + i * 2, MASKED);
        }
    }
}

/// Traz uma linha antiga para este núcleo. Sem I/O APIC, resta a consulta a cada tique.
fn route(irq: u8) {
    let acpi = power::acpi();
    let line = acpi.line(irq);
    let Some(home) = acpi.io_apics.iter().filter(|a| a.first <= line.input).max_by_key(|a| a.first) else { return };
    let Some(chip) = Chip::open(home.address) else { return };
    let entry = line.input - home.first;
    if entry >= chip.entries() {
        return;
    }
    let id = if REGISTERS.load(Ordering::Relaxed) == 0 { read(ID) } else { read(ID) >> 24 };
    let mode = u32::from(line.active_low) << 13 | u32::from(line.level) << 15;
    chip.set(0x11 + entry * 2, id << 24);
    chip.set(0x10 + entry * 2, mode | u32::from(FIRST + irq));
}
