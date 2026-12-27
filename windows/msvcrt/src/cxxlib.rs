//! A parte pequena da `msvcp140` que quase todo programa em C++ usa mesmo sem entrada e
//! saída: erros lançados pelos contêineres, `exception_ptr`, travas e threads. `iostream`,
//! `locale` e o resto ainda não existem.

use crate::cxx::{CODE, Image, ThrowInfo};
use crate::*;
use apoio::memcpy;
use apoio::seh::Record;
use core::sync::atomic::{AtomicUsize, Ordering};

macro_rules! throwers {
    ($($symbol:literal $name:ident($($arg:ident)?) = $class:ident, $text:expr;)*) => {$(
        #[unsafe(export_name = $symbol)]
        pub unsafe extern "C" fn $name($($arg: *const u8)?) -> ! {
            // SAFETY: o texto é uma constante do programa ou daqui.
            unsafe { rtti::throw(&raw const rtti::$class, $text) }
        }
    )*};
}
throwers! {
    "?_Xlength_error@std@@YAXPEBD@Z" length_error(text) = fusao_length_error, text;
    "?_Xout_of_range@std@@YAXPEBD@Z" out_of_range(text) = fusao_out_of_range, text;
    "?_Xinvalid_argument@std@@YAXPEBD@Z" invalid_argument(text) = fusao_invalid_argument, text;
    "?_Xoverflow_error@std@@YAXPEBD@Z" overflow_error(text) = fusao_overflow_error, text;
    "?_Xrange_error@std@@YAXPEBD@Z" range_error(text) = fusao_range_error, text;
    "?_Xbad_alloc@std@@YAXXZ" bad_alloc() = fusao_bad_alloc, c"bad allocation".as_ptr().cast();
    "?_Xbad_function_call@std@@YAXXZ" bad_function_call() = fusao_bad_function_call, c"bad function call".as_ptr().cast();
}
/// Texto de um código de `errno`.
#[unsafe(export_name = "?_Syserror_map@std@@YAPEBDH@Z")]
pub extern "C" fn system_error_text(code: i32) -> *const u8 {
    string::strerror(code)
}

// ---- exception_ptr ----

/// Uma exceção guardada, com uma cópia do objeto lançado. Quem a compartilha conta em
/// `owners`.
struct Saved {
    owners: AtomicUsize,
    record: Record,
}
/// `std::exception_ptr`: o segundo ponteiro não é usado aqui.
#[repr(C)]
pub struct Pointer {
    saved: *mut Saved,
    other: usize,
}

/// Copia um objeto lançado com a função que o compilador indicou.
unsafe fn copy(to: *mut u8, r: &Record) {
    // SAFETY: tabelas do compilador; `to` tem o tamanho do objeto.
    unsafe {
        let image = Image(r.parameters[3] as u64);
        let c = ThrowInfo::first(r.parameters[2] as *const ThrowInfo, image);
        if (*c).copy == 0 {
            memcpy(to, r.parameters[1] as *const u8, (*c).size as usize);
        } else {
            let f: unsafe extern "system" fn(*mut u8, usize, i32) = core::mem::transmute(image.at::<u8>((*c).copy));
            f(to, r.parameters[1], 1);
        }
    }
}
fn is_cxx(r: &Record) -> bool {
    r.code == CODE && r.count == 4 && r.parameters[2] != 0
}
unsafe fn size(r: &Record) -> usize {
    // SAFETY: idem.
    unsafe { (*ThrowInfo::first(r.parameters[2] as *const ThrowInfo, Image(r.parameters[3] as u64))).size as usize }
}
unsafe fn destroy(r: &Record) {
    // SAFETY: idem; o destrutor é o do objeto.
    unsafe {
        let info = &*(r.parameters[2] as *const ThrowInfo);
        if info.destructor != 0 {
            let image = Image(r.parameters[3] as u64);
            let f: unsafe extern "system" fn(usize) = core::mem::transmute(image.at::<u8>(info.destructor));
            f(r.parameters[1]);
        }
    }
}
unsafe fn save(r: &Record) -> *mut Saved {
    // SAFETY: registro válido; bloco novo com lugar para os dois.
    unsafe {
        let head = size_of::<Saved>().next_multiple_of(16);
        let object = if is_cxx(r) { size(r) } else { 0 };
        let p = malloc(head + object);
        if p.is_null() {
            return null_mut();
        }
        let mut record = r.clone();
        if is_cxx(r) {
            copy(p.add(head), r);
            record.parameters[1] = p as usize + head;
        }
        let saved = p.cast::<Saved>();
        saved.write(Saved { owners: AtomicUsize::new(1), record });
        saved
    }
}
unsafe fn share(p: *mut Saved) -> *mut Saved {
    if !p.is_null() {
        // SAFETY: quem chama tem uma parte dela.
        unsafe { (*p).owners.fetch_add(1, Ordering::Relaxed) };
    }
    p
}
unsafe fn release(p: *mut Saved) {
    // SAFETY: idem; a última parte destrói o objeto.
    unsafe {
        if !p.is_null() && (*p).owners.fetch_sub(1, Ordering::AcqRel) == 1 {
            if is_cxx(&(*p).record) {
                destroy(&(*p).record);
            }
            free(p.cast());
        }
    }
}

