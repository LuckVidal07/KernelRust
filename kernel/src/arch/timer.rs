//! O relógio do sistema: o temporizador do APIC local, acertado por um relógio de
//! frequência conhecida. PCs atuais podem vir com o 8254 desligado, então ele é só a
//! última opção.

use super::cpu::{inb, outb};
use super::{apic, power};
use ::acpi::{PM_TIMER_HZ, Register};
use core::arch::x86_64::__cpuid;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const HZ: u64 = 100;
static TICKS: AtomicU64 = AtomicU64::new(0);
/// Contagens do APIC por tique. É a mesma em todos os núcleos.
static COUNT: AtomicU32 = AtomicU32::new(0);

/// Medidas de um tique com cada relógio.
const SAMPLES: usize = 5;
/// Tiques em uma medida com o 8254, que é uma só.
const SAMPLE: u64 = 2;
/// Leituras sem mudança que mostram que um relógio está parado.
const STUCK: u32 = 100_000;

/// Um relógio que anda sozinho.
struct Reference {
    name: &'static str,
    register: Register,
    hz: u64,
    mask: u32,
}

fn references() -> impl Iterator<Item = Reference> {
    let acpi = power::acpi();
    let pm = acpi.pm_timer.and_then(|(r, wide)| {
        let mask = if wide { u32::MAX } else { 0xff_ffff };
        Some(Reference { name: "ACPI", register: power::reach(r, 4)?, hz: PM_TIMER_HZ, mask })
    });
    let hpet = acpi.hpet.and_then(|at| {
        const FEMTOSECONDS: u64 = 1_000_000_000_000_000;
        let base = crate::mm::map_device(at, 0x400)?;
        let reg = |o| Register::Memory(base + o);
        let period = u64::from(power::read_register(reg(4)));
        let config = (base + 0x10) as *mut u32;
        // SAFETY: liga a contagem do HPET, que ninguém mais usa.
        unsafe { config.write_volatile(config.read_volatile() | 1) };
        (1..=100_000_000).contains(&period).then(|| Reference {
            name: "HPET",
            register: reg(0xf0),
            hz: FEMTOSECONDS / period,
            mask: u32::MAX,
        })
    });
    pm.into_iter().chain(hpet)
}

/// Quanto o APIC conta em um tique, segundo `r`. `None` se `r` estiver parado.
///
/// O firmware, ou o hospedeiro de uma máquina virtual, pode interromper uma medida sem
/// aviso. Por isso são várias, e vale a do meio.
fn measure(r: &Reference) -> Option<u32> {
    let mut all = [0; SAMPLES];
    for one in &mut all {
        *one = measure_once(r)?;
    }
    all.sort_unstable();
    Some(all[SAMPLES / 2])
}

fn measure_once(r: &Reference) -> Option<u32> {
    let wanted = r.hz / HZ;
    let (mut last, mut passed, mut still) = (power::read_register(r.register), 0, 0);
    apic::count_from_start();
    while passed < wanted {
        let now = power::read_register(r.register);
        let step = now.wrapping_sub(last) & r.mask;
        still = if step == 0 { still + 1 } else { 0 };
        if still > STUCK {
            return None;
        }
        passed += u64::from(step);
        last = now;
    }
    let counted = u64::from(apic::counted());
    u32::try_from(counted * r.hz / passed / HZ).ok()
}

/// Pelo canal 2 do 8254, o do alto-falante, que não depende de interrupções.
fn measure_with_8254() -> Option<u32> {
    const COUNT: u64 = 1_193_182 * SAMPLE / HZ;
    let [lo, hi] = (COUNT as u16).to_le_bytes();
    // SAFETY: programação documentada do canal 2, com o som desligado.
    unsafe {
        let gate = inb(0x61) & !3;
        outb(0x61, gate);
        outb(0x43, 0xb0);
        outb(0x42, lo);
        outb(0x42, hi);
        outb(0x61, gate | 1);
        apic::count_from_start();
        // Cada leitura leva perto de 1 µs; sem o 8254, o bit não muda nunca.
        let done = (0..STUCK * 10).any(|_| inb(0x61) & 0x20 != 0);
        let counted = apic::counted();
        outb(0x61, gate);
        done.then(|| (u64::from(counted) / SAMPLE) as u32)
    }
}

/// Alguns processadores dizem a frequência do cristal que move o APIC.
fn from_cpuid() -> Option<u32> {
    let hz = if __cpuid(0).eax >= 0x15 { __cpuid(0x15).ecx } else { 0 };
    (hz != 0).then_some(hz / 16 / HZ as u32)
}

/// Liga o relógio e devolve de onde veio a medida.
pub fn init() -> &'static str {
    // Um valor absurdo faria o sistema travar em interrupções ou parecer parado.
    let sane = |c: &u32| (1000..100_000_000).contains(c);
    let measured = references()
        .find_map(|r| measure(&r).filter(sane).map(|c| (r.name, c)))
        .or_else(|| measure_with_8254().filter(sane).map(|c| ("8254", c)))
        .or_else(|| from_cpuid().filter(sane).map(|c| ("processador", c)));
    let (name, count) = measured.unwrap_or(("sem referência, impreciso", 62_500));
    crate::log!("relógio: {count} contagens do APIC por tique, por {name}");
    COUNT.store(count, Ordering::Relaxed);
    start();
    name
}

/// Liga o temporizador deste núcleo. As horas são contadas só pelo primeiro.
pub fn start() {
    apic::start_timer(COUNT.load(Ordering::Relaxed));
}

pub fn tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn uptime_ns() -> u64 {
    ticks() * (1_000_000_000 / HZ)
}
