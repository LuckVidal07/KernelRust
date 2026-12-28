//! Entrada de quem usa: teclado e mouse, venham de onde vierem, e a porta serial.
//!
//! Os drivers entregam teclas em `key` e movimentos em `mouse`. As teclas viram texto para
//! o console ou eventos para as janelas, conforme `TO_WINDOWS`.

use super::cpu::{inb, outb};
use super::serial;
use crate::sync::Lock;
use alloc::collections::VecDeque;
use base::keyboard::{EXTENDED, Keyboard, Layout};
use core::sync::atomic::{AtomicBool, Ordering};

const LIMIT: usize = 256;
/// Texto para o console.
static QUEUE: Lock<VecDeque<char>> = Lock::new(VecDeque::new());
/// O que aconteceu, para as janelas.
static EVENTS: Lock<Events> = Lock::new(Events { queue: VecDeque::new(), buttons: 0, moving: false });
static KEYBOARD: Lock<Keyboard> = Lock::new(Keyboard::new(Layout::American));

/// Ligado, as teclas vão só para a fila de eventos, e Ctrl+C é uma tecla como as outras.
pub static TO_WINDOWS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Key {
        /// Do conjunto 1, com 0xE000 somado nas teclas estendidas. Zero quando o evento
        /// só traz a letra que vem depois de um acento que não combinou com ela.
        code: u16,
        down: bool,
        /// Já com a disposição do teclado e o acento aplicados.
        ch: Option<char>,
    },
    Mouse {
        dx: i32,
        /// Positivo para baixo.
        dy: i32,
        /// Positivo para longe de quem usa.
        wheel: i32,
        /// Estado de todos: 1 = esquerdo, 2 = direito, 4 = meio.
        buttons: u8,
    },
}

struct Events {
    queue: VecDeque<Event>,
    /// Estado dos botões no último evento do mouse.
    buttons: u8,
    /// Esse evento foi só movimento, sem mudar botões.
    moving: bool,
}

const CTRL_C: char = '\u{3}';

/// Entrega um caractere ao console.
pub fn text(c: char) {
    if c == CTRL_C {
        crate::process::interrupt_all();
        return;
    }
    let mut q = QUEUE.lock();
    if q.len() < LIMIT {
        q.push_back(c);
    }
}

fn event(e: Event) {
    let mut events = EVENTS.lock();
    let Events { queue: q, buttons: last, moving } = &mut *events;
    if let Event::Mouse { dx, dy, wheel, buttons } = e {
        let same = core::mem::replace(last, buttons) == buttons;
        // Movimentos seguidos viram um só. Um clique não: ele vale no ponto em que aconteceu.
        if core::mem::replace(moving, same)
            && same
            && let Some(Event::Mouse { dx: x, dy: y, wheel: w, .. }) = q.back_mut()
        {
            (*x, *y, *w) = (x.saturating_add(dx), y.saturating_add(dy), w.saturating_add(wheel));
            return;
        }
    }
    // Quem não consome não prende os eventos novos: saem os mais antigos.
    if q.len() == LIMIT {
        q.pop_front();
    }
    q.push_back(e);
}

/// Uma tecla desceu ou subiu. Pode ser chamada de interrupções e não aloca.
pub fn key(code: u16, down: bool) {
    let [first, second] = KEYBOARD.lock().key(code, down);
    if TO_WINDOWS.load(Ordering::Relaxed) {
        event(Event::Key { code, down, ch: first });
        if second.is_some() {
            event(Event::Key { code: 0, down, ch: second });
        }
    } else {
        [first, second].into_iter().flatten().for_each(text);
    }
}

/// O mouse se mexeu, ou um botão mudou. Pode ser chamada de interrupções e não aloca.
pub fn mouse(dx: i32, dy: i32, wheel: i32, buttons: u8) {
    event(Event::Mouse { dx, dy, wheel, buttons });
}

/// Próximo evento, para o sistema de janelas.
pub fn next_event() -> Option<Event> {
    EVENTS.lock().queue.pop_front()
}

pub fn has_events() -> bool {
    !EVENTS.lock().queue.is_empty()
}

pub fn layout() -> Layout {
    KEYBOARD.lock().layout
}

pub fn set_layout(layout: Layout) {
    *KEYBOARD.lock() = Keyboard::new(layout);
}

