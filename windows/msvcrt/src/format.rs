//! Interpretação dos formatos de `printf`.

use apoio::{cstr, wstr};
use core::fmt::Write;

/// O menor número tem 1074 casas; além delas só há zeros.
const MAX_PRECISION: usize = 1100;

#[derive(Default, Clone, Copy)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
    /// Larguras contam unidades de UTF-16, e não bytes.
    wide: bool,
}

impl Spec {
    fn units(&self, b: &[u8]) -> usize {
        // Cada caractere vale um, e os de quatro bytes, dois.
        let count = |b: &u8| if self.wide { usize::from(b & 0xc0 != 0x80) + usize::from(*b >= 0xf0) } else { 1 };
        b.iter().map(count).sum()
    }
}

/// Texto curto na pilha. O maior caso é `%f` do maior número: 309 algarismos.
struct Text {
    data: [u8; 1500],
    len: usize,
}
impl Text {
    fn new() -> Self {
        Self { data: [0; 1500], len: 0 }
    }
    fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}
impl Write for Text {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let dst = self.data.get_mut(self.len..self.len + s.len()).ok_or(core::fmt::Error)?;
        dst.copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

type Sink<'a> = &'a mut dyn FnMut(&[u8]);

fn pad(out: Sink, byte: u8, n: usize) {
    for _ in 0..n {
        out(&[byte]);
    }
}

/// Emite sinal, zeros e corpo respeitando a largura. Devolve o total de bytes.
fn emit(out: Sink, s: &Spec, sign: &[u8], zeros: usize, body: &[u8]) -> usize {
    let len = sign.len() + zeros + s.units(body);
    let fill = s.width.saturating_sub(len);
    if !s.left && !s.zero {
        pad(out, b' ', fill);
    }
    out(sign);
    if !s.left && s.zero {
        pad(out, b'0', fill);
    }
    pad(out, b'0', zeros);
    out(body);
    if s.left {
        pad(out, b' ', fill);
    }
    len + fill
}

fn sign(s: &Spec, negative: bool) -> &'static [u8] {
    match (negative, s.plus, s.space) {
        (true, ..) => b"-",
        (_, true, _) => b"+",
        (.., true) => b" ",
        _ => b"",
    }
}

fn integer(out: Sink, mut s: Spec, v: u64, negative: bool, signed: bool, conv: u8) -> usize {
    let mut t = Text::new();
    let _ = match conv {
        b'x' => write!(t, "{v:x}"),
        b'X' | b'p' => write!(t, "{v:X}"),
        b'o' => write!(t, "{v:o}"),
        _ => write!(t, "{v}"),
    };
    if s.precision == Some(0) && v == 0 {
        t.len = 0;
    }
    let mut zeros = s.precision.unwrap_or(1).saturating_sub(t.len);
    if s.precision.is_some() {
        s.zero = false; // a precisão anula o preenchimento com zeros
    }
    let prefix: &[u8] = match conv {
        _ if signed => sign(&s, negative),
        b'x' if s.alt && v != 0 => b"0x",
        b'X' if s.alt && v != 0 => b"0X",
        b'o' if s.alt && zeros == 0 && !t.bytes().starts_with(b"0") => {
            zeros = 1;
            b""
        }
        _ => b"",
    };
    emit(out, &s, prefix, zeros, t.bytes())
}

/// Notação científica no formato do C, com ao menos dois algarismos no expoente.
fn scientific(t: &mut Text, v: f64, precision: usize, alt: bool) -> i32 {
    let mut raw = Text::new();
    let _ = write!(raw, "{v:.precision$e}");
    let at = raw.bytes().iter().position(|&b| b == b'e').unwrap_or(raw.len);
    let text = |b: &[u8]| core::str::from_utf8(b).map_or(0, |s| s.parse::<i32>().unwrap_or(0));
    let exponent = text(raw.bytes().get(at + 1..).unwrap_or(b""));
    let _ = t.write_str(core::str::from_utf8(&raw.bytes()[..at]).unwrap_or(""));
    if alt && precision == 0 {
        let _ = t.write_str(".");
    }
    exponent
}

fn put_exponent(t: &mut Text, e: i32) {
    let _ = write!(t, "e{}{:02}", if e < 0 { '-' } else { '+' }, e.unsigned_abs());
}

