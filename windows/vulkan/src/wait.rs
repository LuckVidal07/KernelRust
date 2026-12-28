//! Esperas. O protocolo não as transporta, porque prenderiam o hospedeiro: aqui, o processo
//! pergunta até a resposta mudar.

use crate::calls::{ask, send};
use crate::device::{Device, Queue};
use crate::{QueryPerformanceCounter, QueryPerformanceFrequency, SwitchToThread, result};
use venus::table;

pub fn now_ns() -> u64 {
    let (mut count, mut frequency) = (0, 0);
    // SAFETY: as duas só gravam no endereço dado.
    unsafe {
        QueryPerformanceCounter(&mut count);
        QueryPerformanceFrequency(&mut frequency);
    }
    (u128::from(count) * 1_000_000_000 / u128::from(frequency.max(1))) as u64
}

/// Repete `check` até que dê outra coisa além de `NOT_READY`.
fn wait(timeout: u64, mut check: impl FnMut() -> i32) -> i32 {
    let start = now_ns();
    loop {
        match check() {
            result::NOT_READY if now_ns().saturating_sub(start) >= timeout => return result::TIMEOUT,
            // SAFETY: chamada simples.
            result::NOT_READY => _ = unsafe { SwitchToThread() },
            r => return r,
        }
    }
}

/// Junta os estados de vários objetos em um: basta um pronto, ou é preciso que todos estejam.
fn combine(count: usize, all: bool, mut one: impl FnMut(usize) -> i32) -> i32 {
    for i in 0..count {
        match one(i) {
            result::SUCCESS if !all => return result::SUCCESS,
            result::NOT_READY if all => return result::NOT_READY,
            result::SUCCESS | result::NOT_READY => {}
            error => return error,
        }
    }
    if all { result::SUCCESS } else { result::NOT_READY }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkWaitForFences(
    device: u64,
    count: u32,
    fences: *const u64,
    all: u32,
    timeout: u64,
) -> i32 {
    wait(timeout, || {
        combine(count as usize, all != 0, |i| {
            // SAFETY: contrato do Vulkan: `count` avisos em `fences`.
            unsafe { ask(&table::GET_FENCE_STATUS, &[device, *fences.add(i)]) as i32 }
        })
    })
}

#[repr(C)]
pub struct SemaphoreWaitInfo {
    kind: u32,
    next: u64,
    flags: u32,
    count: u32,
    semaphores: *const u64,
    values: *const u64,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkWaitSemaphores(device: u64, info: *const SemaphoreWaitInfo, timeout: u64) -> i32 {
    const ANY: u32 = 1;
    // SAFETY: contrato do Vulkan: `count` semáforos e valores.
    unsafe {
        let info = &*info;
        wait(timeout, || {
            combine(info.count as usize, info.flags & ANY == 0, |i| {
                let mut value = 0u64;
                let args = [device, *info.semaphores.add(i), &raw mut value as u64];
                match ask(&table::GET_SEMAPHORE_COUNTER_VALUE, &args) as i32 {
                    result::SUCCESS if value < *info.values.add(i) => result::NOT_READY,
                    r => r,
                }
            })
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueWaitIdle(queue: *const Queue) -> i32 {
    // `VkFenceCreateInfo` sem opções.
    let info = [8u64, 0, 0];
    let mut fence = 0u64;
    // SAFETY: contrato do Vulkan, e estruturas próprias.
    unsafe {
        let device = (*queue).device as u64;
        let r = ask(&table::CREATE_FENCE, &[device, info.as_ptr() as u64, 0, &raw mut fence as u64]) as i32;
        if r != result::SUCCESS {
            return r;
        }
        let r = match ask(&table::QUEUE_SUBMIT, &[queue as u64, 0, 0, fence]) as i32 {
            result::SUCCESS => vkWaitForFences(device, 1, &fence, 1, u64::MAX),
            r => r,
        };
        send(&table::DESTROY_FENCE, &[device, fence, 0]);
        r
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDeviceWaitIdle(device: *const Device) -> i32 {
    // SAFETY: contrato do Vulkan.
    let queues = unsafe { &(*device).queues };
    // SAFETY: idem.
    queues.iter().map(|q| unsafe { vkQueueWaitIdle(&raw const **q) }).find(|&r| r != 0).unwrap_or(result::SUCCESS)
}