pub fn init() {
    // Reserva já, para que os tratadores de interrupção nunca aloquem.
    QUEUE.lock().reserve(LIMIT);
    EVENTS.lock().queue.reserve(LIMIT);
    start_ps2();
    serial::enable_input();
}

/// Liga o teclado PS/2 e a interrupção dele. O firmware pode ter pulado isso para
/// iniciar mais rápido.
fn start_ps2() {
    // SAFETY: comandos documentados do controlador 8042, com espera limitada. Sem ele, a
    // porta de estado devolve só bits ligados, e nada é escrito.
    unsafe {
        if inb(0x64) == 0xff {
            return;
        }
        let write = |port: u16, v: u8| {
            // Cada leitura leva perto de 1 µs.
            if (0..100_000).any(|_| inb(0x64) & 2 == 0) {
                outb(port, v);
            }
        };
        let discard = || (0..64).take_while(|_| ps2_byte().is_some()).for_each(drop);
        write(0x64, 0xae); // liga a porta do teclado
        discard();
        write(0x64, 0x20); // pede a configuração
        let answer = (0..100_000).find_map(|_| ps2_byte());
        if let Some((config, _)) = answer {
            write(0x64, 0x60);
            // Interrupção ligada, relógio do teclado ligado, códigos do conjunto 1.
            write(0x60, config & !(1 << 4) | 1 | 1 << 6);
        }
        write(0x60, 0xf4); // o teclado passa a enviar teclas
    }
}

/// Byte que espera no controlador PS/2, e se veio do mouse.
fn ps2_byte() -> Option<(u8, bool)> {
    // SAFETY: ler o estado não tem efeitos; o dado só é lido quando existe. Sem o
    // controlador, a porta devolve só bits ligados.
    unsafe {
        let status = inb(0x64);
        (status != 0xff && status & 1 != 0).then(|| (inb(0x60), status & 0x20 != 0))
    }
}

/// Junta os bytes do conjunto 1 em códigos de tecla.
struct Ps2 {
    extended: bool,
    /// Bytes a ignorar no meio da tecla Pause.
    skip: u8,
}
static PS2: Lock<Ps2> = Lock::new(Ps2 { extended: false, skip: 0 });

impl Ps2 {
    fn decode(&mut self, b: u8) -> Option<(u16, bool)> {
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        match b {
            0xe0 => self.extended = true,
            0xe1 => self.skip = 2,
            _ => {
                let high = if core::mem::take(&mut self.extended) { EXTENDED } else { 0 };
                let code = high | u16::from(b & 0x7f);
                // Respostas do teclado, e o Shift falso que acompanha algumas teclas.
                let real = !matches!(b, 0 | 0xfa | 0xfe | 0xff) && !matches!(code, 0xe02a | 0xe036);
                return real.then_some((code, b & 0x80 == 0));
            }
        }
        None
    }
}

/// Lê o controlador PS/2. Chamada por interrupção e, por garantia, a cada tique.
pub fn poll_ps2() {
    for _ in 0..16 {
        let Some((b, from_mouse)) = ps2_byte() else { return };
        if from_mouse {
            super::mouse::receive(b);
            continue;
        }
        let found = PS2.lock().decode(b);
        if let Some((code, down)) = found {
            key(code, down);
        }
    }
}

/// Caractere UTF-8 que chega aos pedaços pela serial.
static PARTIAL: Lock<([u8; 4], usize)> = Lock::new(([0; 4], 0));

/// Lê a porta serial. Chamada por interrupção e, por garantia, a cada tique.
pub fn poll_serial() {
    while let Some(b) = serial::read() {
        match b {
            b'\r' => text('\n'),
            0x7f => text('\u{8}'),
            0..0x80 => text(char::from(b)),
            _ => {
                let mut p = PARTIAL.lock();
                let (bytes, n) = &mut *p;
                if b & 0xc0 == 0xc0 || *n == bytes.len() {
                    *n = 0;
                }
                bytes[*n] = b;
                *n += 1;
                let whole = str::from_utf8(&bytes[..*n]).ok().and_then(|s| s.chars().next());
                if whole.is_some() {
                    *n = 0;
                }
                drop(p);
                whole.into_iter().for_each(text);
            }
        }
    }
}

pub fn read() -> Option<char> {
    QUEUE.lock().pop_front()
}

pub fn pending() -> bool {
    !QUEUE.lock().is_empty()
}
