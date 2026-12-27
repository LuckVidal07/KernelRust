//! Fibras: várias pilhas em uma mesma thread, trocadas só quando o programa pede. Programas
//! em Rust as usam para ganhar pilha no meio de uma recursão.

use crate::memory::{VirtualAlloc, VirtualFree, VirtualProtect};
use crate::*;
use apoio::teb;
use core::ptr::null_mut;
use ntabi::{mem, teb as teb_at};

#[repr(C)]
pub struct Fiber {
    /// O programa lê este campo direto (`GetFiberData`).
    parameter: usize,
    start: usize,
    /// Topo da pilha enquanto a fibra está parada.
    rsp: usize,
    /// Campos do TEB que são da fibra, e não da thread.
    fields: [usize; FIELDS.len()],
    fls: [usize; teb_at::FLS_SLOTS],
    /// Pilha alocada aqui; zero na fibra que era a thread.
    stack: usize,
}
const FIELDS: [usize; 3] = [teb_at::STACK_BASE, teb_at::STACK_LIMIT, teb_at::CATCHES];
const PAGE: usize = 4096;
const ALREADY_FIBER: u32 = 1280;

fn field(offset: usize) -> *mut usize {
    (teb(teb_at::SELF) + offset) as *mut usize
}
fn current() -> *mut Fiber {
    teb(teb_at::FIBER) as *mut Fiber
}

