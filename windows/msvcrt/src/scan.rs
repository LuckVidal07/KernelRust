//! Família `scanf`.

use crate::io::{self, File};
use crate::*;
use alloc::vec::Vec;
use apoio::{cstr, wstr};

/// De onde vêm os caracteres: bytes ou unidades de UTF-16.
trait Source {
    fn peek(&mut self) -> Option<u16>;
    fn advance(&mut self);
    /// Já consumidos.
    fn position(&self) -> usize;
}
struct Text<'a, T>(&'a [T], usize);
impl<T: Copy + Into<u16>> Source for Text<'_, T> {
    fn peek(&mut self) -> Option<u16> {
        self.0.get(self.1).map(|&c| c.into())
    }
    fn advance(&mut self) {
        self.1 += 1;
    }
    fn position(&self) -> usize {
        self.1
    }
}
struct Stream {
    file: *mut File,
    wide: bool,
    at: usize,
}
impl Source for Stream {
    fn peek(&mut self) -> Option<u16> {
        if self.wide {
            let c = io::fgetwc(self.file);
            return (io::ungetwc(c, self.file) != u16::MAX).then_some(c);
        }
        let c = io::fgetc(self.file);
        (io::ungetc(c, self.file) >= 0).then_some(c as u16)
    }
    fn advance(&mut self) {
        if self.wide {
            io::fgetwc(self.file);
        } else {
            io::fgetc(self.file);
        }
        self.at += 1;
    }
    fn position(&self) -> usize {
        self.at
    }
}

fn byte(c: u16) -> u8 {
    u8::try_from(c).unwrap_or(b'?')
}
fn is_space(c: u16) -> bool {
    matches!(c, 9..=13 | 32)
}

/// Opção: `%s`, `%c` e `%[` levam também o tamanho do destino.
const SECURE: u64 = 1;

/// Consome um número e devolve o texto dele, terminado em zero.
fn number(s: &mut dyn Source, width: usize, real: bool, base: u32) -> Vec<u8> {
    let mut t: Vec<u8> = Vec::new();
    while t.len() < width
        && let Some(c) = s.peek()
    {
        let c = byte(c);
        let last = t.last().copied();
        let digits = t.strip_prefix(b"-").or(t.strip_prefix(b"+")).unwrap_or(&t);
        let hex = digits.starts_with(b"0x") || digits.starts_with(b"0X");
        let signed = matches!(c, b'+' | b'-');
        let fits = if real {
            let low = c.to_ascii_lowercase();
            let exponent = if hex { b'p' } else { b'e' };
            let has = |k: u8| digits.iter().any(|d| d.eq_ignore_ascii_case(&k));
            let word: Vec<u8> = digits.iter().map(u8::to_ascii_lowercase).chain([low]).collect();
            c.is_ascii_digit()
                || signed
                    && (last.is_none() || last.is_some_and(|l| l.eq_ignore_ascii_case(&exponent)) && !digits.is_empty())
                || c == b'.' && !has(b'.') && !has(exponent)
                || low == exponent && digits.iter().any(u8::is_ascii_digit) && !has(exponent)
                || low == b'x' && digits == b"0"
                || hex && low.is_ascii_hexdigit() && !has(b'p')
                || b"infinity".starts_with(&word)
                || b"nan".starts_with(&word)
        } else {
            let octal = base == 8;
            let base = if base == 0 {
                match digits {
                    _ if hex => 16,
                    [b'0', ..] => 8,
                    _ => 10,
                }
            } else {
                base
            };
            let digit = char::from(c).is_digit(base);
            digit
                || signed && t.is_empty()
                || matches!(c, b'x' | b'X') && matches!(base, 8 | 16) && !octal && digits == b"0"
        };
        if !fits {
            break;
        }
        t.push(c);
        s.advance();
    }
    t.push(0);
    t
}

