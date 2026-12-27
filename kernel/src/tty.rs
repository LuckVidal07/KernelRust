//! Edição de linha, usada pelo console e pela entrada padrão dos programas.

use crate::arch::input;
use crate::print;
use crate::sync::Lock;
use alloc::string::String;
use alloc::vec::Vec;

const MAX_LINE: usize = 255;

/// Lê uma linha com eco, sem o fim de linha. `wait` espera por mais teclas e
/// devolve `false` para desistir.
pub fn read_line(mut wait: impl FnMut() -> bool) -> Option<String> {
    let mut line = String::new();
    loop {
        let Some(c) = input::read() else {
            if !wait() {
                return None;
            }
            continue;
        };
        match c {
            '\n' => {
                print!("\n");
                return Some(line);
            }
            '\u{8}' => {
                if line.pop().is_some() {
                    print!("\u{8} \u{8}");
                }
            }
            c if (c.is_ascii_graphic() || c == ' ') && line.len() < MAX_LINE => {
                line.push(c);
                print!("{c}");
            }
            _ => {}
        }
    }
}

/// Resto de uma linha maior que o espaço que o programa ofereceu.
static LEFTOVER: Lock<Vec<u8>> = Lock::new(Vec::new());

pub fn read_bytes(buf: &mut [u8], wait: impl FnMut() -> bool) -> usize {
    let mut pending = core::mem::take(&mut *LEFTOVER.lock());
    if pending.is_empty() {
        let Some(line) = read_line(wait) else { return 0 };
        pending = line.into_bytes();
        pending.push(b'\n');
    }
    let n = pending.len().min(buf.len());
    buf[..n].copy_from_slice(&pending[..n]);
    pending.drain(..n);
    *LEFTOVER.lock() = pending;
    n
}

/// Descarta sobras, para que não passem de um programa ao seguinte.
pub fn discard() {
    LEFTOVER.lock().clear();
}
