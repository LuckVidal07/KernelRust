//! A área de trabalho: o que o menu mostra, como abrir programas e arquivos sem digitar, e
//! as perguntas sobre permissões. O desenho está em `crates/desktop`.
//!
//! Só a tarefa 0 abre programas e lê o disco aqui. Os outros deixam o pedido em uma fila.

use crate::arch::timer;
use crate::disk::Shared;
use crate::{device, println, process, sandbox, shell, sound, tty, windows};
use ::sandbox::{Access, app_of, inside, same_path};
use abi::Life;
use abi::window::WindowError;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use desktop::{Entry, Request};
use fs::{Files, OpenOptions};

const FILES: &str = "gerente.exe";
const EDITOR: &str = "/windows/system32/notepad.exe";
/// Pasta de quem usa, que o editor do sistema pode ler e gravar.
const DOCUMENTS: &str = "/documentos";

/// Programas que fazem parte do sistema. Os que não estiverem no disco não aparecem.
const PROGRAMS: [(&str, &str); 4] = [
    ("Arquivos", FILES),
    ("Bloco de notas", EDITOR),
    ("Campo minado", "/windows/system32/winemine.exe"),
    ("Relógio", "/windows/system32/clock.exe"),
];
const EXAMPLES: [(&str, &str); 2] = [("Janela e desenho", "janela.exe"), ("Controles", "controles.exe")];
/// Pastas da raiz em que não se procuram programas para o menu.
const NOT_PROGRAMS: [&str; 13] = [
    "windows",
    "bin",
    "usr",
    "lib",
    "lib64",
    "etc",
    "sandbox",
    "sistema",
    "tmp",
    "users",
    "documentos",
    "efi",
    "system volume information",
];
/// Outra pasta em que cada programa tem a sua.
const COLLECTION: &str = "/programas";
const MAX_FOUND: usize = 100;

/// Tempo em que um aviso ainda não aceita cliques.
const HOLD: u64 = timer::HZ;
/// Tempo até um que não é pergunta fechar sozinho.
const SHOWN: u64 = 12 * timer::HZ;
const MAX_WAITING: usize = 8;

/// O que um programa tentou usar sem poder.
#[derive(Clone, PartialEq)]
pub enum Wish {
    Video,
    Network,
    Path(Access, String),
}

#[derive(Clone)]
enum Action {
    Nothing,
    Run(String),
    Console,
    Off(&'static str),
}

enum Notice {
    Plain(String),
    Ask(String, Wish),
}

struct State {
    /// O que cada item do menu aberto faz.
    actions: Vec<Action>,
    /// Programas a abrir: linha e pasta.
    orders: VecDeque<(String, String)>,
    notices: VecDeque<Notice>,
    /// Pergunta na tela, se o aviso for uma, e desde quando ele está lá.
    asking: Option<(String, Wish)>,
    since: u64,
    /// Perguntas já respondidas com "não", até desligar.
    refused: Vec<(String, Wish)>,
    /// Programas abertos por aqui, para contar se terminarem com erro.
    running: Vec<(Arc<Life>, String)>,
    /// Sandboxes dos programas abertos por aqui: só elas geram perguntas.
    apps: Vec<String>,
    /// Quando gravar o volume escolhido. Espera a pessoa terminar de mexer.
    keep_volume: Option<u64>,
}

static STATE: crate::sync::Lock<State> = crate::sync::Lock::new(State {
    actions: Vec::new(),
    orders: VecDeque::new(),
    notices: VecDeque::new(),
    asking: None,
    since: 0,
    refused: Vec::new(),
    running: Vec::new(),
    apps: Vec::new(),
    keep_volume: None,
});
/// A barra está na tela.
static ON: AtomicBool = AtomicBool::new(false);

/// Liga ou desliga a barra de tarefas. Devolve como estava.
pub fn set(on: bool) -> bool {
    let before = ON.load(Ordering::Relaxed);
    if on != before && windows::set_bar(on) {
        ON.store(on, Ordering::Relaxed);
    }
    before
}

fn tell(text: String) {
    put(Notice::Plain(text));
}
fn put(n: Notice) {
    let mut s = STATE.lock();
    if s.notices.len() < MAX_WAITING {
        s.notices.push_back(n);
    }
}

/// Um programa foi impedido de usar algo. Se foi aberto por aqui, pergunta a quem usa.
pub fn wish(app: &str, wish: Wish) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let same = |a: &str, w: &Wish| same_path(a, app) && *w == wish;
    let mut s = STATE.lock();
    let known = s.refused.iter().chain(&s.asking).any(|(a, w)| same(a, w))
        || s.notices.iter().any(|n| matches!(n, Notice::Ask(a, w) if same(a, w)));
    let mine = s.apps.iter().any(|a| same_path(a, app));
    if mine && !known && s.notices.len() < MAX_WAITING {
        s.notices.push_back(Notice::Ask(app.into(), wish));
    }
}