/// Devolve quantos campos foram preenchidos, ou -1 se a entrada acabar antes do primeiro.
unsafe fn scan(s: &mut dyn Source, fmt: &[u16], mut args: *const usize, wide: bool, options: u64) -> i32 {
    // SAFETY: o formato pede os argumentos que quem chama passou.
    let mut next = || unsafe {
        let v = args.read();
        args = args.add(1);
        v
    };
    let mut done = 0;
    let mut i = 0;
    let at = |i: usize| fmt.get(i).map_or(0, |&c| byte(c));
    while i < fmt.len() {
        if is_space(fmt[i]) {
            while s.peek().is_some_and(is_space) {
                s.advance();
            }
            i += 1;
            continue;
        }
        if at(i) != b'%' || at(i + 1) == b'%' {
            i += usize::from(at(i) == b'%');
            match s.peek() {
                Some(c) if c == fmt[i] => s.advance(),
                None if done == 0 => return -1,
                _ => return done,
            }
            i += 1;
            continue;
        }
        i += 1;
        let skip = at(i) == b'*';
        i += usize::from(skip);
        let mut width = 0usize;
        while at(i).is_ascii_digit() {
            width = width.saturating_mul(10).saturating_add((at(i) - b'0').into());
            i += 1;
        }
        let has_width = width > 0;
        // Tamanho do destino em bytes; `long` tem 4 no Windows.
        let (mut size, mut text) = (4usize, None);
        loop {
            match at(i) {
                b'h' => (size, text) = (size / 2, Some(false)),
                b'l' if at(i + 1) == b'l' => {
                    size = 8;
                    i += 1;
                }
                b'l' | b'w' => text = Some(true),
                b'L' | b'j' | b'z' | b't' => size = 8,
                b'I' if at(i + 1) == b'6' => {
                    size = 8;
                    i += 2;
                }
                b'I' if at(i + 1) == b'3' => i += 2,
                b'I' => size = 8,
                _ => break,
            }
            i += 1;
        }
        let kind = at(i);
        i += 1;
        if !matches!(kind, b'c' | b'C' | b'[' | b'n') {
            while s.peek().is_some_and(is_space) {
                s.advance();
            }
        }
        if kind != b'n' && s.peek().is_none() {
            return if done == 0 { -1 } else { done };
        }
        let limit = if has_width { width } else { usize::MAX };
        // SAFETY: cada destino tem o tipo que o formato declara.
        unsafe {
            match kind {
                b'n' => {
                    if !skip {
                        let (p, n) = (next(), s.position());
                        core::ptr::copy_nonoverlapping((&raw const n).cast::<u8>(), p as *mut u8, size);
                    }
                }
                b'd' | b'u' | b'i' | b'x' | b'X' | b'o' | b'p' => {
                    let base = match kind {
                        b'i' => 0,
                        b'd' | b'u' => 10,
                        b'o' => 8,
                        _ => 16,
                    };
                    let t = number(s, limit, false, base);
                    let mut end = t.as_ptr();
                    let v = string::strtoull(t.as_ptr(), &mut end, base as i32);
                    if end == t.as_ptr() {
                        return done;
                    }
                    if !skip {
                        let size = if kind == b'p' { 8 } else { size };
                        core::ptr::copy_nonoverlapping((&raw const v).cast::<u8>(), next() as *mut u8, size);
                        done += 1;
                    }
                }
                b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                    let t = number(s, limit, true, 10);
                    let mut end = t.as_ptr();
                    let v = string::strtod(t.as_ptr(), &mut end);
                    if end == t.as_ptr() {
                        return done;
                    }
                    if !skip {
                        let p = next();
                        if text == Some(true) || size == 8 {
                            (p as *mut f64).write_unaligned(v);
                        } else {
                            (p as *mut f32).write_unaligned(string::strtof(t.as_ptr(), &mut end));
                        }
                        done += 1;
                    }
                }
                b's' | b'S' | b'c' | b'C' | b'[' => {
                    let mut set = Vec::new();
                    let mut inverted = false;
                    if kind == b'[' {
                        inverted = at(i) == b'^';
                        i += usize::from(inverted);
                        let start = i;
                        while i < fmt.len() && (at(i) != b']' || i == start) {
                            // Um hífen entre dois caracteres é um intervalo.
                            if at(i) == b'-' && i > start && i + 1 < fmt.len() && at(i + 1) != b']' {
                                set.push((fmt[i - 1], fmt[i + 1]));
                                i += 1;
                            } else {
                                set.push((fmt[i], fmt[i]));
                            }
                            i += 1;
                        }
                        i += 1;
                    }
                    let single = matches!(kind, b'c' | b'C');
                    // Em maiúscula, o contrário do padrão da função.
                    let to_wide = text.unwrap_or(wide != matches!(kind, b'S' | b'C'));
                    let out = if skip { 0 } else { next() };
                    let cap = if !skip && options & SECURE != 0 { next() as u32 as usize } else { usize::MAX };
                    let max = if single && !has_width { 1 } else { limit };
                    let mut taken: Vec<u16> = Vec::new();
                    while taken.len() < max
                        && let Some(c) = s.peek()
                    {
                        let accepted = match kind {
                            b'[' => set.iter().any(|&(a, b)| (a..=b).contains(&c)) != inverted,
                            b's' | b'S' => !is_space(c),
                            _ => true,
                        };
                        if !accepted {
                            break;
                        }
                        taken.push(c);
                        s.advance();
                    }
                    if taken.is_empty() || (single && taken.len() < max) {
                        return done;
                    }
                    if skip {
                        continue;
                    }
                    // Entre UTF-8 e UTF-16 só se converte quando os tipos diferem.
                    let mut bytes = Vec::new();
                    if to_wide == wide {
                        if !wide {
                            bytes.extend(taken.iter().map(|&c| c as u8));
                        }
                    } else if wide {
                        bytes = alloc::string::String::from_utf16_lossy(&taken).into_bytes();
                    } else {
                        let raw: Vec<u8> = taken.iter().map(|&c| c as u8).collect();
                        taken = alloc::string::String::from_utf8_lossy(&raw).encode_utf16().collect();
                    }
                    let len = if to_wide { taken.len() } else { bytes.len() };
                    if len + usize::from(!single) > cap {
                        if cap > 0 {
                            (out as *mut u8).write_bytes(0, if to_wide { 2 } else { 1 });
                        }
                        set_errno(ENOMEM);
                        return done;
                    }
                    if to_wide {
                        let p = out as *mut u16;
                        p.copy_from_nonoverlapping(taken.as_ptr(), len);
                        if !single {
                            p.add(len).write(0);
                        }
                    } else {
                        let p = out as *mut u8;
                        p.copy_from_nonoverlapping(bytes.as_ptr(), len);
                        if !single {
                            p.add(len).write(0);
                        }
                    }
                    done += 1;
                }
                _ => return done,
            }
        }
    }
    done
}

