//! Threads, sincronização e dados por thread.
//!
//! Limites: nomes de eventos, mutex e semáforos são ignorados, porque ainda não há
//! como outro processo abri-los, e uma thread só pode ser encerrada por ela mesma.

use crate::*;
use apoio::lock::{Deadline, Section, Shared, notify_condition, wait_condition, wait_on_address, wake_address};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicU64, Ordering};

// ---- seções críticas ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSection(cs: *mut Section) {
    // SAFETY: contrato da função.
    unsafe { cs.write(Section::new()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSectionAndSpinCount(cs: *mut Section, _spin: u32) -> i32 {
    // SAFETY: idem.
    unsafe { InitializeCriticalSection(cs) };
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeCriticalSectionEx(cs: *mut Section, _spin: u32, _flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { InitializeCriticalSection(cs) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteCriticalSection(_cs: *mut Section) {}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnterCriticalSection(cs: *const Section) {
    // SAFETY: idem.
    unsafe { (*cs).acquire() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TryEnterCriticalSection(cs: *const Section) -> i32 {
    // SAFETY: idem.
    unsafe { (*cs).try_acquire().into() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LeaveCriticalSection(cs: *const Section) {
    // SAFETY: idem.
    unsafe { (*cs).release() }
}

// ---- travas leves e variáveis de condição ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeSRWLock(lock: *mut usize) {
    // SAFETY: idem.
    unsafe { lock.write(0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TryAcquireSRWLockExclusive(lock: *const AtomicU64) -> u8 {
    // SAFETY: idem.
    unsafe { Shared::try_exclusive(&*lock).into() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TryAcquireSRWLockShared(lock: *const AtomicU64) -> u8 {
    // SAFETY: idem.
    unsafe { Shared::try_shared(&*lock).into() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AcquireSRWLockExclusive(lock: *const AtomicU64) {
    // SAFETY: idem.
    unsafe { Shared::exclusive(&*lock) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReleaseSRWLockExclusive(lock: *const AtomicU64) {
    // SAFETY: idem.
    unsafe { Shared::release_exclusive(&*lock) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AcquireSRWLockShared(lock: *const AtomicU64) {
    // SAFETY: idem.
    unsafe { Shared::shared(&*lock) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReleaseSRWLockShared(lock: *const AtomicU64) {
    // SAFETY: idem.
    unsafe { Shared::release_shared(&*lock) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeConditionVariable(cv: *mut usize) {
    // SAFETY: idem.
    unsafe { cv.write(0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WakeConditionVariable(cv: *const AtomicU64) {
    // SAFETY: idem.
    notify_condition(unsafe { &*cv }, false);
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WakeAllConditionVariable(cv: *const AtomicU64) {
    // SAFETY: idem.
    notify_condition(unsafe { &*cv }, true);
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SleepConditionVariableCS(cv: *const AtomicU64, cs: *const Section, ms: u32) -> i32 {
    // SAFETY: idem.
    let ok = unsafe { wait_condition(&*cv, ms, || (*cs).release(), || (*cs).acquire()) };
    if ok { TRUE } else { fail(error::TIMEOUT) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SleepConditionVariableSRW(
    cv: *const AtomicU64,
    lock: *const AtomicU64,
    ms: u32,
    flags: u32,
) -> i32 {
    // CONDITION_VARIABLE_LOCKMODE_SHARED
    let shared = flags & 1 != 0;
    // SAFETY: idem.
    let ok = unsafe {
        let l = &*lock;
        wait_condition(
            &*cv,
            ms,
            || if shared { Shared::release_shared(l) } else { Shared::release_exclusive(l) },
            || if shared { Shared::shared(l) } else { Shared::exclusive(l) },
        )
    };
    if ok { TRUE } else { fail(error::TIMEOUT) }
}

#[unsafe(no_mangle)]
pub extern "system" fn WaitOnAddress(at: *const u8, compare: *const u8, size: usize, ms: u32) -> i32 {
    let deadline = Deadline::new(ms);
    // O kernel confere os endereços.
    check(wait_on_address(at, compare, size, deadline.ptr(ms)))
}
#[unsafe(no_mangle)]
pub extern "system" fn WakeByAddressSingle(at: *const u8) {
    wake_address(at, false);
}
#[unsafe(no_mangle)]
pub extern "system" fn WakeByAddressAll(at: *const u8) {
    wake_address(at, true);
}

/// INIT_ONCE: 0 = novo; 1 = alguém está iniciando; 2 nos bits baixos = pronto, com o
/// contexto nos demais.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitOnceBeginInitialize(
    once: *const AtomicU64,
    flags: u32,
    pending: *mut i32,
    context: *mut usize,
) -> i32 {
    const CHECK_ONLY: u32 = 1;
    const ASYNC: u32 = 2;
    // SAFETY: idem.
    unsafe {
        let once = &*once;
        loop {
            let v = once.load(Ordering::Acquire);
            if v & 3 == 2 {
                pending.write(FALSE);
                if !context.is_null() {
                    context.write(v as usize & !3);
                }
                return TRUE;
            }
            pending.write(TRUE);
            if flags & CHECK_ONLY != 0 {
                return fail(31); // ERROR_GEN_FAILURE
            }
            // No modo assíncrono várias podem tentar, e a primeira a terminar vale.
            if flags & ASYNC != 0 || v == 0 && once.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok()
            {
                return TRUE;
            }
            wait_on_address(once.as_ptr().cast(), (&raw const v).cast(), 8, core::ptr::null());
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitOnceComplete(once: *const AtomicU64, flags: u32, context: usize) -> i32 {
    const ASYNC: u32 = 2;
    const INIT_FAILED: u32 = 4;
    let new = if flags & INIT_FAILED != 0 { 0 } else { context as u64 & !3 | 2 };
    let expected = if flags & ASYNC != 0 { 0 } else { 1 };
    // SAFETY: idem.
    let once = unsafe { &*once };
    if once.compare_exchange(expected, new, Ordering::Release, Ordering::Relaxed).is_err() {
        return fail(31);
    }
    wake_address(once.as_ptr().cast(), true);
    TRUE
}
type OnceFn = unsafe extern "system" fn(*const AtomicU64, usize, *mut usize) -> i32;
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitOnceExecuteOnce(
    once: *const AtomicU64,
    f: OnceFn,
    parameter: usize,
    context: *mut usize,
) -> i32 {
    let (mut pending, mut value) = (0, 0);
    // SAFETY: idem.
    unsafe {
        InitOnceBeginInitialize(once, 0, &mut pending, &mut value);
        if pending != 0 {
            if f(once, parameter, &mut value) == 0 {
                InitOnceComplete(once, 4, 0);
                return FALSE;
            }
            InitOnceComplete(once, 0, value);
        }
        if !context.is_null() {
            context.write(value);
        }
    }
    TRUE
}

// ---- dados por thread ----

const SLOTS: usize = 64;
static USED: AtomicU64 = AtomicU64::new(0);

fn slot(i: u32) -> Option<*mut usize> {
    ((i as usize) < SLOTS).then(|| teb_field::<usize>(teb_at::TLS_SLOTS + i as usize * 8))
}

#[unsafe(no_mangle)]
pub extern "system" fn TlsAlloc() -> u32 {
    let free = |used: u64| (used != u64::MAX).then(|| used | used + 1);
    match USED.try_update(Ordering::Relaxed, Ordering::Relaxed, free) {
        Ok(used) => used.trailing_ones(),
        Err(_) => {
            SetLastError(259); // ERROR_NO_MORE_ITEMS
            u32::MAX
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn TlsFree(i: u32) -> i32 {
    if slot(i).is_none() || USED.load(Ordering::Relaxed) & 1 << i == 0 {
        return fail(error::INVALID_PARAMETER);
    }
    // O próximo dono da posição precisa encontrá-la zerada em todas as threads.
    // SAFETY: posição dentro do TEB.
    unsafe { nt::FusaoClearTebField(teb_at::TLS_SLOTS + i as usize * 8) };
    USED.fetch_and(!(1 << i), Ordering::Relaxed);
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

/// Como TLS, com uma função de limpeza e um valor por fibra.
#[unsafe(no_mangle)]
pub extern "system" fn FlsAlloc(cleanup: usize) -> u32 {
    // SAFETY: chamada simples.
    let i = unsafe { nt::FusaoFlsAlloc(cleanup) };
    if i == u32::MAX {
        SetLastError(259);
    }
    i
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsFree(i: u32) -> i32 {
    // SAFETY: idem.
    if unsafe { nt::FusaoFlsFree(i) } != 0 { TRUE } else { fail(error::INVALID_PARAMETER) }
}
fn fls(i: u32) -> Option<*mut usize> {
    // SAFETY: idem.
    Some(unsafe { nt::FusaoFlsField(i) }).filter(|p| !p.is_null())
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue(i: u32) -> usize {
    // SAFETY: posição dentro do TEB.
    let v = fls(i).map(|p| unsafe { p.read() });
    SetLastError(if v.is_some() { 0 } else { error::INVALID_PARAMETER });
    v.unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn FlsSetValue(i: u32, v: usize) -> i32 {
    let Some(p) = fls(i) else { return fail(error::INVALID_PARAMETER) };
    // SAFETY: idem.
    unsafe { p.write(v) };
    TRUE
}

// ---- threads ----

/// THREAD_BASIC_INFORMATION: código de saída em [0] e número da thread em [3].
fn information(h: u64) -> Option<[u64; 6]> {
    let mut b = [0u64; 6];
    // SAFETY: área local.
    let s = unsafe { nt::NtQueryInformationThread(h, 0, b.as_mut_ptr().cast(), 48, null_mut()) };
    (check(s) != 0).then_some(b)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateThread(
    _security: usize,
    stack: usize,
    start: usize,
    argument: usize,
    flags: u32,
    id: *mut u32,
) -> u64 {
    const SUSPENDED: u32 = 4;
    let mut h = 0;
    let suspended = u32::from(flags & SUSPENDED != 0);
    // SAFETY: o kernel confere tudo; `id` segue o contrato da função.
    unsafe {
        let s =
            nt::NtCreateThreadEx(&mut h, 0x1f_ffff, 0, CURRENT_PROCESS, start, argument, suspended, 0, stack, stack, 0);
        if check(s) == 0 {
            return 0;
        }
        if !id.is_null() {
            id.write(information(h).map_or(0, |b| b[3] as u32));
        }
    }
    h
}
#[unsafe(no_mangle)]
pub extern "system" fn ExitThread(code: u32) -> ! {
    // SAFETY: não retorna.
    unsafe { nt::RtlExitUserThread(code) }
}
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibraryAndExitThread(_module: usize, code: u32) -> ! {
    ExitThread(code)
}
#[unsafe(no_mangle)]
pub extern "system" fn TerminateThread(h: u64, code: u32) -> i32 {
    // SAFETY: o kernel recusa qualquer thread que não seja a atual.
    check(unsafe { nt::NtTerminateThread(h, code) })
}
#[unsafe(no_mangle)]
pub extern "system" fn ResumeThread(h: u64) -> u32 {
    let mut count = 0;
    // SAFETY: variável local.
    if check(unsafe { nt::NtResumeThread(h, &mut count) }) != 0 { count } else { u32::MAX }
}
#[unsafe(no_mangle)]
pub extern "system" fn SuspendThread(_h: u64) -> u32 {
    SetLastError(error::NOT_SUPPORTED);
    u32::MAX
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetExitCodeThread(h: u64, out: *mut u32) -> i32 {
    let Some(b) = information(h) else { return FALSE };
    // SAFETY: contrato da função.
    unsafe { out.write(b[0] as u32) };
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadId(h: u64) -> u32 {
    information(h).map_or(0, |b| b[3] as u32)
}
/// Só há uma prioridade. O pedido é aceito sem efeito.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPriority(h: u64, _priority: i32) -> i32 {
    if information(h).is_some() { TRUE } else { FALSE }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriority(h: u64) -> i32 {
    if information(h).is_some() { 0 } else { i32::MAX }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDescription(_h: u64, _name: *const u16) -> i32 {
    0 // S_OK
}
#[unsafe(no_mangle)]
pub extern "system" fn DisableThreadLibraryCalls(_module: usize) -> i32 {
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessorNumber() -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadAffinityMask(_h: u64, mask: usize) -> usize {
    if mask & 1 != 0 { 1 } else { fail(error::INVALID_PARAMETER) as usize }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcessAffinityMask(_h: u64, process: *mut usize, system: *mut usize) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        process.write(1);
        system.write(1);
    }
    TRUE
}

// ---- esperas ----

const FAILED: u32 = u32::MAX;

fn waited(s: u32) -> u32 {
    if s >> 30 == 3 {
        check(s);
        FAILED
    } else {
        s
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObject(h: u64, ms: u32) -> u32 {
    let deadline = Deadline::new(ms);
    // SAFETY: variável local.
    waited(unsafe { nt::NtWaitForSingleObject(h, 0, deadline.ptr(ms)) })
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObjectEx(h: u64, ms: u32, _alertable: i32) -> u32 {
    WaitForSingleObject(h, ms)
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjects(n: u32, handles: *const u64, all: i32, ms: u32) -> u32 {
    let deadline = Deadline::new(ms);
    // SAFETY: o kernel confere a lista.
    waited(unsafe { nt::NtWaitForMultipleObjects(n, handles, u32::from(all == 0), 0, deadline.ptr(ms)) })
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjectsEx(n: u32, handles: *const u64, all: i32, ms: u32, _: i32) -> u32 {
    WaitForMultipleObjects(n, handles, all, ms)
}
#[unsafe(no_mangle)]
pub extern "system" fn SignalObjectAndWait(signal: u64, wait: u64, ms: u32, _alertable: i32) -> u32 {
    // Não é atômico; o kernel guarda o sinal até a espera começar.
    if SetEvent(signal) != 0 || ReleaseMutex(signal) != 0 {
        return WaitForSingleObject(wait, ms);
    }
    // SAFETY: variável local.
    match check(unsafe { nt::NtReleaseSemaphore(signal, 1, null_mut()) }) {
        FALSE => FAILED,
        _ => WaitForSingleObject(wait, ms),
    }
}

// ---- objetos ----

/// Trata o resultado de uma criação: o handle, ou zero com o erro registrado.
fn created(s: u32, h: u64) -> u64 {
    if check(s) == 0 {
        return 0;
    }
    SetLastError(0); // nunca ERROR_ALREADY_EXISTS
    h
}

fn event(manual: bool, set: bool) -> u64 {
    let mut h = 0;
    // SAFETY: variável local.
    let s = unsafe { nt::NtCreateEvent(&mut h, 0x1f_0003, 0, u32::from(!manual), set.into()) };
    created(s, h)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventW(_security: usize, manual: i32, set: i32, _name: usize) -> u64 {
    event(manual != 0, set != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventA(_security: usize, manual: i32, set: i32, _name: usize) -> u64 {
    event(manual != 0, set != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExW(_security: usize, _name: usize, flags: u32, _access: u32) -> u64 {
    event(flags & 1 != 0, flags & 2 != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExA(_security: usize, _name: usize, flags: u32, _access: u32) -> u64 {
    event(flags & 1 != 0, flags & 2 != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetEvent(h: u64) -> i32 {
    // SAFETY: o kernel confere o handle.
    check(unsafe { nt::NtSetEvent(h, null_mut()) })
}
#[unsafe(no_mangle)]
pub extern "system" fn ResetEvent(h: u64) -> i32 {
    // SAFETY: idem.
    check(unsafe { nt::NtResetEvent(h, null_mut()) })
}

fn mutex(owned: bool) -> u64 {
    let mut h = 0;
    // SAFETY: variável local.
    let s = unsafe { nt::NtCreateMutant(&mut h, 0x1f_0001, 0, owned.into()) };
    created(s, h)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexW(_security: usize, owned: i32, _name: usize) -> u64 {
    mutex(owned != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexA(_security: usize, owned: i32, _name: usize) -> u64 {
    mutex(owned != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexExW(_security: usize, _name: usize, flags: u32, _access: u32) -> u64 {
    mutex(flags & 1 != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseMutex(h: u64) -> i32 {
    // SAFETY: idem.
    check(unsafe { nt::NtReleaseMutant(h, null_mut()) })
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreW(_security: usize, count: i32, max: i32, _name: usize) -> u64 {
    let mut h = 0;
    // SAFETY: variável local.
    let s = unsafe { nt::NtCreateSemaphore(&mut h, 0x1f_0003, 0, count, max) };
    created(s, h)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreA(security: usize, count: i32, max: i32, name: usize) -> u64 {
    CreateSemaphoreW(security, count, max, name)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreExW(
    security: usize,
    count: i32,
    max: i32,
    name: usize,
    _flags: u32,
    _access: u32,
) -> u64 {
    CreateSemaphoreW(security, count, max, name)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReleaseSemaphore(h: u64, count: i32, old: *mut i32) -> i32 {
    // SAFETY: idem; `old` pode ser nulo.
    check(unsafe { nt::NtReleaseSemaphore(h, count, old) })
}

/// Ainda não existe. Quem pede tem alternativa: `Sleep` ou uma espera com prazo.
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerExW(_: usize, _: *const u16, _: u32, _: u32) -> u64 {
    fail(error::NOT_SUPPORTED) as u64
}

/// Uma thread nova para cada pedido, em vez de um grupo delas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueueUserWorkItem(f: usize, context: usize, _flags: u32) -> i32 {
    // SAFETY: contrato da função; a assinatura é a de uma thread.
    let h = unsafe { CreateThread(0, 0, f, context, 0, null_mut()) };
    if h == 0 {
        return FALSE;
    }
    crate::file::CloseHandle(h)
}
