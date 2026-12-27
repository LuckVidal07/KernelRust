//! Início e fim das threads, com seus dados locais: TLS de cada módulo e FLS.

use crate::loader::{self, LOADER, MAX_MODULES};
use crate::*;
use apoio::Global;
use core::ptr::null_mut;
use ntabi::CURRENT_THREAD;

/// Uma por thread. A lista é protegida por `LOADER`.
#[repr(C)]
pub struct Block {
    /// O TEB aponta para cá: a posição de cada módulo é o seu índice TLS.
    pub tls: [*mut u8; MAX_MODULES],
    teb: *mut u8,
    next: *mut Block,
}
static BLOCKS: Global<*mut Block> = Global::new(null_mut());

/// Percorre os blocos de todas as threads. Só com `LOADER` presa.
pub fn blocks() -> impl Iterator<Item = *mut Block> {
    // SAFETY: a trava garante que a lista não muda.
    let mut at = unsafe { *BLOCKS.get() };
    core::iter::from_fn(move || {
        let b = at;
        if b.is_null() {
            return None;
        }
        // SAFETY: idem.
        at = unsafe { (*b).next };
        Some(b)
    })
}

/// Cria o bloco da thread atual, ainda sem dados. Só com `LOADER` presa.
pub fn create_block() -> *mut Block {
    let b = heap::RtlAllocateHeap(0, 8, size_of::<Block>()).cast::<Block>();
    if !b.is_null() {
        let own = teb(teb_at::SELF) as *mut u8;
        // SAFETY: bloco novo e zerado; o TEB é desta thread.
        unsafe {
            (*b).teb = own;
            (*b).next = *BLOCKS.get();
            *BLOCKS.get() = b;
            own.add(teb_at::TLS_VECTOR).cast::<*mut Block>().write(b);
        }
    }
    b
}

unsafe fn destroy_block() {
    let own = teb(teb_at::TLS_VECTOR) as *mut Block;
    // SAFETY: `LOADER` presa; ninguém mais usa o bloco desta thread.
    unsafe {
        let mut link = BLOCKS.ptr();
        while !(*link).is_null() && *link != own {
            link = &raw mut (**link).next;
        }
        if !(*link).is_null() {
            *link = (*own).next;
        }
        for p in (*own).tls {
            heap::RtlFreeHeap(0, 0, p);
        }
        heap::RtlFreeHeap(0, 0, own.cast());
        (teb(teb_at::SELF) as *mut u8).add(teb_at::TLS_VECTOR).cast::<usize>().write(0);
    }
}

/// Caminho de toda thread criada pelo programa.
pub unsafe fn run(start: usize, argument: usize) -> ! {
    {
        let _guard = LOADER.lock();
        // SAFETY: trava presa.
        if create_block().is_null() || unsafe { loader::thread_tls() }.is_err() {
            // SAFETY: encerra só esta thread.
            unsafe { NtTerminateThread(CURRENT_THREAD, status::NO_MEMORY) };
        }
        loader::notify_thread(loader::THREAD_ATTACH);
    }
    // SAFETY: função indicada pelo programa.
    let code = unsafe {
        let f: unsafe extern "system" fn(usize) -> u32 = core::mem::transmute(start);
        f(argument)
    };
    RtlExitUserThread(code)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserThread(code: u32) -> ! {
    let guard = LOADER.lock();
    // A última thread leva o processo junto, com os avisos de fim de processo.
    if blocks().count() <= 1 {
        RtlExitUserProcess(code);
    }
    finish_fls();
    loader::notify_thread(loader::THREAD_DETACH);
    // SAFETY: a thread não volta a usar seus dados locais.
    unsafe { destroy_block() };
    drop(guard);
    // SAFETY: encerra a própria thread.
    unsafe { NtTerminateThread(CURRENT_THREAD, code) };
    apoio::fail_fast()
}

/// Zera um campo do TEB de todas as threads.
#[unsafe(no_mangle)]
pub extern "system" fn FusaoClearTebField(offset: usize) {
    let _guard = LOADER.lock();
    for b in blocks() {
        // SAFETY: o TEB existe enquanto o bloco estiver na lista.
        unsafe { (*b).teb.add(offset).cast::<usize>().write(0) };
    }
}

// ---- FLS: como TLS, com uma função de limpeza no fim de cada thread ----

const SLOTS: usize = teb_at::FLS_SLOTS;
type Cleanup = unsafe extern "system" fn(usize);

#[derive(Clone, Copy)]
struct Slot {
    used: bool,
    cleanup: Option<Cleanup>,
}
static FLS: Global<[Slot; SLOTS]> = Global::new([Slot { used: false, cleanup: None }; SLOTS]);

fn field(b: *mut u8, i: usize) -> *mut usize {
    b.wrapping_add(teb_at::FLS + i * 8).cast()
}
fn own(i: u32) -> Option<*mut usize> {
    ((i as usize) < SLOTS).then(|| field(teb(teb_at::SELF) as *mut u8, i as usize))
}

/// Chama a limpeza dos valores da thread atual. Só com `LOADER` presa.
pub fn finish_fls() {
    for i in 0..SLOTS {
        // SAFETY: trava presa; a cópia acaba com a referência antes da chamada.
        let slot = unsafe { FLS.get()[i] };
        let Some(p) = own(i as u32) else { continue };
        // SAFETY: posição no TEB desta thread; função registrada pelo programa.
        unsafe {
            let v = p.replace(0);
            if let (Some(f), true, 1..) = (slot.cleanup, slot.used, v) {
                f(v);
            }
        }
    }
}

/// `u32::MAX` se não houver posição livre.
#[unsafe(no_mangle)]
pub extern "system" fn FusaoFlsAlloc(cleanup: Option<Cleanup>) -> u32 {
    let _guard = LOADER.lock();
    // SAFETY: trava presa.
    let slots = unsafe { FLS.get() };
    let Some(i) = slots.iter().position(|s| !s.used) else { return u32::MAX };
    slots[i] = Slot { used: true, cleanup };
    i as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn FusaoFlsFree(i: u32) -> i32 {
    let _guard = LOADER.lock();
    // SAFETY: trava presa.
    let Some(slot) = (unsafe { FLS.get().get_mut(i as usize) }).filter(|s| s.used) else { return 0 };
    let cleanup = core::mem::replace(slot, Slot { used: false, cleanup: None }).cleanup;
    for b in blocks() {
        // SAFETY: TEB vivo; função registrada pelo programa.
        unsafe {
            let v = field((*b).teb, i as usize).replace(0);
            if let (Some(f), 1..) = (cleanup, v) {
                f(v);
            }
        }
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn FusaoFlsField(i: u32) -> *mut usize {
    own(i).unwrap_or(null_mut())
}

/// Troca os valores FLS desta thread pelos de outra fibra. Uma posição liberada enquanto
/// uma fibra está parada não é limpa nela.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoSwapFls(save: *mut usize, load: *const usize) {
    let own = field(teb(teb_at::SELF) as *mut u8, 0);
    // SAFETY: três áreas distintas de `SLOTS` posições.
    unsafe {
        save.copy_from_nonoverlapping(own, SLOTS);
        own.copy_from_nonoverlapping(load, SLOTS);
    }
}
/// Limpa os valores de uma fibra que vai deixar de existir.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoFinishFls(values: *mut usize) {
    let _guard = LOADER.lock();
    let mut kept = [0; SLOTS];
    // SAFETY: contrato de quem chama; os valores desta thread voltam no fim.
    unsafe {
        FusaoSwapFls(kept.as_mut_ptr(), values);
        finish_fls();
        FusaoSwapFls(values, kept.as_ptr());
    }
}
