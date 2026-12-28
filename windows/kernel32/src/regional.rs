//! Idioma, datas e números. O formato padrão é o do Brasil; quem pede pode ter o dos Estados
//! Unidos ou o invariante. Os outros idiomas recebem o invariante.

use crate::locale::as_char;
use crate::*;
use alloc::string::String;
use alloc::vec::Vec;
use apoio::wstr;

/// O idioma dos menus e das mensagens, no sistema e nos programas que trazem vários: pt-BR.
pub const PORTUGUESE: u16 = 0x416;
const ENGLISH: u32 = 0x409;
const INVARIANT: u32 = 0x7f;
const INVALID_FLAGS: u32 = 1004;

#[derive(Clone, Copy, PartialEq)]
enum Region {
    Invariant,
    English,
    Portuguese,
}
use Region::*;

impl Region {
    fn from_id(id: u32) -> Self {
        match id & 0x3ff {
            // Zero vale para os números especiais de padrão do usuário e do sistema.
            0 | 0x16 => Portuguese,
            9 => English,
            _ => Invariant,
        }
    }
    /// Nulo é o padrão do usuário; vazio, o invariante.
    unsafe fn from_name(name: *const u16) -> Self {
        if name.is_null() {
            return Portuguese;
        }
        // SAFETY: contrato das funções que chamam esta.
        let name = String::from_utf16_lossy(unsafe { wstr(name) }).to_lowercase();
        match name.split(['-', '_']).next() {
            Some("pt") => Portuguese,
            Some("en") => English,
            _ if name == "!x-sys-default-locale" => Portuguese,
            _ => Invariant,
        }
    }
    fn id(self) -> u32 {
        match self {
            Invariant => INVARIANT,
            English => ENGLISH,
            Portuguese => PORTUGUESE.into(),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Invariant => "",
            English => "en-US",
            Portuguese => "pt-BR",
        }
    }
    fn months(self) -> &'static [&'static str; 12] {
        if self == Portuguese { &MESES } else { &MONTHS }
    }
    fn days(self) -> &'static [&'static str; 7] {
        if self == Portuguese { &DIAS } else { &DAYS }
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MESES: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DIAS: [&str; 7] =
    ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];

