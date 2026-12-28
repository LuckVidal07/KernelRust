//! Apoio aos programas Windows de exemplo: só a `kernel32`, sem biblioteca padrão.
#![no_std]

pub use core::arch::asm;
use core::fmt::Write;
use core::sync::atomic::{AtomicU64, AtomicUsize};

pub const STD_INPUT: u32 = -10i32 as u32;
pub const STD_OUTPUT: u32 = -11i32 as u32;
pub const STD_ERROR: u32 = -12i32 as u32;

apoio::no_cxx!();

/// Área para uma `CRITICAL_SECTION`, de 40 bytes no Windows de 64 bits.
#[repr(C)]
pub struct Section(pub [AtomicU64; 5]);

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn GetStdHandle(which: u32) -> usize;
    pub fn WriteConsoleW(h: usize, text: *const u16, len: u32, done: *mut u32, r: usize) -> i32;
    pub fn GetCommandLineW() -> *const u16;
    pub fn GetCurrentProcessId() -> u32;
    pub fn GetLastError() -> u32;
    pub fn GetProcessHeap() -> usize;
    pub fn HeapAlloc(heap: usize, flags: u32, size: usize) -> *mut u8;
    pub fn HeapReAlloc(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
    pub fn HeapFree(heap: usize, flags: u32, p: *mut u8) -> i32;
    pub fn VirtualAlloc(at: *mut u8, size: usize, kind: u32, protect: u32) -> *mut u8;
    pub fn VirtualProtect(at: *mut u8, size: usize, protect: u32, old: *mut u32) -> i32;
    pub fn VirtualFree(at: *mut u8, size: usize, kind: u32) -> i32;
    pub fn GetModuleHandleW(name: *const u16) -> usize;
    pub fn LoadLibraryA(name: *const u8) -> usize;
    pub fn GetProcAddress(module: usize, name: *const u8) -> usize;
    pub fn GetTickCount64() -> u64;
    pub fn GetSystemTimeAsFileTime(out: *mut u64);
    pub fn Sleep(ms: u32);
    pub fn TlsAlloc() -> u32;
    pub fn TlsSetValue(i: u32, v: usize) -> i32;
    pub fn TlsGetValue(i: u32) -> usize;
    pub fn CreateFileW(p: *const u16, a: u32, s: u32, sec: usize, d: u32, f: u32, t: usize) -> usize;
    pub fn ReadFile(h: usize, buf: *mut u8, len: u32, done: *mut u32, over: usize) -> i32;
    pub fn WriteFile(h: usize, buf: *const u8, len: u32, done: *mut u32, over: usize) -> i32;
    pub fn CloseHandle(h: usize) -> i32;
    pub fn SetFilePointerEx(h: usize, distance: i64, new: *mut i64, method: u32) -> i32;
    pub fn SetEndOfFile(h: usize) -> i32;
    pub fn GetFileSizeEx(h: usize, out: *mut i64) -> i32;
    pub fn GetFileAttributesW(p: *const u16) -> u32;
    pub fn CreateDirectoryW(p: *const u16, security: usize) -> i32;
    pub fn RemoveDirectoryW(p: *const u16) -> i32;
    pub fn DeleteFileW(p: *const u16) -> i32;
    pub fn CopyFileW(from: *const u16, to: *const u16, only_new: i32) -> i32;
    pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    pub fn FindFirstFileW(p: *const u16, out: *mut u8) -> usize;
    pub fn FindNextFileW(h: usize, out: *mut u8) -> i32;
    pub fn FindClose(h: usize) -> i32;
    pub fn GetSystemInfo(out: *mut u64);
    pub fn GetCurrentThread() -> usize;
    pub fn GetCurrentProcess() -> usize;
    pub fn GetCurrentProcessorNumber() -> u32;
    pub fn SetThreadAffinityMask(thread: usize, mask: usize) -> usize;
    pub fn GetProcessAffinityMask(process: usize, mask: *mut usize, system: *mut usize) -> i32;
    pub fn FlushProcessWriteBuffers();
    pub fn CreateThread(
        security: usize,
        stack: usize,
        start: extern "system" fn(usize) -> u32,
        value: usize,
        flags: u32,
        id: *mut u32,
    ) -> usize;
    pub fn GetExitCodeThread(h: usize, out: *mut u32) -> i32;
    pub fn WaitForSingleObject(h: usize, ms: u32) -> u32;
    pub fn WaitForMultipleObjects(n: u32, handles: *const usize, all: i32, ms: u32) -> u32;
    pub fn CreateEventW(security: usize, manual: i32, set: i32, name: *const u16) -> usize;
    pub fn SetEvent(h: usize) -> i32;
    pub fn ResetEvent(h: usize) -> i32;
    pub fn CreateMutexW(security: usize, owned: i32, name: *const u16) -> usize;
    pub fn ReleaseMutex(h: usize) -> i32;
    pub fn CreateSemaphoreW(security: usize, count: i32, max: i32, name: *const u16) -> usize;
    pub fn ReleaseSemaphore(h: usize, count: i32, old: *mut i32) -> i32;
    pub fn InitializeCriticalSection(cs: *const Section);
    pub fn EnterCriticalSection(cs: *const Section);
    pub fn LeaveCriticalSection(cs: *const Section);
    pub fn DeleteCriticalSection(cs: *const Section);
    pub fn AcquireSRWLockExclusive(lock: *const AtomicUsize);
    pub fn ReleaseSRWLockExclusive(lock: *const AtomicUsize);
    pub fn SleepConditionVariableSRW(cv: *const AtomicUsize, lock: *const AtomicUsize, ms: u32, flags: u32) -> i32;
    pub fn WakeAllConditionVariable(cv: *const AtomicUsize);
    pub fn SetStdHandle(which: u32, h: usize) -> i32;
    pub fn ExitProcess(code: u32) -> !;
    pub fn CreatePipe(read: *mut usize, write: *mut usize, security: usize, size: u32) -> i32;
    pub fn CreateProcessW(
        name: *const u16,
        line: *const u16,
        process: usize,
        thread: usize,
        inherit: i32,
        flags: u32,
        variables: usize,
        folder: *const u16,
        startup: *const [usize; 13],
        out: *mut [usize; 3],
    ) -> i32;
    pub fn OpenProcess(access: u32, inherit: i32, id: u32) -> usize;
    pub fn TerminateProcess(h: usize, code: u32) -> i32;
    pub fn ResumeThread(h: usize) -> u32;
    pub fn SetHandleInformation(h: usize, mask: u32, flags: u32) -> i32;
    pub fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> usize;
    pub fn CreateFileMappingW(h: usize, security: usize, protect: u32, high: u32, low: u32, name: *const u16) -> usize;
    pub fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> usize;
    pub fn MapViewOfFile(h: usize, access: u32, high: u32, low: u32, len: usize) -> *mut u8;
    pub fn UnmapViewOfFile(at: *const u8) -> i32;
    pub fn CreateJobObjectW(security: usize, name: *const u16) -> usize;
    pub fn SetInformationJobObject(h: usize, class: u32, info: *const u8, len: u32) -> i32;
    pub fn AssignProcessToJobObject(job: usize, process: usize) -> i32;
    pub fn CreateWaitableTimerW(security: usize, manual: i32, name: *const u16) -> usize;
    pub fn SetWaitableTimer(h: usize, due: *const i64, ms: i32, routine: usize, data: usize, resume: i32) -> i32;
    pub fn CancelWaitableTimer(h: usize) -> i32;
    pub fn CreateNamedPipeW(
        name: *const u16,
        open: u32,
        mode: u32,
        max: u32,
        out: u32,
        input: u32,
        ms: u32,
        security: usize,
    ) -> usize;
    pub fn CreateIoCompletionPort(file: usize, port: usize, key: usize, threads: u32) -> usize;
    pub fn GetQueuedCompletionStatus(
        port: usize,
        n: *mut u32,
        key: *mut usize,
        over: *mut *mut [usize; 4],
        ms: u32,
    ) -> i32;
    pub fn GetExitCodeProcess(h: usize, out: *mut u32) -> i32;
    pub fn GetModuleFileNameW(base: usize, out: *mut u16, cap: u32) -> u32;
    pub fn GetFullPathNameW(name: *const u16, cap: u32, out: *mut u16, part: usize) -> u32;
    pub fn GetCurrentDirectoryW(cap: u32, out: *mut u16) -> u32;
    pub fn SetCurrentDirectoryW(name: *const u16) -> i32;
    pub fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32;
    pub fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    pub fn GetEnvironmentStringsW() -> *mut u16;
    pub fn FreeEnvironmentStringsW(p: *mut u16) -> i32;
    pub fn GetLocalTime(out: *mut [u16; 8]);
    pub fn FileTimeToLocalFileTime(t: *const u64, out: *mut u64) -> i32;
    pub fn FileTimeToSystemTime(t: *const u64, out: *mut [u16; 8]) -> i32;
}

