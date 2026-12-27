//! `ntdll.dll` do Fusao: chamadas ao kernel, ligação de DLLs e memória dinâmica.
//! O comportamento segue a documentação da Microsoft e a do projeto Wine.
#![no_std]
#![allow(non_snake_case)]
// Funções exportadas seguem os contratos publicados do Windows.
#![allow(clippy::missing_safety_doc)]

mod heap;
mod loader;

use apoio::teb;
use core::arch::naked_asm;
use ntabi::{CURRENT_PROCESS, Call, STDERR, VERSION, status, teb as teb_at};

macro_rules! calls {
    ($($name:ident = $call:ident ( $($arg:ident : $t:ty),* );)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg: $t),*) -> u32 {
            naked_asm!("mov r10, rcx", "mov eax, {n}", "syscall", "ret", n = const Call::$call as u32)
        }
    )*};
}

calls! {
    NtTerminateProcess = TerminateProcess(process: u64, status: u32);
    NtWriteFile = WriteFile(file: u64, event: u64, apc: u64, context: u64, iosb: *mut [u64; 2],
        buffer: *const u8, len: u32, offset: *const i64, key: *const u32);
    NtReadFile = ReadFile(file: u64, event: u64, apc: u64, context: u64, iosb: *mut [u64; 2],
        buffer: *mut u8, len: u32, offset: *const i64, key: *const u32);
    NtAllocateVirtualMemory = AllocateVirtualMemory(process: u64, base: *mut usize, zero_bits: usize,
        size: *mut usize, kind: u32, protect: u32);
    NtFreeVirtualMemory = FreeVirtualMemory(process: u64, base: *mut usize, size: *mut usize, kind: u32);
    NtProtectVirtualMemory = ProtectVirtualMemory(process: u64, base: *mut usize, size: *mut usize,
        protect: u32, old: *mut u32);
    NtQueryVirtualMemory = QueryVirtualMemory(process: u64, addr: usize, class: u32, out: *mut u8,
        len: usize, returned: *mut usize);
    NtDelayExecution = DelayExecution(alertable: u8, interval: *const i64);
    NtYieldExecution = YieldExecution();
    NtQuerySystemTime = QuerySystemTime(out: *mut u64);
    NtQueryPerformanceCounter = QueryPerformanceCounter(counter: *mut u64, frequency: *mut u64);
    FusaoMapImage = MapImage(name: *const u8, len: usize, base: *mut usize);
    FusaoRandom = Random(buffer: *mut u8, len: usize);
    FusaoConsoleSize = ConsoleSize(out: *mut u32);
}

fn peb() -> *mut u8 {
    teb(teb_at::PEB) as *mut u8
}

/// Mensagem do sistema para o usuário, pela saída de erro.
fn message(parts: &[&[u8]]) {
    for p in parts {
        let mut iosb = [0; 2];
        let nul = core::ptr::null();
        // SAFETY: ponteiros válidos durante a chamada.
        unsafe { NtWriteFile(STDERR, 0, 0, 0, &mut iosb, p.as_ptr(), p.len() as u32, nul, nul.cast()) };
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserProcess(code: u32) -> ! {
    loader::shutdown();
    // SAFETY: encerra o próprio processo.
    unsafe { NtTerminateProcess(CURRENT_PROCESS, code) };
    apoio::fail_fast()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(s: u32) -> u32 {
    match s {
        status::SUCCESS => 0,
        status::ACCESS_VIOLATION => 998,
        status::INVALID_HANDLE => 6,
        status::INVALID_PARAMETER => 87,
        status::NO_MEMORY => 8,
        status::CONFLICTING_ADDRESSES => 487,
        status::ACCESS_DENIED => 5,
        status::OBJECT_NAME_NOT_FOUND => 2,
        status::INVALID_IMAGE_FORMAT => 193,
        status::DLL_NOT_FOUND => 126,
        status::ENTRYPOINT_NOT_FOUND => 127,
        status::NOT_SUPPORTED => 50,
        status::NOT_IMPLEMENTED => 1,
        _ => 317,
    }
}

/// `info` aponta para RTL_OSVERSIONINFOW.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlGetVersion(info: *mut u32) -> u32 {
    let (major, minor, build) = VERSION;
    for (i, v) in [major, minor, build.into(), 2].into_iter().enumerate() {
        // SAFETY: contrato da função.
        unsafe { info.add(1 + i).write(v) };
    }
    status::SUCCESS
}