/// Pede para abrir um programa ou arquivo. Quem chama já conferiu que o pedido vem do
/// sistema.
pub fn order(line: String, folder: String) -> Result<(), WindowError> {
    if !ON.load(Ordering::Relaxed) {
        return Err(WindowError::Unsupported);
    }
    let mut s = STATE.lock();
    if s.orders.len() >= MAX_WAITING {
        return Err(WindowError::Limit);
    }
    s.orders.push_back((line, folder));
    Ok(())
}

/// Atende o que foi pedido desde a última vez. Chamada só pela tarefa 0.
pub fn update() {
    /// Abrir um programa espera pelo disco, e a espera volta aqui.
    static INSIDE: AtomicBool = AtomicBool::new(false);
    if !ON.load(Ordering::Relaxed) || INSIDE.swap(true, Ordering::Relaxed) {
        return;
    }
    let requests = windows::with(|d| {
        d.set_clock(clock());
        Ok(d.take_requests())
    });
    for request in requests.unwrap_or_default() {
        serve(request);
    }
    let _ = windows::with(|d| {
        d.set_sound(sound::present().then(sound::volume));
        Ok(())
    });
    while let Some((line, folder)) = {
        let order = STATE.lock().orders.pop_front();
        order
    } {
        open(&line, &folder);
    }
    finished();
    notices();
    keep_volume();
    INSIDE.store(false, Ordering::Relaxed);
}

fn serve(request: Request) {
    match request {
        Request::Menu => {
            let (entries, actions) = menu();
            STATE.lock().actions = actions;
            let _ = windows::with(|d| {
                d.open_menu(entries);
                Ok(())
            });
        }
        Request::Choose(i) => {
            let action = STATE.lock().actions.get(i).cloned();
            match action.unwrap_or(Action::Nothing) {
                Action::Nothing => {}
                Action::Run(line) => open(&line, "/"),
                Action::Console => windows::show_console(),
                Action::Off(command) => _ = device::command(command, ""),
            }
        }
        Request::Run(line) => open(&line, "/"),
        Request::Files => open(FILES, "/"),
        Request::Volume(volume, muted) => {
            sound::set_volume(volume, muted);
            STATE.lock().keep_volume = Some(timer::ticks() + timer::HZ);
        }
        Request::Answer(yes) => {
            let asked = STATE.lock().asking.take();
            let Some((app, wish)) = asked else { return };
            if !yes {
                STATE.lock().refused.push((app, wish));
            } else if let Err(why) = shell::grant(&app, &wish) {
                tell(format!("Não foi possível permitir: {why}"));
            } else {
                tell(format!("Permitido. Vale a partir da próxima vez que {} for aberto.", short(&app)));
            }
        }
    }
}

fn keep_volume() {
    let due = STATE.lock().keep_volume.take_if(|t| timer::ticks() >= *t).is_some();
    if due {
        device::save_volume();
    }
}

/// `DD/MM/AAAA HH:MM`, como o relógio do computador diz.
fn clock() -> String {
    let now = process::now();
    let (days, minutes) = ((now / 86400) as i64, now / 60 % 1440);
    // De dias desde 1970 a dia, mês e ano, contando o ano a partir de março.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}/{m:02}/{y} {:02}:{:02}", minutes / 60, minutes % 60)
}

// ---- menu ----

