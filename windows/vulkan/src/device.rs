//! Dispositivo e filas.

use crate::calls::{Ids, ask, send, with};
use crate::instance::{LOCAL, Object};
use crate::result;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ptr::null_mut;
use venus::codec::Names;
use venus::table;

/// O que está por trás de um `VkQueue`.
#[repr(C)]
pub struct Queue {
    id: u64,
    pub device: *const Device,
    flags: u32,
    pub family: u32,
    index: u32,
    timeline: u32,
}

/// O que está por trás de um `VkDevice`.
#[repr(C)]
pub struct Device {
    id: u64,
    pub physical: *const Object,
    /// Cada uma em um lugar fixo, que o programa guarda.
    #[allow(clippy::vec_box)]
    pub queues: Vec<Box<Queue>>,
}

#[repr(C)]
pub struct DeviceInfo {
    kind: u32,
    next: u64,
    flags: u32,
    queue_count: u32,
    queues: *const QueueInfo,
    layer_count: u32,
    layers: u64,
    extension_count: u32,
    extensions: *const *const u8,
    features: u64,
}

#[repr(C)]
pub struct QueueInfo {
    kind: u32,
    next: u64,
    flags: u32,
    family: u32,
    count: u32,
    priorities: u64,
}

/// `VkDeviceQueueInfo2`.
#[repr(C)]
pub struct QueueInfo2 {
    kind: u32,
    next: u64,
    flags: u32,
    family: u32,
    index: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDevice(
    physical: *const Object,
    info: *const DeviceInfo,
    _: u64,
    out: *mut *mut Device,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let device = Box::into_raw(Box::new(Device { id: Ids.fresh(), physical, queues: Vec::new() }));
        out.write(device);
        // O hospedeiro não fica sabendo das extensões feitas aqui.
        let mut info = info.read();
        let names = (0..info.extension_count as usize).map(|i| *info.extensions.add(i));
        let local = |n: &*const u8| LOCAL.iter().any(|(l, _)| l.as_bytes() == apoio::cstr(*n));
        let names: Vec<*const u8> = names.filter(|n| !local(n)).collect();
        (info.extension_count, info.extensions) = (names.len() as u32, names.as_ptr());
        let r = ask(&table::CREATE_DEVICE, &[physical as u64, &raw const info as u64, 0, out as u64]) as i32;
        if r != result::SUCCESS {
            drop(Box::from_raw(device));
            out.write(null_mut());
            return r;
        }
        let wanted = core::slice::from_raw_parts(info.queues, info.queue_count as usize);
        for q in wanted {
            for index in 0..q.count {
                if !open_queue(device, q.flags, q.family, index) {
                    vkDestroyDevice(device, 0);
                    out.write(null_mut());
                    return result::TOO_MANY_OBJECTS;
                }
            }
        }
        result::SUCCESS
    }
}

/// Pede uma fila ao hospedeiro, com uma linha do tempo só dela.
unsafe fn open_queue(device: *mut Device, flags: u32, family: u32, index: u32) -> bool {
    /// `VkDeviceQueueTimelineInfoMESA`.
    #[repr(C)]
    struct Timeline {
        kind: u32,
        next: u64,
        number: u32,
    }
    let free = with(|s| {
        let s = s.as_mut()?;
        let n = s.timelines.trailing_ones();
        s.timelines |= 1u64.checked_shl(n)?;
        Some(n)
    });
    let Some(timeline) = free else { return false };
    let extra = Timeline { kind: 1_000_384_005, next: 0, number: timeline };
    let info = QueueInfo2 { kind: 1_000_145_003, next: &raw const extra as u64, flags, family, index };
    let queue = Box::new(Queue { id: Ids.fresh(), device, flags, family, index, timeline });
    let handle = &raw const *queue;
    // SAFETY: estruturas próprias, montadas como em C.
    unsafe {
        send(&table::GET_DEVICE_QUEUE2, &[device as u64, &raw const info as u64, &raw const handle as u64]);
        (*device).queues.push(queue);
    }
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDevice(device: *mut Device, _: u64) {
    if device.is_null() {
        return;
    }
    // SAFETY: contrato do Vulkan: ninguém mais usa o dispositivo.
    unsafe {
        send(&table::DESTROY_DEVICE, &[device as u64, 0]);
        let device = Box::from_raw(device);
        let used = device.queues.iter().fold(0, |bits, q| bits | 1u64 << q.timeline);
        with(|s| s.iter_mut().for_each(|s| s.timelines &= !used));
    }
}

unsafe fn find(device: *const Device, flags: u32, family: u32, index: u32) -> *const Queue {
    // SAFETY: garantido por quem chama.
    let queues = unsafe { &(*device).queues };
    let same = |q: &&Queue| (q.flags, q.family, q.index) == (flags, family, index);
    queues.iter().map(|q| &**q).find(same).map_or(core::ptr::null(), core::ptr::from_ref)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceQueue(device: *const Device, family: u32, index: u32, out: *mut *const Queue) {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(find(device, 0, family, index)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceQueue2(
    device: *const Device,
    info: *const QueueInfo2,
    out: *mut *const Queue,
) {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(find(device, (*info).flags, (*info).family, (*info).index)) }
}
