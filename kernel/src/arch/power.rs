//! O que as tabelas ACPI dizem da máquina, e como desligá-la ou reiniciá-la.

use super::cpu::{self, inb, inl, inw, outb, outw};
use super::timer;
use crate::mm;
use crate::sync::wait;
use ::acpi::{Info, Register};
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{AtomicPtr, Ordering};

static INFO: AtomicPtr<Info> = AtomicPtr::new(core::ptr::null_mut());

/// Lê memória física pela janela de RAM, se todo o trecho estiver nela.
fn read(at: u64, len: usize) -> Option<Vec<u8>> {
    let end = at.checked_add(len as u64).filter(|e| *e < 1 << 46)?;
    let mut pages = (at & !(PAGE - 1)..end).step_by(PAGE as usize);
    if !pages.all(|p| mm::lookup(mm::phys_to_virt(p) as u64).is_some()) {
        return None;
    }
    // SAFETY: trecho mapeado, conferido acima. O firmware não o altera mais.
    Some(unsafe { core::slice::from_raw_parts(mm::phys_to_virt(at), len) }.to_vec())
}

/// Lê as tabelas uma única vez, antes de ligar as interrupções.
pub fn init(rsdp: u64) {
    let info = alloc::boxed::Box::new(if rsdp == 0 { Info::default() } else { Info::new(rsdp, &read) });
    INFO.store(alloc::boxed::Box::into_raw(info), Ordering::Release);
}

pub fn acpi() -> &'static Info {
    // SAFETY: nulo, ou o valor de `init`, que nunca muda nem é liberado.
    unsafe { INFO.load(Ordering::Acquire).as_ref() }.expect("ACPI não iniciada")
}

/// Prepara um registrador para uso repetido.
pub fn reach(r: Register, len: u64) -> Option<Register> {
    match r {
        Register::Memory(at) => mm::map_device(at, len).map(Register::Memory),
        port => Some(port),
    }
}

/// Lê 32 bits de um registrador devolvido por `reach`.
pub fn read_register(r: Register) -> u32 {
    // SAFETY: registrador anunciado pelas tabelas, já mapeado se for de memória.
    unsafe {
        match r {
            Register::Memory(at) => (at as *const u32).read_volatile(),
            Register::Port(p) => inl(p),
        }
    }
}

fn read16(r: Register) -> u16 {
    // SAFETY: ver `read_register`.
    unsafe {
        match r {
            Register::Memory(at) => (at as *const u16).read_volatile(),
            Register::Port(p) => inw(p),
        }
    }
}
fn write16(r: Register, v: u16) {
    // SAFETY: ver `read_register`.
    unsafe {
        match r {
            Register::Memory(at) => (at as *mut u16).write_volatile(v),
            Register::Port(p) => outw(p, v),
        }
    }
}

/// Desliga a máquina. Volta se ela não souber fazer isso, e então o que rodava nos outros
/// núcleos não continua.
pub fn off() {
    const ACPI_ON: u16 = 1;
    const SLEEP: u16 = 1 << 13;
    let Some(p) = acpi().power else { return };
    let control = p.control.map(|r| r.and_then(|r| reach(r, 2)));
    let Some(first) = control[0] else { return };
    if read16(first) & ACPI_ON == 0
        && let Some((port, v)) = p.enable
    {
        // SAFETY: pedido documentado para o firmware ceder o controle de energia.
        unsafe { outb(port, v) };
        wait(3 * timer::HZ, || read16(first) & ACPI_ON != 0);
    }
    super::cores::stop_others();
    cpu::disable_interrupts();
    for (r, kind) in control.into_iter().zip(p.off) {
        if let Some(r) = r {
            write16(r, read16(r) & !(7 << 10) | u16::from(kind & 7) << 10 | SLEEP);
        }
    }
    cpu::enable_interrupts();
    wait(2 * timer::HZ, || false);
}

pub fn restart() -> ! {
    super::cores::stop_others();
    if let Some((r, v)) = acpi().reset
        && let Some(r) = reach(r, 1)
    {
        // SAFETY: registrador de reinício anunciado pela máquina.
        unsafe {
            match r {
                Register::Memory(at) => (at as *mut u8).write_volatile(v),
                Register::Port(p) => outb(p, v),
            }
        }
        wait(timer::HZ / 2, || false);
    }
    // SAFETY: os dois caminhos tradicionais: o do chipset e o do controlador de teclado.
    unsafe {
        outb(0xcf9, inb(0xcf9) & !6 | 2);
        outb(0xcf9, 0x0e);
        wait(timer::HZ / 2, || false);
        outb(0x64, 0xfe);
        wait(timer::HZ / 2, || false);
    }
    // Por último, uma falha tripla, que sempre reinicia.
    cpu::triple_fault()
}
