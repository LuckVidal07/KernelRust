//! Início e fim do programa.

use crate::*;
use apoio::cstr;
use core::sync::atomic::{AtomicUsize, Ordering};

type Callback = unsafe extern "C" fn();

const MAX_CALLBACKS: usize = 256;
static EXIT_LOCK: Section = Section::new();
static AT_EXIT: Global<([Option<Callback>; MAX_CALLBACKS], usize)> = Global::new(([None; MAX_CALLBACKS], 0));

#[unsafe(no_mangle)]
pub static mut _commode: i32 = 0;
#[unsafe(no_mangle)]
pub static mut _fmode: i32 = 0;
#[unsafe(no_mangle)]
pub static mut __initenv: *mut *mut u8 = null_mut();
#[unsafe(no_mangle)]
pub static mut _acmdln: *mut u8 = null_mut();

/// Separa a linha de comando pelas regras documentadas da Microsoft: aspas agrupam, e
/// barras invertidas só são especiais antes de aspas. Chama `emit` com cada byte e
/// `None` no fim de cada argumento.
fn split(line: &[u8], mut emit: impl FnMut(Option<u8>)) {
    let mut i = 0;
    let at = |i: usize| line.get(i).copied().unwrap_or(0);
    loop {
        while matches!(at(i), b' ' | b'\t') {
            i += 1;
        }
        if at(i) == 0 {
            return;
        }
        let mut quoted = false;
        while at(i) != 0 && (quoted || !matches!(at(i), b' ' | b'\t')) {
            let mut slashes = 0;
            while at(i) == b'\\' {
                slashes += 1;
                i += 1;
            }
            if at(i) == b'"' {
                (0..slashes / 2).for_each(|_| emit(Some(b'\\')));
                if slashes % 2 == 1 {
                    emit(Some(b'"'));
                } else {
                    quoted = !quoted;
                }
                i += 1;
            } else {
                (0..slashes).for_each(|_| emit(Some(b'\\')));
                if slashes == 0 {
                    emit(Some(at(i)));
                    i += 1;
                }
            }
        }
        emit(None);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __getmainargs(
    argc: *mut i32,
    argv: *mut *mut *mut u8,
    env: *mut *mut *mut u8,
    _wildcards: i32,
    _info: *mut u8,
) -> i32 {
    // SAFETY: contrato da função; os blocos têm o tamanho contado antes.
    unsafe {
        let line = cstr(k32::GetCommandLineA());
        let (mut count, mut bytes) = (0, 0);
        split(line, |c| {
            bytes += 1;
            count += usize::from(c.is_none());
        });
        let list = calloc(count + 1, 8).cast::<*mut u8>();
        let text = calloc(bytes + 1, 1);
        let empty = calloc(1, 8).cast::<*mut u8>();
        if list.is_null() || text.is_null() || empty.is_null() {
            return -1;
        }
        let (mut n, mut start, mut pos) = (0, 0, 0);
        split(line, |c| {
            text.add(pos).write(c.unwrap_or(0));
            pos += 1;
            if c.is_none() {
                list.add(n).write(text.add(start));
                n += 1;
                start = pos;
            }
        });
        argc.write(count as i32);
        argv.write(list);
        env.write(empty);
        __initenv = empty;
        _acmdln = k32::GetCommandLineA();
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

#[unsafe(no_mangle)]
pub extern "C" fn _onexit(f: Option<Callback>) -> Option<Callback> {
    let _guard = EXIT_LOCK.lock();
    // SAFETY: trava presa.
    let (list, n) = unsafe { AT_EXIT.get() };
    *list.get_mut(*n)? = f;
    *n += 1;
    f
}
#[unsafe(no_mangle)]
pub extern "C" fn atexit(f: Option<Callback>) -> i32 {
    if _onexit(f).is_some() { 0 } else { 1 }
}

/// Executa o que foi registrado para o fim e esvazia as saídas.
#[unsafe(no_mangle)]
pub extern "C" fn _cexit() {
    loop {
        // SAFETY: trava presa, e a referência acaba antes da chamada, que pode
        // registrar outras.
        let guard = EXIT_LOCK.lock();
        let f = unsafe {
            let (list, n) = AT_EXIT.get();
            if *n == 0 {
                break;
            }
            *n -= 1;
            list[*n]
        };
        drop(guard);
        if let Some(f) = f {
            // SAFETY: função registrada pelo programa.
            unsafe { f() };
        }
    }
    io::flush_all();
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
#[unsafe(no_mangle)]
pub extern "C" fn _fpreset() {}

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
#[unsafe(no_mangle)]
pub extern "C" fn getenv(_name: *const u8) -> *mut u8 {
    null_mut()
}