/// `1.8p+1`: mantissa em base 16 e expoente de 2.
fn hexadecimal(t: &mut Text, v: f64, precision: Option<usize>, alt: bool) {
    let bits = v.to_bits();
    let (mut exponent, mut m) = ((bits >> 52) as i32 & 0x7ff, bits & ((1 << 52) - 1));
    if exponent != 0 {
        m |= 1 << 52;
    } else if m != 0 {
        exponent = 1;
    }
    exponent = if m == 0 { 0 } else { exponent - 1023 };
    let mut digits = 13;
    match precision {
        Some(p) if p < 13 => {
            // Arredonda para o par mais próximo.
            let drop = 52 - 4 * p as u32;
            let (rest, half) = (m & ((1 << drop) - 1), 1u64 << (drop - 1));
            m >>= drop;
            m += u64::from(rest > half || rest == half && m & 1 != 0);
            digits = p;
        }
        Some(_) => {}
        None => {
            while digits > 0 && m & 15 == 0 {
                m >>= 4;
                digits -= 1;
            }
        }
    }
    let _ = write!(t, "{:x}", m >> (4 * digits));
    if digits > 0 || alt {
        let _ = t.write_str(".");
    }
    if digits > 0 {
        let _ = write!(t, "{:0digits$x}", m & ((1 << (4 * digits)) - 1));
    }
    for _ in digits..precision.unwrap_or(0).min(MAX_PRECISION) {
        let _ = t.write_str("0");
    }
    let _ = write!(t, "p{exponent:+}");
}

fn real(out: Sink, mut s: Spec, v: f64, conv: u8) -> usize {
    let negative = v.is_sign_negative();
    let v = v.abs();
    let mut t = Text::new();
    let precision = s.precision.unwrap_or(6).min(MAX_PRECISION);
    let mut prefix = Text::new();
    let _ = prefix.write_str(core::str::from_utf8(sign(&s, negative)).unwrap_or(""));
    if !v.is_finite() {
        s.zero = false;
        // Como a biblioteca do Windows, distingue o resultado de uma conta sem sentido, que
        // o processador marca com o sinal e um só bit, e os que provocam exceção.
        const QUIET: u64 = 1 << 51;
        let mantissa = v.to_bits() & (2 * QUIET - 1);
        let _ = t.write_str(match mantissa {
            0 => "inf",
            QUIET if negative => "nan(ind)",
            m if m & QUIET == 0 => "nan(snan)",
            _ => "nan",
        });
    } else {
        match conv.to_ascii_lowercase() {
            b'a' => {
                let _ = prefix.write_str("0x");
                hexadecimal(&mut t, v, s.precision, s.alt);
            }
            b'e' => {
                let e = scientific(&mut t, v, precision, s.alt);
                put_exponent(&mut t, e);
            }
            b'g' => {
                let p = precision.max(1);
                let e = scientific(&mut t, v, p - 1, s.alt);
                let fixed = (-4..p as i32).contains(&e);
                if fixed {
                    t.len = 0;
                    let _ = write!(t, "{v:.*}", (p as i32 - 1 - e) as usize);
                    if s.alt && p as i32 - 1 == e {
                        let _ = t.write_str(".");
                    }
                }
                if !s.alt && t.bytes().contains(&b'.') {
                    while t.bytes().ends_with(b"0") {
                        t.len -= 1;
                    }
                    if t.bytes().ends_with(b".") {
                        t.len -= 1;
                    }
                }
                if !fixed {
                    put_exponent(&mut t, e);
                }
            }
            _ => {
                let _ = write!(t, "{v:.precision$}");
                if s.alt && precision == 0 {
                    let _ = t.write_str(".");
                }
            }
        }
    }
    if conv.is_ascii_uppercase() {
        t.data[..t.len].make_ascii_uppercase();
        prefix.data[..prefix.len].make_ascii_uppercase();
    }
    emit(out, &s, prefix.bytes(), 0, t.bytes())
}