/// As três primeiras letras.
fn short(name: &'static str) -> &'static str {
    name.char_indices().nth(3).map_or(name, |(i, _)| &name[..i])
}

/// Texto de um item da localidade (LCTYPE).
fn info(region: Region, kind: u32) -> Option<&'static str> {
    // Invariante, Estados Unidos e Brasil.
    let pick = |invariant, english, portuguese| match region {
        Invariant => invariant,
        English => english,
        Portuguese => portuguese,
    };
    Some(match kind & 0xffff {
        0x01 => pick("007f", "0409", "0416"),
        0x02 | 0x72 => pick("Invariant Language (Invariant Country)", "English (United States)", "Português (Brasil)"),
        0x03 => pick("IVL", "ENU", "PTB"),
        0x04 | 0x6f => pick("Invariant Language", "English", "Português"),
        0x05 | 0x0a => pick("1", "1", "55"),
        0x06 | 0x08 => pick("Invariant Country", "United States", "Brasil"),
        0x07 => pick("IVC", "USA", "BRA"),
        0x09 => pick("007f", "0409", "0416"),
        // Páginas de código: tudo é UTF-8.
        0x0b | 0x1004 => "65001",
        0x0c => pick(",", ",", ";"),
        0x0d => pick("0", "1", "0"),
        0x0e | 0x16 => pick(".", ".", ","),
        0x0f | 0x17 => pick(",", ",", "."),
        0x10 | 0x18 => "3;0",
        0x11 | 0x19 | 0x1a => "2",
        0x12 | 0x24 | 0x26 | 0x27 => "1",
        0x13 => "0123456789",
        0x14 => pick("\u{a4}", "$", "R$"),
        0x15 => pick("XDR", "USD", "BRL"),
        // Símbolo colado antes do valor, ou antes e com um espaço.
        0x1b => pick("0", "0", "2"),
        0x1c => pick("0", "0", "9"),
        0x1d => "/",
        0x1e => ":",
        0x1f => pick("MM/dd/yyyy", "M/d/yyyy", "dd/MM/yyyy"),
        0x20 => pick("dddd, dd MMMM yyyy", "dddd, MMMM d, yyyy", "dddd, d' de 'MMMM' de 'yyyy"),
        // Ordem: mês, dia e ano, ou dia, mês e ano.
        0x21 | 0x22 => pick("0", "0", "1"),
        0x23 => pick("1", "0", "1"),
        0x25 => pick("1", "0", "1"),
        0x28 => pick("AM", "AM", ""),
        0x29 => pick("PM", "PM", ""),
        0x50 => "",
        0x51 => "-",
        0x52 => pick("3", "3", "1"),
        0x53 => pick("0", "0", "2"),
        0x59 => pick("iv", "en", "pt"),
        0x5a => pick("IV", "US", "BR"),
        0x5b => pick("244", "244", "32"),
        0x5c => region.name(),
        0x1001 => pick("Invariant Language", "English", "Portuguese"),
        0x1002 => pick("Invariant Country", "United States", "Brazil"),
        0x1003 => pick("HH:mm:ss", "h:mm:ss tt", "HH:mm:ss"),
        0x1005 | 0x100b => "1",
        0x1006 => pick("yyyy MMMM", "MMMM yyyy", "MMMM' de 'yyyy"),
        0x1007 => pick("International Monetary Fund", "US Dollar", "Brazilian Real"),
        0x1008 => pick("International Monetary Fund", "US Dollar", "Real brasileiro"),
        0x1009 => "1",
        0x100a => pick("9", "1", "9"),
        // Primeiro dia da semana: 0 é segunda-feira e 6, domingo.
        0x100c => "6",
        0x100d => "0",
        0x1010 => "1",
        0x78 => pick("MMMM dd", "MMMM d", "d' de 'MMMM"),
        0x79 => pick("HH:mm", "h:mm tt", "HH:mm"),
        k @ 0x2a..=0x30 => region.days()[k as usize - 0x2a],
        k @ 0x31..=0x37 => short(region.days()[k as usize - 0x31]),
        k @ 0x38..=0x43 => region.months()[k as usize - 0x38],
        k @ 0x44..=0x4f => short(region.months()[k as usize - 0x44]),
        // Dias no menor tamanho.
        k @ 0x60..=0x66 => short(region.days()[k as usize - 0x60]),
        _ => return None,
    })
}

