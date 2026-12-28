//! Pastas e nomes de arquivos.

use crate::io::{_get_osfhandle, failed};
use crate::*;
use apoio::{cstr, wstr};

const ERANGE: i32 = 34;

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

macro_rules! current_folder {
    ($($name:ident = $get:ident, $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(out: *mut $t, cap: i32) -> *mut $t {
            // SAFETY: contrato da função; a primeira chamada só mede.
            unsafe {
                let need = k32::$get(0, null_mut());
                let (p, cap) = if out.is_null() {
                    let cap = need.max(cap.max(0) as u32);
                    (malloc(cap as usize * size_of::<$t>()).cast(), cap)
                } else {
                    (out, cap.max(0) as u32)
                };
                if cap < need {
                    set_errno(ERANGE);
                    return null_mut();
                }
                if !p.is_null() {
                    k32::$get(cap, p);
                }
                p
            }
        }
    )*};
}
current_folder! {
    _getcwd = GetCurrentDirectoryA, u8;
    _wgetcwd = GetCurrentDirectoryW, u16;
}
/// Só há o disco C.
#[unsafe(no_mangle)]
pub extern "C" fn _getdrive() -> i32 {
    3
}
#[unsafe(no_mangle)]
pub extern "C" fn _chdrive(drive: i32) -> i32 {
    result((drive == 3).into())
}
#[unsafe(no_mangle)]
pub extern "C" fn _getdrives() -> u32 {
    1 << 2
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
                    set_errno(ERANGE);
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

fn pair(b: &[u32], at: usize) -> u64 {
    u64::from(b[at + 1]) << 32 | u64::from(b[at])
}

/// O que as estruturas `_stat*` contam.
struct Info {
    mode: u16,
    size: u64,
    /// Acesso, escrita e criação.
    times: [i64; 3],
}
impl Info {
    /// Horas na ordem do Windows: criação, acesso e escrita.
    fn new(attributes: u32, times: [u64; 3], size: u64) -> Self {
        let mode = if attributes & 0x10 != 0 { 0o40777 } else { 0o100_666 };
        Self { mode, size, times: [times[1], times[2], times[0]].map(unix) }
    }
    fn attributes(ok: i32, b: &[u32; 9]) -> Result<Self, i32> {
        if ok == 0 {
            return Err(result(0));
        }
        Ok(Self::new(b[0], [pair(b, 1), pair(b, 3), pair(b, 5)], u64::from(b[7]) << 32 | u64::from(b[8])))
    }
    unsafe fn narrow(p: *const u8) -> Result<Self, i32> {
        let mut b = [0u32; 9];
        // SAFETY: contrato de quem chama.
        Self::attributes(unsafe { k32::GetFileAttributesExA(p, 0, b.as_mut_ptr().cast()) }, &b)
    }
    unsafe fn wide(p: *const u16) -> Result<Self, i32> {
        let mut b = [0u32; 9];
        // SAFETY: idem.
        Self::attributes(unsafe { k32::GetFileAttributesExW(p, 0, b.as_mut_ptr().cast()) }, &b)
    }
    fn descriptor(fd: i32) -> Result<Self, i32> {
        let h = _get_osfhandle(fd);
        if h == -1 {
            return Err(-1);
        }
        let mut b = [0u32; 13];
        // SAFETY: área local do tamanho da estrutura.
        unsafe {
            match k32::GetFileType(h as u64) {
                2 => return Ok(Self { mode: 0o20666, size: 0, times: [0; 3] }), // dispositivo de caracteres
                3 => return Ok(Self { mode: 0o10666, size: 0, times: [0; 3] }), // cano
                _ => {}
            }
            if k32::GetFileInformationByHandle(h as u64, b.as_mut_ptr().cast()) == 0 {
                return Err(result(0));
            }
        }
        Ok(Self::new(b[0], [pair(&b, 1), pair(&b, 3), pair(&b, 5)], u64::from(b[8]) << 32 | u64::from(b[9])))
    }
    /// Início comum das quatro estruturas; `len` é o tamanho de cada uma.
    unsafe fn header(&self, out: *mut u8, len: usize) {
        // SAFETY: contrato de quem chama.
        unsafe {
            out.write_bytes(0, len);
            out.cast::<u32>().write(2); // disco C:
            out.add(6).cast::<u16>().write(self.mode);
            out.add(8).cast::<u16>().write(1);
            out.add(16).cast::<u32>().write(2);
        }
    }
}

macro_rules! stats {
    ($($stat:ident, $wide:ident, $descriptor:ident: $len:literal, $size:ty = $at:literal, $time:ty = $times:literal;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $stat(p: *const u8, out: *mut u8) -> i32 {
            // SAFETY: contrato da função.
            unsafe { Info::narrow(p).map_or_else(|e| e, |i| i.$stat(out)) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $wide(p: *const u16, out: *mut u8) -> i32 {
            // SAFETY: idem.
            unsafe { Info::wide(p).map_or_else(|e| e, |i| i.$stat(out)) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $descriptor(fd: i32, out: *mut u8) -> i32 {
            // SAFETY: idem.
            unsafe { Info::descriptor(fd).map_or_else(|e| e, |i| i.$stat(out)) }
        }
        impl Info {
            unsafe fn $stat(&self, out: *mut u8) -> i32 {
                let Ok(size) = <$size>::try_from(self.size) else {
                    set_errno(132); // EOVERFLOW
                    return -1;
                };
                // SAFETY: a estrutura tem este tamanho e estas posições.
                unsafe {
                    self.header(out, $len);
                    out.add($at).cast::<$size>().write(size);
                    for (i, t) in self.times.iter().enumerate() {
                        out.add($times).cast::<$time>().add(i).write(*t as $time);
                    }
                }
                0
            }
        }
    )*};
}
stats! {
    _stat64, _wstat64, _fstat64: 56, i64 = 24, i64 = 32;
    _stat64i32, _wstat64i32, _fstat64i32: 48, i32 = 20, i64 = 24;
    _stat32i64, _wstat32i64, _fstat32i64: 48, i64 = 24, i32 = 32;
    _stat32, _wstat32, _fstat32: 36, i32 = 20, i32 = 24;
}

/// Procura em pastas. As estruturas variam no tipo do nome e no do tamanho, e o nome vem
/// logo depois do tamanho.
macro_rules! finders {
    ($($first:ident, $next:ident: $t:ty = $find:ident, $find_next:ident, $text:ident, $size:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $first(pattern: *const $t, out: *mut u8) -> i64 {
            let mut b = [0u32; 148];
            // SAFETY: contrato da função.
            unsafe {
                let h = k32::$find(pattern, b.as_mut_ptr().cast());
                if h == u64::MAX {
                    failed();
                } else {
                    write_found::<$t, $size>(&b, $text(b.as_ptr().cast::<$t>().byte_add(44)), out);
                }
                h as i64
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $next(h: i64, out: *mut u8) -> i32 {
            let mut b = [0u32; 148];
            // SAFETY: idem.
            unsafe {
                let ok = k32::$find_next(h as u64, b.as_mut_ptr().cast());
                if ok != 0 {
                    write_found::<$t, $size>(&b, $text(b.as_ptr().cast::<$t>().byte_add(44)), out);
                }
                result(ok)
            }
        }
    )*};
}
finders! {
    _findfirst64, _findnext64: u8 = FindFirstFileA, FindNextFileA, cstr, u64;
    _findfirst64i32, _findnext64i32: u8 = FindFirstFileA, FindNextFileA, cstr, u32;
    _wfindfirst64, _wfindnext64: u16 = FindFirstFileW, FindNextFileW, wstr, u64;
    _wfindfirst64i32, _wfindnext64i32: u16 = FindFirstFileW, FindNextFileW, wstr, u32;
}
trait Size: Copy {
    fn of(v: u64) -> Self;
}
impl Size for u64 {
    fn of(v: u64) -> u64 {
        v
    }
}
impl Size for u32 {
    fn of(v: u64) -> u32 {
        v as u32
    }
}
unsafe fn write_found<T: Copy + Default, S: Size>(b: &[u32], name: &[T], out: *mut u8) {
    // SAFETY: contrato de quem chama; o nome cabe, com o terminador, em 260.
    unsafe {
        out.cast::<u64>().write(b[0].into());
        for (at, t) in [(8, pair(b, 1)), (16, pair(b, 3)), (24, pair(b, 5))] {
            out.add(at).cast::<i64>().write(unix(t));
        }
        out.add(32).cast::<S>().write(S::of(u64::from(b[7]) << 32 | u64::from(b[8])));
        let to = out.add(32 + size_of::<S>()).cast::<T>();
        to.copy_from_nonoverlapping(name.as_ptr(), name.len());
        to.add(name.len()).write(T::default());
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _findclose(h: i64) -> i32 {
    // SAFETY: idem.
    result(unsafe { k32::FindClose(h as u64) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _access_s(p: *const u8, mode: i32) -> i32 {
    // SAFETY: contrato da função.
    if unsafe { _access(p, mode) } == 0 { 0 } else { unsafe { _errno().read() } }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _waccess_s(p: *const u16, mode: i32) -> i32 {
    // SAFETY: idem.
    if unsafe { _waccess(p, mode) } == 0 { 0 } else { unsafe { _errno().read() } }
}
/// O disco não guarda a proibição de gravar: pedi-la é um erro.
fn permission(found: i32, mode: i32) -> i32 {
    if found == 0 && mode & 0o200 == 0 {
        set_errno(EACCES);
        return -1;
    }
    found
}
const EACCES: i32 = 13;
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _chmod(p: *const u8, mode: i32) -> i32 {
    // SAFETY: idem.
    permission(unsafe { _access(p, 0) }, mode)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wchmod(p: *const u16, mode: i32) -> i32 {
    // SAFETY: idem.
    permission(unsafe { _waccess(p, 0) }, mode)
}
static MASK: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
/// Guardada, mas sem efeito, pelo mesmo motivo.
#[unsafe(no_mangle)]
pub extern "C" fn _umask(mask: i32) -> i32 {
    MASK.swap(mask, core::sync::atomic::Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _umask_s(mask: i32, old: *mut i32) -> i32 {
    // SAFETY: idem.
    unsafe { old.write(_umask(mask)) };
    0
}

/// Troca as horas de acesso e escrita; nulo é agora.
unsafe fn touch(h: u64, times: *const [i64; 2]) -> i32 {
    // SAFETY: contrato de quem chama.
    unsafe {
        let mut now = 0;
        k32::GetSystemTimeAsFileTime(&mut now);
        let to = |t: i64| (t.saturating_add(11_644_473_600) as u64).wrapping_mul(10_000_000);
        let [accessed, written] = if times.is_null() { [now; 2] } else { times.read().map(to) };
        result(k32::SetFileTime(h, core::ptr::null(), &accessed, &written))
    }
}
macro_rules! touches {
    ($($name:ident = $open:ident, $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(p: *const $t, times: *const [i64; 2]) -> i32 {
            const WRITE_ATTRIBUTES: u32 = 0x100;
            // SAFETY: contrato da função.
            unsafe {
                let h = k32::$open(p, WRITE_ATTRIBUTES, 7, 0, 3, 0x200_0000, 0);
                if h == u64::MAX {
                    return result(0);
                }
                let r = touch(h, times);
                k32::CloseHandle(h);
                r
            }
        }
    )*};
}
touches! {
    _utime64 = CreateFileA, u8;
    _wutime64 = CreateFileW, u16;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _futime64(fd: i32, times: *const [i64; 2]) -> i32 {
    let h = _get_osfhandle(fd);
    // SAFETY: idem.
    if h == -1 { -1 } else { unsafe { touch(h as u64, times) } }
}

// ---- partes de um caminho ----

/// Disco, pasta, nome e extensão, cada um com sua pontuação.
fn parts<T: Copy + From<u8> + PartialEq>(p: &[T]) -> [&[T]; 4] {
    let is = |c: T, set: &[u8]| set.iter().any(|&s| c == T::from(s));
    let drive = if p.len() >= 2 && is(p[1], b":") { 2 } else { 0 };
    let (drive, rest) = p.split_at(drive);
    let (folder, name) = rest.split_at(rest.iter().rposition(|&c| is(c, b"\\/")).map_or(0, |i| i + 1));
    let (name, extension) = name.split_at(name.iter().rposition(|&c| is(c, b".")).unwrap_or(name.len()));
    [drive, folder, name, extension]
}
unsafe fn put<T: Copy + Default>(out: *mut T, cap: usize, text: &[T]) -> bool {
    if out.is_null() {
        return true;
    }
    if text.len() >= cap {
        return false;
    }
    // SAFETY: cabe em `cap`, dado por quem chama.
    unsafe {
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
        out.add(text.len()).write(T::default());
    }
    true
}
unsafe fn join<T: Copy + Default + From<u8> + PartialEq>(out: *mut T, cap: usize, parts: [&[T]; 4]) -> i32 {
    let [drive, folder, name, extension] = parts;
    let mut path = alloc::vec::Vec::new();
    if let Some(&letter) = drive.first() {
        path.extend([letter, b':'.into()]);
    }
    path.extend(folder);
    if folder.last().is_some_and(|&c| c != T::from(b'\\') && c != T::from(b'/')) {
        path.push(b'\\'.into());
    }
    path.extend(name);
    if extension.first().is_some_and(|&c| c != T::from(b'.')) {
        path.push(b'.'.into());
    }
    path.extend(extension);
    // SAFETY: contrato de quem chama.
    unsafe {
        if put(out, cap, &path) {
            return 0;
        }
        if cap > 0 {
            out.write(T::default());
        }
    }
    set_errno(ERANGE);
    ERANGE
}
macro_rules! path_parts {
    ($($split:ident, $split_safe:ident, $make:ident, $make_safe:ident = $t:ty, $text:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $split(p: *const $t, d: *mut $t, f: *mut $t, n: *mut $t, e: *mut $t) {
            // SAFETY: contrato da função: áreas de 260.
            unsafe { $split_safe(p, d, 3, f, 256, n, 256, e, 256) };
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $split_safe(
            p: *const $t, d: *mut $t, dn: usize, f: *mut $t, fnn: usize, n: *mut $t, nn: usize, e: *mut $t, en: usize,
        ) -> i32 {
            // SAFETY: idem.
            unsafe {
                let parts = parts($text(p));
                let all = [(d, dn), (f, fnn), (n, nn), (e, en)];
                if all.iter().zip(parts).all(|(&(out, cap), text)| put(out, cap, text)) {
                    return 0;
                }
                for (out, cap) in all {
                    if !out.is_null() && cap > 0 {
                        out.write(0);
                    }
                }
            }
            set_errno(ERANGE);
            ERANGE
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $make(out: *mut $t, d: *const $t, f: *const $t, n: *const $t, e: *const $t) {
            // SAFETY: idem.
            unsafe { $make_safe(out, 260, d, f, n, e) };
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $make_safe(
            out: *mut $t, cap: usize, d: *const $t, f: *const $t, n: *const $t, e: *const $t,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { join(out, cap, [$text(d), $text(f), $text(n), $text(e)]) }
        }
    )*};
}
path_parts! {
    _splitpath, _splitpath_s, _makepath, _makepath_s = u8, cstr;
    _wsplitpath, _wsplitpath_s, _wmakepath, _wmakepath_s = u16, wstr;
}
