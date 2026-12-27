//! Console interativo mínimo.

use crate::arch::{cpu, timer};
use crate::process::{self, SpawnError};
use crate::{console, mm, print, println, selftest, tty};
use alloc::string::String;
use alloc::vec::Vec;

pub fn run() -> ! {
    println!("Digite \"ajuda\" para ver os comandos.");
    loop {
        console::set_color(console::ACCENT);
        print!("fusao> ");
        console::set_color(console::TEXT);
        let line = tty::read_line(|| {
            cpu::wait();
            true
        });
        execute(line.unwrap_or_default().trim());
    }
}

fn execute(line: &str) {
    match line {
        "" => {}
        "ajuda" => {
            println!("programas  lista os programas do disco");
            println!("memoria    uso de memória");
            println!("tempo      há quanto tempo o sistema está ligado");
            println!("camadas    situação das camadas de compatibilidade");
            println!("testes     repete o autoteste");
            println!("limpar     limpa a tela");
            println!("pane       provoca uma falha no kernel, para ver o diagnóstico");
            println!();
            println!("Para rodar um programa, digite o nome e os argumentos: ola.exe Lucas");
            println!("Com \"&\", rodam ao mesmo tempo: contador A & contador B");
            println!("Ctrl+C encerra os programas em execução.");
        }
        "programas" => {
            for (name, data) in process::commands() {
                println!("{name:12} {} KiB", data.len().div_ceil(1024));
            }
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
            for s in process::SUBSYSTEMS {
                let state = if s.ready() {
                    "executa programas simples de console"
                } else {
                    "prevista, ainda não executa programas"
                };
                println!("{:10} {state}", s.name());
            }
        }
        "testes" => {
            selftest::run();
        }
        "limpar" => console::clear(),
        // SAFETY: a falha é o objetivo; o tratador para o kernel com segurança.
        "pane" => unsafe { core::ptr::without_provenance_mut::<u8>(0xdead_0000).write_volatile(1) },
        _ => launch(line),
    }
}

fn launch(line: &str) {
    let mut started: Vec<(u32, &str)> = Vec::new();
    for cmd in line.split('&').map(str::trim).filter(|c| !c.is_empty()) {
        match process::spawn(cmd) {
            Ok(pid) => started.push((pid, cmd)),
            Err(e) => println!("{cmd}: {}", describe(&e)),
        }
    }
    for (pid, cmd) in started {
        let code = process::wait(pid);
        if code != 0 {
            // Códigos de erro do Windows são tradicionalmente escritos em hexadecimal.
            if code < 0 {
                println!("{cmd}: saiu com código {code:#x}{}", meaning(code));
            } else {
                println!("{cmd}: saiu com código {code}{}", meaning(code));
            }
        }
    }
}

fn describe(e: &SpawnError) -> String {
    use abi::LoadError::*;
    String::from(match e {
        SpawnError::NotFound => "comando ou programa desconhecido",
        SpawnError::UnknownFormat => "não é um programa de Windows nem de Linux",
        SpawnError::NoMemory | SpawnError::Load(Memory(abi::MemError::OutOfMemory)) => "memória insuficiente",
        SpawnError::Load(Unsupported) => "só há suporte a programas de 64 bits",
        SpawnError::Load(Dynamic) => "usa bibliotecas compartilhadas, ainda sem suporte",
        SpawnError::Load(Graphical) => "programa com janelas, ainda sem suporte",
        SpawnError::Load(MissingSystemFile) => "falta ntdll.dll no disco",
        SpawnError::Load(Malformed | Memory(_)) => "arquivo inválido ou não suportado",
    })
}

fn meaning(code: i32) -> &'static str {
    match code as u32 {
        0xc000_0005 => " (acesso inválido à memória)",
        0xc000_001d => " (instrução inválida)",
        0xc000_0094 => " (divisão por zero)",
        0xc000_0139 => " (função ausente)",
        0xc000_0409 => " (abortou)",
        130 => " (interrompido)",
        132 => " (instrução inválida)",
        134 => " (abortou)",
        136 => " (erro aritmético)",
        139 => " (acesso inválido à memória)",
        _ => "",
    }
}
