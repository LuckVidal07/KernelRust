//! Variáveis de ambiente e argumentos, em UTF-8 e em UTF-16.

use crate::*;
use alloc::string::String;
use alloc::vec::Vec;
use apoio::{args, cstr, wstr};
use core::ffi::c_void;

static LOCK: Section = Section::new();

/// Uma lista de textos terminada por nulo. O programa pode guardar os ponteiros, então
/// textos e listas trocados não são liberados.
struct Table<T> {
    list: *mut *mut T,
    count: usize,
}
impl<T: Copy + Default> Table<T> {
    const EMPTY: Self = Self { list: null_mut(), count: 0 };

    fn new(texts: &[Vec<T>]) -> Option<Self> {
        let list = calloc(texts.len() + 1, 8).cast::<*mut T>();
        if list.is_null() {
            return None;
        }
        for (i, t) in texts.iter().enumerate() {
            // SAFETY: lista com um lugar para cada texto, e o último nulo.
            unsafe { list.add(i).write(keep(t)?) };
        }
        Some(Self { list, count: texts.len() })
    }
    /// Troca, acrescenta ou, com `None`, retira o item `at`.
    fn set(&mut self, at: Option<usize>, text: Option<&[T]>) -> Option<()> {
        // SAFETY: índices dentro da lista, que é seguida de um nulo.
        unsafe {
            match (at, text) {
                (Some(i), Some(t)) => self.list.add(i).write(keep(t)?),
                (Some(i), None) => {
                    self.list.add(i).copy_from(self.list.add(i + 1), self.count - i);
                    self.count -= 1;
                }
                (None, Some(t)) => {
                    let new = calloc(self.count + 2, 8).cast::<*mut T>();
                    if new.is_null() {
                        return None;
                    }
                    new.copy_from_nonoverlapping(self.list, self.count);
                    new.add(self.count).write(keep(t)?);
                    self.list = new;
                    self.count += 1;
                }
                (None, None) => {}
            }
        }
        Some(())
    }
}
/// Cópia permanente, com terminador.
fn keep<T: Copy + Default>(t: &[T]) -> Option<*mut T> {
    let p = malloc((t.len() + 1) * size_of::<T>()).cast::<T>();
    if p.is_null() {
        return None;
    }
    // SAFETY: bloco novo do tamanho certo.
    unsafe {
        p.copy_from_nonoverlapping(t.as_ptr(), t.len());
        p.add(t.len()).write(T::default());
    }
    Some(p)
}
fn narrow(t: &[u16]) -> Vec<u8> {
    String::from_utf16_lossy(t).into_bytes()
}

static NARROW: Global<Table<u8>> = Global::new(Table::EMPTY);
static WIDE: Global<Table<u16>> = Global::new(Table::EMPTY);

/// Monta as duas listas na primeira vez, com a trava presa.
fn load() -> bool {
    // SAFETY: trava presa; o bloco do ambiente termina com um texto vazio.
    unsafe {
        if !WIDE.get().list.is_null() {
            return true;
        }
        let block = k32::GetEnvironmentStringsW();
        if block.is_null() {
            return false;
        }
        let (mut texts, mut at) = (Vec::new(), block.cast_const());
        loop {
            let t = wstr(at);
            if t.is_empty() {
                break;
            }
            // `=C:=...` guarda a pasta atual de cada disco e não é do programa.
            if t[0] != u16::from(b'=') {
                texts.push(t.to_vec());
            }
            at = at.add(t.len() + 1);
        }
        k32::FreeEnvironmentStringsW(block);
        let bytes: Vec<Vec<u8>> = texts.iter().map(|t| narrow(t)).collect();
        let (Some(n), Some(w)) = (Table::new(&bytes), Table::new(&texts)) else { return false };
        *NARROW.get() = n;
        *WIDE.get() = w;
        publish();
        true
    }
}
/// Programas ligados à `msvcrt.dll` antiga leem as listas nestas variáveis.
#[unsafe(no_mangle)]
pub static mut _environ: *mut *mut u8 = null_mut();
#[unsafe(no_mangle)]
pub static mut _wenviron: *mut *mut u16 = null_mut();
#[unsafe(no_mangle)]
pub static mut __argc: i32 = 0;
#[unsafe(no_mangle)]
pub static mut __argv: *mut *mut u8 = null_mut();
#[unsafe(no_mangle)]
pub static mut __wargv: *mut *mut u16 = null_mut();

/// Atualiza `_environ` e `_wenviron`, com a trava presa.
fn publish() {
    // SAFETY: trava presa; o programa só lê.
    unsafe {
        _environ = NARROW.get().list;
        _wenviron = WIDE.get().list;
    }
}

