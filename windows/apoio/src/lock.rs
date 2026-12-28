//! Travas entre threads, no formato público de CRITICAL_SECTION. Falam direto com o
//! kernel, para servirem também à `ntdll` antes de qualquer DLL estar ligada.

use crate::teb;
use core::arch::asm;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use ntabi::{Call, status, teb as teb_at};

fn call(n: Call, a: u64, b: u64, c: u64, d: u64) -> u32 {
    let s: u64;
    // SAFETY: as duas chamadas usadas só leem a memória indicada, e o kernel a confere.
    unsafe {
        asm!("syscall", inlateout("rax") n as u64 => s, in("r10") a, in("rdx") b, in("r8") c, in("r9") d,
             lateout("rcx") _, lateout("r11") _, options(nostack))
    };
    s as u32
}

/// Dorme enquanto os `size` bytes em `at` forem iguais aos de `expected`. `deadline` tem
/// o formato de `NtDelayExecution`; nulo é sem prazo. Pode acordar à toa.
pub fn wait_on_address(at: *const u8, expected: *const u8, size: usize, deadline: *const i64) -> u32 {
    call(Call::WaitOnAddress, at as u64, expected as u64, size as u64, deadline as u64)
}

pub fn wake_address(at: *const u8, all: bool) {
    call(Call::WakeByAddress, at as u64, all.into(), 0, 0);
}

const FREE: i32 = -1;
const HELD: i32 = 0;
/// Presa, e talvez alguém esteja dormindo à espera dela.
const CONTENDED: i32 = 1;

/// CRITICAL_SECTION: recursiva, sem justiça entre as threads.
#[repr(C)]
pub struct Section {
    /// Endereço de um RTL_CRITICAL_SECTION_DEBUG, zero se não houver.
    pub debug: usize,
    state: AtomicI32,
    recursion: UnsafeCell<i32>,
    owner: AtomicU64,
    semaphore: usize,
    spin: usize,
}
// SAFETY: `recursion` só é usado pela thread dona.
unsafe impl Sync for Section {}

impl Default for Section {
    fn default() -> Self {
        Self::new()
    }
}

impl Section {
    pub const fn new() -> Self {
        Self {
            debug: 0,
            state: AtomicI32::new(FREE),
            recursion: UnsafeCell::new(0),
            owner: AtomicU64::new(0),
            semaphore: 0,
            spin: 0,
        }
    }

    fn enter(&self, wait: bool) -> bool {
        let me = teb(teb_at::THREAD_ID) as u64;
        if self.owner.load(Ordering::Relaxed) != me {
            if self.state.compare_exchange(FREE, HELD, Ordering::Acquire, Ordering::Relaxed).is_err() {
                if !wait {
                    return false;
                }
                let held = CONTENDED;
                while self.state.swap(CONTENDED, Ordering::Acquire) != FREE {
                    wait_on_address(self.state.as_ptr().cast(), (&raw const held).cast(), 4, core::ptr::null());
                }
            }
            self.owner.store(me, Ordering::Relaxed);
        }
        // SAFETY: esta thread é a dona.
        unsafe { *self.recursion.get() += 1 };
        true
    }

    pub fn acquire(&self) {
        self.enter(true);
    }
    pub fn try_acquire(&self) -> bool {
        self.enter(false)
    }
    pub fn release(&self) {
        // SAFETY: contrato da API: só a dona solta.
        let left = unsafe {
            *self.recursion.get() -= 1;
            *self.recursion.get()
        };
        if left == 0 {
            self.owner.store(0, Ordering::Relaxed);
            if self.state.swap(FREE, Ordering::Release) == CONTENDED {
                wake_address(self.state.as_ptr().cast(), false);
            }
        }
    }

