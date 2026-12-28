//! Arquivos mapeados na memória e memória dividida entre processos (`CreateFileMapping`).

use crate::*;
use core::ptr::null;
use ntabi::mem;

const INVALID: u64 = u64::MAX;

/// Opções `SEC_*`, que vêm junto com a proteção.
const OPTIONS: u32 = 0xff00_0000;
const COMMIT: u32 = 0x800_0000;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileMappingW(
    h: u64,
    security: usize,
    protect: u32,
    high: u32,
    low: u32,
    name: *const u16,
) -> u64 {
    let size = u64::from(high) << 32 | u64::from(low);
    let options = if protect & OPTIONS == 0 { COMMIT } else { protect & OPTIONS };
    let file = if h == INVALID { 0 } else { h };
    // SAFETY: contrato da função; `size` só é lido durante a chamada.
    unsafe {
        sync::create(security, name, |out, o| {
            nt::NtCreateSection(out, 0xf_001f, o.addr(), &size, protect & !OPTIONS, options, file)
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileMappingA(
    h: u64,
    security: usize,
    protect: u32,
    high: u32,
    low: u32,
    name: *const u8,
) -> u64 {
    // SAFETY: contrato da função.
    unsafe {
        let name = sync::optional(name);
        CreateFileMappingW(h, security, protect, high, low, name.as_ref().map_or(null(), |n| n.as_ptr()))
    }
}
/// O nó de memória preferido não importa: só há um.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileMappingNumaW(
    h: u64,
    security: usize,
    protect: u32,
    high: u32,
    low: u32,
    name: *const u16,
    _node: u32,
) -> u64 {
    // SAFETY: idem.
    unsafe { CreateFileMappingW(h, security, protect, high, low, name) }
}

#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileEx(h: u64, access: u32, high: u32, low: u32, len: usize, want: usize) -> usize {
    const COPY: u32 = 1;
    const WRITE: u32 = 2;
    const EXECUTE: u32 = 0x20;
    // A permissão de gravar inclui a de ler e vale mais que a cópia.
    let protect = match (access & (WRITE | COPY), access & EXECUTE != 0) {
        (0, false) => mem::READONLY,
        (0, true) => mem::EXECUTE_READ,
        (COPY, false) => mem::WRITECOPY,
        (COPY, true) => mem::EXECUTE_WRITECOPY,
        (_, false) => mem::READWRITE,
        (_, true) => mem::EXECUTE_READWRITE,
    };
    let offset = i64::from(high) << 32 | i64::from(low);
    let (mut base, mut len) = (want, len);
    // SAFETY: variáveis locais.
    let s = unsafe { nt::NtMapViewOfSection(h, CURRENT_PROCESS, &mut base, 0, 0, &offset, &mut len, 2, 0, protect) };
    if check(s) != 0 { base } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFile(h: u64, access: u32, high: u32, low: u32, len: usize) -> usize {
    MapViewOfFileEx(h, access, high, low, len, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileExNuma(
    h: u64,
    access: u32,
    high: u32,
    low: u32,
    len: usize,
    want: usize,
    _node: u32,
) -> usize {
    MapViewOfFileEx(h, access, high, low, len, want)
}

/// Tamanho da vista que começa em `base`, em páginas inteiras.
pub fn length(base: usize) -> Option<usize> {
    let mut about = [0usize; 6];
    // SAFETY: variável local do tamanho de MEMORY_BASIC_INFORMATION.
    let n = unsafe { memory::VirtualQuery(base, about.as_mut_ptr().cast(), size_of_val(&about)) };
    let mapped = about[5] as u32 == mem::MAPPED;
    (n != 0 && about[1] == base && mapped).then_some(about[3])
}

#[unsafe(no_mangle)]
pub extern "system" fn FlushViewOfFile(at: usize, len: usize) -> i32 {
    let (mut at, mut len, mut iosb) = (at, len, [0; 2]);
    // SAFETY: variáveis locais.
    check(unsafe { nt::NtFlushVirtualMemory(CURRENT_PROCESS, &mut at, &mut len, &mut iosb) })
}
#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFile(at: usize) -> i32 {
    // SAFETY: o kernel só desfaz o que é uma vista.
    check(unsafe { nt::NtUnmapViewOfSection(CURRENT_PROCESS, at) })
}
#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFileEx(at: usize, _flags: u32) -> i32 {
    UnmapViewOfFile(at)
}
