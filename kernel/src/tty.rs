//! Edição de linha, usada pelo console e pela entrada padrão dos programas.

use crate::arch::input;
use crate::print;
use crate::sync::Lock;
use alloc::string::String;
use alloc::vec::Vec;

const MAX_LINE: usize = 255;

/// Linha que um programa espera e que ainda não terminou.
static PARTIAL: Lock<String> = Lock::new(String::new());
/// Resto de uma linha maior que o espaço que o programa ofereceu.
static LEFTOVER: Lock<Vec<u8>> = Lock::new(Vec::new());

/// Aplica à linha as teclas que já chegaram, com eco. `true` quando ela termina.
fn edit(line: &mut String) -> bool {
    while let Some(c) = input::read() {
        match c {
            '\n' => {
                print!("\n");
                return true;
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
    false
}

/// Lê uma linha, sem o fim de linha. `wait` espera por mais teclas.
pub fn read_line(mut wait: impl FnMut()) -> String {
    let mut line = String::new();
    while !edit(&mut line) {
        wait();
    }
    line
}

/// Entrada padrão dos programas. `None` se ainda não há uma linha completa.
pub fn read_bytes(buf: &mut [u8]) -> Option<usize> {
    let mut pending = LEFTOVER.lock();
    if pending.is_empty() {
        let mut line = PARTIAL.lock();
        if !edit(&mut line) {
            return None;
        }
        *pending = core::mem::take(&mut *line).into_bytes();
        pending.push(b'\n');
    }
    let n = pending.len().min(buf.len());
    buf[..n].copy_from_slice(&pending[..n]);
    pending.drain(..n);
    Some(n)
}

/// Descarta sobras, para que não passem de um programa ao seguinte.
pub fn discard() {
    LEFTOVER.lock().clear();
    PARTIAL.lock().clear();
}
