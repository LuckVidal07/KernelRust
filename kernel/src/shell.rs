//! Console interativo mínimo.

use crate::arch::timer;
use crate::area::Wish;
use crate::device;
use crate::disk::{self, Shared};
use crate::gpu::{self, Error};
use crate::process;
use crate::sandbox::{is_tool, rules, save};
use crate::{area, console, mm, print, println, selftest, tty, vulkan, windows};
use ::sandbox::{Access, app_of, inside, private_name};
use abi::{LaunchError, Life};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use fs::{Files, FsError, OpenOptions};

pub fn run() -> ! {
    println!("Digite \"ajuda\" para ver os comandos.");
    let mut cwd = String::from("/");
    area::set(true);
    loop {
        console::set_color(console::ACCENT);
        match cwd.as_str() {
            "/" => print!("fusao> "),
            dir => print!("fusao {dir}> "),
        }
        console::set_color(console::TEXT);
        match tty::read_line(process::idle) {
            (line, None) => execute(line.trim(), &mut cwd),
            // A pasta é só deste comando.
            (line, Some(folder)) => launch(&line, &folder),
        }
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
    if let Some(done) = permissions(command, rest, cwd) {
        if let Err(message) = done {
            println!("{command}: {message}");
        }
        return;
    }
    if device::command(command, rest.trim()) {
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
            println!("permissoes o que cada programa pode acessar além do que é dele");
            println!("permitir   libera uma pasta: permitir /py ler /documentos (ou gravar)");
            println!("bloquear   retira uma permissão: bloquear /py /documentos");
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
            println!("hardware   lista os dispositivos do computador");
            println!("rede       mostra a placa e o endereço de rede");
            println!("ping       confere se um computador responde: ping example.com");
            println!("teclado    mostra ou troca a disposição: teclado internacional, americano ou abnt2");
            println!("volume     mostra ou muda o volume: volume 50, ou volume mudo");
            println!("registro   grava o diagnóstico em /sistema/registro.txt");
            println!("limpar     limpa a tela");
            println!("reiniciar  reinicia o computador");
            println!("desligar   desliga o computador");
            println!("pane       provoca uma falha no kernel, para ver o diagnóstico");
            println!();
            println!("Para rodar um programa, digite o nome e os argumentos: ola.exe Maria");
            println!("Também valem programas guardados no disco de dados: /pasta/programa");
            println!("Cada programa vê só a própria pasta, o sistema e o que você permitir.");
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
        "vulkan" if windows::any() => {
            println!("vulkan: feche as janelas antes; este desenho ocupa a tela inteira");
        }
        "vulkan" => {
            let bar = area::set(false);
            // Devolve a tela ao console, de onde o desenho a toma.
            windows::update();
            let result = show_vulkan();
            area::set(bar);
            if let Err(e) = result {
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

/// Comandos da sandbox. `None` se `command` não for um deles.
fn permissions(command: &str, rest: &str, cwd: &str) -> Option<Result<(), String>> {
    let fields = process::words(rest);
    let usage = |t: &str| Err(format!("uso: {command} {t}"));
    Some(match (command, &fields[..]) {
        ("permissoes", fields) if fields.len() < 2 => {
            let rules = rules();
            let app = fields.first().map(|p| app(p, cwd));
            let shown = |r: &str| app.as_ref().is_none_or(|a| ::sandbox::same_path(a, r));
            let mut any = false;
            for a in rules.video.iter().filter(|a| shown(a)) {
                println!("{a}  pode usar  video");
                any = true;
            }
            for a in rules.network.iter().filter(|a| shown(a)) {
                println!("{a}  pode usar  rede");
                any = true;
            }
            for r in rules.paths.iter().filter(|r| shown(&r.app)) {
                let access = if r.access == Access::Write { "ler e gravar" } else { "ler" };
                println!("{}  pode {access}  {}", r.app, r.path);
                any = true;
            }
            if !any {
                println!("Nenhuma permissão além das padrão.");
            }
            Ok(())
        }
        ("permitir", [program, access, what]) if access == "usar" && what == "video" => {
            let app = app(program, cwd);
            known(&app).and_then(|()| {
                let mut rules = rules();
                rules.allow_video(&app);
                save(&rules).map_err(|e| String::from(explain(e)))?;
                println!("{app} pode usar a placa de vídeo, a partir da próxima vez que for iniciado");
                Ok(())
            })
        }
        ("permitir", [program, access, what]) if access == "usar" && what == "rede" => {
            let app = app(program, cwd);
            known(&app).and_then(|()| {
                let mut rules = rules();
                rules.allow_network(&app);
                save(&rules).map_err(|e| String::from(explain(e)))?;
                println!("{app} pode usar a rede, a partir da próxima vez que for iniciado");
                Ok(())
            })
        }
        ("permitir", [program, access, path]) => match &access[..] {
            "ler" => allow(&app(program, cwd), Access::Read, &folder(path, cwd)),
            "gravar" => allow(&app(program, cwd), Access::Write, &folder(path, cwd)),
            _ => usage("PROGRAMA ler|gravar PASTA"),
        },
        ("bloquear", [program, what]) if what == "video" => {
            let (mut rules, app) = (rules(), app(program, cwd));
            if rules.block_video(&app) {
                save(&rules).map(|()| println!("{app} não pode usar a placa de vídeo")).map_err(|e| explain(e).into())
            } else {
                Err(format!("{app} não tinha permissão para usar a placa de vídeo"))
            }
        }
        ("bloquear", [program, what]) if what == "rede" => {
            let (mut rules, app) = (rules(), app(program, cwd));
            if rules.block_network(&app) {
                save(&rules).map(|()| println!("{app} não pode mais usar a rede")).map_err(|e| explain(e).into())
            } else {
                Err(format!("{app} não tinha permissão para usar a rede"))
            }
        }
        ("bloquear", [program, path]) => {
            let (mut rules, app, path) = (rules(), app(program, cwd), folder(path, cwd));
            if rules.block(&app, &path) {
                save(&rules).map(|()| println!("{app} não acessa mais {path}")).map_err(|e| explain(e).into())
            } else {
                Err(format!("{app} não tinha permissão para {path}"))
            }
        }
        ("permissoes", _) => usage("[PROGRAMA]"),
        ("permitir", _) => usage("PROGRAMA ler|gravar PASTA, ou PROGRAMA usar rede"),
        ("bloquear", _) => usage("PROGRAMA PASTA"),
        _ => return None,
    })
}

/// Programa ou pasta de programas, como a sandbox os identifica.
fn app(typed: &str, cwd: &str) -> String {
    let path = process::locate(typed, cwd);
    if !Shared.stat(&path).is_ok_and(|i| i.directory) {
        return String::from(app_of(&path));
    }
    // A pasta vale pelos programas que estão nela.
    let inner = fs::path::join(&path, "x");
    let app = app_of(&inner);
    // Os de uma pasta de uso geral têm, cada um, a sua sandbox.
    if app == inner { String::from("/") } else { String::from(app) }
}

fn folder(typed: &str, cwd: &str) -> String {
    if typed == "tudo" { String::from("/") } else { process::resolve(cwd, typed) }
}

/// Há um programa a quem dar permissões?
fn known(app: &str) -> Result<(), String> {
    if app == "/" || private_name(app).is_none() || Shared.stat(app).is_err() {
        return Err(String::from("indique um programa ou a pasta dele"));
    }
    if is_tool(app) {
        return Err(format!("{app} faz parte do console e já acessa tudo"));
    }
    Ok(())
}

/// Grava uma permissão que quem usa concedeu em uma pergunta.
pub fn grant(app: &str, wish: &Wish) -> Result<(), String> {
    match wish {
        Wish::Path(access, path) => allow(app, *access, path),
        Wish::Video | Wish::Network => {
            known(app)?;
            let mut rules = rules();
            if *wish == Wish::Video {
                rules.allow_video(app)
            } else {
                rules.allow_network(app)
            };
            save(&rules).map_err(|e| String::from(explain(e)))
        }
    }
}

fn allow(app: &str, access: Access, path: &str) -> Result<(), String> {
    known(app)?;
    let reserved = [::sandbox::PRIVATE, ::sandbox::SYSTEM].into_iter().chain(::sandbox::SHARED);
    if let Some(r) = reserved.into_iter().find(|r| inside(path, r).is_some()) {
        return Err(format!("{r} é do sistema e não pode ser liberada"));
    }
    Shared.stat(path).map_err(|e| format!("{path}: {}", explain(e)))?;
    let mut rules = rules();
    if !rules.allow(app, access, path) {
        return Err(String::from("nome não permitido"));
    }
    save(&rules).map_err(|e| String::from(explain(e)))?;
    let what = if access == Access::Write { "ler e gravar em" } else { "ler" };
    println!("{app} pode {what} {path}, a partir da próxima vez que for iniciado");
    Ok(())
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
        "mostrar" => disk::read_file(&mut Shared, &at(one), 1 << 20).map(|data| {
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
    let options = OpenOptions { create: true, exclusive: true, truncate: false, write: true };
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
        FsError::Denied => "sem permissão",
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
        match process::spawn(cmd, cwd, &rules()) {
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

pub fn describe(e: &LaunchError) -> String {
    use abi::LoadError::*;
    String::from(match e {
        LaunchError::NotFound => "comando ou programa desconhecido",
        LaunchError::Format => "não é um programa de Windows nem de Linux",
        LaunchError::Limit => "programas demais em execução",
        LaunchError::Disk => "erro ao ler o disco",
        LaunchError::NoMemory | LaunchError::Load(Memory(abi::MemError::OutOfMemory)) => "memória insuficiente",
        LaunchError::Load(Unsupported) => "só há suporte a programas de 64 bits",
        LaunchError::Load(MissingLoader(path)) => return format!("falta o carregador de bibliotecas {path}"),
        LaunchError::Load(MissingSystemFile) => "falta ntdll.dll no disco",
        LaunchError::Load(Malformed | Memory(_)) => "arquivo inválido ou não suportado",
    })
}

pub fn meaning(code: i32) -> &'static str {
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
