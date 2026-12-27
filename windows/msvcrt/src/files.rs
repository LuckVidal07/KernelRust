//! Pastas e nomes de arquivos.

use crate::io::{_get_osfhandle, failed};
use crate::*;
use apoio::cstr;

fn result(ok: i32) -> i32 {
    if ok != 0 {
        return 0;
    }
    failed();
    -1
}

macro_rules! simple {
    ($($name:ident, $wide:ident = $a:ident, $w:ident ($($extra:expr),*);)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(p: *const u8) -> i32 {
            // SAFETY: contrato da função.
            result(unsafe { k32::$a(p $(, $extra)*) })
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $wide(p: *const u16) -> i32 {
            // SAFETY: idem.
            result(unsafe { k32::$w(p $(, $extra)*) })
        }
    )*};
}
simple! {
    remove, _wremove = DeleteFileA, DeleteFileW();
    _unlink, _wunlink = DeleteFileA, DeleteFileW();
    _mkdir, _wmkdir = CreateDirectoryA, CreateDirectoryW(0);
    _rmdir, _wrmdir = RemoveDirectoryA, RemoveDirectoryW();
    _chdir, _wchdir = SetCurrentDirectoryA, SetCurrentDirectoryW();
}

/// Como no Windows, falha se o destino já existir.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rename(from: *const u8, to: *const u8) -> i32 {
    // SAFETY: contrato da função.
    result(unsafe { k32::MoveFileExA(from, to, 2) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wrename(from: *const u16, to: *const u16) -> i32 {
    // SAFETY: idem.
    result(unsafe { k32::MoveFileExW(from, to, 2) })
}
/// Todos os arquivos podem ser lidos e gravados: só importa se existe.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _access(p: *const u8, _mode: i32) -> i32 {
    // SAFETY: idem.
    result(i32::from(unsafe { k32::GetFileAttributesA(p) } != u32::MAX))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _waccess(p: *const u16, _mode: i32) -> i32 {
    // SAFETY: idem.
    result(i32::from(unsafe { k32::GetFileAttributesW(p) } != u32::MAX))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _getcwd(out: *mut u8, cap: i32) -> *mut u8 {
    // SAFETY: contrato da função; a primeira chamada só mede.
    unsafe {
        let need = k32::GetCurrentDirectoryA(0, null_mut());
        let (p, cap) = if out.is_null() {
            let cap = need.max(cap.max(0) as u32);
            (malloc(cap as usize), cap)
        } else {
            (out, cap.max(0) as u32)
        };
        if cap < need {
            set_errno(34); // ERANGE
            return null_mut();
        }
        if !p.is_null() {
            k32::GetCurrentDirectoryA(cap, p);
        }
        p
    }
}

macro_rules! full_path {
    ($($name:ident = $full:ident, $char:ty, $dot:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(out: *mut $char, p: *const $char, cap: usize) -> *mut $char {
            // SAFETY: contrato da função; `cap` conta caracteres, e a primeira chamada
            // só mede.
            unsafe {
                let p = if p.is_null() || p.read() == 0 { $dot.as_ptr() } else { p };
                let need = k32::$full(p, 0, null_mut(), null_mut()) as usize;
                let (out, cap) = if out.is_null() { (malloc(need * size_of::<$char>()).cast(), need) } else { (out, cap) };
                if need == 0 || need > cap || out.is_null() {
                    set_errno(34); // ERANGE
                    return null_mut();
                }
                k32::$full(p, cap as u32, out, null_mut());
                out
            }
        }
    )*};
}
full_path! {
    _fullpath = GetFullPathNameA, u8, b".\0";
    _wfullpath = GetFullPathNameW, u16, [b'.' as u16, 0];
}

fn unix(t: u64) -> i64 {
    if t == 0 { 0 } else { (t / 10_000_000) as i64 - 11_644_473_600 }
}

/// `struct _stat64`, a partir de atributos, horas (criação, acesso, escrita) e tamanho.
unsafe fn fill(out: *mut u8, attributes: u32, times: [u64; 3], size: u64) {
    let mode: u16 = if attributes & 0x10 != 0 { 0o40777 } else { 0o100_666 };
    // SAFETY: contrato de quem chama: 56 bytes alinhados a 8.
    unsafe {
        out.write_bytes(0, 56);
        out.cast::<u32>().write(2); // disco C:
        out.add(6).cast::<u16>().write(mode);
        out.add(8).cast::<u16>().write(1);
        out.add(16).cast::<u32>().write(2);
        out.add(24).cast::<u64>().write(size);
        for (at, t) in [(32, times[1]), (40, times[2]), (48, times[0])] {
            out.add(at).cast::<i64>().write(unix(t));
        }
    }
}
fn pair(b: &[u32], at: usize) -> u64 {
    u64::from(b[at + 1]) << 32 | u64::from(b[at])
}
unsafe fn from_attributes(ok: i32, b: &[u32; 9], out: *mut u8) -> i32 {
    if ok != 0 {
        // SAFETY: contrato de quem chama.
        unsafe { fill(out, b[0], [pair(b, 1), pair(b, 3), pair(b, 5)], u64::from(b[7]) << 32 | u64::from(b[8])) };
    }
    result(ok)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _stat64(p: *const u8, out: *mut u8) -> i32 {
    let mut b = [0u32; 9];
    // SAFETY: contrato da função.
    unsafe { from_attributes(k32::GetFileAttributesExA(p, 0, b.as_mut_ptr().cast()), &b, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wstat64(p: *const u16, out: *mut u8) -> i32 {
    let mut b = [0u32; 9];
    // SAFETY: idem.
    unsafe { from_attributes(k32::GetFileAttributesExW(p, 0, b.as_mut_ptr().cast()), &b, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _fstat64(fd: i32, out: *mut u8) -> i32 {
    let h = _get_osfhandle(fd);
    if h == -1 {
        return -1;
    }
    let mut b = [0u32; 13];
    // SAFETY: idem.
    unsafe {
        if k32::GetFileType(h as u64) == 2 {
            fill(out, 0, [0; 3], 0);
            out.add(6).cast::<u16>().write(0o20666); // dispositivo de caracteres
            return 0;
        }
        let ok = k32::GetFileInformationByHandle(h as u64, b.as_mut_ptr().cast());
        if ok != 0 {
            fill(out, b[0], [pair(&b, 1), pair(&b, 3), pair(&b, 5)], u64::from(b[8]) << 32 | u64::from(b[9]));
        }
        result(ok)
    }
}

/// `struct __finddata64_t` a partir de WIN32_FIND_DATAA.
unsafe fn found(b: &[u32; 80], out: *mut u8) {
    // SAFETY: contrato de quem chama: 304 bytes alinhados a 8.
    unsafe {
        out.write_bytes(0, 304);
        out.cast::<u32>().write(b[0]);
        for (at, t) in [(8, pair(b, 1)), (16, pair(b, 3)), (24, pair(b, 5))] {
            out.add(at).cast::<i64>().write(unix(t));
        }
        out.add(32).cast::<u64>().write(u64::from(b[7]) << 32 | u64::from(b[8]));
        let name = cstr(b.as_ptr().cast::<u8>().add(44));
        out.add(40).copy_from_nonoverlapping(name.as_ptr(), name.len());
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _findfirst64(pattern: *const u8, out: *mut u8) -> i64 {
    let mut b = [0u32; 80];
    // SAFETY: contrato da função.
    unsafe {
        let h = k32::FindFirstFileA(pattern, b.as_mut_ptr().cast());
        if h == u64::MAX {
            failed();
        } else {
            found(&b, out);
        }
        h as i64
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _findnext64(h: i64, out: *mut u8) -> i32 {
    let mut b = [0u32; 80];
    // SAFETY: idem.
    unsafe {
        let ok = k32::FindNextFileA(h as u64, b.as_mut_ptr().cast());
        if ok != 0 {
            found(&b, out);
        }
        result(ok)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _findclose(h: i64) -> i32 {
    // SAFETY: idem.
    result(unsafe { k32::FindClose(h as u64) })
}