fn wide_text(out: Sink, s: &Spec, text: &[u16]) -> usize {
    let chars = || char::decode_utf16(text.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER));
    let limit = s.precision.unwrap_or(usize::MAX);
    let (mut len, mut count) = (0, 0);
    for c in chars() {
        let n = if s.wide { c.len_utf16() } else { c.len_utf8() };
        if len + n > limit {
            break;
        }
        len += n;
        count += 1;
    }
    let fill = s.width.saturating_sub(len);
    if !s.left {
        pad(out, b' ', fill);
    }
    for c in chars().take(count) {
        out(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    if s.left {
        pad(out, b' ', fill);
    }
    len + fill
}

/// Formata `fmt` com os argumentos em `args`. Devolve o total de bytes emitidos ou, nas
/// funções `w`, de unidades de UTF-16. O que é emitido está sempre em UTF-8.
///
/// # Safety
/// `args` deve ter os argumentos que `fmt` pede, com os tipos certos.
pub unsafe fn format(fmt: &[u8], mut args: *const u64, wide_function: bool, out: Sink) -> usize {
    // SAFETY: garantido por quem chama.
    let mut next = || unsafe {
        let v = args.read();
        args = args.add(1);
        v
    };
    let mut total = 0;
    let mut i = 0;
    let at = |i: usize| fmt.get(i).copied().unwrap_or(0);
    while i < fmt.len() {
        if at(i) != b'%' {
            let end = fmt[i..].iter().position(|&b| b == b'%').map_or(fmt.len(), |n| i + n);
            out(&fmt[i..end]);
            total += Spec { wide: wide_function, ..Spec::default() }.units(&fmt[i..end]);
            i = end;
            continue;
        }
        i += 1;
        let mut s = Spec { wide: wide_function, ..Spec::default() };
        loop {
            match at(i) {
                b'-' => s.left = true,
                b'+' => s.plus = true,
                b' ' => s.space = true,
                b'#' => s.alt = true,
                b'0' => s.zero = true,
                _ => break,
            }
            i += 1;
        }
        let mut number = |i: &mut usize| {
            if at(*i) == b'*' {
                *i += 1;
                return next() as i32;
            }
            let mut v = 0i32;
            while at(*i).is_ascii_digit() {
                v = v.saturating_mul(10).saturating_add((at(*i) - b'0').into());
                *i += 1;
            }
            v
        };
        let width = number(&mut i);
        s.left |= width < 0;
        s.width = width.unsigned_abs() as usize;
        if at(i) == b'.' {
            i += 1;
            s.precision = usize::try_from(number(&mut i)).ok();
        }
        // Tamanho do inteiro em bits. `long` tem 32 no Windows.
        let (mut bits, mut wide) = (32, None);
        loop {
            match at(i) {
                b'h' => (bits, wide) = (bits / 2, Some(false)),
                b'l' if at(i + 1) == b'l' => {
                    bits = 64;
                    i += 1;
                }
                b'l' | b'w' => wide = Some(true),
                b'I' if fmt[i..].starts_with(b"I64") => {
                    bits = 64;
                    i += 2;
                }
                b'I' if fmt[i..].starts_with(b"I32") => i += 2,
                b'I' | b'z' | b'j' | b't' => bits = 64,
                b'L' => {}
                _ => break,
            }
            i += 1;
        }
        let conv = at(i);
        i += 1;
        let shift = 64 - bits.clamp(8, 64);
        // `%S` e `%C` são do tipo contrário ao da função.
        let wide = wide.unwrap_or(wide_function != matches!(conv, b'S' | b'C'));
        total += match conv {
            0 => break,
            b'%' => {
                out(b"%");
                1
            }
            b'd' | b'i' => {
                let v = (next() << shift) as i64 >> shift;
                integer(out, s, v.unsigned_abs(), v < 0, true, conv)
            }
            b'u' | b'x' | b'X' | b'o' => integer(out, s, next() << shift >> shift, false, false, conv),
            b'p' => {
                s.precision = Some(16);
                integer(out, s, next(), false, false, conv)
            }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => real(out, s, f64::from_bits(next()), conv),
            b'c' | b'C' if !wide => {
                s.zero = false;
                emit(out, &s, b"", 0, &[next() as u8])
            }
            b'c' | b'C' => {
                s.precision = None;
                wide_text(out, &s, &[next() as u16])
            }
            b's' | b'S' => {
                let p = next();
                s.zero = false;
                if p == 0 {
                    emit(out, &s, b"", 0, b"(null)")
                } else if wide {
                    // Com precisão, o texto pode não ter terminador.
                    // SAFETY: garantido por quem chama.
                    let text = unsafe {
                        let p = p as *const u16;
                        match s.precision {
                            Some(max) => {
                                let n = (0..max).take_while(|&k| p.add(k).read() != 0).count();
                                core::slice::from_raw_parts(p, n)
                            }
                            None => wstr(p),
                        }
                    };
                    wide_text(out, &s, text)
                } else {
                    let p = p as *const u8;
                    // SAFETY: idem.
                    let text = unsafe {
                        match s.precision {
                            Some(max) => {
                                let n = (0..max).take_while(|&k| p.add(k).read() != 0).count();
                                core::slice::from_raw_parts(p, n)
                            }
                            None => cstr(p),
                        }
                    };
                    emit(out, &s, b"", 0, text)
                }
            }
            // Conversão desconhecida (inclusive `%n`, recusada por segurança).
            other => {
                out(&[other]);
                1
            }
        };
    }
    total
}