#[unsafe(export_name = "?__ExceptionPtrCreate@@YAXPEAX@Z")]
pub unsafe extern "C" fn pointer_create(p: *mut Pointer) {
    // SAFETY: contrato entre o compilador e a biblioteca, nesta e nas próximas.
    unsafe { p.write(Pointer { saved: null_mut(), other: 0 }) }
}
#[unsafe(export_name = "?__ExceptionPtrDestroy@@YAXPEAX@Z")]
pub unsafe extern "C" fn pointer_destroy(p: *mut Pointer) {
    // SAFETY: idem.
    unsafe { release((*p).saved) }
}
#[unsafe(export_name = "?__ExceptionPtrCopy@@YAXPEAXPEBX@Z")]
pub unsafe extern "C" fn pointer_copy(p: *mut Pointer, from: *const Pointer) {
    // SAFETY: idem.
    unsafe { p.write(Pointer { saved: share((*from).saved), other: 0 }) }
}
#[unsafe(export_name = "?__ExceptionPtrAssign@@YAXPEAXPEBX@Z")]
pub unsafe extern "C" fn pointer_assign(p: *mut Pointer, from: *const Pointer) {
    // SAFETY: idem.
    unsafe {
        let new = share((*from).saved);
        release(core::mem::replace(&mut (*p).saved, new));
    }
}
#[unsafe(export_name = "?__ExceptionPtrToBool@@YA_NPEBX@Z")]
pub unsafe extern "C" fn pointer_to_bool(p: *const Pointer) -> bool {
    // SAFETY: idem.
    unsafe { !(*p).saved.is_null() }
}
#[unsafe(export_name = "?__ExceptionPtrCompare@@YA_NPEBX0@Z")]
pub unsafe extern "C" fn pointer_compare(a: *const Pointer, b: *const Pointer) -> bool {
    // SAFETY: idem.
    unsafe { (*a).saved == (*b).saved }
}
#[unsafe(export_name = "?__ExceptionPtrSwap@@YAXPEAX0@Z")]
pub unsafe extern "C" fn pointer_swap(a: *mut Pointer, b: *mut Pointer) {
    // SAFETY: idem.
    unsafe { core::ptr::swap(a, b) }
}
/// A exceção do `catch` em execução; nulo fora de um.
#[unsafe(export_name = "?__ExceptionPtrCurrentException@@YAXPEAX@Z")]
pub unsafe extern "C" fn pointer_current(p: *mut Pointer) {
    // SAFETY: idem; o registro ainda está na pilha.
    unsafe {
        let r = cxx::__current_exception().read();
        p.write(Pointer { saved: if r.is_null() { null_mut() } else { save(&*r) }, other: 0 });
    }
}
/// `make_exception_ptr`.
#[unsafe(export_name = "?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z")]
pub unsafe extern "C" fn pointer_make(p: *mut Pointer, object: usize, info: usize) {
    // SAFETY: idem.
    unsafe { p.write(Pointer { saved: save(&cxx::record_of(object, info)), other: 0 }) }
}
#[unsafe(export_name = "?__ExceptionPtrRethrow@@YAXPEBX@Z")]
pub unsafe extern "C" fn pointer_rethrow(p: *const Pointer) -> ! {
    /// Objetos maiores vão para memória que não volta.
    const ROOM: usize = 32;
    // SAFETY: idem. Quem pega a exceção destrói o objeto, então ela leva outra cópia, que
    // fica nesta pilha até o `catch` terminar.
    unsafe {
        if (*p).saved.is_null() {
            rtti::throw(&raw const rtti::fusao_bad_exception, c"bad exception".as_ptr().cast());
        }
        let mut r = (*(*p).saved).record.clone();
        let mut room = [0u128; ROOM];
        if is_cxx(&r) {
            let at = if size(&r) <= size_of_val(&room) { room.as_mut_ptr().cast() } else { malloc(size(&r)) };
            if at.is_null() {
                cxx::terminate();
            }
            copy(at, &r);
            r.parameters[1] = at as usize;
        }
        cxx::raise(&r)
    }
}

