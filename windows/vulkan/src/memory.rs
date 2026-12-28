//! Memória da placa, e a parte dela que o programa enxerga.

use crate::calls::{ask, send, with};
use crate::kernel::Area;
use crate::result;
use venus::table;

pub struct Memory {
    size: u64,
    /// Fica pronta até a memória ser liberada, porque muitos programas pedem e devolvem o
    /// acesso a cada quadro.
    area: Option<Area>,
    mapped: bool,
}

#[repr(C)]
pub struct AllocateInfo {
    kind: u32,
    next: u64,
    size: u64,
    index: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateMemory(
    device: u64,
    info: *const AllocateInfo,
    _: u64,
    out: *mut u64,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let r = ask(&table::ALLOCATE_MEMORY, &[device, info as u64, 0, out as u64]) as i32;
        if r == result::SUCCESS {
            let new = Memory { size: (*info).size, area: None, mapped: false };
            with(|s| s.as_mut().map(|s| s.memories.insert(*out, new)));
        }
        r
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFreeMemory(device: u64, memory: u64, _: u64) {
    // A área é devolvida antes que o hospedeiro libere a memória.
    drop(with(|s| s.as_mut().and_then(|s| s.memories.remove(&memory))));
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::FREE_MEMORY, &[device, memory, 0]) };
}

fn map(memory: u64, offset: u64) -> Result<u64, i32> {
    with(|s| {
        let s = s.as_mut().ok_or(result::DEVICE_LOST)?;
        let m = s.memories.get(&memory).ok_or(result::MEMORY_MAP_FAILED)?;
        if m.area.is_none() {
            let size = m.size as usize;
            let area = Area::new(memory, size).or_else(|_| {
                // O espaço é limitado: abre mão do que ninguém está usando.
                s.memories.values_mut().filter(|m| !m.mapped).for_each(|m| m.area = None);
                Area::new(memory, size).map_err(|_| result::MEMORY_MAP_FAILED)
            })?;
            s.memories.entry(memory).and_modify(|m| m.area = Some(area));
        }
        let m = s.memories.get_mut(&memory).ok_or(result::MEMORY_MAP_FAILED)?;
        m.mapped = true;
        m.area.as_ref().map(|a| a.ptr() as u64 + offset).ok_or(result::MEMORY_MAP_FAILED)
    })
}

unsafe fn give(r: Result<u64, i32>, out: *mut u64) -> i32 {
    match r {
        Ok(addr) => {
            // SAFETY: garantido por quem chama.
            unsafe { out.write(addr) };
            result::SUCCESS
        }
        Err(e) => e,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkMapMemory(
    _: u64,
    memory: u64,
    offset: u64,
    _size: u64,
    _flags: u32,
    out: *mut u64,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { give(map(memory, offset), out) }
}

/// `VkMemoryMapInfo`, e o começo de `VkMemoryUnmapInfo`.
#[repr(C)]
pub struct MapInfo {
    kind: u32,
    next: u64,
    flags: u32,
    memory: u64,
    offset: u64,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkMapMemory2(_: u64, info: *const MapInfo, out: *mut u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { give(map((*info).memory, (*info).offset), out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUnmapMemory(_: u64, memory: u64) {
    with(|s| {
        if let Some(m) = s.as_mut().and_then(|s| s.memories.get_mut(&memory)) {
            m.mapped = false;
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUnmapMemory2(device: u64, info: *const MapInfo) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { vkUnmapMemory(device, (*info).memory) };
    result::SUCCESS
}

/// Só há memória visível coerente: nada a fazer.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFlushMappedMemoryRanges(_: u64, _: u32, _: u64) -> i32 {
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkInvalidateMappedMemoryRanges(_: u64, _: u32, _: u64) -> i32 {
    result::SUCCESS
}
