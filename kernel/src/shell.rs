//! Console interativo mínimo.

use crate::arch::timer;
use crate::disk::{self, Shared};
use crate::gpu::{self, Error};
use crate::process;
use crate::{console, mm, print, println, selftest, tty, vulkan};
use abi::{LaunchError, Life};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use fs::{Files, FsError, OpenOptions};

pub fn run() -> ! {
    println!("Digite \"ajuda\" para ver os comandos.");
    let mut cwd = String::from("/");
    loop {
        console::set_color(console::ACCENT);
        match cwd.as_str() {
            "/" => print!("fusao> "),
            dir => print!("fusao {dir}> "),
        }
        console::set_color(console::TEXT);
        let line = tty::read_line(process::idle);
        execute(line.trim(), &mut cwd);
        // Tudo já foi escrito; isto só garante que o disco não guardou nada na memória.
        let _ = Shared.sync();
    }
}

fn execute(line: &str, cwd: &mut String) {
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    if let Some(result) = files(command, rest.trim(), cwd) {
        if let Err(e) = result {
            println!("{command}: {}", explain(e));
        }
        return;
    }
    if command == "encerrar" {
        match rest.trim().parse() {
            Ok(pid) if process::stop(pid) => {}
            Ok(pid) => println!("encerrar: nenhum programa com o número {pid}"),
            Err(_) => println!("uso: encerrar NÚMERO (veja em \"tarefas\")"),
        }
        return;
    }
    match line {
        "" => {}
        "ajuda" => {
            println!("programas  lista os programas do disco");
            println!("tarefas    lista os programas em execução");
            println!("encerrar   encerra um programa pelo número: encerrar 950");
            println!("memoria    uso de memória");
            println!("tempo      há quanto tempo o sistema está ligado");
            println!("camadas    situação das camadas de compatibilidade");
            println!("disco      espaço no disco de dados");
            println!("listar     itens da pasta atual ou de outra: listar /tmp");
            println!("entrar     muda de pasta: entrar documentos");
            println!("mostrar    mostra um arquivo de texto");
            println!("criar      cria uma pasta");
            println!("copiar     copia um arquivo: copiar a.txt b.txt");
            println!("mover      move ou troca o nome: mover a.txt pasta/b.txt");
            println!("apagar     apaga um arquivo ou uma pasta vazia, sem volta");
            println!("vulkan     desenha por cinco segundos com o Vulkan da máquina virtual");
            println!("testes     repete o autoteste");
            println!("limpar     limpa a tela");
            println!("pane       provoca uma falha no kernel, para ver o diagnóstico");
            println!();
            println!("Para rodar um programa, digite o nome e os argumentos: ola.exe Maria");
            println!("Também valem programas guardados no disco de dados: /pasta/programa");
            println!("Com \"&\", rodam ao mesmo tempo: contador A & contador B");
            println!("Ctrl+C encerra os programas em execução.");
        }
        "programas" => {
            for (name, data) in process::commands() {
                println!("{name:12} {} KiB", data.len().div_ceil(1024));
            }
        }
        "tarefas" => {
            for (pid, threads, name) in process::running() {
                match threads {
                    1 => println!("{pid:6}  {name}"),
                    n => println!("{pid:6}  {name} ({n} threads)"),
                }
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
        "vulkan" => {
            if let Err(e) = show_vulkan() {
                println!("vulkan: {}", explain_gpu(e));
            }
        }
        "testes" => {
            selftest::run(false);
        }
        "limpar" => console::clear(),
        // SAFETY: a falha é o objetivo; o tratador para o kernel com segurança.
        "pane" => unsafe { core::ptr::without_provenance_mut::<u8>(0xdead_0000).write_volatile(1) },
        _ => launch(line, cwd),
    }
}

/// Mostra um triângulo girando e mede a velocidade.
fn show_vulkan() -> Result<(), Error> {
    let session = vulkan::open()?;
    let p = session.properties.clone();
    let (w, h) = gpu::device().as_ref().map_or((0, 0), gpu::Gpu::size);
    println!("{} (Vulkan {}.{})", p.name, p.api >> 22 & 0x7f, p.api >> 12 & 0x3ff);
    if p.kind == venus::Kind::Cpu {
        println!("Sem placa de vídeo no hospedeiro: o processador dele faz o desenho.");
    }
    let mut scene = vulkan::Scene::new(session, w, h)?;
    console::hide(true);
    let start = timer::ticks();
    let mut frames = 0;
    let result = loop {
        let passed = timer::ticks() - start;
        if passed >= 5 * timer::HZ {
            break Ok(passed);
        }
        // Meia volta por segundo, mais ou menos.
        if let Err(e) = scene.draw(passed as f32 * 0.03) {
            break Err(e);
        }
        vulkan::present(&scene);
        frames += 1;
    };
    drop(scene);
    console::hide(false);
    let tenths = frames * 10 * timer::HZ / result?;
    println!("{frames} quadros de {w}x{h}, {}.{} por segundo", tenths / 10, tenths % 10);
    Ok(())
}

fn explain_gpu(e: Error) -> String {
    match e {
        Error::Unsupported if !gpu::present() => "nenhuma placa virtio-gpu nesta máquina".into(),
        Error::Unsupported => "a máquina virtual não oferece Vulkan 1.3; veja o README".into(),
        Error::Limit => "há programas demais usando a placa".into(),
        Error::Timeout | Error::Lost => "a placa parou de responder".into(),
        Error::NoMemory => "memória insuficiente".into(),
        Error::Malformed => "resposta inválida da máquina virtual".into(),
        Error::Refused(code) => alloc::format!("pedido recusado pela máquina virtual ({code:#x})"),
        Error::Vulkan(code) => alloc::format!("erro {code} do Vulkan"),
    }
}

/// Comandos de arquivos. `None` se `command` não for um deles.
fn files(command: &str, rest: &str, cwd: &mut String) -> Option<Result<(), FsError>> {
    let at = |p: &str| process::resolve(cwd, p);
    // Nomes com espaço vão entre aspas quando há dois.
    let two = || {
        let (a, b) = match rest.strip_prefix('"') {
            Some(r) => r.split_once('"')?,
            None => rest.split_once(' ')?,
        };
        let b = b.trim().trim_matches('"');
        (!b.is_empty()).then(|| (at(a), at(b)))
    };
    let one = rest.trim_matches('"');
    let missing = one.is_empty();
    Some(match command {
        "disco" => Shared.space().map(|(total, free)| {
            println!("{} KiB livres de {} KiB", free / 1024, total / 1024);
        }),
        "listar" => list(&at(one)),
        "entrar" => {
            let path = if missing { String::from("/") } else { at(one) };
            match Shared.stat(&path) {
                Ok(i) if i.directory => {
                    *cwd = path;
                    Ok(())
                }
                Ok(_) => Err(FsError::NotDirectory),
                Err(e) => Err(e),
            }
        }
        "mostrar" | "criar" | "apagar" if missing => {
            println!("uso: {command} NOME");
            Ok(())
        }
        "mostrar" => disk::read_file(&at(one), 1 << 20).map(|data| {
            console::write_bytes(&data);
            if data.last().is_some_and(|&b| b != b'\n') {
                println!();
            }
        }),
        "criar" => Shared.create_dir(&at(one)),
        "apagar" => match Shared.remove_file(&at(one), true) {
            Err(FsError::IsDirectory) => Shared.remove_dir(&at(one)),
            r => r,
        },
        "copiar" | "mover" => match two() {
            Some((from, to)) => {
                // Destino que é uma pasta: mantém o nome dentro dela.
                let to = match (Shared.stat(&to), fs::path::split(&from)) {
                    (Ok(i), Some((_, name))) if i.directory => fs::path::join(&to, name),
                    _ => to,
                };
                if command == "copiar" { copy(&from, &to) } else { Shared.rename(&from, &to, false) }
            }
            None => {
                println!("uso: {command} ORIGEM DESTINO");
                Ok(())
            }
        },
        _ => return None,
    })
}

fn list(path: &str) -> Result<(), FsError> {
    let dir = Shared.open(path, OpenOptions::default())?;
    let (mut position, mut count) = (0, 0);
    let result = loop {
        match Shared.next_entry(dir, &mut position) {
            Ok(Some(e)) if e.info.directory => println!("{:>12}  {}/", "pasta", e.name),
            Ok(Some(e)) => println!("{:>12}  {}", e.info.size, e.name),
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
        count += 1;
    };
    Shared.close(dir);
    if count == 0 && result.is_ok() {
        println!("(vazia)");
    }
    result
}

fn copy(from: &str, to: &str) -> Result<(), FsError> {
    let source = Shared.open(from, OpenOptions::default())?;
    let options = OpenOptions { create: true, exclusive: true, truncate: false };
    let result = Shared.info(source).and_then(|i| {
        if i.directory {
            return Err(FsError::IsDirectory);
        }
        let target = Shared.open(to, options)?;
        let mut buf = alloc::vec![0; 64 * 1024];
        let mut at = 0;
        let result = loop {
            match Shared.read_at(source, at, &mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => match Shared.write_at(target, at, &buf[..n]) {
                    Ok(()) => at += n as u64,
                    Err(e) => break Err(e),
                },
                Err(e) => break Err(e),
            }
        };
        Shared.close(target);
        if result.is_err() {
            let _ = Shared.remove_file(to, true);
        }
        result
    });
    Shared.close(source);
    result
}

fn explain(e: FsError) -> &'static str {
    match e {
        FsError::NotFound => "não encontrado",
        FsError::Exists => "já existe",
        FsError::NotDirectory => "não é uma pasta",
        FsError::IsDirectory => "é uma pasta",
        FsError::NotEmpty => "a pasta não está vazia",
        FsError::NoSpace => "disco cheio",
        FsError::InvalidName => "nome não permitido",
        FsError::Busy => "em uso, ou destino dentro da própria origem",
        FsError::TooLarge => "arquivo grande demais",
        FsError::Io => "erro do disco",
        FsError::Corrupt => "o disco tem dados inválidos",
        FsError::NoVolume => "nenhum disco de dados",
    }
}

fn launch(line: &str, cwd: &str) {
    let mut started: Vec<(Arc<Life>, &str)> = Vec::new();
    let mut quoted = false;
    let parts = line.split(|c| {
        quoted ^= c == '"';
        c == '&' && !quoted
    });
    for cmd in parts.map(str::trim).filter(|c| !c.is_empty()) {
        match process::spawn(cmd, cwd) {
            Ok(life) => started.push((life, cmd)),
            Err(e) => println!("{cmd}: {}", describe(&e)),
        }
    }
    for (life, cmd) in started {
        let code = process::wait(&life);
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

fn describe(e: &LaunchError) -> String {
    use abi::LoadError::*;
    String::from(match e {
        LaunchError::NotFound => "comando ou programa desconhecido",
        LaunchError::Format => "não é um programa de Windows nem de Linux",
        LaunchError::Limit => "programas demais em execução",
        LaunchError::Disk => "erro ao ler o disco",
        LaunchError::NoMemory | LaunchError::Load(Memory(abi::MemError::OutOfMemory)) => "memória insuficiente",
        LaunchError::Load(Unsupported) => "só há suporte a programas de 64 bits",
        LaunchError::Load(Dynamic) => "usa bibliotecas compartilhadas, ainda sem suporte",
        LaunchError::Load(Graphical) => "programa com janelas, ainda sem suporte",
        LaunchError::Load(MissingSystemFile) => "falta ntdll.dll no disco",
        LaunchError::Load(Malformed | Memory(_)) => "arquivo inválido ou não suportado",
    })
}

fn meaning(code: i32) -> &'static str {
    match code as u32 {
        0xc000_0005 => " (acesso inválido à memória)",
        0xc000_001d => " (instrução inválida)",
        0xc000_0094 => " (divisão por zero)",
        0x8000_0003 => " (ponto de parada)",
        0xc000_0025 => " (exceção sem continuação)",
        0xe06d_7363 | 0x2047_4343 | 0x2147_4343 => " (exceção de C++ não tratada)",
        0xc000_0139 => " (função ausente)",
        0xc000_0409 => " (abortou)",
        0xc000_013a | 130 => " (interrompido)",
        132 => " (instrução inválida)",
        134 => " (abortou)",
        136 => " (erro aritmético)",
        139 => " (acesso inválido à memória)",
        _ => "",
    }
}
