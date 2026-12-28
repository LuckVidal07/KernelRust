//! Caminhos e textos da `shlwapi.dll`. No Windows eles ficam na `kernelbase`; aqui, nesta DLL.
//!
//! As versões ANSI trabalham direto sobre o UTF-8, onde barras, pontos e dois-pontos são
//! sempre um byte só.

use crate::*;
use alloc::vec::Vec;
use core::ptr::null_mut;

const MAX_PATH: usize = 260;

/// Uma letra de um texto, em UTF-8 ou em UTF-16.
trait Unit: Copy + PartialEq {
    fn code(self) -> u16;
    fn new(ascii: u8) -> Self;
    /// Mantém a parte de fora do ASCII como está nas de 8 bits.
    fn lower(self) -> Self;
    unsafe fn text<'a>(p: *const Self) -> &'a [Self];
    fn wide(text: &[Self]) -> Vec<u16>;
}
impl Unit for u8 {
    fn code(self) -> u16 {
        self.into()
    }
    fn new(ascii: u8) -> Self {
        ascii
    }
    fn lower(self) -> Self {
        self.to_ascii_lowercase()
    }
    unsafe fn text<'a>(p: *const Self) -> &'a [Self] {
        // SAFETY: contrato das funções que chamam esta.
        unsafe { apoio::cstr(p) }
    }
    fn wide(text: &[Self]) -> Vec<u16> {
        let mut out = Vec::new();
        text.utf8_chunks().for_each(|c| out.extend(c.valid().encode_utf16()));
        out
    }
}
impl Unit for u16 {
    fn code(self) -> u16 {
        self
    }
    fn new(ascii: u8) -> Self {
        ascii.into()
    }
    fn lower(self) -> Self {
        locale::lower(self)
    }
    unsafe fn text<'a>(p: *const Self) -> &'a [Self] {
        // SAFETY: idem.
        unsafe { apoio::wstr(p) }
    }
    fn wide(text: &[Self]) -> Vec<u16> {
        text.to_vec()
    }
}
fn is<U: Unit>(c: Option<&U>, ascii: u8) -> bool {
    c.is_some_and(|c| c.code() == ascii.into())
}
fn slash<U: Unit>(c: &U) -> bool {
    matches!(c.code(), 0x5c | 0x2f)
}
fn same<U: Unit>(a: &[U], b: &[U], fold: bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || fold && x.lower() == y.lower())
}
/// Grava com o zero final. Quem chama já conferiu o espaço.
unsafe fn put<U: Unit>(out: *mut U, text: &[U]) {
    // SAFETY: contrato das funções que chamam esta. A origem pode ser a própria saída.
    unsafe {
        out.copy_from(text.as_ptr(), text.len());
        out.add(text.len()).write(U::new(0));
    }
}

