//! O mínimo que o compilador espera encontrar ao gerar código para Windows sem a
//! biblioteca C da Microsoft, mais utilidades comuns às nossas DLLs.
#![no_std]
// As assinaturas usam `u8` no lugar de `c_void`, que tem a mesma representação.
#![allow(suspicious_runtime_symbol_definitions)]

pub mod args;
pub mod date;
pub mod lock;
pub mod pad;
pub mod printf;
pub mod seh;

use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;

/// Marca de uso de ponto flutuante, exigida pelo formato de objeto da Microsoft.
#[unsafe(no_mangle)]
pub static _fltused: i32 = 0;

/// # Safety
/// Contrato de `memcpy` do C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    // SAFETY: garantido por quem chama.
    unsafe {
        asm!("rep movsb", inout("rcx") n => _, inout("rdi") dst => _, inout("rsi") src => _,
             options(nostack, preserves_flags))
    };
    dst
}

/// # Safety
/// Contrato de `memmove` do C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if dst.addr().wrapping_sub(src.addr()) >= n {
        // SAFETY: destino antes da origem ou sem sobreposição: copiar para a frente serve.
        return unsafe { memcpy(dst, src, n) };
    }
    // SAFETY: garantido por quem chama; copia do fim para o começo.
    unsafe {
        asm!("std", "rep movsb", "cld", inout("rcx") n => _, inout("rdi") dst.add(n).wrapping_sub(1) => _,
             inout("rsi") src.add(n).wrapping_sub(1) => _, options(nostack))
    };
    dst
}

/// # Safety
/// Contrato de `memset` do C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut u8, v: i32, n: usize) -> *mut u8 {
    // SAFETY: garantido por quem chama.
    unsafe {
        asm!("rep stosb", inout("rcx") n => _, inout("rdi") dst => _, in("al") v as u8,
             options(nostack, preserves_flags))
    };
    dst
}

/// # Safety
/// Contrato de `memcmp` do C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        // SAFETY: garantido por quem chama. Leitura volátil impede que o compilador
        // troque o laço por uma chamada a esta mesma função.
        let (x, y) = unsafe { (a.add(i).read_volatile(), b.add(i).read_volatile()) };
        if x != y {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}

/// # Safety
/// Contrato de `strlen` do C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strlen(p: *const u8) -> usize {
    // SAFETY: garantido por quem chama.
    unsafe { cstr(p) }.len()
}

/// Chamado em funções com muitas variáveis locais: toca cada página da pilha antes
/// de usá-la, para que um estouro caia na página de guarda. O tamanho vem em RAX.
///
/// # Safety
/// Só o compilador chama, com a convenção própria desta função.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __chkstk() {
    naked_asm!(
        "push rcx",
        "push rax",
        "lea rcx, [rsp + 24]",
        "2:",
        "cmp rax, 4096",
        "jb 3f",
        "sub rcx, 4096",
        "test [rcx], cl",
        "sub rax, 4096",
        "jmp 2b",
        "3:",
        "sub rcx, rax",
        "test [rcx], cl",
        "pop rax",
        "pop rcx",
        "ret",
    )
}

/// Define o tratador de quadros que a biblioteca `core` cita, compilada para desfazer a
/// pilha em um pânico. Os nossos pânicos encerram o processo, então só o alcança uma
/// exceção do programa que atravesse a DLL: a busca continua em quem a chamou. Toda DLL
/// usa esta macro, menos a `msvcrt`, que tem o tratador de verdade.
#[macro_export]
macro_rules! no_cxx {
    () => {
        // Em assembly para que a DLL não o exporte. Devolve ExceptionContinueSearch.
        core::arch::global_asm!(".globl __CxxFrameHandler3", "__CxxFrameHandler3:", "mov eax, 1", "ret");
    };
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    fail_fast()
}

/// Encerra o processo na hora, sem executar mais nada dele.
pub fn fail_fast() -> ! {
    // SAFETY: não retorna; 7 é FAST_FAIL_FATAL_APP_EXIT.
    unsafe { asm!("int 0x29", in("ecx") 7, options(noreturn, nostack)) }
}

/// Estado global. Quem usa precisa segurar a trava que o protege, ou garantir que só
/// uma thread chega a ele, e não pode guardar duas referências ao mesmo tempo.
pub struct Global<T>(UnsafeCell<T>);
// SAFETY: ver acima.
unsafe impl<T> Sync for Global<T> {}
impl<T> Global<T> {
    pub const fn new(v: T) -> Self {
        Self(UnsafeCell::new(v))
    }
    pub const fn ptr(&self) -> *mut T {
        self.0.get()
    }
    /// # Safety
    /// Nenhuma outra referência ao valor pode estar em uso.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get(&self) -> &mut T {
        // SAFETY: garantido por quem chama.
        unsafe { &mut *self.0.get() }
    }
}

/// Lê um campo do bloco da thread (TEB).
pub fn teb(offset: usize) -> usize {
    let v;
    // SAFETY: GS aponta para o TEB durante toda a vida do processo.
    unsafe { asm!("mov {}, gs:[{}]", out(reg) v, in(reg) offset, options(nostack, preserves_flags, readonly)) };
    v
}

/// # Safety
/// `p` deve apontar para um texto terminado em zero, ou ser nulo.
pub unsafe fn cstr<'a>(p: *const u8) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    // SAFETY: garantido por quem chama.
    unsafe {
        let mut n = 0;
        while p.add(n).read_volatile() != 0 {
            n += 1;
        }
        core::slice::from_raw_parts(p, n)
    }
}

/// # Safety
/// Como `cstr`, para UTF-16.
pub unsafe fn wstr<'a>(p: *const u16) -> &'a [u16] {
    if p.is_null() {
        return &[];
    }
    // SAFETY: garantido por quem chama.
    unsafe {
        let mut n = 0;
        while p.add(n).read_volatile() != 0 {
            n += 1;
        }
        core::slice::from_raw_parts(p, n)
    }
}
