use crate::*;

#[unsafe(no_mangle)]
pub extern "system" fn Sleep(ms: u32) {
    if ms == 0 {
        // SAFETY: sem argumentos.
        unsafe { nt::NtYieldExecution() };
        return;
    }
    // Negativo = duração, em unidades de 100 ns. INFINITE vira um prazo inalcançável.
    let units = if ms == u32::MAX { i64::MIN } else { -(i64::from(ms) * 10_000) };
    // SAFETY: variável local.
    unsafe { nt::NtDelayExecution(0, &units) };
}
#[unsafe(no_mangle)]
pub extern "system" fn SleepEx(ms: u32, alertable: i32) -> u32 {
    if alertable == 0 {
        Sleep(ms);
        return 0;
    }
    let units = if ms == u32::MAX { i64::MIN } else { -(i64::from(ms) * 10_000) };
    // SAFETY: variável local.
    sync::alerted(unsafe { nt::NtDelayExecution(1, &units) })
}
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThread() -> i32 {
    // SAFETY: sem argumentos.
    unsafe { nt::NtYieldExecution() };
    TRUE
}

fn counter() -> u64 {
    let mut v = 0;
    // SAFETY: variável local.
    unsafe { nt::NtQueryPerformanceCounter(&mut v, core::ptr::null_mut()) };
    v
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryPerformanceCounter(out: *mut u64) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(counter()) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryPerformanceFrequency(out: *mut u64) -> i32 {
    let mut now = 0;
    // SAFETY: idem.
    check(unsafe { nt::NtQueryPerformanceCounter(&mut now, out) })
}
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount64() -> u64 {
    counter() / 10_000
}
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount() -> u32 {
    GetTickCount64() as u32
}
/// FILETIME são duas metades de 32 bits, sem garantia de alinhamento a 8.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemTimeAsFileTime(out: *mut u64) {
    let mut t = 0;
    // SAFETY: contrato da função.
    unsafe {
        nt::NtQuerySystemTime(&mut t);
        out.write_unaligned(t);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemTimePreciseAsFileTime(out: *mut u64) {
    // SAFETY: idem.
    unsafe { GetSystemTimeAsFileTime(out) }
}

// ---- datas ----

/// Entre 1601 (FILETIME) e 1970, em segundos.
const EPOCH: i64 = 11_644_473_600;
const UNITS: i64 = 10_000_000;
const DAY: i64 = 86_400;

/// SYSTEMTIME: ano, mês, dia da semana (domingo é 0), dia, hora, minuto, segundo e
/// milésimos. Não há fuso horário: a hora local é a universal.
type Moment = [u16; 8];

pub fn split(t: u64) -> Moment {
    let seconds = (t / UNITS as u64) as i64;
    let (day, clock) = (seconds.div_euclid(DAY), seconds.rem_euclid(DAY));
    let (y, m, d) = apoio::date::from_days(day - EPOCH / DAY);
    // 1/1/1601 foi uma segunda-feira.
    let weekday = (day + 1).rem_euclid(7);
    let ms = t % UNITS as u64 / 10_000;
    [
        y as u16,
        m as u16,
        weekday as u16,
        d as u16,
        (clock / 3600) as u16,
        (clock / 60 % 60) as u16,
        (clock % 60) as u16,
        ms as u16,
    ]
}
pub fn now() -> Moment {
    let mut t = 0;
    // SAFETY: variável local.
    unsafe { GetSystemTimeAsFileTime(&mut t) };
    split(t)
}
fn join(m: &Moment) -> Option<u64> {
    let [y, month, _, d, h, min, s, ms] = m.map(i64::from);
    let days = apoio::date::days(y, month, d);
    let valid = (1601..=30827).contains(&y)
        && (1..=12).contains(&month)
        && d >= 1
        && apoio::date::from_days(days) == (y, month, d)
        && h < 24
        && min < 60
        && s < 60
        && ms < 1000;
    let seconds = days * DAY + EPOCH + h * 3600 + min * 60 + s;
    valid.then(|| (seconds * UNITS + ms * 10_000) as u64)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetSystemTime(out: *mut Moment) {
    // SAFETY: contrato da função.
    unsafe { out.write(now()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocalTime(out: *mut Moment) {
    // SAFETY: idem.
    unsafe { out.write(now()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FileTimeToSystemTime(t: *const u64, out: *mut Moment) -> i32 {
    // SAFETY: idem.
    unsafe {
        let t = t.read_unaligned();
        if t >> 63 != 0 {
            return fail(error::INVALID_PARAMETER);
        }
        out.write(split(t));
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemTimeToFileTime(m: *const Moment, out: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe {
        match join(&*m) {
            Some(t) => out.write_unaligned(t),
            None => return fail(error::INVALID_PARAMETER),
        }
    }
    TRUE
}
/// Data e hora em 32 bits, com dois segundos de precisão, como nos arquivos `.zip`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FileTimeToDosDateTime(t: *const u64, date: *mut u16, time: *mut u16) -> i32 {
    // SAFETY: idem.
    unsafe {
        let m = split(t.read_unaligned() & (u64::MAX >> 1));
        if !(1980..=2107).contains(&m[0]) {
            return fail(error::INVALID_PARAMETER);
        }
        date.write_unaligned((m[0] - 1980) << 9 | m[1] << 5 | m[3]);
        time.write_unaligned(m[4] << 11 | m[5] << 5 | m[6] / 2);
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DosDateTimeToFileTime(date: u16, time: u16, out: *mut u64) -> i32 {
    let m = [1980 + (date >> 9), date >> 5 & 15, 0, date & 31, time >> 11, time >> 5 & 63, (time & 31) * 2, 0];
    // SAFETY: idem.
    unsafe { SystemTimeToFileTime(&m, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FileTimeToLocalFileTime(t: *const u64, out: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe { out.write_unaligned(t.read_unaligned()) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LocalFileTimeToFileTime(t: *const u64, out: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe { FileTimeToLocalFileTime(t, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CompareFileTime(a: *const u64, b: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { a.read_unaligned().cmp(&b.read_unaligned()) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemTimeToTzSpecificLocalTime(_: usize, m: *const Moment, out: *mut Moment) -> i32 {
    // SAFETY: idem.
    unsafe { out.write(m.read()) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemTimeToTzSpecificLocalTimeEx(_: usize, m: *const Moment, out: *mut Moment) -> i32 {
    // SAFETY: idem.
    unsafe { SystemTimeToTzSpecificLocalTime(0, m, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TzSpecificLocalTimeToSystemTime(_: usize, m: *const Moment, out: *mut Moment) -> i32 {
    // SAFETY: idem.
    unsafe { SystemTimeToTzSpecificLocalTime(0, m, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TzSpecificLocalTimeToSystemTimeEx(_: usize, m: *const Moment, out: *mut Moment) -> i32 {
    // SAFETY: idem.
    unsafe { SystemTimeToTzSpecificLocalTime(0, m, out) }
}
/// TIME_ZONE_INFORMATION (172 bytes): diferença zero e nomes "UTC".
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeZoneInformation(out: *mut u8) -> u32 {
    // SAFETY: idem.
    unsafe {
        out.write_bytes(0, 172);
        for at in [4, 88] {
            for (i, c) in "UTC".encode_utf16().enumerate() {
                out.add(at).cast::<u16>().add(i).write(c);
            }
        }
    }
    0
}
/// O mesmo, seguido do nome no registro e de uma opção: 432 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDynamicTimeZoneInformation(out: *mut u8) -> u32 {
    // SAFETY: idem.
    unsafe {
        out.add(172).write_bytes(0, 432 - 172);
        for (i, c) in "UTC".encode_utf16().enumerate() {
            out.add(172).cast::<u16>().add(i).write(c);
        }
        GetTimeZoneInformation(out)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeZoneInformationForYear(_: u16, _: usize, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { GetTimeZoneInformation(out) };
    TRUE
}

/// O kernel ainda não mede o tempo de cada processo: o tempo desde o primeiro uso conta
/// como tempo do programa. Criação e fim ficam em zero.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcessTimes(
    _: u64,
    created: *mut u64,
    ended: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    static START: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = counter();
    let relaxed = core::sync::atomic::Ordering::Relaxed;
    let start = START.compare_exchange(0, now, relaxed, relaxed).map_or_else(|v| v, |_| now);
    // SAFETY: idem.
    unsafe {
        for (p, v) in [(created, 0), (ended, 0), (kernel, 0), (user, now - start)] {
            p.write_unaligned(v);
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetThreadTimes(
    _: u64,
    created: *mut u64,
    ended: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    // SAFETY: idem.
    unsafe { GetProcessTimes(CURRENT_PROCESS, created, ended, kernel, user) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryUnbiasedInterruptTime(out: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe { out.write(counter()) };
    TRUE
}
