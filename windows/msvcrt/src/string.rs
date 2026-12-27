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
        v = v.saturating_mul(base.into()).saturating_add(d.into());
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
/// Lê o maior prefixo que forma um número decimal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtod(s: *const u8, end: *mut *const u8) -> f64 {
    // SAFETY: idem.
    let t = unsafe { cstr(s) };
    let at = |i: usize| t.get(i).copied().unwrap_or(0);
    let digits = |i: usize| t[i.min(t.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
    let start = t.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let mut i = start + usize::from(matches!(at(start), b'-' | b'+'));
    let whole = digits(i);
    i += whole;
    let mut fraction = 0;
    if at(i) == b'.' {
        fraction = digits(i + 1);
        i += if whole + fraction > 0 { 1 + fraction } else { 0 };
    }
    let used = if whole + fraction == 0 { 0 } else { i };
    let mut stop = used;
    if used > 0 && at(i) | 32 == b'e' {
        let e = i + 1 + usize::from(matches!(at(i + 1), b'-' | b'+'));
        if digits(e) > 0 {
            stop = e + digits(e);
        }
    }
    if !end.is_null() {
        // SAFETY: idem.
        unsafe { end.write(s.add(stop)) };
    }
    if stop == 0 {
        return 0.0;
    }
    core::str::from_utf8(&t[start..stop]).ok().and_then(|n| n.parse().ok()).unwrap_or(0.0)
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
}
#[unsafe(no_mangle)]
pub extern "C" fn tolower(c: i32) -> i32 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_lowercase().into())
}
#[unsafe(no_mangle)]
pub extern "C" fn toupper(c: i32) -> i32 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_uppercase().into())
}

#[unsafe(no_mangle)]
pub extern "C" fn strerror(e: i32) -> *const u8 {
    let text: &[u8] = match e {
        0 => b"No error\0",
        ENOENT => b"No such file or directory\0",
        9 => b"Bad file descriptor\0",
        ENOMEM => b"Not enough space\0",
        EINVAL => b"Invalid argument\0",
        ERANGE => b"Result too large\0",
        _ => b"Unknown error\0",
    };
    text.as_ptr()
}

/// `struct lconv` da localidade "C": ponto decimal, demais textos vazios e números
/// indefinidos (127).
#[repr(C)]
pub struct Locale {
    text: [*const u8; 10],
    numbers: [u8; 8],
}
#[unsafe(no_mangle)]
pub extern "C" fn localeconv() -> *mut Locale {
    static LOCALE: Global<Locale> = Global::new(Locale { text: [core::ptr::null(); 10], numbers: [127; 8] });
    // SAFETY: todas as threads escrevem os mesmos valores.
    unsafe {
        let l = LOCALE.get();
        l.text = [c"".as_ptr().cast(); 10];
        l.text[0] = c".".as_ptr().cast();
    }
    LOCALE.ptr()
}
#[unsafe(no_mangle)]
pub extern "C" fn setlocale(_category: i32, _name: *const u8) -> *const u8 {
    c"C".as_ptr().cast()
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
