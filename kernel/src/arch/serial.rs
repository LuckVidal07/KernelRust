//! Porta serial COM1 (16550), para registro e acesso sem tela.

use super::cpu::{inb, outb};
use crate::sync::Lock;
use core::fmt;

const BASE: u16 = 0x3f8;

pub struct Port {
    present: bool,
}
pub static PORT: Lock<Port> = Lock::new(Port { present: false });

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
        if !self.present {
            return Ok(());
        }
        for b in s.bytes() {
            if b == b'\n' {
                self.send(b'\r');
            }
            self.send(b);
        }
        Ok(())
    }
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
