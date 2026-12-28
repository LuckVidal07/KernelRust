//! Trava que também desliga interrupções, para poder ser usada tanto no código
//! comum quanto nos tratadores de interrupção.

use crate::arch::{cpu, timer};
use crate::process;
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub struct Lock<T> {
    held: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: o acesso ao valor é sempre exclusivo, protegido por `held`.
unsafe impl<T: Send> Sync for Lock<T> {}

pub struct Guard<'a, T> {
    lock: &'a Lock<T>,
    irq: bool,
}

/// Exclusão para operações longas: quem encontra ocupado cede a vez, e as
/// interrupções continuam ligadas ou não como estavam. Não use em interrupções.
pub struct Mutex<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: o acesso ao valor é sempre exclusivo, protegido por `busy`.
unsafe impl<T: Send> Sync for Mutex<T> {}

pub struct MutexGuard<'a, T>(&'a Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self { busy: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> MutexGuard<'_, T> {
        while self.busy.swap(true, Ordering::Acquire) {
            // O dono é outra tarefa, sempre pronta para rodar.
            assert!(process::yield_now(), "trava pedida duas vezes pela mesma tarefa");
        }
        MutexGuard(self)
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: a existência do guarda garante exclusividade.
        unsafe { &*self.0.value.get() }
    }
}
impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: a existência do guarda garante exclusividade.
        unsafe { &mut *self.0.value.get() }
    }
}
impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

impl<T> Lock<T> {
    pub const fn new(value: T) -> Self {
        Self { held: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        let irq = cpu::disable_interrupts();
        while self.held.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        Guard { lock: self, irq }
    }

    /// Abre a trava à força. Só para o caminho de pânico, que nunca retorna.
    ///
    /// # Safety
    /// Quem segurava a trava não pode voltar a executar.
    pub unsafe fn force_unlock(&self) {
        self.held.store(false, Ordering::Release);
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: a existência do Guard garante exclusividade.
        unsafe { &*self.lock.value.get() }
    }
}
impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: a existência do Guard garante exclusividade.
        unsafe { &mut *self.lock.value.get() }
    }
}
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.lock.held.store(false, Ordering::Release);
        if self.irq {
            cpu::enable_interrupts();
        }
    }
}

/// Espera `done` por até `ticks`, com o relógio andando e cedendo a vez a cada tique.
pub fn wait(ticks: u64, mut done: impl FnMut() -> bool) -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let irq = cpu::disable_interrupts();
    cpu::enable_interrupts();
    let limit = timer::ticks() + ticks;
    let ok = loop {
        if done() {
            break true;
        }
        let now = timer::ticks();
        if now >= limit {
            // Outra tarefa pode ter usado todo esse tempo.
            break done();
        }
        core::hint::spin_loop();
        if LAST.load(Ordering::Relaxed) != now {
            process::yield_now();
            LAST.store(timer::ticks(), Ordering::Relaxed);
        }
    };
    if !irq {
        cpu::disable_interrupts();
    }
    ok
}
