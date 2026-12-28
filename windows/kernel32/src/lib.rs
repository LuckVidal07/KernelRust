//! `kernel32.dll` do Fusao, sobre a nossa `ntdll.dll`. Segue a documentação pública
//! da Microsoft. Cobre programas de console; o que falta devolve o
//! erro que o Windows usaria, ou nem é exportado.
#![no_std]
#![allow(non_snake_case)]
// Funções exportadas seguem os contratos publicados do Windows.
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod console;
mod exceptions;
mod fiber;
mod file;
mod io;
mod locale;
mod mapping;
mod memory;
mod module;
mod process;
mod regional;
mod resource;
mod shlwapi;
mod sync;
mod system;
mod text;
mod time;

use alloc::alloc::{GlobalAlloc, Layout};
use apoio::teb;
use ntabi::{CURRENT_PROCESS, CURRENT_THREAD, params, peb, status, teb as teb_at};

apoio::no_cxx!();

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
        pub fn FusaoRam(out: *mut [u64; 2]) -> u32;
        pub fn RtlVerifyVersionInfo(info: *const u32, fields: u32, mask: u64) -> u32;
        pub fn NtQueryPerformanceCounter(counter: *mut u64, frequency: *mut u64) -> u32;
        pub fn NtClose(h: u64) -> u32;
        pub fn NtCreateFile(
            out: *mut u64,
            access: u32,
            object: *const [usize; 6],
            iosb: *mut [u64; 2],
            size: *const u64,
            attributes: u32,
            share: u32,
            disposition: u32,
            options: u32,
            ea: usize,
            ea_len: u32,
        ) -> u32;
        pub fn NtQueryInformationFile(h: u64, iosb: *mut [u64; 2], out: *mut u8, len: u32, class: u32) -> u32;
        pub fn NtSetInformationFile(h: u64, iosb: *mut [u64; 2], data: *const u8, len: u32, class: u32) -> u32;
        pub fn NtQueryDirectoryFile(
            h: u64,
            event: u64,
            apc: u64,
            context: u64,
            iosb: *mut [u64; 2],
            out: *mut u8,
            len: u32,
            class: u32,
            single: u8,
            pattern: *const [usize; 2],
            restart: u8,
        ) -> u32;
        pub fn NtQueryFullAttributesFile(object: *const [usize; 6], out: *mut u8) -> u32;
        pub fn NtQueryVolumeInformationFile(h: u64, iosb: *mut [u64; 2], out: *mut u8, len: u32, class: u32) -> u32;
        pub fn NtFlushBuffersFile(h: u64, iosb: *mut [u64; 2]) -> u32;
        pub fn NtDuplicateObject(
            source_process: u64,
            source: u64,
            target_process: u64,
            target: *mut u64,
            access: u32,
            attributes: u32,
            options: u32,
        ) -> u32;
        pub fn NtCreateThreadEx(
            out: *mut u64,
            access: u32,
            object: usize,
            process: u64,
            start: usize,
            argument: usize,
            flags: u32,
            zero_bits: usize,
            stack: usize,
            max_stack: usize,
            attributes: usize,
        ) -> u32;
        pub fn NtTerminateThread(thread: u64, status: u32) -> u32;
        pub fn NtResumeThread(thread: u64, count: *mut u32) -> u32;
        pub fn NtQueryInformationThread(thread: u64, class: u32, out: *mut u8, len: u32, done: *mut u32) -> u32;
        pub fn NtWaitForSingleObject(h: u64, alertable: u8, deadline: *const i64) -> u32;
        pub fn NtWaitForMultipleObjects(n: u32, h: *const u64, any: u32, alertable: u8, deadline: *const i64) -> u32;
        pub fn NtCreateEvent(out: *mut u64, access: u32, object: usize, kind: u32, set: u8) -> u32;
        pub fn NtSetEvent(h: u64, old: *mut i32) -> u32;
        pub fn NtResetEvent(h: u64, old: *mut i32) -> u32;
        pub fn NtCreateMutant(out: *mut u64, access: u32, object: usize, owned: u8) -> u32;
        pub fn NtReleaseMutant(h: u64, old: *mut i32) -> u32;
        pub fn NtCreateSemaphore(out: *mut u64, access: u32, object: usize, count: i32, max: i32) -> u32;
        pub fn NtReleaseSemaphore(h: u64, count: i32, old: *mut i32) -> u32;
        pub fn NtCreateIoCompletion(out: *mut u64, access: u32, object: usize, threads: u32) -> u32;
        pub fn NtSetIoCompletion(port: u64, key: usize, context: usize, status: u32, bytes: usize) -> u32;
        pub fn NtRemoveIoCompletionEx(
            port: u64,
            out: *mut [usize; 4],
            cap: u32,
            count: *mut u32,
            deadline: *const i64,
            alertable: u8,
        ) -> u32;
        pub fn NtFsControlFile(
            file: u64,
            event: u64,
            routine: usize,
            context: usize,
            iosb: *mut [u64; 2],
            code: u32,
            input: usize,
            input_len: u32,
            output: *mut u8,
            output_len: u32,
        ) -> u32;
        pub fn NtTerminateJobObject(job: u64, code: u32) -> u32;
        pub fn FusaoCreateProcess(out: *mut [u64; 3], new: *const ntabi::NewProcess) -> u32;
        pub fn FusaoOpenProcess(out: *mut u64, id: u32, inherit: u32) -> u32;
        pub fn FusaoQueryProcess(process: u64, out: *mut [u32; 3]) -> u32;
        pub fn FusaoOpenNamed(out: *mut u64, object: *const [usize; 6], kind: u32) -> u32;
        pub fn FusaoHandleFlags(h: u64, mask: u32, values: u32, old: *mut u32) -> u32;
        pub fn FusaoCreatePipe(read: *mut u64, write: *mut u64, inherit: u32) -> u32;
        pub fn FusaoCreateNamedPipe(out: *mut u64, object: *const [usize; 6], open: u32, pipe: u32, max: u32) -> u32;
        pub fn FusaoWaitPipe(object: *const [usize; 6], deadline: *const i64) -> u32;
        pub fn FusaoCancelIo(h: u64, iosb: usize, own: u32) -> u32;
        pub fn FusaoBarrier() -> u32;
        pub fn FusaoAffinity(thread: u64, mask: u64, out: *mut [u64; 3]) -> u32;
        pub fn FusaoWaitIo(iosb: usize, deadline: *const i64) -> u32;
        pub fn FusaoCreateJob(out: *mut u64, object: *const [usize; 6]) -> u32;
        pub fn FusaoAssignJob(job: u64, process: u64, query: u32) -> u32;
        pub fn FusaoSetJob(job: u64, class: u32, data: *const u8, len: u32) -> u32;
        pub fn FusaoQueryJob(job: u64, class: u32, out: *mut u8, len: u32, done: *mut u32) -> u32;
        pub fn FusaoQueueApc(thread: u64, routine: usize, context: usize) -> u32;
        pub fn FusaoNextApc(out: *mut [usize; 3]) -> u32;
        pub fn NtCreateSection(
            out: *mut u64,
            access: u32,
            object: usize,
            size: *const u64,
            protect: u32,
            options: u32,
            file: u64,
        ) -> u32;
        pub fn NtMapViewOfSection(
            section: u64,
            process: u64,
            base: *mut usize,
            zero_bits: usize,
            commit: usize,
            offset: *const i64,
            len: *mut usize,
            inherit: u32,
            options: u32,
            protect: u32,
        ) -> u32;
        pub fn NtUnmapViewOfSection(process: u64, base: usize) -> u32;
        pub fn NtFlushVirtualMemory(process: u64, base: *mut usize, len: *mut usize, iosb: *mut [u64; 2]) -> u32;
        pub fn FusaoCreateTimer(out: *mut u64, kind: u32, object: *const [usize; 6]) -> u32;
        pub fn FusaoSetTimer(timer: u64, due: *const i64, period: u32, old: *mut u32) -> u32;
        pub fn FusaoConsoleMode(mode: u32) -> u32;
        pub fn RtlExitUserThread(code: u32) -> !;
        pub fn FusaoClearTebField(offset: usize);
        pub fn FusaoFlsAlloc(cleanup: usize) -> u32;
        pub fn FusaoFlsFree(i: u32) -> i32;
        pub fn FusaoDllFolder(slot: u32, path: *const u8, len: usize) -> u32;
        pub fn FusaoSwapFls(save: *mut usize, load: *const usize);
        pub fn FusaoFinishFls(values: *mut usize);
        pub fn FusaoFlsField(i: u32) -> *mut usize;
        pub fn RtlExitUserProcess(code: u32) -> !;
        pub fn RtlNtStatusToDosError(status: u32) -> u32;
        pub fn RtlAllocateHeap(heap: usize, flags: u32, size: usize) -> *mut u8;
        pub fn RtlFreeHeap(heap: usize, flags: u32, p: *mut u8) -> u32;
        pub fn RtlReAllocateHeap(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
        pub fn RtlSizeHeap(heap: usize, flags: u32, p: *mut u8) -> usize;
        pub fn RtlRaiseException(record: *mut apoio::seh::Record);
        pub fn FusaoSetUnhandledFilter(f: usize) -> usize;
        pub fn FusaoUnhandledFilter() -> usize;
        pub fn FusaoConsoleSize(out: *mut u32) -> u32;
        pub fn FusaoLoadDll(name: *const u8, len: usize, base: *mut usize) -> u32;
        pub fn FusaoFindDll(name: *const u8, len: usize) -> usize;
        pub fn FusaoModuleOf(at: usize, base: *mut usize, out: *mut u8, cap: usize) -> usize;
        pub fn FusaoFindExport(base: usize, name: *const u8, len: usize, ordinal: u16) -> usize;
    }
}