fn menu() -> (Vec<Entry>, Vec<Action>) {
    let (mut entries, mut actions) = (Vec::new(), Vec::new());
    let mut add = |title: &str, action: Action| {
        entries.push(Entry { title: title.into(), heading: matches!(action, Action::Nothing) });
        actions.push(action);
    };
    let exists = |line: &str| Shared.stat(&process::locate(line, "/")).is_ok();
    add("Programas", Action::Nothing);
    for (title, line) in PROGRAMS {
        if exists(line) {
            add(title, Action::Run(line.into()));
        }
    }
    add("Console", Action::Console);
    let found = found();
    if !found.is_empty() {
        add("Seus programas", Action::Nothing);
        found.into_iter().for_each(|(title, path)| add(&title, Action::Run(format!("\"{path}\""))));
    }
    add("Exemplos", Action::Nothing);
    EXAMPLES.iter().for_each(|(title, line)| add(title, Action::Run((*line).into())));
    add("Computador", Action::Nothing);
    add("Reiniciar", Action::Off("reiniciar"));
    add("Desligar", Action::Off("desligar"));
    (entries, actions)
}

/// Programas de janela que quem usa pôs no disco: um nível abaixo da raiz ou de
/// `/programas`.
fn found() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut folders = Vec::new();
    for (base, items) in [("/", list("/")), (COLLECTION, list(COLLECTION))] {
        for (name, folder) in items {
            let known = base == "/" && NOT_PROGRAMS.iter().any(|n| n.eq_ignore_ascii_case(&name));
            if folder && !known {
                folders.push(fs::path::join(base, &name));
            }
        }
    }
    for folder in folders {
        for (name, is_folder) in list(&folder) {
            let path = fs::path::join(&folder, &name);
            let program = !is_folder && extension(&name).eq_ignore_ascii_case("exe");
            if program && out.len() < MAX_FOUND && kind(&path) == Some(Kind::Window) {
                out.push((name[..name.len() - 4].into(), path));
            }
        }
    }
    out.sort();
    out
}

/// Nome de cada item de uma pasta, e se é outra pasta.
fn list(path: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let Ok(dir) = Shared.open(path, OpenOptions::default()) else { return out };
    let mut position = 0;
    while let Ok(Some(e)) = Shared.next_entry(dir, &mut position) {
        if !e.name.starts_with('.') {
            out.push((e.name, e.info.directory));
        }
    }
    Shared.close(dir);
    out
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |p| p.1)
}

// ---- abrir ----

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Programa Windows que não usa o console.
    Window,
    Console,
    Text,
}

/// O que há em um arquivo, pelo começo dele. `None` se não for programa nem texto.
fn kind(path: &str) -> Option<Kind> {
    let mut head = [0; 1024];
    let file = Shared.open(path, OpenOptions::default()).ok()?;
    let n = Shared.read_at(file, 0, &mut head);
    Shared.close(file);
    let head = &head[..n.ok()?];
    if head.starts_with(b"MZ") {
        let at = |o: usize, n: usize| head.get(o..o + n);
        let pe = u32::from_le_bytes(at(0x3c, 4)?.try_into().ok()?) as usize;
        // Subsistema 2: interface gráfica. Com um cabeçalho fora do começo do arquivo, não
        // dá para saber, e o console serve para os dois.
        let graphic = at(pe.saturating_add(92).min(head.len()), 2) == Some(&[2, 0]);
        return Some(if graphic { Kind::Window } else { Kind::Console });
    }
    if head.starts_with(b"\x7fELF") || head.starts_with(b"#!") {
        return Some(Kind::Console);
    }
    let utf16 = head.starts_with(&[0xff, 0xfe]);
    let text = match core::str::from_utf8(head) {
        Ok(_) => true,
        // Uma letra cortada no fim da leitura, ou um texto antigo em Windows-1252.
        Err(e) => e.error_len().is_none() || head.iter().filter(|&&b| b >= 0x80).count() * 4 < head.len(),
    };
    let control = |b: &u8| *b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c | 0x1b);
    (utf16 || text && !head.iter().any(control)).then_some(Kind::Text)
}

