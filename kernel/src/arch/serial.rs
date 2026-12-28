//! Porta serial COM1 (16550), para registro e acesso sem tela. O fim do que passa por
//! ela fica também na memória, porque PCs atuais não têm a porta.

use super::cpu::{inb, outb};
use crate::sync::Lock;
use alloc::vec::Vec;
use core::fmt;

const BASE: u16 = 0x3f8;

const KEPT: usize = 64 * 1024;

pub struct Port {
    present: bool,
    /// Últimos bytes escritos, em círculo, e quantos já passaram.
    kept: [u8; KEPT],
    written: usize,
}
pub static PORT: Lock<Port> = Lock::new(Port { present: false, kept: [0; KEPT], written: 0 });

pub fn init() {
    // SAFETY: programação documentada do 16550: 115200 bps, 8N1, com FIFO.
    let present = unsafe {
        outb(BASE + 7, 0x5a);
        let present = inb(BASE + 7) == 0x5a;
        if present {
            outb(BASE + 1, 0);
            outb(BASE + 3, 0x80);
            outb(BASE, 1);
            outb(BASE + 1, 0);
            outb(BASE + 3, 0x03);
            outb(BASE + 2, 0xc7);
            outb(BASE + 4, 0x0b);
        }
        present
    };
    PORT.lock().present = present;
}

/// Avisa por interrupção quando chega um byte.
pub fn enable_input() {
    if PORT.lock().present {
        // SAFETY: liga só a interrupção de recepção.
        unsafe { outb(BASE + 1, 1) }
    }
}

pub fn read() -> Option<u8> {
    // SAFETY: lê o estado e o byte recebido.
    unsafe { (PORT.lock().present && inb(BASE + 5) & 1 != 0).then(|| inb(BASE)) }
}

impl fmt::Write for Port {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            self.kept[self.written % KEPT] = b;
            self.written += 1;
            if !self.present {
                continue;
            }
            if b == b'\n' {
                self.send(b'\r');
            }
            self.send(b);
        }
        Ok(())
    }
}

/// O que ficou na memória, do mais antigo ao mais novo.
pub fn kept() -> Vec<u8> {
    let mut out = Vec::with_capacity(KEPT);
    let p = PORT.lock();
    if p.written > KEPT {
        out.extend_from_slice(&p.kept[p.written % KEPT..]);
    }
    out.extend_from_slice(&p.kept[..p.written % KEPT]);
    out
}

impl Port {
    fn send(&mut self, b: u8) {
        // SAFETY: espera, por tempo limitado, o transmissor esvaziar.
        unsafe {
            for _ in 0..100_000 {
                if inb(BASE + 5) & 0x20 != 0 {
                    break;
                }
            }
            outb(BASE, b);
        }
    }
}