/// Posição de uma variável; as duas listas têm a mesma ordem.
fn find(name: &[u16]) -> Option<usize> {
    let lower = |c: u16| u8::try_from(c).map_or(c, |c| c.to_ascii_lowercase().into());
    // SAFETY: trava presa e listas montadas por `load`.
    let t = unsafe { WIDE.get() };
    (0..t.count).find(|&i| {
        // SAFETY: idem.
        let entry = unsafe { wstr(t.list.add(i).read()) };
        entry.len() > name.len()
            && entry[name.len()] == u16::from(b'=')
            && entry.iter().zip(name).all(|(&a, &b)| lower(a) == lower(b))
    })
}
/// Um valor vazio apaga a variável, como no Windows.
fn set(name: &[u16], value: &[u16]) -> i32 {
    if name.is_empty() || name.contains(&b'='.into()) {
        return EINVAL;
    }
    let _guard = LOCK.lock();
    if !load() {
        return ENOMEM;
    }
    let terminated = |t: &[u16]| t.iter().copied().chain([0]).collect::<Vec<u16>>();
    let entry: Vec<u16> = name.iter().copied().chain([b'='.into()]).chain(value.iter().copied()).collect();
    let (at, entry) = (find(name), (!value.is_empty()).then_some(entry));
    let (name, value) = (terminated(name), terminated(value));
    // SAFETY: textos terminados em zero; trava presa.
    unsafe {
        let value = if entry.is_some() { value.as_ptr() } else { core::ptr::null() };
        k32::SetEnvironmentVariableW(name.as_ptr(), value);
        let bytes = entry.as_deref().map(narrow);
        let done = NARROW.get().set(at, bytes.as_deref()).and_then(|()| WIDE.get().set(at, entry.as_deref()));
        publish();
        if done.is_none() { ENOMEM } else { 0 }
    }
}

