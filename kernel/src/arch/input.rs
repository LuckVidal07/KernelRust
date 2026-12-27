//! Teclado PS/2 (disposição americana) e entrada pela porta serial.

use super::cpu::inb;
use super::serial;
use crate::sync::Lock;
use alloc::collections::VecDeque;

const LIMIT: usize = 256;
static QUEUE: Lock<VecDeque<char>> = Lock::new(VecDeque::new());
static KEYS: Lock<Keys> = Lock::new(Keys { shift: false, caps: false, ctrl: false, extended: false });

struct Keys {
    shift: bool,
    caps: bool,
    ctrl: bool,
    extended: bool,
}

const PLAIN: &[u8; 58] = b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
const SHIFTED: &[u8; 58] = b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";

impl Keys {
    fn decode(&mut self, code: u8) -> Option<char> {
        if code == 0xe0 {
            self.extended = true;
            return None;
        }
        if core::mem::take(&mut self.extended) {
            // Setas e afins ainda não têm uso; Enter e "/" do bloco numérico, sim.
            return match code {
                0x1c => Some('\n'),
                0x35 => Some('/'),
                0x1d => {
                    self.ctrl = true;
                    None
                }
                0x9d => {
                    self.ctrl = false;
                    None
                }
                _ => None,
            };
        }
        match code {
            0x2a | 0x36 => self.shift = true,
            0xaa | 0xb6 => self.shift = false,
            0x1d => self.ctrl = true,
            0x9d => self.ctrl = false,
            0x3a => self.caps = !self.caps,
            _ => {
                let i = usize::from(code);
                let plain = *PLAIN.get(i)?;
                if self.ctrl {
                    return plain.is_ascii_lowercase().then(|| char::from(plain & 0x1f));
                }
                let upper = self.shift != (self.caps && plain.is_ascii_lowercase());
                let c = if upper { SHIFTED[i] } else { plain };
                return (c != 0).then_some(char::from(c));
            }
        }
        None
    }
}

const CTRL_C: char = '\u{3}';

fn push(c: char) {
    if c == CTRL_C {
        crate::process::interrupt_all();
        return;
    }
    let mut q = QUEUE.lock();
    if q.len() < LIMIT {
        q.push_back(c);
    }
}

pub fn init() {
    // Reserva já, para que os tratadores de interrupção nunca aloquem.
    QUEUE.lock().reserve(LIMIT);
    // SAFETY: descarta o que o firmware deixou no controlador de teclado.
    unsafe {
        for _ in 0..16 {
            if inb(0x64) & 1 == 0 {
                break;
            }
            inb(0x60);
        }
    }
    serial::enable_input();
}

pub fn keyboard_irq() {
    // SAFETY: a interrupção 1 indica um byte pronto nesta porta.
    let code = unsafe { inb(0x60) };
    let c = KEYS.lock().decode(code);
    if let Some(c) = c {
        push(c);
    }
}

pub fn serial_irq() {
    while let Some(b) = serial::read() {
        push(match b {
            b'\r' => '\n',
            0x7f => '\u{8}',
            b => char::from(b),
        });
    }
}

pub fn read() -> Option<char> {
    QUEUE.lock().pop_front()
}

pub fn pending() -> bool {
    !QUEUE.lock().is_empty()
}
