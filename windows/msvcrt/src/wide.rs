//! Textos em UTF-16 (`wcs*`), versões que conferem o espaço (`*_s`) e conversões entre
//! UTF-8 e UTF-16, a página de código da localidade "C" deste sistema.

use crate::*;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::ptr::null;

const ERANGE: i32 = 34;
/// Valor de contagem que manda cortar o texto se ele não couber.
const TRUNCATE: usize = usize::MAX;
const STRUNCATE: i32 = 80;

fn lower(c: u16) -> u16 {
    if c < 128 { u16::from((c as u8).to_ascii_lowercase()) } else { fold(c, |c| c.to_lowercase().next()) }
}
fn upper(c: u16) -> u16 {
    if c < 128 { u16::from((c as u8).to_ascii_uppercase()) } else { fold(c, |c| c.to_uppercase().next()) }
}
fn fold(c: u16, f: impl Fn(char) -> Option<char>) -> u16 {
    char::from_u32(c.into()).and_then(f).and_then(|c| u16::try_from(u32::from(c)).ok()).unwrap_or(c)
}

unsafe fn compare(a: *const u16, b: *const u16, max: usize, map: impl Fn(u16) -> u16) -> i32 {
    for i in 0..max {
        // SAFETY: contrato do C; para no primeiro terminador.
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
pub unsafe extern "C" fn wcscmp(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: contrato da função.
    unsafe { compare(a, b, usize::MAX, |c| c).signum() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsncmp(a: *const u16, b: *const u16, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, n, |c| c).signum() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wcsicmp(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, usize::MAX, lower) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wcsnicmp(a: *const u16, b: *const u16, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, b, n, lower) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _memicmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        // SAFETY: idem.
        let (x, y) = unsafe { (a.add(i).read().to_ascii_lowercase(), b.add(i).read().to_ascii_lowercase()) };
        if x != y {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcscpy(out: *mut u16, src: *const u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { out.copy_from_nonoverlapping(src, wstr(src).len() + 1) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcscat(out: *mut u16, src: *const u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { wcscpy(out.add(wstr(out).len()), src) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsncpy(out: *mut u16, src: *const u16, n: usize) -> *mut u16 {
    // SAFETY: idem.
    unsafe {
        let len = limited(src, n);
        out.copy_from_nonoverlapping(src, len);
        out.add(len).write_bytes(0, n - len);
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsncat(out: *mut u16, src: *const u16, n: usize) -> *mut u16 {
    // SAFETY: idem.
    unsafe {
        let (to, len) = (out.add(wstr(out).len()), limited(src, n));
        to.copy_from_nonoverlapping(src, len);
        to.add(len).write(0);
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strncat(out: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let (to, len) = (out.add(cstr(out).len()), limited(src, n));
        to.copy_from_nonoverlapping(src, len);
        to.add(len).write(0);
    }
    out
}
/// Tamanho do texto, sem passar de `max`.
unsafe fn limited<T: Copy + Default + PartialEq>(s: *const T, max: usize) -> usize {
    // SAFETY: contrato de quem chama.
    (0..max).position(|i| unsafe { s.add(i).read() } == T::default()).unwrap_or(max)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strnlen(s: *const u8, n: usize) -> usize {
    // SAFETY: idem.
    unsafe { limited(s, n) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsnlen(s: *const u16, n: usize) -> usize {
    // SAFETY: idem.
    unsafe { limited(s, n) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wcsdup(s: *const u16) -> *mut u16 {
    if s.is_null() {
        return null_mut();
    }
    // SAFETY: idem.
    unsafe {
        let p = malloc((wstr(s).len() + 1) * 2).cast::<u16>();
        if p.is_null() { p } else { wcscpy(p, s) }
    }
}

fn position(s: *const u16, i: Option<usize>) -> *const u16 {
    i.map_or(null(), |i| s.wrapping_add(i))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcschr(s: *const u16, c: u16) -> *const u16 {
    // SAFETY: idem. O terminador também pode ser procurado.
    let t = unsafe { wstr(s) };
    position(s, if c == 0 { Some(t.len()) } else { t.iter().position(|&u| u == c) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsrchr(s: *const u16, c: u16) -> *const u16 {
    // SAFETY: idem.
    let t = unsafe { wstr(s) };
    position(s, if c == 0 { Some(t.len()) } else { t.iter().rposition(|&u| u == c) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsstr(s: *const u16, part: *const u16) -> *const u16 {
    // SAFETY: idem.
    let (t, p) = unsafe { (wstr(s), wstr(part)) };
    position(s, if p.is_empty() { Some(0) } else { t.windows(p.len()).position(|w| w == p) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsspn(s: *const u16, set: *const u16) -> usize {
    // SAFETY: idem.
    let (t, set) = unsafe { (wstr(s), wstr(set)) };
    t.iter().take_while(|c| set.contains(c)).count()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcscspn(s: *const u16, set: *const u16) -> usize {
    // SAFETY: idem.
    let (t, set) = unsafe { (wstr(s), wstr(set)) };
    t.iter().take_while(|c| !set.contains(c)).count()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcspbrk(s: *const u16, set: *const u16) -> *const u16 {
    // SAFETY: idem.
    let (t, set) = unsafe { (wstr(s), wstr(set)) };
    position(s, t.iter().position(|c| set.contains(c)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wmemchr(s: *const u16, c: u16, n: usize) -> *const u16 {
    // SAFETY: idem.
    position(s, (0..n).find(|&i| unsafe { s.add(i).read() } == c))
}

macro_rules! tokens {
    ($($name:ident: $t:ty, $text:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(s: *mut $t, set: *const $t, rest: *mut *mut $t) -> *mut $t {
            // SAFETY: contrato da função.
            unsafe {
                let from = if s.is_null() { rest.read() } else { s };
                if from.is_null() {
                    return null_mut();
                }
                let (text, set) = ($text(from), $text(set));
                let start = text.iter().take_while(|c| set.contains(c)).count();
                let len = text[start..].iter().take_while(|c| !set.contains(c)).count();
                let end = from.add(start + len);
                rest.write(if start + len < text.len() { end.add(1) } else { end });
                if len == 0 {
                    return null_mut();
                }
                end.write(0);
                from.add(start)
            }
        }
    )*};
}
tokens! {
    strtok_s: u8, cstr;
    wcstok_s: u16, wstr;
}
/// Com três argumentos, como no C padrão. A versão antiga, de dois, não tem este nome na
/// biblioteca universal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcstok(s: *mut u16, set: *const u16, rest: *mut *mut u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { wcstok_s(s, set, if rest.is_null() { thread_field(teb_at::WCSTOK) } else { rest }) }
}

// Cópias com o tamanho do destino. Um erro deixa o destino vazio e chama o tratador de
// parâmetros inválidos, que sem outra ordem do programa encerra o processo. Só um texto
// que não se converte volta direto a quem chamou.
unsafe fn refuse<T: Default>(out: *mut T, cap: usize, code: i32) -> i32 {
    if !out.is_null() && cap > 0 {
        // SAFETY: há ao menos uma posição.
        unsafe { out.write(T::default()) };
    }
    set_errno(code);
    if code != EILSEQ {
        start::_invalid_parameter_noinfo();
    }
    code
}
unsafe fn append<T: Copy + Default + PartialEq>(out: *mut T, cap: usize, at: usize, src: *const T, max: usize) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        if out.is_null() || cap == 0 || src.is_null() || at >= cap {
            return refuse(out, cap, EINVAL);
        }
        let room = cap - at;
        // Lê no máximo o que cabe, mais um para saber se sobrou.
        let len = limited(src, max.min(room));
        if len == room {
            if max != TRUNCATE {
                return refuse(out, cap, ERANGE);
            }
            out.add(at).copy_from_nonoverlapping(src, room - 1);
            out.add(cap - 1).write(T::default());
            return STRUNCATE;
        }
        out.add(at).copy_from_nonoverlapping(src, len);
        out.add(at + len).write(T::default());
    }
    0
}
macro_rules! secure {
    ($($copy:ident, $cat:ident, $ncopy:ident, $ncat:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $copy(out: *mut $t, cap: usize, src: *const $t) -> i32 {
            // SAFETY: contrato da função.
            unsafe { append(out, cap, 0, src, usize::MAX - 1) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $cat(out: *mut $t, cap: usize, src: *const $t) -> i32 {
            // SAFETY: idem.
            unsafe { append(out, cap, if out.is_null() { 0 } else { limited(out, cap) }, src, usize::MAX - 1) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $ncopy(out: *mut $t, cap: usize, src: *const $t, n: usize) -> i32 {
            // SAFETY: idem.
            unsafe { append(out, cap, 0, src, n) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $ncat(out: *mut $t, cap: usize, src: *const $t, n: usize) -> i32 {
            // SAFETY: idem.
            unsafe { append(out, cap, if out.is_null() { 0 } else { limited(out, cap) }, src, n) }
        }
    )*};
}
secure! {
    strcpy_s, strcat_s, strncpy_s, strncat_s: u8;
    wcscpy_s, wcscat_s, wcsncpy_s, wcsncat_s: u16;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy_s(out: *mut u8, cap: usize, src: *const u8, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe {
        if n == 0 {
            return 0;
        }
        if out.is_null() || src.is_null() || n > cap {
            if !out.is_null() {
                out.write_bytes(0, cap);
            }
            let code = if !out.is_null() && !src.is_null() { ERANGE } else { EINVAL };
            set_errno(code);
            start::_invalid_parameter_noinfo();
            return code;
        }
        out.copy_from(src, n);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove_s(out: *mut u8, cap: usize, src: *const u8, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { memcpy_s(out, cap, src, n) }
}

macro_rules! in_place {
    ($($name:ident, $safe:ident: $t:ty = $f:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(s: *mut $t) -> *mut $t {
            let mut p = s;
            // SAFETY: contrato da função.
            unsafe {
                while p.read() != 0 {
                    p.write($f(p.read()));
                    p = p.add(1);
                }
            }
            s
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $safe(s: *mut $t, cap: usize) -> i32 {
            // SAFETY: idem.
            unsafe {
                if s.is_null() || limited(s, cap) == cap {
                    return refuse(s, cap, EINVAL);
                }
                $name(s);
            }
            0
        }
    )*};
}
in_place! {
    _strlwr, _strlwr_s: u8 = |c: u8| c.to_ascii_lowercase();
    _strupr, _strupr_s: u8 = |c: u8| c.to_ascii_uppercase();
    _wcslwr, _wcslwr_s: u16 = lower;
    _wcsupr, _wcsupr_s: u16 = upper;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _strrev(s: *mut u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe { core::slice::from_raw_parts_mut(s, cstr(s).len()) }.reverse();
    s
}

/// Na localidade "C", a ordem é a dos códigos, e a chave é o próprio texto.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strxfrm(out: *mut u8, src: *const u8, n: usize) -> usize {
    // SAFETY: idem.
    unsafe {
        let len = cstr(src).len();
        if n > 0 {
            strncat_s(refuse_empty(out), n, src, TRUNCATE);
        }
        len
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsxfrm(out: *mut u16, src: *const u16, n: usize) -> usize {
    // SAFETY: idem.
    unsafe {
        let len = wstr(src).len();
        if n > 0 {
            wcsncat_s(refuse_empty(out), n, src, TRUNCATE);
        }
        len
    }
}
unsafe fn refuse_empty<T: Default>(out: *mut T) -> *mut T {
    // SAFETY: há ao menos uma posição.
    unsafe { out.write(T::default()) };
    out
}

// ---- caracteres ----

const UPPER: u16 = 1;
const LOWER: u16 = 2;
const DIGIT: u16 = 4;
const SPACE: u16 = 8;
const PUNCTUATION: u16 = 0x10;
const CONTROL: u16 = 0x20;
const BLANK: u16 = 0x40;
const HEX: u16 = 0x80;
const ALPHA: u16 = 0x100;

fn class(c: u32) -> u16 {
    let Some(c) = char::from_u32(c) else { return 0 };
    let mut v = 0;
    let mut set = |on: bool, bit: u16| v |= if on { bit } else { 0 };
    set(c.is_uppercase(), UPPER | ALPHA);
    set(c.is_lowercase(), LOWER | ALPHA);
    set(c.is_ascii_digit(), DIGIT);
    set(c.is_whitespace(), SPACE);
    set(
        c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_control() && !c.is_whitespace()),
        PUNCTUATION,
    );
    set(c.is_control(), CONTROL);
    set(matches!(c, ' ' | '\t'), BLANK);
    set(c.is_ascii_hexdigit(), HEX);
    set(c.is_alphabetic(), ALPHA);
    v
}
#[unsafe(no_mangle)]
pub extern "C" fn iswctype(c: u16, kind: u16) -> i32 {
    // 0x103 (_ALPHA) inclui os bits de caixa: um deles basta.
    (class(c.into()) & kind).into()
}
/// Propriedades de um byte; só o ASCII tem alguma.
#[unsafe(no_mangle)]
pub extern "C" fn _isctype(c: i32, kind: i32) -> i32 {
    if (0..128).contains(&c) { (class(c as u32) & kind as u16).into() } else { 0 }
}
/// Os textos são UTF-8: nenhum byte começa um caractere duplo.
#[unsafe(no_mangle)]
pub extern "C" fn _ismbblead(_: u32) -> i32 {
    0
}
static CTYPE: Global<[u16; 257]> = Global::new([0; 257]);
/// Tabela com as propriedades de -1 a 255.
#[unsafe(no_mangle)]
pub extern "C" fn __pctype_func() -> *const u16 {
    // SAFETY: todas as threads escrevem os mesmos valores.
    unsafe {
        let table = CTYPE.ptr().cast::<u16>();
        for c in 0..128 {
            table.add(c + 1).write_volatile(class(c as u32));
        }
        table.add(1)
    }
}
macro_rules! classes {
    ($($name:ident = $bits:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: u16) -> i32 {
            iswctype(c, $bits)
        }
    )*};
}
classes! {
    iswalpha = ALPHA;
    iswdigit = DIGIT;
    iswalnum = ALPHA | DIGIT;
    iswupper = UPPER;
    iswlower = LOWER;
    iswspace = SPACE;
    iswpunct = PUNCTUATION;
    iswxdigit = HEX;
    iswcntrl = CONTROL;
    iswblank = BLANK;
    iswgraph = ALPHA | DIGIT | PUNCTUATION;
}
#[unsafe(no_mangle)]
pub extern "C" fn iswprint(c: u16) -> i32 {
    (iswgraph(c) != 0 || c == 32).into()
}
#[unsafe(no_mangle)]
pub extern "C" fn iswascii(c: u16) -> i32 {
    (c < 128).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wctype(name: *const u8) -> u16 {
    // SAFETY: contrato da função.
    match unsafe { cstr(name) } {
        b"alpha" => ALPHA,
        b"digit" => DIGIT,
        b"alnum" => ALPHA | DIGIT,
        b"upper" => UPPER,
        b"lower" => LOWER,
        b"space" => SPACE,
        b"punct" => PUNCTUATION,
        b"xdigit" => HEX,
        b"cntrl" => CONTROL,
        b"blank" => BLANK,
        b"graph" => ALPHA | DIGIT | PUNCTUATION,
        b"print" => ALPHA | DIGIT | PUNCTUATION | BLANK,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn towlower(c: u16) -> u16 {
    lower(c)
}
#[unsafe(no_mangle)]
pub extern "C" fn towupper(c: u16) -> u16 {
    upper(c)
}

// ---- conversões ----

const EILSEQ: i32 = 42;

/// Lê um caractere em UTF-8. `Err(true)` se `s` acabar no meio de um caractere possível.
pub fn decode(s: &[u8]) -> Result<(char, usize), bool> {
    match s.utf8_chunks().next() {
        Some(chunk) => match chunk.valid().chars().next() {
            Some(c) => Ok((c, c.len_utf8())),
            None => Err(core::str::from_utf8(s).err().is_some_and(|e| e.error_len().is_none())),
        },
        None => Err(true),
    }
}

/// Converte até `max` unidades. Sem destino, só conta. `None` se houver bytes inválidos.
unsafe fn to_wide(out: *mut u16, src: &[u8], max: usize) -> Option<usize> {
    let mut n = 0;
    for u in core::str::from_utf8(src).ok()?.encode_utf16() {
        if !out.is_null() {
            if n == max {
                break;
            }
            // SAFETY: `n < max`.
            unsafe { out.add(n).write(u) };
        }
        n += 1;
    }
    Some(n)
}
/// O mesmo, no outro sentido; não corta um caractere no meio.
unsafe fn to_narrow(out: *mut u8, src: &[u16], max: usize) -> Option<usize> {
    let mut n = 0;
    for c in char::decode_utf16(src.iter().copied()) {
        let mut b = [0; 4];
        let b = c.ok()?.encode_utf8(&mut b).as_bytes();
        if !out.is_null() {
            if n + b.len() > max {
                break;
            }
            // SAFETY: cabe em `max`.
            unsafe { out.add(n).copy_from_nonoverlapping(b.as_ptr(), b.len()) };
        }
        n += b.len();
    }
    Some(n)
}

macro_rules! convert {
    ($($plain:ident, $safe:ident: $from:ty => $to:ty = $f:ident, $text:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $plain(out: *mut $to, src: *const $from, n: usize) -> usize {
            // SAFETY: contrato da função.
            unsafe {
                let Some(len) = $f(out, $text(src), n) else {
                    set_errno(EILSEQ);
                    return usize::MAX;
                };
                if !out.is_null() && len < n {
                    out.add(len).write(0);
                }
                len
            }
        }
        /// Conta o terminador em `done` e no espaço.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $safe(done: *mut usize, out: *mut $to, cap: usize, src: *const $from, n: usize) -> i32 {
            // SAFETY: idem.
            unsafe {
                if !done.is_null() {
                    done.write(0);
                }
                let text = $text(src);
                let Some(all) = $f(null_mut(), text, 0) else { return refuse(out, cap, EILSEQ) };
                let len = if out.is_null() {
                    all
                } else {
                    let want = all.min(n);
                    if want >= cap && n != TRUNCATE {
                        return refuse(out, cap, ERANGE);
                    }
                    let len = $f(out, text, n.min(cap.saturating_sub(1))).unwrap_or(0);
                    out.add(len).write(0);
                    len
                };
                if !done.is_null() {
                    done.write(len + 1);
                }
                if !out.is_null() && n == TRUNCATE && len < all { STRUNCATE } else { 0 }
            }
        }
    )*};
}
convert! {
    mbstowcs, mbstowcs_s: u8 => u16 = to_wide, cstr;
    wcstombs, wcstombs_s: u16 => u8 = to_narrow, wstr;
}

/// `mbstate_t`: até quatro bytes de um caractere incompleto e quantos são. Um caractere
/// fora do plano básico deixa a segunda metade guardada, com a contagem 255.
type State = [u8; 8];
const PENDING: u8 = 255;
static SHARED: Global<State> = Global::new([0; 8]);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mbrtowc(out: *mut u16, src: *const u8, n: usize, state: *mut State) -> usize {
    const INCOMPLETE: usize = usize::MAX - 1;
    // SAFETY: contrato da função.
    unsafe {
        let st = &mut *(if state.is_null() { SHARED.ptr() } else { state });
        if src.is_null() {
            *st = [0; 8];
            return 0;
        }
        let put = |c: u16| {
            if !out.is_null() {
                out.write(c);
            }
        };
        if st[4] == PENDING {
            put(u16::from_le_bytes([st[0], st[1]]));
            *st = [0; 8];
            return 0;
        }
        let had = usize::from(st[4]).min(3);
        let mut buf = [0u8; 4];
        buf[..had].copy_from_slice(&st[..had]);
        let new = n.min(4 - had);
        for (i, b) in buf[had..had + new].iter_mut().enumerate() {
            *b = src.add(i).read();
            if *b == 0 {
                break; // não lê além do terminador
            }
        }
        match decode(&buf[..had + new]) {
            Ok((c, len)) => {
                let mut u = [0; 2];
                let u = c.encode_utf16(&mut u);
                put(u[0]);
                *st = [0; 8];
                if let [_, low] = u {
                    st[..2].copy_from_slice(&low.to_le_bytes());
                    st[4] = PENDING;
                }
                if c == '\0' { 0 } else { len - had }
            }
            Err(true) => {
                st[..4].copy_from_slice(&buf);
                st[4] = (had + new) as u8;
                INCOMPLETE
            }
            Err(false) => {
                *st = [0; 8];
                set_errno(EILSEQ);
                usize::MAX
            }
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mbtowc(out: *mut u16, src: *const u8, n: usize) -> i32 {
    let mut state = [0; 8];
    // SAFETY: idem.
    unsafe { if src.is_null() { 0 } else { mbrtowc(out, src, n, &mut state).cast_signed().max(-1) as i32 } }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mbrlen(src: *const u8, n: usize, state: *mut State) -> usize {
    // SAFETY: idem.
    unsafe { mbrtowc(null_mut(), src, n, state) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mblen(src: *const u8, n: usize) -> i32 {
    // SAFETY: idem.
    unsafe { mbtowc(null_mut(), src, n) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mbsinit(state: *const State) -> i32 {
    // SAFETY: idem.
    unsafe { state.is_null() || (*state)[4] == 0 }.into()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcrtomb(out: *mut u8, c: u16, state: *mut State) -> usize {
    // SAFETY: idem.
    unsafe {
        let st = &mut *(if state.is_null() { SHARED.ptr() } else { state });
        if out.is_null() {
            *st = [0; 8];
            return 1;
        }
        // A primeira metade de um par espera pela segunda.
        if (0xd800..0xdc00).contains(&c) {
            st[..2].copy_from_slice(&c.to_le_bytes());
            st[4] = PENDING;
            return 0;
        }
        let high = (st[4] == PENDING).then(|| u16::from_le_bytes([st[0], st[1]]));
        *st = [0; 8];
        match char::decode_utf16(high.into_iter().chain([c])).next() {
            Some(Ok(c)) => c.encode_utf8(core::slice::from_raw_parts_mut(out, c.len_utf8())).len(),
            _ => {
                set_errno(EILSEQ);
                usize::MAX
            }
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcrtomb_s(done: *mut usize, out: *mut u8, cap: usize, c: u16, state: *mut State) -> i32 {
    let mut b = [0; 4];
    // SAFETY: idem.
    unsafe {
        let n = wcrtomb(b.as_mut_ptr(), c, state);
        if !done.is_null() {
            done.write(n);
        }
        if n == usize::MAX {
            return EILSEQ;
        }
        if !out.is_null() {
            if n > cap {
                return refuse(out, cap, ERANGE);
            }
            out.copy_from_nonoverlapping(b.as_ptr(), n);
        }
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wctomb(out: *mut u8, c: u16) -> i32 {
    let mut state = [0; 8];
    // SAFETY: idem.
    unsafe { if out.is_null() { 0 } else { wcrtomb(out, c, &mut state) as i32 } }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wctomb_s(done: *mut i32, out: *mut u8, cap: usize, c: u16) -> i32 {
    let (mut state, mut n) = ([0; 8], 0);
    // SAFETY: idem.
    unsafe {
        let r = wcrtomb_s(&mut n, out, cap, c, &mut state);
        if !done.is_null() {
            done.write(n as i32);
        }
        r
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn btowc(c: i32) -> u16 {
    if (0..128).contains(&c) { c as u16 } else { u16::MAX }
}
#[unsafe(no_mangle)]
pub extern "C" fn wctob(c: u16) -> i32 {
    if c < 128 { c.into() } else { -1 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mbsrtowcs(out: *mut u16, src: *mut *const u8, n: usize, state: *mut State) -> usize {
    // SAFETY: idem.
    unsafe {
        let r = mbstowcs(out, src.read(), n);
        if !out.is_null() && r != usize::MAX {
            // Com o texto todo convertido, o ponteiro fica nulo.
            let units = core::slice::from_raw_parts(out, r);
            let used: usize = char::decode_utf16(units.iter().copied()).map(|c| c.map_or(0, char::len_utf8)).sum();
            src.write(if r < n { null() } else { src.read().add(used) });
            if !state.is_null() {
                state.write([0; 8]);
            }
        }
        r
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsrtombs(out: *mut u8, src: *mut *const u16, n: usize, _state: *mut State) -> usize {
    // SAFETY: idem.
    unsafe {
        let r = wcstombs(out, src.read(), n);
        if !out.is_null() && r != usize::MAX {
            let used = String8(core::slice::from_raw_parts(out, r)).units();
            src.write(if used == wstr(src.read()).len() { null() } else { src.read().add(used) });
        }
        r
    }
}
/// Bytes em UTF-8 válido.
struct String8<'a>(&'a [u8]);
impl String8<'_> {
    fn units(&self) -> usize {
        core::str::from_utf8(self.0).map_or(0, |s| s.encode_utf16().count())
    }
}

// ---- números ----

/// O prefixo ASCII de um texto, em que os números são lidos.
unsafe fn ascii(s: *const u16) -> Vec<u8> {
    // SAFETY: contrato de quem chama.
    let t = unsafe { wstr(s) };
    let mut v: Vec<u8> = t.iter().map_while(|&c| u8::try_from(c).ok().filter(u8::is_ascii)).collect();
    v.push(0);
    v
}
macro_rules! wide_numbers {
    ($($name:ident = $f:ident -> $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(s: *const u16, end: *mut *const u16, base: i32) -> $t {
            // SAFETY: contrato da função.
            unsafe {
                let v = ascii(s);
                let mut stop = v.as_ptr();
                let r = string::$f(v.as_ptr(), &mut stop, base);
                if !end.is_null() {
                    end.write(s.add(stop.offset_from_unsigned(v.as_ptr())));
                }
                r
            }
        }
    )*};
}
wide_numbers! {
    wcstol = strtol -> i32;
    wcstoul = strtoul -> u32;
    wcstoll = strtoll -> i64;
    wcstoull = strtoull -> u64;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcstod(s: *const u16, end: *mut *const u16) -> f64 {
    // SAFETY: idem.
    unsafe {
        let v = ascii(s);
        let mut stop = v.as_ptr();
        let r = string::strtod(v.as_ptr(), &mut stop);
        if !end.is_null() {
            end.write(s.add(stop.offset_from_unsigned(v.as_ptr())));
        }
        r
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcstof(s: *const u16, end: *mut *const u16) -> f32 {
    // SAFETY: idem.
    unsafe {
        let v = ascii(s);
        let mut stop = v.as_ptr();
        let r = string::strtof(v.as_ptr(), &mut stop);
        if !end.is_null() {
            end.write(s.add(stop.offset_from_unsigned(v.as_ptr())));
        }
        r
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wtoi(s: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { wcstol(s, null_mut(), 10) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wtoi64(s: *const u16) -> i64 {
    // SAFETY: idem.
    unsafe { wcstoll(s, null_mut(), 10) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wtof(s: *const u16) -> f64 {
    // SAFETY: idem.
    unsafe { wcstod(s, null_mut()) }
}

macro_rules! digits {
    ($($wide:ident, $safe:ident, $wide_safe:ident = $f:ident($t:ty);)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $wide(v: $t, out: *mut u16, base: u32) -> *mut u16 {
            // SAFETY: contrato da função.
            unsafe { $wide_safe(v, out, 66, base) };
            out
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $safe(v: $t, out: *mut u8, cap: usize, base: u32) -> i32 {
            let mut b = [0u8; 72];
            // SAFETY: idem; o maior número tem 65 caracteres.
            unsafe { strcpy_s(out, cap, string::$f(v, b.as_mut_ptr(), base)) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $wide_safe(v: $t, out: *mut u16, cap: usize, base: u32) -> i32 {
            let mut b = [0u8; 72];
            // SAFETY: idem.
            unsafe {
                let w = cstr(string::$f(v, b.as_mut_ptr(), base));
                if w.len() >= cap {
                    return refuse(out, cap, ERANGE);
                }
                for (i, &c) in w.iter().chain(&[0]).enumerate() {
                    out.add(i).write(c.into());
                }
            }
            0
        }
    )*};
}
digits! {
    _itow, _itoa_s, _itow_s = _itoa(i32);
    _ltow, _ltoa_s, _ltow_s = _ltoa(i32);
    _ultow, _ultoa_s, _ultow_s = _ultoa(u32);
    _i64tow, _i64toa_s, _i64tow_s = _i64toa(i64);
    _ui64tow, _ui64toa_s, _ui64tow_s = _ui64toa(u64);
}
