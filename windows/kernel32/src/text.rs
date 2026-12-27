//! Conversão de textos e variáveis de ambiente. A única página de código é UTF-8.

use crate::*;
use apoio::{Global, cstr, wstr};
use core::ptr::null_mut;

/// Entrada de tamanho explícito, ou terminada em zero quando `len` é -1 (e então o
/// zero faz parte da conversão).
unsafe fn input<'a, T>(p: *const T, len: i32, zero_ended: unsafe fn(*const T) -> &'a [T]) -> Option<&'a [T]> {
    if p.is_null() || len == 0 || len < -1 {
        return None;
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let n = if len == -1 { zero_ended(p).len() + 1 } else { len as usize };
        Some(core::slice::from_raw_parts(p, n))
    }
}

/// Escreve as unidades em `out`, ou só as conta quando `cap` é zero.
unsafe fn output<T>(units: impl Iterator<Item = T>, out: *mut T, cap: i32) -> i32 {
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
    _cp: u32,
    flags: u32,
    src: *const u8,
    len: i32,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some(bytes) = input(src, len, cstr) else { return fail(error::INVALID_PARAMETER) };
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
    _cp: u32,
    _flags: u32,
    src: *const u16,
    len: i32,
    out: *mut u8,
    cap: i32,
    _default: *const u8,
    used_default: *mut i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if !used_default.is_null() {
            used_default.write(0);
        }
        let Some(wide) = input(src, len, wstr) else { return fail(error::INVALID_PARAMETER) };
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
    // SAFETY: uma só thread; texto dos parâmetros do processo.
    unsafe {
        if TEXT.get().is_null() {
            *TEXT.get() = leak_utf8(wstr(GetCommandLineW()));
        }
        *TEXT.get()
    }
}

/// O bloco de ambiente não muda, então pode ser entregue direto.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsW() -> *mut u16 {
    // SAFETY: campo dos parâmetros do processo.
    unsafe { parameter::<*mut u16>(params::ENVIRONMENT).read() }
}
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsW(_: *mut u16) -> i32 {
    TRUE
}

/// Valor de uma variável, sem diferenciar maiúsculas no nome.
fn variable(name: &[u16]) -> Option<&'static [u16]> {
    let lower = |c: u16| if (0x41..=0x5a).contains(&c) { c + 32 } else { c };
    let mut p = GetEnvironmentStringsW();
    loop {
        // SAFETY: bloco terminado por um texto vazio.
        let entry = unsafe { wstr(p) };
        if entry.is_empty() {
            return None;
        }
        if let Some(eq) = entry.iter().position(|&c| c == u16::from(b'='))
            && eq == name.len()
            && entry[..eq].iter().zip(name).all(|(&a, &b)| lower(a) == lower(b))
        {
            return Some(&entry[eq + 1..]);
        }
        // SAFETY: idem.
        p = unsafe { p.add(entry.len() + 1) };
    }
}

/// Copia com terminador e devolve o tamanho; se não couber, o espaço necessário.
unsafe fn copy_out(text: &[u16], out: *mut u16, cap: u32) -> u32 {
    if text.len() >= cap as usize {
        return text.len() as u32 + 1;
    }
    // SAFETY: `text.len() + 1 <= cap`.
    unsafe {
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
        out.add(text.len()).write(0);
    }
    text.len() as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, cap: u32) -> u32 {
    // SAFETY: contrato da função.
    match variable(unsafe { wstr(name) }) {
        Some(v) => {
            SetLastError(0);
            // SAFETY: idem.
            unsafe { copy_out(v, out, cap) }
        }
        None => fail(error::ENVVAR_NOT_FOUND) as u32,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableW(_: *const u16, _: *const u16) -> i32 {
    fail(error::NOT_SUPPORTED)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentDirectoryW(cap: u32, out: *mut u16) -> u32 {
    // SAFETY: contrato da função.
    unsafe { copy_out(wstr(parameter_text(params::CURRENT_DIR)), out, cap) }
}
/// Completa caminhos relativos a partir de `C:\`. Não resolve `.` e `..`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFullPathNameW(
    name: *const u16,
    cap: u32,
    out: *mut u16,
    file_part: *mut *mut u16,
) -> u32 {
    const SLASH: u16 = b'\\' as u16;
    const ROOT: [u16; 3] = [b'C' as u16, b':' as u16, SLASH];
    let is_slash = |c: u16| c == SLASH || c == u16::from(b'/');
    // SAFETY: contrato da função.
    unsafe {
        let text = wstr(name);
        if text.is_empty() {
            return fail(error::INVALID_PARAMETER) as u32;
        }
        let first = is_slash(text[0]);
        let prefix = if text.get(1) == Some(&ROOT[1]) || (first && text.get(1).is_some_and(|&c| is_slash(c))) {
            &ROOT[..0]
        } else if first {
            &ROOT[..2]
        } else {
            &ROOT[..]
        };
        let total = prefix.len() + text.len();
        if total >= cap as usize {
            return total as u32 + 1;
        }
        let mut last = 0;
        for (i, &c) in prefix.iter().chain(text).enumerate() {
            if is_slash(c) {
                last = i + 1;
            }
            out.add(i).write(if is_slash(c) { SLASH } else { c });
        }
        out.add(total).write(0);
        if !file_part.is_null() {
            file_part.write(if last < total { out.add(last) } else { null_mut() });
        }
        total as u32
    }
}
