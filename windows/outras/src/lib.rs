//! O pouco que existe de várias DLLs pequenas do Windows: `advapi32`, `bcrypt`,
//! `bcryptprimitives`, `combase`, `crypt32`, `imm32`, `ole32`, `oleaut32`, `powrprof`,
//! `rpcrt4`, `setupapi`, `shell32`, `userenv`, `version`, `winmm` e `avrt`. A `ntdll` traz esta quando
//! um programa pede qualquer uma delas.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod crypt32;

use apoio::{memcpy, wstr};
use core::ptr::null_mut;

apoio::no_cxx!();

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn FusaoRandom(buffer: *mut u8, len: usize) -> u32;
    fn RtlSizeHeap(heap: usize, flags: u32, p: *const u8) -> usize;
    fn RtlAllocateHeap(heap: usize, flags: u32, size: usize) -> *mut u8;
    fn RtlReAllocateHeap(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
    fn RtlFreeHeap(heap: usize, flags: u32, p: *mut u8) -> u32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetLastError(code: u32);
    fn LoadLibraryA(name: *const u8) -> usize;
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
    fn GetProcessHeap() -> usize;
    fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32;
}

struct Heap;
// SAFETY: o heap do processo devolve blocos exclusivos, alinhados a 16 bytes; pedidos com
// alinhamento maior são recusados.
unsafe impl core::alloc::GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        if l.align() > 16 {
            return null_mut();
        }
        // SAFETY: chamada simples.
        unsafe { RtlAllocateHeap(GetProcessHeap(), 0, l.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: core::alloc::Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { RtlFreeHeap(GetProcessHeap(), 0, p) };
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

const ACCESS_DENIED: u32 = 5;
const NOT_SUPPORTED: u32 = 50;

fn fail(code: u32) -> i32 {
    // SAFETY: chamada simples.
    unsafe { SetLastError(code) };
    0
}

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}

mod com;
mod devices;
mod registry;
mod sddl;
mod shell;
mod sound;
mod wasapi;
mod wave;

// ---- bytes aleatórios ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ProcessPrng(buffer: *mut u8, len: usize) -> i32 {
    for at in (0..len).step_by(256) {
        // SAFETY: contrato da função.
        if unsafe { FusaoRandom(buffer.add(at), (len - at).min(256)) } != 0 {
            // O contrato diz que nunca falha: melhor parar do que devolver bytes previsíveis.
            apoio::fail_fast();
        }
    }
    1
}
/// `RtlGenRandom`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemFunction036(buffer: *mut u8, len: u32) -> u8 {
    // SAFETY: idem.
    unsafe { ProcessPrng(buffer, len as usize) as u8 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn BCryptGenRandom(_: usize, buffer: *mut u8, len: u32, _flags: u32) -> u32 {
    // SAFETY: idem.
    unsafe { ProcessPrng(buffer, len as usize) };
    0
}
/// O provedor existe só para gerar bytes aleatórios.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CryptAcquireContextW(
    out: *mut usize,
    _container: *const u16,
    _provider: *const u16,
    _kind: u32,
    _flags: u32,
) -> i32 {
    // SAFETY: idem.
    unsafe { out.write(1) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CryptAcquireContextA(o: *mut usize, _: *const u8, _: *const u8, _: u32, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { o.write(1) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CryptGenRandom(_: usize, len: u32, buffer: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { ProcessPrng(buffer, len as usize) }
}
const STATUS_NOT_SUPPORTED: u32 = 0xc000_00bb;
constant! {
    CryptReleaseContext(usize, u32) -> i32 = 1;
    CryptCreateHash(usize, u32, usize, u32, usize) -> i32 = fail(NOT_SUPPORTED);
    BCryptOpenAlgorithmProvider(usize, usize, usize, u32) -> u32 = STATUS_NOT_SUPPORTED;
    BCryptCloseAlgorithmProvider(usize, u32) -> u32 = 0;
}

/// Adivinha se um arquivo está em UTF-16: pela marca do começo, ou por ter metade dos bytes
/// zerados. `tests` entra com o que conferir e sai com o que deu certo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsTextUnicode(p: *const u8, len: i32, tests: *mut u32) -> i32 {
    const ZEROS: u32 = 2;
    const SIGNATURE: u32 = 8;
    // SAFETY: contrato da função.
    unsafe {
        let b = core::slice::from_raw_parts(p, len.max(0) as usize);
        let zeros = b.iter().skip(1).step_by(2).filter(|&&c| c == 0).count();
        let found = if b.starts_with(&[0xff, 0xfe]) { SIGNATURE } else { 0 }
            | if b.len() % 2 == 0 && zeros * 4 > b.len() { ZEROS } else { 0 };
        if !tests.is_null() {
            tests.write(tests.read() & found);
        }
        (found != 0).into()
    }
}

// ---- usuário, permissões e registro de eventos ----

// Só há um usuário, sem permissões especiais a pedir.
constant! {
    OpenProcessToken(u64, u32, usize) -> i32 = fail(ACCESS_DENIED);
    OpenThreadToken(u64, u32, i32, usize) -> i32 = fail(1008);
    GetTokenInformation(u64, u32, usize, u32, usize) -> i32 = fail(ACCESS_DENIED);
    AdjustTokenPrivileges(u64, i32, usize, u32, usize, usize) -> i32 = fail(ACCESS_DENIED);
    LookupPrivilegeValueA(usize, usize, usize) -> i32 = fail(1313);
    LookupPrivilegeValueW(usize, usize, usize) -> i32 = fail(1313);
    RegisterEventSourceW(usize, usize) -> usize = fail(NOT_SUPPORTED) as usize;
    DeregisterEventSource(usize) -> i32 = 1;
    ReportEventW(usize, u16, u16, u32, usize, u16, u32, usize, usize) -> i32 = fail(NOT_SUPPORTED);
    // Ninguém escuta o que os programas contam ao rastreamento de eventos (ETW).
    EventUnregister(u64) -> u32 = 0;
    EventSetInformation(u64, u32, usize, u32) -> u32 = 0;
    EventEnabled(u64, usize) -> u8 = 0;
    EventProviderEnabled(u64, u8, u64) -> u8 = 0;
    EventWrite(u64, usize, u32, usize) -> u32 = 0;
    EventWriteTransfer(u64, usize, usize, usize, u32, usize) -> u32 = 0;
    ImpersonateLoggedOnUser(u64) -> i32 = fail(ACCESS_DENIED);
    RevertToSelf() -> i32 = 1;
    // Os arquivos não têm listas de permissões.
    GetFileSecurityW(usize, u32, usize, u32, usize) -> i32 = fail(NOT_SUPPORTED);
    SetFileSecurityW(usize, u32, usize) -> i32 = fail(NOT_SUPPORTED);
    CredReadW(usize, u32, u32, usize) -> i32 = fail(1168);
    CredWriteW(usize, u32) -> i32 = fail(NOT_SUPPORTED);
    CredDeleteW(usize, u32, u32) -> i32 = fail(1168);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn EventRegister(_provider: usize, _callback: usize, _context: usize, out: *mut u64) -> u32 {
    if out.is_null() {
        return 87;
    }
    // SAFETY: contrato da função.
    unsafe { out.write(1) };
    0
}

/// Um número que não se repete enquanto o programa roda.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AllocateLocallyUniqueId(out: *mut u64) -> i32 {
    use core::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0x1000);
    // SAFETY: contrato da função; o LUID só pede alinhamento de 4 bytes.
    unsafe { out.write_unaligned(NEXT.fetch_add(1, Ordering::Relaxed)) };
    1
}

/// As classes do Windows Runtime também não existem.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RoGetActivationFactory(_class: usize, _id: usize, out: *mut usize) -> u32 {
    if !out.is_null() {
        // SAFETY: contrato da função.
        unsafe { out.write(0) };
    }
    0x8004_0154
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CoIncrementMTAUsage(out: *mut usize) -> u32 {
    if out.is_null() {
        return 0x8007_0057;
    }
    // SAFETY: contrato da função; o valor só volta em `CoDecrementMTAUsage`.
    unsafe { out.write(1) };
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn CoDecrementMTAUsage(_cookie: usize) -> u32 {
    0
}

/// Copia com terminador; `cap` entra com o espaço e sai com o tamanho, contando o zero.
unsafe fn sized(text: &[u16], out: *mut u16, cap: *mut u32) -> i32 {
    let need = text.len() as u32 + 1;
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let room = cap.replace(need);
        if out.is_null() || room < need {
            return fail(122); // ERROR_INSUFFICIENT_BUFFER
        }
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
        out.add(text.len()).write(0);
    }
    1
}
/// Valor de uma variável de ambiente; `f` recebe um texto vazio se ela não existir.
fn with_variable<R>(name: &str, f: impl FnOnce(&[u16]) -> R) -> R {
    let (mut key, mut value) = ([0u16; 32], [0u16; 300]);
    key.iter_mut().zip(name.encode_utf16()).for_each(|(k, c)| *k = c);
    // SAFETY: áreas locais; o nome é curto e termina em zero.
    let n = unsafe { GetEnvironmentVariableW(key.as_ptr(), value.as_mut_ptr(), 300) } as usize;
    f(value.get(..n).unwrap_or(&[]))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetUserNameW(out: *mut u16, cap: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    with_variable("USERNAME", |v| unsafe { sized(v, out, cap) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetUserProfileDirectoryW(_token: u64, out: *mut u16, cap: *mut u32) -> i32 {
    // SAFETY: idem.
    with_variable("USERPROFILE", |v| unsafe { sized(v, out, cap) })
}

// ---- memória e textos do COM ----

// Quase não há classes: a única que `CoCreateInstance` cria está em `com`.
constant! {
    CoInitialize(usize) -> u32 = 0;
    CoInitializeEx(usize, u32) -> u32 = 0;
    CoInitializeSecurity(usize, i32, usize, usize, u32, u32, usize, u32, usize) -> u32 = 0;
    CoUninitialize() -> () = ();
    CoCreateFreeThreadedMarshaler(usize, usize) -> u32 = 0x8000_4001;
    RoInitialize(u32) -> u32 = 0;
    RoUninitialize() -> () = ();
    RoOriginateErrorW(u32, u32, usize) -> i32 = 0;
    // Nada é arrastado de um programa para outro: uma janela pode se oferecer, mas nunca recebe.
    OleInitialize(usize) -> u32 = 0;
    OleUninitialize() -> () = ();
    RegisterDragDrop(usize, usize) -> u32 = 0;
    RevokeDragDrop(usize) -> u32 = 0;
    ReleaseStgMedium(usize) -> () = ();
    GetErrorInfo(u32, usize) -> u32 = 1;
    SetErrorInfo(u32, usize) -> u32 = 0;
    VariantInit(*mut [u64; 3]) -> () = ();
}
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemAlloc(size: usize) -> *mut u8 {
    // SAFETY: chamada simples.
    unsafe { RtlAllocateHeap(0, 0, size) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CoTaskMemRealloc(p: *mut u8, size: usize) -> *mut u8 {
    if p.is_null() {
        return CoTaskMemAlloc(size);
    }
    // SAFETY: contrato da função.
    unsafe { RtlReAllocateHeap(0, 0, p, size) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CoTaskMemFree(p: *mut u8) {
    if !p.is_null() {
        // SAFETY: idem.
        unsafe { RtlFreeHeap(0, 0, p) };
    }
}
const VT_BSTR: u16 = 8;
const VT_LPSTR: u16 = 30;
const VT_LPWSTR: u16 = 31;
const VT_BLOB: u16 = 65;
/// Só os tipos que guardam texto têm o que devolver.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PropVariantClear(p: *mut [u64; 3]) -> u32 {
    if p.is_null() {
        return 0;
    }
    // SAFETY: contrato da função.
    unsafe {
        let value = &mut *p;
        match value[0] as u16 {
            VT_BSTR => SysFreeString(value[1] as *mut u16),
            VT_LPSTR | VT_LPWSTR => CoTaskMemFree(value[1] as *mut u8),
            VT_BLOB => CoTaskMemFree(value[2] as *mut u8),
            _ => {}
        }
        *value = [0; 3];
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PropVariantCopy(to: *mut [u64; 3], from: *const [u64; 3]) -> u32 {
    const OUT_OF_MEMORY: u32 = 0x8007_000e;
    // SAFETY: contrato da função; os textos terminam em zero, menos o BSTR, que tem o tamanho antes.
    unsafe {
        let mut value = from.read();
        if value[0] as u16 == VT_BLOB {
            let len = value[1] as u32 as usize;
            let new = CoTaskMemAlloc(len);
            if new.is_null() {
                return OUT_OF_MEMORY;
            }
            new.copy_from_nonoverlapping(value[2] as *const u8, len);
            value[2] = new.addr() as u64;
            to.write(value);
            return 0;
        }
        let old = value[1] as *const u8;
        if !old.is_null() {
            let copy = match value[0] as u16 {
                VT_BSTR => SysAllocStringByteLen(old, SysStringByteLen(old.cast())).cast::<u8>(),
                kind @ (VT_LPSTR | VT_LPWSTR) => {
                    let size = if kind == VT_LPSTR {
                        (0..).take_while(|&i| *old.add(i) != 0).count() + 1
                    } else {
                        2 * (wstr(old.cast()).len() + 1)
                    };
                    let new = CoTaskMemAlloc(size);
                    if !new.is_null() {
                        new.copy_from_nonoverlapping(old, size);
                    }
                    new
                }
                _ => old.cast_mut(),
            };
            if copy.is_null() {
                return OUT_OF_MEMORY;
            }
            value[1] = copy.addr() as u64;
        }
        to.write(value);
    }
    0
}
/// O número inteiro guardado no valor, se for um.
unsafe fn integer(p: *const [u64; 3]) -> Option<i128> {
    // SAFETY: contrato de quem chama.
    let value = unsafe { p.read() };
    let n = value[1];
    Some(match value[0] as u16 {
        0 => 0,
        2 => i128::from(n as i16),
        3 | 22 => i128::from(n as i32),
        11 => i128::from(n as i16 != 0),
        16 => i128::from(n as i8),
        17 => i128::from(n as u8),
        18 => i128::from(n as u16),
        19 | 23 => i128::from(n as u32),
        20 => i128::from(n as i64),
        21 => i128::from(n),
        _ => return None,
    })
}
const TYPE_MISMATCH: u32 = 0x8002_0005;
macro_rules! to_integer {
    ($($name:ident $t:ty),* $(,)?) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(p: *const [u64; 3], out: *mut $t) -> u32 {
            const OVERFLOW: u32 = 0x8007_0216;
            // SAFETY: contrato da função.
            unsafe {
                let Some(n) = integer(p) else { return TYPE_MISMATCH };
                let Ok(n) = <$t>::try_from(n) else { return OVERFLOW };
                out.write(n);
            }
            0
        }
    )*};
}
to_integer! {
    PropVariantToInt16 i16, PropVariantToInt32 i32, PropVariantToInt64 i64,
    PropVariantToUInt16 u16, PropVariantToUInt32 u32, PropVariantToUInt64 u64,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PropVariantToBoolean(p: *const [u64; 3], out: *mut i32) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some(n) = integer(p) else { return TYPE_MISMATCH };
        out.write((n != 0).into());
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PropVariantToDouble(p: *const [u64; 3], out: *mut f64) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        out.write(match (*p)[0] as u16 {
            4 => f32::from_bits((*p)[1] as u32).into(),
            5 => f64::from_bits((*p)[1]),
            _ => match integer(p) {
                Some(n) => n as f64,
                None => return TYPE_MISMATCH,
            },
        });
    }
    0
}
constant! {
    PropVariantToBSTR(usize, *mut usize) -> u32 = TYPE_MISMATCH;
}
/// Só compara números inteiros; o resto é diferente.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PropVariantCompareEx(a: *const [u64; 3], b: *const [u64; 3], _: u32, _: u32) -> i32 {
    // SAFETY: contrato da função.
    match unsafe { (integer(a), integer(b)) } {
        (Some(a), Some(b)) => a.cmp(&b) as i32,
        _ => -1,
    }
}
/// `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`. Não há nomes registrados para procurar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CLSIDFromString(text: *const u16, out: *mut [u8; 16]) -> u32 {
    const CO_E_CLASSSTRING: u32 = 0x8004_01f3;
    // SAFETY: contrato da função.
    unsafe {
        out.write([0; 16]);
        if text.is_null() {
            return 0;
        }
        let Some(id) = parse_id(wstr(text)) else { return CO_E_CLASSSTRING };
        out.write(id);
    }
    0
}
fn parse_id(text: &[u16]) -> Option<[u8; 16]> {
    let inner = text.strip_prefix(&[u16::from(b'{')])?.strip_suffix(&[u16::from(b'}')])?;
    if inner.len() != 36 {
        return None;
    }
    let mut digits = [0u8; 32];
    let mut n = 0;
    for (i, &c) in inner.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            (c == u16::from(b'-')).then_some(())?;
        } else {
            digits[n] = char::from_u32(c.into())?.to_digit(16)? as u8;
            n += 1;
        }
    }
    let mut out = [0; 16];
    for (i, &at) in TEXT_ORDER.iter().enumerate() {
        out[at] = digits[2 * i] << 4 | digits[2 * i + 1];
    }
    Some(out)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IIDFromString(text: *const u16, out: *mut [u8; 16]) -> u32 {
    // SAFETY: contrato da função.
    unsafe { CLSIDFromString(text, out) }
}

/// BSTR: o tamanho em bytes fica nos quatro bytes antes do texto.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysAllocStringLen(src: *const u16, len: u32) -> *mut u16 {
    let bytes = len as usize * 2;
    // SAFETY: contrato da função; o bloco tem 8 bytes antes e o zero depois.
    unsafe {
        let p = RtlAllocateHeap(0, 8, bytes + 16);
        if p.is_null() {
            return null_mut();
        }
        p.add(4).cast::<u32>().write(bytes as u32);
        if !src.is_null() {
            memcpy(p.add(8), src.cast(), bytes);
        }
        p.add(8).cast()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysAllocString(src: *const u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { if src.is_null() { null_mut() } else { SysAllocStringLen(src, wstr(src).len() as u32) } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysFreeString(p: *mut u16) {
    if !p.is_null() {
        // SAFETY: idem.
        unsafe { RtlFreeHeap(0, 0, p.cast::<u8>().sub(8)) };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysStringLen(p: *const u16) -> u32 {
    // SAFETY: idem.
    if p.is_null() { 0 } else { unsafe { p.cast::<u32>().sub(1).read() / 2 } }
}

/// Como `SysAllocStringLen`, com o tamanho em bytes, que pode ser ímpar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysAllocStringByteLen(src: *const u8, len: u32) -> *mut u16 {
    // SAFETY: idem; cabe um caractere a mais, e o tamanho certo é escrito depois.
    unsafe {
        let p = SysAllocStringLen(null_mut(), len.div_ceil(2));
        if !p.is_null() {
            p.cast::<u32>().sub(1).write(len);
            if !src.is_null() {
                memcpy(p.cast(), src, len as usize);
            }
        }
        p
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SysStringByteLen(p: *const u16) -> u32 {
    // SAFETY: idem.
    if p.is_null() { 0 } else { unsafe { p.cast::<u32>().sub(1).read() } }
}
/// Junta dois textos em um novo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VarBstrCat(a: *const u16, b: *const u16, out: *mut *mut u16) -> u32 {
    if out.is_null() {
        return 0x8007_0057;
    }
    // SAFETY: idem; o texto novo tem lugar para os dois.
    unsafe {
        let (n, m) = (SysStringByteLen(a) as usize, SysStringByteLen(b) as usize);
        let new = SysAllocStringByteLen(null_mut(), (n + m) as u32);
        if !new.is_null() {
            let bytes = new.cast::<u8>();
            if n > 0 {
                bytes.copy_from_nonoverlapping(a.cast(), n);
            }
            if m > 0 {
                bytes.add(n).copy_from_nonoverlapping(b.cast(), m);
            }
        }
        out.write(new);
        if new.is_null() { 0x8007_000e } else { 0 }
    }
}
/// Um VARIANT começa como um PROPVARIANT, e os textos dele são todos BSTR.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VariantClear(p: *mut [u64; 3]) -> u32 {
    // SAFETY: idem.
    unsafe {
        if (*p)[0] as u16 == VT_BSTR {
            SysFreeString((*p)[1] as *mut u16);
        }
        // O resto fica como estava, como no Windows.
        (*p)[0] &= !0xffff;
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VariantCopy(to: *mut [u64; 3], from: *const [u64; 3]) -> u32 {
    const OUT_OF_MEMORY: u32 = 0x8007_000e;
    if to.cast_const() == from {
        return 0;
    }
    // SAFETY: idem.
    unsafe {
        let mut value = from.read();
        if value[0] as u16 == VT_BSTR && value[1] != 0 {
            let text = value[1] as *const u16;
            value[1] = SysAllocStringByteLen(text.cast(), SysStringByteLen(text)).addr() as u64;
            if value[1] == 0 {
                return OUT_OF_MEMORY;
            }
        }
        VariantClear(to);
        to.write(value);
    }
    0
}

// ---- pastas e linha de comando ----

/// Uma função da `janelas.dll`, que só é carregada quando for mesmo preciso.
fn window_function(name: &core::ffi::CStr) -> usize {
    // SAFETY: textos terminados em zero.
    unsafe {
        match LoadLibraryA(c"user32.dll".as_ptr().cast()) {
            0 => 0,
            m => GetProcAddress(m, name.as_ptr().cast()),
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ShellAboutW(owner: usize, name: *const u16, other: *const u16, _: usize) -> i32 {
    match window_function(c"FusaoShellAbout") {
        0 => 0,
        f => {
            // SAFETY: contrato da função, e a `janelas.dll` a exporta com esta assinatura.
            unsafe {
                let f: extern "system" fn(usize, *const u16, *const u16) -> i32 = core::mem::transmute(f);
                f(owner, name, other)
            }
        }
    }
}
/// Textos de até 299 letras.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ShellAboutA(owner: usize, name: *const u8, other: *const u8, icon: usize) -> i32 {
    let (mut a, mut b) = ([0u16; 300], [0u16; 300]);
    for (from, to) in [(name, &mut a), (other, &mut b)] {
        // SAFETY: contrato da função; sobra um zero no fim.
        let text = unsafe { apoio::cstr(from) }.utf8_chunks().flat_map(|c| c.valid().encode_utf16());
        to[..299].iter_mut().zip(text).for_each(|(t, c)| *t = c);
    }
    // SAFETY: textos locais.
    unsafe { ShellAboutW(owner, a.as_ptr(), b.as_ptr(), icon) }
}

const E_FAIL: u32 = 0x8000_4005;
/// Pastas do usuário, pelas variáveis de ambiente que as guardam.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SHGetKnownFolderPath(
    id: *const u32,
    _flags: u32,
    _token: u64,
    out: *mut *mut u16,
) -> u32 {
    // SAFETY: contrato da função: `id` é um GUID, e `out`, onde guardar o texto.
    unsafe {
        out.write(null_mut());
        let name = match id.read() {
            0x3eb6_85db => "APPDATA",
            0xf1b3_2785 => "LOCALAPPDATA",
            0x5e6c_858f => "USERPROFILE",
            0x62ab_5d82 => "ProgramData",
            _ => return 0x8007_0002,
        };
        with_variable(name, |v| {
            let p = CoTaskMemAlloc((v.len() + 1) * 2).cast::<u16>();
            if v.is_empty() || p.is_null() {
                CoTaskMemFree(p.cast());
                return E_FAIL;
            }
            p.copy_from_nonoverlapping(v.as_ptr(), v.len());
            p.add(v.len()).write(0);
            out.write(p);
            0
        })
    }
}
/// O bloco único que devolve começa pela lista de ponteiros, seguida dos textos.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CommandLineToArgvW(line: *const u16, count: *mut i32) -> *mut *mut u16 {
    // SAFETY: contrato da função; o bloco tem o tamanho contado antes.
    unsafe {
        let line = wstr(line);
        let (mut args, mut units) = (0, 0);
        apoio::args::split(line, |c| {
            units += 1;
            args += usize::from(c.is_none());
        });
        let list = CoTaskMemAlloc((args + 1) * 8 + units * 2).cast::<*mut u16>();
        if list.is_null() {
            return list;
        }
        let text = list.add(args + 1).cast::<u16>();
        let (mut n, mut at, mut start) = (0, 0, 0);
        apoio::args::split(line, |c| {
            text.add(at).write(c.unwrap_or(0));
            at += 1;
            if c.is_none() {
                list.add(n).write(text.add(start));
                (n, start) = (n + 1, at);
            }
        });
        list.add(args).write(null_mut());
        count.write(args as i32);
        list
    }
}
constant! {
    SHGetFolderPathW(usize, i32, u64, u32, usize) -> u32 = E_FAIL;
    // Não há área de notificação.
    Shell_NotifyIconW(u32, usize) -> i32 = 0;
    Shell_NotifyIconA(u32, usize) -> i32 = 0;
    GetFileVersionInfoSizeW(usize, usize) -> u32 = fail(1813) as u32;
    GetFileVersionInfoW(usize, u32, u32, usize) -> i32 = fail(1813);
    VerQueryValueW(usize, usize, usize, usize) -> i32 = 0;
    GetFileVersionInfoSizeA(usize, usize) -> u32 = fail(1813) as u32;
    GetFileVersionInfoA(usize, u32, u32, usize) -> i32 = fail(1813);
    VerQueryValueA(usize, usize, usize, usize) -> i32 = 0;
    // Ninguém arrasta arquivos até uma janela.
    DragAcceptFiles(usize, i32) -> () = ();
    DragFinish(usize) -> () = ();
    DragQueryFileW(usize, u32, usize, u32) -> u32 = 0;
    DragQueryPoint(usize, usize) -> i32 = 0;
}

// ---- energia ----

constant! {
    CallNtPowerInformation(i32, usize, u32, usize, u32) -> u32 = STATUS_NOT_SUPPORTED;
}

// ---- identificadores únicos ----

/// UUID aleatório (versão 4), nos campos que o Windows usa: três números na ordem da
/// máquina e oito bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UuidCreate(out: *mut [u8; 16]) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        ProcessPrng(out.cast(), 16);
        let b = &mut *out;
        b[7] = b[7] & 0x0f | 0x40;
        b[8] = b[8] & 0x3f | 0x80;
    }
    0
}
/// Sem placa de rede não há endereço para um UUID sequencial: vale o aviso de que ele só
/// serve nesta máquina.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UuidCreateSequential(out: *mut [u8; 16]) -> u32 {
    // SAFETY: idem.
    unsafe { UuidCreate(out) };
    1824 // RPC_S_UUID_LOCAL_ONLY
}
/// Ordem em que os bytes aparecem no texto.
const TEXT_ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UuidToStringW(uuid: *const [u8; 16], out: *mut *mut u16) -> u32 {
    // SAFETY: idem; o texto tem 36 caracteres.
    unsafe {
        let p = RtlAllocateHeap(0, 0, 37 * 2).cast::<u16>();
        if p.is_null() {
            return 14;
        }
        let mut n = 0;
        let mut put = |c: u8| {
            p.add(n).write(c.into());
            n += 1;
        };
        for (i, at) in TEXT_ORDER.into_iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                put(b'-');
            }
            for half in [(*uuid)[at] >> 4, (*uuid)[at] & 15] {
                put(b"0123456789abcdef"[usize::from(half)]);
            }
        }
        put(0);
        out.write(p);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RpcStringFreeW(text: *mut *mut u16) -> u32 {
    // SAFETY: idem.
    unsafe { RtlFreeHeap(0, 0, text.replace(null_mut()).cast()) };
    0
}
