//! Teclado PS/2 (disposição americana), entrada pela porta serial e os eventos que vão para
//! as janelas.

use super::cpu::inb;
use super::serial;
use crate::sync::Lock;
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, Ordering};

const LIMIT: usize = 256;
static QUEUE: Lock<VecDeque<char>> = Lock::new(VecDeque::new());
static KEYS: Lock<Keys> = Lock::new(Keys { shift: false, caps: false, ctrl: false, extended: false });
static EVENTS: Lock<VecDeque<Event>> = Lock::new(VecDeque::new());

/// Ligado enquanto há janelas: as teclas vão para a fila de eventos, e não direto ao console.
pub static TO_WINDOWS: AtomicBool = AtomicBool::new(false);

/// Somado ao código das teclas estendidas.
const EXTENDED: u16 = 0xe000;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Key {
        code: u16,
        down: bool,
        ch: Option<char>,
    },
    /// `dy` positivo é para baixo; `wheel`, para longe de quem usa. `buttons` traz o estado de
    /// todos: 1 = esquerdo, 2 = direito, 4 = meio.
    Mouse {
        dx: i32,
        dy: i32,
        wheel: i32,
        buttons: u8,
    },
}

struct Keys {
    shift: bool,
    caps: bool,
    ctrl: bool,
    /// O próximo byte completa uma tecla estendida.
    extended: bool,
}

const PLAIN: &[u8; 58] = b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
const SHIFTED: &[u8; 58] = b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";

impl Keys {
    fn decode(&mut self, code: u16, down: bool) -> Option<char> {
        match code {
            0x2a | 0x36 => self.shift = down,
            0x1d | 0xe01d => self.ctrl = down,
            0x3a if down => self.caps = !self.caps,
            0xe01c if down => return Some('\n'),
            0xe035 if down => return Some('/'),
            _ if down => {
                let i = usize::from(code);
                let plain = *PLAIN.get(i)?;
                if self.ctrl {
                    return plain.is_ascii_lowercase().then(|| char::from(plain & 0x1f));
                }
                let upper = self.shift != (self.caps && plain.is_ascii_lowercase());
                let c = if upper { SHIFTED[i] } else { plain };
                return (c != 0).then_some(char::from(c));
            }
            _ => {}
        }
        None
    }
}

const CTRL_C: char = '\u{3}';

/// Entrega um caractere ao console.
pub fn push(c: char) {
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
    EVENTS.lock().reserve(LIMIT);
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
    let byte = unsafe { inb(0x60) };
    let extended = core::mem::replace(&mut KEYS.lock().extended, byte == 0xe0);
    if byte < 0xe0 {
        key(u16::from(byte & 0x7f) | if extended { EXTENDED } else { 0 }, byte & 0x80 == 0);
    }
}

/// Uma tecla mudou: código do conjunto 1, com `EXTENDED` nas estendidas. Os drivers chamam de
/// dentro de interrupções.
pub fn key(code: u16, down: bool) {
    let ch = KEYS.lock().decode(code, down);
    if TO_WINDOWS.load(Ordering::Relaxed) {
        send(Event::Key { code, down, ch });
    } else if let Some(c) = ch {
        push(c);
    }
}

/// O mouse se moveu ou um botão mudou. Também chamada de dentro de interrupções.
pub fn mouse(dx: i32, dy: i32, wheel: i32, buttons: u8) {
    send(Event::Mouse { dx, dy, wheel, buttons });
}

fn send(event: Event) {
    let mut q = EVENTS.lock();
    // Movimentos seguidos viram um só.
    if let (Some(Event::Mouse { dx, dy, wheel, buttons }), Event::Mouse { dx: x, dy: y, wheel: w, buttons: b }) =
        (q.back_mut(), event)
        && *buttons == b
    {
        (*dx, *dy, *wheel) = (dx.saturating_add(x), dy.saturating_add(y), wheel.saturating_add(w));
        return;
    }
    if q.len() < LIMIT {
        q.push_back(event);
    }
}

pub fn next_event() -> Option<Event> {
    EVENTS.lock().pop_front()
}

pub fn has_events() -> bool {
    !EVENTS.lock().is_empty()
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