// ---- travas, condições e threads ----

const SUCCESS: i32 = 0;
const TIMED_OUT: i32 = 2;
const BUSY: i32 = 3;
const FAILED: i32 = 4;

/// `_Mtx_internal_imp_t`, na forma que os programas novos criam sem chamar a biblioteca.
#[repr(C)]
pub struct Mutex {
    kind: i32,
    unused: usize,
    lock: usize,
    rest: [usize; 6],
    owner: u32,
    count: i32,
}
const _: () = assert!(size_of::<Mutex>() == 80);
const RECURSIVE: i32 = 0x100;
const NOBODY: u32 = u32::MAX;
fn me() -> u32 {
    // SAFETY: sem argumentos.
    unsafe { k32::GetCurrentThreadId() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Mtx_init_in_situ(m: *mut Mutex, kind: i32) {
    // SAFETY: contrato da biblioteca, nesta e nas próximas.
    unsafe { m.write(Mutex { kind, unused: 0, lock: 0, rest: [0; 6], owner: NOBODY, count: 0 }) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_destroy_in_situ(_: *mut Mutex) {}
unsafe fn acquire(m: *mut Mutex, wait: bool) -> i32 {
    // SAFETY: idem. Só a própria thread grava o seu número em `owner`.
    unsafe {
        if (&raw const (*m).owner).read_volatile() == me() {
            if (*m).kind & RECURSIVE == 0 {
                return BUSY;
            }
            (*m).count += 1;
            return SUCCESS;
        }
        let lock = &raw mut (*m).lock;
        if wait {
            k32::AcquireSRWLockExclusive(lock);
        } else if k32::TryAcquireSRWLockExclusive(lock) == 0 {
            return BUSY;
        }
        (*m).owner = me();
        (*m).count = 1;
    }
    SUCCESS
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Mtx_lock(m: *mut Mutex) -> i32 {
    // SAFETY: idem.
    unsafe { acquire(m, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Mtx_trylock(m: *mut Mutex) -> i32 {
    // SAFETY: idem.
    unsafe { acquire(m, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Mtx_unlock(m: *mut Mutex) -> i32 {
    // SAFETY: idem; só o dono chega aqui.
    unsafe {
        (*m).count -= 1;
        if (*m).count == 0 {
            (*m).owner = NOBODY;
            k32::ReleaseSRWLockExclusive(&raw mut (*m).lock);
        }
    }
    SUCCESS
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Mtx_current_owns(m: *mut Mutex) -> i32 {
    // SAFETY: idem.
    unsafe { ((*m).count != 0 && (*m).owner == me()).into() }
}

/// `_Cnd_internal_imp_t`: a condição vem depois de um campo sem uso.
#[repr(C)]
pub struct Condition {
    unused: usize,
    condition: usize,
    rest: [usize; 7],
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_init_in_situ(c: *mut Condition) {
    // SAFETY: idem.
    unsafe { c.write(Condition { unused: 0, condition: 0, rest: [0; 7] }) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_destroy_in_situ(_: *mut Condition) {}
unsafe fn wait(c: *mut Condition, m: *mut Mutex, ms: u32) -> i32 {
    // SAFETY: idem; a trava é desta thread e volta a ser depois da espera.
    unsafe {
        let count = core::mem::replace(&mut (*m).count, 0);
        (*m).owner = NOBODY;
        let ok = k32::SleepConditionVariableSRW(&raw mut (*c).condition, &raw mut (*m).lock, ms, 0);
        (*m).owner = me();
        (*m).count = count;
        if ok != 0 { SUCCESS } else { TIMED_OUT }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_wait(c: *mut Condition, m: *mut Mutex) -> i32 {
    // SAFETY: idem.
    unsafe { wait(c, m, u32::MAX) }
}
/// Espera por no máximo `ms`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_timedwait_for_unchecked(c: *mut Condition, m: *mut Mutex, ms: u32) -> i32 {
    // SAFETY: idem.
    unsafe { wait(c, m, ms) }
}
/// Hora absoluta em segundos e nanossegundos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_timedwait(c: *mut Condition, m: *mut Mutex, until: *const [i64; 2]) -> i32 {
    // SAFETY: idem.
    unsafe { wait(c, m, left(until)) }
}
/// Milissegundos que faltam para `until`, arredondados para cima.
unsafe fn left(until: *const [i64; 2]) -> u32 {
    let mut now = 0;
    // SAFETY: idem; a segunda parte tem 32 bits.
    unsafe {
        k32::GetSystemTimeAsFileTime(&mut now);
        let [s, ns] = until.read();
        let until = s.saturating_mul(1000).saturating_add((i64::from(ns as i32) + 999_999) / 1_000_000);
        let now = (now / 10_000) as i64 - 11_644_473_600_000;
        until.saturating_sub(now).clamp(0, i64::from(u32::MAX - 1)) as u32
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_signal(c: *mut Condition) -> i32 {
    // SAFETY: idem.
    unsafe { k32::WakeConditionVariable(&raw mut (*c).condition) };
    SUCCESS
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Cnd_broadcast(c: *mut Condition) -> i32 {
    // SAFETY: idem.
    unsafe { k32::WakeAllConditionVariable(&raw mut (*c).condition) };
    SUCCESS
}
/// Nenhuma condição fica registrada para o fim da thread: quem registraria não existe.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_do_broadcast_at_thread_exit() {}

/// `_Thrd_t`: handle e número.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Thread {
    handle: u64,
    id: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_id() -> u32 {
    me()
}
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_yield() {
    // SAFETY: sem argumentos.
    unsafe { k32::SwitchToThread() };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thrd_sleep(until: *const [i64; 2]) {
    // SAFETY: contrato da função.
    unsafe { k32::Sleep(left(until)) }
}
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_hardware_concurrency() -> u32 {
    // SAFETY: chamada simples.
    unsafe { k32::GetActiveProcessorCount(0xffff) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thrd_join(t: Thread, code: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let mut r = 0;
        if k32::WaitForSingleObject(t.handle, u32::MAX) != 0 || k32::GetExitCodeThread(t.handle, &mut r) == 0 {
            return FAILED;
        }
        if !code.is_null() {
            code.write(r as i32);
        }
        _Thrd_detach(t)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_detach(t: Thread) -> i32 {
    // SAFETY: handle do programa.
    if unsafe { k32::CloseHandle(t.handle) } != 0 { SUCCESS } else { FAILED }
}
#[unsafe(no_mangle)]
pub extern "C" fn _Query_perf_counter() -> i64 {
    let mut v = 0;
    // SAFETY: variável local.
    unsafe { k32::QueryPerformanceCounter(&mut v) };
    v
}
#[unsafe(no_mangle)]
pub extern "C" fn _Query_perf_frequency() -> i64 {
    let mut v = 0;
    // SAFETY: idem.
    unsafe { k32::QueryPerformanceFrequency(&mut v) };
    v
}
/// Hora em unidades de 100 ns desde 1970.
#[unsafe(no_mangle)]
pub extern "C" fn _Xtime_get_ticks() -> i64 {
    let mut now = 0;
    // SAFETY: idem.
    unsafe { k32::GetSystemTimeAsFileTime(&mut now) };
    now as i64 - 116_444_736_000_000_000
}
