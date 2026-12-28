//! `cmd.exe` do Fusao: o interpretador que outros programas chamam para rodar uma linha de
//! comando (`cmd /c`) ou um roteiro `.bat`. Cobre a linguagem descrita em `help cmd`, menos
//! o que pede janelas, discos ou associações de arquivos.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::{format, vec};
use cmd::{Condition, Error, Items, Node, Redirect, Target, Variables};
use core::ptr::null;
use programas_windows::*;

const INVALID: usize = usize::MAX;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const APPEND: u32 = 4;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
const FOREVER: u32 = u32::MAX;
const STREAMS: [u32; 3] = [STD_INPUT, STD_OUTPUT, STD_ERROR];
/// O Windows usa este código quando o programa não existe.
const NOT_FOUND: i32 = 9009;
/// Chamadas de roteiros e rótulos, umas dentro das outras.
const MAX_CALLS: usize = 60;

// ---- sistema ----

fn z(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|c| *c != 0).chain([0]).collect()
}
/// Chama uma função que preenche um texto e devolve o tamanho.
fn filled(f: impl Fn(u32, *mut u16) -> u32) -> Option<String> {
    let mut b = vec![0u16; 300];
    loop {
        let n = f(b.len() as u32, b.as_mut_ptr()) as usize;
        if n == 0 {
            return None;
        }
        if n < b.len() {
            return Some(String::from_utf16_lossy(&b[..n]));
        }
        b = vec![0; n + 1];
    }
}
fn full(path: &str) -> String {
    let p = z(path);
    // SAFETY: texto terminado em zero e área com o tamanho informado.
    filled(|n, out| unsafe { GetFullPathNameW(p.as_ptr(), n, out, 0) }).unwrap_or_else(|| path.into())
}
fn current() -> String {
    // SAFETY: idem.
    filled(|n, out| unsafe { GetCurrentDirectoryW(n, out) }).unwrap_or_default()
}
fn environment(name: &str) -> Option<String> {
    let name = z(name);
    let mut b = vec![0u16; 32768];
    // SAFETY: idem. Uma variável vazia também devolve zero, sem erro.
    unsafe {
        let n = GetEnvironmentVariableW(name.as_ptr(), b.as_mut_ptr(), b.len() as u32) as usize;
        (n > 0 && n < b.len() || GetLastError() == 0).then(|| String::from_utf16_lossy(&b[..n.min(b.len())]))
    }
}
fn set_environment(name: &str, value: Option<&str>) -> bool {
    let (name, value) = (z(name), value.map(z));
    // SAFETY: textos terminados em zero.
    unsafe { SetEnvironmentVariableW(name.as_ptr(), value.as_ref().map_or(null(), |v| v.as_ptr())) != 0 }
}
/// Todas as variáveis, menos as internas, que começam por `=`.
fn all_environment() -> Vec<(String, String)> {
    let mut out = Vec::new();
    // SAFETY: bloco de textos terminado por um vazio, liberado no fim.
    unsafe {
        let block = GetEnvironmentStringsW();
        let mut p = block;
        while p.read() != 0 {
            let entry = apoio::wstr(p);
            p = p.add(entry.len() + 1);
            let entry = String::from_utf16_lossy(entry);
            if let Some((name, value)) = entry.split_once('=').filter(|e| !e.0.is_empty()) {
                out.push((name.into(), value.into()));
            }
        }
        FreeEnvironmentStringsW(block);
    }
    out.sort_by_key(|(n, _): &(String, String)| n.to_uppercase());
    out
}
fn stream(which: usize) -> usize {
    // SAFETY: sem ponteiros.
    unsafe { GetStdHandle(STREAMS[which]) }
}
fn close(h: usize) {
    // SAFETY: handle deste programa.
    unsafe { CloseHandle(h) };
}
fn write_all(h: usize, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        let mut n = 0;
        // SAFETY: área válida.
        if unsafe { WriteFile(h, data.as_ptr(), data.len().min(1 << 20) as u32, &mut n, 0) } == 0 || n == 0 {
            return false;
        }
        data = &data[n as usize..];
    }
    true
}
fn read_some(h: usize, buf: &mut [u8]) -> usize {
    let mut n = 0;
    // SAFETY: idem.
    if unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, 0) } != 0 { n as usize } else { 0 }
}
fn read_all(h: usize) -> Vec<u8> {
    let (mut out, mut buf) = (Vec::new(), vec![0; 32 * 1024]);
    loop {
        match read_some(h, &mut buf) {
            0 => return out,
            n => out.extend_from_slice(&buf[..n]),
        }
    }
}
fn open(path: &str, access: u32, how: u32) -> Option<usize> {
    let p = z(path);
    // SAFETY: texto terminado em zero.
    Some(unsafe { CreateFileW(p.as_ptr(), access, 7, 0, how, 0x80, 0) }).filter(|&h| h != INVALID)
}
/// Atributos, se existir: 0x10 = pasta.
fn attributes(path: &str) -> Option<u32> {
    let p = z(path);
    // SAFETY: idem.
    Some(unsafe { GetFileAttributesW(p.as_ptr()) }).filter(|&a| a != u32::MAX)
}
fn is_folder(path: &str) -> bool {
    attributes(path).is_some_and(|a| a & 0x10 != 0)
}
fn last_error() -> u32 {
    // SAFETY: sem argumentos.
    unsafe { GetLastError() }
}