#[unsafe(no_mangle)]
pub extern "system" fn IsThreadAFiber() -> i32 {
    (!current().is_null()).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiberEx(parameter: usize, _flags: u32) -> *mut Fiber {
    if !current().is_null() {
        fail(ALREADY_FIBER);
        return null_mut();
    }
    let f = nt_alloc(size_of::<Fiber>()).cast::<Fiber>();
    if f.is_null() {
        fail(error::NOT_ENOUGH_MEMORY);
        return f;
    }
    // SAFETY: bloco novo e zerado; campo do TEB desta thread.
    unsafe {
        (*f).parameter = parameter;
        field(teb_at::FIBER).write(f as usize);
    }
    f
}
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiber(parameter: usize) -> *mut Fiber {
    ConvertThreadToFiberEx(parameter, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn ConvertFiberToThread() -> i32 {
    let f = current();
    if f.is_null() {
        return fail(1281); // ERROR_ALREADY_THREAD
    }
    // SAFETY: a thread segue na mesma pilha, só sem o registro da fibra.
    unsafe {
        field(teb_at::FIBER).write(0);
        nt_free(f.cast());
    }
    TRUE
}

/// A pilha inteira já nasce reservada para uso, com uma página proibida embaixo.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiberEx(
    commit: usize,
    reserve: usize,
    _flags: u32,
    start: usize,
    parameter: usize,
) -> *mut Fiber {
    const DEFAULT: usize = 1 << 20;
    let size = if commit.max(reserve) == 0 { DEFAULT } else { commit.max(reserve) };
    let size = size.next_multiple_of(PAGE) + PAGE;
    let f = nt_alloc(size_of::<Fiber>()).cast::<Fiber>();
    let stack = VirtualAlloc(0, size, mem::RESERVE | mem::COMMIT, mem::READWRITE);
    if f.is_null() || stack == 0 {
        // SAFETY: bloco criado acima, ou nulo.
        unsafe { nt_free(f.cast()) };
        fail(error::NOT_ENOUGH_MEMORY);
        return null_mut();
    }
    let base = stack + size;
    // SAFETY: fibra e pilha novas. A função `begin` encontra a pilha alinhada como em uma
    // chamada, com zero no lugar do endereço de retorno, que é onde a busca por
    // tratadores de exceção para.
    unsafe {
        let mut old = 0;
        VirtualProtect(stack, PAGE, mem::NOACCESS, &mut old);
        let entry = (base - 0x28) as *mut usize;
        entry.sub(1).write(begin as *const () as usize);
        let saved = entry.sub(1).byte_sub(SAVED);
        // Estado inicial do coprocessador e do SSE.
        saved.byte_add(0xa0).cast::<[u32; 2]>().write([0x1f80, 0x27f]);
        (*f).rsp = saved as usize;
        (*f).start = start;
        (*f).parameter = parameter;
        (*f).fields = [base, stack + PAGE, 0];
        (*f).stack = stack;
    }
    f
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiber(size: usize, start: usize, parameter: usize) -> *mut Fiber {
    CreateFiberEx(size, 0, 0, start, parameter)
}

unsafe extern "system" fn begin() -> ! {
    // SAFETY: a função foi dada pelo programa a `CreateFiber`.
    unsafe {
        let f = current();
        let start: unsafe extern "system" fn(usize) = core::mem::transmute((*f).start);
        start((*f).parameter);
    }
    // Voltar da função da fibra encerra a thread.
    crate::sync::ExitThread(0)
}

/// Bytes que `switch` guarda abaixo do endereço de retorno.
const SAVED: usize = 0xa8 + 8 * 8;
#[unsafe(naked)]
unsafe extern "system" fn switch(_from: *mut usize, _to: usize) {
    core::arch::naked_asm!(
        "push rbx",
        "push rbp",
        "push rsi",
        "push rdi",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "sub rsp, 0xa8",
        "movups [rsp], xmm6",
        "movups [rsp + 0x10], xmm7",
        "movups [rsp + 0x20], xmm8",
        "movups [rsp + 0x30], xmm9",
        "movups [rsp + 0x40], xmm10",
        "movups [rsp + 0x50], xmm11",
        "movups [rsp + 0x60], xmm12",
        "movups [rsp + 0x70], xmm13",
        "movups [rsp + 0x80], xmm14",
        "movups [rsp + 0x90], xmm15",
        "stmxcsr [rsp + 0xa0]",
        "fnstcw [rsp + 0xa4]",
        "mov [rcx], rsp",
        "mov rsp, rdx",
        "movups xmm6, [rsp]",
        "movups xmm7, [rsp + 0x10]",
        "movups xmm8, [rsp + 0x20]",
        "movups xmm9, [rsp + 0x30]",
        "movups xmm10, [rsp + 0x40]",
        "movups xmm11, [rsp + 0x50]",
        "movups xmm12, [rsp + 0x60]",
        "movups xmm13, [rsp + 0x70]",
        "movups xmm14, [rsp + 0x80]",
        "movups xmm15, [rsp + 0x90]",
        "ldmxcsr [rsp + 0xa0]",
        "fldcw [rsp + 0xa4]",
        "add rsp, 0xa8",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rdi",
        "pop rsi",
        "pop rbp",
        "pop rbx",
        "ret",
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn SwitchToFiber(to: *mut Fiber) {
    let from = current();
    if from == to {
        return;
    }
    // SAFETY: contrato da função: a thread é uma fibra, e `to` está parada.
    unsafe {
        for (i, offset) in FIELDS.into_iter().enumerate() {
            (*from).fields[i] = field(offset).replace((*to).fields[i]);
        }
        nt::FusaoSwapFls((*from).fls.as_mut_ptr(), (*to).fls.as_ptr());
        field(teb_at::FIBER).write(to as usize);
        switch(&raw mut (*from).rsp, (*to).rsp);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DeleteFiber(f: *mut Fiber) {
    if f.is_null() {
        return;
    }
    if f == current() {
        crate::sync::ExitThread(1);
    }
    // SAFETY: contrato da função: a fibra está parada e não será mais usada.
    unsafe {
        nt::FusaoFinishFls((*f).fls.as_mut_ptr());
        if (*f).stack != 0 {
            VirtualFree((*f).stack, 0, mem::RELEASE);
        }
        nt_free(f.cast());
    }
}

/// Memória zerada, do heap do processo.
fn nt_alloc(size: usize) -> *mut u8 {
    // SAFETY: chamada simples; 8 pede memória zerada.
    unsafe { nt::RtlAllocateHeap(0, 8, size) }
}
unsafe fn nt_free(p: *mut u8) {
    // SAFETY: contrato de quem chama.
    unsafe { nt::RtlFreeHeap(0, 0, p) };
}