unsafe fn give_info(region: Region, kind: u32, out: *mut u16, cap: i32) -> i32 {
    const AS_NUMBER: u32 = 0x2000_0000;
    let Some(t) = info(region, kind) else { return fail(INVALID_FLAGS) };
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        if kind & AS_NUMBER != 0 {
            // Os números de idioma são os únicos em hexadecimal.
            let base = if matches!(kind & 0xffff, 1 | 9) { 16 } else { 10 };
            let v = u32::from_str_radix(t, base).unwrap_or(0);
            return text::output([v as u16, (v >> 16) as u16].into_iter(), out, cap);
        }
        text::output(t.encode_utf16().chain([0]), out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoW(locale: u32, kind: u32, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { give_info(Region::from_id(locale), kind, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoEx(locale: *const u16, kind: u32, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { give_info(Region::from_name(locale), kind, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoA(locale: u32, kind: u32, out: *mut u8, cap: i32) -> i32 {
    match info(Region::from_id(locale), kind) {
        // SAFETY: idem.
        Some(t) => unsafe { text::output(t.bytes().chain([0]), out, cap) },
        None => fail(INVALID_FLAGS),
    }
}

// ---- números e nomes dos idiomas ----

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
constant! {
    GetUserDefaultLCID() -> u32 = PORTUGUESE.into();
    GetSystemDefaultLCID() -> u32 = PORTUGUESE.into();
    GetThreadLocale() -> u32 = PORTUGUESE.into();
    GetUserDefaultLangID() -> u16 = PORTUGUESE;
    GetSystemDefaultLangID() -> u16 = PORTUGUESE;
    GetUserDefaultUILanguage() -> u16 = PORTUGUESE;
    GetSystemDefaultUILanguage() -> u16 = PORTUGUESE;
    GetThreadUILanguage() -> u16 = PORTUGUESE;
    // O número do Brasil.
    GetUserGeoID(u32) -> i32 = 32;
    IsValidLocale(u32, u32) -> i32 = TRUE;
    IsValidLocaleName(*const u16) -> i32 = TRUE;
    AreFileApisANSI() -> i32 = TRUE;
}
#[unsafe(no_mangle)]
pub extern "system" fn ConvertDefaultLocale(id: u32) -> u32 {
    if matches!(id, 0 | 0x400 | 0x800) { PORTUGUESE.into() } else { id }
}
unsafe fn give_name(region: Region, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe { text::output(region.name().encode_utf16().chain([0]), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetUserDefaultLocaleName(out: *mut u16, cap: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { give_name(Portuguese, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemDefaultLocaleName(out: *mut u16, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { give_name(Portuguese, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LCIDToLocaleName(id: u32, out: *mut u16, cap: i32, _flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { give_name(Region::from_id(id), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocaleNameToLCID(name: *const u16, _flags: u32) -> u32 {
    // SAFETY: idem.
    unsafe { Region::from_name(name) }.id()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ResolveLocaleName(name: *const u16, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { give_name(Region::from_name(name), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumSystemLocalesW(f: unsafe extern "system" fn(*const u16) -> i32, _: u32) -> i32 {
    for region in [Portuguese, English] {
        let id: Vec<u16> = alloc::format!("{:08X}\0", region.id()).encode_utf16().collect();
        // SAFETY: função do programa, que recebe o número da localidade em hexadecimal.
        if unsafe { f(id.as_ptr()) } == 0 {
            break;
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumSystemLocalesEx(
    f: unsafe extern "system" fn(*const u16, u32, isize) -> i32,
    _: u32,
    value: isize,
    _: usize,
) -> i32 {
    for region in [Portuguese, English] {
        let name: Vec<u16> = region.name().encode_utf16().chain([0]).collect();
        // SAFETY: função do programa, com o nome da localidade; 2 é LOCALE_WINDOWS.
        if unsafe { f(name.as_ptr(), 2, value) } == 0 {
            break;
        }
    }
    TRUE
}

// ---- datas e horas ----

const NO_SECONDS: u32 = 2;
const NO_MINUTES: u32 = 1;

/// Data ou hora pelo modelo do Windows: repetições de `d`, `M`, `y`, `h`, `H`, `m`, `s`
/// e `t`, com texto entre apóstrofos.
fn moment(region: Region, t: [u16; 8], model: &[u16]) -> String {
    let mut s = String::new();
    let mut i = 0;
    while i < model.len() {
        let c = as_char(model[i]);
        if c == '\'' {
            i += 1;
            // Dois apóstrofos seguidos valem um.
            if model.get(i) == Some(&39) {
                s.push('\'');
                i += 1;
                continue;
            }
            let end = model[i..].iter().position(|&k| k == 39).map_or(model.len(), |e| i + e);
            s.extend(model[i..end].iter().map(|&k| as_char(k)));
            i = end + 1;
            continue;
        }
        let n = model[i..].iter().take_while(|&&k| k == model[i]).count();
        i += n;
        let mut number = |v: u16| s.push_str(&if n == 1 { alloc::format!("{v}") } else { alloc::format!("{v:02}") });
        match c {
            'd' if n > 2 => {
                let day = region.days()[(usize::from(t[2]) + 6) % 7];
                s.push_str(if n == 3 { short(day) } else { day });
            }
            'd' => number(t[3]),
            'M' if n > 2 => {
                let month = region.months()[usize::from(t[1].clamp(1, 12)) - 1];
                s.push_str(if n == 3 { short(month) } else { month });
            }
            'M' => number(t[1]),
            'y' if n > 2 => s.push_str(&alloc::format!("{:04}", t[0])),
            'y' => number(t[0] % 100),
            'H' => number(t[4]),
            'h' => number((t[4] + 11) % 12 + 1),
            'm' => number(t[5]),
            's' => number(t[6]),
            't' => {
                let mark = info(region, if t[4] < 12 { 0x28 } else { 0x29 }).unwrap_or("");
                s.push_str(&mark[..n.min(mark.len())]);
            }
            c => s.extend(core::iter::repeat_n(c, n)),
        }
    }
    s
}
/// `model` nulo é o formato do idioma.
unsafe fn format(
    region: Region,
    system_time: *const [u16; 8],
    model: *const u16,
    default: impl FnOnce() -> String,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let t = if system_time.is_null() { time::now() } else { system_time.read() };
        let model: Vec<u16> = if model.is_null() { default().encode_utf16().collect() } else { wstr(model).to_vec() };
        text::output(moment(region, t, &model).encode_utf16().chain([0]), out, cap)
    }
}
unsafe fn date(region: Region, flags: u32, t: *const [u16; 8], model: *const u16, out: *mut u16, cap: i32) -> i32 {
    // DATE_LONGDATE, DATE_YEARMONTH e DATE_MONTHDAY.
    let kind = match flags {
        f if f & 2 != 0 => 0x20,
        f if f & 8 != 0 => 0x1006,
        f if f & 0x80 != 0 => 0x78,
        _ => 0x1f,
    };
    // SAFETY: idem.
    unsafe { format(region, t, model, || info(region, kind).unwrap().into(), out, cap) }
}
unsafe fn hour(region: Region, flags: u32, t: *const [u16; 8], model: *const u16, out: *mut u16, cap: i32) -> i32 {
    let default = || {
        let mut model = String::from(info(region, 0x1003).unwrap());
        // Sem minutos também é sem segundos. TIME_FORCE24HOURFORMAT e TIME_NOTIMEMARKER.
        if flags & (NO_SECONDS | NO_MINUTES) != 0 {
            model = model.replace(":ss", "");
        }
        if flags & NO_MINUTES != 0 {
            model = model.replace(":mm", "");
        }
        if flags & 8 != 0 {
            model = model.replace("h", "H");
        }
        if flags & 4 != 0 {
            model = model.replace(" tt", "");
        }
        model
    };
    // SAFETY: idem.
    unsafe { format(region, t, model, default, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDateFormatW(
    locale: u32,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { date(Region::from_id(locale), flags, t, model, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeFormatW(
    locale: u32,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { hour(Region::from_id(locale), flags, t, model, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDateFormatEx(
    locale: *const u16,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
    _calendar: *const u16,
) -> i32 {
    // SAFETY: idem.
    unsafe { date(Region::from_name(locale), flags, t, model, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeFormatEx(
    locale: *const u16,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { hour(Region::from_name(locale), flags, t, model, out, cap) }
}

// ---- números ----

/// NUMBERFMTW e, com o símbolo da moeda no fim, CURRENCYFMTW.
#[repr(C)]
pub struct NumberFormat {
    digits: u32,
    leading_zero: u32,
    grouping: u32,
    decimal: *const u16,
    thousand: *const u16,
    negative: u32,
}
#[repr(C)]
pub struct CurrencyFormat {
    number: NumberFormat,
    positive: u32,
    symbol: *const u16,
}
struct Style {
    digits: usize,
    leading_zero: bool,
    group: usize,
    decimal: String,
    thousand: String,
}

/// O número `text` (`-1234.567`) arredondado e separado em grupos, sem o sinal, e se ele é
/// negativo. `None` se não for um número.
fn grouped(text: &str, style: &Style) -> Option<(String, bool)> {
    let (negative, text) = text.strip_prefix('-').map_or((false, text), |t| (true, t));
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() && fraction.is_empty() || !whole.bytes().chain(fraction.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Os algarismos sem a vírgula, com um zero na frente para o vai-um do arredondamento.
    let mut d: Vec<u8> = b"0".iter().copied().chain(whole.bytes()).collect();
    d.extend(fraction.bytes().chain(core::iter::repeat(b'0')).take(style.digits));
    if fraction.as_bytes().get(style.digits).is_some_and(|&c| c >= b'5') {
        for c in d.iter_mut().rev() {
            if *c < b'9' {
                *c += 1;
                break;
            }
            *c = b'0';
        }
    }
    let nonzero = d.iter().any(|&c| c != b'0');
    let (whole, fraction) = d.split_at(d.len() - style.digits);
    let first = whole.iter().position(|&c| c != b'0').unwrap_or(whole.len());
    let whole = &whole[first..];
    let mut out = String::new();
    if whole.is_empty() && (style.leading_zero || style.digits == 0) {
        out.push('0');
    }
    for (i, &c) in whole.iter().enumerate() {
        if i != 0 && style.group != 0 && (whole.len() - i).is_multiple_of(style.group) {
            out.push_str(&style.thousand);
        }
        out.push(c.into());
    }
    if style.digits != 0 {
        out.push_str(&style.decimal);
        out.extend(fraction.iter().map(|&c| char::from(c)));
    }
    Some((out, negative && nonzero))
}
/// Troca `n` pelo número e `$` pelo símbolo.
fn place(model: &str, number: &str, symbol: &str) -> String {
    let mut out = String::new();
    for c in model.chars() {
        match c {
            'n' => out.push_str(number),
            '$' => out.push_str(symbol),
            c => out.push(c),
        }
    }
    out
}
impl Style {
    fn of(region: Region) -> Self {
        let item = |kind| String::from(info(region, kind).unwrap());
        Self { digits: 2, leading_zero: true, group: 3, decimal: item(0x0e), thousand: item(0x0f) }
    }
    /// Os grupos vêm como `3`, ou `32` para 3 e depois 2, que aqui viram só o primeiro.
    unsafe fn custom(f: &NumberFormat) -> Self {
        let mut group = f.grouping as usize;
        while group > 9 {
            group /= 10;
        }
        // SAFETY: contrato das funções que chamam esta: textos terminados em zero.
        let text =
            |p: *const u16| unsafe { if p.is_null() { String::new() } else { String::from_utf16_lossy(wstr(p)) } };
        Self {
            digits: f.digits.min(9) as usize,
            leading_zero: f.leading_zero != 0,
            group,
            decimal: text(f.decimal),
            thousand: text(f.thousand),
        }
    }
}
unsafe fn number(region: Region, value: *const u16, f: *const NumberFormat, out: *mut u16, cap: i32) -> i32 {
    const NEGATIVE: [&str; 5] = ["(n)", "-n", "- n", "n-", "n -"];
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let (style, order) = match f.as_ref() {
            Some(f) => (Style::custom(f), f.negative as usize),
            None => (Style::of(region), 1),
        };
        let Some((n, negative)) = grouped(&String::from_utf16_lossy(wstr(value)), &style) else {
            return fail(error::INVALID_PARAMETER);
        };
        let s = if negative { place(NEGATIVE[order.min(4)], &n, "") } else { n };
        text::output(s.encode_utf16().chain([0]), out, cap)
    }
}
unsafe fn currency(region: Region, value: *const u16, f: *const CurrencyFormat, out: *mut u16, cap: i32) -> i32 {
    const POSITIVE: [&str; 4] = ["$n", "n$", "$ n", "n $"];
    const NEGATIVE: [&str; 16] = [
        "($n)", "-$n", "$-n", "$n-", "(n$)", "-n$", "n-$", "n$-", "-n $", "-$ n", "n $-", "$ n-", "$ -n", "n- $",
        "($ n)", "(n $)",
    ];
    // SAFETY: idem.
    unsafe {
        let (style, positive, order, symbol) = match f.as_ref() {
            Some(f) => {
                let symbol = if f.symbol.is_null() { String::new() } else { String::from_utf16_lossy(wstr(f.symbol)) };
                (Style::custom(&f.number), f.positive as usize, f.number.negative as usize, symbol)
            }
            None => {
                let item = |kind| info(region, kind).unwrap();
                let order = |kind| item(kind).parse().unwrap_or(0);
                (Style::of(region), order(0x1b), order(0x1c), item(0x14).into())
            }
        };
        let Some((n, negative)) = grouped(&String::from_utf16_lossy(wstr(value)), &style) else {
            return fail(error::INVALID_PARAMETER);
        };
        let model = if negative { NEGATIVE[order.min(15)] } else { POSITIVE[positive.min(3)] };
        text::output(place(model, &n, &symbol).encode_utf16().chain([0]), out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNumberFormatW(
    locale: u32,
    _flags: u32,
    value: *const u16,
    f: *const NumberFormat,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { number(Region::from_id(locale), value, f, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNumberFormatEx(
    locale: *const u16,
    _flags: u32,
    value: *const u16,
    f: *const NumberFormat,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { number(Region::from_name(locale), value, f, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrencyFormatW(
    locale: u32,
    _flags: u32,
    value: *const u16,
    f: *const CurrencyFormat,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { currency(Region::from_id(locale), value, f, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrencyFormatEx(
    locale: *const u16,
    _flags: u32,
    value: *const u16,
    f: *const CurrencyFormat,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { currency(Region::from_name(locale), value, f, out, cap) }
}
