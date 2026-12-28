//! Threads, sincronização e dados por thread.
//!
//! Limite: uma thread só pode ser encerrada por ela mesma.

use crate::*;
use alloc::vec::Vec;
use apoio::lock::{Deadline, Section, Shared, notify_condition, wait_condition, wait_on_address, wake_address};
use apoio::{Global, wstr};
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
pub unsafe extern "system" fn InitializeCriticalSectionEx(cs: *mut Section, _spin: u32, flags: u32) -> i32 {
    const FORCE_DEBUG_INFO: u32 = 0x1000_0000;
    // SAFETY: idem; o registro fica alocado até `DeleteCriticalSection`.
    unsafe {
        InitializeCriticalSection(cs);
        if flags & FORCE_DEBUG_INFO != 0 {
            let info = memory::HeapAlloc(memory::GetProcessHeap(), 0, size_of::<DebugInfo>()).cast::<DebugInfo>();
            if info.is_null() {
                return fail(error::NOT_ENOUGH_MEMORY);
            }
            info.write(DebugInfo { kind: OURS, section: cs.addr(), rest: [0; 4] });
            (*cs).debug = info.addr();
        }
    }
    TRUE
}
/// RTL_CRITICAL_SECTION_DEBUG. O Fusao não o usa: só existe para quem o pede, porque alguns
/// programas guardam nele o nome da trava.
#[repr(C)]
struct DebugInfo {
    kind: u64,
    section: usize,
    rest: [usize; 4],
}
/// Marca os registros feitos aqui: o programa também pode apontar para um dele.
const OURS: u64 = 0xf5a0;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DeleteCriticalSection(cs: *mut Section) {
    // SAFETY: contrato da função: o registro, se houver, é válido.
    unsafe {
        let info = core::ptr::with_exposed_provenance_mut::<DebugInfo>((*cs).debug);
        if !info.is_null() && info.addr() != usize::MAX && (*info).kind == OURS && (*info).section == cs.addr() {
            (*cs).debug = 0;
            memory::HeapFree(memory::GetProcessHeap(), 0, info.cast());
        }
    }
}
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
    security: usize,
    stack: usize,
    start: usize,
    argument: usize,
    flags: u32,
    id: *mut u32,
) -> u64 {
    const SUSPENDED: u32 = 4;
    let mut h = 0;
    let suspended = u32::from(flags & SUSPENDED != 0);
    // SAFETY: o kernel confere tudo; `security` e `id` seguem o contrato da função.
    unsafe {
        let s = io::with_attributes(&[], io::inherits(security), |o| {
            let (all, me) = (0x1f_ffff, CURRENT_PROCESS);
            nt::NtCreateThreadEx(&mut h, all, o.addr(), me, start, argument, suspended, 0, stack, stack, 0)
        });
        if s.map_or_else(fail, check) == 0 {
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
/// [máscara anterior, de todos os núcleos, núcleo atual] de uma thread ou, com zero, das
/// deste processo.
fn affinity(thread: u64, mask: usize) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    // SAFETY: saída válida.
    (check(unsafe { nt::FusaoAffinity(thread, mask as u64, &mut out) }) != 0).then_some(out)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadAffinityMask(h: u64, mask: usize) -> usize {
    if mask == 0 {
        return fail(error::INVALID_PARAMETER) as usize;
    }
    affinity(h, mask).map_or(0, |a| a[0] as usize)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessorNumber() -> u32 {
    affinity(CURRENT_THREAD, 0).map_or(0, |a| a[2] as u32)
}
#[unsafe(no_mangle)]
pub extern "system" fn FlushProcessWriteBuffers() {
    // SAFETY: sem parâmetros; não falha.
    unsafe { nt::FusaoBarrier() };
}
/// O processo atual? Dos outros não dá para saber nem mudar.
fn own(process: u64) -> bool {
    crate::process::GetProcessId(process) == crate::GetCurrentProcessId()
}
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessAffinityMask(process: u64, mask: usize) -> i32 {
    if mask == 0 {
        return fail(error::INVALID_PARAMETER);
    }
    if !own(process) {
        return fail(error::NOT_SUPPORTED);
    }
    affinity(0, mask).is_some().into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcessAffinityMask(process: u64, mask: *mut usize, system: *mut usize) -> i32 {
    if !own(process) {
        return fail(error::NOT_SUPPORTED);
    }
    let Some([mine, all, _]) = affinity(0, 0) else { return 0 };
    // SAFETY: contrato da função.
    unsafe {
        mask.write(mine as usize);
        system.write(all as usize);
    }
    1
}

// ---- esperas ----

const FAILED: u32 = u32::MAX;

pub fn waited(s: u32) -> u32 {
    if s >> 30 == 3 {
        check(s);
        FAILED
    } else {
        s
    }
}
/// Chama as rotinas que interromperam uma espera, se for o caso.
pub fn alerted(s: u32) -> u32 {
    if s == status::USER_APC {
        io::run_routines();
    }
    s
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObject(h: u64, ms: u32) -> u32 {
    WaitForSingleObjectEx(h, ms, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObjectEx(h: u64, ms: u32, alertable: i32) -> u32 {
    let deadline = Deadline::new(ms);
    // SAFETY: variável local.
    waited(alerted(unsafe { nt::NtWaitForSingleObject(h, (alertable != 0).into(), deadline.ptr(ms)) }))
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjects(n: u32, handles: *const u64, all: i32, ms: u32) -> u32 {
    WaitForMultipleObjectsEx(n, handles, all, ms, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjectsEx(n: u32, handles: *const u64, all: i32, ms: u32, alertable: i32) -> u32 {
    let deadline = Deadline::new(ms);
    let any = u32::from(all == 0);
    // SAFETY: o kernel confere a lista.
    let s = unsafe { nt::NtWaitForMultipleObjects(n, handles, any, (alertable != 0).into(), deadline.ptr(ms)) };
    waited(alerted(s))
}
#[unsafe(no_mangle)]
pub extern "system" fn SignalObjectAndWait(signal: u64, wait: u64, ms: u32, alertable: i32) -> u32 {
    // Não é atômico; o kernel guarda o sinal até a espera começar.
    // SAFETY: variável local.
    if SetEvent(signal) != 0
        || ReleaseMutex(signal) != 0
        || check(unsafe { nt::NtReleaseSemaphore(signal, 1, null_mut()) }) != 0
    {
        return WaitForSingleObjectEx(wait, ms, alertable);
    }
    FAILED
}

// ---- objetos ----

/// Cria um objeto, com o nome e a herança pedidos. Se já houver um com o nome, devolve o
/// existente e registra ERROR_ALREADY_EXISTS.
pub unsafe fn create(security: usize, name: *const u16, go: impl FnOnce(*mut u64, *const [usize; 6]) -> u32) -> u64 {
    let mut h = 0;
    // SAFETY: contrato das funções que chamam esta.
    let r = unsafe {
        let name = if name.is_null() { &[][..] } else { apoio::wstr(name) };
        io::with_attributes(name, io::inherits(security), |o| go(&mut h, o))
    };
    match r {
        Ok(s @ (0 | status::OBJECT_NAME_EXISTS)) => {
            SetLastError(if s == 0 { 0 } else { error::ALREADY_EXISTS });
            h
        }
        Ok(s) => check(s) as u64,
        Err(e) => fail(e) as u64,
    }
}
/// Abre um objeto de um tipo de `ntabi::kind` pelo nome.
pub unsafe fn open(kind: u32, inherit: i32, name: *const u16) -> u64 {
    let mut h = 0;
    // SAFETY: contrato das funções que chamam esta.
    let r = unsafe { io::with_attributes(apoio::wstr(name), inherit != 0, |o| nt::FusaoOpenNamed(&mut h, o, kind)) };
    if r.map_or_else(fail, check) != 0 { h } else { 0 }
}
/// Nome em UTF-16 de uma função `A`, que pode faltar.
pub unsafe fn optional(name: *const u8) -> Option<alloc::vec::Vec<u16>> {
    // SAFETY: idem.
    (!name.is_null()).then(|| unsafe { file::widen(name) })
}
fn pointer(name: &Option<alloc::vec::Vec<u16>>) -> *const u16 {
    name.as_ref().map_or(core::ptr::null(), |n| n.as_ptr())
}

/// `flags`: 1 = manual, 2 = já sinalizado.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventExW(security: usize, name: *const u16, flags: u32, _access: u32) -> u64 {
    // SAFETY: contrato da função.
    unsafe {
        create(security, name, |h, o| {
            nt::NtCreateEvent(h, 0x1f_0003, o.addr(), u32::from(flags & 1 == 0), u8::from(flags & 2 != 0))
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventExA(security: usize, name: *const u8, flags: u32, access: u32) -> u64 {
    // SAFETY: idem.
    unsafe { CreateEventExW(security, pointer(&optional(name)), flags, access) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventW(security: usize, manual: i32, set: i32, name: *const u16) -> u64 {
    // SAFETY: idem.
    unsafe { CreateEventExW(security, name, u32::from(manual != 0) | u32::from(set != 0) << 1, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventA(security: usize, manual: i32, set: i32, name: *const u8) -> u64 {
    // SAFETY: idem.
    unsafe { CreateEventW(security, manual, set, pointer(&optional(name))) }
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

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateMutexExW(security: usize, name: *const u16, flags: u32, _access: u32) -> u64 {
    // SAFETY: idem.
    unsafe { create(security, name, |h, o| nt::NtCreateMutant(h, 0x1f_0001, o.addr(), u8::from(flags & 1 != 0))) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateMutexW(security: usize, owned: i32, name: *const u16) -> u64 {
    // SAFETY: idem.
    unsafe { CreateMutexExW(security, name, u32::from(owned != 0), 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateMutexA(security: usize, owned: i32, name: *const u8) -> u64 {
    // SAFETY: idem.
    unsafe { CreateMutexW(security, owned, pointer(&optional(name))) }
}
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseMutex(h: u64) -> i32 {
    // SAFETY: idem.
    check(unsafe { nt::NtReleaseMutant(h, null_mut()) })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateSemaphoreW(security: usize, count: i32, max: i32, name: *const u16) -> u64 {
    // SAFETY: idem.
    unsafe { create(security, name, |h, o| nt::NtCreateSemaphore(h, 0x1f_0003, o.addr(), count, max)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateSemaphoreA(security: usize, count: i32, max: i32, name: *const u8) -> u64 {
    // SAFETY: idem.
    unsafe { CreateSemaphoreW(security, count, max, pointer(&optional(name))) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateSemaphoreExW(
    security: usize,
    count: i32,
    max: i32,
    name: *const u16,
    _flags: u32,
    _access: u32,
) -> u64 {
    // SAFETY: idem.
    unsafe { CreateSemaphoreW(security, count, max, name) }
}

macro_rules! open_named {
    ($($wide:ident $narrow:ident $kind:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $wide(_access: u32, inherit: i32, name: *const u16) -> u64 {
            // SAFETY: contrato da função.
            unsafe { open(ntabi::kind::$kind, inherit, name) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $narrow(_access: u32, inherit: i32, name: *const u8) -> u64 {
            // SAFETY: idem.
            unsafe { open(ntabi::kind::$kind, inherit, file::widen(name).as_ptr()) }
        }
    )*};
}
open_named! {
    OpenEventW OpenEventA EVENT;
    OpenMutexW OpenMutexA MUTEX;
    OpenSemaphoreW OpenSemaphoreA SEMAPHORE;
    OpenJobObjectW OpenJobObjectA JOB;
    OpenWaitableTimerW OpenWaitableTimerA TIMER;
    OpenFileMappingW OpenFileMappingA SECTION;
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReleaseSemaphore(h: u64, count: i32, old: *mut i32) -> i32 {
    // SAFETY: idem; `old` pode ser nulo.
    check(unsafe { nt::NtReleaseSemaphore(h, count, old) })
}

/// `flags`: 1 = manual. A precisão é sempre a melhor que há.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateWaitableTimerExW(security: usize, name: *const u16, flags: u32, _: u32) -> u64 {
    // SAFETY: contrato da função.
    unsafe { create(security, name, |h, o| nt::FusaoCreateTimer(h, u32::from(flags & 1 == 0), o)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateWaitableTimerW(security: usize, manual: i32, name: *const u16) -> u64 {
    // SAFETY: idem.
    unsafe { CreateWaitableTimerExW(security, name, u32::from(manual != 0), 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateWaitableTimerA(security: usize, manual: i32, name: *const u8) -> u64 {
    // SAFETY: idem.
    unsafe { CreateWaitableTimerW(security, manual, pointer(&optional(name))) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetWaitableTimerEx(
    h: u64,
    due: *const i64,
    period: i32,
    routine: usize,
    _data: usize,
    _wake: usize,
    _delay: u32,
) -> i32 {
    if period < 0 {
        return fail(error::INVALID_PARAMETER);
    }
    // Avisar por rotina ainda não existe.
    if routine != 0 {
        return fail(error::NOT_SUPPORTED);
    }
    // SAFETY: idem.
    check(unsafe { nt::FusaoSetTimer(h, due, period as u32, null_mut()) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetWaitableTimer(
    h: u64,
    due: *const i64,
    period: i32,
    routine: usize,
    data: usize,
    _resume: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { SetWaitableTimerEx(h, due, period, routine, data, 0, 0) }
}
#[unsafe(no_mangle)]
pub extern "system" fn CancelWaitableTimer(h: u64) -> i32 {
    // SAFETY: sem hora, o relógio para.
    check(unsafe { nt::FusaoSetTimer(h, core::ptr::null(), 0, null_mut()) })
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

/// Uma espera registrada: roda em uma thread só dela.
pub struct Registered {
    object: u64,
    /// Pedido de fim, e o fim de fato.
    stop: u64,
    thread: u64,
    callback: unsafe extern "system" fn(usize, u8),
    context: usize,
    ms: u32,
    once: bool,
    /// Quem solta a memória é o segundo a terminar: a thread ou `UnregisterWait`.
    left: AtomicU64,
}
unsafe fn release(r: *const Registered) {
    // SAFETY: o contador garante que só o último chega ao fim.
    unsafe {
        if (*r).left.fetch_sub(1, Ordering::AcqRel) == 1 {
            nt::NtClose((*r).stop);
            nt::NtClose((*r).thread);
            drop(alloc::boxed::Box::from_raw(r.cast_mut()));
        }
    }
}
unsafe extern "system" fn watch(r: *const Registered) -> u32 {
    // SAFETY: a estrutura vive até os dois lados a soltarem.
    unsafe {
        let handles = [(*r).stop, (*r).object];
        loop {
            match WaitForMultipleObjects(2, handles.as_ptr(), 0, (*r).ms) {
                1 => ((*r).callback)((*r).context, 0),
                status::TIMEOUT => ((*r).callback)((*r).context, 1),
                _ => break,
            }
            if (*r).once {
                break;
            }
        }
        release(r);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RegisterWaitForSingleObject(
    out: *mut *const Registered,
    object: u64,
    callback: unsafe extern "system" fn(usize, u8),
    context: usize,
    ms: u32,
    flags: u32,
) -> i32 {
    const ONCE: u32 = 8;
    const SUSPENDED: u32 = 4;
    // SAFETY: contrato da função.
    unsafe {
        let stop = CreateEventW(0, 1, 0, core::ptr::null());
        let left = AtomicU64::new(2);
        let once = flags & ONCE != 0;
        let r = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(Registered {
            object,
            stop,
            thread: 0,
            callback,
            context,
            ms,
            once,
            left,
        }));
        let start = watch as unsafe extern "system" fn(*const Registered) -> u32 as usize;
        (*r).thread = CreateThread(0, 0, start, r.addr(), SUSPENDED, null_mut());
        if stop == 0 || (*r).thread == 0 {
            nt::NtClose(stop);
            drop(alloc::boxed::Box::from_raw(r));
            return fail(error::NOT_ENOUGH_MEMORY);
        }
        out.write(r);
        ResumeThread((*r).thread);
    }
    TRUE
}
/// `event` = INVALID_HANDLE_VALUE espera a rotina em andamento; outro valor é sinalizado
/// quando ela terminar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnregisterWaitEx(r: *const Registered, event: u64) -> i32 {
    if r.is_null() {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: contrato da função: `r` veio de `RegisterWaitForSingleObject`.
    unsafe {
        SetEvent((*r).stop);
        let own = information((*r).thread).is_some_and(|b| b[3] as u32 == GetCurrentThreadId());
        // Da própria rotina, esperar por ela não terminaria nunca.
        if event != 0 && !own {
            WaitForSingleObject((*r).thread, u32::MAX);
        }
        if event != 0 && event != u64::MAX {
            SetEvent(event);
        }
        release(r);
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnregisterWait(r: *const Registered) -> i32 {
    // SAFETY: idem.
    unsafe { UnregisterWaitEx(r, 0) }
}

// ---- átomos: um número para cada texto ----

/// Texto e quantas vezes foi pedido, a partir do número FIRST_ATOM. Valem só neste processo.
static ATOMS: Global<Vec<(Vec<u16>, u32)>> = Global::new(Vec::new());
static ATOM_LOCK: Section = Section::new();
const FIRST_ATOM: u16 = 0xc000;

fn atoms<R>(f: impl FnOnce(&mut Vec<(Vec<u16>, u32)>) -> R) -> R {
    let _guard = ATOM_LOCK.lock();
    // SAFETY: trava presa.
    f(unsafe { ATOMS.get() })
}
/// Um número no lugar do texto, ou escrito como `#123`, é o próprio átomo.
unsafe fn plain_atom(name: *const u16) -> Result<u16, Vec<u16>> {
    if let Ok(n) = u16::try_from(name.addr()) {
        return Ok(n);
    }
    // SAFETY: contrato das funções que chamam esta.
    let t = unsafe { wstr(name) };
    let digits = t.strip_prefix(&[u16::from(b'#')]).unwrap_or(&[]);
    let n =
        digits.iter().try_fold(0u32, |n, &c| char::from_u32(c.into())?.to_digit(10).map(|d| (n * 10 + d).min(0xffff)));
    match n {
        Some(n) if !digits.is_empty() => Ok(n as u16),
        _ => Err(t.to_vec()),
    }
}
fn same_atom(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| locale::lower(x) == locale::lower(y))
}
unsafe fn add_atom(name: *const u16) -> u16 {
    // SAFETY: idem.
    let name = match unsafe { plain_atom(name) } {
        Ok(n) => return n,
        Err(t) => t,
    };
    atoms(|list| {
        let known = list.iter().position(|a| a.1 > 0 && same_atom(&a.0, &name));
        let i = known.or_else(|| list.iter().position(|a| a.1 == 0)).unwrap_or(list.len());
        if i >= 0x3fff {
            return fail(error::NOT_ENOUGH_MEMORY) as u16;
        }
        if i == list.len() {
            list.push((Vec::new(), 0));
        }
        if known.is_none() {
            list[i].0 = name;
        }
        list[i].1 += 1;
        FIRST_ATOM + i as u16
    })
}
unsafe fn find_atom(name: *const u16) -> u16 {
    // SAFETY: idem.
    match unsafe { plain_atom(name) } {
        Ok(n) => n,
        Err(t) => {
            let at = atoms(|list| list.iter().position(|a| a.1 > 0 && same_atom(&a.0, &t)));
            at.map_or_else(|| fail(2) as u16, |i| FIRST_ATOM + i as u16)
        }
    }
}
fn atom_text(atom: u16) -> Option<Vec<u16>> {
    match atom {
        0 => None,
        1..FIRST_ATOM => Some(alloc::format!("#{atom}").encode_utf16().collect()),
        _ => atoms(|l| l.get(usize::from(atom - FIRST_ATOM)).filter(|a| a.1 > 0).map(|a| a.0.clone())),
    }
}
/// As duas tabelas do Windows, a do processo e a de todos, são uma só aqui.
macro_rules! atom_functions {
    ($($add:ident $add_a:ident $find:ident $find_a:ident $delete:ident $name:ident $name_a:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $add(name: *const u16) -> u16 {
            // SAFETY: contrato da função.
            unsafe { add_atom(name) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $add_a(name: *const u8) -> u16 {
            match u16::try_from(name.addr()) {
                Ok(n) => n,
                // SAFETY: idem.
                Err(_) => unsafe { add_atom(file::widen(name).as_ptr()) },
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $find(name: *const u16) -> u16 {
            // SAFETY: idem.
            unsafe { find_atom(name) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $find_a(name: *const u8) -> u16 {
            match u16::try_from(name.addr()) {
                Ok(n) => n,
                // SAFETY: idem.
                Err(_) => unsafe { find_atom(file::widen(name).as_ptr()) },
            }
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $delete(atom: u16) -> u16 {
            if atom >= FIRST_ATOM {
                atoms(|l| {
                    if let Some(a) = l.get_mut(usize::from(atom - FIRST_ATOM)) {
                        a.1 = a.1.saturating_sub(1);
                    }
                });
            }
            0
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(atom: u16, out: *mut u16, cap: i32) -> u32 {
            let Some(t) = atom_text(atom) else { return fail(error::INVALID_HANDLE) as u32 };
            let n = t.len().min(cap.max(1) as usize - 1);
            if cap > 0 {
                // SAFETY: contrato da função: `cap` caracteres.
                unsafe {
                    out.copy_from_nonoverlapping(t.as_ptr(), n);
                    out.add(n).write(0);
                }
            }
            n as u32
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name_a(atom: u16, out: *mut u8, cap: i32) -> u32 {
            let Some(t) = atom_text(atom) else { return fail(error::INVALID_HANDLE) as u32 };
            let t = file::narrow(&t);
            let n = t.len().min(cap.max(1) as usize - 1);
            if cap > 0 {
                // SAFETY: idem.
                unsafe {
                    out.copy_from_nonoverlapping(t.as_ptr(), n);
                    out.add(n).write(0);
                }
            }
            n as u32
        }
    )*};
}
atom_functions! {
    AddAtomW AddAtomA FindAtomW FindAtomA DeleteAtom GetAtomNameW GetAtomNameA;
    GlobalAddAtomW GlobalAddAtomA GlobalFindAtomW GlobalFindAtomA GlobalDeleteAtom GlobalGetAtomNameW GlobalGetAtomNameA;
}
