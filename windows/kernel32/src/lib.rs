//! `kernel32.dll` do Fusao, sobre a nossa `ntdll.dll`. Segue a documentação pública
//! da Microsoft. Cobre programas de console com uma thread; o que falta devolve o
//! erro que o Windows usaria, ou nem é exportado.
#![no_std]
#![allow(non_snake_case)]
// Funções exportadas seguem os contratos publicados do Windows.
#![allow(clippy::missing_safety_doc)]

mod console;
mod memory;
mod module;
mod sync;
mod text;
mod time;

use apoio::teb;
use ntabi::{CURRENT_PROCESS, params, peb, status, teb as teb_at};

mod nt {
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn NtTerminateProcess(process: u64, status: u32) -> u32;
        pub fn NtWriteFile(
            f: u64,
            e: u64,
            a: u64,
            c: u64,
            io: *mut [u64; 2],
            buf: *const u8,
            len: u32,
            off: *const i64,
            key: *const u32,
        ) -> u32;
        pub fn NtReadFile(
            f: u64,
            e: u64,
            a: u64,
            c: u64,
            io: *mut [u64; 2],
            buf: *mut u8,
            len: u32,
            off: *const i64,
            key: *const u32,
        ) -> u32;
        pub fn NtAllocateVirtualMemory(
            p: u64,
            base: *mut usize,
            z: usize,
            size: *mut usize,
            kind: u32,
            prot: u32,
        ) -> u32;
        pub fn NtFreeVirtualMemory(p: u64, base: *mut usize, size: *mut usize, kind: u32) -> u32;
        pub fn NtProtectVirtualMemory(p: u64, base: *mut usize, size: *mut usize, prot: u32, old: *mut u32) -> u32;
        pub fn NtQueryVirtualMemory(p: u64, at: usize, class: u32, out: *mut u8, len: usize, done: *mut usize) -> u32;
        pub fn NtDelayExecution(alertable: u8, interval: *const i64) -> u32;
        pub fn NtYieldExecution() -> u32;
        pub fn NtQuerySystemTime(out: *mut u64) -> u32;
        pub fn NtQueryPerformanceCounter(counter: *mut u64, frequency: *mut u64) -> u32;
        pub fn RtlExitUserProcess(code: u32) -> !;
        pub fn RtlNtStatusToDosError(status: u32) -> u32;
        pub fn RtlAllocateHeap(heap: usize, flags: u32, size: usize) -> *mut u8;
        pub fn RtlFreeHeap(heap: usize, flags: u32, p: *mut u8) -> u32;
        pub fn RtlReAllocateHeap(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
        pub fn RtlSizeHeap(heap: usize, flags: u32, p: *mut u8) -> usize;
        pub fn FusaoConsoleSize(out: *mut u32) -> u32;
        pub fn FusaoLoadDll(name: *const u8, len: usize, base: *mut usize) -> u32;
        pub fn FusaoFindDll(name: *const u8, len: usize) -> usize;
        pub fn FusaoFindExport(base: usize, name: *const u8, len: usize, ordinal: u16) -> usize;
    }
}

mod error {
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const NOT_SUPPORTED: u32 = 50;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const INSUFFICIENT_BUFFER: u32 = 122;
    pub const MOD_NOT_FOUND: u32 = 126;
    pub const PROC_NOT_FOUND: u32 = 127;
    pub const ENVVAR_NOT_FOUND: u32 = 203;
}

const TRUE: i32 = 1;
const FALSE: i32 = 0;

/// Ponteiro para um campo do TEB.
fn teb_field<T>(offset: usize) -> *mut T {
    (teb(teb_at::SELF) + offset) as *mut T
}

/// Campo dos parâmetros do processo.
fn parameter<T>(offset: usize) -> *mut T {
    // SAFETY: o kernel preencheu PEB e parâmetros antes de o processo começar.
    unsafe { ((teb(teb_at::PEB) + peb::PARAMETERS) as *const *mut u8).read().add(offset).cast() }
}

/// Texto terminado em zero guardado nos parâmetros como `UNICODE_STRING`.
fn parameter_text(offset: usize) -> *mut u16 {
    // SAFETY: idem.
    unsafe { parameter::<*mut u16>(offset + 8).read() }
}

fn fail(code: u32) -> i32 {
    SetLastError(code);
    FALSE
}