struct Found {
    name: String,
    folder: bool,
    size: u64,
    /// Data e hora locais: ano, mês, dia da semana, dia, hora, minuto.
    time: [u16; 8],
}
/// Itens de um padrão, sem `.` e `..`.
fn find(pattern: &str) -> Vec<Found> {
    let (p, mut data, mut out) = (z(pattern), vec![0u32; 148], Vec::new());
    // SAFETY: WIN32_FIND_DATA tem 592 bytes.
    unsafe {
        let h = FindFirstFileW(p.as_ptr(), data.as_mut_ptr().cast());
        if h == INVALID {
            return out;
        }
        loop {
            let name = String::from_utf16_lossy(apoio::wstr(data.as_ptr().byte_add(44).cast()));
            if name != "." && name != ".." {
                let (mut local, mut time) = (0, [0; 8]);
                FileTimeToLocalFileTime(&(u64::from(data[5]) | u64::from(data[6]) << 32), &mut local);
                FileTimeToSystemTime(&local, &mut time);
                let size = u64::from(data[7]) << 32 | u64::from(data[8]);
                out.push(Found { name, folder: data[0] & 0x10 != 0, size, time });
            }
            if FindNextFileW(h, data.as_mut_ptr().cast()) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    out
}
fn has_pattern(s: &str) -> bool {
    s.contains(['*', '?'])
}
/// Pasta de um caminho, com a barra, para juntar aos nomes encontrados nela.
fn prefix(path: &str) -> &str {
    &path[..path.rfind(['\\', '/', ':']).map_or(0, |i| i + 1)]
}
fn plain(word: &str) -> String {
    word.chars().filter(|c| *c != '"').collect()
}

// ---- interpretador ----

/// Por que a execução parou de seguir para o próximo comando.
#[derive(PartialEq)]
enum Flow {
    Next,
    Goto(String),
    /// `exit /b`: sai do roteiro ou da chamada atual.
    Return,
    /// `exit`
    Quit,
}

struct Script {
    lines: Vec<String>,
}

struct Saved {
    variables: Vec<(String, String)>,
    folder: String,
    delayed: bool,
}

#[derive(Default)]
struct Shell {
    /// Resultado do último comando, que `&&` e `||` consultam.
    result: i32,
    /// `%ERRORLEVEL%`: comandos internos que dão certo não o mudam.
    level: i32,
    args: Option<Vec<String>>,
    loops: Vec<(char, String)>,
    delayed: bool,
    echo: bool,
    saved: Vec<Saved>,
    folders: Vec<String>,
    calls: usize,
    seed: u32,
}

struct Environment;
impl Variables for Environment {
    fn get(&self, name: &str) -> Option<String> {
        environment(name)
    }
    fn set(&mut self, name: &str, value: &str) {
        set_environment(name, Some(value));
    }
}

macro_rules! say {
    ($($t:tt)*) => { write_all(stream(1), format!("{}\r\n", format_args!($($t)*)).as_bytes()) };
}
macro_rules! complain {
    ($($t:tt)*) => { write_all(stream(2), format!("{}\r\n", format_args!($($t)*)).as_bytes()) };
}

fn explain(code: u32) -> &'static str {
    match code {
        2 => "O sistema não pode encontrar o arquivo especificado.",
        3 => "O sistema não pode encontrar o caminho especificado.",
        5 => "Acesso negado.",
        32 => "O arquivo está sendo usado por outro programa.",
        80 | 183 => "Já existe uma pasta ou arquivo com esse nome.",
        112 => "Não há espaço suficiente no disco.",
        145 => "A pasta não está vazia.",
        193 => "Este arquivo não é um programa que o Fusao execute.",
        267 => "O nome da pasta é inválido.",
        _ => "O comando não pôde ser concluído.",
    }
}

const COMMANDS: &[&str] = &[
    "echo", "cd", "chdir", "set", "exit", "copy", "del", "erase", "md", "mkdir", "rd", "rmdir", "type", "move", "ren",
    "rename", "dir", "cls", "ver", "pushd", "popd", "title", "pause", "call", "goto", "shift", "setlocal", "endlocal",
    "start", "path", "prompt", "color", "verify", "vol", "date", "time", "break", "mklink",
];

/// Nome do comando interno e o que vem depois dele.
fn internal(text: &str) -> Option<(&'static str, &str)> {
    let n = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let name = COMMANDS.iter().find(|c| c.eq_ignore_ascii_case(&text[..n]))?;
    let rest = &text[n..];
    let ends = match rest.chars().next() {
        None => true,
        Some(c) if matches!(c, ' ' | '\t' | '/' | ',' | ';' | '=' | '"') => true,
        // `cd..`, `cd\` e `echo.` valem; `copy.exe` é outro programa.
        Some('.' | '\\' | ':' | '(' | '[' | '+') => matches!(*name, "cd" | "chdir" | "echo" | "md" | "rd" | "goto"),
        _ => false,
    };
    ends.then_some((name, rest))
}

/// Separa as opções (`/x`) dos nomes, já sem aspas.
fn options(rest: &str) -> (Vec<String>, Vec<String>) {
    let (mut flags, mut names) = (Vec::new(), Vec::new());
    for w in cmd::words(rest) {
        // `del x/f` também é aceito, mas um caminho com barras comuns, não.
        if let Some(all) = w.strip_prefix('/') {
            flags.extend(all.split('/').map(str::to_ascii_lowercase));
        } else {
            names.push(plain(&w));
        }
    }
    (flags, names)
}

/// Programa ou roteiro: o caminho pedido, ou o nome em cada pasta de PATH, com as
/// extensões de PATHEXT.
fn locate(name: &str) -> Option<String> {
    let last = &name[prefix(name).len()..];
    if last.is_empty() {
        return None;
    }
    let extensions = environment("PATHEXT").unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
    let mut endings: Vec<&str> = extensions.split(';').filter(|e| !e.is_empty()).collect();
    // Sem extensão, um programa Linux.
    endings.insert(if last.contains('.') { 0 } else { endings.len() }, "");
    let path = environment("PATH").unwrap_or_default();
    let folders: Vec<&str> = if name.len() > last.len() {
        vec![""]
    } else {
        core::iter::once(".").chain(path.split(';')).chain(["C:\\bin"]).collect()
    };
    folders.into_iter().find_map(|f| {
        let f = f.trim_matches('"');
        endings.iter().find_map(|e| {
            let p = if name.len() > last.len() { format!("{name}{e}") } else { format!("{f}\\{name}{e}") };
            attributes(&p).filter(|a| a & 0x10 == 0).map(|_| full(&p))
        })
    })
}
fn is_script(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
}

/// Primeira palavra, sem aspas, e o que vem depois.
fn first_word(text: &str) -> (String, &str) {
    let mut quoted = false;
    let end = text.find(|c: char| {
        quoted ^= c == '"';
        !quoted && matches!(c, ' ' | '\t' | ',' | ';' | '=')
    });
    let (name, rest) = text.split_at(end.unwrap_or(text.len()));
    (plain(name), rest)
}

/// Cria um processo com a entrada e as saídas atuais.
fn spawn(program: &str, line: &str, folder: Option<&str>) -> Result<usize, u32> {
    let (program, line, folder) = (z(program), z(line), folder.map(z));
    let (mut startup, mut out) = ([0usize; 13], [0usize; 3]);
    startup[0] = 104;
    let folder = folder.as_ref().map_or(null(), |f| f.as_ptr());
    // SAFETY: textos terminados em zero e estruturas locais.
    unsafe {
        if CreateProcessW(program.as_ptr(), line.as_ptr(), 0, 0, 0, 0, 0, folder, &startup, &mut out) == 0 {
            return Err(GetLastError());
        }
    }
    close(out[1]);
    Ok(out[0])
}
fn wait(process: usize) -> i32 {
    let mut code = 1;
    // SAFETY: handle devolvido por `spawn`.
    unsafe {
        WaitForSingleObject(process, FOREVER);
        GetExitCodeProcess(process, &mut code);
    }
    close(process);
    code as i32
}

impl Shell {
    fn variable(&self, name: &str) -> Option<String> {
        environment(name).or_else(|| {
            let mut t = [0; 8];
            // SAFETY: variável local.
            unsafe { GetLocalTime(&mut t) };
            Some(match name.to_ascii_uppercase().as_str() {
                "ERRORLEVEL" => self.level.to_string(),
                "CD" => current(),
                "DATE" => format!("{:02}/{:02}/{}", t[3], t[1], t[0]),
                "TIME" => format!("{:2}:{:02}:{:02},{:02}", t[4], t[5], t[6], t[7] / 10),
                "RANDOM" => {
                    // SAFETY: sem argumentos.
                    let now = unsafe { GetTickCount64() } as u32;
                    let x = (now ^ self.seed.rotate_left(16)).wrapping_mul(0x9e37_79b9);
                    ((x ^ x >> 15) % 32768).to_string()
                }
                _ => return None,
            })
        })
    }

    /// Troca feita na hora de executar.
    fn late(&self, text: &str) -> String {
        let t = cmd::loops(text, &self.loops, &full);
        if self.delayed { cmd::delayed(&t, &|n| self.variable(n)) } else { t }
    }
    fn early(&mut self, line: &str) -> String {
        self.seed = self.seed.wrapping_add(1);
        cmd::percent(line, self.args.as_deref(), &|n| self.variable(n), &full)
    }

    /// Registra o fim de um comando interno.
    fn done(&mut self, ok: bool) {
        self.result = i32::from(!ok);
        if !ok {
            self.level = 1;
        }
    }
    fn failed(&mut self, code: u32) {
        complain!("{}", explain(code));
        self.done(false);
    }

    fn execute(&mut self, node: &Node) -> Flow {
        match node {
            Node::Simple(text) => {
                let text = self.late(text);
                self.command(text.trim())
            }
            Node::Sequence(all) => {
                for n in all {
                    match self.execute(n) {
                        Flow::Next => {}
                        f => return f,
                    }
                }
                Flow::Next
            }
            Node::And(a, b) | Node::Or(a, b) => match self.execute(a) {
                Flow::Next if (self.result == 0) == matches!(node, Node::And(..)) => self.execute(b),
                f => f,
            },
            Node::Pipe(sides) => {
                self.pipeline(sides);
                Flow::Next
            }
            Node::If { not, condition, then, other } => match (self.test(condition) != *not, other) {
                (true, _) => self.execute(then),
                (_, Some(other)) => self.execute(other),
                _ => Flow::Next,
            },
            Node::For { variable, items, body } => self.repeat(*variable, items, body),
            Node::Redirected(inner, redirects) => {
                let before = [0, 1, 2].map(stream);
                let mut opened = Vec::new();
                let ok = redirects.iter().all(|r| self.redirect(r, &mut opened));
                let flow = if ok { self.execute(inner) } else { Flow::Next };
                for (which, h) in STREAMS.into_iter().zip(before) {
                    // SAFETY: handles de antes, ainda abertos.
                    unsafe { SetStdHandle(which, h) };
                }
                opened.into_iter().for_each(close);
                flow
            }
        }
    }

    fn redirect(&mut self, r: &Redirect, opened: &mut Vec<usize>) -> bool {
        let h = match &r.target {
            Target::Same(n) => Ok(stream(*n as usize)),
            Target::Read(p) => open(&plain(&self.late(p)), READ, OPEN_EXISTING).ok_or(()),
            Target::Write(p) => open(&plain(&self.late(p)), WRITE, CREATE_ALWAYS).ok_or(()),
            Target::Append(p) => open(&plain(&self.late(p)), APPEND, OPEN_ALWAYS).ok_or(()),
        };
        let Ok(h) = h else {
            self.failed(last_error());
            return false;
        };
        if !matches!(r.target, Target::Same(_)) {
            opened.push(h);
        }
        // SAFETY: handle aberto acima, que `execute` só fecha depois de repor o anterior.
        unsafe { SetStdHandle(STREAMS[r.stream as usize], h) };
        true
    }

    fn test(&self, c: &Condition) -> bool {
        match c {
            Condition::Exist(p) => {
                let p = plain(&self.late(p));
                if has_pattern(&p) { !find(&p).is_empty() } else { attributes(&p).is_some() }
            }
            Condition::Defined(n) => self.variable(&self.late(n)).is_some(),
            Condition::ErrorLevel(n) => self.late(n).parse().is_ok_and(|n: i32| self.level >= n),
            Condition::Compare { left, op, right, fold } => {
                let [a, b] = [left, right].map(|s| self.late(s));
                let [a, b] = if *fold { [a.to_lowercase(), b.to_lowercase()] } else { [a, b] };
                let order = match (a.parse::<i64>(), b.parse::<i64>()) {
                    (Ok(a), Ok(b)) if op != "==" => a.cmp(&b),
                    _ => a.cmp(&b),
                };
                match op.as_str() {
                    "NEQ" => order.is_ne(),
                    "LSS" => order.is_lt(),
                    "LEQ" => order.is_le(),
                    "GTR" => order.is_gt(),
                    "GEQ" => order.is_ge(),
                    _ => order.is_eq(),
                }
            }
        }
    }

    // ---- for ----

    fn repeat(&mut self, variable: char, items: &Items, body: &Node) -> Flow {
        let run = |shell: &mut Self, value: String| {
            shell.loops.push((variable, value));
            let f = shell.execute(body);
            shell.loops.pop();
            f
        };
        match items {
            Items::Names { list, folders } => {
                for w in cmd::words(&self.late(list)) {
                    let name = plain(&w);
                    let values = if has_pattern(&name) {
                        let all = find(&name).into_iter().filter(|f| f.folder == *folders);
                        all.map(|f| format!("{}{}", prefix(&name), f.name)).collect()
                    } else {
                        vec![w]
                    };
                    for v in values {
                        match run(self, v) {
                            Flow::Next => {}
                            f => return f,
                        }
                    }
                }
            }
            Items::Steps(list) => {
                let n: Vec<i64> = cmd::words(&self.late(list)).iter().map(|w| w.parse().unwrap_or(0)).collect();
                let [mut at, step, end] = [0, 1, 2].map(|i| n.get(i).copied().unwrap_or(0));
                while if step >= 0 { at <= end } else { at >= end } {
                    match run(self, at.to_string()) {
                        Flow::Next => {}
                        f => return f,
                    }
                    at += step;
                }
            }
            Items::Lines { options, source } => return self.lines(variable, options, source, body),
        }
        Flow::Next
    }

    /// `for /f`: linhas de arquivos, de um texto ou da saída de um comando.
    fn lines(&mut self, variable: char, options: &str, source: &str, body: &Node) -> Flow {
        let options = plain(options);
        let lower = options.to_ascii_lowercase();
        let (back, source) = (lower.contains("usebackq"), self.late(source));
        let source = source.trim();
        let between = |q: char| source.strip_prefix(q).and_then(|s| s.strip_suffix(q));
        let (command, literal) = if back { (between('`'), between('\'')) } else { (between('\''), between('"')) };
        let text = if let Some(line) = command {
            self.output(line)
        } else if let Some(t) = literal {
            t.into()
        } else {
            let mut all = String::new();
            for w in cmd::words(source) {
                let Some(h) = open(&plain(&w), READ, OPEN_EXISTING) else {
                    self.failed(last_error());
                    return Flow::Next;
                };
                all.push_str(&String::from_utf8_lossy(&read_all(h)));
                close(h);
            }
            all
        };
        let value = |key: &str| lower.find(key).map(|i| &options[i + key.len()..]);
        let word = |v: &str| v.split(' ').next().unwrap_or("").to_string();
        let delimiters = value("delims=").map_or(" \t".into(), |v| {
            // Um espaço só vale como separador no fim das opções.
            let end = v.find(' ').filter(|&i| i + 1 < v.len()).unwrap_or(v.len());
            v[..end].to_string()
        });
        let comment = value("eol=").map_or(Some(';'), |v| v.chars().next());
        let skip = value("skip=").and_then(|v| word(v).parse().ok()).unwrap_or(0);
        let tokens = value("tokens=").map_or("1".into(), word);
        let mut wanted = Vec::new();
        for t in tokens.trim_end_matches('*').split(',').filter(|t| !t.is_empty()) {
            let (a, b) = t.split_once('-').unwrap_or((t, t));
            if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                wanted.extend((a.max(1)..=b.min(31)).collect::<Vec<_>>());
            }
        }
        let rest = tokens.ends_with('*');
        for line in text.lines().skip(skip).filter(|l| !l.is_empty()) {
            if comment.is_some_and(|c| line.starts_with(c)) {
                continue;
            }
            // Começo e fim de cada item, contando separadores seguidos como um só.
            let mut parts: Vec<(usize, usize)> = Vec::new();
            let mut at = 0;
            loop {
                let from = line[at..].find(|c| !delimiters.contains(c)).map(|i| at + i);
                let Some(from) = from else { break };
                at = line[from..].find(|c| delimiters.contains(c)).map_or(line.len(), |i| from + i);
                parts.push((from, at));
            }
            let mut values: Vec<&str> =
                wanted.iter().map(|&n| parts.get(n - 1).map_or("", |&(a, b)| &line[a..b])).collect();
            if rest {
                let n = wanted.iter().max().map_or(0, |n| *n);
                values.push(parts.get(n).map_or("", |&(a, _)| &line[a..]));
            }
            if parts.is_empty() {
                continue;
            }
            let count = values.len();
            for (i, v) in values.into_iter().enumerate() {
                if let Some(c) = char::from_u32(variable as u32 + i as u32) {
                    self.loops.push((c, v.into()));
                }
            }
            let flow = self.execute(body);
            self.loops.truncate(self.loops.len() - count);
            if flow != Flow::Next {
                return flow;
            }
        }
        Flow::Next
    }

    /// Tudo o que um comando escreve.
    fn output(&mut self, line: &str) -> String {
        let (mut read, mut write) = (0, 0);
        // SAFETY: variáveis locais.
        if unsafe { CreatePipe(&mut read, &mut write, 0, 0) } == 0 {
            return String::new();
        }
        let before = stream(1);
        // SAFETY: handle criado acima, reposto antes de fechar.
        unsafe { SetStdHandle(STD_OUTPUT, write) };
        let child = self.side(line);
        // SAFETY: idem.
        unsafe { SetStdHandle(STD_OUTPUT, before) };
        close(write);
        let text = String::from_utf8_lossy(&read_all(read)).into_owned();
        close(read);
        if let Some(c) = child {
            self.level = wait(c);
            self.result = self.level;
        }
        text
    }

    // ---- programas ----

    /// Um lado de um cano: direto, se for só um programa, ou em outro interpretador.
    fn side(&mut self, text: &str) -> Option<usize> {
        let text = self.late(text);
        let text = text.trim();
        if let Ok(Node::Simple(line)) = cmd::parse(text) {
            let line = line.trim();
            let name = first_word(line).0;
            if internal(line).is_none()
                && let Some(p) = locate(&name).filter(|p| !is_script(p))
            {
                return self.start(&p, line, None);
            }
        }
        // SAFETY: área com o tamanho informado.
        let own = filled(|n, out| unsafe { GetModuleFileNameW(0, out, n) }).unwrap_or_default();
        let mode = if self.delayed { "/v:on " } else { "" };
        self.start(&own, &format!("\"{own}\" /d {mode}/s /c \"{text}\""), None)
    }
    fn start(&mut self, program: &str, line: &str, folder: Option<&str>) -> Option<usize> {
        match spawn(program, line, folder) {
            Ok(p) => Some(p),
            Err(e) => {
                self.failed(e);
                None
            }
        }
    }

    fn pipeline(&mut self, sides: &[String]) {
        let [input, output] = [0, 1].map(stream);
        let (mut children, mut from) = (Vec::new(), input);
        for (i, text) in sides.iter().enumerate() {
            let (mut read, mut write) = (0, output);
            // SAFETY: variáveis locais; os handles são repostos no fim.
            unsafe {
                if i + 1 < sides.len() && CreatePipe(&mut read, &mut write, 0, 0) == 0 {
                    self.failed(last_error());
                    break;
                }
                SetStdHandle(STD_INPUT, from);
                SetStdHandle(STD_OUTPUT, write);
            }
            children.push(self.side(text));
            // As pontas já estão com os programas: guardar uma cópia impediria o fim deles.
            if write != output {
                close(write);
            }
            if from != input {
                close(from);
            }
            from = read;
        }
        // SAFETY: handles de antes.
        unsafe {
            SetStdHandle(STD_INPUT, input);
            SetStdHandle(STD_OUTPUT, output);
        }
        for c in children {
            self.result = c.map_or(1, wait);
            self.level = self.result;
        }
    }

    /// `called`: veio de `call`, e o roteiro atual continua depois.
    fn program(&mut self, text: &str, called: bool) -> Flow {
        let (name, rest) = first_word(text);
        let Some(path) = locate(&name) else {
            complain!("'{name}' não é reconhecido como um comando interno, um programa ou um roteiro.");
            (self.level, self.result) = (NOT_FOUND, NOT_FOUND);
            return Flow::Next;
        };
        if is_script(&path) {
            let args = core::iter::once(name).chain(cmd::words(rest)).collect();
            let transfers = self.args.is_some() && !called;
            return match self.script(&path, args) {
                Flow::Quit => Flow::Quit,
                // Sem `call`, quem chamou não volta a rodar.
                _ if transfers => Flow::Return,
                _ => Flow::Next,
            };
        }
        if let Some(p) = self.start(&path, text, None) {
            self.level = wait(p);
            self.result = self.level;
        }
        Flow::Next
    }

    // ---- roteiros ----

    fn script(&mut self, path: &str, args: Vec<String>) -> Flow {
        let Some(h) = open(path, READ, OPEN_EXISTING) else {
            self.failed(last_error());
            return Flow::Next;
        };
        let text = String::from_utf8_lossy(&read_all(h)).into_owned();
        close(h);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut args = args;
        args[0] = path.into();
        let script = Script { lines: text.lines().map(String::from).collect() };
        self.level = 0;
        self.run(&script, 0, args)
    }

    fn label(script: &Script, name: &str, from: usize) -> Option<usize> {
        let n = script.lines.len();
        (0..n).map(|i| (from + i) % n).find(|&i| {
            let line = script.lines[i].trim_start().strip_prefix(':');
            line.is_some_and(|l| cmd::words(l).first().is_some_and(|w| w.eq_ignore_ascii_case(name)))
        })
    }

    fn run(&mut self, script: &Script, mut at: usize, args: Vec<String>) -> Flow {
        if self.calls >= MAX_CALLS {
            complain!("Chamadas demais, umas dentro das outras.");
            self.done(false);
            return Flow::Next;
        }
        self.calls += 1;
        let before = self.args.replace(args);
        let (saved, loops) = (self.saved.len(), core::mem::take(&mut self.loops));
        let mut end = Flow::Next;
        while at < script.lines.len() {
            let line = script.lines[at].trim();
            at += 1;
            if line.is_empty() || line.starts_with(':') {
                continue;
            }
            if self.echo && !line.starts_with('@') {
                say!("\r\n{}>{line}", current());
            }
            let mut text = self.early(line);
            let mut node = cmd::parse(&text);
            while node == Err(Error::Incomplete) && at < script.lines.len() {
                text.push('\n');
                let more = self.early(&script.lines[at]);
                text.push_str(&more);
                at += 1;
                node = cmd::parse(&text);
            }
            let Ok(node) = node else {
                complain!("A sintaxe do comando está incorreta: {}", line);
                self.level = 255;
                self.result = 255;
                break;
            };
            match self.node_in(script, at, &node) {
                Flow::Next => {}
                Flow::Goto(name) => match Self::label(script, &name, at) {
                    Some(i) => at = i + 1,
                    None => {
                        complain!("O sistema não pode encontrar o rótulo especificado: {name}");
                        self.done(false);
                        break;
                    }
                },
                Flow::Return => break,
                Flow::Quit => {
                    end = Flow::Quit;
                    break;
                }
            }
        }
        while self.saved.len() > saved {
            self.restore();
        }
        self.result = self.level;
        self.args = before;
        self.loops = loops;
        self.calls -= 1;
        end
    }
    /// `call :rótulo` precisa do roteiro atual, que só existe aqui.
    fn node_in(&mut self, script: &Script, at: usize, node: &Node) -> Flow {
        // SAFETY: a referência só é usada durante esta chamada, e o anterior é reposto.
        let before = unsafe { CURRENT.get().replace((script, at)) };
        let flow = self.execute(node);
        // SAFETY: idem.
        unsafe { *CURRENT.get() = before };
        flow
    }

    fn save(&mut self) {
        self.saved.push(Saved { variables: all_environment(), folder: current(), delayed: self.delayed });
    }
    fn restore(&mut self) {
        let Some(s) = self.saved.pop() else { return };
        let old: BTreeMap<_, _> = s.variables.into_iter().collect();
        for (name, _) in all_environment() {
            if !old.contains_key(&name) {
                set_environment(&name, None);
            }
        }
        old.iter().for_each(|(n, v)| _ = set_environment(n, Some(v)));
        let folder = z(&s.folder);
        // SAFETY: texto terminado em zero.
        unsafe { SetCurrentDirectoryW(folder.as_ptr()) };
        self.delayed = s.delayed;
    }

    // ---- comandos internos ----

    fn command(&mut self, text: &str) -> Flow {
        if text.is_empty() {
            return Flow::Next;
        }
        let Some((name, rest)) = internal(text) else { return self.program(text, false) };
        let arg = rest.trim();
        match name {
            "echo" => self.say(rest),
            "cd" | "chdir" => self.change(arg),
            "set" => self.set(arg),
            "exit" => {
                let (flags, names) = options(arg);
                let code = names.first().and_then(|n| n.parse().ok());
                self.level = code.unwrap_or(self.level);
                self.result = self.level;
                return if flags.iter().any(|f| f == "b") { Flow::Return } else { Flow::Quit };
            }
            "goto" => {
                let name = arg.trim_start_matches(':');
                let name = name.split([' ', '\t', ':', '+']).next().unwrap_or("");
                let end = arg.starts_with(':') && name.eq_ignore_ascii_case("eof");
                return if end { Flow::Return } else { Flow::Goto(name.into()) };
            }
            "call" => return self.call(arg),
            "shift" => {
                if let Some(a) = &mut self.args
                    && a.len() > 1
                {
                    a.remove(1);
                }
            }
            "setlocal" => {
                self.save();
                let lower = arg.to_ascii_lowercase();
                if lower.contains("enabledelayedexpansion") {
                    self.delayed = true;
                } else if lower.contains("disabledelayedexpansion") {
                    self.delayed = false;
                }
            }
            "endlocal" => self.restore(),
            "start" => self.launch(arg),
            "copy" => self.copy(arg),
            "move" => self.shift_files(arg, true),
            "ren" | "rename" => self.shift_files(arg, false),
            "del" | "erase" => self.delete(arg),
            "md" | "mkdir" => {
                let ok = options(arg).1.iter().all(|p| self.make(p));
                self.done(ok);
            }
            "rd" | "rmdir" => self.remove(arg),
            "type" => self.show(arg),
            "dir" => self.list(arg),
            "pushd" => {
                self.folders.push(current());
                self.change(&format!("/d {arg}"));
                if self.result != 0 {
                    self.folders.pop();
                }
            }
            "popd" => match self.folders.pop() {
                Some(f) => self.change(&format!("/d {f}")),
                None => self.done(false),
            },
            "cls" => _ = write_all(stream(1), b"\x1b[2J\x1b[H"),
            "ver" => _ = say!("\r\nFusao [compatível com Windows 10.0.19045]"),
            "pause" => {
                write_all(stream(1), "Pressione Enter para continuar. . . ".as_bytes());
                self.line();
            }
            "path" if arg.is_empty() => _ = say!("PATH={}", environment("PATH").unwrap_or_default()),
            "path" => _ = set_environment("PATH", Some(arg.trim_start_matches([';', '=']))),
            "date" | "time" => _ = say!("{}", self.variable(name).unwrap_or_default()),
            "vol" => _ = say!(" O volume na unidade C é Fusao dados"),
            "mklink" => {
                complain!("O disco do Fusao não guarda ligações entre arquivos.");
                self.done(false);
            }
            // Sem efeito aqui: janela, cores e verificação de disco.
            _ => {}
        }
        if !matches!(name, "exit" | "cd" | "chdir" | "set" | "start" | "copy" | "move" | "ren" | "rename" | "del")
            && !matches!(name, "erase" | "md" | "mkdir" | "rd" | "rmdir" | "type" | "dir" | "pushd" | "popd" | "mklink")
        {
            self.result = 0;
        }
        Flow::Next
    }

    fn say(&mut self, rest: &str) {
        let arg = rest.trim();
        match arg.to_ascii_lowercase().as_str() {
            "on" | "off" => self.echo = arg.eq_ignore_ascii_case("on"),
            "" if rest.is_empty() || rest.starts_with(' ') => {
                say!("ECHO está {}.", if self.echo { "ativado" } else { "desativado" });
            }
            // Só o primeiro separador some: `echo.` mostra uma linha vazia.
            _ => _ = say!("{}", rest.chars().skip(1).collect::<String>()),
        }
    }

    fn change(&mut self, arg: &str) {
        let arg = arg.strip_prefix("/d").or(arg.strip_prefix("/D")).unwrap_or(arg).trim();
        if arg.is_empty() {
            say!("{}", current());
            return self.done(true);
        }
        let to = z(&plain(arg));
        // SAFETY: texto terminado em zero.
        if unsafe { SetCurrentDirectoryW(to.as_ptr()) } != 0 {
            self.done(true);
        } else {
            self.failed(3);
        }
    }

    fn set(&mut self, arg: &str) {
        let flag = arg.get(..2).unwrap_or("").to_ascii_lowercase();
        if flag == "/a" {
            let text = plain(&arg[2..]);
            match cmd::calculate(&text, &mut Environment) {
                Some(v) => {
                    // Fora de um roteiro, a conta também aparece.
                    if self.args.is_none() {
                        write_all(stream(1), v.to_string().as_bytes());
                    }
                    return self.done(true);
                }
                None => {
                    complain!("Conta inválida: {text}");
                    return self.done(false);
                }
            }
        }
        let ask = flag == "/p";
        let arg = if ask { arg[2..].trim_start() } else { arg };
        // `set "NOME=valor"`: vale até a última aspa.
        let arg = match arg.strip_prefix('"') {
            Some(a) => &a[..a.rfind('"').unwrap_or(a.len())],
            None => arg,
        };
        let Some((name, value)) = arg.split_once('=') else {
            let start = arg.to_uppercase();
            let mut any = false;
            for (n, v) in all_environment().into_iter().filter(|(n, _)| n.to_uppercase().starts_with(&start)) {
                say!("{n}={v}");
                any = true;
            }
            if !any {
                complain!("A variável de ambiente {arg} não foi definida");
            }
            return self.done(any);
        };
        if ask {
            write_all(stream(1), plain(value).as_bytes());
            let line = self.line();
            if let Some(l) = line.as_deref().filter(|l| !l.is_empty()) {
                set_environment(name, Some(l));
            }
            return self.done(line.is_some());
        }
        let ok = set_environment(name, Some(value).filter(|v| !v.is_empty())) || value.is_empty();
        self.done(ok);
    }

    /// Uma linha da entrada, lida byte a byte para não tirar nada dos próximos programas.
    fn line(&mut self) -> Option<String> {
        let (mut out, mut b) = (Vec::new(), [0]);
        loop {
            if read_some(stream(0), &mut b) == 0 {
                return (!out.is_empty()).then(|| String::from_utf8_lossy(&out).into_owned());
            }
            match b[0] {
                b'\n' => return Some(String::from_utf8_lossy(&out).into_owned()),
                b'\r' => {}
                c => out.push(c),
            }
        }
    }

    fn call(&mut self, arg: &str) -> Flow {
        // `call` troca as variáveis mais uma vez.
        let arg = self.early(arg);
        if let Some(label) = arg.strip_prefix(':') {
            let (name, rest) = first_word(label);
            // SAFETY: `node_in` mantém o roteiro vivo durante a execução.
            let Some((script, at)) = (unsafe { CURRENT.get().map(|(s, at)| (&*s, at)) }) else {
                complain!("Rótulos só podem ser chamados dentro de um roteiro.");
                self.done(false);
                return Flow::Next;
            };
            if name.eq_ignore_ascii_case("eof") {
                return Flow::Next;
            }
            let Some(i) = Self::label(script, &name, at) else {
                complain!("O sistema não pode encontrar o rótulo especificado: {name}");
                self.done(false);
                return Flow::Next;
            };
            let own = self.args.as_ref().map_or(String::new(), |a| a[0].clone());
            let args = core::iter::once(own).chain(cmd::words(rest)).collect();
            return self.run(script, i + 1, args);
        }
        if internal(&arg).is_some() { self.command(&arg) } else { self.program(&arg, true) }
    }

    fn launch(&mut self, arg: &str) {
        let (mut rest, mut waits, mut folder, mut first) = (arg, false, None, true);
        loop {
            rest = rest.trim_start();
            // Um primeiro texto entre aspas é o título da janela.
            if first && rest.starts_with('"') {
                rest = first_word(rest).1;
                first = false;
                continue;
            }
            let Some(option) = rest.strip_prefix('/') else { break };
            first = false;
            let (name, after) = first_word(option);
            rest = after;
            match name.to_ascii_lowercase().as_str() {
                "wait" => waits = true,
                "d" => {
                    let (f, after) = first_word(rest.trim_start());
                    (folder, rest) = (Some(f), after);
                }
                _ => {}
            }
        }
        let child = match locate(&first_word(rest).0).filter(|p| !is_script(p)) {
            Some(p) => self.start(&p, rest, folder.as_deref()),
            None => self.side(rest),
        };
        self.result = match child {
            Some(c) if waits => wait(c),
            Some(c) => {
                close(c);
                0
            }
            None => 1,
        };
        if waits || self.result != 0 {
            self.level = self.result;
        }
    }

    /// Nomes que um padrão alcança, ou o próprio nome.
    fn matching(pattern: &str) -> Vec<String> {
        if !has_pattern(pattern) {
            return vec![pattern.into()];
        }
        let files = find(pattern).into_iter().filter(|f| !f.folder);
        files.map(|f| format!("{}{}", prefix(pattern), f.name)).collect()
    }

    fn copy(&mut self, arg: &str) {
        // `a + b` e `a+b` juntam arquivos.
        let spaced = arg.replace('+', " + ");
        let (_, names) = options(&spaced);
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut join = false;
        for n in names {
            match (n.as_str(), join) {
                ("+", _) => join = true,
                (_, true) => {
                    if let Some(g) = groups.last_mut() {
                        g.push(n);
                    }
                    join = false;
                }
                _ => groups.push(vec![n]),
            }
        }
        if groups.is_empty() || groups.len() > 2 {
            complain!("A sintaxe do comando está incorreta.");
            return self.done(false);
        }
        let to = if groups.len() == 2 { groups[1][0].clone() } else { ".".into() };
        let mut sources = groups.swap_remove(0);
        let joined = sources.len() > 1;
        sources = sources
            .iter()
            .flat_map(|s| Self::matching(&if is_folder(s) { format!("{s}\\*") } else { s.clone() }))
            .collect();
        let target = |s: &str| {
            if is_folder(&to) { format!("{to}\\{}", &s[prefix(s).len()..]) } else { to.clone() }
        };
        let mut count = 0;
        let mut out = None;
        for s in &sources {
            let empty = s.eq_ignore_ascii_case("nul");
            let ok = if joined || empty || !is_folder(&to) && sources.len() > 1 {
                if out.is_none() {
                    out = open(&target(&sources[0]), WRITE, CREATE_ALWAYS);
                }
                match (open(s, READ, OPEN_EXISTING), out) {
                    (Some(h), Some(out)) => {
                        let ok = write_all(out, &read_all(h));
                        close(h);
                        ok
                    }
                    _ => false,
                }
            } else {
                let [from, to] = [z(s), z(&target(s))];
                // SAFETY: textos terminados em zero.
                unsafe { CopyFileW(from.as_ptr(), to.as_ptr(), 0) != 0 }
            };
            if !ok {
                self.failed(last_error());
                break;
            }
            count += 1;
        }
        out.into_iter().for_each(close);
        let ok = count == sources.len() && count > 0;
        if sources.is_empty() {
            self.failed(2);
        }
        say!("        {} arquivo(s) copiado(s).", if joined { count.min(1) } else { count });
        self.done(ok);
    }

    fn shift_files(&mut self, arg: &str, across: bool) {
        let (_, names) = options(arg);
        let [from, to] = &names[..] else {
            complain!("A sintaxe do comando está incorreta.");
            return self.done(false);
        };
        let all = Self::matching(from);
        for s in &all {
            let name = &s[prefix(s).len()..];
            let to = match across {
                true if is_folder(to) => format!("{to}\\{name}"),
                true => to.clone(),
                false => format!("{}{to}", prefix(s)),
            };
            let [a, b] = [z(s), z(&to)];
            // SAFETY: textos terminados em zero; `move` substitui, `ren` não.
            if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 2 | u32::from(across)) } == 0 {
                return self.failed(last_error());
            }
        }
        if all.is_empty() {
            return self.failed(2);
        }
        if across {
            say!("        {} arquivo(s) movido(s).", all.len());
        }
        self.done(true);
    }

    fn delete(&mut self, arg: &str) {
        let (flags, names) = options(arg);
        let deep = flags.iter().any(|f| f == "s");
        if names.is_empty() {
            complain!("A sintaxe do comando está incorreta.");
            return self.done(false);
        }
        let mut ok = true;
        for n in names {
            let mut pending = vec![if is_folder(&n) { format!("{n}\\*") } else { n.clone() }];
            let mut any = false;
            while let Some(p) = pending.pop() {
                for f in Self::matching(&p).into_iter().filter(|f| attributes(f).is_some()) {
                    any = true;
                    let w = z(&f);
                    // SAFETY: texto terminado em zero.
                    if unsafe { DeleteFileW(w.as_ptr()) } == 0 {
                        complain!("{f}\r\n{}", explain(last_error()));
                        ok = false;
                    }
                }
                if deep {
                    let (folder, last) = p.split_at(prefix(&p).len());
                    let inner = find(&format!("{folder}*")).into_iter().filter(|f| f.folder);
                    pending.extend(inner.map(|f| format!("{folder}{}\\{last}", f.name)));
                }
            }
            if !any {
                complain!("Não foi possível encontrar {}", full(&n));
            }
        }
        // Como no Windows, não achar o arquivo não é uma falha.
        self.result = i32::from(!ok);
    }

    /// Cria uma pasta e as que faltarem até ela.
    fn make(&mut self, path: &str) -> bool {
        let path = full(path);
        let path = path.trim_end_matches('\\');
        if attributes(path).is_some() {
            complain!("Já existe uma pasta ou arquivo {path}.");
            return false;
        }
        for (i, _) in path.match_indices('\\').chain([(path.len(), "")]).skip(1) {
            let part = &path[..i];
            let p = z(part);
            // SAFETY: texto terminado em zero.
            if !is_folder(part) && unsafe { CreateDirectoryW(p.as_ptr(), 0) } == 0 {
                complain!("{}", explain(last_error()));
                return false;
            }
        }
        true
    }

    fn remove(&mut self, arg: &str) {
        let (flags, names) = options(arg);
        let deep = flags.iter().any(|f| f == "s");
        for n in names {
            if !is_folder(&n) {
                return self.failed(if attributes(&n).is_some() { 267 } else { 2 });
            }
            // Cada pasta entra na lista antes das que estão dentro dela.
            let mut folders = vec![n];
            let mut i = 0;
            while deep && i < folders.len() {
                for f in find(&format!("{}\\*", folders[i])) {
                    let p = format!("{}\\{}", folders[i], f.name);
                    if f.folder {
                        folders.push(p);
                        continue;
                    }
                    let w = z(&p);
                    // SAFETY: idem.
                    if unsafe { DeleteFileW(w.as_ptr()) } == 0 {
                        return self.failed(last_error());
                    }
                }
                i += 1;
            }
            for f in folders.iter().rev() {
                let w = z(f);
                // SAFETY: idem.
                if unsafe { RemoveDirectoryW(w.as_ptr()) } == 0 {
                    return self.failed(last_error());
                }
            }
        }
        self.done(true);
    }

    fn show(&mut self, arg: &str) {
        for name in options(arg).1.iter().flat_map(|n| Self::matching(n)) {
            let Some(h) = open(&name, READ, OPEN_EXISTING) else { return self.failed(last_error()) };
            let mut buf = vec![0; 32 * 1024];
            loop {
                let n = read_some(h, &mut buf);
                if n == 0 || !write_all(stream(1), &buf[..n]) {
                    break;
                }
            }
            close(h);
        }
        self.done(true);
    }

    fn list(&mut self, arg: &str) {
        let (flags, names) = options(arg);
        let has = |x: &str| flags.iter().any(|f| f.starts_with(x));
        let (bare, deep) = (has("b"), has("s"));
        let only = flags.iter().find_map(|f| match f.strip_prefix('a')?.trim_start_matches(':') {
            "d" => Some(true),
            "-d" => Some(false),
            _ => None,
        });
        let pattern = names.first().cloned().unwrap_or_else(|| ".".into());
        let pattern = if is_folder(&pattern) { format!("{}\\*", pattern.trim_end_matches('\\')) } else { pattern };
        let mut pending = vec![pattern];
        let (mut any, mut out) = (false, String::new());
        while let Some(p) = pending.pop() {
            let cut = prefix(&p).len();
            let folder = full(if cut == 0 { "." } else { &p[..cut] });
            let folder = folder.trim_end_matches('\\');
            let items: Vec<_> = find(&p).into_iter().filter(|f| only.is_none_or(|o| o == f.folder)).collect();
            if !items.is_empty() {
                any = true;
                if !bare {
                    out.push_str(&format!("\r\n Pasta de {folder}\r\n\r\n"));
                }
                let (mut files, mut bytes) = (0, 0);
                for f in &items {
                    if bare {
                        let head = if deep { format!("{folder}\\") } else { String::new() };
                        out.push_str(&format!("{head}{}\r\n", f.name));
                        continue;
                    }
                    let size = if f.folder { format!("{:<14}", "<DIR>") } else { format!("{:>14}", f.size) };
                    let t = f.time;
                    let date = format!("{:02}/{:02}/{}  {:02}:{:02}", t[3], t[1], t[0], t[4], t[5]);
                    out.push_str(&format!("{date}    {size} {}\r\n", f.name));
                    files += u32::from(!f.folder);
                    bytes += f.size;
                }
                if !bare {
                    out.push_str(&format!("{files:>16} arquivo(s) {bytes:>14} bytes\r\n"));
                }
            }
            if deep {
                let (head, last) = p.split_at(cut);
                let inner = find(&format!("{head}*")).into_iter().filter(|f| f.folder).rev();
                pending.extend(inner.map(|f| format!("{head}{}\\{last}", f.name)));
            }
        }
        write_all(stream(1), out.as_bytes());
        if any { self.done(true) } else { self.failed(2) }
    }

    /// Uma linha digitada, ou a de `cmd /c`.
    fn one(&mut self, line: &str) -> Flow {
        let text = self.early(line);
        match cmd::parse(&text) {
            Ok(n) => self.execute(&n),
            Err(_) => {
                complain!("A sintaxe do comando está incorreta.");
                (self.level, self.result) = (1, 1);
                Flow::Next
            }
        }
    }

    fn interactive(&mut self) {
        loop {
            write_all(stream(1), format!("\r\n{}>", current()).as_bytes());
            let Some(line) = self.line() else { return };
            if self.one(line.trim()) == Flow::Quit {
                return;
            }
        }
    }
}