/// Onde começa o nome do arquivo. Uma barra no fim faz parte do nome.
fn file_name<U: Unit>(p: &[U]) -> usize {
    let starts = (1..p.len()).filter(|&i| (slash(&p[i - 1]) || is(p.get(i - 1), b':')) && !slash(&p[i]));
    starts.last().unwrap_or(0)
}
/// Onde começa a extensão, com o ponto, ou o fim do texto.
fn extension<U: Unit>(p: &[U]) -> usize {
    let dot = p.iter().rposition(|c| c.code() == u16::from(b'.'));
    dot.filter(|&d| !p[d..].iter().any(|c| slash(c) || c.code() == 32)).unwrap_or(p.len())
}
/// Tamanho da raiz: `C:\\`, `\\\\servidor\\pasta`, `\\` ou nada.
fn root<U: Unit>(p: &[U]) -> usize {
    if is(p.get(1), b':') {
        return if p.get(2).is_some_and(slash) { 3 } else { 2 };
    }
    match p {
        [a, b, rest @ ..] if slash(a) && slash(b) => {
            let mut ends = rest.iter().enumerate().filter(|(_, c)| slash(*c)).map(|(i, _)| i + 2);
            ends.next();
            ends.next().unwrap_or(p.len())
        }
        [a, ..] if slash(a) => 1,
        _ => 0,
    }
}
/// Resolve `.` e `..`.
fn canonical<U: Unit>(p: &[U]) -> Vec<U> {
    let start = root(p);
    let mut out = p[..start].to_vec();
    let last = p[start..].split(slash).count();
    for (i, part) in p[start..].split(slash).enumerate() {
        match part {
            [a] if a.code() == u16::from(b'.') => {}
            [a, b] if a.code() == u16::from(b'.') && b.code() == u16::from(b'.') => {
                let cut = out[start..].iter().rposition(slash).map_or(start, |i| start + i);
                out.truncate(cut);
            }
            _ => {
                if out.len() > start || i > 0 && out.is_empty() {
                    out.push(U::new(b'\\'));
                }
                out.extend_from_slice(part);
            }
        }
        if i + 1 == last && out.is_empty() {
            out.push(U::new(b'\\'));
        }
    }
    out
}
fn join<U: Unit>(folder: &[U], name: &[U]) -> Vec<U> {
    let mut p = match root(name) {
        // Só a raiz do disco da pasta.
        1 => folder[..root(folder).min(2)].to_vec(),
        0 => folder.to_vec(),
        _ => Vec::new(),
    };
    if root(name) == 0 && !p.is_empty() && !name.is_empty() && !p.last().is_some_and(slash) {
        p.push(U::new(b'\\'));
    }
    p.extend_from_slice(name);
    canonical(&p)
}
/// `*` e `?`; vários padrões separados por ponto e vírgula.
fn matches_pattern<U: Unit>(name: &[U], patterns: &[U]) -> bool {
    fn one<U: Unit>(name: &[U], p: &[U]) -> bool {
        let (mut n, mut i) = (0, 0);
        let mut star = None;
        while n < name.len() {
            if is(p.get(i), b'*') {
                star = Some((i, n));
                i += 1;
            } else if is(p.get(i), b'?') || p.get(i).is_some_and(|c| c.lower() == name[n].lower()) {
                (n, i) = (n + 1, i + 1);
            } else if let Some((s, from)) = star {
                star = Some((s, from + 1));
                (i, n) = (s + 1, from + 1);
            } else {
                return false;
            }
        }
        p[i..].iter().all(|c| c.code() == u16::from(b'*'))
    }
    patterns.split(|c| c.code() == u16::from(b';')).any(|p| {
        let skip = p.iter().take_while(|c| c.code() == 32).count();
        let p = &p[skip..];
        // `*.*` serve também para nomes sem ponto.
        !p.is_empty() && (one(name, p) || p.len() == 3 && p.iter().map(|c| c.code()).eq("*.*".encode_utf16()))
    })
}
/// Procura um texto dentro do outro, entre os primeiros `n` caracteres.
unsafe fn search<U: Unit>(text: *const U, what: *const U, n: usize, fold: bool, last: bool) -> *mut U {
    // SAFETY: contrato das funções que chamam esta.
    let (t, w) = unsafe { (U::text(text), U::text(what)) };
    let t = &t[..t.len().min(n)];
    if w.is_empty() {
        return null_mut();
    }
    let mut found = t.windows(w.len()).enumerate().filter(|(_, x)| same(x, w, fold)).map(|(i, _)| i);
    let at = if last { found.last() } else { found.next() };
    at.map_or(null_mut(), |i| text.wrapping_add(i).cast_mut())
}
unsafe fn character<U: Unit>(text: *const U, c: u16, fold: bool, last: bool) -> *mut U {
    // SAFETY: idem.
    let t = unsafe { U::text(text) };
    let lower = |c: u16| if fold { locale::lower(c) } else { c };
    let mut found = t.iter().enumerate().filter(|(_, x)| lower(x.code()) == lower(c)).map(|(i, _)| i);
    let at = if last { found.last() } else { found.next() };
    at.map_or(null_mut(), |i| text.wrapping_add(i).cast_mut())
}
/// Compara pelo valor das letras, como as `StrCmpN`.
unsafe fn compare<U: Unit>(a: *const U, b: *const U, n: usize, fold: bool) -> i32 {
    // SAFETY: idem.
    let (a, b) = unsafe { (U::text(a), U::text(b)) };
    let lower = |c: &U| if fold { c.lower().code() } else { c.code() };
    let key = |t: &[U]| t.iter().take(n).map(lower).collect::<Vec<_>>();
    key(a).cmp(&key(b)) as i32
}
unsafe fn duplicate<U: Unit>(text: *const U) -> *mut U {
    // SAFETY: idem; o bloco tem lugar para o texto e o zero.
    unsafe {
        let t = U::text(text);
        let p = memory::LocalAlloc(0, (t.len() + 1) * size_of::<U>()).cast::<U>();
        if !p.is_null() {
            put(p, t);
        }
        p
    }
}
fn number<U: Unit>(text: &[U], hexadecimal: bool) -> Option<i64> {
    let skip = text.iter().take_while(|c| matches!(c.code(), 9 | 10 | 13 | 32)).count();
    let t: Vec<u8> = text[skip..].iter().map(|c| u8::try_from(c.code()).unwrap_or(0)).collect();
    let (minus, t) = match t[..] {
        [b'-', ref r @ ..] => (true, r),
        [b'+', ref r @ ..] => (false, r),
        ref r => (false, r),
    };
    let (base, t) = match t {
        [b'0', b'x' | b'X', r @ ..] if hexadecimal => (16, r),
        t => (10, t),
    };
    let digits: Vec<u32> = t.iter().map_while(|&c| char::from(c).to_digit(base)).collect();
    let n = digits.iter().fold(0i64, |n, &d| n.wrapping_mul(base.into()).wrapping_add(d.into()));
    (!digits.is_empty()).then_some(if minus { n.wrapping_neg() } else { n })
}
fn attributes<U: Unit>(p: &[U]) -> Option<u32> {
    let mut p = U::wide(p);
    p.push(0);
    // SAFETY: texto local terminado em zero.
    Some(unsafe { file::GetFileAttributesW(p.as_ptr()) }).filter(|&a| a != u32::MAX)
}
/// Um tamanho de arquivo para pessoas: três algarismos e a unidade.
fn size_text(n: u64, only_kb: bool) -> Vec<u16> {
    let text = if only_kb {
        let mut digits = alloc::format!("{}", n.div_ceil(1024));
        let mut at = digits.len();
        while at > 3 {
            at -= 3;
            digits.insert(at, '.');
        }
        digits + " KB"
    } else if n < 1024 {
        alloc::format!("{n} bytes")
    } else {
        let mut unit = 0;
        while n >> (10 * (unit + 2)) != 0 {
            unit += 1;
        }
        let whole = n >> (10 * (unit + 1));
        let hundredths = ((u128::from(n) * 100) >> (10 * (unit + 1))) % 100;
        let name = ["KB", "MB", "GB", "TB", "PB", "EB"][unit];
        match whole {
            0..10 => alloc::format!("{whole},{hundredths:02} {name}"),
            10..100 => alloc::format!("{whole},{} {name}", hundredths / 10),
            _ => alloc::format!("{whole} {name}"),
        }
    };
    text.encode_utf16().collect()
}

