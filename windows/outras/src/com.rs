//! O que há de COM no Fusao.
//!
//! - A lista de aparelhos de som (`IMMDeviceEnumerator`, em `wasapi`), a única classe que o
//!   Fusao tem; as outras que `CoCreateInstance` conhece vêm das DLLs de som do disco.
//! - A memória do COM como objeto (`IMalloc`), a mesma de `CoTaskMemAlloc`.
//!
//! Os objetos que não guardam nada são fixos, e não precisam ser contados.

use super::{CoTaskMemAlloc, CoTaskMemFree, CoTaskMemRealloc, GetProcAddress, LoadLibraryA, RtlSizeHeap};
use core::ptr::from_ref;

pub const NO_INTERFACE: u32 = 0x8000_4002;
pub const POINTER: u32 = 0x8000_4003;
pub const INVALID_ARGUMENT: u32 = 0x8007_0057;
pub const NOT_FOUND: u32 = 0x8007_0490;
const CLASS_NOT_REGISTERED: u32 = 0x8004_0154;
const NO_AGGREGATION: u32 = 0x8004_0110;

/// Um GUID, na ordem em que o texto dele é escrito.
pub const fn guid(v: u128) -> [u8; 16] {
    let b = v.to_be_bytes();
    [b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]
}
pub const UNKNOWN: [u8; 16] = guid(0x00000000_0000_0000_c000_000000000046);
const ENUMERATOR_CLASS: [u8; 16] = guid(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const ENUMERATOR: [u8; 16] = guid(0xa95664d2_9614_4f35_a746_de8db63617e6);
const MALLOC: [u8; 16] = guid(0x00000002_0000_0000_c000_000000000046);

pub type This = *const usize;
pub type Id = *const [u8; 16];

/// Todo objeto COM começa com o endereço da tabela de funções.
#[repr(C)]
pub struct Object<T: 'static>(pub &'static T);

#[repr(C)]
pub struct Unknown {
    pub query: unsafe extern "system" fn(This, Id, *mut usize) -> u32,
    pub add: extern "system" fn(This) -> u32,
    pub release: extern "system" fn(This) -> u32,
}
#[repr(C)]
struct Malloc {
    base: Unknown,
    alloc: extern "system" fn(This, usize) -> *mut u8,
    realloc: unsafe extern "system" fn(This, *mut u8, usize) -> *mut u8,
    free: unsafe extern "system" fn(This, *mut u8),
    size: unsafe extern "system" fn(This, *const u8) -> usize,
    did_alloc: extern "system" fn(This, *const u8) -> i32,
    minimize: extern "system" fn(This),
}

static THE_MALLOC: Object<Malloc> = Object(&Malloc {
    base: Unknown { query: query_malloc, add: count, release: count },
    alloc,
    realloc,
    free,
    size,
    did_alloc,
    minimize,
});
/// Entrega `object` se `id` for uma das interfaces dele.
///
/// # Safety
/// `id` aponta para um GUID, e `out` é nulo ou o lugar de um ponteiro.
pub unsafe fn query(object: usize, own: &[u8; 16], id: Id, out: *mut usize) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de quem chama.
    unsafe {
        let known = *id == UNKNOWN || *id == *own;
        out.write(if known { object } else { 0 });
        if known { 0 } else { NO_INTERFACE }
    }
}
pub extern "system" fn count(_: This) -> u32 {
    1
}
/// Escreve um resultado e devolve `code`.
///
/// # Safety
/// `out` é nulo ou o lugar de um `T`.
pub unsafe fn give<T>(out: *mut T, value: T, code: u32) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de quem chama; os programas nem sempre alinham.
    unsafe { out.write_unaligned(value) };
    code
}