/// Memória dos programas que usam `alloc`, no heap do processo.
struct Heap;
// SAFETY: o heap devolve blocos exclusivos, alinhados a 16 bytes; pedidos com alinhamento
// maior são recusados.
unsafe impl core::alloc::GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        if layout.align() > 16 {
            return core::ptr::null_mut();
        }
        // SAFETY: chamada simples.
        unsafe { HeapAlloc(GetProcessHeap(), 0, layout.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: core::alloc::Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { HeapFree(GetProcessHeap(), 0, p) };
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

pub struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let mut buf = [0u16; 128];
        let mut n = 0;
        let flush = |b: &[u16]| {
            let mut done = 0;
            // SAFETY: área válida.
            unsafe { WriteConsoleW(GetStdHandle(STD_OUTPUT), b.as_ptr(), b.len() as u32, &mut done, 0) };
        };
        for u in s.encode_utf16() {
            if n == buf.len() {
                flush(&buf);
                n = 0;
            }
            buf[n] = u;
            n += 1;
        }
        flush(&buf[..n]);
        Ok(())
    }
}

#[macro_export]
macro_rules! println {
    ($($t:tt)*) => {{
        use core::fmt::Write;
        let _ = write!($crate::Console, "{}\r\n", format_args!($($t)*));
    }};
}

/// Tudo que vem depois do nome do programa na linha de comando.
pub fn arguments() -> &'static [u16] {
    // SAFETY: texto terminado em zero, válido até o fim do processo.
    let line = unsafe { apoio::wstr(GetCommandLineW()) };
    // Um nome com espaços vem entre aspas.
    let end = if line.first() == Some(&34) { &line[1..] } else { line };
    let stop = if end.len() < line.len() { 34 } else { 32 };
    let at = end.iter().position(|&c| c == stop).map_or(line.len(), |p| p + 1 + (line.len() - end.len()));
    let rest = &line[at.min(line.len())..];
    &rest[rest.iter().take_while(|&&c| c == 32).count()..]
}

/// Mostra UTF-16 sem alocar.
pub struct Wide(pub &'static [u16]);
impl core::fmt::Display for Wide {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        char::decode_utf16(self.0.iter().copied()).try_for_each(|c| f.write_char(c.unwrap_or('?')))
    }
}