/// Pares de funções, para textos em UTF-16 e em ANSI. `U` é o tipo da letra em cada uma.
macro_rules! both {
    ($(fn $wide:ident $narrow:ident($($a:ident: $t:ty),*) -> $ret:ty $body:block)*) => {
        both!(@module wide_text, u16, $($wide($($a: $t),*) -> $ret $body)*);
        both!(@module narrow_text, u8, $($narrow($($a: $t),*) -> $ret $body)*);
    };
    (@module $module:ident, $unit:ty, $($name:ident($($a:ident: $t:ty),*) -> $ret:ty $body:block)*) => {
        mod $module {
            use super::*;
            type U = $unit;
            $(
                #[unsafe(no_mangle)]
                #[allow(unused_unsafe)]
                pub unsafe extern "system" fn $name($($a: $t),*) -> $ret {
                    // SAFETY: contrato publicado da função.
                    unsafe { $body }
                }
            )*
        }
    };
}
both! {
    fn PathFindFileNameW PathFindFileNameA(p: *const U) -> *const U { p.wrapping_add(file_name(U::text(p))) }
    fn PathFindExtensionW PathFindExtensionA(p: *const U) -> *const U { p.wrapping_add(extension(U::text(p))) }
    fn PathStripPathW PathStripPathA(p: *mut U) -> () {
        let t = U::text(p);
        put(p, &t[file_name(t)..]);
    }
    fn PathRemoveExtensionW PathRemoveExtensionA(p: *mut U) -> () {
        p.add(extension(U::text(p))).write(U::new(0));
    }
    fn PathAddExtensionW PathAddExtensionA(p: *mut U, e: *const U) -> i32 {
        let t = U::text(p);
        let exe = [b'.', b'e', b'x', b'e'].map(U::new);
        let e = if e.is_null() { &exe[..] } else { U::text(e) };
        let fits = extension(t) == t.len() && t.len() + e.len() < MAX_PATH;
        if fits {
            put(p.add(t.len()), e);
        }
        fits.into()
    }
    fn PathRenameExtensionW PathRenameExtensionA(p: *mut U, e: *const U) -> i32 {
        let (at, e) = (extension(U::text(p)), U::text(e));
        let fits = at + e.len() < MAX_PATH;
        if fits {
            put(p.add(at), e);
        }
        fits.into()
    }
    fn PathRemoveFileSpecW PathRemoveFileSpecA(p: *mut U) -> i32 {
        let t = U::text(p);
        let start = root(t);
        let cut = t[start..].iter().rposition(slash).map_or(start, |i| start + i);
        p.add(cut).write(U::new(0));
        (cut < t.len()).into()
    }
    fn PathAddBackslashW PathAddBackslashA(p: *mut U) -> *mut U {
        let t = U::text(p);
        let mut n = t.len();
        if n + 1 >= MAX_PATH {
            return null_mut();
        }
        if n > 0 && !slash(&t[n - 1]) {
            put(p.add(n), &[U::new(b'\\')]);
            n += 1;
        }
        p.add(n)
    }
    fn PathRemoveBackslashW PathRemoveBackslashA(p: *mut U) -> *mut U {
        let t = U::text(p);
        let last = t.len().saturating_sub(1);
        if t.len() > root(t) && slash(&t[last]) {
            p.add(last).write(U::new(0));
        }
        p.add(last)
    }
    fn PathCanonicalizeW PathCanonicalizeA(out: *mut U, p: *const U) -> i32 {
        let t = canonical(U::text(p));
        put(out, &t[..t.len().min(MAX_PATH - 1)]);
        (t.len() < MAX_PATH).into()
    }
    fn PathCombineW PathCombineA(out: *mut U, folder: *const U, name: *const U) -> *mut U {
        if folder.is_null() && name.is_null() {
            return null_mut();
        }
        let t = join(U::text(folder), U::text(name));
        if t.len() >= MAX_PATH {
            out.write(U::new(0));
            return null_mut();
        }
        put(out, &t);
        out
    }
    fn PathAppendW PathAppendA(p: *mut U, more: *const U) -> i32 {
        let more = U::text(more);
        let skip = if root(more) == 1 { more.iter().take_while(|c| slash(*c)).count() } else { 0 };
        let t = join(U::text(p), &more[skip..]);
        let fits = t.len() < MAX_PATH;
        if fits {
            put(p, &t);
        }
        fits.into()
    }
    fn PathStripToRootW PathStripToRootA(p: *mut U) -> i32 {
        let n = root(U::text(p));
        p.add(n).write(U::new(0));
        (n > 0).into()
    }
    fn PathSkipRootW PathSkipRootA(p: *const U) -> *const U {
        match root(U::text(p)) {
            0 => core::ptr::null(),
            n => p.wrapping_add(n),
        }
    }
    fn PathIsRootW PathIsRootA(p: *const U) -> i32 {
        let t = U::text(p);
        (!t.is_empty() && root(t) == t.len() && !(t.len() == 2 && is(t.get(1), b':'))).into()
    }
    fn PathIsRelativeW PathIsRelativeA(p: *const U) -> i32 { (root(U::text(p)) == 0).into() }
    fn PathIsUNCW PathIsUNCA(p: *const U) -> i32 { U::text(p).starts_with(&[b'\\', b'\\'].map(U::new)).into() }
    fn PathIsURLW PathIsURLA(p: *const U) -> i32 {
        let t = U::text(p);
        let scheme = t.iter().position(|c| c.code() == u16::from(b':')).unwrap_or(0);
        (scheme > 1 && t[..scheme].iter().all(|c| u8::try_from(c.code()).is_ok_and(|c| c.is_ascii_alphanumeric()))).into()
    }
    fn PathIsFileSpecW PathIsFileSpecA(p: *const U) -> i32 {
        (!U::text(p).iter().any(|c| slash(c) || c.code() == u16::from(b':'))).into()
    }
    fn PathIsPrefixW PathIsPrefixA(prefix: *const U, p: *const U) -> i32 {
        let (a, b) = (U::text(prefix), U::text(p));
        (b.len() >= a.len()
            && same(a, &b[..a.len()], true)
            && (b.len() == a.len() || a.last().is_some_and(slash) || slash(&b[a.len()])))
        .into()
    }
    fn PathFileExistsW PathFileExistsA(p: *const U) -> i32 { attributes(U::text(p)).is_some().into() }
    fn PathIsDirectoryW PathIsDirectoryA(p: *const U) -> i32 {
        attributes(U::text(p)).filter(|a| a & 0x10 != 0).unwrap_or(0) as i32
    }
    fn PathGetDriveNumberW PathGetDriveNumberA(p: *const U) -> i32 {
        match U::text(p) {
            [d, colon, ..] if is(Some(colon), b':') => {
                u8::try_from(d.lower().code()).ok().filter(u8::is_ascii_lowercase).map_or(-1, |d| i32::from(d - b'a'))
            }
            _ => -1,
        }
    }
    fn PathFindNextComponentW PathFindNextComponentA(p: *const U) -> *const U {
        let t = U::text(p);
        if t.is_empty() {
            return core::ptr::null();
        }
        p.wrapping_add(t.iter().position(slash).map_or(t.len(), |i| i + 1))
    }
    fn PathMatchSpecW PathMatchSpecA(p: *const U, spec: *const U) -> i32 {
        matches_pattern(U::text(p), U::text(spec)).into()
    }
    fn PathQuoteSpacesW PathQuoteSpacesA(p: *mut U) -> i32 {
        let t = U::text(p);
        let quotes = t.iter().any(|c| c.code() == 32) && t.len() + 2 < MAX_PATH;
        if quotes {
            let mark = [U::new(b'"')];
            put(p, &[&mark[..], t, &mark[..]].concat());
        }
        quotes.into()
    }
    fn PathUnquoteSpacesW PathUnquoteSpacesA(p: *mut U) -> i32 {
        let t = U::text(p);
        let quoted = t.len() > 1 && is(t.first(), b'"') && is(t.last(), b'"');
        if quoted {
            put(p, &t[1..t.len() - 1]);
        }
        quoted.into()
    }
    fn PathGetArgsW PathGetArgsA(p: *const U) -> *const U {
        let t = U::text(p);
        let mut quoted = false;
        let end = t.iter().position(|c| {
            quoted ^= c.code() == u16::from(b'"');
            c.code() == 32 && !quoted
        });
        p.wrapping_add(end.map_or(t.len(), |i| i + 1))
    }
    fn PathRemoveArgsW PathRemoveArgsA(p: *mut U) -> () {
        let t = U::text(p);
        let mut quoted = false;
        let end = t.iter().position(|c| {
            quoted ^= c.code() == u16::from(b'"');
            c.code() == 32 && !quoted
        });
        p.add(end.unwrap_or(t.len())).write(U::new(0));
    }
    fn PathRemoveBlanksW PathRemoveBlanksA(p: *mut U) -> () {
        let t = U::text(p);
        let a = t.iter().take_while(|c| c.code() == 32).count();
        let b = t.iter().rposition(|c| c.code() != 32).map_or(a, |i| i + 1);
        put(p, &t[a..b]);
    }
    fn PathCompactPathExW PathCompactPathExA(out: *mut U, p: *const U, cap: u32, flags: u32) -> i32 {
        let (t, room) = (U::text(p), (cap as usize).saturating_sub(1));
        if t.len() <= room {
            put(out, t);
            return 1;
        }
        let name = &t[file_name(t).saturating_sub(1)..];
        let dots = [U::new(b'.'); 3];
        let short = if name.len() + 3 <= room {
            [&t[..room - 3 - name.len()], &dots[..], name].concat()
        } else {
            [&name[1.min(name.len())..][..room.saturating_sub(3).min(name.len() - 1)], &dots[..room.min(3)]].concat()
        };
        let _ = flags;
        put(out, &short);
        1
    }
    fn StrStrW StrStrA(t: *const U, what: *const U) -> *mut U { search(t, what, usize::MAX, false, false) }
    fn StrStrIW StrStrIA(t: *const U, what: *const U) -> *mut U { search(t, what, usize::MAX, true, false) }
    fn StrStrNW StrStrNA(t: *const U, what: *const U, n: u32) -> *mut U { search(t, what, n as usize, false, false) }
    fn StrStrNIW StrStrNIA(t: *const U, what: *const U, n: u32) -> *mut U { search(t, what, n as usize, true, false) }
    fn StrRStrIW StrRStrIA(t: *const U, end: *const U, what: *const U) -> *mut U {
        let n = if end.is_null() { usize::MAX } else { end.offset_from(t).max(0) as usize };
        search(t, what, n.saturating_add(U::text(what).len().saturating_sub(1)), true, true)
    }
    fn StrChrW StrChrA(t: *const U, c: u16) -> *mut U { character(t, c, false, false) }
    fn StrChrIW StrChrIA(t: *const U, c: u16) -> *mut U { character(t, c, true, false) }
    fn StrRChrW StrRChrA(t: *const U, _end: *const U, c: u16) -> *mut U { character(t, c, false, true) }
    fn StrRChrIW StrRChrIA(t: *const U, _end: *const U, c: u16) -> *mut U { character(t, c, true, true) }
    fn StrCmpNW StrCmpNA(a: *const U, b: *const U, n: i32) -> i32 { compare(a, b, n.max(0) as usize, false) }
    fn StrCmpNIW StrCmpNIA(a: *const U, b: *const U, n: i32) -> i32 { compare(a, b, n.max(0) as usize, true) }
    fn StrCmpNCW StrCmpNCA(a: *const U, b: *const U, n: i32) -> i32 { compare(a, b, n.max(0) as usize, false) }
    fn StrCmpNICW StrCmpNICA(a: *const U, b: *const U, n: i32) -> i32 { compare(a, b, n.max(0) as usize, true) }
    fn StrCmpCW StrCmpCA(a: *const U, b: *const U) -> i32 { compare(a, b, usize::MAX, false) }
    fn StrCmpICW StrCmpICA(a: *const U, b: *const U) -> i32 { compare(a, b, usize::MAX, true) }
    fn StrIsIntlEqualW StrIsIntlEqualA(exact: i32, a: *const U, b: *const U, n: i32) -> i32 {
        (compare(a, b, n.max(0) as usize, exact == 0) == 0).into()
    }
    fn StrToIntW StrToIntA(t: *const U) -> i32 { number(U::text(t), false).unwrap_or(0) as i32 }
    fn StrToIntExW StrToIntExA(t: *const U, flags: u32, out: *mut i32) -> i32 {
        let n = number(U::text(t), flags & 1 != 0);
        out.write(n.unwrap_or(0) as i32);
        n.is_some().into()
    }
    fn StrToInt64ExW StrToInt64ExA(t: *const U, flags: u32, out: *mut i64) -> i32 {
        let n = number(U::text(t), flags & 1 != 0);
        out.write(n.unwrap_or(0));
        n.is_some().into()
    }
    fn StrDupW StrDupA(t: *const U) -> *mut U { duplicate(t) }
    fn StrSpnW StrSpnA(t: *const U, set: *const U) -> i32 {
        let set = U::text(set);
        U::text(t).iter().take_while(|c| set.contains(c)).count() as i32
    }
    fn StrCSpnW StrCSpnA(t: *const U, set: *const U) -> i32 {
        let set = U::text(set);
        U::text(t).iter().take_while(|c| !set.contains(c)).count() as i32
    }
    fn StrPBrkW StrPBrkA(t: *const U, set: *const U) -> *mut U {
        let set = U::text(set);
        let at = U::text(t).iter().position(|c| set.contains(c));
        at.map_or(null_mut(), |i| t.wrapping_add(i).cast_mut())
    }
    fn StrTrimW StrTrimA(p: *mut U, set: *const U) -> i32 {
        let (t, set) = (U::text(p), U::text(set));
        let a = t.iter().take_while(|c| set.contains(c)).count();
        let b = t.iter().rposition(|c| !set.contains(c)).map_or(a, |i| i + 1);
        put(p, &t[a..b]);
        (b - a < t.len()).into()
    }
    fn StrCatBuffW StrCatBuffA(p: *mut U, more: *const U, cap: i32) -> *mut U {
        let (n, more) = (U::text(p).len(), U::text(more));
        let room = (cap.max(0) as usize).saturating_sub(n + 1);
        if room > 0 {
            put(p.add(n), &more[..more.len().min(room)]);
        }
        p
    }
    fn ChrCmpIW ChrCmpIA(a: u16, b: u16) -> i32 { (locale::lower(a) != locale::lower(b)).into() }
    fn wvnsprintfW wvnsprintfA(out: *mut U, cap: i32, f: *const U, args: *const u64) -> i32 {
        let mut all = Vec::new();
        apoio::printf::format(U::text(f), args, &mut |c| all.push(c));
        let Some(room) = usize::try_from(cap).ok().filter(|&c| c > 0) else { return -1 };
        put(out, &all[..all.len().min(room - 1)]);
        if all.len() < room { all.len() as i32 } else { -1 }
    }
}
apoio::variadic! {
    after_cap wnsprintfW => wide_text::wvnsprintfW;
    after_cap wnsprintfA => narrow_text::wvnsprintfA;
}

