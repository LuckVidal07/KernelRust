//! Os poucos objetos COM do Fusao. Nenhum guarda nada, por isso são fixos e não precisam ser
//! contados.
//!
//! - A lista de aparelhos de som do Windows moderno (`IMMDeviceEnumerator`), a única classe que
//!   `CoCreateInstance` cria. O Fusao ainda não tem som, então ela está sempre vazia, como num
//!   PC sem placa: os programas contam com a lista existir e só depois veem que não há nada nela.
//! - A memória do COM como objeto (`IMalloc`), a mesma de `CoTaskMemAlloc`.

use super::{CoTaskMemAlloc, CoTaskMemFree, CoTaskMemRealloc, RtlSizeHeap};
use core::ptr::from_ref;

const NO_INTERFACE: u32 = 0x8000_4002;
const POINTER: u32 = 0x8000_4003;
const INVALID_ARGUMENT: u32 = 0x8007_0057;
const NOT_FOUND: u32 = 0x8007_0490;
const CLASS_NOT_REGISTERED: u32 = 0x8004_0154;
const NO_AGGREGATION: u32 = 0x8004_0110;

/// Um GUID, na ordem em que o texto dele é escrito.
const fn guid(v: u128) -> [u8; 16] {
    let b = v.to_be_bytes();
    [b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]
}
const UNKNOWN: [u8; 16] = guid(0x00000000_0000_0000_c000_000000000046);
const ENUMERATOR_CLASS: [u8; 16] = guid(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const ENUMERATOR: [u8; 16] = guid(0xa95664d2_9614_4f35_a746_de8db63617e6);
const MALLOC: [u8; 16] = guid(0x00000002_0000_0000_c000_000000000046);
const COLLECTION: [u8; 16] = guid(0x0bd7a1be_7a1a_44db_8397_cc5392387b5e);

type This = *const usize;
type Id = *const [u8; 16];

/// Todo objeto COM começa com o endereço da tabela de funções.
#[repr(C)]
struct Object<T: 'static>(&'static T);

#[repr(C)]
struct Unknown {
    query: unsafe extern "system" fn(This, Id, *mut usize) -> u32,
    add: extern "system" fn(This) -> u32,
    release: extern "system" fn(This) -> u32,
}
#[repr(C)]
struct Enumerator {
    base: Unknown,
    list: unsafe extern "system" fn(This, u32, u32, *mut usize) -> u32,
    default: unsafe extern "system" fn(This, u32, u32, *mut usize) -> u32,
    device: unsafe extern "system" fn(This, *const u16, *mut usize) -> u32,
    register: extern "system" fn(This, usize) -> u32,
    unregister: extern "system" fn(This, usize) -> u32,
}
#[repr(C)]
struct Collection {
    base: Unknown,
    count: unsafe extern "system" fn(This, *mut u32) -> u32,
    item: unsafe extern "system" fn(This, u32, *mut usize) -> u32,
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
static THE_ENUMERATOR: Object<Enumerator> = Object(&Enumerator {
    base: Unknown { query: query_enumerator, add: count, release: count },
    list,
    default: no_default,
    device: no_device,
    register,
    unregister: register,
});
static THE_COLLECTION: Object<Collection> = Object(&Collection {
    base: Unknown { query: query_collection, add: count, release: count },
    count: no_devices,
    item: no_item,
});

/// Entrega `object` se `id` for uma das interfaces dele.
///
/// # Safety
/// `id` aponta para um GUID, e `out` é nulo ou o lugar de um ponteiro.
unsafe fn query(object: usize, own: &[u8; 16], id: Id, out: *mut usize) -> u32 {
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
unsafe extern "system" fn query_enumerator(this: This, id: Id, out: *mut usize) -> u32 {
    // SAFETY: contrato de `QueryInterface`.
    unsafe { query(this.addr(), &ENUMERATOR, id, out) }
}
unsafe extern "system" fn query_collection(this: This, id: Id, out: *mut usize) -> u32 {
    // SAFETY: idem.
    unsafe { query(this.addr(), &COLLECTION, id, out) }
}
extern "system" fn count(_: This) -> u32 {
    1
}
/// Escreve um ponteiro de saída e devolve `code`.
///
/// # Safety
/// `out` é nulo ou o lugar de um ponteiro.
unsafe fn give(out: *mut usize, value: usize, code: u32) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de quem chama.
    unsafe { out.write(value) };
    code
}
unsafe extern "system" fn list(_: This, _flow: u32, _states: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `EnumAudioEndpoints`.
    unsafe { give(out, from_ref(&THE_COLLECTION).addr(), 0) }
}
unsafe extern "system" fn no_default(_: This, _flow: u32, _role: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetDefaultAudioEndpoint`.
    unsafe { give(out, 0, NOT_FOUND) }
}
unsafe extern "system" fn no_device(_: This, _id: *const u16, out: *mut usize) -> u32 {
    // SAFETY: contrato de `GetDevice`.
    unsafe { give(out, 0, NOT_FOUND) }
}
/// Quem pede para ser avisado de mudanças nunca é chamado: não há o que mudar.
extern "system" fn register(_: This, client: usize) -> u32 {
    if client == 0 { POINTER } else { 0 }
}
unsafe extern "system" fn no_devices(_: This, out: *mut u32) -> u32 {
    if out.is_null() {
        return POINTER;
    }
    // SAFETY: contrato de `GetCount`.
    unsafe { out.write(0) };
    0
}
unsafe extern "system" fn no_item(_: This, _: u32, out: *mut usize) -> u32 {
    // SAFETY: contrato de `Item`.
    unsafe { give(out, 0, INVALID_ARGUMENT) }
}

/// Só a classe acima existe.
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
            ENUMERATOR_CLASS => query_enumerator(from_ref(&THE_ENUMERATOR).cast(), id, out),
            _ => CLASS_NOT_REGISTERED,
        }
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
