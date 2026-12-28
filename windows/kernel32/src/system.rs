//! Versão, processos, listas e outras funções curtas. O que o Fusao ainda não faz devolve
//! erro, nunca um sucesso falso.

use crate::file::{copy_out, finish, full, narrow, widen};
use crate::*;
use alloc::vec::Vec;
use apoio::lock::Section;
use apoio::wstr;
use core::ptr::null_mut;
use ntabi::VERSION;

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}

// Uma falha: a função existe, mas o recurso ainda não.
/// `a * b / c`, arredondado, sem estourar no meio da conta.
#[unsafe(no_mangle)]
pub extern "system" fn MulDiv(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let (product, c) = (i64::from(a) * i64::from(b), i64::from(c));
    let half = if (product < 0) == (c < 0) { c / 2 } else { -c / 2 };
    i32::try_from((product + half) / c).unwrap_or(-1)
}
/// Na tomada e sem bateria.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemPowerStatus(out: *mut [u8; 12]) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write([1, 128, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255]) };
    1
}
constant! {
    EnumResourceNamesW(usize, usize, usize, isize) -> i32 = fail(1813);
    GetBinaryTypeW(usize, usize) -> i32 = fail(193);
    QueryDosDeviceW(usize, usize, u32) -> u32 = fail(error::NOT_SUPPORTED) as u32;
    FindNextVolumeW(u64, usize, u32) -> i32 = fail(18);
    FindVolumeClose(u64) -> i32 = fail(error::INVALID_HANDLE);
    FindFirstChangeNotificationW(usize, i32, u32) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    WriteConsoleInputW(u64, usize, u32, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateHardLinkA(usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateSymbolicLinkA(usize, usize, u32) -> u8 = fail(error::NOT_SUPPORTED) as u8;
    CreateHardLinkW(usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateSymbolicLinkW(usize, usize, u32) -> u8 = fail(error::NOT_SUPPORTED) as u8;
    ReadDirectoryChangesW(u64, usize, u32, i32, u32, usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    GetLogicalProcessorInformationEx(u32, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    K32GetProcessMemoryInfo(u64, usize, u32) -> i32 = fail(error::NOT_SUPPORTED);
    CreateToolhelp32Snapshot(u32, u32) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    Module32FirstW(u64, usize) -> i32 = fail(error::INVALID_HANDLE);
    Module32NextW(u64, usize) -> i32 = fail(error::INVALID_HANDLE);
    AttachConsole(u32) -> i32 = fail(error::INVALID_HANDLE);
    FindFirstVolumeW(usize, u32) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    // Os arquivos só têm o conteúdo principal.
    FindFirstStreamW(usize, u32, usize, u32) -> u64 = { fail(38); u64::MAX };
    FindNextStreamW(u64, usize) -> i32 = fail(38);
    GetProcessIoCounters(u64, usize) -> i32 = fail(error::NOT_SUPPORTED);
    Wow64DisableWow64FsRedirection(usize) -> i32 = fail(1);
    Wow64RevertWow64FsRedirection(usize) -> i32 = fail(1);
    CreateThreadpoolWork(usize, usize, usize) -> usize = fail(error::NOT_SUPPORTED) as usize;
}
// Respostas fixas, verdadeiras neste sistema.
constant! {
    GetActiveProcessorCount(u16) -> u32 = 1;
    GetMaximumProcessorCount(u16) -> u32 = 1;
    GetActiveProcessorGroupCount() -> u16 = 1;
    GetLargePageMinimum() -> usize = 0;
    // Os textos de 8 bits são sempre UTF-8.
    SetFileApisToOEM() -> () = ();
    SetFileApisToANSI() -> () = ();
    SetThreadLocale(u32) -> i32 = TRUE;
    GetVersion() -> u32 = VERSION.0 | VERSION.1 << 8 | u32::from(VERSION.2) << 16;
    SetProcessAffinityMask(u64, usize) -> i32 = TRUE;
    GetPriorityClass(u64) -> u32 = 0x20;
    SetPriorityClass(u64, u32) -> i32 = TRUE;
    SetThreadExecutionState(u32) -> u32 = 0x8000_0000;
    HeapSetInformation(usize, u32, usize, usize) -> i32 = TRUE;
    HeapCompact(usize, u32) -> usize = 0;
    SetDefaultDllDirectories(u32) -> i32 = TRUE;
    SetSearchPathMode(u32) -> i32 = TRUE;
    RtlCaptureStackBackTrace(u32, u32, usize, usize) -> u16 = 0;
    GetConsoleWindow() -> usize = 0;
    FlushInstructionCache(u64, usize, usize) -> i32 = TRUE;
    FlushProcessWriteBuffers() -> () = ();
    NeedCurrentDirectoryForExePathW(usize) -> i32 = TRUE;
}

static MODE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[unsafe(no_mangle)]
pub extern "system" fn SetErrorMode(mode: u32) -> u32 {
    MODE.swap(mode, core::sync::atomic::Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetErrorMode() -> u32 {
    MODE.load(core::sync::atomic::Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32 {
    let before = SetErrorMode(mode);
    if !old.is_null() {
        // SAFETY: contrato da função.
        unsafe { old.write(before) };
    }
    TRUE
}

/// OSVERSIONINFO(EX)W.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetVersionExW(out: *mut u32) -> i32 {
    // SAFETY: contrato da função: o primeiro campo diz o tamanho.
    unsafe {
        let size = out.read() as usize;
        if size < 276 {
            return fail(error::INSUFFICIENT_BUFFER);
        }
        out.cast::<u8>().add(4).write_bytes(0, size.min(284) - 4);
        for (i, v) in [VERSION.0, VERSION.1, VERSION.2.into(), 2].into_iter().enumerate() {
            out.add(i + 1).write(v);
        }
        if size >= 284 {
            out.cast::<u8>().add(282).write(1); // VER_NT_WORKSTATION
        }
    }
    TRUE
}

/// Três bits por campo comparado.
#[unsafe(no_mangle)]
pub extern "system" fn VerSetConditionMask(mask: u64, field: u32, condition: u8) -> u64 {
    match field {
        0 => mask,
        f => mask | u64::from(condition & 7) << (f.trailing_zeros() * 3),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VerifyVersionInfoW(info: *const u32, fields: u32, mask: u64) -> i32 {
    const MISMATCH: u32 = 1150;
    // SAFETY: contrato da função.
    if unsafe { nt::RtlVerifyVersionInfo(info, fields, mask) } == 0 { TRUE } else { fail(MISMATCH) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VerifyVersionInfoA(info: *const u32, fields: u32, mask: u64) -> i32 {
    // SAFETY: os campos usados têm a mesma posição nas duas versões.
    unsafe { VerifyVersionInfoW(info, fields, mask) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsWow64Process(_: u64, out: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(FALSE) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsWow64Process2(_: u64, process: *mut u16, native: *mut u16) -> i32 {
    // SAFETY: idem.
    unsafe {
        process.write(0);
        if !native.is_null() {
            native.write(0x8664);
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNumaHighestNodeNumber(out: *mut u32) -> i32 {
    // SAFETY: idem.
    unsafe { out.write(0) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNumaNodeProcessorMask(node: u8, out: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe { out.write((node == 0).into()) };
    TRUE
}

const COMPUTER: &str = "FUSAO";
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetComputerNameW(out: *mut u16, cap: *mut u32) -> i32 {
    let name: Vec<u16> = COMPUTER.encode_utf16().collect();
    // SAFETY: idem.
    unsafe {
        let n = copy_out(&name, out, cap.read());
        cap.write(n);
        if n as usize == name.len() { TRUE } else { fail(error::MORE_DATA) }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetComputerNameExW(_kind: u32, out: *mut u16, cap: *mut u32) -> i32 {
    // SAFETY: idem.
    unsafe { GetComputerNameW(out, cap) }
}

// ---- ponteiros e listas ----

/// O valor codificado só precisa ser devolvido por `DecodePointer`.
#[unsafe(no_mangle)]
pub extern "system" fn EncodePointer(p: usize) -> usize {
    p.rotate_left(17) ^ 0x5bd1_e995_9e37_79b9
}
#[unsafe(no_mangle)]
pub extern "system" fn DecodePointer(p: usize) -> usize {
    (p ^ 0x5bd1_e995_9e37_79b9).rotate_right(17)
}

/// SLIST_HEADER: aqui, a contagem e o primeiro item. Uma trava só para todas as listas.
#[repr(C, align(16))]
pub struct List {
    depth: u64,
    first: *mut Item,
}
#[repr(C)]
pub struct Item {
    next: *mut Item,
}
static LISTS: Section = Section::new();

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeSListHead(l: *mut List) {
    // SAFETY: contrato da função.
    unsafe { l.write(List { depth: 0, first: null_mut() }) };
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InterlockedPushEntrySList(l: *mut List, item: *mut Item) -> *mut Item {
    let _guard = LISTS.lock();
    // SAFETY: idem; trava presa.
    unsafe {
        let old = (*l).first;
        (*item).next = old;
        ((*l).first, (*l).depth) = (item, (*l).depth + 1);
        old
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InterlockedPopEntrySList(l: *mut List) -> *mut Item {
    let _guard = LISTS.lock();
    // SAFETY: idem.
    unsafe {
        let item = (*l).first;
        if !item.is_null() {
            ((*l).first, (*l).depth) = ((*item).next, (*l).depth - 1);
        }
        item
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InterlockedFlushSList(l: *mut List) -> *mut Item {
    let _guard = LISTS.lock();
    // SAFETY: idem.
    unsafe { l.replace(List { depth: 0, first: null_mut() }).first }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryDepthSList(l: *const List) -> u16 {
    let _guard = LISTS.lock();
    // SAFETY: idem.
    unsafe { (*l).depth as u16 }
}

// ---- arquivos ----

/// O kernel ainda não tem travas de faixas: dentro de um processo, nada impede; entre
/// processos, quem depende delas para se coordenar não está protegido.
#[unsafe(no_mangle)]
pub extern "system" fn LockFile(h: u64, _: u32, _: u32, _: u32, _: u32) -> i32 {
    file::device(h).map_or_else(fail, |_| TRUE)
}
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFile(h: u64, _: u32, _: u32, _: u32, _: u32) -> i32 {
    LockFile(h, 0, 0, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn LockFileEx(h: u64, _: u32, _: u32, _: u32, _: u32, _: usize) -> i32 {
    LockFile(h, 0, 0, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFileEx(h: u64, _: u32, _: u32, _: u32, _: usize) -> i32 {
    LockFile(h, 0, 0, 0, 0)
}

/// CREATEFILE2_EXTENDED_PARAMETERS: tamanho, atributos e opções.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFile2(
    name: *const u16,
    access: u32,
    share: u32,
    disposition: u32,
    extra: *const u32,
) -> u64 {
    // SAFETY: contrato da função.
    unsafe {
        let flags = if extra.is_null() { 0 } else { extra.add(1).read() | extra.add(2).read() };
        file::CreateFileW(name, access, share, 0, disposition, flags, 0)
    }
}
/// Abre de novo o mesmo arquivo, com outra posição.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReOpenFile(h: u64, access: u32, share: u32, flags: u32) -> u64 {
    let mut path = [0u16; 300];
    // SAFETY: área local com o tamanho informado.
    unsafe {
        let n = file::GetFinalPathNameByHandleW(h, path.as_mut_ptr(), 300, 0);
        if n == 0 || n >= 300 {
            return u64::MAX;
        }
        file::CreateFileW(path.as_ptr(), access, share, 0, 3, flags, 0)
    }
}

/// Os nomes longos e curtos são os mesmos. O arquivo precisa existir.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLongPathNameW(name: *const u16, out: *mut u16, cap: u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        if file::GetFileAttributesW(name) == u32::MAX {
            return 0;
        }
        // Cópia antes de escrever: `out` pode ser o próprio `name`.
        let text = wstr(name).to_vec();
        copy_out(&text, out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetShortPathNameW(name: *const u16, out: *mut u16, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { GetLongPathNameW(name, out, cap) }
}

/// Raiz do disco em que está o caminho.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetVolumePathNameW(name: *const u16, out: *mut u16, cap: u32) -> i32 {
    // SAFETY: idem.
    finish(full(unsafe { wstr(name) }).and_then(|p| {
        let root = [p[0], p[1], u16::from(b'\\')];
        // SAFETY: idem.
        if unsafe { copy_out(&root, out, cap) } == 3 { Ok(()) } else { Err(error::FILENAME_EXCED_RANGE) }
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLogicalDriveStringsW(cap: u32, out: *mut u16) -> u32 {
    if file::GetLogicalDrives() == 0 {
        return 0;
    }
    let text: Vec<u16> = "C:\\\0".encode_utf16().collect();
    // SAFETY: contrato da função.
    unsafe { copy_out(&text, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDiskFreeSpaceW(
    root: *const u16,
    sectors: *mut u32,
    bytes: *mut u32,
    free: *mut u32,
    total: *mut u32,
) -> i32 {
    const SECTORS: u64 = 8;
    let (mut all, mut left) = (0, 0);
    // SAFETY: contrato da função.
    unsafe {
        if file::GetDiskFreeSpaceExW(root, null_mut(), &mut all, &mut left) == 0 {
            return FALSE;
        }
        let units = |v: u64| u32::try_from(v / (SECTORS * 512)).unwrap_or(u32::MAX);
        for (p, v) in [(sectors, SECTORS as u32), (bytes, 512), (free, units(left)), (total, units(all))] {
            if !p.is_null() {
                p.write(v);
            }
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDiskFreeSpaceA(
    root: *const u8,
    sectors: *mut u32,
    bytes: *mut u32,
    free: *mut u32,
    total: *mut u32,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        let wide = widen(root);
        let root = if root.is_null() { core::ptr::null() } else { wide.as_ptr() };
        GetDiskFreeSpaceW(root, sectors, bytes, free, total)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowsDirectoryA(out: *mut u8, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { copy_out(br"C:\Windows", out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemDirectoryA(out: *mut u8, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { copy_out(br"C:\Windows\System32", out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFileAttributesA(name: *const u8, attributes: u32) -> i32 {
    // SAFETY: idem.
    unsafe { file::SetFileAttributesW(widen(name).as_ptr(), attributes) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindFirstFileExA(
    path: *const u8,
    _level: u32,
    out: *mut u8,
    _search: u32,
    _filter: usize,
    _flags: u32,
) -> u64 {
    // SAFETY: idem.
    unsafe { file::FindFirstFileA(path, out) }
}

/// Procura um arquivo em `path`, ou, sem ele, na pasta do programa, na atual e no PATH.
fn search(path: Option<&[u16]>, name: &[u16], suffix: &[u16]) -> Option<Vec<u16>> {
    let slash = |c: &u16| matches!(u8::try_from(*c), Ok(b'\\' | b'/'));
    let mut name = name.to_vec();
    if !name.contains(&u16::from(b'.')) {
        name.extend_from_slice(suffix);
    }
    let exists = |p: Vec<u16>| {
        let p = full(&p).ok()?;
        let z = [&p[..], &[0]].concat();
        // SAFETY: texto terminado em zero.
        (unsafe { file::GetFileAttributesW(z.as_ptr()) } != u32::MAX).then_some(p)
    };
    if name.iter().any(slash) || name.get(1) == Some(&u16::from(b':')) {
        return exists(name);
    }
    let mut folders = Vec::new();
    match path {
        Some(p) => folders.extend_from_slice(p),
        None => {
            // SAFETY: texto dos parâmetros do processo.
            let program = unsafe { wstr(parameter_text(params::IMAGE_PATH)) };
            folders.extend_from_slice(&program[..program.iter().rposition(slash).unwrap_or(0)]);
            folders.extend(";.;".encode_utf16());
            folders.extend(text::variable(&"PATH".encode_utf16().collect::<Vec<_>>()).unwrap_or_default());
        }
    }
    folders
        .split(|&c| c == u16::from(b';'))
        .filter(|f| !f.is_empty())
        .find_map(|f| exists([f, &[u16::from(b'\\')], &name[..]].concat()))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SearchPathW(
    path: *const u16,
    name: *const u16,
    suffix: *const u16,
    cap: u32,
    out: *mut u16,
    part: *mut *mut u16,
) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some(p) = search((!path.is_null()).then(|| wstr(path)), wstr(name), wstr(suffix)) else {
            return fail(error::FILE_NOT_FOUND) as u32;
        };
        let n = copy_out(&p, out, cap);
        if !part.is_null() && n as usize == p.len() {
            part.write(out.add(p.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |i| i + 1)));
        }
        n
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SearchPathA(
    path: *const u8,
    name: *const u8,
    suffix: *const u8,
    cap: u32,
    out: *mut u8,
    part: *mut *mut u8,
) -> u32 {
    // SAFETY: idem.
    unsafe {
        let (p, n, s) = (widen(path), widen(name), widen(suffix));
        let path = (!path.is_null()).then(|| &p[..p.len() - 1]);
        let Some(p) = search(path, &n[..n.len() - 1], &s[..s.len() - 1]) else {
            return fail(error::FILE_NOT_FOUND) as u32;
        };
        let p = narrow(&p);
        let n = copy_out(&p, out, cap);
        if !part.is_null() && n as usize == p.len() {
            part.write(out.add(p.iter().rposition(|&c| c == b'\\').map_or(0, |i| i + 1)));
        }
        n
    }
}

/// Depois da raiz (`C:\`, `\\servidor\pasta\` ou `\`), ou erro se não houver.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PathCchSkipRoot(p: *const u16, end: *mut *const u16) -> u32 {
    const INVALID: u32 = 0x8007_0057;
    // SAFETY: contrato da função.
    unsafe {
        let text = wstr(p);
        let at = |i: usize| text.get(i).and_then(|&c| u8::try_from(c).ok()).unwrap_or(0);
        let drive = |i: usize| at(i).is_ascii_alphabetic() && at(i + 1) == b':';
        let root = if text.starts_with(&[92, 92, 63, 92]) && drive(4) {
            6 + usize::from(at(6) == b'\\')
        } else if at(0) == b'\\' && at(1) == b'\\' {
            let mut parts = text.iter().enumerate().skip(2).filter(|c| *c.1 == 92);
            parts.next();
            parts.next().map_or(text.len(), |c| c.0 + 1)
        } else if drive(0) {
            2 + usize::from(at(2) == b'\\')
        } else {
            usize::from(at(0) == b'\\')
        };
        if root == 0 {
            return INVALID;
        }
        end.write(p.add(root));
    }
    0
}
/// Junta e simplifica dois caminhos; o segundo vale sozinho se for completo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PathCchCombineEx(
    out: *mut u16,
    cap: usize,
    a: *const u16,
    b: *const u16,
    _flags: u32,
) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        let (a, b) = (wstr(a), wstr(b));
        let slash = |c: Option<&u16>| c == Some(&92);
        let joined = if b.get(1) == Some(&58) || (slash(b.first()) && slash(b.get(1))) || a.is_empty() {
            b.to_vec()
        } else if slash(b.first()) {
            [&a[..a.len().min(2)], b].concat()
        } else {
            [a, if slash(a.last()) || b.is_empty() { &[] } else { &[92] }, b].concat()
        };
        let absolute = joined.get(1) == Some(&58) || slash(joined.first());
        let p = if absolute { full(&joined).unwrap_or(joined) } else { joined };
        if p.len() >= cap {
            return 0x8007_007a;
        }
        copy_out(&p, out, cap as u32);
    }
    0
}
/// Tira o último nome do caminho. Devolve 1 (S_FALSE) se só havia a raiz.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PathCchRemoveFileSpec(p: *mut u16, _cap: usize) -> u32 {
    // SAFETY: contrato da função; o texto só encolhe.
    unsafe {
        let text = wstr(p);
        let mut end = p.cast_const();
        let root = if PathCchSkipRoot(p, &mut end) == 0 { (end.addr() - p.addr()) / 2 } else { 0 };
        let keep = text.iter().rposition(|&c| c == 92).unwrap_or(0).max(root);
        if keep >= text.len() {
            return 1;
        }
        p.add(keep).write(0);
    }
    0
}

// ---- heap ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapValidate(heap: usize, flags: u32, p: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    (p.is_null() || unsafe { memory::HeapSize(heap, flags, p) } != usize::MAX).into()
}
/// HeapCompatibilityInformation: 2 é o heap de baixa fragmentação, o padrão.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapQueryInformation(
    _: usize,
    _: u32,
    out: *mut u32,
    len: usize,
    done: *mut usize,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        if !done.is_null() {
            done.write(4);
        }
        if len < 4 {
            return fail(error::INSUFFICIENT_BUFFER);
        }
        out.write(2);
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcessHeaps(cap: u32, out: *mut usize) -> u32 {
    if cap > 0 {
        // SAFETY: idem.
        unsafe { out.write(memory::GetProcessHeap()) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GlobalAlloc(flags: u32, size: usize) -> *mut u8 {
    // SAFETY: idem.
    unsafe { memory::LocalAlloc(flags, size) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GlobalFree(p: *mut u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe { memory::LocalFree(p) }
}
#[unsafe(no_mangle)]
pub extern "system" fn GlobalLock(p: *mut u8) -> *mut u8 {
    p
}
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnlock(_: *mut u8) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn DebugBreak() {
    // SAFETY: gera a exceção de ponto de parada, como no Windows.
    unsafe { core::arch::asm!("int3") }
}
/// Os blocos nunca se movem: o handle é o próprio endereço.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GlobalSize(p: *mut u8) -> usize {
    if p.is_null() {
        return 0;
    }
    // SAFETY: idem.
    match unsafe { memory::HeapSize(memory::GetProcessHeap(), 0, p) } {
        usize::MAX => 0,
        n => n,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GlobalReAlloc(p: *mut u8, size: usize, flags: u32) -> *mut u8 {
    const MODIFY: u32 = 0x80;
    if flags & MODIFY != 0 {
        return p;
    }
    // SAFETY: idem. GMEM_ZEROINIT (0x40) vira HEAP_ZERO_MEMORY (8).
    unsafe { memory::HeapReAlloc(memory::GetProcessHeap(), if flags & 0x40 != 0 { 8 } else { 0 }, p, size) }
}
#[unsafe(no_mangle)]
pub extern "system" fn GlobalHandle(p: *mut u8) -> *mut u8 {
    p
}
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFlags(_: *mut u8) -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn LocalLock(p: *mut u8) -> *mut u8 {
    p
}
#[unsafe(no_mangle)]
pub extern "system" fn LocalUnlock(_: *mut u8) -> i32 {
    FALSE
}
#[unsafe(no_mangle)]
pub extern "system" fn LocalHandle(p: *mut u8) -> *mut u8 {
    p
}
#[unsafe(no_mangle)]
pub extern "system" fn LocalFlags(_: *mut u8) -> u32 {
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocalSize(p: *mut u8) -> usize {
    // SAFETY: idem.
    unsafe { GlobalSize(p) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocalReAlloc(p: *mut u8, size: usize, flags: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { GlobalReAlloc(p, size, flags) }
}

// ---- conferência de ponteiros, que o próprio Windows desaconselha ----

/// Se a faixa toda está em páginas com uma destas permissões.
fn allows(at: usize, len: usize, permissions: u32) -> bool {
    let Some(end) = at.checked_add(len) else { return false };
    let mut p = at;
    while p < end {
        let mut info = [0u64; 6];
        // SAFETY: área local com o tamanho informado.
        if unsafe { memory::VirtualQuery(p, info.as_mut_ptr().cast(), 48) } == 0 {
            return false;
        }
        const COMMITTED: u32 = 0x1000;
        const GUARD: u32 = 0x100;
        let (state, protect) = (info[4] as u32, (info[4] >> 32) as u32);
        if state != COMMITTED || protect & GUARD != 0 || protect & permissions == 0 {
            return false;
        }
        p = info[0] as usize + info[3] as usize;
    }
    true
}
const READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
const WRITABLE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
#[unsafe(no_mangle)]
pub extern "system" fn IsBadReadPtr(p: usize, len: usize) -> i32 {
    (len > 0 && !allows(p, len, READABLE)).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsBadWritePtr(p: usize, len: usize) -> i32 {
    (len > 0 && !allows(p, len, WRITABLE)).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsBadCodePtr(p: usize) -> i32 {
    (!allows(p, 1, READABLE)).into()
}
/// Confere só o começo: o resto do texto costuma estar na mesma página.
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrA(p: usize, max: usize) -> i32 {
    IsBadReadPtr(p, max.min(1))
}
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrW(p: usize, max: usize) -> i32 {
    IsBadReadPtr(p, max.min(1) * 2)
}

// ---- DLLs que só são carregadas na primeira chamada ----

/// ImgDelayDescr: marcas e, relativos à imagem que pede, o nome da DLL, o lugar do handle
/// dela, a tabela de endereços e a de nomes.
#[repr(C)]
pub struct Delayed {
    flags: u32,
    dll: u32,
    module: u32,
    addresses: u32,
    names: u32,
}
type Hook = extern "system" fn(u32, *const u8) -> usize;
/// Acha a função de uma importação adiada e a guarda para as próximas chamadas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ResolveDelayLoadedAPI(
    base: *mut u8,
    what: *const Delayed,
    _: usize,
    system_hook: Option<Hook>,
    slot: *mut usize,
    _: u32,
) -> usize {
    // SAFETY: contrato da função: a tabela é da imagem em `base`.
    unsafe {
        let d = &*what;
        let name = base.add(d.dll as usize);
        let handle = base.add(d.module as usize).cast::<usize>();
        if handle.read() == 0 {
            handle.write(module::LoadLibraryA(name));
        }
        let i = slot.offset_from(base.add(d.addresses as usize).cast()) as usize;
        let entry = base.add(d.names as usize).cast::<u64>().add(i).read();
        let function = if entry >> 63 != 0 {
            core::ptr::without_provenance(usize::from(entry as u16))
        } else {
            base.add(entry as usize + 2).cast_const()
        };
        let found = if handle.read() == 0 { 0 } else { module::GetProcAddress(handle.read(), function) };
        match (found, system_hook) {
            (0, Some(hook)) => hook(name.addr() as u32, function),
            (0, None) => 0,
            (f, _) => {
                slot.write(f);
                f
            }
        }
    }
}
const SELF: u64 = u64::MAX;
/// Só a memória do próprio programa pode ser lida ou escrita por aqui.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadProcessMemory(p: u64, from: usize, to: usize, len: usize, done: *mut usize) -> i32 {
    if p != SELF || IsBadReadPtr(from, len) != 0 {
        return fail(if p == SELF { 299 } else { error::ACCESS_DENIED });
    }
    // SAFETY: a origem foi conferida, e o destino é contrato da função.
    unsafe {
        core::ptr::copy(from as *const u8, to as *mut u8, len);
        if !done.is_null() {
            done.write(len);
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteProcessMemory(p: u64, to: usize, from: usize, len: usize, done: *mut usize) -> i32 {
    if p != SELF || IsBadWritePtr(to, len) != 0 {
        return fail(if p == SELF { 299 } else { error::ACCESS_DENIED });
    }
    // SAFETY: idem, ao contrário.
    unsafe { ReadProcessMemory(p, from, to, len, done) }
}
/// O que substitui uma função que não existe: a exceção que o Windows usa.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DelayLoadFailureHook(_: *const u8, _: *const u8) -> usize {
    extern "system" fn absent() -> usize {
        fail(error::PROC_NOT_FOUND);
        0
    }
    absent as *const () as usize
}

/// MEMORYSTATUSEX, com a memória do computador e os endereços do processo.
#[repr(C)]
pub struct MemoryStatus {
    size: u32,
    load: u32,
    total: u64,
    free: u64,
    page_total: u64,
    page_free: u64,
    virtual_total: u64,
    virtual_free: u64,
    extended: u64,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GlobalMemoryStatusEx(out: *mut MemoryStatus) -> i32 {
    const ADDRESSES: u64 = 0x7fff_fffe_0000;
    let mut ram = [0; 2];
    // SAFETY: contrato da função; o resto são áreas locais.
    let Some(out) = (unsafe { out.as_mut() }).filter(|o| o.size as usize == size_of::<MemoryStatus>()) else {
        return fail(error::INVALID_PARAMETER);
    };
    // SAFETY: idem.
    unsafe { nt::FusaoRam(&mut ram) };
    let [total, free] = ram;
    // Não há memória em disco: o limite é o da memória do computador.
    *out = MemoryStatus {
        size: out.size,
        load: (total.saturating_sub(free) * 100 / total.max(1)) as u32,
        total,
        free,
        page_total: total,
        page_free: free,
        virtual_total: ADDRESSES,
        virtual_free: ADDRESSES,
        extended: 0,
    };
    1
}
