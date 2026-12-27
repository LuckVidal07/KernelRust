//! Início e fim do programa.

use crate::*;
use alloc::format;
use alloc::string::String;
use apoio::seh::Pointers;
use apoio::{cstr, wstr};
use core::ptr::null;
use core::sync::atomic::{AtomicUsize, Ordering};

type Callback = unsafe extern "C" fn();

static EXIT_LOCK: Section = Section::new();
static AT_EXIT: Global<OnExit> = Global::new(OnExit::EMPTY);
static AT_QUICK_EXIT: Global<OnExit> = Global::new(OnExit::EMPTY);

#[unsafe(no_mangle)]
pub static mut _commode: i32 = 0;
#[unsafe(no_mangle)]
pub static mut _fmode: i32 = 0;
#[unsafe(no_mangle)]
pub static mut __initenv: *mut *mut u8 = null_mut();
#[unsafe(no_mangle)]
pub static mut _acmdln: *mut u8 = null_mut();

#[unsafe(no_mangle)]
pub extern "C" fn __p__commode() -> *mut i32 {
    &raw mut _commode
}
#[unsafe(no_mangle)]
pub extern "C" fn __p__fmode() -> *mut i32 {
    &raw mut _fmode
}
#[unsafe(no_mangle)]
pub extern "C" fn _set_fmode(mode: i32) -> i32 {
    // SAFETY: inteiro, trocado antes de outras threads o lerem.
    unsafe { _fmode = mode };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _get_fmode(out: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(_fmode) };
    0
}

