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

const NOT_FOUND: u32 = 1168;

// Uma falha: a função existe, mas o recurso ainda não.
constant! {
    CreateProcessW(usize, usize, usize, usize, i32, u32, usize, usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateProcessA(usize, usize, usize, usize, i32, u32, usize, usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateNamedPipeA(usize, u32, u32, u32, u32, u32, u32, usize) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    CreateNamedPipeW(usize, u32, u32, u32, u32, u32, u32, usize) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    WaitNamedPipeW(usize, u32) -> i32 = fail(error::FILE_NOT_FOUND);
    GetNamedPipeHandleStateA(u64, usize, usize, usize, usize, usize, u32) -> i32 = fail(error::INVALID_FUNCTION);
    GetNamedPipeHandleStateW(u64, usize, usize, usize, usize, usize, u32) -> i32 = fail(error::INVALID_FUNCTION);
    GetNamedPipeClientProcessId(u64, usize) -> i32 = fail(error::INVALID_FUNCTION);
    GetNamedPipeServerProcessId(u64, usize) -> i32 = fail(error::INVALID_FUNCTION);
    OpenSemaphoreA(u32, i32, usize) -> u64 = fail(error::FILE_NOT_FOUND) as u64;
    GetBinaryTypeW(usize, usize) -> i32 = fail(193);
    QueryDosDeviceW(usize, usize, u32) -> u32 = fail(error::NOT_SUPPORTED) as u32;
    FindNextVolumeW(u64, usize, u32) -> i32 = fail(18);
    FindVolumeClose(u64) -> i32 = fail(error::INVALID_HANDLE);
    FindFirstChangeNotificationW(usize, i32, u32) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    WriteConsoleInputW(u64, usize, u32, usize) -> i32 = fail(error::NOT_SUPPORTED);
    ReadFileEx(u64, usize, u32, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    WriteFileEx(u64, usize, u32, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    SetWaitableTimer(u64, usize, i32, usize, usize, i32) -> i32 = fail(error::INVALID_HANDLE);
    UnregisterWait(u64) -> i32 = fail(error::INVALID_HANDLE);
    UnregisterWaitEx(u64, u64) -> i32 = fail(error::INVALID_HANDLE);
    CreatePipe(usize, usize, usize, u32) -> i32 = fail(error::NOT_SUPPORTED);
    PeekNamedPipe(u64, usize, u32, usize, usize, usize) -> i32 = fail(error::INVALID_FUNCTION);
    ConnectNamedPipe(u64, usize) -> i32 = fail(error::INVALID_FUNCTION);
    SetNamedPipeHandleState(u64, usize, usize, usize) -> i32 = fail(error::INVALID_FUNCTION);
    CreateJobObjectW(usize, usize) -> u64 = fail(error::NOT_SUPPORTED) as u64;
    AssignProcessToJobObject(u64, u64) -> i32 = fail(error::NOT_SUPPORTED);
    QueryInformationJobObject(u64, u32, usize, u32, usize) -> i32 = fail(error::NOT_SUPPORTED);
    SetInformationJobObject(u64, u32, usize, u32) -> i32 = fail(error::NOT_SUPPORTED);
    CreateHardLinkW(usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    CreateSymbolicLinkW(usize, usize, u32) -> u8 = fail(error::NOT_SUPPORTED) as u8;
    ReadDirectoryChangesW(u64, usize, u32, i32, u32, usize, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    GetLogicalProcessorInformationEx(u32, usize, usize) -> i32 = fail(error::NOT_SUPPORTED);
    GlobalMemoryStatusEx(usize) -> i32 = fail(error::NOT_SUPPORTED);
    K32GetProcessMemoryInfo(u64, usize, u32) -> i32 = fail(error::NOT_SUPPORTED);
    FindFirstVolumeW(usize, u32) -> u64 = { fail(error::NOT_SUPPORTED); u64::MAX };
    FindResourceW(usize, usize, usize) -> usize = fail(1812) as usize;
    FindResourceExW(usize, usize, usize, u16) -> usize = fail(1812) as usize;
    LoadResource(usize, usize) -> usize = fail(1812) as usize;
    SizeofResource(usize, usize) -> u32 = fail(1812) as u32;
    LockResource(usize) -> usize = 0;
    OpenEventW(u32, i32, usize) -> u64 = fail(error::FILE_NOT_FOUND) as u64;
    OpenMutexW(u32, i32, usize) -> u64 = fail(error::FILE_NOT_FOUND) as u64;
    OpenSemaphoreW(u32, i32, usize) -> u64 = fail(error::FILE_NOT_FOUND) as u64;
    CancelIo(u64) -> i32 = TRUE;
    CancelIoEx(u64, usize) -> i32 = fail(NOT_FOUND);
    CancelSynchronousIo(u64) -> i32 = fail(NOT_FOUND);
    CreateThreadpoolWork(usize, usize, usize) -> usize = fail(error::NOT_SUPPORTED) as usize;
    RegisterWaitForSingleObject(usize, u64, usize, usize, u32, u32) -> i32 = fail(error::NOT_SUPPORTED);
}
// Respostas fixas, verdadeiras neste sistema.
constant! {
    GetProcessId(u64) -> u32 = GetCurrentProcessId();
    GetActiveProcessorCount(u16) -> u32 = 1;
    GetMaximumProcessorCount(u16) -> u32 = 1;
    GetActiveProcessorGroupCount() -> u16 = 1;
    GetLargePageMinimum() -> usize = 0;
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
    SetFileCompletionNotificationModes(u64, u8) -> i32 = fail(error::NOT_SUPPORTED);
    NeedCurrentDirectoryForExePathW(usize) -> i32 = TRUE;
}

/// Lista de atributos que só serve a `CreateProcess`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeProcThreadAttributeList(list: usize, _: u32, _: u32, size: *mut usize) -> i32 {
    const SIZE: usize = 48;
    // SAFETY: contrato da função.
    let given = unsafe { size.replace(SIZE) };
    if list == 0 || given < SIZE { fail(error::INSUFFICIENT_BUFFER) } else { TRUE }
}
/// Os atributos não são guardados: `CreateProcess`, que os usaria, sempre falha.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateProcThreadAttribute(
    _list: usize,
    _flags: u32,
    _attribute: usize,
    _value: usize,
    _size: usize,
    _old: usize,
    _done: usize,
) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteProcThreadAttributeList(_list: usize) {}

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
    let wanted = |i: usize| unsafe { info.add(i).read() };
    // Campo, valor pedido e valor real. Versão maior, menor e pacote de serviço (zero)
    // formam um só número, comparado do mais ao menos importante.
    let ordered = [(2, wanted(1), VERSION.0), (1, wanted(2), VERSION.1), (0x20, 0, 0), (0x10, 0, 0)];
    let single = [(4, wanted(3), u32::from(VERSION.2)), (8, wanted(4), 2)];
    let holds = |field: u32, order: core::cmp::Ordering| match mask >> (field.trailing_zeros() * 3) & 7 {
        1 => order.is_eq(),
        2 => order.is_gt(),
        3 => order.is_ge(),
        4 => order.is_lt(),
        5 => order.is_le(),
        _ => true,
    };
    let chosen = || ordered.iter().filter(|f| fields & f.0 != 0);
    let version = chosen().map(|f| f.2.cmp(&f.1)).find(|o| o.is_ne()).unwrap_or(core::cmp::Ordering::Equal);
    let ok = chosen().next().is_none_or(|f| holds(f.0, version))
        && single.iter().filter(|f| fields & f.0 != 0).all(|f| holds(f.0, f.2.cmp(&f.1)));
    if ok { TRUE } else { fail(MISMATCH) }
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
/// Só existe o próprio processo.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcess(_access: u32, _inherit: i32, id: u32) -> u64 {
    if id == GetCurrentProcessId() { CURRENT_PROCESS } else { fail(error::INVALID_PARAMETER) as u64 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetExitCodeProcess(h: u64, out: *mut u32) -> i32 {
    if h != CURRENT_PROCESS {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: contrato da função.
    unsafe { out.write(ntabi::STILL_ACTIVE) };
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

/// As operações terminam antes de voltar: o resultado já está em OVERLAPPED.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOverlappedResult(_: u64, over: *const u64, bytes: *mut u32, _wait: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        bytes.write(over.add(1).read() as u32);
        check(over.read() as u32)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOverlappedResultEx(h: u64, over: *const u64, bytes: *mut u32, _: u32, _: i32) -> i32 {
    // SAFETY: idem.
    unsafe { GetOverlappedResult(h, over, bytes, 1) }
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