/// Roteiro em execução e a linha depois da atual, para `call :rótulo`.
static CURRENT: apoio::Global<Option<(*const Script, usize)>> = apoio::Global::new(None);

/// Tira as aspas de fora de `/c "…"`, como descreve `help cmd`.
fn unquoted(text: &str, always: bool) -> String {
    let Some(inner) = text.strip_prefix('"') else { return text.into() };
    if !always
        && text.matches('"').count() == 2
        && let Some(name) = inner.strip_suffix('"')
        && !name.contains(['&', '<', '>', '(', ')', '@', '^', '|'])
        && name.contains(' ')
        && locate(name).is_some()
    {
        return text.into();
    }
    // Só a primeira e a última: as do meio continuam, e o que vier depois da última também.
    match inner.rfind('"') {
        Some(i) => format!("{}{}", &inner[..i], &inner[i + 1..]),
        None => inner.into(),
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let mut shell = Shell { echo: true, ..Shell::default() };
    let line = String::from_utf16_lossy(arguments());
    let (mut rest, mut always, mut command, mut quits) = (line.trim_start(), false, None, false);
    while let Some(option) = rest.strip_prefix('/') {
        let letter = option.chars().next().unwrap_or(' ').to_ascii_lowercase();
        let after = &option[option.chars().next().map_or(0, char::len_utf8)..];
        if matches!(letter, 'c' | 'k' | 'r') {
            quits = letter != 'k';
            command = Some(after.trim_start());
            break;
        }
        let (value, after) = after.split_at(after.find([' ', '\t', '/']).unwrap_or(after.len()));
        match letter {
            's' => always = true,
            'q' => shell.echo = false,
            'v' => shell.delayed = !value.eq_ignore_ascii_case(":off"),
            _ => {}
        }
        rest = after.trim_start();
    }
    if let Some(text) = command {
        let flow = shell.one(&unquoted(text, always));
        if quits || flow == Flow::Quit {
            // Um programa que não existe é um erro comum para quem chamou `cmd /c`.
            return if shell.result == NOT_FOUND { 1 } else { shell.result as u32 };
        }
    }
    if command.is_none() {
        say!("Fusao [compatível com Windows 10.0.19045]");
    }
    shell.interactive();
    shell.result as u32
}