/// Como `_initterm`, mas para na primeira função que falhar e devolve o seu código.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _initterm_e(
    mut at: *const Option<unsafe extern "C" fn() -> i32>,
    end: *const Option<unsafe extern "C" fn() -> i32>,
) -> i32 {
    while at < end {
        // SAFETY: contrato da função.
        unsafe {
            if let Some(f) = at.read() {
                let r = f();
                if r != 0 {
                    return r;
                }
            }
            at = at.add(1);
        }
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _initterm(mut at: *const Option<Callback>, end: *const Option<Callback>) {
    while at < end {
        // SAFETY: contrato da função.
        unsafe {
            if let Some(f) = at.read() {
                f();
            }
            at = at.add(1);
        }
    }
}

/// `_onexit_table_t`: funções a chamar no fim. Cada DLL do programa tem a sua.
#[repr(C)]
pub struct OnExit {
    first: *mut Option<Callback>,
    last: *mut Option<Callback>,
    end: *mut Option<Callback>,
}
impl OnExit {
    const EMPTY: Self = Self { first: null_mut(), last: null_mut(), end: null_mut() };

    fn push(&mut self, f: Option<Callback>) -> bool {
        // SAFETY: os três ponteiros são do mesmo bloco, só alterado aqui.
        unsafe {
            if self.last == self.end {
                let n = if self.first.is_null() { 0 } else { self.last.offset_from_unsigned(self.first) };
                let cap = (n * 2).max(32);
                let new = realloc(self.first.cast(), cap * 8).cast::<Option<Callback>>();
                if new.is_null() {
                    return false;
                }
                *self = Self { first: new, last: new.add(n), end: new.add(cap) };
            }
            self.last.write(f);
            self.last = self.last.add(1);
        }
        true
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _initialize_onexit_table(t: *mut OnExit) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if t.is_null() {
            return -1;
        }
        // Já iniciada: fica como está.
        if (*t).first == (*t).end {
            t.write(OnExit::EMPTY);
        }
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _register_onexit_function(t: *mut OnExit, f: Option<Callback>) -> i32 {
    let _guard = EXIT_LOCK.lock();
    // SAFETY: idem; a trava protege todas as listas.
    if !t.is_null() && unsafe { (*t).push(f) } { 0 } else { -1 }
}
/// Chama as funções da última para a primeira, incluindo as que elas registrarem.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _execute_onexit_table(t: *mut OnExit) -> i32 {
    if t.is_null() {
        return -1;
    }
    loop {
        // SAFETY: idem; a trava é solta antes da chamada, que pode registrar outras.
        let f = unsafe {
            let _guard = EXIT_LOCK.lock();
            if (*t).last == (*t).first {
                let old = t.replace(OnExit::EMPTY);
                free(old.first.cast());
                return 0;
            }
            (*t).last = (*t).last.sub(1);
            (*t).last.read()
        };
        if let Some(f) = f {
            // SAFETY: função registrada pelo programa.
            unsafe { f() };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _crt_atexit(f: Option<Callback>) -> i32 {
    // SAFETY: lista desta biblioteca.
    unsafe { _register_onexit_function(AT_EXIT.ptr(), f) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _crt_at_quick_exit(f: Option<Callback>) -> i32 {
    // SAFETY: idem.
    unsafe { _register_onexit_function(AT_QUICK_EXIT.ptr(), f) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _onexit(f: Option<Callback>) -> Option<Callback> {
    if _crt_atexit(f) == 0 { f } else { None }
}
#[unsafe(no_mangle)]
pub extern "C" fn atexit(f: Option<Callback>) -> i32 {
    if _crt_atexit(f) == 0 { 0 } else { 1 }
}

type ThreadCallback = unsafe extern "system" fn(usize, u32, usize);
/// Destrói as variáveis `thread_local` da thread principal.
static THREAD_EXIT: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn _register_thread_local_exe_atexit_callback(f: usize) {
    THREAD_EXIT.store(f, Ordering::Relaxed);
}

/// Executa o que foi registrado para o fim e esvazia as saídas.
#[unsafe(no_mangle)]
pub extern "C" fn _cexit() {
    // SAFETY: funções registradas pelo programa; lista desta biblioteca.
    unsafe {
        if let Some(f) = core::mem::transmute::<usize, Option<ThreadCallback>>(THREAD_EXIT.swap(0, Ordering::Relaxed)) {
            f(0, 0, 0);
        }
        _execute_onexit_table(AT_EXIT.ptr());
    }
    io::flush_all();
}
#[unsafe(no_mangle)]
pub extern "C" fn quick_exit(code: i32) -> ! {
    // SAFETY: lista desta biblioteca.
    unsafe { _execute_onexit_table(AT_QUICK_EXIT.ptr()) };
    _exit(code)
}
#[unsafe(no_mangle)]
pub extern "C" fn _c_exit() {}
#[unsafe(no_mangle)]
pub extern "C" fn exit(code: i32) -> ! {
    _cexit();
    _exit(code)
}
#[unsafe(no_mangle)]
pub extern "C" fn _exit(code: i32) -> ! {
    // SAFETY: não retorna.
    unsafe { k32::ExitProcess(code as u32) }
}
#[unsafe(no_mangle)]
pub extern "C" fn abort() -> ! {
    io::flush_all();
    raise(SIGABRT);
    _exit(3)
}
#[unsafe(no_mangle)]
pub extern "C" fn _amsg_exit(code: i32) -> ! {
    io::raw_error(b"Erro ao iniciar o programa.\r\n");
    _exit(code)
}

#[unsafe(no_mangle)]
pub extern "C" fn __set_app_type(_kind: i32) {}
#[unsafe(no_mangle)]
pub extern "C" fn __setusermatherr(_handler: usize) {}

type SignalHandler = unsafe extern "C" fn(i32);
const SIGNALS: usize = 32;
const SIGABRT: i32 = 22;
const DEFAULT: usize = 0;
const IGNORE: usize = 1;
static HANDLERS: [AtomicUsize; SIGNALS] = [const { AtomicUsize::new(DEFAULT) }; SIGNALS];

/// Só `raise` e `abort` geram sinais: as falhas do processador chegam como exceções.
#[unsafe(no_mangle)]
pub extern "C" fn signal(signal: i32, handler: usize) -> usize {
    match HANDLERS.get(signal as usize) {
        Some(h) => h.swap(handler, Ordering::Relaxed),
        None => {
            set_errno(EINVAL);
            usize::MAX
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn raise(signal: i32) -> i32 {
    let Some(h) = HANDLERS.get(signal as usize) else {
        set_errno(EINVAL);
        return -1;
    };
    // O tratador vale para um só aviso.
    match h.swap(DEFAULT, Ordering::Relaxed) {
        DEFAULT => _exit(3),
        IGNORE => h.store(IGNORE, Ordering::Relaxed),
        // SAFETY: função registrada pelo programa.
        f => unsafe { core::mem::transmute::<usize, SignalHandler>(f)(signal) },
    }
    0
}

/// Filtro do trecho que chama `main`: o tratador global decide, e depois dele o sistema.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _seh_filter_exe(_code: u32, p: *const Pointers) -> i32 {
    // SAFETY: contrato da função.
    unsafe { k32::UnhandledExceptionFilter(p) }
}
/// Em uma DLL, só as exceções de C++ são assunto dela.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _seh_filter_dll(code: u32, p: *const Pointers) -> i32 {
    // SAFETY: idem.
    if code == cxx::CODE { unsafe { _seh_filter_exe(code, p) } } else { 0 }
}

/// Saída por erro de uso da biblioteca (STATUS_STACK_BUFFER_OVERRUN, o código que o
/// Windows usa nesses casos).
fn fail_fast() -> ! {
    io::flush_all();
    _exit(0xc000_0409_u32 as i32)
}
type InvalidHandler = unsafe extern "C" fn(*const u16, *const u16, *const u16, u32, usize);
static INVALID: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn _set_invalid_parameter_handler(f: usize) -> usize {
    INVALID.swap(f, Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_invalid_parameter_handler() -> usize {
    INVALID.load(Ordering::Relaxed)
}
/// Sem trocar o de outras threads: aqui o tratador é um só, e a troca vale para todas.
#[unsafe(no_mangle)]
pub extern "C" fn _set_thread_local_invalid_parameter_handler(f: usize) -> usize {
    _set_invalid_parameter_handler(f)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _invalid_parameter(
    expression: *const u16,
    function: *const u16,
    file: *const u16,
    line: u32,
    reserved: usize,
) {
    // SAFETY: função registrada pelo programa.
    unsafe {
        match core::mem::transmute::<usize, Option<InvalidHandler>>(INVALID.load(Ordering::Relaxed)) {
            Some(f) => f(expression, function, file, line, reserved),
            None => {
                io::raw_error(b"O programa passou um valor invalido para a biblioteca C.\n");
                fail_fast();
            }
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _invalid_parameter_noinfo() {
    // SAFETY: sem textos.
    unsafe { _invalid_parameter(null(), null(), null(), 0, 0) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _invalid_parameter_noinfo_noreturn() -> ! {
    _invalid_parameter_noinfo();
    fail_fast()
}
#[unsafe(no_mangle)]
pub extern "C" fn _invoke_watson(_: usize, _: usize, _: usize, _: u32, _: usize) -> ! {
    fail_fast()
}

fn failed_assertion(message: &[u8], file: &[u8], line: u32) -> ! {
    io::flush_all();
    let text = String::from_utf8_lossy;
    let line = format!("Assertion failed: {}, file {}, line {line}\n", text(message), text(file));
    io::raw_error(line.as_bytes());
    abort()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _assert(message: *const u8, file: *const u8, line: u32) -> ! {
    // SAFETY: contrato da função.
    unsafe { failed_assertion(cstr(message), cstr(file), line) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wassert(message: *const u16, file: *const u16, line: u32) -> ! {
    // SAFETY: idem.
    let [m, f] = [message, file].map(|p| String::from_utf16_lossy(unsafe { wstr(p) }));
    failed_assertion(m.as_bytes(), f.as_bytes(), line)
}

/// O que `abort` mostra: aqui, nada.
#[unsafe(no_mangle)]
pub extern "C" fn _set_abort_behavior(_flags: u32, _mask: u32) -> u32 {
    0
}
/// As mensagens de erro vão sempre para a saída de erros (_OUT_TO_STDERR).
#[unsafe(no_mangle)]
pub extern "C" fn _set_error_mode(_mode: i32) -> i32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn _getpid() -> i32 {
    // SAFETY: sem argumentos.
    unsafe { k32::GetCurrentProcessId() as i32 }
}

/// Sem processos filhos: `system(NULL)` responde que não há interpretador de comandos.
#[unsafe(no_mangle)]
pub extern "C" fn system(command: usize) -> i32 {
    if command == 0 {
        return 0;
    }
    set_errno(ENOENT);
    -1
}
#[unsafe(no_mangle)]
pub extern "C" fn _wsystem(command: usize) -> i32 {
    system(command)
}
macro_rules! no_children {
    ($($name:ident = $r:expr => $t:ty;)*) => {$(
        /// O kernel ainda não cria processos a pedido de programas.
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> $t {
            set_errno(40); // ENOSYS
            $r
        }
    )*};
}
no_children! {
    _popen = 0 => usize;
    _wpopen = 0 => usize;
    _pclose = -1 => i32;
    _pipe = -1 => i32;
    _cwait = -1 => i64;
    _spawnv = -1 => i64;
    _spawnve = -1 => i64;
    _spawnvp = -1 => i64;
    _spawnvpe = -1 => i64;
    _wspawnv = -1 => i64;
    _wspawnve = -1 => i64;
    _wspawnvp = -1 => i64;
    _wspawnvpe = -1 => i64;
    _execv = -1 => i64;
    _execve = -1 => i64;
    _execvp = -1 => i64;
    _execvpe = -1 => i64;
    _wexecv = -1 => i64;
    _wexecve = -1 => i64;
    _wexecvp = -1 => i64;
    _wexecvpe = -1 => i64;
}
