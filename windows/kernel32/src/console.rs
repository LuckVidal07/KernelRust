use crate::io::{finish, read, write};
use crate::*;
use core::ptr::null;
use core::sync::atomic::{AtomicU32, Ordering};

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
    file::device(h).is_ok_and(|d| d.0 == 0x50)
}
fn is_input(h: u64) -> bool {
    file::device(h) == Ok((0x50, true))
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

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteConsoleA(h: u64, buf: *const u8, len: u32, done: *mut u32, _: usize) -> i32 {
    // SAFETY: idem.
    unsafe { finish(write(h, buf, len, null()), done) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteConsoleW(h: u64, buf: *const u16, len: u32, done: *mut u32, _: usize) -> i32 {
    let mut out = [0u8; 512];
    let mut n = 0;
    let mut result = 0;
    // SAFETY: contrato da função.
    let wide = unsafe { core::slice::from_raw_parts(buf, len as usize) };
    for c in char::decode_utf16(wide.iter().copied()) {
        if n + 4 > out.len() {
            result = write(h, out.as_ptr(), n as u32, null()).0;
            n = 0;
            if result != 0 {
                break;
            }
        }
        n += c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut out[n..]).len();
    }
    if result == 0 && (n > 0 || len == 0) {
        result = write(h, out.as_ptr(), n as u32, null()).0;
    }
    // SAFETY: idem.
    unsafe { finish((result, if result == 0 { len } else { 0 }), done) }
}

/// O teclado só produz ASCII por enquanto, então cada byte vira um caractere.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadConsoleW(h: u64, buf: *mut u16, len: u32, done: *mut u32, _: usize) -> i32 {
    let mut bytes = [0u8; 256];
    let r = read(h, bytes.as_mut_ptr(), len.min(256), null());
    for (i, &b) in bytes[..r.1 as usize].iter().enumerate() {
        // SAFETY: nunca passa de `len`.
        unsafe { buf.add(i).write(b.into()) };
    }
    // SAFETY: contrato da função.
    unsafe { finish(r, done) }
}

/// Entrada: linha, eco e Ctrl+C. Saída: processada, com quebra de linha.
static INPUT_MODE: AtomicU32 = AtomicU32::new(7);
static OUTPUT_MODE: AtomicU32 = AtomicU32::new(3);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetConsoleMode(h: u64, mode: *mut u32) -> i32 {
    if !is_console(h) {
        return fail(error::INVALID_HANDLE);
    }
    let which = if is_input(h) { &INPUT_MODE } else { &OUTPUT_MODE };
    // SAFETY: contrato da função.
    unsafe { mode.write(which.load(Ordering::Relaxed)) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleMode(h: u64, mode: u32) -> i32 {
    const LINES: u32 = 2;
    const ECHO: u32 = 4;
    if is_input(h) {
        if mode & (LINES | ECHO) == ECHO {
            return fail(error::INVALID_PARAMETER);
        }
        INPUT_MODE.store(mode, Ordering::Relaxed);
        let bits = u32::from(mode & LINES != 0) | u32::from(mode & ECHO != 0) << 1;
        // SAFETY: só valores.
        return check(unsafe { nt::FusaoConsoleMode(bits) });
    }
    if !is_console(h) {
        return fail(error::INVALID_HANDLE);
    }
    OUTPUT_MODE.store(mode, Ordering::Relaxed);
    TRUE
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
    if !is_console(h) || is_input(h) {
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

/// Muda a cor por uma sequência ANSI, que o console entende. Os quatro bits baixos são a
/// cor da letra: azul, verde, vermelho e brilho.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTextAttribute(h: u64, attributes: u16) -> i32 {
    if !is_console(h) {
        return fail(error::INVALID_HANDLE);
    }
    let a = attributes & 0xf;
    let color = (a & 1) << 2 | a & 2 | a >> 2 & 1;
    let mut s = *b"\x1b[37m";
    s[2] = if a & 8 != 0 { b'9' } else { b'3' };
    s[3] = b'0' + color as u8;
    let s: &[u8] = if a == 7 { b"\x1b[0m" } else { &s };
    check(write(h, s.as_ptr(), s.len() as u32, null()).0)
}
/// Ainda não há eventos de teclado à parte das linhas digitadas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNumberOfConsoleInputEvents(h: u64, out: *mut u32) -> i32 {
    if !is_input(h) {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: contrato da função.
    unsafe { out.write(0) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputW(_: u64, _: *mut u8, _: u32, _: *mut u32) -> i32 {
    fail(error::NOT_SUPPORTED)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorPosition(_: u64, _: u32) -> i32 {
    fail(error::NOT_SUPPORTED)
}
/// CONSOLE_CURSOR_INFO: tamanho e se aparece.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetConsoleCursorInfo(h: u64, out: *mut [u32; 2]) -> i32 {
    if !is_console(h) {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: contrato da função.
    unsafe { out.write([25, 1]) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorInfo(h: u64, _: *const [u32; 2]) -> i32 {
    if is_console(h) { TRUE } else { fail(error::INVALID_HANDLE) }
}
/// Não há janela com título.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleW(_: *const u16) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleA(_: *const u8) -> i32 {
    TRUE
}
/// O Ctrl+C encerra o programa sem avisá-lo: o tratador é aceito, mas nunca chamado.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCtrlHandler(_: usize, _: i32) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn GenerateConsoleCtrlEvent(_: u32, _: u32) -> i32 {
    fail(error::NOT_SUPPORTED)
}

/// Processos que usam o console: este e o interpretador de comandos do kernel, que não tem
/// número e aparece como zero. Um programa que se visse sozinho esperaria uma tecla no fim.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetConsoleProcessList(out: *mut u32, room: u32) -> u32 {
    let all = [GetCurrentProcessId(), 0];
    if room as usize >= all.len() {
        // SAFETY: contrato do Windows: há lugar para `room` números.
        unsafe { out.copy_from_nonoverlapping(all.as_ptr(), all.len()) };
    }
    all.len() as u32
}
