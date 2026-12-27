use crate::*;

#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeap() -> usize {
    // SAFETY: campo do PEB preenchido pela `ntdll`.
    unsafe { ((teb(teb_at::PEB) + peb::HEAP) as *const usize).read() }
}
/// Todos os heaps são o mesmo; `HeapDestroy` não libera nada.
#[unsafe(no_mangle)]
pub extern "system" fn HeapCreate(_options: u32, _initial: usize, _max: usize) -> usize {
    GetProcessHeap()
}
#[unsafe(no_mangle)]
pub extern "system" fn HeapDestroy(_heap: usize) -> i32 {
    TRUE
}

fn or_no_memory(p: *mut u8) -> *mut u8 {
    if p.is_null() {
        SetLastError(error::NOT_ENOUGH_MEMORY);
    }
    p
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapAlloc(heap: usize, flags: u32, size: usize) -> *mut u8 {
    // SAFETY: repassa o contrato.
    or_no_memory(unsafe { nt::RtlAllocateHeap(heap, flags, size) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapReAlloc(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8 {
    // SAFETY: idem.
    or_no_memory(unsafe { nt::RtlReAllocateHeap(heap, flags, p, size) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapFree(heap: usize, flags: u32, p: *mut u8) -> i32 {
    // SAFETY: idem.
    if unsafe { nt::RtlFreeHeap(heap, flags, p) } != 0 { TRUE } else { fail(error::INVALID_PARAMETER) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn HeapSize(heap: usize, flags: u32, p: *mut u8) -> usize {
    // SAFETY: idem.
    unsafe { nt::RtlSizeHeap(heap, flags, p) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocalAlloc(flags: u32, size: usize) -> *mut u8 {
    // LMEM_ZEROINIT (0x40) vira HEAP_ZERO_MEMORY (8).
    // SAFETY: idem.
    unsafe { HeapAlloc(GetProcessHeap(), if flags & 0x40 != 0 { 8 } else { 0 }, size) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocalFree(p: *mut u8) -> *mut u8 {
    // SAFETY: idem. Devolve nulo em sucesso.
    if unsafe { HeapFree(GetProcessHeap(), 0, p) } != 0 { core::ptr::null_mut() } else { p }
}

#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc(addr: usize, size: usize, kind: u32, protect: u32) -> usize {
    let (mut base, mut len) = (addr, size);
    // SAFETY: variáveis locais; o kernel valida o resto.
    let s = unsafe { nt::NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut len, kind, protect) };
    if check(s) != 0 { base } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualFree(addr: usize, size: usize, kind: u32) -> i32 {
    if kind == ntabi::mem::RELEASE && size != 0 {
        return fail(error::INVALID_PARAMETER);
    }
    let (mut base, mut len) = (addr, size);
    // SAFETY: idem.
    check(unsafe { nt::NtFreeVirtualMemory(CURRENT_PROCESS, &mut base, &mut len, kind) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualProtect(addr: usize, size: usize, protect: u32, old: *mut u32) -> i32 {
    let (mut base, mut len) = (addr, size);
    // SAFETY: idem.
    check(unsafe { nt::NtProtectVirtualMemory(CURRENT_PROCESS, &mut base, &mut len, protect, old) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualQuery(addr: usize, out: *mut u8, len: usize) -> usize {
    // SAFETY: idem.
    let s = unsafe { nt::NtQueryVirtualMemory(CURRENT_PROCESS, addr, 0, out, len, core::ptr::null_mut()) };
    if check(s) != 0 { 48 } else { 0 }
}
