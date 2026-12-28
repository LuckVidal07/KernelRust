//! Funções do C que iniciam outros programas.

use crate::io::{File, failed, flush_all, half_pipe, text_default, variadic};
use crate::*;
use alloc::string::String;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::ptr::null;

const WAIT: i32 = 0;
const OVERLAY: i32 = 2;
const DETACH: i32 = 4;
const FOREVER: u32 = u32::MAX;

fn z(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn variable(name: &str) -> Option<Vec<u16>> {
    let mut b = alloc::vec![0u16; 32768];
    // SAFETY: texto terminado em zero e área com o tamanho informado.
    let n = unsafe { k32::GetEnvironmentVariableW(z(name).as_ptr(), b.as_mut_ptr(), b.len() as u32) } as usize;
    b.truncate(n);
    (n > 0 && n < 32768).then_some(b)
}

/// Cria um processo. Sem `streams`, ele recebe a entrada e as saídas de agora.
fn create(
    program: &[u16],
    line: &[u16],
    variables: Option<&[u16]>,
    flags: u32,
    streams: Option<[u64; 3]>,
) -> Option<u64> {
    const UNICODE: u32 = 0x400;
    const USE_STREAMS: u64 = 0x100;
    let (mut startup, mut out) = ([0u64; 13], [0; 3]);
    startup[0] = 104;
    if let Some(s) = streams {
        startup[7] = USE_STREAMS << 32;
        startup[10..].copy_from_slice(&s);
    }
    let variables = variables.map_or(null(), |v| v.as_ptr());
    let (program, line) = ([program, &[0]].concat(), [line, &[0]].concat());
    // SAFETY: textos terminados em zero e estruturas locais.
    unsafe {
        let (p, l) = (program.as_ptr(), line.as_ptr());
        if k32::CreateProcessW(p, l, 0, 0, 1, flags | UNICODE, variables, null(), &startup, &mut out) == 0 {
            failed();
            return None;
        }
        k32::CloseHandle(out[1]);
    }
    Some(out[0])
}
fn wait(process: u64) -> i32 {
    let mut code = u32::MAX;
    // SAFETY: handle de um processo, que quem chama não usa mais.
    unsafe {
        k32::WaitForSingleObject(process, FOREVER);
        k32::GetExitCodeProcess(process, &mut code);
        k32::CloseHandle(process);
    }
    code as i32
}

/// O arquivo de um programa: o próprio nome, ou com uma das extensões de costume, na pasta
/// atual e, se `search`, nas de PATH.
fn locate(name: &[u16], search: bool) -> Option<Vec<u16>> {
    let slash = |c: &u16| matches!(*c, 0x5c | 0x2f | 0x3a);
    let simple = !name.iter().any(slash);
    let dot = name[name.iter().rposition(slash).unwrap_or(0)..].contains(&0x2e);
    let endings: &[&str] = if dot { &[""] } else { &[".com", ".exe", ".bat", ".cmd", ""] };
    let path = if search && simple { variable("PATH").unwrap_or_default() } else { Vec::new() };
    let folders = core::iter::once(&[][..]).chain(path.split(|&c| c == 0x3b).filter(|f| !f.is_empty()));
    for folder in folders {
        for e in endings {
            let bar: &[u16] = if folder.is_empty() { &[] } else { &[0x5c] };
            let mut p = [folder, bar, name].concat();
            p.extend(e.encode_utf16());
            // SAFETY: texto terminado em zero.
            let attributes = unsafe { k32::GetFileAttributesW([&p[..], &[0]].concat().as_ptr()) };
            if attributes != u32::MAX && attributes & 0x10 == 0 {
                return Some(p);
            }
        }
    }
    set_errno(ENOENT);
    None
}

fn start(mode: i32, name: &[u16], args: &[Vec<u16>], variables: Option<Vec<Vec<u16>>>, search: bool) -> i64 {
    if !(0..=DETACH).contains(&mode) || args.is_empty() {
        set_errno(EINVAL);
        return -1;
    }
    let Some(program) = locate(name, search) else { return -1 };
    // O C junta os argumentos sem aspas: quem chama é que as põe.
    let line = args.join(&[32][..]);
    let block = variables.map(|v| {
        let mut b: Vec<u16> = v.into_iter().flat_map(|e| e.into_iter().chain([0])).collect();
        b.push(0);
        b
    });
    let Some(process) = create(&program, &line, block.as_deref(), 0, None) else { return -1 };
    match mode {
        WAIT => wait(process).into(),
        OVERLAY => {
            // Não há como trocar o programa de um processo: este termina logo depois.
            flush_all();
            // SAFETY: não retorna.
            unsafe { k32::ExitProcess(0) }
        }
        DETACH => {
            // SAFETY: handle criado acima.
            unsafe { k32::CloseHandle(process) };
            0
        }
        _ => process as i64,
    }
}

trait Text: Copy {
    /// UTF-16 de um texto terminado em zero.
    unsafe fn wide(p: *const Self) -> Vec<u16>;
}
impl Text for u8 {
    unsafe fn wide(p: *const u8) -> Vec<u16> {
        // SAFETY: contrato de quem chama.
        String::from_utf8_lossy(unsafe { cstr(p) }).encode_utf16().collect()
    }
}
impl Text for u16 {
    unsafe fn wide(p: *const u16) -> Vec<u16> {
        // SAFETY: idem.
        unsafe { wstr(p) }.to_vec()
    }
}
/// Lista de textos terminada por um ponteiro nulo.
unsafe fn list<T: Text>(mut p: *const *const T) -> Option<Vec<Vec<u16>>> {
    if p.is_null() {
        return None;
    }
    let mut out = Vec::new();
    // SAFETY: contrato de quem chama.
    unsafe {
        while !p.read().is_null() {
            out.push(T::wide(p.read()));
            p = p.add(1);
        }
    }
    Some(out)
}
unsafe fn begin<T: Text>(mode: i32, name: *const T, args: *const *const T, env: *const *const T, search: bool) -> i64 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe { start(mode, &T::wide(name), &list(args).unwrap_or_default(), list(env), search) }
}
/// Nas funções com os argumentos soltos, a lista de variáveis vem depois do ponteiro nulo.
unsafe fn after<T>(mut args: *const *const T) -> *const *const T {
    // SAFETY: idem.
    unsafe {
        while !args.read().is_null() {
            args = args.add(1);
        }
        args.add(1).read().cast()
    }
}