/// Último nome de um caminho.
fn short(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Abre um programa, um arquivo ou uma pasta.
fn open(line: &str, folder: &str) {
    let folder = process::resolve("/", folder);
    let words = process::words(line);
    let Some(name) = words.first() else { return };
    let path = process::locate(name, &folder);
    let Ok(info) = Shared.stat(&path) else {
        return tell(format!("Não há nenhum programa ou arquivo chamado {name}."));
    };
    if info.directory {
        return start(&format!("{FILES} \"{}\"", windows_path(&path)), "/", &path, None);
    }
    match kind(&path) {
        Some(Kind::Window) => start(line, &folder, &path, None),
        Some(Kind::Console) => {
            remember(app_of(&path));
            if tty::give(line, &folder) {
                windows::show_console();
            } else {
                tell(format!(
                    "O console está ocupado com outro programa. Espere ele terminar, ou encerre-o com \
                     Ctrl+C, para abrir {}.",
                    short(&path)
                ));
            }
        }
        Some(Kind::Text) if Shared.stat(EDITOR).is_ok() => {
            start(&format!("{EDITOR} \"{}\"", windows_path(&path)), DOCUMENTS, EDITOR, Some(&path));
        }
        _ => tell(format!("Ainda não há um programa para abrir {}.", short(&path))),
    }
}

fn windows_path(path: &str) -> String {
    format!("C:{}", path.replace('/', "\\"))
}

/// O que esta sandbox tentar usar sem poder vira uma pergunta.
fn remember(app: &str) {
    let mut s = STATE.lock();
    if !s.apps.iter().any(|a| same_path(a, app)) {
        s.apps.push(app.into());
    }
}

/// Inicia um programa de janela. `document` é um arquivo que quem usa escolheu abrir: a
/// escolha vale como permissão, só desta vez.
fn start(line: &str, folder: &str, path: &str, document: Option<&str>) {
    let app = String::from(app_of(path));
    let mut rules = sandbox::rules();
    if same_path(path, EDITOR) {
        rules.allow(&app, Access::Write, DOCUMENTS);
    }
    if let Some(d) = document.filter(|d| ::sandbox::SHARED.iter().all(|s| inside(d, s).is_none())) {
        rules.allow(&app, Access::Write, d);
    }
    let folder = if Shared.stat(folder).is_ok() { folder } else { "/" };
    remember(&app);
    match process::spawn(line, folder, &rules) {
        Ok(life) => {
            windows::expect(life.pid);
            STATE.lock().running.push((life, short(path).into()));
        }
        Err(e) => tell(format!("Não foi possível abrir {}: {}.", short(path), shell::describe(&e))),
    }
}

/// Conta os programas abertos por aqui que terminaram com um erro do sistema.
fn finished() {
    loop {
        let ended = {
            let mut s = STATE.lock();
            let at = s.running.iter().position(|r| r.0.code().is_some());
            at.map(|i| s.running.swap_remove(i))
        };
        let Some((life, name)) = ended else { return };
        let code = life.code().unwrap_or(0);
        // Um código comum é assunto do programa; estes são de quando ele não terminou por si.
        if code as u32 >= 0xc000_0000 && code as u32 != 0xc000_013a {
            println!("{name}: saiu com código {code:#x}{}", shell::meaning(code));
            tell(format!("{name} parou por causa de um erro{}. O console mostra os detalhes.", shell::meaning(code)));
        }
    }
}

// ---- avisos ----

fn notices() {
    let (open, now) = (windows::notice_open(), timer::ticks());
    let mut s = STATE.lock();
    if open {
        let (ready, over) = (now >= s.since + HOLD, s.asking.is_none() && now >= s.since + SHOWN);
        drop(s);
        if over {
            windows::close_notice();
            return;
        }
        if ready {
            let _ = windows::with(|d| {
                d.ready_notice();
                Ok(())
            });
        }
        return;
    }
    let Some(next) = s.notices.pop_front() else { return };
    s.since = now;
    let (text, yes, no) = match next {
        Notice::Plain(text) => (text, None, "Fechar"),
        Notice::Ask(app, wish) => {
            let what = match &wish {
                Wish::Video => String::from("a placa de vídeo"),
                Wish::Network => String::from("a rede"),
                Wish::Path(Access::Read, p) => format!("os arquivos de {p}"),
                Wish::Path(Access::Write, p) => format!("e mudar os arquivos de {p}"),
            };
            let text = format!("{} tentou usar {what}, e o sistema impediu.\n{app}", short(&app));
            s.asking = Some((app, wish));
            (text, Some(String::from("Permitir")), "Agora não")
        }
    };
    drop(s);
    let _ = windows::with(|d| {
        d.open_notice(&text, yes, no.into());
        Ok(())
    });
}
