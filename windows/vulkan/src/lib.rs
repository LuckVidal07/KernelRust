//! `vulkan-1.dll` do Fusao: a interface normal do Vulkan para os programas do Windows.
//!
//! Cada função vira um comando do protocolo Venus, executado pelo Vulkan do computador
//! hospedeiro. Quase todas são geradas (`commands`); à mão ficam as que o protocolo não
//! transporta ou que lidam com memória, filas e objetos deste lado.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

extern crate alloc;

mod calls;
#[rustfmt::skip]
mod commands;
mod descriptors;
mod device;
mod instance;
mod kernel;
mod memory;
mod pipeline;
mod present;
mod private;
mod record;
mod wait;

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null;

apoio::no_cxx!();

/// `VkResult`.
mod result {
    pub const SUCCESS: i32 = 0;
    pub const NOT_READY: i32 = 1;
    pub const TIMEOUT: i32 = 2;
    pub const INCOMPLETE: i32 = 5;
    pub const DEVICE_LOST: i32 = -4;
    pub const MEMORY_MAP_FAILED: i32 = -5;
    pub const LAYER_NOT_PRESENT: i32 = -6;
    pub const EXTENSION_NOT_PRESENT: i32 = -7;
    pub const INCOMPATIBLE_DRIVER: i32 = -9;
    pub const TOO_MANY_OBJECTS: i32 = -10;
    pub const FEATURE_NOT_PRESENT: i32 = -8;
    pub const SURFACE_LOST: i32 = -1_000_000_000;
    pub const OUT_OF_DATE: i32 = -1_000_001_004;
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetProcessHeap() -> usize;
    fn HeapAlloc(heap: usize, flags: u32, size: usize) -> *mut u8;
    fn HeapReAlloc(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
    fn HeapFree(heap: usize, flags: u32, p: *mut u8) -> i32;
    fn QueryPerformanceCounter(out: *mut u64) -> i32;
    fn QueryPerformanceFrequency(out: *mut u64) -> i32;
    fn SwitchToThread() -> i32;
    fn Sleep(ms: u32);
}

struct ProcessHeap;
// SAFETY: o heap devolve blocos exclusivos, alinhados a 16 bytes; pedidos com alinhamento
// maior são recusados.
unsafe impl GlobalAlloc for ProcessHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 {
            return core::ptr::null_mut();
        }
        // SAFETY: chamada simples.
        unsafe { HeapAlloc(GetProcessHeap(), 0, layout.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { HeapFree(GetProcessHeap(), 0, p) };
    }
    unsafe fn realloc(&self, p: *mut u8, _: Layout, size: usize) -> *mut u8 {
        // SAFETY: idem; o alinhamento já foi aceito em `alloc`.
        unsafe { HeapReAlloc(GetProcessHeap(), 0, p, size) }
    }
}
#[global_allocator]
static HEAP: ProcessHeap = ProcessHeap;

/// Endereço de uma função exportada.
pub struct Function(*const ());
// SAFETY: código não muda.
unsafe impl Sync for Function {}

unsafe fn lookup(name: *const u8) -> *const () {
    if name.is_null() {
        return null();
    }
    // SAFETY: garantido por quem chama: texto terminado em zero.
    let name = unsafe { apoio::cstr(name) };
    match commands::NAMES.binary_search_by(|(n, _)| n.as_bytes().cmp(name)) {
        Ok(i) => commands::NAMES[i].1.0,
        Err(_) => null(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetInstanceProcAddr(_instance: u64, name: *const u8) -> *const () {
    // SAFETY: contrato do Vulkan.
    unsafe { lookup(name) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceProcAddr(_device: u64, name: *const u8) -> *const () {
    // SAFETY: contrato do Vulkan.
    unsafe { lookup(name) }
}