macro_rules! starters {
    ($($t:ty: $spawn:ident $spawne:ident $spawnp:ident $spawnpe:ident $exec:ident $exece:ident $execp:ident $execpe:ident
        $le:ident $lpe:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $spawn(mode: i32, name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: contrato da função.
            unsafe { begin(mode, name, args, null(), false) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $spawne(mode: i32, name: *const $t, args: *const *const $t, env: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(mode, name, args, env, false) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $spawnp(mode: i32, name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(mode, name, args, null(), true) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $spawnpe(mode: i32, name: *const $t, args: *const *const $t, env: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(mode, name, args, env, true) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $exec(name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(OVERLAY, name, args, null(), false) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $exece(name: *const $t, args: *const *const $t, env: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(OVERLAY, name, args, env, false) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $execp(name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(OVERLAY, name, args, null(), true) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $execpe(name: *const $t, args: *const *const $t, env: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(OVERLAY, name, args, env, true) }
        }
        unsafe extern "C" fn $le(mode: i32, name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(mode, name, args, after(args), false) }
        }
        unsafe extern "C" fn $lpe(mode: i32, name: *const $t, args: *const *const $t) -> i64 {
            // SAFETY: idem.
            unsafe { begin(mode, name, args, after(args), true) }
        }
    )*};
}
starters! {
    u8: _spawnv _spawnve _spawnvp _spawnvpe _execv _execve _execvp _execvpe narrow_le narrow_lpe;
    u16: _wspawnv _wspawnve _wspawnvp _wspawnvpe _wexecv _wexecve _wexecvp _wexecvpe wide_le wide_lpe;
}
// Com os argumentos soltos, a lista deles é a própria pilha.
variadic! {
    _spawnl(2) => _spawnv;
    _spawnlp(2) => _spawnvp;
    _spawnle(2) => narrow_le;
    _spawnlpe(2) => narrow_lpe;
    _execl(1) => _execv;
    _execlp(1) => _execvp;
    _wspawnl(2) => _wspawnv;
    _wspawnlp(2) => _wspawnvp;
    _wspawnle(2) => wide_le;
    _wspawnlpe(2) => wide_lpe;
    _wexecl(1) => _wexecv;
    _wexeclp(1) => _wexecvp;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _cwait(status: *mut i32, process: i64, _action: i32) -> i64 {
    if process == 0 || process == -1 {
        set_errno(10); // ECHILD
        return -1;
    }
    let code = wait(process as u64);
    if !status.is_null() {
        // SAFETY: contrato da função.
        unsafe { status.write(code) };
    }
    process
}

/// Roda uma linha no interpretador de comandos.
fn shell(line: &[u16], streams: Option<[u64; 3]>) -> Option<u64> {
    let program = variable("ComSpec").or_else(|| locate(&"cmd.exe".encode_utf16().collect::<Vec<_>>(), true))?;
    let head: Vec<u16> = " /c ".encode_utf16().collect();
    create(&program, &[&program[..], &head, line].concat(), None, 0, streams)
}
fn run(line: Option<Vec<u16>>) -> i32 {
    // `system(NULL)` pergunta se há um interpretador.
    let Some(line) = line else { return 1 };
    flush_all();
    shell(&line, None).map_or(-1, wait)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn system(line: *const u8) -> i32 {
    // SAFETY: contrato da função.
    run((!line.is_null()).then(|| unsafe { u8::wide(line) }))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wsystem(line: *const u16) -> i32 {
    // SAFETY: idem.
    run((!line.is_null()).then(|| unsafe { u16::wide(line) }))
}

/// Fluxos de `_popen` e os processos deles.
static OPEN: Global<Vec<(usize, u64)>> = Global::new(Vec::new());
static OPEN_LOCK: Section = Section::new();

fn piped(line: &[u16], mode: &[u16]) -> *mut File {
    let has = |c: u8| mode.contains(&c.into());
    let reads = has(b'r');
    if reads == has(b'w') {
        set_errno(EINVAL);
        return null_mut();
    }
    let text = has(b't') || text_default() && !has(b'b');
    let Some((file, theirs)) = half_pipe(reads, text) else { return null_mut() };
    flush_all();
    let mut inherited = 0;
    // SAFETY: chamadas simples; a cópia da ponta é a única que pode ser herdada, e fecha logo.
    let process = unsafe {
        let mut streams = [-10i32, -11, -12].map(|w| k32::GetStdHandle(w as u32));
        k32::DuplicateHandle(u64::MAX, theirs, u64::MAX, &mut inherited, 0, 1, 2);
        streams[usize::from(reads)] = inherited;
        let process = shell(line, Some(streams));
        k32::CloseHandle(inherited);
        k32::CloseHandle(theirs);
        process
    };
    let Some(process) = process else {
        // SAFETY: fluxo criado acima.
        io::fclose(file);
        return null_mut();
    };
    let _guard = OPEN_LOCK.lock();
    // SAFETY: trava presa.
    unsafe { OPEN.get().push((file.addr(), process)) };
    file
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _popen(line: *const u8, mode: *const u8) -> *mut File {
    // SAFETY: contrato da função.
    unsafe { piped(&u8::wide(line), &u8::wide(mode)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wpopen(line: *const u16, mode: *const u16) -> *mut File {
    // SAFETY: idem.
    unsafe { piped(&u16::wide(line), &u16::wide(mode)) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _pclose(file: *mut File) -> i32 {
    let found = {
        let _guard = OPEN_LOCK.lock();
        // SAFETY: trava presa.
        let open = unsafe { OPEN.get() };
        open.iter().position(|o| o.0 == file.addr()).map(|i| open.swap_remove(i).1)
    };
    let Some(process) = found else {
        set_errno(EINVAL);
        return -1;
    };
    io::fclose(file);
    wait(process)
}