macro_rules! variables {
    ($($get:ident, $get_safe:ident, $duplicate:ident, $put:ident, $put_safe:ident, $prepare:ident, $initial:ident, $pointer:ident = $table:ident: $t:ty, $text:ident, $units:expr;)*) => {$(
        /// Valor de uma variável, ou nulo.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $get(name: *const $t) -> *mut $t {
            let _guard = LOCK.lock();
            // SAFETY: contrato da função.
            unsafe {
                let name = $text(name);
                if !load() {
                    return null_mut();
                }
                find(&$units(name)).map_or(null_mut(), |i| $table.get().list.add(i).read().add(name.len() + 1))
            }
        }
        /// `need` recebe o espaço necessário, ou zero se a variável não existir.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $get_safe(need: *mut usize, out: *mut $t, cap: usize, name: *const $t) -> i32 {
            let _guard = LOCK.lock();
            // SAFETY: idem.
            unsafe {
                if cap > 0 && !out.is_null() {
                    out.write(0);
                }
                let v = $get(name);
                if v.is_null() {
                    need.write(0);
                    return 0;
                }
                let n = $text(v).len() + 1;
                need.write(n);
                if cap == 0 {
                    return 0;
                }
                if n > cap || out.is_null() {
                    return 34; // ERANGE
                }
                out.copy_from_nonoverlapping(v, n);
            }
            0
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $duplicate(out: *mut *mut $t, len: *mut usize, name: *const $t) -> i32 {
            let _guard = LOCK.lock();
            // SAFETY: idem.
            unsafe {
                let v = $get(name);
                let text = $text(v);
                let copy = if v.is_null() { Some(null_mut()) } else { keep(text) };
                out.write(copy.unwrap_or(null_mut()));
                if !len.is_null() {
                    len.write(if v.is_null() { 0 } else { text.len() + 1 });
                }
                if copy.is_none() { ENOMEM } else { 0 }
            }
        }
        /// `NOME=valor`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $put(entry: *const $t) -> i32 {
            // SAFETY: idem.
            let e = $units(unsafe { $text(entry) });
            let r = match e.iter().position(|&c| c == u16::from(b'=')) {
                Some(i) => set(&e[..i], &e[i + 1..]),
                None => EINVAL,
            };
            if r == 0 {
                return 0;
            }
            set_errno(r);
            -1
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $put_safe(name: *const $t, value: *const $t) -> i32 {
            // SAFETY: idem.
            let r = unsafe { set(&$units($text(name)), &$units($text(value))) };
            if r != 0 {
                set_errno(r);
            }
            r
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $prepare() -> i32 {
            let _guard = LOCK.lock();
            if load() { 0 } else { -1 }
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $initial() -> *mut *mut $t {
            $prepare();
            // SAFETY: lista montada.
            unsafe { $table.get().list }
        }
        /// Endereço da variável `environ`.
        #[unsafe(no_mangle)]
        pub extern "C" fn $pointer() -> *mut *mut *mut $t {
            $prepare();
            // SAFETY: idem.
            unsafe { &raw mut $table.get().list }
        }
    )*};
}
fn same(t: &[u16]) -> Vec<u16> {
    t.to_vec()
}
fn widen(t: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(t).encode_utf16().collect()
}
variables! {
    getenv, getenv_s, _dupenv_s, _putenv, _putenv_s, _initialize_narrow_environment, _get_initial_narrow_environment, __p__environ = NARROW: u8, cstr, widen;
    _wgetenv, _wgetenv_s, _wdupenv_s, _wputenv, _wputenv_s, _initialize_wide_environment, _get_initial_wide_environment, __p__wenviron = WIDE: u16, wstr, same;
}

// ---- argumentos ----

static ARGC: Global<i32> = Global::new(0);
static ARGV: Global<Table<u8>> = Global::new(Table::EMPTY);
static WIDE_ARGV: Global<Table<u16>> = Global::new(Table::EMPTY);

pub fn arguments() -> bool {
    let _guard = LOCK.lock();
    // SAFETY: trava presa; a linha de comando não muda.
    unsafe {
        if ARGV.get().list.is_null() {
            let (mut texts, mut one) = (Vec::new(), Vec::new());
            args::split(wstr(k32::GetCommandLineW()), |c| match c {
                Some(c) => one.push(c),
                None => texts.push(core::mem::take(&mut one)),
            });
            let bytes: Vec<Vec<u8>> = texts.iter().map(|t| narrow(t)).collect();
            let (Some(n), Some(w)) = (Table::new(&bytes), Table::new(&texts)) else { return false };
            *ARGC.get() = n.count as i32;
            *ARGV.get() = n;
            *WIDE_ARGV.get() = w;
            __argc = *ARGC.get();
            __argv = ARGV.get().list;
            __wargv = WIDE_ARGV.get().list;
        }
    }
    true
}
/// O modo diz se `*` e `?` devem virar nomes de arquivos, o que não é feito.
#[unsafe(no_mangle)]
pub extern "C" fn _configure_narrow_argv(_mode: i32) -> i32 {
    if arguments() { 0 } else { ENOMEM }
}
#[unsafe(no_mangle)]
pub extern "C" fn _configure_wide_argv(mode: i32) -> i32 {
    _configure_narrow_argv(mode)
}
#[unsafe(no_mangle)]
pub extern "C" fn __p___argc() -> *mut i32 {
    arguments();
    ARGC.ptr()
}
#[unsafe(no_mangle)]
pub extern "C" fn __p___argv() -> *mut *mut *mut u8 {
    arguments();
    // SAFETY: só o endereço.
    unsafe { &raw mut ARGV.get().list }
}
#[unsafe(no_mangle)]
pub extern "C" fn __p___wargv() -> *mut *mut *mut u16 {
    arguments();
    // SAFETY: idem.
    unsafe { &raw mut WIDE_ARGV.get().list }
}

/// Linhas de comando inteiras.
static LINE: Global<*mut u8> = Global::new(null_mut());
static WIDE_LINE: Global<*mut u16> = Global::new(null_mut());
#[unsafe(no_mangle)]
pub extern "C" fn __p__acmdln() -> *mut *mut u8 {
    // SAFETY: todas as threads escrevem o mesmo valor.
    unsafe { *LINE.get() = k32::GetCommandLineA() };
    LINE.ptr()
}
#[unsafe(no_mangle)]
pub extern "C" fn __p__wcmdln() -> *mut *mut u16 {
    // SAFETY: idem.
    unsafe { *WIDE_LINE.get() = k32::GetCommandLineW() };
    WIDE_LINE.ptr()
}
/// O que vem depois do nome do programa, como `WinMain` recebe.
unsafe fn rest<T: Copy + From<u8> + PartialEq>(mut p: *mut T) -> *mut T {
    let [zero, space, tab, quote] = [0, b' ', b'\t', b'"'].map(T::from);
    let mut quoted = false;
    // SAFETY: para no terminador.
    unsafe {
        while p.read() != zero && (quoted || p.read() != space && p.read() != tab) {
            quoted ^= p.read() == quote;
            p = p.add(1);
        }
        while p.read() == space || p.read() == tab {
            p = p.add(1);
        }
    }
    p
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_narrow_winmain_command_line() -> *mut u8 {
    // SAFETY: texto do sistema, terminado em zero.
    unsafe { rest(k32::GetCommandLineA()) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_wide_winmain_command_line() -> *mut u16 {
    // SAFETY: idem.
    unsafe { rest(k32::GetCommandLineW()) }
}

/// `main` à moda da `msvcrt`: argumentos e ambiente de uma vez.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __getmainargs(
    argc: *mut i32,
    argv: *mut *mut *mut u8,
    env: *mut *mut *mut u8,
    _wildcards: i32,
    _info: *mut c_void,
) -> i32 {
    let environ = _get_initial_narrow_environment();
    if !arguments() || environ.is_null() {
        return -1;
    }
    // SAFETY: contrato da função.
    unsafe {
        argc.write(*ARGC.get());
        argv.write(ARGV.get().list);
        env.write(environ);
        start::__initenv = environ;
        start::_acmdln = k32::GetCommandLineA();
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wgetmainargs(
    argc: *mut i32,
    argv: *mut *mut *mut u16,
    env: *mut *mut *mut u16,
    _wildcards: i32,
    _info: *mut c_void,
) -> i32 {
    let environ = _get_initial_wide_environment();
    if !arguments() || environ.is_null() {
        return -1;
    }
    // SAFETY: idem.
    unsafe {
        argc.write(*ARGC.get());
        argv.write(WIDE_ARGV.get().list);
        env.write(environ);
    }
    0
}
