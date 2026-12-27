//! Pilhas de kernel dos processos.

use super::{alloc_frame, free_frame, map_page, unmap_page};
use crate::sync::Lock;
use alloc::vec::Vec;
use base::layout::{PAGE, TASK_STACK_SIZE, TASK_STACK_STRIDE, TASK_STACKS};

struct Slots {
    next: u64,
    free: Vec<u64>,
}
static SLOTS: Lock<Slots> = Lock::new(Slots { next: 0, free: Vec::new() });

/// A metade de baixo de cada vaga nunca é mapeada: um estouro causa falha.
pub struct KernelStack {
    slot: u64,
}

impl KernelStack {
    pub fn new() -> Option<Self> {
        let slot = {
            let mut s = SLOTS.lock();
            s.free.pop().unwrap_or_else(|| {
                s.next += 1;
                s.next - 1
            })
        };
        let stack = Self { slot };
        if super::stats().free_frames < 1024 {
            return None;
        }
        for off in (PAGE..=TASK_STACK_SIZE).step_by(PAGE as usize) {
            let f = alloc_frame()?;
            if map_page(stack.top() - off, f).is_err() {
                free_frame(f);
                return None; // `drop` devolve o que já foi mapeado
            }
        }
        Some(stack)
    }

    pub fn top(&self) -> u64 {
        TASK_STACKS + (self.slot + 1) * TASK_STACK_STRIDE
    }
}

impl Drop for KernelStack {
    fn drop(&mut self) {
        for off in (PAGE..=TASK_STACK_SIZE).step_by(PAGE as usize) {
            if let Some(f) = unmap_page(self.top() - off) {
                free_frame(f);
            }
        }
        SLOTS.lock().free.push(self.slot);
    }
}
