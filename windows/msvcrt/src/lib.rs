//! As bibliotecas C do Windows em uma só DLL: a `msvcrt`, que programas do MinGW usam, e a
//! `ucrtbase` e a `vcruntime140`, dos programas atuais do Visual C++.
#![no_std]
#![allow(non_snake_case, non_upper_case_globals, suspicious_runtime_symbol_definitions)]
// Funções exportadas seguem os contratos do C.
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod complex;
mod cxx;
mod cxx4;
mod cxxlib;
mod environment;
mod files;
mod format;
mod io;
mod math;
mod process;
mod rtti;
mod scan;
mod start;
mod string;
mod threads;
mod time;
mod wide;

use apoio::lock::Section;
use apoio::{Global, teb};
use core::ptr::null_mut;
use ntabi::teb as teb_at;

mod k32 {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn RaiseException(code: u32, flags: u32, count: u32, args: *const usize);
        pub fn __C_specific_handler(
            r: *mut apoio::seh::Record,
            frame: u64,
            c: *mut apoio::seh::Context,
            d: *mut apoio::seh::Dispatcher,
        ) -> i32;
        pub fn RtlPcToFileHeader(pc: u64, image: *mut u64) -> u64;
        pub fn RtlUnwindEx(
            target: u64,
            ip: u64,
            record: *mut apoio::seh::Record,
            value: u64,
            context: *mut apoio::seh::Context,
            history: usize,
        );
        pub fn GetProcessHeap() -> usize;
        pub fn HeapAlloc(heap: usize, flags: u32, size: usize) -> *mut u8;
        pub fn HeapReAlloc(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
        pub fn HeapFree(heap: usize, flags: u32, p: *mut u8) -> i32;
        pub fn GetStdHandle(which: u32) -> u64;
        pub fn WriteFile(h: u64, buf: *const u8, len: u32, done: *mut u32, o: *mut u64) -> i32;
        pub fn ReadFile(h: u64, buf: *mut u8, len: u32, done: *mut u32, o: *mut u64) -> i32;
        pub fn GetLastError() -> u32;
        pub fn AcquireSRWLockExclusive(lock: *mut usize);
        pub fn TryAcquireSRWLockExclusive(lock: *mut usize) -> u8;
        pub fn ReleaseSRWLockExclusive(lock: *mut usize);
        pub fn SleepConditionVariableSRW(c: *mut usize, lock: *mut usize, ms: u32, flags: u32) -> i32;
        pub fn WakeConditionVariable(c: *mut usize);
        pub fn WakeAllConditionVariable(c: *mut usize);
        pub fn SwitchToThread() -> i32;
        pub fn Sleep(ms: u32);
        pub fn GetCurrentThreadId() -> u32;
        pub fn WaitForSingleObject(h: u64, ms: u32) -> u32;
        pub fn GetExitCodeThread(h: u64, out: *mut u32) -> i32;
        pub fn QueryPerformanceCounter(out: *mut i64) -> i32;
        pub fn QueryPerformanceFrequency(out: *mut i64) -> i32;
        pub fn GetActiveProcessorCount(group: u16) -> u32;
        pub fn GetFileSizeEx(h: u64, out: *mut i64) -> i32;
        pub fn SetFileTime(h: u64, created: *const u64, accessed: *const u64, written: *const u64) -> i32;
        pub fn SetStdHandle(which: u32, h: u64) -> i32;
        pub fn DuplicateHandle(from: u64, h: u64, to: u64, out: *mut u64, a: u32, i: i32, o: u32) -> i32;
        pub fn GetCurrentProcessId() -> u32;
        pub fn GetCurrentDirectoryW(cap: u32, out: *mut u16) -> u32;
        pub fn FindFirstFileW(p: *const u16, out: *mut u8) -> u64;
        pub fn FindNextFileW(h: u64, out: *mut u8) -> i32;
        pub fn GetCommandLineW() -> *mut u16;
        pub fn GetEnvironmentStringsW() -> *mut u16;
        pub fn FreeEnvironmentStringsW(p: *mut u16) -> i32;
        pub fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
        pub fn HeapSize(heap: usize, flags: u32, p: *mut u8) -> usize;
        pub fn UnhandledExceptionFilter(p: *const apoio::seh::Pointers) -> i32;
        pub fn GetFileType(h: u64) -> u32;
        pub fn CloseHandle(h: u64) -> i32;
        pub fn FlushFileBuffers(h: u64) -> i32;
        pub fn SetEndOfFile(h: u64) -> i32;
        pub fn SetFilePointerEx(h: u64, distance: i64, new: *mut u64, method: u32) -> i32;
        pub fn CreateFileA(p: *const u8, a: u32, s: u32, sec: usize, how: u32, f: u32, t: u64) -> u64;
        pub fn CreateFileW(p: *const u16, a: u32, s: u32, sec: usize, how: u32, f: u32, t: u64) -> u64;
        pub fn DeleteFileA(p: *const u8) -> i32;
        pub fn DeleteFileW(p: *const u16) -> i32;
        pub fn CreateDirectoryA(p: *const u8, sec: usize) -> i32;
        pub fn CreateDirectoryW(p: *const u16, sec: usize) -> i32;
        pub fn RemoveDirectoryA(p: *const u8) -> i32;
        pub fn RemoveDirectoryW(p: *const u16) -> i32;
        pub fn SetCurrentDirectoryA(p: *const u8) -> i32;
        pub fn SetCurrentDirectoryW(p: *const u16) -> i32;
        pub fn GetFullPathNameA(p: *const u8, cap: u32, out: *mut u8, part: *mut *mut u8) -> u32;
        pub fn GetFullPathNameW(p: *const u16, cap: u32, out: *mut u16, part: *mut *mut u16) -> u32;
        pub fn GetCurrentDirectoryA(cap: u32, out: *mut u8) -> u32;
        pub fn MoveFileExA(from: *const u8, to: *const u8, flags: u32) -> i32;
        pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        pub fn GetFileAttributesA(p: *const u8) -> u32;
        pub fn GetFileAttributesW(p: *const u16) -> u32;
        pub fn GetFileAttributesExA(p: *const u8, level: u32, out: *mut u8) -> i32;
        pub fn GetFileAttributesExW(p: *const u16, level: u32, out: *mut u8) -> i32;
        pub fn GetFileInformationByHandle(h: u64, out: *mut u8) -> i32;
        pub fn FindFirstFileA(p: *const u8, out: *mut u8) -> u64;
        pub fn FindNextFileA(h: u64, out: *mut u8) -> i32;
        pub fn FindClose(h: u64) -> i32;
        pub fn GetCommandLineA() -> *mut u8;
        pub fn GetTickCount64() -> u64;
        pub fn GetSystemTimeAsFileTime(out: *mut u64);
        pub fn CreatePipe(read: *mut u64, write: *mut u64, security: usize, size: u32) -> i32;
        pub fn CreateProcessW(
            name: *const u16,
            line: *const u16,
            process: usize,
            thread: usize,
            inherit: i32,
            flags: u32,
            variables: *const u16,
            folder: *const u16,
            startup: *const [u64; 13],
            out: *mut [u64; 3],
        ) -> i32;
        pub fn GetExitCodeProcess(h: u64, out: *mut u32) -> i32;
        pub fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32;
        pub fn ExitProcess(code: u32) -> !;
        pub fn ExitThread(code: u32) -> !;
        pub fn CreateThread(sec: usize, stack: usize, f: usize, arg: usize, flags: u32, id: *mut u32) -> u64;
    }
}