/// Converte NTSTATUS em BOOL, registrando o erro.
fn check(s: u32) -> i32 {
    if s == status::SUCCESS {
        return TRUE;
    }
    // SAFETY: função pura.
    fail(unsafe { nt::RtlNtStatusToDosError(s) })
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLastError() -> u32 {
    // SAFETY: campo do TEB desta thread.
    unsafe { teb_field::<u32>(teb_at::LAST_ERROR).read() }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetLastError(code: u32) {
    // SAFETY: idem.
    unsafe { teb_field::<u32>(teb_at::LAST_ERROR).write(code) }
}

#[unsafe(no_mangle)]
pub extern "system" fn ExitProcess(code: u32) -> ! {
    // SAFETY: não retorna.
    unsafe { nt::RtlExitUserProcess(code) }
}

#[unsafe(no_mangle)]
pub extern "system" fn TerminateProcess(process: u64, code: u32) -> i32 {
    // SAFETY: o kernel confere o processo.
    check(unsafe { nt::NtTerminateProcess(process, code) })
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcess() -> u64 {
    CURRENT_PROCESS
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThread() -> u64 {
    CURRENT_PROCESS - 1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessId() -> u32 {
    teb(teb_at::PROCESS_ID) as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadId() -> u32 {
    teb(teb_at::THREAD_ID) as u32
}

/// STARTUPINFO tem o mesmo tamanho nas versões A e W: tudo zero, menos o tamanho.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStartupInfoW(out: *mut u8) {
    const SIZE: u32 = 104;
    // SAFETY: contrato da função.
    unsafe {
        out.write_bytes(0, SIZE as usize);
        out.cast::<u32>().write(SIZE);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStartupInfoA(out: *mut u8) {
    // SAFETY: idem.
    unsafe { GetStartupInfoW(out) }
}

/// SYSTEM_INFO.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemInfo(out: *mut u8) {
    // SAFETY: contrato da função.
    unsafe {
        out.write_bytes(0, 48);
        out.cast::<u16>().write(9); // AMD64
        out.add(4).cast::<u32>().write(4096);
        out.add(8).cast::<u64>().write(0x1_0000);
        out.add(16).cast::<u64>().write(0x7fff_fffe_ffff);
        out.add(24).cast::<u64>().write(1);
        out.add(32).cast::<u32>().write(1);
        out.add(36).cast::<u32>().write(8664);
        out.add(40).cast::<u32>().write(0x1_0000);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNativeSystemInfo(out: *mut u8) {
    // SAFETY: idem.
    unsafe { GetSystemInfo(out) }
}

/// Recursos que todo x86_64 tem: SSE, RDTSC, SSE2, cmpxchg16b e fail-fast.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessorFeaturePresent(feature: u32) -> i32 {
    matches!(feature, 6 | 8 | 10 | 23).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn IsDebuggerPresent() -> i32 {
    FALSE
}

// Exceções ainda não são entregues ao programa: uma falha o encerra. Estas aceitam o
// registro, para que o programa siga, e nunca chamam o tratador.
#[unsafe(no_mangle)]
pub extern "system" fn SetUnhandledExceptionFilter(_filter: usize) -> usize {
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn AddVectoredExceptionHandler(_first: u32, handler: usize) -> usize {
    handler
}
#[unsafe(no_mangle)]
pub extern "system" fn RemoveVectoredExceptionHandler(_handle: usize) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadStackGuarantee(_size: *mut u32) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn RaiseException(code: u32, _flags: u32, _count: u32, _args: *const usize) -> ! {
    // SAFETY: sem tratadores, uma exceção sempre termina o processo.
    unsafe { nt::NtTerminateProcess(CURRENT_PROCESS, code) };
    apoio::fail_fast()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> *mut u16 {
    parameter_text(params::COMMAND_LINE)
}

// Arquivos: ainda não há sistema de arquivos visível aos programas.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileW(_: *const u16, _: u32, _: u32, _: usize, _: u32, _: u32, _: u64) -> u64 {
    SetLastError(error::FILE_NOT_FOUND);
    u64::MAX
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileA(_: *const u8, _: u32, _: u32, _: usize, _: u32, _: u32, _: u64) -> u64 {
    SetLastError(error::FILE_NOT_FOUND);
    u64::MAX
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesW(_: *const u16) -> u32 {
    SetLastError(error::FILE_NOT_FOUND);
    u32::MAX
}
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExW(_: *const u16, _: u32, _: usize, _: u32, _: usize, _: u32) -> u64 {
    SetLastError(error::FILE_NOT_FOUND);
    u64::MAX
}
