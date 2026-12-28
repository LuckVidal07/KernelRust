//! Programa Linux que usa a glibc do disco, carregada pelo `ld.so`. Confere ligação,
//! contas, threads e bibliotecas abertas em tempo de execução. Sai com 0 se tudo der certo.
#![no_std]
#![no_main]

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{null, null_mut};

type Main = extern "C" fn(c_int, *const *const c_char, *const *const c_char) -> c_int;
type Thread = extern "C" fn(*mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn __libc_start_main(
        main: Main,
        argc: c_int,
        argv: *const *const c_char,
        init: *const c_void,
        fini: *const c_void,
        loader_fini: *const c_void,
        stack: *const c_void,
    ) -> !;
    fn snprintf(out: *mut c_char, len: usize, format: *const c_char, ...) -> c_int;
    fn puts(text: *const c_char) -> c_int;
    fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
    fn getenv(name: *const c_char) -> *const c_char;
    fn malloc(len: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn pthread_create(id: *mut usize, attributes: *const c_void, run: Thread, arg: *mut c_void) -> c_int;
    fn pthread_join(id: usize, result: *mut *mut c_void) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn __errno_location() -> *mut c_int;
    fn abort() -> !;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // SAFETY: encerra o programa.
    unsafe { abort() }
}

/// A `core` já compilada a menciona, mas aqui nenhum pânico desfaz a pilha.
#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() -> ! {
    // SAFETY: encerra o programa.
    unsafe { abort() }
}

core::arch::global_asm!(
    ".globl _start",
    "_start:",
    "xor ebp, ebp",
    "mov rdi, rsp",
    "mov rsi, rdx",
    "and rsp, -16",
    "call {start}",
    start = sym start,
);

/// `stack` aponta para argc e argv, como define a ABI; `fini` vem do `ld.so`.
unsafe extern "C" fn start(stack: *const usize, fini: *const c_void) -> ! {
    // SAFETY: a glibc recebe exatamente o que o kernel e o `ld.so` entregaram.
    unsafe { __libc_start_main(main, *stack as c_int, stack.add(1).cast(), null(), null(), fini, stack.cast()) }
}

fn formatar() -> bool {
    let mut b = [0u8; 64];
    // SAFETY: a área tem o tamanho informado, e os textos terminam em zero.
    unsafe {
        let n = snprintf(b.as_mut_ptr().cast(), b.len(), c"%s %d %.3f".as_ptr(), c"ação".as_ptr(), 42 as c_int, 2.5f64);
        n == 15
            && b.starts_with("ação 42 2.500\0".as_bytes())
            && strcmp(getenv(c"HOME".as_ptr()), c"/users/usuario".as_ptr()) == 0
    }
}

fn memoria() -> bool {
    // SAFETY: cada área é usada dentro do tamanho pedido e devolvida uma vez.
    unsafe {
        (1..200usize).all(|i| {
            let p: *mut u8 = malloc(i * 4096).cast();
            if p.is_null() {
                return false;
            }
            p.add(i * 4096 - 1).write(7);
            free(p.cast());
            true
        })
    }
}

/// Cada thread tem o seu `errno`.
extern "C" fn errar(arg: *mut c_void) -> *mut c_void {
    // SAFETY: `errno` da própria thread.
    unsafe {
        let antes = *__errno_location();
        let falhou = open(c"/nao/existe".as_ptr(), 0) == -1 && *__errno_location() == 2;
        if antes == 0 && falhou { arg } else { null_mut() }
    }
}

fn threads() -> bool {
    // SAFETY: as áreas vivem até o fim das threads.
    unsafe {
        *__errno_location() = 77;
        let mut ids = [0; 8];
        let mut certo = true;
        for (i, id) in ids.iter_mut().enumerate() {
            certo &= pthread_create(id, null(), errar, (i + 1) as *mut c_void) == 0;
        }
        for (i, id) in ids.into_iter().enumerate() {
            let mut volta = null_mut();
            certo &= pthread_join(id, &mut volta) == 0 && volta as usize == i + 1;
        }
        certo && *__errno_location() == 77
    }
}

fn abrir_bibliotecas() -> bool {
    type Cos = extern "C" fn(f64) -> f64;
    type Demangle = extern "C" fn(*const c_char, *mut c_char, *mut usize, *mut c_int) -> *mut c_char;
    const NOW: c_int = 2;
    // SAFETY: as funções têm os tipos documentados.
    unsafe {
        let (m, cpp) = (dlopen(c"libm.so.6".as_ptr(), NOW), dlopen(c"libstdc++.so.6".as_ptr(), NOW));
        if m.is_null() || cpp.is_null() || !dlopen(c"libnada.so.1".as_ptr(), NOW).is_null() {
            return false;
        }
        let (cos, demangle) = (dlsym(m, c"cos".as_ptr()), dlsym(cpp, c"__cxa_demangle".as_ptr()));
        if cos.is_null() || demangle.is_null() {
            return false;
        }
        let cos: Cos = core::mem::transmute(cos);
        let demangle: Demangle = core::mem::transmute(demangle);
        let nome = demangle(c"_ZN3ola5mundoEi".as_ptr(), null_mut(), null_mut(), null_mut());
        let certo = !nome.is_null() && CStr::from_ptr(nome) == c"ola::mundo(int)";
        free(nome.cast());
        certo && cos(0.0) == 1.0
    }
}

extern "C" fn main(_: c_int, _: *const *const c_char, _: *const *const c_char) -> c_int {
    let testes: [(&CStr, fn() -> bool); 4] = [
        (c"dinamico: falhou em formatar texto", formatar),
        (c"dinamico: falhou em memoria", memoria),
        (c"dinamico: falhou em threads", threads),
        (c"dinamico: falhou em abrir bibliotecas", abrir_bibliotecas),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            // SAFETY: texto terminado em zero.
            unsafe { puts(nome.as_ptr()) };
            falhas += 1;
        }
    }
    falhas
}
