//! Threads e travas da biblioteca C.

use crate::*;

const LOCKS: usize = 64;
static TABLE: [Section; LOCKS] = [const { Section::new() }; LOCKS];

#[unsafe(no_mangle)]
pub extern "C" fn _lock(n: i32) {
    TABLE[n as usize % LOCKS].acquire();
}
#[unsafe(no_mangle)]
pub extern "C" fn _unlock(n: i32) {
    TABLE[n as usize % LOCKS].release();
}
/// Os fluxos dividem uma só trava.
#[unsafe(no_mangle)]
pub extern "C" fn _lock_file(_f: *mut io::File) {
    core::mem::forget(io::lock());
}
#[unsafe(no_mangle)]
pub extern "C" fn _unlock_file(_f: *mut io::File) {
    io::unlock();
}

/// O código do programa recebe um ponteiro e devolve o código de saída. `errno`, `rand`
/// e `strtok` já são por thread, então não há mais nada a preparar.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _beginthreadex(
    security: usize,
    stack: u32,
    start: usize,
    argument: usize,
    flags: u32,
    id: *mut u32,
) -> u64 {
    // SAFETY: contrato da função.
    let h = unsafe { k32::CreateThread(security, stack as usize, start, argument, flags, id) };
    if h == 0 {
        io::failed();
    }
    h
}
#[unsafe(no_mangle)]
pub extern "C" fn _endthreadex(code: u32) -> ! {
    // SAFETY: não retorna.
    unsafe { k32::ExitThread(code) }
}

struct Start {
    f: unsafe extern "C" fn(usize),
    argument: usize,
}
unsafe extern "system" fn begin(at: *mut Start) -> u32 {
    // SAFETY: criado por `_beginthread`, para esta thread.
    unsafe {
        let Start { f, argument } = at.read();
        free(at.cast());
        f(argument);
    }
    0
}
/// Diferente de `_beginthreadex`, o handle se fecha sozinho, e a função não devolve nada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _beginthread(f: unsafe extern "C" fn(usize), stack: u32, argument: usize) -> i64 {
    let at = malloc(size_of::<Start>()).cast::<Start>();
    if at.is_null() {
        return -1;
    }
    // SAFETY: bloco novo do tamanho certo.
    unsafe {
        at.write(Start { f, argument });
        let h = _beginthreadex(0, stack, begin as *const () as usize, at as usize, 0, null_mut());
        if h == 0 {
            free(at.cast());
            return -1;
        }
        k32::CloseHandle(h);
        h as i64
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _endthread() -> ! {
    _endthreadex(0)
}

/// Guarda os registradores que uma função deve preservar, no formato público de
/// `jmp_buf`. O segundo argumento só serve ao tratamento de exceções, que não existe.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _setjmp(_buf: *mut u8, _frame: usize) -> i32 {
    core::arch::naked_asm!(
        "mov [rcx], rdx",
        "mov [rcx + 8], rbx",
        "lea rax, [rsp + 8]",
        "mov [rcx + 16], rax",
        "mov [rcx + 24], rbp",
        "mov [rcx + 32], rsi",
        "mov [rcx + 40], rdi",
        "mov [rcx + 48], r12",
        "mov [rcx + 56], r13",
        "mov [rcx + 64], r14",
        "mov [rcx + 72], r15",
        "mov rax, [rsp]",
        "mov [rcx + 80], rax",
        "stmxcsr [rcx + 88]",
        "fnstcw [rcx + 92]",
        "movdqu [rcx + 96], xmm6",
        "movdqu [rcx + 112], xmm7",
        "movdqu [rcx + 128], xmm8",
        "movdqu [rcx + 144], xmm9",
        "movdqu [rcx + 160], xmm10",
        "movdqu [rcx + 176], xmm11",
        "movdqu [rcx + 192], xmm12",
        "movdqu [rcx + 208], xmm13",
        "movdqu [rcx + 224], xmm14",
        "movdqu [rcx + 240], xmm15",
        "xor eax, eax",
        "ret",
    )
}
/// Volta ao ponto guardado. Diferente do Windows, não executa blocos `__finally` nem
/// destrutores no caminho.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn longjmp(_buf: *mut u8, _value: i32) -> ! {
    core::arch::naked_asm!(
        "push rcx",
        "push rdx",
        "sub rsp, 0x28",
        "mov rcx, [rcx + 16]",
        "call {abandon}",
        "add rsp, 0x28",
        "pop rax",
        "pop rcx",
        "mov edx, 1",
        "test eax, eax",
        "cmove eax, edx",
        "mov rbx, [rcx + 8]",
        "mov rsp, [rcx + 16]",
        "mov rbp, [rcx + 24]",
        "mov rsi, [rcx + 32]",
        "mov rdi, [rcx + 40]",
        "mov r12, [rcx + 48]",
        "mov r13, [rcx + 56]",
        "mov r14, [rcx + 64]",
        "mov r15, [rcx + 72]",
        "ldmxcsr [rcx + 88]",
        "fldcw [rcx + 92]",
        "movdqu xmm6, [rcx + 96]",
        "movdqu xmm7, [rcx + 112]",
        "movdqu xmm8, [rcx + 128]",
        "movdqu xmm9, [rcx + 144]",
        "movdqu xmm10, [rcx + 160]",
        "movdqu xmm11, [rcx + 176]",
        "movdqu xmm12, [rcx + 192]",
        "movdqu xmm13, [rcx + 208]",
        "movdqu xmm14, [rcx + 224]",
        "movdqu xmm15, [rcx + 240]",
        "jmp qword ptr [rcx + 80]",
        abandon = sym crate::cxx::abandon,
    )
}

const LOCALE_LOCK: i32 = 4;
#[unsafe(no_mangle)]
pub extern "C" fn _lock_locales() {
    _lock(LOCALE_LOCK);
}
#[unsafe(no_mangle)]
pub extern "C" fn _unlock_locales() {
    _unlock(LOCALE_LOCK);
}
