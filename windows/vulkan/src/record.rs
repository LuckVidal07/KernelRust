//! Gravação de comandos: fica toda deste lado até o fim, e segue de uma vez.

use crate::calls::{Ids, ask, send, with};
use crate::result;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ptr::null_mut;
use venus::codec::{self, Command, Names};
use venus::table;

/// O que está por trás de um `VkCommandBuffer`.
#[repr(C)]
pub struct CommandBuffer {
    id: u64,
    secondary: bool,
    commands: Vec<u8>,
}

/// Grava um comando. O primeiro argumento é o `VkCommandBuffer`, que o Vulkan proíbe usar em
/// duas threads ao mesmo tempo.
pub unsafe fn record(c: &Command, args: &[u64]) {
    // SAFETY: garantido por quem chama. A conversão só lê o identificador, fora de `commands`.
    unsafe {
        let buffer = args[0] as *mut CommandBuffer;
        codec::request(c, args, false, &Ids, &mut *(&raw mut (*buffer).commands));
    }
}

#[repr(C)]
pub struct AllocateInfo {
    kind: u32,
    next: u64,
    pool: u64,
    level: u32,
    count: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateCommandBuffers(
    device: u64,
    info: *const AllocateInfo,
    out: *mut *mut CommandBuffer,
) -> i32 {
    // SAFETY: contrato do Vulkan: `out` tem lugar para `count` ponteiros.
    unsafe {
        let AllocateInfo { pool, level, count, .. } = info.read();
        let new = || CommandBuffer { id: Ids.fresh(), secondary: level != 0, commands: Vec::new() };
        let all: Vec<*mut CommandBuffer> = (0..count).map(|_| Box::into_raw(Box::new(new()))).collect();
        out.copy_from_nonoverlapping(all.as_ptr(), all.len());
        let r = ask(&table::ALLOCATE_COMMAND_BUFFERS, &[device, info as u64, out as u64]) as i32;
        if r == result::SUCCESS {
            with(|s| s.iter_mut().for_each(|s| s.pools.entry(pool).or_default().extend(&all)));
        } else {
            all.into_iter().enumerate().for_each(|(i, b)| {
                drop(Box::from_raw(b));
                out.add(i).write(null_mut());
            });
        }
        r
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFreeCommandBuffers(
    device: u64,
    pool: u64,
    count: u32,
    list: *const *mut CommandBuffer,
) {
    if count == 0 {
        return;
    }
    // SAFETY: contrato do Vulkan: `count` ponteiros, cada um nulo ou reservado neste grupo.
    unsafe {
        send(&table::FREE_COMMAND_BUFFERS, &[device, pool, count.into(), list as u64]);
        let freed = core::slice::from_raw_parts(list, count as usize);
        with(|s| {
            if let Some(all) = s.as_mut().and_then(|s| s.pools.get_mut(&pool)) {
                all.retain(|b| !freed.contains(b));
            }
        });
        freed.iter().filter(|b| !b.is_null()).for_each(|&b| drop(Box::from_raw(b)));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyCommandPool(device: u64, pool: u64, _: u64) {
    // SAFETY: contrato do Vulkan: ninguém mais usa os comandos deste grupo.
    unsafe {
        send(&table::DESTROY_COMMAND_POOL, &[device, pool, 0]);
        let all = with(|s| s.as_mut().and_then(|s| s.pools.remove(&pool)));
        all.unwrap_or_default().into_iter().for_each(|b| drop(Box::from_raw(b)));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBeginCommandBuffer(buffer: *mut CommandBuffer, info: *const [u64; 4]) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        (*buffer).commands.clear();
        let mut info = info.read();
        // A herança só vale nos secundários.
        if !(*buffer).secondary {
            info[3] = 0;
        }
        record(&table::BEGIN_COMMAND_BUFFER, &[buffer as u64, info.as_ptr() as u64]);
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEndCommandBuffer(buffer: *mut CommandBuffer) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        record(&table::END_COMMAND_BUFFER, &[buffer as u64]);
        let commands = &mut (*buffer).commands;
        with(|s| s.iter_mut().for_each(|s| s.append(commands)));
        commands.clear();
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetCommandBuffer(buffer: *mut CommandBuffer, flags: u32) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        (*buffer).commands.clear();
        send(&table::RESET_COMMAND_BUFFER, &[buffer as u64, flags.into()]);
    }
    result::SUCCESS
}
