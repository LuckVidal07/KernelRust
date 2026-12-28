//! Conversão de textos e variáveis de ambiente. A página de código do sistema é UTF-8.

use crate::*;
use alloc::vec::Vec;
use apoio::lock::Section;
use apoio::{Global, cstr, wstr};
use core::ptr::{null, null_mut};

/// Entrada de tamanho explícito, ou terminada em zero quando `len` é -1 (e então o
/// zero faz parte da conversão).
pub unsafe fn input<'a, T>(p: *const T, len: i32, zero_ended: unsafe fn(*const T) -> &'a [T]) -> Option<&'a [T]> {
    if p.is_null() || len == 0 || len < -1 {
        return None;
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let n = if len == -1 { zero_ended(p).len() + 1 } else { len as usize };
        Some(core::slice::from_raw_parts(p, n))
    }
}

/// Páginas de código conhecidas.
#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Utf8,
    /// 7 bits.
    Ascii,
    /// ISO 8859-1. Serve também de 1252, sem os símbolos de 0x80 a 0x9f.
    Latin1,
}
impl Page {
    pub fn new(cp: u32) -> Option<Self> {
        match cp {
            // CP_ACP, CP_OEMCP, CP_MACCP e CP_THREAD_ACP são a página do sistema.
            0..=3 | 65001 => Some(Self::Utf8),
            20127 => Some(Self::Ascii),
            1252 | 28591 => Some(Self::Latin1),
            _ => None,
        }
    }
    /// Último caractere que cabe em um byte.
    fn limit(self) -> u32 {
        if self == Self::Latin1 { 0xff } else { 0x7f }
    }
}

