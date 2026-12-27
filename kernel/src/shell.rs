//! Console interativo mínimo, para explorar o kernel enquanto não há programas.

use crate::arch::{cpu, input, timer};
use crate::{console, mm, print, println, selftest};
use alloc::string::String;

const MAX_LINE: usize = 80;

pub fn run() -> ! {
    println!("Digite \"ajuda\" para ver os comandos.");
    let mut line = String::new();
    prompt();
    loop {
        let Some(c) = input::read() else {
            cpu::wait();
            continue;
        };
        match c {
            '\n' => {
                println!();
                execute(line.trim());
                line.clear();
                prompt();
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

fn prompt() {
    console::set_color(console::ACCENT);
    print!("fusao> ");
    console::set_color(console::TEXT);
}

fn execute(cmd: &str) {
    match cmd {
        "" => {}
        "ajuda" => {
            println!("ajuda    esta lista");
            println!("memoria  uso de memória");
            println!("tempo    há quanto tempo o sistema está ligado");
            println!("camadas  situação das camadas de compatibilidade");
            println!("testes   repete o autoteste");
            println!("limpar   limpa a tela");
            println!("pane     provoca uma falha, para ver o diagnóstico");
        }
        "memoria" => {
            let s = mm::stats();
            println!("RAM   {} de {} MiB livres", s.free_frames / 256, s.usable_frames / 256);
            println!("Heap  {} de {} KiB livres", s.heap_free / 1024, s.heap_size / 1024);
        }
        "tempo" => {
            let t = timer::ticks();
            println!("{}.{:02} s", t / timer::HZ, t % timer::HZ);
        }
        "camadas" => {
            for s in abi::SUBSYSTEMS {
                println!("{:10} prevista, ainda não executa programas", s.name());
            }
        }
        "testes" => {
            selftest::run();
        }
        "limpar" => console::clear(),
        // SAFETY: a falha é o objetivo; o tratador para o kernel com segurança.
        "pane" => unsafe { core::ptr::without_provenance_mut::<u8>(0xdead_0000).write_volatile(1) },
        _ => println!("Comando desconhecido: {cmd}"),
    }
}
