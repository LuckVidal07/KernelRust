//! Datas e horas. O sistema não tem fuso horário: a hora local é a universal.

use crate::*;
use alloc::string::String;
use alloc::vec::Vec;
use apoio::{cstr, date, wstr};
use core::fmt::Write;

/// `struct tm`: segundo, minuto, hora, dia, mês desde 0, ano desde 1900, dia da semana
/// (domingo é 0), dia do ano desde 0 e horário de verão.
type Tm = [i32; 9];
const DAY: i64 = 86_400;
/// Último instante que o Windows aceita: 31/12/3000.
const LAST: i64 = 32_536_850_399;

fn split(t: i64) -> Tm {
    let (days, clock) = (t.div_euclid(DAY), t.rem_euclid(DAY) as i32);
    let (y, m, d) = date::from_days(days);
    let in_year = days - date::days(y, 1, 1);
    let weekday = (days + 4).rem_euclid(7); // 1/1/1970 foi quinta-feira
    [
        clock % 60,
        clock / 60 % 60,
        clock / 3600,
        d as i32,
        m as i32 - 1,
        y as i32 - 1900,
        weekday as i32,
        in_year as i32,
        0,
    ]
}
fn join(t: &Tm) -> i64 {
    let [s, min, h, d, m, y, ..] = t.map(i64::from);
    let (y, m) = (y + 1900 + m.div_euclid(12), m.rem_euclid(12));
    (date::days(y, m + 1, 1) + d - 1) * DAY + h * 3600 + min * 60 + s
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _gmtime64_s(out: *mut Tm, t: *const i64) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if out.is_null() || t.is_null() {
            return EINVAL;
        }
        // Até doze horas antes de 1970, para fusos a leste.
        if !(-43_200..=LAST).contains(&t.read()) {
            out.write([-1; 9]);
            set_errno(EINVAL);
            return EINVAL;
        }
        out.write(split(t.read()));
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _gmtime32_s(out: *mut Tm, t: *const i32) -> i32 {
    // SAFETY: idem.
    unsafe { _gmtime64_s(out, &t.read().into()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _gmtime64(t: *const i64) -> *mut Tm {
    let out = thread_field(teb_at::TIME);
    // SAFETY: campo do TEB desta thread; contrato da função.
    if unsafe { _gmtime64_s(out, t) } == 0 { out } else { null_mut() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _mkgmtime64(t: *mut Tm) -> i64 {
    // SAFETY: contrato da função.
    unsafe {
        let v = join(&*t);
        if !(-43_200..=LAST).contains(&v) {
            set_errno(EINVAL);
            return -1;
        }
        // Os campos voltam aos seus limites.
        t.write(split(v));
        v
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _difftime64(a: i64, b: i64) -> f64 {
    (a - b) as f64
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _time32(out: *mut i32) -> i32 {
    // SAFETY: idem.
    unsafe {
        let t = i32::try_from(_time64(null_mut())).unwrap_or(-1);
        if !out.is_null() {
            out.write(t);
        }
        t
    }
}
fn clock_100ns() -> i64 {
    let mut t = 0;
    // SAFETY: variável local.
    unsafe { k32::GetSystemTimeAsFileTime(&mut t) };
    t as i64 - 116_444_736_000_000_000
}
/// `struct _timespec64`; só existe a base TIME_UTC (1).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _timespec64_get(out: *mut [i64; 2], base: i32) -> i32 {
    if base != 1 {
        return 0;
    }
    let t = clock_100ns();
    // SAFETY: idem; os nanossegundos ocupam 32 bits, seguidos de preenchimento.
    unsafe { out.write([t / 10_000_000, t % 10_000_000 * 100]) };
    base
}
/// `struct __timeb64`: segundos, milésimos, fuso e horário de verão.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ftime64_s(out: *mut u8) -> i32 {
    let t = clock_100ns();
    // SAFETY: idem.
    unsafe {
        out.cast::<i64>().write(t / 10_000_000);
        out.add(8).cast::<u16>().write((t / 10_000 % 1000) as u16);
        out.add(10).cast::<[u16; 2]>().write([0; 2]);
    }
    0
}

static mut TIMEZONE: i32 = 0;
static mut DAYLIGHT: i32 = 0;
static NAMES: Global<[*const u8; 2]> = Global::new([core::ptr::null(); 2]);
#[unsafe(no_mangle)]
pub extern "C" fn __timezone() -> *mut i32 {
    &raw mut TIMEZONE
}
#[unsafe(no_mangle)]
pub extern "C" fn __daylight() -> *mut i32 {
    &raw mut DAYLIGHT
}
#[unsafe(no_mangle)]
pub extern "C" fn __dstbias() -> *mut i32 {
    &raw mut DAYLIGHT
}
#[unsafe(no_mangle)]
pub extern "C" fn __tzname() -> *mut *const u8 {
    // SAFETY: todas as threads escrevem os mesmos valores.
    unsafe { NAMES.ptr().write([c"UTC".as_ptr().cast(); 2]) };
    NAMES.ptr().cast()
}
#[unsafe(no_mangle)]
pub extern "C" fn _tzset() {}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _get_timezone(out: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(0) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _get_tzname(done: *mut usize, out: *mut u8, cap: usize, _which: i32) -> i32 {
    // SAFETY: idem.
    unsafe {
        done.write(4);
        if !out.is_null() && cap >= 4 {
            out.copy_from_nonoverlapping(b"UTC\0".as_ptr(), 4);
        }
    }
    0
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
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Semana ISO 8601 e o ano a que ela pertence.
fn iso_week(t: &Tm) -> (i64, i32) {
    let year = i64::from(t[5]) + 1900;
    let day = date::days(year, 1, 1) + i64::from(t[7]);
    // A semana pertence ao ano da sua quinta-feira.
    let thursday = day + 3 - (day + 3).rem_euclid(7);
    let (y, ..) = date::from_days(thursday);
    (y, ((thursday - date::days(y, 1, 1)) / 7 + 1) as i32)
}

/// Localidade "C". `None` se um campo estiver fora dos limites ou o formato for inválido.
fn format(model: &str, t: &Tm) -> Option<String> {
    let mut s = String::new();
    let [sec, min, hour, mday, mon, year, wday, yday, _] = *t;
    let year = i64::from(year) + 1900;
    let limits = [(sec, 60), (min, 59), (hour, 23), (mday, 31), (mon, 11), (wday, 6), (yday, 365)];
    if limits.iter().any(|&(v, max)| v < 0 || v > max) {
        return None;
    }
    let twelve = (hour + 11) % 12 + 1;
    let mut chars = model.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            s.push(c);
            continue;
        }
        let mut c = chars.next()?;
        let mut short = false;
        while matches!(c, '#' | 'E' | 'O') {
            short |= c == '#';
            c = chars.next()?;
        }
        let mut two = |v: i32| if short { write!(s, "{v}") } else { write!(s, "{v:02}") };
        let _ = match c {
            'd' => two(mday),
            'H' => two(hour),
            'I' => two(twelve),
            'm' => two(mon + 1),
            'M' => two(min),
            'S' => two(sec),
            'U' => two((yday + 7 - wday) / 7),
            'W' => two((yday + 7 - (wday + 6) % 7) / 7),
            'V' => two(iso_week(t).1),
            'y' => two((year % 100) as i32),
            'g' => two((iso_week(t).0 % 100) as i32),
            'C' => two((year / 100) as i32),
            'j' if !short => write!(s, "{:03}", yday + 1),
            'j' => write!(s, "{}", yday + 1),
            'e' => write!(s, "{mday:2}"),
            'Y' => write!(s, "{year}"),
            'G' => write!(s, "{}", iso_week(t).0),
            'u' => write!(s, "{}", if wday == 0 { 7 } else { wday }),
            'w' => write!(s, "{wday}"),
            'a' => write!(s, "{}", &DAYS[wday as usize][..3]),
            'A' => write!(s, "{}", DAYS[wday as usize]),
            'b' | 'h' => write!(s, "{}", &MONTHS[mon as usize][..3]),
            'B' => write!(s, "{}", MONTHS[mon as usize]),
            'p' => write!(s, "{}", if hour < 12 { "AM" } else { "PM" }),
            'c' => write!(s, "{}", format("%a %b %e %H:%M:%S %Y", t)?),
            'x' | 'D' => write!(s, "{}", format("%m/%d/%y", t)?),
            'X' | 'T' => write!(s, "{}", format("%H:%M:%S", t)?),
            'R' => write!(s, "{}", format("%H:%M", t)?),
            'r' => write!(s, "{}", format("%I:%M:%S %p", t)?),
            'F' => write!(s, "{}", format("%Y-%m-%d", t)?),
            'z' => write!(s, "+0000"),
            'Z' => write!(s, "UTC"),
            'n' => write!(s, "\n"),
            't' => write!(s, "\t"),
            '%' => write!(s, "%"),
            _ => return None,
        };
    }
    Some(s)
}
/// Copia com terminador; zero se não couber.
unsafe fn deliver<T: Copy + Default>(text: &[T], out: *mut T, cap: usize) -> usize {
    if text.len() >= cap {
        set_errno(ERANGE);
        return 0;
    }
    // SAFETY: cabe, com o terminador.
    unsafe {
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
        out.add(text.len()).write(T::default());
    }
    text.len()
}
const ERANGE: i32 = 34;
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strftime(out: *mut u8, cap: usize, model: *const u8, t: *const Tm) -> usize {
    // SAFETY: contrato da função.
    unsafe {
        let model = String::from_utf8_lossy(cstr(model));
        match format(&model, &*t) {
            Some(s) => deliver(s.as_bytes(), out, cap),
            None => {
                set_errno(EINVAL);
                0
            }
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wcsftime(out: *mut u16, cap: usize, model: *const u16, t: *const Tm) -> usize {
    // SAFETY: idem.
    unsafe {
        let model = String::from_utf16_lossy(wstr(model));
        match format(&model, &*t) {
            Some(s) => deliver(&s.encode_utf16().collect::<Vec<_>>(), out, cap),
            None => {
                set_errno(EINVAL);
                0
            }
        }
    }
}
/// 26 bytes, com a quebra de linha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn asctime_s(out: *mut u8, cap: usize, t: *const Tm) -> i32 {
    // SAFETY: idem.
    unsafe {
        match format("%a %b %d %H:%M:%S %Y\n", &*t) {
            Some(s) if deliver(s.as_bytes(), out, cap) > 0 => 0,
            _ => EINVAL,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn asctime(t: *const Tm) -> *mut u8 {
    let out = thread_field::<u8>(teb_at::TIME_TEXT);
    // SAFETY: campo de 32 bytes do TEB.
    if unsafe { asctime_s(out, 32, t) } == 0 { out } else { null_mut() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ctime64(t: *const i64) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let m = _gmtime64(t);
        if m.is_null() { null_mut() } else { asctime(m) }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _ctime64_s(out: *mut u8, cap: usize, t: *const i64) -> i32 {
    let mut m = [0; 9];
    // SAFETY: idem.
    unsafe { if _gmtime64_s(&mut m, t) == 0 { asctime_s(out, cap, &m) } else { EINVAL } }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _strdate(out: *mut u8) -> *mut u8 {
    // SAFETY: idem; 9 bytes.
    unsafe { strftime(out, 9, c"%m/%d/%y".as_ptr().cast(), &split(_time64(null_mut()))) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _strtime(out: *mut u8) -> *mut u8 {
    // SAFETY: idem.
    unsafe { strftime(out, 9, c"%H:%M:%S".as_ptr().cast(), &split(_time64(null_mut()))) };
    out
}

// ---- nomes para a biblioteca de C++ ----

/// `:Sun:Sunday:Mon:Monday...`, em memória que quem chama libera.
fn names(list: &[&str]) -> String {
    let mut out = String::new();
    for name in list {
        for part in [&name[..3], name] {
            out.push(':');
            out.push_str(part);
        }
    }
    out
}
macro_rules! name_lists {
    ($($name:ident, $wide:ident = $list:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> *mut u8 {
            let text = names(&$list);
            let out = calloc(text.len() + 1, 1);
            if !out.is_null() {
                // SAFETY: bloco novo, com lugar para o terminador.
                unsafe { out.copy_from_nonoverlapping(text.as_ptr(), text.len()) };
            }
            out
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $wide() -> *mut u16 {
            let text = names(&$list);
            let out = calloc(text.len() + 1, 2).cast::<u16>();
            if !out.is_null() {
                // SAFETY: idem; os nomes são ASCII.
                text.bytes().enumerate().for_each(|(i, b)| unsafe { out.add(i).write(b.into()) });
            }
            out
        }
    )*};
}
name_lists! {
    _Getdays, _W_Getdays = DAYS;
    _Getmonths, _W_Getmonths = MONTHS;
}
/// Bloco opaco com os nomes da localidade; só `_Strftime` o recebe, e não precisa dele.
#[unsafe(no_mangle)]
pub extern "C" fn _Gettnames() -> *mut u8 {
    calloc(1, 1024)
}
#[unsafe(no_mangle)]
pub extern "C" fn _W_Gettnames() -> *mut u8 {
    _Gettnames()
}
