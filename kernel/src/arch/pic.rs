//! Controlador de interrupções 8259 e a ligação dele ao APIC local.
//! Será trocado por I/O APIC quando houver mais de um núcleo.

use super::cpu::{inb, outb, rdmsr, wrmsr};
use crate::mm::phys_to_virt;

const CMD: [u16; 2] = [0x20, 0xa0];
const DATA: [u16; 2] = [0x21, 0xa1];

const APIC_BASE: u32 = 0x1b;
const SPURIOUS: u32 = 0xf0;
const LVT_TIMER: u32 = 0x320;
const LVT_LINT0: u32 = 0x350;

pub fn init() {
    // SAFETY: sequência de inicialização documentada do 8259, com interrupções
    // desligadas; deixa as linhas 0..15 nos vetores 32..47.
    unsafe {
        for (i, (offset, wiring)) in [(32, 4), (40, 2)].into_iter().enumerate() {
            outb(CMD[i], 0x11);
            outb(DATA[i], offset);
            outb(DATA[i], wiring);
            outb(DATA[i], 0x01);
        }
        // Libera só relógio (0), teclado (1), cascata (2), serial (4) e mouse (12).
        outb(DATA[0], !0b1_0111);
        outb(DATA[1], !0b1_0000);

        // O firmware pode ter usado o temporizador do APIC: desliga-o e deixa o
        // 8259 passar pela entrada LINT0 (modo ExtINT).
        let base = rdmsr(APIC_BASE);
        if base & 1 << 11 != 0 {
            let x2 = base & 1 << 10 != 0;
            let write = |reg: u32, v: u32| {
                if x2 {
                    wrmsr(0x800 + (reg >> 4), v.into());
                } else {
                    let p = phys_to_virt(base & 0xf_ffff_f000).add(reg as usize);
                    p.cast::<u32>().write_volatile(v);
                }
            };
            write(LVT_TIMER, 1 << 16);
            write(SPURIOUS, 1 << 8 | 0xff);
            write(LVT_LINT0, 7 << 8);
        }
    }
}

pub fn acknowledge(irq: u8) {
    // SAFETY: fim de interrupção.
    unsafe {
        if irq >= 8 {
            outb(CMD[1], 0x20);
        }
        outb(CMD[0], 0x20);
    }
}

/// As linhas 7 e 15 podem disparar sem pedido real.
pub fn is_spurious(irq: u8) -> bool {
    if irq != 7 && irq != 15 {
        return false;
    }
    let chip = usize::from(irq / 8);
    // SAFETY: lê o registrador "em serviço" do 8259.
    unsafe {
        outb(CMD[chip], 0x0b);
        let real = inb(CMD[chip]) & 0x80 != 0;
        if !real && chip == 1 {
            outb(CMD[0], 0x20);
        }
        !real
    }
}
