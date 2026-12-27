use crate::*;
use core::ptr::null;
use ntabi::{STDERR, STDIN, STDOUT};

const UTF8: u32 = 65001;

fn std_slot(which: u32) -> Option<*mut u64> {
    // STD_INPUT_HANDLE = -10, saída = -11, erro = -12.
    let offset = match which as i32 {
        -10 => params::STDIN,
        -11 => params::STDOUT,
        -12 => params::STDERR,
        _ => return None,
    };
    Some(parameter(offset))
}

fn is_console(h: u64) -> bool {
    matches!(h, STDIN | STDOUT | STDERR) || file::device(h) == Ok(0x50)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetStdHandle(which: u32) -> u64 {
    match std_slot(which) {
        // SAFETY: campo válido dos parâmetros.
        Some(p) => unsafe { p.read() },
        None => {
            SetLastError(error::INVALID_HANDLE);
            u64::MAX
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandle(which: u32, h: u64) -> i32 {
    match std_slot(which) {
        Some(p) => {
            // SAFETY: idem.
            unsafe { p.write(h) };
            TRUE
        }
        None => fail(error::INVALID_HANDLE),
    }
}

/// Escreve bytes, que o console interpreta como UTF-8. `at` nulo usa a posição atual.
pub fn write(h: u64, buf: *const u8, len: u32, at: *const i64) -> Result<u32, u32> {
    let mut io = [0; 2];
    // SAFETY: o kernel confere os endereços.
    match unsafe { nt::NtWriteFile(h, 0, 0, 0, &mut io, buf, len, at, core::ptr::null()) } {
        status::SUCCESS => Ok(io[1] as u32),
        s => Err(s),
    }
}

pub fn read(h: u64, buf: *mut u8, len: u32, at: *const i64) -> Result<u32, u32> {
    let mut io = [0; 2];
    // SAFETY: idem.
    match unsafe { nt::NtReadFile(h, 0, 0, 0, &mut io, buf, len, at, core::ptr::null()) } {
        status::SUCCESS => Ok(io[1] as u32),
        s => Err(s),
    }
}

unsafe fn finish(r: Result<u32, u32>, done: *mut u32) -> i32 {
    if !done.is_null() {
        // SAFETY: contrato das funções que chamam esta.
        unsafe { done.write(r.unwrap_or(0)) };
    }
    check(r.err().unwrap_or(status::SUCCESS))
}

/// Leitura ou escrita na posição pedida por OVERLAPPED, ou na atual se for nulo. As
/// operações sempre terminam antes de voltar.
unsafe fn transfer(over: *mut u64, done: *mut u32, go: impl FnOnce(*const i64) -> Result<u32, u32>) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        if over.is_null() {
            let r = go(null());
            // Fim do arquivo é sucesso com zero bytes.
            return finish(if r == Err(status::END_OF_FILE) { Ok(0) } else { r }, done);
        }
        let at = over.add(2).read() as i64;
        let r = go(&at);
        over.write(r.err().unwrap_or(0).into());
        over.add(1).write(r.unwrap_or(0).into());
        finish(r, done)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteFile(h: u64, buf: *const u8, len: u32, done: *mut u32, over: *mut u64) -> i32 {
    // SAFETY: contrato da função.
    unsafe { transfer(over, done, |at| write(h, buf, len, at)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadFile(h: u64, buf: *mut u8, len: u32, done: *mut u32, over: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe { transfer(over, done, |at| read(h, buf, len, at)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteConsoleA(h: u64, buf: *const u8, len: u32, done: *mut u32, _: usize) -> i32 {
    // SAFETY: idem.
    unsafe { finish(write(h, buf, len, null()), done) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteConsoleW(h: u64, buf: *const u16, len: u32, done: *mut u32, _: usize) -> i32 {
    let mut out = [0u8; 512];
    let mut n = 0;
    let mut result = Ok(len);
    // SAFETY: contrato da função.
    let wide = unsafe { core::slice::from_raw_parts(buf, len as usize) };
    for c in char::decode_utf16(wide.iter().copied()) {
        if n + 4 > out.len() {
            result = result.and(write(h, out.as_ptr(), n as u32, null()).map(|_| len));
            n = 0;
        }
        n += c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut out[n..]).len();
    }
    if n > 0 || len == 0 {
        result = result.and(write(h, out.as_ptr(), n as u32, null()).map(|_| len));
    }
    // SAFETY: idem.
    unsafe { finish(result, done) }
}

/// O teclado só produz ASCII por enquanto, então cada byte vira um caractere.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadConsoleW(h: u64, buf: *mut u16, len: u32, done: *mut u32, _: usize) -> i32 {
    let mut bytes = [0u8; 256];
    let r = read(h, bytes.as_mut_ptr(), len.min(256), null());
    for (i, &b) in bytes[..r.unwrap_or(0) as usize].iter().enumerate() {
        // SAFETY: nunca passa de `len`.
        unsafe { buf.add(i).write(b.into()) };
    }
    // SAFETY: contrato da função.
    unsafe { finish(r, done) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetConsoleMode(h: u64, mode: *mut u32) -> i32 {
    if !is_console(h) {
        return fail(error::INVALID_HANDLE);
    }
    // Entrada: linha, eco e Ctrl+C. Saída: processada, com quebra de linha.
    // SAFETY: contrato da função.
    unsafe { mode.write(if h == STDIN { 7 } else { 3 }) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleMode(h: u64, _mode: u32) -> i32 {
    if is_console(h) { TRUE } else { fail(error::INVALID_HANDLE) }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOutputCP() -> u32 {
    UTF8
}
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCP() -> u32 {
    UTF8
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleOutputCP(cp: u32) -> i32 {
    if cp == UTF8 { TRUE } else { fail(error::INVALID_PARAMETER) }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCP(cp: u32) -> i32 {
    SetConsoleOutputCP(cp)
}

/// CONSOLE_SCREEN_BUFFER_INFO.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetConsoleScreenBufferInfo(h: u64, out: *mut [u16; 11]) -> i32 {
    if h != STDOUT && h != STDERR {
        return fail(error::INVALID_HANDLE);
    }
    let mut size = 0;
    // SAFETY: contrato da função.
    unsafe {
        nt::FusaoConsoleSize(&mut size);
        let (rows, cols) = ((size >> 16) as u16, size as u16);
        out.write([cols, rows, 0, 0, 7, 0, 0, cols - 1, rows - 1, cols, rows]);
    }
    TRUE
}
