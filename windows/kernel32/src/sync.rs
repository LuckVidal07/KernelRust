//! Sincronização e dados por thread. Há uma só thread por processo, então toda trava
//! está livre ou já pertence a quem pede.

use crate::*;
use apoio::Global;

const SLOTS: usize = 64;
static USED: Global<u64> = Global::new(0);

/// CRITICAL_SECTION: +8 contagem de bloqueio, +12 recursão, +16 dona.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSection(cs: *mut [u64; 5]) {
    // SAFETY: contrato da função.
    unsafe { cs.write([0, 0xffff_ffff, 0, 0, 0]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSectionAndSpinCount(cs: *mut [u64; 5], _spin: u32) -> i32 {
    // SAFETY: idem.
    unsafe { InitializeCriticalSection(cs) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSectionEx(cs: *mut [u64; 5], _spin: u32, _flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { InitializeCriticalSection(cs) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DeleteCriticalSection(cs: *mut [u64; 5]) {
    // SAFETY: idem.
    unsafe { cs.write([0; 5]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnterCriticalSection(cs: *mut u8) {
    // SAFETY: idem.
    unsafe {
        let recursion = cs.add(12).cast::<i32>();
        recursion.write(recursion.read().wrapping_add(1));
        cs.add(8).cast::<i32>().write(0);
        cs.add(16).cast::<u64>().write(GetCurrentThreadId().into());
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TryEnterCriticalSection(cs: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { EnterCriticalSection(cs) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LeaveCriticalSection(cs: *mut u8) {
    // SAFETY: idem.
    unsafe {
        let recursion = cs.add(12).cast::<i32>();
        recursion.write(recursion.read().wrapping_sub(1));
        if recursion.read() == 0 {
            cs.add(8).cast::<i32>().write(-1);
            cs.add(16).cast::<u64>().write(0);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeSRWLock(lock: *mut usize) {
    // SAFETY: idem.
    unsafe { lock.write(0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TryAcquireSRWLockExclusive(lock: *mut usize) -> u8 {
    // SAFETY: idem.
    unsafe { u8::from(core::ptr::replace(lock, 1) == 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AcquireSRWLockExclusive(lock: *mut usize) {
    // SRW não é recursiva: pedir de novo travaria para sempre no Windows.
    // SAFETY: idem.
    if unsafe { TryAcquireSRWLockExclusive(lock) } == 0 {
        apoio::fail_fast();
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReleaseSRWLockExclusive(lock: *mut usize) {
    // SAFETY: idem.
    unsafe { lock.write(0) }
}
#[unsafe(no_mangle)]
pub extern "system" fn AcquireSRWLockShared(_lock: *mut usize) {}
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseSRWLockShared(_lock: *mut usize) {}

/// Sem outra thread, ninguém pode mudar o valor: a espera só termina por tempo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WaitOnAddress(at: *const u8, compare: *const u8, size: usize, ms: u32) -> i32 {
    // SAFETY: contrato da função.
    if unsafe { apoio::memcmp(at, compare, size) } != 0 {
        return TRUE;
    }
    if ms == u32::MAX {
        apoio::fail_fast();
    }
    time::Sleep(ms);
    fail(1460) // ERROR_TIMEOUT
}
#[unsafe(no_mangle)]
pub extern "system" fn WakeByAddressSingle(_at: *const u8) {}
#[unsafe(no_mangle)]
pub extern "system" fn WakeByAddressAll(_at: *const u8) {}

/// INIT_ONCE: 0 = novo; 2 nos bits baixos = pronto, com o contexto nos demais.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitOnceBeginInitialize(
    once: *mut usize,
    flags: u32,
    pending: *mut i32,
    context: *mut usize,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        let done = once.read() & 3 == 2;
        pending.write(i32::from(!done));
        if done && !context.is_null() {
            context.write(once.read() & !3);
        }
        // INIT_ONCE_CHECK_ONLY falha se ainda não estiver pronto.
        if flags & 1 != 0 && !done { fail(31) } else { TRUE }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitOnceComplete(once: *mut usize, flags: u32, context: usize) -> i32 {
    // INIT_ONCE_INIT_FAILED volta ao estado inicial.
    // SAFETY: idem.
    unsafe { once.write(if flags & 4 != 0 { 0 } else { context & !3 | 2 }) };
    TRUE
}

fn slot(i: u32) -> Option<*mut usize> {
    ((i as usize) < SLOTS).then(|| teb_field::<usize>(teb_at::TLS_SLOTS + i as usize * 8))
}

#[unsafe(no_mangle)]
pub extern "system" fn TlsAlloc() -> u32 {
    // SAFETY: referência usada só aqui.
    let used = unsafe { USED.get() };
    let i = used.trailing_ones();
    let Some(p) = slot(i) else {
        SetLastError(259); // ERROR_NO_MORE_ITEMS
        return u32::MAX;
    };
    *used |= 1 << i;
    // SAFETY: posição dentro do TEB.
    unsafe { p.write(0) };
    i
}
#[unsafe(no_mangle)]
pub extern "system" fn TlsFree(i: u32) -> i32 {
    if slot(i).is_none() {
        return fail(error::INVALID_PARAMETER);
    }
    // SAFETY: referência usada só aqui.
    unsafe { *USED.get() &= !(1 << i) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn TlsGetValue(i: u32) -> usize {
    // SAFETY: posição dentro do TEB.
    let v = slot(i).map(|p| unsafe { p.read() });
    SetLastError(if v.is_some() { 0 } else { error::INVALID_PARAMETER });
    v.unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn TlsSetValue(i: u32, v: usize) -> i32 {
    let Some(p) = slot(i) else { return fail(error::INVALID_PARAMETER) };
    // SAFETY: idem.
    unsafe { p.write(v) };
    TRUE
}
/// Sem troca de fibras, FLS é igual a TLS. A função de limpeza não é chamada.
#[unsafe(no_mangle)]
pub extern "system" fn FlsAlloc(_callback: usize) -> u32 {
    TlsAlloc()
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsFree(i: u32) -> i32 {
    TlsFree(i)
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue(i: u32) -> usize {
    TlsGetValue(i)
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsSetValue(i: u32, v: usize) -> i32 {
    TlsSetValue(i, v)
}
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadAFiber() -> i32 {
    FALSE
}

// Objetos do kernel que ainda não existem.
#[unsafe(no_mangle)]
pub extern "system" fn CreateThread(_: usize, _: usize, _: usize, _: usize, _: u32, _: *mut u32) -> u64 {
    fail(error::NOT_SUPPORTED) as u64
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerExW(_: usize, _: *const u16, _: u32, _: u32) -> u64 {
    fail(error::NOT_SUPPORTED) as u64
}