// ---- as que só existem em uma forma, ou que diferem entre as duas ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCmpW(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: contrato da função.
    unsafe { locale::lstrcmpW(a, b) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCmpIW(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { locale::lstrcmpiW(a, b) }
}
/// Compara como as pastas são mostradas: os números, pelo valor.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCmpLogicalW(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: idem.
    let (mut a, mut b) = unsafe { (u16::text(a), u16::text(b)) };
    let digits = |t: &[u16]| t.iter().take_while(|c| (48..58).contains(*c)).count();
    while let ([x, ..], [y, ..]) = (a, b) {
        let (n, m) = (digits(a), digits(b));
        let order = if n > 0 && m > 0 {
            let plain = |t: &[u16]| t.iter().skip_while(|&&c| c == 48).copied().collect::<Vec<_>>();
            let (p, q) = (plain(&a[..n]), plain(&b[..m]));
            (a, b) = (&a[n..], &b[m..]);
            p.len().cmp(&q.len()).then(p.cmp(&q))
        } else {
            (a, b) = (&a[1..], &b[1..]);
            x.lower().cmp(&y.lower())
        };
        if order.is_ne() {
            return order as i32;
        }
    }
    a.len().cmp(&b.len()) as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCpyW(out: *mut u16, t: *const u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { put(out, u16::text(t)) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCpyNW(out: *mut u16, t: *const u16, cap: i32) -> *mut u16 {
    // SAFETY: idem.
    unsafe { locale::lstrcpynW(out, t, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrCatW(out: *mut u16, t: *const u16) -> *mut u16 {
    // SAFETY: idem.
    unsafe { put(out.add(u16::text(out).len()), u16::text(t)) };
    out
}
/// Copia com o zero final e devolve `out`.
unsafe fn sized(text: &[u16], out: *mut u16, cap: u32) -> *mut u16 {
    if out.is_null() || cap == 0 {
        return null_mut();
    }
    // SAFETY: contrato das funções que chamam esta: `cap` caracteres.
    unsafe { put(out, &text[..text.len().min(cap as usize - 1)]) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrFormatByteSizeW(n: i64, out: *mut u16, cap: u32) -> *mut u16 {
    // SAFETY: idem.
    unsafe { sized(&size_text(n.max(0) as u64, false), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrFormatByteSizeEx(n: u64, _: u32, out: *mut u16, cap: u32) -> u32 {
    // SAFETY: idem.
    unsafe { sized(&size_text(n, false), out, cap) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrFormatKBSizeW(n: i64, out: *mut u16, cap: u32) -> *mut u16 {
    // SAFETY: idem.
    unsafe { sized(&size_text(n.max(0) as u64, true), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrFormatByteSize64A(n: i64, out: *mut u8, cap: u32) -> *mut u8 {
    let text = file::narrow(&size_text(n.max(0) as u64, false));
    if cap > 0 {
        // SAFETY: idem.
        unsafe { put(out, &text[..text.len().min(cap as usize - 1)]) };
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StrFormatByteSizeA(n: u32, out: *mut u8, cap: u32) -> *mut u8 {
    // SAFETY: idem.
    unsafe { StrFormatByteSize64A(n.into(), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PathCchCombine(out: *mut u16, cap: usize, a: *const u16, b: *const u16) -> u32 {
    // SAFETY: idem.
    unsafe { fitted(&join(u16::text(a), u16::text(b)), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PathCchAppend(p: *mut u16, cap: usize, more: *const u16) -> u32 {
    // SAFETY: idem.
    unsafe { PathCchCombine(p, cap, p, more) }
}
unsafe fn fitted(text: &[u16], out: *mut u16, cap: usize) -> u32 {
    if text.len() >= cap {
        return 0x8007_007a;
    }
    // SAFETY: coube.
    unsafe { put(out, text) };
    0
}

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
// Nada é preenchido sozinho, não há associações de arquivos.
const NOT_IMPLEMENTED: u32 = 0x8000_4001;
constant! {
    SHAutoComplete(usize, u32) -> u32 = 0;
    AssocQueryStringW(u32, u32, usize, usize, usize, usize) -> u32 = 0x8007_0483;
    AssocQueryStringA(u32, u32, usize, usize, usize, usize) -> u32 = 0x8007_0483;
    SHCreateStreamOnFileW(usize, u32, usize) -> u32 = NOT_IMPLEMENTED;
    SHCreateStreamOnFileEx(usize, u32, u32, i32, usize, usize) -> u32 = NOT_IMPLEMENTED;
    SHCreateMemStream(usize, u32) -> usize = 0;
    IsOS(u32) -> i32 = FALSE;
}

// Os atalhos para o registro têm equivalentes na `advapi32`, carregada só se alguém os usar.
macro_rules! registry {
    ($($name:ident = $target:literal ($($arg:ident: $ty:ty),*);)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg: $ty),*) -> u32 {
            // SAFETY: os nomes terminam em zero, e a função achada tem a assinatura descrita.
            unsafe {
                let f = module::GetProcAddress(module::LoadLibraryA(c"advapi32.dll".as_ptr().cast()), $target.as_ptr().cast());
                let f: unsafe extern "system" fn($($ty),*) -> u32 = core::mem::transmute(f);
                f($($arg),*)
            }
        }
    )*};
}
registry! {
    SHCopyKeyW = c"RegCopyTreeW" (from: usize, sub: usize, to: usize, _reserved: u32);
    SHCopyKeyA = c"RegCopyTreeA" (from: usize, sub: usize, to: usize, _reserved: u32);
    SHSetValueW = c"RegSetKeyValueW" (key: usize, sub: usize, name: usize, kind: u32, data: usize, len: u32);
    SHSetValueA = c"RegSetKeyValueA" (key: usize, sub: usize, name: usize, kind: u32, data: usize, len: u32);
    SHDeleteKeyW = c"RegDeleteTreeW" (key: usize, sub: usize);
    SHDeleteKeyA = c"RegDeleteTreeA" (key: usize, sub: usize);
    SHDeleteValueW = c"RegDeleteKeyValueW" (key: usize, sub: usize, name: usize);
    SHDeleteValueA = c"RegDeleteKeyValueA" (key: usize, sub: usize, name: usize);
    SHRegGetValueW = c"RegGetValueW"
        (key: usize, sub: usize, name: usize, flags: u32, kind: usize, out: usize, cap: usize);
    SHRegGetValueA = c"RegGetValueA"
        (key: usize, sub: usize, name: usize, flags: u32, kind: usize, out: usize, cap: usize);
}
/// Qualquer tipo serve; os textos saem com as variáveis trocadas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SHGetValueW(
    k: usize,
    sub: usize,
    name: usize,
    kind: usize,
    out: usize,
    cap: usize,
) -> u32 {
    // SAFETY: contrato da função.
    unsafe { SHRegGetValueW(k, sub, name, 0xffff, kind, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SHGetValueA(
    k: usize,
    sub: usize,
    name: usize,
    kind: usize,
    out: usize,
    cap: usize,
) -> u32 {
    // SAFETY: idem.
    unsafe { SHRegGetValueA(k, sub, name, 0xffff, kind, out, cap) }
}
