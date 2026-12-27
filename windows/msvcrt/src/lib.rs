//! `msvcrt.dll` do Fusao: a biblioteca C que programas compilados com MinGW usam.
//! Cobre console, arquivos, memória, textos e início do programa.
#![no_std]
#![allow(non_snake_case, non_upper_case_globals, suspicious_runtime_symbol_definitions)]
// Funções exportadas seguem os contratos do C.
#![allow(clippy::missing_safety_doc)]

mod cxx;
mod files;
mod format;
mod io;
mod start;
mod string;
mod threads;

use apoio::lock::Section;
use apoio::{Global, teb};
use core::ptr::null_mut;
use ntabi::teb as teb_at;

mod k32 {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn RaiseException(code: u32, flags: u32, count: u32, args: *const usize);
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

/// Heapsort: sem memória extra e sem pior caso quadrático.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn qsort(base: *mut u8, n: usize, size: usize, cmp: Compare) {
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