/// Só existem a lista de aparelhos de som e as classes de [`LIBRARIES`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CoCreateInstance(class: Id, outer: usize, _context: u32, id: Id, out: *mut usize) -> u32 {
    if out.is_null() || class.is_null() || id.is_null() {
        return POINTER;
    }
    // SAFETY: contrato da função.
    unsafe {
        out.write(0);
        match *class {
            ENUMERATOR_CLASS if outer != 0 => NO_AGGREGATION,
            ENUMERATOR_CLASS => query(crate::wasapi::enumerator(), &ENUMERATOR, id, out),
            _ => from_library(class, outer, id, out),
        }
    }
}

/// Classes de som mais antigas, com a DLL que faz os objetos.
const LIBRARIES: [([u8; 16], &core::ffi::CStr); 3] = [
    (guid(0x5a508685_a254_4fba_9b82_9a24b00306af), c"xaudio2_7.dll"),
    (guid(0x47d4d946_62e8_11cf_93bc_444553540000), c"dsound.dll"),
    (guid(0x3901cc3f_84b5_4fa4_ba35_aa8172b8a09b), c"dsound.dll"),
];
#[repr(C)]
struct Factory {
    base: Unknown,
    create: unsafe extern "system" fn(This, usize, Id, *mut usize) -> u32,
}
/// # Safety
/// Contrato de `CoCreateInstance`, com ponteiros já conferidos.
unsafe fn from_library(class: Id, outer: usize, id: Id, out: *mut usize) -> u32 {
    const FACTORY: [u8; 16] = guid(0x00000001_0000_0000_c000_000000000046);
    type GetClass = unsafe extern "system" fn(Id, Id, *mut *const Object<Factory>) -> u32;
    // SAFETY: garantido por quem chama; as assinaturas são as que o COM define.
    unsafe {
        let Some((_, name)) = LIBRARIES.iter().find(|l| l.0 == *class) else { return CLASS_NOT_REGISTERED };
        let entry = GetProcAddress(LoadLibraryA(name.as_ptr().cast()), c"DllGetClassObject".as_ptr().cast());
        if entry == 0 {
            return CLASS_NOT_REGISTERED;
        }
        let mut factory = core::ptr::null();
        let code = core::mem::transmute::<usize, GetClass>(entry)(class, &FACTORY, &mut factory);
        if code != 0 || factory.is_null() {
            return code;
        }
        let table = (*factory).0;
        let code = (table.create)(factory.cast(), outer, id, out);
        (table.base.release)(factory.cast());
        code
    }
}

unsafe extern "system" fn query_malloc(this: This, id: Id, out: *mut usize) -> u32 {
    // SAFETY: contrato de `QueryInterface`.
    unsafe { query(this.addr(), &MALLOC, id, out) }
}
extern "system" fn alloc(_: This, len: usize) -> *mut u8 {
    CoTaskMemAlloc(len)
}
unsafe extern "system" fn realloc(_: This, p: *mut u8, len: usize) -> *mut u8 {
    // SAFETY: contrato de `Realloc`, o mesmo de `CoTaskMemRealloc`.
    unsafe {
        if len == 0 && !p.is_null() {
            CoTaskMemFree(p);
            return core::ptr::null_mut();
        }
        CoTaskMemRealloc(p, len)
    }
}
unsafe extern "system" fn free(_: This, p: *mut u8) {
    // SAFETY: contrato de `Free`, o mesmo de `CoTaskMemFree`.
    unsafe { CoTaskMemFree(p) };
}
unsafe extern "system" fn size(_: This, p: *const u8) -> usize {
    if p.is_null() {
        return usize::MAX;
    }
    // SAFETY: contrato de `GetSize`: `p` veio de `Alloc`.
    unsafe { RtlSizeHeap(0, 0, p) }
}
/// -1: não dá para saber.
extern "system" fn did_alloc(_: This, _: *const u8) -> i32 {
    -1
}
extern "system" fn minimize(_: This) {}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CoGetMalloc(context: u32, out: *mut usize) -> u32 {
    if context != 1 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: contrato da função.
    unsafe { give(out, from_ref(&THE_MALLOC).addr(), 0) }
}