/// Escreve as unidades em `out`, ou só as conta quando `cap` é zero.
pub unsafe fn output<T>(units: impl Iterator<Item = T>, out: *mut T, cap: i32) -> i32 {
    let mut n = 0;
    for u in units {
        if cap != 0 {
            if n == cap {
                return fail(error::INSUFFICIENT_BUFFER);
            }
            // SAFETY: `n < cap`.
            unsafe { out.add(n as usize).write(u) };
        }
        n += 1;
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn MultiByteToWideChar(
    cp: u32,
    flags: u32,
    src: *const u8,
    len: i32,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let (Some(bytes), Some(page)) = (input(src, len, cstr), Page::new(cp)) else {
            return fail(error::INVALID_PARAMETER);
        };
        if page != Page::Utf8 {
            let units = bytes.iter().map(|&b| if u32::from(b) <= page.limit() { b.into() } else { u16::from(b'?') });
            return output(units, out, cap);
        }
        // MB_ERR_INVALID_CHARS
        if flags & 8 != 0 && core::str::from_utf8(bytes).is_err() {
            return fail(1113); // ERROR_NO_UNICODE_TRANSLATION
        }
        let chars = bytes
            .utf8_chunks()
            .flat_map(|c| c.valid().chars().chain((!c.invalid().is_empty()).then_some(char::REPLACEMENT_CHARACTER)));
        let units = chars.flat_map(|c| {
            let mut b = [0; 2];
            let n = c.encode_utf16(&mut b).len();
            b.into_iter().take(n)
        });
        output(units, out, cap)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WideCharToMultiByte(
    cp: u32,
    flags: u32,
    src: *const u16,
    len: i32,
    out: *mut u8,
    cap: i32,
    default: *const u8,
    used_default: *mut i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if !used_default.is_null() {
            used_default.write(0);
        }
        let (Some(wide), Some(page)) = (input(src, len, wstr), Page::new(cp)) else {
            return fail(error::INVALID_PARAMETER);
        };
        if page != Page::Utf8 {
            let default = if default.is_null() { b'?' } else { default.read() };
            let mut lost = false;
            let bytes = char::decode_utf16(wide.iter().copied()).map(|c| {
                let c = c.map_or(u32::MAX, u32::from);
                lost |= c > page.limit();
                if c > page.limit() { default } else { c as u8 }
            });
            let n = output(bytes, out, cap);
            if !used_default.is_null() {
                used_default.write(lost.into());
            }
            return n;
        }
        // WC_ERR_INVALID_CHARS
        if flags & 0x80 != 0 && char::decode_utf16(wide.iter().copied()).any(|c| c.is_err()) {
            return fail(1113); // ERROR_NO_UNICODE_TRANSLATION
        }
        let bytes = char::decode_utf16(wide.iter().copied()).flat_map(|c| {
            let mut b = [0; 4];
            let n = c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut b).len();
            b.into_iter().take(n)
        });
        output(bytes, out, cap)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByteEx(_cp: u32, _byte: u8) -> i32 {
    FALSE
}
#[unsafe(no_mangle)]
pub extern "system" fn GetACP() -> u32 {
    65001
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrlenW(p: *const u16) -> i32 {
    // SAFETY: contrato da função.
    unsafe { wstr(p) }.len() as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrlenA(p: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { cstr(p) }.len() as i32
}

/// Converte um texto do sistema para UTF-8, em memória que dura até o fim.
unsafe fn leak_utf8(wide: &[u16]) -> *mut u8 {
    let len = wide.len() as i32;
    // SAFETY: a primeira chamada mede, a segunda escreve no espaço medido.
    unsafe {
        let nul = core::ptr::null();
        let n = if len == 0 {
            0
        } else {
            WideCharToMultiByte(65001, 0, wide.as_ptr(), len, null_mut(), 0, nul, null_mut())
        };
        let p = nt::RtlAllocateHeap(memory::GetProcessHeap(), 8, n as usize + 1);
        if !p.is_null() && n > 0 {
            WideCharToMultiByte(65001, 0, wide.as_ptr(), len, p, n, nul, null_mut());
        }
        p
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineA() -> *mut u8 {
    static TEXT: Global<*mut u8> = Global::new(null_mut());
    static LOCK: Section = Section::new();
    let _guard = LOCK.lock();
    // SAFETY: trava presa; texto dos parâmetros do processo.
    unsafe {
        if TEXT.get().is_null() {
            *TEXT.get() = leak_utf8(wstr(GetCommandLineW()));
        }
        *TEXT.get()
    }
}

// ---- variáveis de ambiente ----

/// Textos `NOME=valor`, sem o zero final, na ordem em que foram criados.
static VARIABLES: Global<Option<Vec<Vec<u16>>>> = Global::new(None);
static VARIABLES_LOCK: Section = Section::new();

const EQUALS: u16 = b'=' as u16;

/// Executa `f` com as variáveis, lidas dos parâmetros do processo na primeira vez.
fn with_variables<R>(f: impl FnOnce(&mut Vec<Vec<u16>>) -> R) -> R {
    let _guard = VARIABLES_LOCK.lock();
    // SAFETY: trava presa, e `f` não volta a este módulo; o bloco dos parâmetros termina
    // em um texto vazio.
    unsafe {
        f(VARIABLES.get().get_or_insert_with(|| {
            let mut p = parameter::<*mut u16>(params::ENVIRONMENT).read();
            core::iter::from_fn(|| {
                let entry = wstr(p);
                p = p.add(entry.len() + 1);
                (!entry.is_empty()).then(|| entry.to_vec())
            })
            .collect()
        }))
    }
}
/// O nome vai até o primeiro `=`; um `=` inicial faz parte dele.
fn split(entry: &[u16]) -> (&[u16], &[u16]) {
    let at = entry.iter().skip(1).position(|&c| c == EQUALS).map_or(entry.len(), |i| i + 1);
    (&entry[..at], entry.get(at + 1..).unwrap_or(&[]))
}
fn same_name(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| locale::upper(x) == locale::upper(y))
}
/// Valor de uma variável, sem diferenciar maiúsculas no nome.
pub fn variable(name: &[u16]) -> Option<Vec<u16>> {
    with_variables(|v| v.iter().map(|e| split(e)).find(|e| same_name(e.0, name)).map(|e| e.1.to_vec()))
}
fn set_variable(name: &[u16], value: Option<&[u16]>) -> i32 {
    if name.is_empty() || name[1..].contains(&EQUALS) {
        return fail(error::INVALID_PARAMETER);
    }
    with_variables(|v| {
        let at = v.iter().position(|e| same_name(split(e).0, name));
        match (at, value) {
            (Some(i), None) => {
                v.remove(i);
            }
            (None, None) => return fail(error::ENVVAR_NOT_FOUND),
            (at, Some(value)) => {
                let entry = [name, &[EQUALS], value].concat();
                match at {
                    Some(i) => v[i] = entry,
                    None => v.push(entry),
                }
            }
        }
        TRUE
    })
}

/// Todas as variáveis, na forma de um bloco para outro processo.
pub fn block() -> Vec<u16> {
    let mut all: Vec<u16> = with_variables(|v| v.iter().flat_map(|e| e.iter().copied().chain([0])).collect());
    all.push(0);
    all
}
/// Cópia do ambiente, que `FreeEnvironmentStrings` libera.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsW() -> *mut u16 {
    let all = block();
    // SAFETY: bloco novo do tamanho da cópia.
    unsafe {
        let p = nt::RtlAllocateHeap(memory::GetProcessHeap(), 0, all.len() * 2).cast::<u16>();
        if !p.is_null() {
            p.copy_from_nonoverlapping(all.as_ptr(), all.len());
        }
        p
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FreeEnvironmentStringsW(p: *mut u16) -> i32 {
    // SAFETY: contrato da função.
    unsafe { memory::HeapFree(memory::GetProcessHeap(), 0, p.cast()) }
}

/// Copia com terminador e devolve o tamanho; se não couber, o espaço necessário.
unsafe fn value_out<T: Copy + Default>(v: Option<Vec<T>>, out: *mut T, cap: u32) -> u32 {
    match v {
        Some(v) => {
            SetLastError(0);
            // SAFETY: contrato das funções que chamam esta.
            unsafe { file::copy_out(&v, out, cap) }
        }
        None => fail(error::ENVVAR_NOT_FOUND) as u32,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { value_out(variable(wstr(name)), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetEnvironmentVariableA(name: *const u8, out: *mut u8, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { value_out(variable(wstr(file::widen(name).as_ptr())).map(|v| file::narrow(&v)), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32 {
    // SAFETY: idem. Valor nulo apaga a variável.
    unsafe { set_variable(wstr(name), (!value.is_null()).then(|| wstr(value))) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetEnvironmentVariableA(name: *const u8, value: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe {
        let wide = file::widen(value);
        SetEnvironmentVariableW(file::widen(name).as_ptr(), if value.is_null() { null() } else { wide.as_ptr() })
    }
}

/// Troca `%NOME%` pelo valor; o que não existir fica como está.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExpandEnvironmentStringsW(src: *const u16, out: *mut u16, cap: u32) -> u32 {
    const PERCENT: u16 = b'%' as u16;
    // SAFETY: contrato da função.
    let mut rest = unsafe { wstr(src) };
    let mut to = Vec::new();
    while let Some(&c) = rest.first() {
        let end = if c == PERCENT { rest[1..].iter().position(|&k| k == PERCENT) } else { None };
        if let Some(end) = end
            && let Some(v) = variable(&rest[1..=end])
        {
            to.extend(v);
            rest = &rest[end + 2..];
        } else {
            to.push(c);
            rest = &rest[1..];
        }
    }
    // SAFETY: idem. Aqui o tamanho devolvido conta o terminador.
    let n = unsafe { file::copy_out(&to, out, cap) };
    if n as usize == to.len() { n + 1 } else { n }
}