const EBADF: i32 = 9;
const EINVAL: i32 = 22;
const ENOENT: i32 = 2;
const ENOMEM: i32 = 12;

fn thread_field<T>(offset: usize) -> *mut T {
    (teb(teb_at::SELF) + offset) as *mut T
}

fn set_errno(v: i32) {
    // SAFETY: campo do TEB desta thread.
    unsafe { _errno().write(v) }
}

#[unsafe(no_mangle)]
pub extern "C" fn _errno() -> *mut i32 {
    thread_field(teb_at::ERRNO)
}

fn or_enomem(p: *mut u8) -> *mut u8 {
    if p.is_null() {
        set_errno(ENOMEM);
    }
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn malloc(size: usize) -> *mut u8 {
    // SAFETY: chamada simples.
    or_enomem(unsafe { k32::HeapAlloc(k32::GetProcessHeap(), 0, size) })
}
#[unsafe(no_mangle)]
pub extern "C" fn calloc(n: usize, size: usize) -> *mut u8 {
    let Some(total) = n.checked_mul(size) else { return or_enomem(null_mut()) };
    // SAFETY: idem.
    or_enomem(unsafe { k32::HeapAlloc(k32::GetProcessHeap(), 8, total) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn realloc(p: *mut u8, size: usize) -> *mut u8 {
    if p.is_null() {
        return malloc(size);
    }
    // SAFETY: contrato da função.
    unsafe {
        if size == 0 {
            free(p);
            return null_mut();
        }
        or_enomem(k32::HeapReAlloc(k32::GetProcessHeap(), 0, p, size))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free(p: *mut u8) {
    // SAFETY: idem.
    if !p.is_null() && unsafe { k32::HeapFree(k32::GetProcessHeap(), 0, p) } == 0 {
        // Ponteiro inválido ou já liberado: seguir corromperia a memória.
        apoio::fail_fast();
    }
}

/// `time_t` de 64 bits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _time64(out: *mut i64) -> i64 {
    let mut t = 0u64;
    // SAFETY: variável local.
    unsafe { k32::GetSystemTimeAsFileTime(&mut t) };
    let s = (t / 10_000_000) as i64 - 11_644_473_600;
    if !out.is_null() {
        // SAFETY: contrato da função.
        unsafe { out.write(s) };
    }
    s
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn time(out: *mut i64) -> i64 {
    // SAFETY: idem.
    unsafe { _time64(out) }
}
/// Milissegundos desde o início do sistema; `CLOCKS_PER_SEC` é 1000.
#[unsafe(no_mangle)]
pub extern "C" fn clock() -> i32 {
    // SAFETY: sem argumentos.
    unsafe { k32::GetTickCount64() as i32 }
}

/// Semente de `rand`, uma por thread, que começa em 1.
#[unsafe(no_mangle)]
pub extern "C" fn srand(seed: u32) {
    // SAFETY: campo do TEB desta thread.
    unsafe { thread_field::<u32>(teb_at::SEED).write(seed) }
}
/// Gerador congruente com `RAND_MAX` de 32767, como o do Windows.
#[unsafe(no_mangle)]
pub extern "C" fn rand() -> i32 {
    // SAFETY: idem.
    let s = unsafe { &mut *thread_field::<u32>(teb_at::SEED) };
    *s = s.wrapping_mul(214_013).wrapping_add(2_531_011);
    (*s >> 16 & 0x7fff) as i32
}

type Compare = unsafe extern "C" fn(*const u8, *const u8) -> i32;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn qsort(base: *mut u8, n: usize, size: usize, cmp: Compare) {
    // SAFETY: contrato da função.
    unsafe { sort(base, n, size, |a, b| cmp(a, b)) }
}
/// Heapsort: sem memória extra e sem pior caso quadrático.
unsafe fn sort(base: *mut u8, n: usize, size: usize, cmp: impl Fn(*const u8, *const u8) -> i32) {
    // SAFETY: contrato da função; todos os índices ficam abaixo de `n`.
    let at = |i: usize| unsafe { base.add(i * size) };
    let sift = |mut root: usize, end: usize| {
        while root * 2 + 1 < end {
            let mut child = root * 2 + 1;
            // SAFETY: idem.
            unsafe {
                if child + 1 < end && cmp(at(child), at(child + 1)) < 0 {
                    child += 1;
                }
                if cmp(at(root), at(child)) >= 0 {
                    return;
                }
                core::ptr::swap_nonoverlapping(at(root), at(child), size);
            }
            root = child;
        }
    };
    if size == 0 {
        return;
    }
    for i in (0..n / 2).rev() {
        sift(i, n);
    }
    for end in (1..n).rev() {
        // SAFETY: idem; `end` nunca é zero.
        unsafe { core::ptr::swap_nonoverlapping(at(0), at(end), size) };
        sift(0, end);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bsearch(key: *const u8, base: *const u8, n: usize, size: usize, cmp: Compare) -> *const u8 {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        // SAFETY: contrato da função.
        let (p, c) = unsafe {
            let p = base.add(mid * size);
            (p, cmp(key, p))
        };
        match c {
            0 => return p,
            c if c < 0 => hi = mid,
            _ => lo = mid + 1,
        }
    }
    core::ptr::null()
}

/// Como `qsort`, com um argumento a mais para a comparação.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn qsort_s(
    base: *mut u8,
    n: usize,
    size: usize,
    cmp: unsafe extern "C" fn(usize, *const u8, *const u8) -> i32,
    context: usize,
) {
    // SAFETY: contrato da função.
    unsafe { sort(base, n, size, |a, b| cmp(context, a, b)) }
}

/// Memória do próprio Rust.
struct Heap;
// SAFETY: `malloc` devolve blocos exclusivos, alinhados a 16 bytes; pedidos com alinhamento
// maior são recusados.
unsafe impl core::alloc::GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        if l.align() > 16 { null_mut() } else { malloc(l.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: core::alloc::Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { free(p) }
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _msize(p: *mut u8) -> usize {
    // SAFETY: contrato da função.
    unsafe { k32::HeapSize(k32::GetProcessHeap(), 0, p) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _expand(p: *mut u8, size: usize) -> *mut u8 {
    // SAFETY: idem; 0x10 proíbe mudar de lugar.
    unsafe { k32::HeapReAlloc(k32::GetProcessHeap(), 0x10, p, size) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _recalloc(p: *mut u8, n: usize, size: usize) -> *mut u8 {
    let Some(total) = n.checked_mul(size) else { return or_enomem(null_mut()) };
    // SAFETY: idem.
    unsafe {
        let old = if p.is_null() { 0 } else { _msize(p) };
        let new = realloc(p, total);
        if !new.is_null() && total > old {
            new.add(old).write_bytes(0, total - old);
        }
        new
    }
}
/// O bloco real fica anotado logo antes do endereço alinhado.
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_malloc(size: usize, align: usize) -> *mut u8 {
    if !align.is_power_of_two() {
        set_errno(EINVAL);
        return null_mut();
    }
    let align = align.max(16);
    let Some(total) = size.checked_add(align + 16) else { return or_enomem(null_mut()) };
    let p = malloc(total);
    if p.is_null() {
        return p;
    }
    // SAFETY: cabe no bloco, que tem `align + 16` bytes a mais.
    unsafe {
        let at = p.add(16).map_addr(|a| a.next_multiple_of(align));
        at.cast::<[usize; 2]>().sub(1).write([p.addr(), size]);
        at
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _aligned_free(p: *mut u8) {
    if !p.is_null() {
        // SAFETY: veio de `_aligned_malloc`.
        unsafe { free(p.cast::<[usize; 2]>().sub(1).read()[0] as *mut u8) };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _aligned_realloc(p: *mut u8, size: usize, align: usize) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        if size == 0 {
            _aligned_free(p);
            return null_mut();
        }
        let new = _aligned_malloc(size, align);
        if !new.is_null() && !p.is_null() {
            let old = p.cast::<[usize; 2]>().sub(1).read()[1];
            new.copy_from_nonoverlapping(p, old.min(size));
            _aligned_free(p);
        }
        new
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _heapmin() -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn _heapchk() -> i32 {
    -2 // _HEAPOK
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_heap_handle() -> usize {
    // SAFETY: sem argumentos.
    unsafe { k32::GetProcessHeap() }
}

type NewHandler = unsafe extern "C" fn(usize) -> i32;
static NEW_HANDLER: AtomicUsize = AtomicUsize::new(0);
static NEW_MODE: AtomicUsize = AtomicUsize::new(0);
use core::sync::atomic::{AtomicUsize, Ordering};
/// O que o programa quer tentar quando falta memória; zero se nada.
#[unsafe(no_mangle)]
pub extern "C" fn _callnewh(size: usize) -> i32 {
    // SAFETY: função registrada pelo programa.
    let f = unsafe { core::mem::transmute::<usize, Option<NewHandler>>(NEW_HANDLER.load(Ordering::Relaxed)) };
    if let Some(f) = f {
        return i32::from(unsafe { f(size) } != 0);
    }
    // SAFETY: idem. Este só retorna se for para tentar de novo.
    let f = unsafe { core::mem::transmute::<usize, Option<extern "C" fn()>>(STD_HANDLER.load(Ordering::Relaxed)) };
    f.map_or(0, |f| {
        f();
        1
    })
}
static STD_HANDLER: AtomicUsize = AtomicUsize::new(0);
/// `std::set_new_handler`.
#[unsafe(export_name = "?set_new_handler@std@@YAP6AXXZP6AXXZ@Z")]
pub extern "C" fn std_set_new_handler(f: usize) -> usize {
    STD_HANDLER.swap(f, Ordering::Relaxed)
}
/// `std::get_new_handler`.
#[unsafe(export_name = "?get_new_handler@std@@YAP6AXXZXZ")]
pub extern "C" fn std_get_new_handler() -> usize {
    STD_HANDLER.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn _set_new_handler(f: usize) -> usize {
    NEW_HANDLER.swap(f, Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_handler() -> usize {
    NEW_HANDLER.load(Ordering::Relaxed)
}
/// Um estouro de pilha encerra o programa: nunca há o que recompor.
#[unsafe(no_mangle)]
pub extern "C" fn _resetstkoflw() -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn _set_new_mode(mode: i32) -> i32 {
    NEW_MODE.swap(mode as usize, Ordering::Relaxed) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_mode() -> i32 {
    NEW_MODE.load(Ordering::Relaxed) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rand_s(out: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let mut b = [0u8; 4];
        if FusaoRandom(b.as_mut_ptr(), 4) != 0 {
            return EINVAL;
        }
        out.write(u32::from_le_bytes(b));
    }
    0
}
#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn FusaoRandom(buffer: *mut u8, len: usize) -> u32;
}

/// Código do Windows do último erro, guardado como `errno`.
#[unsafe(no_mangle)]
pub extern "C" fn __doserrno() -> *mut u32 {
    thread_field(teb_at::LAST_ERROR)
}
#[unsafe(no_mangle)]
pub extern "C" fn _set_errno(v: i32) -> i32 {
    set_errno(v);
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _get_errno(out: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(_errno().read()) };
    0
}
