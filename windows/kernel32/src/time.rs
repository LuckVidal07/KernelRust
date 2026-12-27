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
pub extern "system" fn SleepEx(ms: u32, _alertable: i32) -> u32 {
    Sleep(ms);
    0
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
