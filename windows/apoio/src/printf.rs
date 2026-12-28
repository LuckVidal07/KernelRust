//! O `printf` simples da `user32` e da `shlwapi`, sem números com vírgula.

/// Uma letra do formato: `u8` nas funções ANSI e `u16` nas outras.
pub trait Unit: Copy + 'static {
    /// `%s` pede um texto do mesmo tipo do formato.
    const WIDE: bool;
    fn code(self) -> u16;
    /// Escreve um texto do outro tipo, convertido, até `limit` letras.
    ///
    /// # Safety
    /// `p` é um texto terminado em zero, ou nulo.
    unsafe fn text(p: u64, wide: bool, limit: usize, put: &mut dyn FnMut(Self));
    fn new(c: u16) -> Self;
}
fn chars(p: u64, wide: bool) -> impl Iterator<Item = char> {
    // SAFETY: contrato de `Unit::text`: só um dos dois é lido.
    let (w, n) = unsafe {
        let p = core::ptr::with_exposed_provenance::<u16>(p as usize);
        if wide { (crate::wstr(p), &[][..]) } else { (&[][..], crate::cstr(p.cast())) }
    };
    let narrow = n.utf8_chunks().flat_map(|c| c.valid().chars());
    char::decode_utf16(w.iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).chain(narrow)
}
impl Unit for u8 {
    const WIDE: bool = false;
    fn code(self) -> u16 {
        self.into()
    }
    unsafe fn text(p: u64, wide: bool, limit: usize, put: &mut dyn FnMut(Self)) {
        let mut b = [0; 4];
        let mut n = 0;
        for c in chars(p, wide) {
            for &b in c.encode_utf8(&mut b).as_bytes() {
                if n < limit {
                    put(b);
                }
                n += 1;
            }
        }
    }
    fn new(c: u16) -> Self {
        c as u8
    }
}
impl Unit for u16 {
    const WIDE: bool = true;
    fn code(self) -> u16 {
        self
    }
    unsafe fn text(p: u64, wide: bool, limit: usize, put: &mut dyn FnMut(Self)) {
        chars(p, wide)
            .flat_map(|c| (0..c.len_utf16()).map(move |i| c.encode_utf16(&mut [0; 2])[i]))
            .take(limit)
            .for_each(put);
    }
    fn new(c: u16) -> Self {
        c
    }
}

/// # Safety
/// `args` tem um argumento para cada formato de `f`, do tipo que ele pede.
pub unsafe fn format<U: Unit>(f: &[U], mut args: *const u64, put: &mut dyn FnMut(U)) {
    let at = |i: usize| f.get(i).and_then(|c| u8::try_from(c.code()).ok()).unwrap_or(0);
    let mut i = 0;
    while i < f.len() {
        if at(i) != b'%' {
            put(f[i]);
            i += 1;
            continue;
        }
        i += 1;
        let (mut left, mut zero, mut alt) = (false, false, false);
        loop {
            match at(i) {
                b'-' => left = true,
                b'0' => zero = true,
                b'#' => alt = true,
                _ => break,
            }
            i += 1;
        }
        let mut next = || {
            // SAFETY: contrato da função.
            unsafe {
                let v = args.read();
                args = args.add(1);
                v
            }
        };
        let mut number = |i: &mut usize| {
            if at(*i) == b'*' {
                *i += 1;
                return usize::try_from(next() as i32).unwrap_or(0).min(1023);
            }
            let mut n = 0usize;
            while at(*i).is_ascii_digit() {
                n = (n * 10 + usize::from(at(*i) - b'0')).min(1023);
                *i += 1;
            }
            n
        };
        let width = number(&mut i);
        let mut precision = None;
        if at(i) == b'.' {
            i += 1;
            precision = Some(number(&mut i));
        }
        let (mut long, mut short, mut big) = (false, false, false);
        loop {
            match at(i) {
                b'l' if at(i + 1) == b'l' => {
                    big = true;
                    i += 1;
                }
                b'l' | b'w' => long = true,
                b'h' => short = true,
                b'I' if at(i + 1) == b'6' => {
                    big = true;
                    i += 2;
                }
                b'I' if at(i + 1) == b'3' => i += 2,
                b'I' => big = true,
                _ => break,
            }
            i += 1;
        }
        let kind = at(i);
        i += 1;
        if kind == b'%' {
            put(U::new(kind.into()));
            continue;
        }
        let v = next();
        let plain = if big { v } else { v & 0xffff_ffff };
        // Algarismos, do último para o primeiro.
        let mut digits = [0u8; 20];
        let mut count = 0;
        let mut spell = |mut n: u64, base: u64, first: u8| {
            while n > 0 {
                let d = (n % base) as u8;
                digits[count] = if d < 10 { b'0' + d } else { first + d - 10 };
                (n, count) = (n / base, count + 1);
            }
        };
        let mut sign: &[u8] = b"";
        let mut least = precision.unwrap_or(1);
        match kind {
            b'd' | b'i' => {
                let n = if big { v as i64 } else { i64::from(v as i32) };
                sign = if n < 0 { b"-" } else { b"" };
                spell(n.unsigned_abs(), 10, 0);
            }
            b'u' => spell(plain, 10, 0),
            b'x' => {
                sign = if alt { b"0x" } else { b"" };
                spell(plain, 16, b'a');
            }
            b'X' => {
                sign = if alt { b"0X" } else { b"" };
                spell(plain, 16, b'A');
            }
            b'p' => {
                least = 16;
                spell(v, 16, b'A');
            }
            b'c' | b'C' | b's' | b'S' => {
                let is_char = kind | 0x20 == b'c';
                let wide = if long || short { long } else { kind.is_ascii_lowercase() == U::WIDE };
                let limit = precision.unwrap_or(usize::MAX);
                let mut length = usize::from(is_char);
                if !is_char && width > 0 {
                    // SAFETY: o argumento é um texto terminado em zero.
                    unsafe { U::text(v, wide, limit, &mut |_| length += 1) };
                }
                let fill = width.saturating_sub(length);
                if !left {
                    (0..fill).for_each(|_| put(U::new(if zero { 48 } else { 32 })));
                }
                if is_char {
                    put(U::new(v as u16));
                } else {
                    // SAFETY: idem.
                    unsafe { U::text(v, wide, limit, put) };
                }
                if left {
                    (0..fill).for_each(|_| put(U::new(32)));
                }
                continue;
            }
            _ => continue,
        }
        let zeros = least.saturating_sub(count);
        let fill = width.saturating_sub(sign.len() + zeros + count);
        let mut many = |n: usize, c: u8| (0..n).for_each(|_| put(U::new(c.into())));
        if !left && !zero {
            many(fill, b' ');
        }
        sign.iter().for_each(|&c| many(1, c));
        if !left && zero {
            many(fill, b'0');
        }
        many(zeros, b'0');
        digits[..count].iter().rev().for_each(|&c| many(1, c));
        if left {
            many(fill, b' ');
        }
    }
}

/// Junta os argumentos dos registradores aos da pilha, na área que quem chama reserva, e passa
/// para a versão que recebe uma lista. `after_cap`: antes deles vem também o tamanho da área.
#[macro_export]
macro_rules! variadic {
    ($(after_cap $name:ident => $to:path;)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "mov [rsp + 32], r9",
                "lea r9, [rsp + 32]",
                "jmp {}",
                sym $to,
            )
        }
    )*};
    ($($name:ident => $to:path;)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "mov [rsp + 24], r8",
                "mov [rsp + 32], r9",
                "lea r8, [rsp + 24]",
                "jmp {}",
                sym $to,
            )
        }
    )*};
}