/// O tamanho `usize::MAX` significa "até o terminador".
unsafe fn limited<'a, T: Copy + PartialEq + Default>(p: *const T, n: usize) -> &'a [T] {
    // SAFETY: contrato de quem chama.
    unsafe {
        let len = (0..n).take_while(|&i| p.add(i).read() != T::default()).count();
        core::slice::from_raw_parts(p, len)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdio_common_vsscanf(
    options: u64,
    src: *const u8,
    n: usize,
    fmt: *const u8,
    _locale: usize,
    args: *const usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let fmt: Vec<u16> = cstr(fmt).iter().map(|&c| c.into()).collect();
        scan(&mut Text(limited(src, n), 0), &fmt, args, false, options)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdio_common_vswscanf(
    options: u64,
    src: *const u16,
    n: usize,
    fmt: *const u16,
    _locale: usize,
    args: *const usize,
) -> i32 {
    // SAFETY: idem.
    unsafe { scan(&mut Text(limited(src, n), 0), wstr(fmt), args, true, options) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdio_common_vfscanf(
    options: u64,
    file: *mut File,
    fmt: *const u8,
    _locale: usize,
    args: *const usize,
) -> i32 {
    let _guard = io::lock();
    // SAFETY: idem.
    unsafe {
        let fmt: Vec<u16> = cstr(fmt).iter().map(|&c| c.into()).collect();
        scan(&mut Stream { file, wide: false, at: 0 }, &fmt, args, false, options)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stdio_common_vfwscanf(
    options: u64,
    file: *mut File,
    fmt: *const u16,
    _locale: usize,
    args: *const usize,
) -> i32 {
    let _guard = io::lock();
    // SAFETY: idem.
    unsafe { scan(&mut Stream { file, wide: true, at: 0 }, wstr(fmt), args, true, options) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vsscanf(src: *const u8, fmt: *const u8, args: *const usize) -> i32 {
    // SAFETY: idem.
    unsafe { __stdio_common_vsscanf(0, src, usize::MAX, fmt, 0, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vfscanf(file: *mut File, fmt: *const u8, args: *const usize) -> i32 {
    // SAFETY: idem.
    unsafe { __stdio_common_vfscanf(0, file, fmt, 0, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vscanf(fmt: *const u8, args: *const usize) -> i32 {
    // SAFETY: idem.
    unsafe { vfscanf(io::__iob_func(), fmt, args) }
}
io::variadic! {
    scanf(1) => vscanf;
    sscanf(2) => vsscanf;
    fscanf(2) => vfscanf;
}
