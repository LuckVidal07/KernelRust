//! Textos e números.

use crate::*;
use apoio::{cstr, strlen, wstr};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcslen(s: *const u16) -> usize {
    // SAFETY: idem.
    unsafe { wstr(s) }.len()
}

unsafe fn compare(a: *const u8, b: *const u8, max: usize, map: impl Fn(u8) -> u8) -> i32 {
    for i in 0..max {
        // SAFETY: idem; para no primeiro terminador.
        let (x, y) = unsafe { (map(a.add(i).read()), map(b.add(i).read())) };
        if x != y {
            return i32::from(x) - i32::from(y);
        }
        if x == 0 {
            break;
        }
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcmp(a: *const u8, b: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, usize::MAX, |c| c) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strncmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, n, |c| c) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _stricmp(a: *const u8, b: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, usize::MAX, |c| c.to_ascii_lowercase()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _strnicmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, n, |c| c.to_ascii_lowercase()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcpy(dst: *mut u8, src: *const u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let n = strlen(src);
        dst.copy_from_nonoverlapping(src, n);
        dst.add(n).write(0);
    }
    dst
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strncpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let len = (0..n).take_while(|&i| src.add(i).read() != 0).count();
        dst.copy_from_nonoverlapping(src, len);
        dst.add(len).write_bytes(0, n - len);
    }
    dst
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcat(dst: *mut u8, src: *const u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe { strcpy(dst.add(strlen(dst)), src) };
    dst
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _strdup(s: *const u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let p = malloc(strlen(s) + 1);
        if p.is_null() { p } else { strcpy(p, s) }
    }
}

/// Aponta para a posição encontrada; `None` vira ponteiro nulo.
fn position(s: *const u8, i: Option<usize>) -> *const u8 {
    i.map_or(core::ptr::null(), |i| s.wrapping_add(i))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strchr(s: *const u8, c: i32) -> *const u8 {
    // SAFETY: idem. O terminador também pode ser procurado.
    let t = unsafe { cstr(s) };
    position(s, if c as u8 == 0 { Some(t.len()) } else { t.iter().position(|&b| b == c as u8) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strrchr(s: *const u8, c: i32) -> *const u8 {
    // SAFETY: idem.
    let t = unsafe { cstr(s) };
    position(s, if c as u8 == 0 { Some(t.len()) } else { t.iter().rposition(|&b| b == c as u8) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strstr(s: *const u8, part: *const u8) -> *const u8 {
    // SAFETY: idem.
    let (t, p) = unsafe { (cstr(s), cstr(part)) };
    position(s, if p.is_empty() { Some(0) } else { t.windows(p.len()).position(|w| w == p) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memchr(s: *const u8, c: i32, n: usize) -> *const u8 {
    // SAFETY: idem.
    position(s, (0..n).find(|&i| unsafe { s.add(i).read() } == c as u8))
}

/// Lê um inteiro. Devolve valor absoluto, sinal e quantos bytes foram usados.
fn integer(t: &[u8], mut base: u32) -> (u64, bool, usize) {
    let at = |i: usize| t.get(i).copied().unwrap_or(0);
    let mut i = t.iter().take_while(|b| b.is_ascii_whitespace() || **b == 11).count();
    let negative = at(i) == b'-';
    i += usize::from(matches!(at(i), b'-' | b'+'));
    let hex = at(i) == b'0' && at(i + 1) | 32 == b'x' && at(i + 2).is_ascii_hexdigit();
    if hex && matches!(base, 0 | 16) {
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if at(i) == b'0' { 8 } else { 10 };
    }
    let (start, mut v) = (i, 0u64);
    while let Some(d) = char::from(at(i)).to_digit(base) {
        let wide = u128::from(v) * u128::from(base) + u128::from(d);
        v = u64::try_from(wide).unwrap_or_else(|_| {
            set_errno(ERANGE);
            u64::MAX
        });
        i += 1;
    }
    (v, negative, if i == start { 0 } else { i })
}
unsafe fn parse(s: *const u8, end: *mut *const u8, base: i32) -> (u64, bool) {
    if base != 0 && !(2..=36).contains(&base) {
        set_errno(EINVAL);
        return (0, false);
    }
    // SAFETY: idem.
    unsafe {
        let (v, negative, used) = integer(cstr(s), base as u32);
        if !end.is_null() {
            end.write(s.add(used));
        }
        (v, negative)
    }
}
const ERANGE: i32 = 34;
/// `long` de 32 bits, limitado nas pontas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtol(s: *const u8, end: *mut *const u8, base: i32) -> i32 {
    // SAFETY: idem.
    let (v, negative) = unsafe { parse(s, end, base) };
    let v = i128::from(v) * if negative { -1 } else { 1 };
    i32::try_from(v).unwrap_or_else(|_| {
        set_errno(ERANGE);
        if negative { i32::MIN } else { i32::MAX }
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtoul(s: *const u8, end: *mut *const u8, base: i32) -> u32 {
    // SAFETY: idem.
    let (v, negative) = unsafe { parse(s, end, base) };
    match u32::try_from(v) {
        Ok(v) if negative => v.wrapping_neg(),
        Ok(v) => v,
        Err(_) => {
            set_errno(ERANGE);
            u32::MAX
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atoi(s: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { strtol(s, null_mut(), 10) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atol(s: *const u8) -> i32 {
    // SAFETY: idem; `long` tem 32 bits no Windows.
    unsafe { atoi(s) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtoll(s: *const u8, end: *mut *const u8, base: i32) -> i64 {
    // SAFETY: idem.
    let (v, negative) = unsafe { parse(s, end, base) };
    let v = i128::from(v) * if negative { -1 } else { 1 };
    i64::try_from(v).unwrap_or_else(|_| {
        set_errno(ERANGE);
        if negative { i64::MIN } else { i64::MAX }
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtoull(s: *const u8, end: *mut *const u8, base: i32) -> u64 {
    // SAFETY: idem.
    unsafe {
        // `parse` avisa que o número não coube só por `errno`.
        let before = _errno().replace(0);
        let (v, negative) = parse(s, end, base);
        let overflow = _errno().read() == ERANGE;
        if _errno().read() == 0 {
            _errno().write(before);
        }
        if negative && !overflow { v.wrapping_neg() } else { v }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _atoi64(s: *const u8) -> i64 {
    // SAFETY: idem.
    unsafe { strtoll(s, null_mut(), 10) }
}

/// Um número real reconhecido no começo de um texto.
enum Real<'a> {
    Decimal(&'a str),
    /// Mantissa, se algum bit não coube nela, e o expoente de 2.
    Hex(u64, bool, i32),
    Infinite,
    Nan,
}
/// Lê o maior prefixo que forma um número. Devolve o sinal, o valor e onde ele acaba.
fn real(t: &[u8]) -> Option<(bool, Real<'_>, usize)> {
    let at = |i: usize| t.get(i).copied().unwrap_or(0);
    let count = |i: usize, f: fn(&u8) -> bool| t[i.min(t.len())..].iter().take_while(|b| f(b)).count();
    let start = t.iter().take_while(|b| b.is_ascii_whitespace() || **b == 11).count();
    let negative = at(start) == b'-';
    let body = start + usize::from(matches!(at(start), b'-' | b'+'));
    let word = |w: &[u8]| t[body..].get(..w.len()).is_some_and(|s| s.eq_ignore_ascii_case(w));
    for (w, v) in [(&b"infinity"[..], Real::Infinite), (b"inf", Real::Infinite), (b"nan", Real::Nan)] {
        if word(w) {
            return Some((negative, v, body + w.len()));
        }
    }
    let hex = word(b"0x");
    let digit = if hex { u8::is_ascii_hexdigit } else { u8::is_ascii_digit };
    let first = body + if hex { 2 } else { 0 };
    let whole = count(first, digit);
    let mut i = first + whole;
    let mut fraction = 0;
    if at(i) == b'.' {
        fraction = count(i + 1, digit);
        i += if whole + fraction > 0 { 1 + fraction } else { 0 };
    }
    if whole + fraction == 0 {
        // `0x` sem dígitos é só o zero.
        return hex.then_some((negative, Real::Decimal("0"), body + 1));
    }
    let digits = i;
    let mut exponent = 0i32;
    if at(i) | 32 == if hex { b'p' } else { b'e' } {
        let e = i + 1 + usize::from(matches!(at(i + 1), b'-' | b'+'));
        let n = count(e, u8::is_ascii_digit);
        if n > 0 {
            exponent = t[e..e + n].iter().fold(0i32, |v, d| (v * 10 + i32::from(d - b'0')).min(100_000));
            if at(i + 1) == b'-' {
                exponent = -exponent;
            }
            i = e + n;
        }
    }
    if !hex {
        return Some((negative, Real::Decimal(core::str::from_utf8(&t[body..i]).ok()?), i));
    }
    let (mut mantissa, mut lost, mut shift) = (0u64, false, 0);
    for (k, &c) in t[first..digits].iter().filter(|&&c| c != b'.').enumerate() {
        let d = u64::from(char::from(c).to_digit(16)?);
        if mantissa >> 59 == 0 {
            mantissa = mantissa << 4 | d;
            shift -= if k >= whole { 4 } else { 0 };
        } else {
            lost |= d != 0;
            shift += if k < whole { 4 } else { 0 };
        }
    }
    Some((negative, Real::Hex(mantissa, lost, exponent.saturating_add(shift)), i))
}
/// Arredonda `mantissa * 2^exponent` para o par mais próximo, com `bits` de precisão e
/// expoentes de `min` a `max`. Fora deles, `ERANGE`.
fn round(mantissa: u64, lost: bool, exponent: i32, bits: i32, min: i32, max: i32) -> f64 {
    let v = nearest(mantissa, lost, exponent, bits, min);
    let v = if v >= libm::scalbn(1.0, max - 1) * 2.0 { f64::INFINITY } else { v };
    if v == f64::INFINITY || v == 0.0 && mantissa != 0 {
        set_errno(ERANGE);
    }
    v
}
fn nearest(mantissa: u64, lost: bool, exponent: i32, bits: i32, min: i32) -> f64 {
    if mantissa == 0 {
        return 0.0;
    }
    let size = 64 - mantissa.leading_zeros() as i32;
    let drop = (size - bits).max(min - exponent);
    if drop <= 0 {
        return libm::scalbn(mantissa as f64, exponent);
    }
    if drop > 64 {
        return 0.0;
    }
    let m = u128::from(mantissa);
    let (kept, rest, half) = (m >> drop, m & ((1 << drop) - 1), 1u128 << (drop - 1));
    let up = rest > half || rest == half && (lost || kept & 1 != 0);
    libm::scalbn((kept + u128::from(up)) as f64, exponent + drop)
}
/// `ERANGE` quando o número é grande ou pequeno demais.
fn range(infinite: bool, zero: bool, text: &str) {
    if infinite || zero && text.bytes().take_while(|b| b | 32 != b'e').any(|b| matches!(b, b'1'..=b'9')) {
        set_errno(ERANGE);
    }
}
unsafe fn stop(s: *const u8, end: *mut *const u8, n: usize) {
    if !end.is_null() {
        // SAFETY: contrato do C.
        unsafe { end.write(s.add(n)) };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtod(s: *const u8, end: *mut *const u8) -> f64 {
    // SAFETY: idem.
    unsafe {
        let Some((negative, v, n)) = real(cstr(s)) else {
            stop(s, end, 0);
            return 0.0;
        };
        stop(s, end, n);
        let v = match v {
            Real::Infinite => f64::INFINITY,
            Real::Nan => f64::NAN,
            Real::Hex(m, lost, e) => round(m, lost, e, 53, -1074, f64::MAX_EXP),
            Real::Decimal(t) => {
                let v = t.parse().unwrap_or(0.0);
                range(v == f64::INFINITY, v == 0.0, t);
                v
            }
        };
        if negative { -v } else { v }
    }
}
/// Arredonda uma só vez: passar por `double` poderia dar outro resultado.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtof(s: *const u8, end: *mut *const u8) -> f32 {
    // SAFETY: idem.
    unsafe {
        let Some((negative, v, n)) = real(cstr(s)) else {
            stop(s, end, 0);
            return 0.0;
        };
        stop(s, end, n);
        let v = match v {
            Real::Infinite => f32::INFINITY,
            Real::Nan => f32::NAN,
            Real::Hex(m, lost, e) => round(m, lost, e, 24, -149, f32::MAX_EXP) as f32,
            Real::Decimal(t) => {
                let v = t.parse().unwrap_or(0.0);
                range(v == f32::INFINITY, v == 0.0, t);
                v
            }
        };
        if negative { -v } else { v }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn atof(s: *const u8) -> f64 {
    // SAFETY: idem.
    unsafe { strtod(s, null_mut()) }
}

fn class(c: i32, f: impl Fn(&u8) -> bool) -> i32 {
    u8::try_from(c).is_ok_and(|b| f(&b)).into()
}
macro_rules! classes {
    ($($name:ident = $f:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32) -> i32 {
            class(c, $f)
        }
    )*};
}
classes! {
    isalpha = u8::is_ascii_alphabetic;
    isdigit = u8::is_ascii_digit;
    isalnum = u8::is_ascii_alphanumeric;
    isupper = u8::is_ascii_uppercase;
    islower = u8::is_ascii_lowercase;
    ispunct = u8::is_ascii_punctuation;
    isxdigit = u8::is_ascii_hexdigit;
    iscntrl = u8::is_ascii_control;
    isspace = |b| b.is_ascii_whitespace() || *b == 11;
    isprint = |b| (32..127).contains(b);
    isblank = |b| matches!(b, b' ' | b'\t');
    isgraph = u8::is_ascii_graphic;
    __isascii = |b| b.is_ascii();
}
#[unsafe(no_mangle)]
pub extern "C" fn tolower(c: i32) -> i32 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_lowercase().into())
}
#[unsafe(no_mangle)]
pub extern "C" fn toupper(c: i32) -> i32 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_uppercase().into())
}

/// Textos de `errno`, na ordem dos números.
static ERRORS: [&core::ffi::CStr; 43] = [
    c"No error",
    c"Operation not permitted",
    c"No such file or directory",
    c"No such process",
    c"Interrupted function call",
    c"Input/output error",
    c"No such device or address",
    c"Arg list too long",
    c"Exec format error",
    c"Bad file descriptor",
    c"No child processes",
    c"Resource temporarily unavailable",
    c"Not enough space",
    c"Permission denied",
    c"Bad address",
    c"Unknown error",
    c"Resource device",
    c"File exists",
    c"Improper link",
    c"No such device",
    c"Not a directory",
    c"Is a directory",
    c"Invalid argument",
    c"Too many open files in system",
    c"Too many open files",
    c"Inappropriate I/O control operation",
    c"Unknown error",
    c"File too large",
    c"No space left on device",
    c"Invalid seek",
    c"Read-only file system",
    c"Too many links",
    c"Broken pipe",
    c"Domain error",
    c"Result too large",
    c"Unknown error",
    c"Resource deadlock avoided",
    c"Unknown error",
    c"Filename too long",
    c"No locks available",
    c"Function not implemented",
    c"Directory not empty",
    c"Illegal byte sequence",
];
static ERROR_COUNT: i32 = ERRORS.len() as i32;
static ERROR_LIST: Global<[*const u8; ERRORS.len()]> = Global::new([core::ptr::null(); _]);
#[unsafe(no_mangle)]
pub extern "C" fn __sys_nerr() -> *const i32 {
    &ERROR_COUNT
}
#[unsafe(no_mangle)]
pub extern "C" fn __sys_errlist() -> *mut *const u8 {
    let list = ERROR_LIST.ptr().cast::<*const u8>();
    for (i, t) in ERRORS.iter().enumerate() {
        // SAFETY: mesma quantidade; todas as threads escrevem os mesmos valores.
        unsafe { list.add(i).write_volatile(t.as_ptr().cast()) };
    }
    list
}
#[unsafe(no_mangle)]
pub extern "C" fn strerror(e: i32) -> *const u8 {
    let known = usize::try_from(e).ok().and_then(|e| ERRORS.get(e));
    known.map_or(c"Unknown error".as_ptr(), |t| t.as_ptr()).cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strerror_s(out: *mut u8, cap: usize, e: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        wide::strncpy_s(out, cap, strerror(e), usize::MAX);
    }
    if out.is_null() || cap == 0 { EINVAL } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wcserror(e: i32) -> *mut u16 {
    let out = thread_field::<u16>(teb_at::ERROR_TEXT);
    // SAFETY: campo de 48 unidades do TEB, maior que qualquer texto.
    unsafe { wide::mbstowcs(out, strerror(e), 48) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wcserror_s(out: *mut u16, cap: usize, e: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { wide::mbstowcs_s(null_mut(), out, cap, strerror(e), usize::MAX) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn perror(prefix: *const u8) {
    // SAFETY: idem.
    unsafe {
        let e = _errno().read();
        let text = cstr(prefix);
        if !text.is_empty() {
            io::raw_error(text);
            io::raw_error(b": ");
        }
        io::raw_error(cstr(strerror(e)));
        io::raw_error(b"\n");
    }
}

/// `struct lconv` da localidade "C": ponto decimal, demais textos vazios e números
/// indefinidos (127). Depois dos números vêm os mesmos textos em UTF-16.
#[repr(C)]
pub struct Locale {
    text: [*const u8; 10],
    numbers: [u8; 8],
    wide: [*const u16; 8],
}
#[unsafe(no_mangle)]
pub extern "C" fn localeconv() -> *mut Locale {
    static LOCALE: Global<Locale> =
        Global::new(Locale { text: [core::ptr::null(); 10], numbers: [127; 8], wide: [core::ptr::null(); 8] });
    static EMPTY: [u16; 2] = [0; 2];
    static POINT: [u16; 2] = [b'.' as u16, 0];
    // SAFETY: todas as threads escrevem os mesmos valores.
    unsafe {
        let l = LOCALE.get();
        l.text = [c"".as_ptr().cast(); 10];
        l.text[0] = c".".as_ptr().cast();
        l.wide = [EMPTY.as_ptr(); 8];
        l.wide[0] = POINT.as_ptr();
    }
    LOCALE.ptr()
}
/// Só há a localidade "C". As outras são recusadas, menos a do usuário (texto vazio) e as
/// que só escolhem UTF-8, que já é a página de código em uso.
fn accepted(name: &[u8]) -> bool {
    let name = name.strip_prefix(b"C").unwrap_or(name);
    name.is_empty() || [&b".UTF-8"[..], b".UTF8", b".65001", b"POSIX"].iter().any(|n| name.eq_ignore_ascii_case(n))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn setlocale(category: i32, name: *const u8) -> *const u8 {
    // SAFETY: contrato da função.
    if !(0..=5).contains(&category) || !accepted(unsafe { cstr(name) }) {
        return core::ptr::null();
    }
    c"C".as_ptr().cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wsetlocale(category: i32, name: *const u16) -> *const u16 {
    static C: [u16; 2] = [b'C' as u16, 0];
    // SAFETY: idem.
    let name: alloc::vec::Vec<u8> = unsafe { wstr(name) }.iter().map(|&c| c as u8).collect();
    if !(0..=5).contains(&category) || !accepted(&name) { core::ptr::null() } else { C.as_ptr() }
}
#[unsafe(no_mangle)]
pub extern "C" fn _configthreadlocale(mode: i32) -> i32 {
    // As threads dividem a única localidade (_DISABLE_PER_THREAD_LOCALE).
    if matches!(mode, 0..=2 | -1) { 2 } else { -1 }
}
/// Uma localidade qualquer: as funções que a recebem não a consultam.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _create_locale(_category: i32, name: *const u8) -> *mut Locale {
    // SAFETY: idem.
    if accepted(unsafe { cstr(name) }) { localeconv() } else { null_mut() }
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_current_locale() -> *mut Locale {
    localeconv()
}
#[unsafe(no_mangle)]
pub extern "C" fn _free_locale(_: *mut Locale) {}
/// Nomes das localidades de cada categoria; nulo é a "C".
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_locale_name_func() -> *const *const u16 {
    static NAMES: Global<[*const u16; 6]> = Global::new([core::ptr::null(); 6]);
    NAMES.ptr().cast()
}
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_collate_cp_func() -> u32 {
    65001
}
#[unsafe(no_mangle)]
pub extern "C" fn _getmbcp() -> i32 {
    65001
}
#[unsafe(no_mangle)]
pub extern "C" fn _setmbcp(_: i32) -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_codepage_func() -> u32 {
    65001
}
#[unsafe(no_mangle)]
pub extern "C" fn ___mb_cur_max_func() -> i32 {
    4
}

/// Tamanho do prefixo cujos bytes pertencem (ou não) ao conjunto.
unsafe fn span(s: *const u8, set: *const u8, member: bool) -> usize {
    // SAFETY: contrato do C.
    let (t, set) = unsafe { (cstr(s), cstr(set)) };
    t.iter().take_while(|b| set.contains(b) == member).count()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strspn(s: *const u8, set: *const u8) -> usize {
    // SAFETY: idem.
    unsafe { span(s, set, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcspn(s: *const u8, set: *const u8) -> usize {
    // SAFETY: idem.
    unsafe { span(s, set, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strpbrk(s: *const u8, set: *const u8) -> *const u8 {
    // SAFETY: idem.
    unsafe {
        let n = strcspn(s, set);
        position(s, (s.add(n).read() != 0).then_some(n))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtok(s: *mut u8, set: *const u8) -> *mut u8 {
    let rest = thread_field::<*mut u8>(teb_at::STRTOK);
    // SAFETY: idem; campo do TEB desta thread.
    unsafe {
        let from = if s.is_null() { *rest } else { s };
        if from.is_null() {
            return from;
        }
        let start = from.add(strspn(from, set));
        if start.read() == 0 {
            *rest = null_mut();
            return null_mut();
        }
        let end = start.add(strcspn(start, set));
        *rest = if end.read() == 0 { null_mut() } else { end.add(1) };
        end.write(0);
        start
    }
}

/// Escreve `v` na base pedida, com o sinal só na base 10, como no Windows.
unsafe fn number(v: u64, negative: bool, out: *mut u8, base: u32) -> *mut u8 {
    let mut digits = [0u8; 65];
    let (mut at, mut v) = (64, if negative { v.wrapping_neg() } else { v });
    if !(2..=36).contains(&base) {
        // SAFETY: contrato da função: `out` comporta o resultado.
        unsafe { out.write(0) };
        return out;
    }
    loop {
        at -= 1;
        digits[at] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(v % u64::from(base)) as usize];
        v /= u64::from(base);
        if v == 0 {
            break;
        }
    }
    // SAFETY: idem.
    unsafe {
        if negative {
            out.write(b'-');
        }
        out.add(negative.into()).copy_from_nonoverlapping(digits[at..].as_ptr(), 65 - at);
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _itoa(v: i32, out: *mut u8, base: u32) -> *mut u8 {
    let negative = base == 10 && v < 0;
    // SAFETY: idem.
    unsafe { number(if negative { v as i64 as u64 } else { (v as u32).into() }, negative, out, base) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ltoa(v: i32, out: *mut u8, base: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { _itoa(v, out, base) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ultoa(v: u32, out: *mut u8, base: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { number(v.into(), false, out, base) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _i64toa(v: i64, out: *mut u8, base: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { number(v as u64, base == 10 && v < 0, out, base) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ui64toa(v: u64, out: *mut u8, base: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { number(v, false, out, base) }
}