mod error {
    pub const INVALID_FUNCTION: u32 = 1;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const SHARING_VIOLATION: u32 = 32;
    pub const NOT_SUPPORTED: u32 = 50;
    pub const BAD_NETPATH: u32 = 53;
    pub const FILE_EXISTS: u32 = 80;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const INSUFFICIENT_BUFFER: u32 = 122;
    pub const MOD_NOT_FOUND: u32 = 126;
    pub const PROC_NOT_FOUND: u32 = 127;
    pub const NEGATIVE_SEEK: u32 = 131;
    pub const ALREADY_EXISTS: u32 = 183;
    pub const ENVVAR_NOT_FOUND: u32 = 203;
    pub const FILENAME_EXCED_RANGE: u32 = 206;
    pub const TIMEOUT: u32 = 1460;
    pub const MORE_DATA: u32 = 234;
    pub const DIRECTORY: u32 = 267;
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
pub extern "system" fn GetCurrentProcess() -> u64 {
    CURRENT_PROCESS
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThread() -> u64 {
    CURRENT_THREAD
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessId() -> u32 {
    teb(teb_at::PROCESS_ID) as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadId() -> u32 {
    teb(teb_at::THREAD_ID) as u32
}

/// Núcleos do processador.
fn processors() -> u32 {
    // SAFETY: o PEB vive tanto quanto o processo.
    unsafe { ((teb(teb_at::PEB) + peb::PROCESSORS) as *const u32).read() }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetActiveProcessorCount(group: u16) -> u32 {
    if group == 0 || group == u16::MAX { processors() } else { fail(error::INVALID_PARAMETER) as u32 }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMaximumProcessorCount(group: u16) -> u32 {
    GetActiveProcessorCount(group)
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
        out.add(24).cast::<u64>().write(u64::MAX >> (64 - processors().clamp(1, 64)));
        out.add(32).cast::<u32>().write(processors());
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

#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> *mut u16 {
    parameter_text(params::COMMAND_LINE)
}

/// Memória dinâmica das nossas próprias funções, no heap do processo.
struct ProcessHeap;
// SAFETY: o heap devolve blocos exclusivos, alinhados a 16 bytes; pedidos com
// alinhamento maior são recusados.
unsafe impl GlobalAlloc for ProcessHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 {
            return core::ptr::null_mut();
        }
        // SAFETY: chamada simples.
        unsafe { nt::RtlAllocateHeap(memory::GetProcessHeap(), 0, layout.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { nt::RtlFreeHeap(memory::GetProcessHeap(), 0, p) };
    }
}
#[global_allocator]
static HEAP: ProcessHeap = ProcessHeap;
