//! Edição de linha, usada pelo console e pela entrada padrão dos programas.

use crate::arch::input;
use crate::print;
use crate::sync::Lock;
use abi::ConsoleMode;
use abi::io::Locked;
use alloc::string::String;
use alloc::vec::Vec;

const MAX_LINE: usize = 255;

/// Modo escolhido pelos programas. Não vale para o console do kernel.
pub static MODE: Locked<ConsoleMode> = Locked::new(ConsoleMode::NORMAL);

struct Input {
    /// Linha que um programa espera e que ainda não terminou.
    partial: String,
    /// O que já pode ser entregue.
    ready: Vec<u8>,
    /// Ctrl+D ou Ctrl+Z em uma linha vazia: uma leitura devolve o fim.
    end: bool,
    /// O console do kernel está pedindo um comando: as teclas são dele.
    prompt: bool,
    /// Comando que veio do menu, e a pasta em que vale.
    given: Option<(String, String)>,
}

static INPUT: Lock<Input> =
    Lock::new(Input { partial: String::new(), ready: Vec::new(), end: false, prompt: false, given: None });

enum Edited {
    Line,
    End,
}

/// Aplica à linha as teclas que já chegaram.
fn edit(line: &mut String, echo: bool) -> Option<Edited> {
    while let Some(c) = input::read() {
        match c {
            '\n' => {
                if echo {
                    print!("\n");
                }
                return Some(Edited::Line);
            }
            '\u{8}' => {
                if line.pop().is_some() && echo {
                    print!("\u{8} \u{8}");
                }
            }
            '\u{4}' | '\u{1a}' if line.is_empty() => return Some(Edited::End),
            c if !c.is_control() && line.len() < MAX_LINE => {
                line.push(c);
                if echo {
                    print!("{c}");
                }
            }
            _ => {}
        }
    }
    None
}

/// Lê uma linha, sem o fim de linha. `wait` espera por mais teclas. Uma que veio de `give`
/// traz a pasta em que vale.
pub fn read_line(mut wait: impl FnMut()) -> (String, Option<String>) {
    INPUT.lock().prompt = true;
    let mut line = String::new();
    let result = loop {
        if matches!(edit(&mut line, true), Some(Edited::Line)) {
            break (line, None);
        }
        let given = INPUT.lock().given.take();
        if let Some((command, folder)) = given {
            // Toma o lugar do que estava sendo digitado.
            line.chars().for_each(|_| print!("\u{8} \u{8}"));
            print!("{command}\n");
            break (command, Some(folder));
        }
        wait();
    };
    INPUT.lock().prompt = false;
    result
}

/// Entrega um comando ao console, como se fosse digitado. `false` se ele não está livre.
pub fn give(line: &str, folder: &str) -> bool {
    let mut i = INPUT.lock();
    let free = i.prompt && i.given.is_none();
    if free {
        i.given = Some((line.into(), folder.into()));
    }
    free
}

impl Input {
    /// Recebe as teclas. `true` se uma leitura pode terminar.
    fn fill(&mut self) -> bool {
        if self.prompt {
            return false;
        }
        let mode = MODE.with(|m| *m);
        if self.ready.is_empty() && !self.end {
            if mode.lines {
                match edit(&mut self.partial, mode.echo) {
                    Some(Edited::Line) => {
                        self.ready = core::mem::take(&mut self.partial).into_bytes();
                        self.ready.push(b'\n');
                    }
                    Some(Edited::End) => self.end = true,
                    None => {}
                }
            } else {
                self.ready = core::mem::take(&mut self.partial).into_bytes();
                while let Some(c) = input::read() {
                    let mut b = [0; 4];
                    // As teclas de apagar enviam este código nos terminais.
                    let c = if c == '\u{8}' { '\u{7f}' } else { c };
                    self.ready.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
                    if mode.echo {
                        print!("{c}");
                    }
                }
            }
        }
        !self.ready.is_empty() || self.end
    }
}

/// Entrada padrão dos programas. `None` se ainda não há o que entregar.
pub fn read_bytes(buf: &mut [u8]) -> Option<usize> {
    let mut i = INPUT.lock();
    if !i.fill() {
        return None;
    }
    if core::mem::take(&mut i.end) {
        return Some(0);
    }
    let n = i.ready.len().min(buf.len());
    buf[..n].copy_from_slice(&i.ready[..n]);
    i.ready.drain(..n);
    Some(n)
}

/// Há o que ler?
pub fn ready() -> bool {
    INPUT.lock().fill()
}

/// Descarta sobras e volta ao modo normal, para que nada passe de um programa ao seguinte.
pub fn reset() {
    let mut i = INPUT.lock();
    i.ready.clear();
    i.partial.clear();
    i.end = false;
    MODE.with(|m| *m = ConsoleMode::NORMAL);
}