    pub fn lock(&self) -> Guard<'_> {
        self.acquire();
        Guard(self)
    }

    /// Executa `f` com a trava solta, mesmo se a thread a tiver pedido várias vezes.
    pub fn unlocked<R>(&self, f: impl FnOnce() -> R) -> R {
        // SAFETY: só a dona passa daqui.
        let depth = if self.owner.load(Ordering::Relaxed) == teb(teb_at::THREAD_ID) as u64 {
            unsafe { *self.recursion.get() }
        } else {
            0
        };
        (0..depth).for_each(|_| self.release());
        let r = f();
        (0..depth).for_each(|_| self.acquire());
        r
    }
}

pub struct Guard<'a>(&'a Section);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// Prazo em milissegundos no formato do kernel; `u32::MAX` é sem prazo.
pub struct Deadline(i64);
impl Deadline {
    pub fn new(ms: u32) -> Self {
        // Negativo = duração, em unidades de 100 ns.
        Self(if ms == u32::MAX { 0 } else { -(i64::from(ms) * 10_000) })
    }
    /// `infinite` diferencia o prazo zero da falta de prazo.
    pub fn ptr(&self, ms: u32) -> *const i64 {
        if ms == u32::MAX { core::ptr::null() } else { &self.0 }
    }
}

/// SRWLOCK: bit 0 = exclusiva, bit 1 = alguém espera, demais = número de leitores.
pub struct Shared;
const EXCLUSIVE: u64 = 1;
const WAITERS: u64 = 2;
const READER: u64 = 4;

impl Shared {
    pub fn try_exclusive(l: &AtomicU64) -> bool {
        let v = l.load(Ordering::Relaxed);
        v & !WAITERS == 0 && l.compare_exchange(v, v | EXCLUSIVE, Ordering::Acquire, Ordering::Relaxed).is_ok()
    }
    pub fn try_shared(l: &AtomicU64) -> bool {
        l.try_update(Ordering::Acquire, Ordering::Relaxed, |v| (v & EXCLUSIVE == 0).then_some(v + READER)).is_ok()
    }
    fn wait(l: &AtomicU64, attempt: fn(&AtomicU64) -> bool, busy: fn(u64) -> bool) {
        while !attempt(l) {
            let v = l.load(Ordering::Relaxed);
            if !busy(v) {
                continue;
            }
            let marked = v | WAITERS;
            if v == marked || l.compare_exchange(v, marked, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                wait_on_address(l.as_ptr().cast(), (&raw const marked).cast(), 8, core::ptr::null());
            }
        }
    }
    pub fn exclusive(l: &AtomicU64) {
        Self::wait(l, Self::try_exclusive, |v| v & !WAITERS != 0);
    }
    pub fn shared(l: &AtomicU64) {
        Self::wait(l, Self::try_shared, |v| v & EXCLUSIVE != 0);
    }
    pub fn release_exclusive(l: &AtomicU64) {
        if l.swap(0, Ordering::Release) & WAITERS != 0 {
            wake_address(l.as_ptr().cast(), true);
        }
    }
    pub fn release_shared(l: &AtomicU64) {
        if l.fetch_sub(READER, Ordering::Release) == READER | WAITERS
            && l.compare_exchange(WAITERS, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok()
        {
            wake_address(l.as_ptr().cast(), true);
        }
    }
}

/// CONDITION_VARIABLE: um contador de avisos. Quem espera dorme até ele mudar.
/// Devolve `false` se o prazo acabou.
pub fn wait_condition(cv: &AtomicU64, ms: u32, unlock: impl FnOnce(), lock: impl FnOnce()) -> bool {
    let seen = cv.load(Ordering::Relaxed);
    unlock();
    let deadline = Deadline::new(ms);
    let s = wait_on_address(cv.as_ptr().cast(), (&raw const seen).cast(), 8, deadline.ptr(ms));
    lock();
    s != status::TIMEOUT
}
pub fn notify_condition(cv: &AtomicU64, all: bool) {
    cv.fetch_add(1, Ordering::Relaxed);
    wake_address(cv.as_ptr().cast(), all);
}
