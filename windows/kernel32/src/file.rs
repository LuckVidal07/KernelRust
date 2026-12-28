//! Arquivos e pastas, sobre as chamadas `Nt*File`.

use crate::io::code;
use crate::*;
use alloc::boxed::Box;
use alloc::vec::Vec;
use apoio::lock::Section;
use apoio::{Global, cstr, wstr};
use core::ptr::{null, null_mut};
use ntabi::info;

const INVALID: u64 = u64::MAX;
const SLASH: u16 = b'\\' as u16;
const COLON: u16 = b':' as u16;
const DOT: u16 = b'.' as u16;

const GENERIC_READ: u32 = 0x8000_0000;
const DELETE: u32 = 0x1_0000;
const READ_ATTRIBUTES: u32 = 0x80;
const WRITE_ATTRIBUTES: u32 = 0x100;
const SYNCHRONIZE: u32 = 0x10_0000;

const OPEN: u32 = 1;
const DIRECTORY_FILE: u32 = 1;
const SYNC: u32 = 0x20;
const NON_DIRECTORY_FILE: u32 = 0x40;
const DELETE_ON_CLOSE: u32 = 0x1000;

pub type Res<T> = Result<T, u32>;

fn ok(s: u32) -> Res<()> {
    if s == status::SUCCESS { Ok(()) } else { Err(code(s)) }
}
pub fn finish(r: Res<()>) -> i32 {
    match r {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// Texto terminado em zero, em UTF-8, para as versões `A` das funções.
pub unsafe fn widen(p: *const u8) -> Vec<u16> {
    // SAFETY: contrato das funções que chamam esta.
    let mut v: Vec<u16> = unsafe { cstr(p) }
        .utf8_chunks()
        .flat_map(|c| c.valid().chars().chain((!c.invalid().is_empty()).then_some('\u{fffd}')))
        .flat_map(|c| {
            let mut b = [0; 2];
            let n = c.encode_utf16(&mut b).len();
            b.into_iter().take(n)
        })
        .collect();
    v.push(0);
    v
}

pub fn narrow(w: &[u16]) -> Vec<u8> {
    let mut v = Vec::new();
    for c in char::decode_utf16(w.iter().copied()) {
        v.extend_from_slice(c.unwrap_or('\u{fffd}').encode_utf8(&mut [0; 4]).as_bytes());
    }
    v
}

/// Copia com terminador; se não couber, devolve o espaço necessário.
pub unsafe fn copy_out<T: Copy + Default>(text: &[T], out: *mut T, cap: u32) -> u32 {
    if text.len() >= cap as usize {
        return text.len() as u32 + 1;
    }
    // SAFETY: `text.len() + 1 <= cap`.
    unsafe {
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
        out.add(text.len()).write(T::default());
    }
    text.len() as u32
}

// ---- pasta atual e caminhos ----

/// Pasta atual, sempre terminada em barra.
static CURRENT: Global<Vec<u16>> = Global::new(Vec::new());

static CURRENT_LOCK: Section = Section::new();

fn current() -> Vec<u16> {
    let _guard = CURRENT_LOCK.lock();
    // SAFETY: trava presa.
    unsafe {
        if CURRENT.get().is_empty() {
            CURRENT.get().extend_from_slice(wstr(parameter_text(params::CURRENT_DIR)));
        }
        CURRENT.get().clone()
    }
}

fn is_slash(c: u16) -> bool {
    c == SLASH || c == u16::from(b'/')
}

/// `\\?\` e `\\.\` dispensam ou mudam o tratamento comum do caminho.
fn verbatim(p: &[u16]) -> bool {
    matches!(p, [a, b, c, d, ..] if is_slash(*a) && is_slash(*b) && (*c == DOT || *c == u16::from(b'?')) && is_slash(*d))
}

/// Caminho completo, com `.` e `..` resolvidos, como `GetFullPathName`.
pub fn full(p: &[u16]) -> Res<Vec<u16>> {
    if p.is_empty() {
        return Err(error::PATH_NOT_FOUND);
    }
    if verbatim(p) || (is_slash(p[0]) && p.get(1).is_some_and(|&c| is_slash(c))) {
        return Ok(p.iter().map(|&c| if is_slash(c) { SLASH } else { c }).collect());
    }
    let (current, mut out) = (current(), Vec::new());
    // Raiz do disco, e o trecho da pasta atual que vale para este caminho.
    let (drive, rest) = if p.get(1) == Some(&COLON) { (p[0], &p[2..]) } else { (current[0], p) };
    out.extend([if (0x61..=0x7a).contains(&drive) { drive - 32 } else { drive }, COLON]);
    let same_drive = current[0] == out[0];
    let base = if rest.first().is_some_and(|&c| is_slash(c)) || !same_drive { &[][..] } else { &current[2..] };
    for part in base.split(|&c| is_slash(c)).chain(rest.split(|&c| is_slash(c))) {
        // Pontos e espaços no fim de um nome são ignorados pelo Windows.
        let end = part.iter().rposition(|&c| c != DOT && c != 32).map_or(0, |i| i + 1);
        match part {
            [DOT, DOT] => {
                let cut = out.iter().rposition(|&c| c == SLASH).unwrap_or(2);
                out.truncate(cut);
            }
            _ if end == 0 => {}
            _ => {
                out.push(SLASH);
                out.extend_from_slice(&part[..end]);
            }
        }
    }
    if out.len() == 2 || p.last().is_some_and(|&c| is_slash(c)) {
        out.push(SLASH);
    }
    Ok(out)
}

/// Nome no formato do kernel: `\??\C:\pasta\arquivo`.
pub fn nt_path(p: &[u16]) -> Res<Vec<u16>> {
    let mut out: Vec<u16> = r"\??\".encode_utf16().collect();
    if verbatim(p) {
        out.extend(p[4..].iter().map(|&c| if p[2] == DOT && is_slash(c) { SLASH } else { c }));
        return Ok(out);
    }
    // Dispositivos valem em qualquer pasta.
    let is = |name: &str| {
        let lower = |c: u16| if (0x61..=0x7a).contains(&c) { c - 32 } else { c };
        name.encode_utf16().eq(p.iter().map(|&c| lower(c)))
    };
    if is("NUL") || is("CONIN$") || is("CONOUT$") {
        out.extend_from_slice(p);
        return Ok(out);
    }
    if p.len() > 1 && is_slash(p[0]) && is_slash(p[1]) {
        return Err(error::BAD_NETPATH);
    }
    out.extend(full(p)?);
    Ok(out)
}

fn unicode(text: &[u16]) -> Res<[usize; 2]> {
    let bytes = u16::try_from(text.len() * 2).map_err(|_| error::FILENAME_EXCED_RANGE)?;
    Ok([usize::from(bytes) << 16 | usize::from(bytes), text.as_ptr().addr()])
}

/// Handles que os programas novos recebem, e operações que voltam antes de terminar.
#[derive(Clone, Copy, Default)]
struct Extra {
    inherit: bool,
    overlapped: bool,
}

/// Abre e devolve o handle e o que aconteceu (1 aberto, 2 criado, 3 recomeçado).
fn open(path: &[u16], access: u32, share: u32, disposition: u32, options: u32) -> Res<(u64, u64)> {
    open_with(path, access, share, disposition, options, Extra::default())
}
fn open_with(path: &[u16], access: u32, share: u32, disposition: u32, options: u32, extra: Extra) -> Res<(u64, u64)> {
    let options = options | if extra.overlapped { 0 } else { SYNC };
    let path = nt_path(path)?;
    let (mut h, mut io) = (0, [0; 2]);
    // SAFETY: estruturas locais, válidas durante a chamada.
    let s = io::with_attributes(&path, extra.inherit, |object| unsafe {
        let access = access | SYNCHRONIZE | READ_ATTRIBUTES;
        nt::NtCreateFile(&mut h, access, object, &mut io, null(), 0x80, share, disposition, options, 0, 0)
    })?;
    ok(s).map(|()| (h, io[1]))
}

fn close(h: u64) {
    // SAFETY: handle aberto aqui.
    unsafe { nt::NtClose(h) };
}

fn query<const N: usize>(h: u64, class: u32) -> Res<[u8; N]> {
    let (mut b, mut io) = ([0; N], [0; 2]);
    // SAFETY: área local com o tamanho informado.
    ok(unsafe { nt::NtQueryInformationFile(h, &mut io, b.as_mut_ptr(), N as u32, class) })?;
    Ok(b)
}

fn set(h: u64, class: u32, data: &[u8]) -> Res<()> {
    let mut io = [0; 2];
    // SAFETY: idem.
    ok(unsafe { nt::NtSetInformationFile(h, &mut io, data.as_ptr(), data.len() as u32, class) })
}

fn word(b: &[u8], at: usize) -> u64 {
    b[at..].first_chunk().map_or(0, |c| u64::from_le_bytes(*c))
}
fn half(b: &[u8], at: usize) -> u32 {
    b[at..].first_chunk().map_or(0, |c| u32::from_le_bytes(*c))
}

/// FILE_NETWORK_OPEN_INFORMATION de um caminho.
fn stat(path: &[u16]) -> Res<[u8; 56]> {
    let path = nt_path(path)?;
    let mut b = [0; 56];
    // SAFETY: estruturas locais.
    ok(io::with_attributes(&path, false, |object| unsafe { nt::NtQueryFullAttributesFile(object, b.as_mut_ptr()) })?)?;
    Ok(b)
}

fn is_dir(attributes: u32) -> bool {
    attributes & 0x10 != 0
}

// ---- abrir e fechar ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileW(
    name: *const u16,
    access: u32,
    share: u32,
    security: usize,
    disposition: u32,
    flags: u32,
    _template: u64,
) -> u64 {
    const BACKUP: u32 = 0x0200_0000;
    const DELETE_ON_CLOSE_FLAG: u32 = 0x0400_0000;
    const OVERLAPPED: u32 = 0x4000_0000;
    let nt_disposition = match disposition {
        1 => 2, // CREATE_NEW
        2 => 5, // CREATE_ALWAYS
        3 => 1, // OPEN_EXISTING
        4 => 3, // OPEN_ALWAYS
        5 => 4, // TRUNCATE_EXISTING
        _ => {
            SetLastError(error::INVALID_PARAMETER);
            return INVALID;
        }
    };
    // Pastas só podem ser abertas com FILE_FLAG_BACKUP_SEMANTICS.
    let mut options = if flags & BACKUP == 0 { NON_DIRECTORY_FILE } else { 0 };
    let mut access = access;
    if flags & DELETE_ON_CLOSE_FLAG != 0 {
        options |= DELETE_ON_CLOSE;
        access |= DELETE;
    }
    // SAFETY: contrato da função.
    let (name, inherit) = unsafe { (wstr(name), io::inherits(security)) };
    let extra = Extra { inherit, overlapped: flags & OVERLAPPED != 0 };
    match open_with(name, access, share, nt_disposition, options, extra) {
        Ok((h, action)) => {
            let existed = matches!(disposition, 2 | 4) && action != 2;
            SetLastError(if existed { error::ALREADY_EXISTS } else { 0 });
            h
        }
        Err(e) => {
            SetLastError(if e == error::ALREADY_EXISTS { error::FILE_EXISTS } else { e });
            INVALID
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileA(
    name: *const u8,
    access: u32,
    share: u32,
    security: usize,
    disposition: u32,
    flags: u32,
    template: u64,
) -> u64 {
    // SAFETY: contrato da função.
    unsafe { CreateFileW(widen(name).as_ptr(), access, share, security, disposition, flags, template) }
}

#[unsafe(no_mangle)]
pub extern "system" fn CloseHandle(h: u64) -> i32 {
    // Pseudo-handles do processo e da thread.
    if h >= CURRENT_THREAD {
        return TRUE;
    }
    mapping::closed(h);
    // SAFETY: o kernel confere o handle.
    check(unsafe { nt::NtClose(h) })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DuplicateHandle(
    source_process: u64,
    h: u64,
    target_process: u64,
    out: *mut u64,
    access: u32,
    inherit: i32,
    options: u32,
) -> i32 {
    let attributes = if inherit != 0 { ntabi::OBJ_INHERIT } else { 0 };
    // SAFETY: o kernel confere os endereços.
    check(unsafe { nt::NtDuplicateObject(source_process, h, target_process, out, access, attributes, options) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetHandleInformation(h: u64, flags: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    check(unsafe { nt::FusaoHandleFlags(h, 0, 0, flags) })
}
#[unsafe(no_mangle)]
pub extern "system" fn SetHandleInformation(h: u64, mask: u32, flags: u32) -> i32 {
    // SAFETY: sem saída.
    check(unsafe { nt::FusaoHandleFlags(h, mask, flags, null_mut()) })
}

/// Tipo de dispositivo de um handle (7 disco, 0x11 cano, 0x15 nulo, 0x50 console) e se ele
/// só permite ler.
pub fn device(h: u64) -> Res<(u32, bool)> {
    let (mut b, mut io) = ([0u8; 8], [0; 2]);
    // SAFETY: área local.
    ok(unsafe { nt::NtQueryVolumeInformationFile(h, &mut io, b.as_mut_ptr(), 8, info::FS_DEVICE) })?;
    Ok((half(&b, 0), half(&b, 4) & 2 != 0))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileType(h: u64) -> u32 {
    match device(h) {
        Ok((7, _)) => 1,    // FILE_TYPE_DISK
        Ok((0x11, _)) => 3, // FILE_TYPE_PIPE
        Ok(_) => 2,         // FILE_TYPE_CHAR
        Err(e) => fail(e) as u32,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn FlushFileBuffers(h: u64) -> i32 {
    let mut io = [0; 2];
    // SAFETY: área local.
    check(unsafe { nt::NtFlushBuffersFile(h, &mut io) })
}

// ---- posição e tamanho ----

fn move_to(h: u64, distance: i64, method: u32) -> Res<u64> {
    let base = match method {
        0 => 0,
        1 => word(&query::<8>(h, info::POSITION)?, 0),
        2 => word(&query::<24>(h, info::STANDARD)?, 8),
        _ => return Err(error::INVALID_PARAMETER),
    };
    let to = base.checked_add_signed(distance).filter(|&t| t <= i64::MAX as u64).ok_or(error::NEGATIVE_SEEK)?;
    set(h, info::POSITION, &to.to_le_bytes())?;
    Ok(to)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFilePointerEx(h: u64, distance: i64, new: *mut u64, method: u32) -> i32 {
    match move_to(h, distance, method) {
        Ok(p) => {
            if !new.is_null() {
                // SAFETY: contrato da função.
                unsafe { new.write(p) };
            }
            TRUE
        }
        Err(e) => fail(e),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFilePointer(h: u64, low: i32, high: *mut i32, method: u32) -> u32 {
    // SAFETY: contrato da função.
    let distance =
        if high.is_null() { low.into() } else { i64::from(unsafe { high.read() }) << 32 | i64::from(low as u32) };
    match move_to(h, distance, method) {
        Ok(p) if high.is_null() && p > u64::from(u32::MAX) => fail(error::INVALID_PARAMETER) as u32 | u32::MAX,
        Ok(p) => {
            if !high.is_null() {
                // SAFETY: idem.
                unsafe { high.write((p >> 32) as i32) };
            }
            SetLastError(0);
            p as u32
        }
        Err(e) => {
            SetLastError(e);
            u32::MAX
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileSizeEx(h: u64, out: *mut u64) -> i32 {
    finish(query::<24>(h, info::STANDARD).map(|b| {
        // SAFETY: contrato da função.
        unsafe { out.write(word(&b, 8)) }
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileSize(h: u64, high: *mut u32) -> u32 {
    let mut size = 0;
    // SAFETY: variável local.
    if unsafe { GetFileSizeEx(h, &mut size) } == 0 {
        return u32::MAX;
    }
    if !high.is_null() {
        // SAFETY: contrato da função.
        unsafe { high.write((size >> 32) as u32) };
    }
    SetLastError(0);
    size as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn SetEndOfFile(h: u64) -> i32 {
    finish(query::<8>(h, info::POSITION).and_then(|p| set(h, info::END_OF_FILE, &p)))
}

// ---- informações ----

/// Copia as três horas de uma estrutura do kernel (criação, acesso, escrita).
unsafe fn copy_times(from: &[u8], out: *mut u8) {
    // SAFETY: contrato de quem chama: cabem 24 bytes.
    unsafe { out.copy_from_nonoverlapping(from.as_ptr(), 24) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileAttributesW(name: *const u16) -> u32 {
    // SAFETY: contrato da função.
    match stat(unsafe { wstr(name) }) {
        Ok(b) => half(&b, 48),
        Err(e) => {
            SetLastError(e);
            u32::MAX
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileAttributesA(name: *const u8) -> u32 {
    // SAFETY: idem.
    unsafe { GetFileAttributesW(widen(name).as_ptr()) }
}
/// WIN32_FILE_ATTRIBUTE_DATA.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileAttributesExW(name: *const u16, _level: u32, out: *mut u8) -> i32 {
    // SAFETY: idem; a estrutura tem 36 bytes, alinhada a 4.
    unsafe {
        finish(stat(wstr(name)).map(|b| {
            out.cast::<u32>().write(half(&b, 48));
            copy_times(&b, out.add(4));
            out.add(28).cast::<u32>().write(half(&b, 44));
            out.add(32).cast::<u32>().write(half(&b, 40));
        }))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileAttributesExA(name: *const u8, level: u32, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { GetFileAttributesExW(widen(name).as_ptr(), level, out) }
}
/// Só há os atributos comuns; pedir outro (oculto, só leitura) falha.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32 {
    const PLAIN: u32 = 0x10 | 0x20 | 0x80;
    // SAFETY: idem.
    match stat(unsafe { wstr(name) }) {
        Ok(_) if attributes & !PLAIN == 0 => TRUE,
        Ok(_) => fail(error::NOT_SUPPORTED),
        Err(e) => fail(e),
    }
}
/// BY_HANDLE_FILE_INFORMATION.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileInformationByHandle(h: u64, out: *mut u8) -> i32 {
    let read = || -> Res<_> { Ok((query::<56>(h, info::NETWORK_OPEN)?, word(&query::<8>(h, info::INTERNAL)?, 0))) };
    // SAFETY: contrato da função; a estrutura tem 52 bytes, alinhada a 4.
    finish(read().map(|(b, id)| unsafe {
        copy_times(&b, out.add(4));
        for (at, v) in [
            (0, half(&b, 48)),
            (28, SERIAL),
            (32, half(&b, 44)),
            (36, half(&b, 40)),
            (40, 1),
            (44, (id >> 32) as u32),
            (48, id as u32),
        ] {
            out.add(at).cast::<u32>().write(v);
        }
    }))
}
const SERIAL: u32 = 0x4655_5341;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileInformationByHandleEx(h: u64, class: u32, out: *mut u8, len: u32) -> i32 {
    let mut io = [0; 2];
    let nt_class = match class {
        0 => info::BASIC,
        1 => info::STANDARD,
        2 => info::NAME,
        9 => info::ATTRIBUTE_TAG,
        10 | 11 | 14 | 15 => {
            let list = if class < 14 { 37 } else { 2 };
            let restart = u8::from(class & 1 != 0);
            // SAFETY: o kernel confere os endereços.
            return check(unsafe { nt::NtQueryDirectoryFile(h, 0, 0, 0, &mut io, out, len, list, 0, null(), restart) });
        }
        18 if len >= 24 => {
            // FILE_ID_INFO
            // SAFETY: contrato da função.
            return finish(query::<8>(h, info::INTERNAL).map(|id| unsafe {
                out.write_bytes(0, 24);
                out.cast::<u32>().write(SERIAL);
                out.add(8).cast::<[u8; 8]>().write(id);
            }));
        }
        _ => return fail(error::INVALID_PARAMETER),
    };
    // SAFETY: idem.
    check(unsafe { nt::NtQueryInformationFile(h, &mut io, out, len, nt_class) })
}

/// Monta FILE_RENAME_INFORMATION com o destino no formato do kernel.
fn rename_info(flags: u32, to: &[u16]) -> Res<Vec<u8>> {
    let to = nt_path(to)?;
    let mut b = alloc::vec![0u8; 20];
    b[..4].copy_from_slice(&flags.to_le_bytes());
    b[16..20].copy_from_slice(&(to.len() as u32 * 2).to_le_bytes());
    for c in to {
        b.extend_from_slice(&c.to_le_bytes());
    }
    Ok(b)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFileInformationByHandle(h: u64, class: u32, data: *const u8, len: u32) -> i32 {
    // SAFETY: contrato da função.
    let data = unsafe { core::slice::from_raw_parts(data, len as usize) };
    let nt_class = match class {
        0 => info::BASIC,
        4 => info::DISPOSITION,
        5 => info::ALLOCATION,
        6 => info::END_OF_FILE,
        21 => info::DISPOSITION_EX,
        3 | 22 => {
            if data.len() < 20 || half(data, 16) as usize > data.len() - 20 {
                return fail(error::INVALID_PARAMETER);
            }
            let name: Vec<u16> = data[20..20 + half(data, 16) as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let flags = if class == 3 { u32::from(data[0]) } else { half(data, 0) };
            let nt_class = if class == 3 { info::RENAME } else { info::RENAME_EX };
            return finish(rename_info(flags, &name).and_then(|b| set(h, nt_class, &b)));
        }
        _ => return fail(error::INVALID_PARAMETER),
    };
    finish(set(h, nt_class, data))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileTime(h: u64, created: *mut u8, accessed: *mut u8, written: *mut u8) -> i32 {
    finish(query::<40>(h, info::BASIC).map(|b| {
        for (i, p) in [created, accessed, written].into_iter().enumerate().filter(|p| !p.1.is_null()) {
            // SAFETY: contrato da função.
            unsafe { p.copy_from_nonoverlapping(b[i * 8..].as_ptr(), 8) };
        }
    }))
}
/// FAT só guarda bem a hora de escrita; as outras duas são aceitas sem efeito.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetFileTime(
    h: u64,
    _created: *const u8,
    _accessed: *const u8,
    written: *const u8,
) -> i32 {
    let mut b = [0; 40];
    if !written.is_null() {
        // SAFETY: contrato da função.
        unsafe { b[16..].as_mut_ptr().copy_from_nonoverlapping(written, 8) };
    }
    finish(set(h, info::BASIC, &b))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFinalPathNameByHandleW(h: u64, out: *mut u16, cap: u32, flags: u32) -> u32 {
    let mut b = alloc::vec![0u8; 0x1_0008];
    let mut io = [0; 2];
    // SAFETY: área local.
    let s = unsafe { nt::NtQueryInformationFile(h, &mut io, b.as_mut_ptr(), b.len() as u32, info::NAME) };
    if s != 0 {
        return check(s) as u32;
    }
    let name = b[4..4 + half(&b, 0) as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    // Só o formato com letra de disco, ou o sem disco (VOLUME_NAME_NONE).
    let prefix = match flags & 7 {
        0 => r"\\?\C:",
        4 => "",
        _ => return fail(error::PATH_NOT_FOUND) as u32,
    };
    let text: Vec<u16> = prefix.encode_utf16().chain(name).collect();
    // SAFETY: contrato da função.
    unsafe { copy_out(&text, out, cap) }
}

// ---- apagar, mover, copiar ----

/// Marca para exclusão, que acontece ao fechar.
fn remove(path: &[u16], options: u32) -> Res<()> {
    let (h, _) = open(path, DELETE, 7, OPEN, options)?;
    let r = set(h, info::DISPOSITION, &[1]);
    close(h);
    r
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DeleteFileW(name: *const u16) -> i32 {
    // SAFETY: contrato da função.
    finish(remove(unsafe { wstr(name) }, NON_DIRECTORY_FILE))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DeleteFileA(name: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { DeleteFileW(widen(name).as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveDirectoryW(name: *const u16) -> i32 {
    // SAFETY: idem.
    finish(remove(unsafe { wstr(name) }, DIRECTORY_FILE))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveDirectoryA(name: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { RemoveDirectoryW(widen(name).as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDirectoryW(name: *const u16, _security: usize) -> i32 {
    // SAFETY: idem.
    finish(open(unsafe { wstr(name) }, GENERIC_READ, 7, 2, DIRECTORY_FILE).map(|(h, _)| close(h)))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDirectoryA(name: *const u8, security: usize) -> i32 {
    // SAFETY: idem.
    unsafe { CreateDirectoryW(widen(name).as_ptr(), security) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32 {
    const REPLACE: u32 = 1;
    // MOVEFILE_DELAY_UNTIL_REBOOT, ou destino nulo, que o acompanha.
    if flags & 4 != 0 || to.is_null() {
        return fail(error::NOT_SUPPORTED);
    }
    // SAFETY: idem.
    let (from, to) = unsafe { (wstr(from), wstr(to)) };
    finish(open(from, DELETE, 7, OPEN, 0).and_then(|(h, _)| {
        let r = rename_info(flags & REPLACE, to).and_then(|b| set(h, info::RENAME, &b));
        close(h);
        r
    }))
}
/// A troca de nome é imediata: não há andamento a contar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveFileWithProgressW(
    from: *const u16,
    to: *const u16,
    _progress: usize,
    _data: usize,
    flags: u32,
) -> i32 {
    // SAFETY: idem.
    unsafe { MoveFileExW(from, to, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveFileExA(from: *const u8, to: *const u8, flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe {
        if to.is_null() {
            return fail(error::NOT_SUPPORTED);
        }
        MoveFileExW(widen(from).as_ptr(), widen(to).as_ptr(), flags)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveFileW(from: *const u16, to: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { MoveFileExW(from, to, 2) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveFileA(from: *const u8, to: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { MoveFileExA(from, to, 2) }
}

type Progress = unsafe extern "system" fn(u64, u64, u64, u64, u32, u32, u64, u64, usize) -> u32;

fn copy(from: &[u16], to: &[u16], only_new: bool, mut report: impl FnMut(u64, u64, u64, u64) -> bool) -> Res<()> {
    const ABORTED: u32 = 1235; // ERROR_REQUEST_ABORTED
    let (source, _) = open(from, GENERIC_READ, 7, OPEN, NON_DIRECTORY_FILE)?;
    let result = (|| {
        let info = query::<56>(source, info::NETWORK_OPEN)?;
        if let (Ok(a), Ok(b)) = (full(from), full(to))
            && a == b
        {
            return Err(error::SHARING_VIOLATION);
        }
        let disposition = if only_new { 2 } else { 5 };
        let access = 0x4000_0000 | DELETE | WRITE_ATTRIBUTES;
        let (target, _) = open(to, access, 0, disposition, NON_DIRECTORY_FILE)
            .map_err(|e| if e == error::ALREADY_EXISTS { error::FILE_EXISTS } else { e })?;
        let size = word(&info, 40);
        let mut body = || {
            let mut buf = alloc::vec![0u8; 64 * 1024];
            let mut done = 0;
            if !report(size, 0, source, target) {
                return Err(ABORTED);
            }
            loop {
                let n = match io::read(source, buf.as_mut_ptr(), buf.len() as u32, null()) {
                    (status::END_OF_FILE, _) | (0, 0) => break,
                    (0, n) => n,
                    (s, _) => return Err(code(s)),
                };
                ok(io::write(target, buf.as_ptr(), n, null()).0)?;
                done += u64::from(n);
                if !report(size, done, source, target) {
                    return Err(ABORTED);
                }
            }
            // A cópia mantém a data do original.
            let mut basic = [0; 40];
            basic[16..24].copy_from_slice(&info[16..24]);
            set(target, info::BASIC, &basic)
        };
        let r = body();
        if r.is_err() {
            let _ = set(target, info::DISPOSITION, &[1]);
        }
        close(target);
        r
    })();
    close(source);
    result
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CopyFileExW(
    from: *const u16,
    to: *const u16,
    progress: Option<Progress>,
    data: usize,
    cancel: *const i32,
    flags: u32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        finish(copy(wstr(from), wstr(to), flags & 1 != 0, |size, done, a, b| {
            let stop = !cancel.is_null() && cancel.read_volatile() != 0;
            // Motivo 1 é o começo do fluxo de dados; 0, um trecho copiado.
            let why = u32::from(done == 0);
            !stop && progress.is_none_or(|f| f(size, done, size, done, 1, why, a, b, data) == 0)
        }))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CopyFileW(from: *const u16, to: *const u16, only_new: i32) -> i32 {
    // SAFETY: idem.
    unsafe { CopyFileExW(from, to, None, 0, null(), u32::from(only_new != 0)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CopyFileA(from: *const u8, to: *const u8, only_new: i32) -> i32 {
    // SAFETY: idem.
    unsafe { CopyFileW(widen(from).as_ptr(), widen(to).as_ptr(), only_new) }
}
/// Devolve um HRESULT. Os avisos de andamento desta versão ainda não existem.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CopyFile2(from: *const u16, to: *const u16, options: *const CopyOptions) -> u32 {
    // SAFETY: idem.
    unsafe {
        let (mut flags, mut cancel) = (0, null());
        if let Some(o) = options.as_ref() {
            if o.progress != 0 {
                return 0x8000_4001; // E_NOTIMPL
            }
            (flags, cancel) = (o.flags, o.cancel);
        }
        match CopyFileExW(from, to, None, 0, cancel, flags) {
            0 => 0x8007_0000 | GetLastError(),
            _ => 0,
        }
    }
}
/// COPYFILE2_EXTENDED_PARAMETERS.
#[repr(C)]
pub struct CopyOptions {
    size: u32,
    flags: u32,
    cancel: *const i32,
    progress: usize,
    data: usize,
}

// ---- listar pastas ----

struct Search {
    folder: u64,
    pattern: Vec<u16>,
}

/// Dados de um item: a parte fixa e o nome.
struct Found {
    fixed: [u8; 64],
    name: Vec<u16>,
}

impl Search {
    fn next(&self) -> Res<Found> {
        #[repr(align(8))]
        struct Buffer([u8; 64 + 512]);
        let (mut b, mut io) = (Buffer([0; 576]), [0; 2]);
        let pattern = unicode(&self.pattern)?;
        // SAFETY: estruturas locais.
        ok(unsafe {
            nt::NtQueryDirectoryFile(self.folder, 0, 0, 0, &mut io, b.0.as_mut_ptr(), 576, 1, 1, &pattern, 0)
        })?;
        let len = (half(&b.0, 60) as usize).min(512);
        let name = b.0[64..64 + len].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Ok(Found { fixed: b.0.first_chunk().copied().unwrap_or([0; 64]), name })
    }
}

/// Começo comum de WIN32_FIND_DATA, até o nome.
unsafe fn find_data(f: &Found, out: *mut u8) {
    // SAFETY: contrato das funções que chamam esta; alinhamento de 4 bytes.
    unsafe {
        out.write_bytes(0, 44);
        out.cast::<u32>().write(half(&f.fixed, 56));
        copy_times(&f.fixed[8..], out.add(4));
        out.add(28).cast::<u32>().write(half(&f.fixed, 44));
        out.add(32).cast::<u32>().write(half(&f.fixed, 40));
    }
}
unsafe fn find_data_w(f: &Found, out: *mut u8) {
    // SAFETY: idem; a estrutura tem 592 bytes.
    unsafe {
        find_data(f, out);
        out.add(44).write_bytes(0, 592 - 44);
        let n = f.name.len().min(259);
        out.add(44).cast::<u16>().copy_from_nonoverlapping(f.name.as_ptr(), n);
    }
}
unsafe fn find_data_a(f: &Found, out: *mut u8) {
    // SAFETY: idem; a estrutura tem 320 bytes.
    unsafe {
        find_data(f, out);
        out.add(44).write_bytes(0, 320 - 44);
        let name = narrow(&f.name);
        out.add(44).copy_from_nonoverlapping(name.as_ptr(), name.len().min(259));
    }
}

fn search(path: &[u16]) -> Res<(Box<Search>, Found)> {
    let cut = path.iter().rposition(|&c| is_slash(c) || c == COLON).map_or(0, |i| i + 1);
    let (folder, pattern) = path.split_at(cut);
    if pattern.is_empty() {
        return Err(error::FILE_NOT_FOUND);
    }
    let folder = if folder.is_empty() { &[DOT][..] } else { folder };
    let missing = |e| if e == error::FILE_NOT_FOUND { error::PATH_NOT_FOUND } else { e };
    let (folder, _) = open(folder, GENERIC_READ, 7, OPEN, DIRECTORY_FILE).map_err(missing)?;
    let s = Box::new(Search { folder, pattern: pattern.to_vec() });
    match s.next() {
        Ok(f) => Ok((s, f)),
        Err(e) => {
            close(folder);
            Err(e)
        }
    }
}
fn first(path: &[u16], fill: impl FnOnce(&Found)) -> u64 {
    match search(path) {
        Ok((s, f)) => {
            fill(&f);
            Box::into_raw(s).addr() as u64
        }
        Err(e) => {
            SetLastError(e);
            INVALID
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindFirstFileW(path: *const u16, out: *mut u8) -> u64 {
    // SAFETY: contrato da função.
    unsafe { first(wstr(path), |f| find_data_w(f, out)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindFirstFileA(path: *const u8, out: *mut u8) -> u64 {
    // SAFETY: idem.
    unsafe {
        let wide = widen(path);
        first(&wide[..wide.len() - 1], |f| find_data_a(f, out))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindFirstFileExW(
    path: *const u16,
    _level: u32,
    out: *mut u8,
    _search: u32,
    _filter: usize,
    _flags: u32,
) -> u64 {
    // SAFETY: idem.
    unsafe { FindFirstFileW(path, out) }
}
unsafe fn next(h: u64, fill: impl FnOnce(&Found)) -> i32 {
    if h == INVALID || h == 0 {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: contrato das funções: handle devolvido por `FindFirstFile`.
    finish(unsafe { &*(h as *const Search) }.next().map(|f| fill(&f)))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindNextFileW(h: u64, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe { next(h, |f| find_data_w(f, out)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindNextFileA(h: u64, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { next(h, |f| find_data_a(f, out)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindClose(h: u64) -> i32 {
    if h == INVALID || h == 0 {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: idem; o programa não pode usar o handle depois disto.
    let s = unsafe { Box::from_raw(h as *mut Search) };
    close(s.folder);
    TRUE
}

// ---- pastas do sistema ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentDirectoryW(cap: u32, out: *mut u16) -> u32 {
    let c = current();
    // Só a raiz é mostrada com a barra no fim.
    let text = if c.len() > 3 { &c[..c.len() - 1] } else { &c[..] };
    // SAFETY: contrato da função.
    unsafe { copy_out(text, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentDirectoryA(cap: u32, out: *mut u8) -> u32 {
    let c = current();
    let text = if c.len() > 3 { &c[..c.len() - 1] } else { &c[..] };
    // SAFETY: idem.
    unsafe { copy_out(&narrow(text), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetCurrentDirectoryW(name: *const u16) -> i32 {
    // SAFETY: idem.
    let name = unsafe { wstr(name) };
    let r = stat(name).and_then(|b| if is_dir(half(&b, 48)) { full(name) } else { Err(error::DIRECTORY) });
    finish(r.map(|mut p| {
        // Forma `\\?\C:\...`: guarda sem o prefixo.
        if verbatim(&p) {
            p.drain(..4);
        }
        if p.last() != Some(&SLASH) {
            p.push(SLASH);
        }
        let _guard = CURRENT_LOCK.lock();
        // SAFETY: trava presa.
        unsafe { *CURRENT.get() = p };
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetCurrentDirectoryA(name: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { SetCurrentDirectoryW(widen(name).as_ptr()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFullPathNameW(name: *const u16, cap: u32, out: *mut u16, part: *mut *mut u16) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        let text = match full(wstr(name)) {
            Ok(t) => t,
            Err(e) => return fail(e) as u32,
        };
        let n = copy_out(&text, out, cap);
        if !part.is_null() && n as usize == text.len() {
            let last = text.iter().rposition(|&c| c == SLASH).map_or(0, |i| i + 1);
            part.write(if last < text.len() { out.add(last) } else { null_mut() });
        }
        n
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFullPathNameA(name: *const u8, cap: u32, out: *mut u8, part: *mut *mut u8) -> u32 {
    // SAFETY: idem.
    unsafe {
        let wide = widen(name);
        let text = match full(&wide[..wide.len() - 1]) {
            Ok(t) => narrow(&t),
            Err(e) => return fail(e) as u32,
        };
        let n = copy_out(&text, out, cap);
        if !part.is_null() && n as usize == text.len() {
            let last = text.iter().rposition(|&c| c == b'\\').map_or(0, |i| i + 1);
            part.write(if last < text.len() { out.add(last) } else { null_mut() });
        }
        n
    }
}

const TEMP: &str = r"C:\tmp\";
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTempPathW(cap: u32, out: *mut u16) -> u32 {
    let text: Vec<u16> = TEMP.encode_utf16().collect();
    // SAFETY: idem.
    unsafe { copy_out(&text, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTempPath2W(cap: u32, out: *mut u16) -> u32 {
    // SAFETY: idem.
    unsafe { GetTempPathW(cap, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTempPathA(cap: u32, out: *mut u8) -> u32 {
    // SAFETY: idem.
    unsafe { copy_out(TEMP.as_bytes(), out, cap) }
}
/// `out` tem espaço para MAX_PATH (260) unidades.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTempFileNameW(
    folder: *const u16,
    prefix: *const u16,
    unique: u32,
    out: *mut u16,
) -> u32 {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    // SAFETY: contrato da função.
    let (folder, prefix) = unsafe { (wstr(folder), wstr(prefix)) };
    let base = match full(folder) {
        Ok(b) if b.len() <= 246 => b,
        Ok(_) => return fail(error::FILENAME_EXCED_RANGE) as u32,
        Err(e) => return fail(e) as u32,
    };
    let start = if unique != 0 { unique } else { time::GetTickCount() };
    for i in 0..0xffff {
        let n = if unique != 0 { unique as u16 } else { (start.wrapping_add(i) as u16).max(1) };
        let mut name = base.clone();
        if name.last() != Some(&SLASH) {
            name.push(SLASH);
        }
        name.extend(prefix.iter().take(3));
        name.extend([12, 8, 4, 0].map(|s| u16::from(HEX[usize::from(n >> s & 15)])));
        name.extend(".tmp".encode_utf16());
        if unique == 0 {
            match open(&name, GENERIC_READ, 7, 2, NON_DIRECTORY_FILE) {
                Ok((h, _)) => close(h),
                Err(error::ALREADY_EXISTS) => continue,
                Err(e) => return fail(e) as u32,
            }
        }
        // SAFETY: no máximo 246 + 1 + 3 + 4 + 4 unidades e o zero.
        unsafe { copy_out(&name, out, 260) };
        return n.into();
    }
    fail(error::FILE_EXISTS) as u32
}

unsafe fn system_folder(text: &str, out: *mut u16, cap: u32) -> u32 {
    let text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: contrato das funções que chamam esta.
    unsafe { copy_out(&text, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowsDirectoryW(out: *mut u16, cap: u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { system_folder(r"C:\Windows", out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemDirectoryW(out: *mut u16, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { system_folder(r"C:\Windows\System32", out, cap) }
}

// ---- discos ----

/// O único disco é `C:`.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDrives() -> u32 {
    if space().is_ok() { 1 << 2 } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDriveTypeW(root: *const u16) -> u32 {
    // SAFETY: contrato da função.
    let current = current();
    let root = if root.is_null() { &current[..3] } else { unsafe { wstr(root) } };
    match stat(root) {
        Ok(_) => 3, // DRIVE_FIXED
        Err(_) => 1,
    }
}
fn space() -> Res<(u64, u64)> {
    let root: Vec<u16> = r"C:\".encode_utf16().collect();
    let (h, _) = open(&root, GENERIC_READ, 7, OPEN, DIRECTORY_FILE)?;
    let (mut b, mut io) = ([0u8; 24], [0; 2]);
    // SAFETY: área local.
    let r = ok(unsafe { nt::NtQueryVolumeInformationFile(h, &mut io, b.as_mut_ptr(), 24, info::FS_SIZE) });
    close(h);
    r?;
    let unit = u64::from(half(&b, 16)) * u64::from(half(&b, 20));
    Ok((word(&b, 0) * unit, word(&b, 8) * unit))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDiskFreeSpaceExW(
    name: *const u16,
    available: *mut u64,
    total: *mut u64,
    free: *mut u64,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if !name.is_null()
            && let Err(e) = stat(wstr(name))
        {
            return fail(e);
        }
        finish(space().map(|(size, left)| {
            for (p, v) in [(available, left), (total, size), (free, left)] {
                if !p.is_null() {
                    p.write(v);
                }
            }
        }))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDiskFreeSpaceExA(
    name: *const u8,
    available: *mut u64,
    total: *mut u64,
    free: *mut u64,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let wide = (!name.is_null()).then(|| widen(name));
        GetDiskFreeSpaceExW(wide.as_ref().map_or(null(), |w| w.as_ptr()), available, total, free)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetVolumeInformationW(
    root: *const u16,
    name: *mut u16,
    name_cap: u32,
    serial: *mut u32,
    longest: *mut u32,
    flags: *mut u32,
    system: *mut u16,
    system_cap: u32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if !root.is_null()
            && let Err(e) = stat(wstr(root))
        {
            return fail(e);
        }
        // 6: nomes em Unicode, com maiúsculas e minúsculas preservadas.
        for (p, v) in [(serial, SERIAL), (longest, 255), (flags, 6)] {
            if !p.is_null() {
                p.write(v);
            }
        }
        for (p, cap, text) in [(name, name_cap, "FUSAO DADOS"), (system, system_cap, "FAT32")] {
            if !p.is_null() && system_folder(text, p, cap) as usize != text.len() {
                return fail(error::MORE_DATA);
            }
        }
    }
    TRUE
}

/// Nenhum controle de dispositivo existe ainda.
#[unsafe(no_mangle)]
pub extern "system" fn DeviceIoControl(
    _: u64,
    _: u32,
    _: usize,
    _: u32,
    _: usize,
    _: u32,
    _: *mut u32,
    _: usize,
) -> i32 {
    fail(error::INVALID_FUNCTION)
}
