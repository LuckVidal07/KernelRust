//! `user32.dll`, `gdi32.dll` e `msimg32.dll` do Fusao: janelas, mensagens e desenho para os
//! programas do Windows.
//!
//! O kernel só conhece as janelas principais: guarda os pontos do conteúdo de cada uma,
//! desenha a moldura e entrega teclas e cliques. Todo o resto acontece aqui, no próprio
//! programa: classes, janelas filhas, filas de mensagens, controles e desenho.
//!
//! O estado fica em [`State`], sob uma trava que nunca está presa quando código do programa
//! é chamado.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]

extern crate alloc;

mod adapter;
mod bitmap;
mod class;
mod common;
mod controls;
mod default;
mod dialog;
mod draw;
mod edit;
mod fonts;
mod gdi;
mod icons;
mod input;
mod kernel;
mod lists;
mod menu;
mod misc;
mod paint;
mod queue;
mod region;
mod screen;
mod scroll;
mod send;
mod text;
mod types;
mod window;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use apoio::Global;
use apoio::lock::{Guard, Section};
use core::alloc::{GlobalAlloc, Layout};
use core::ops::{Deref, DerefMut};
use types::*;

apoio::no_cxx!();

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetProcessHeap() -> usize;
    fn HeapAlloc(heap: usize, flags: u32, size: usize) -> *mut u8;
    fn HeapReAlloc(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8;
    fn HeapFree(heap: usize, flags: u32, p: *mut u8) -> i32;
    fn SetLastError(code: u32);
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetTickCount64() -> u64;
    fn WaitForMultipleObjectsEx(n: u32, handles: *const usize, all: i32, ms: u32, alertable: i32) -> u32;
    fn FindResourceW(module: usize, name: *const u16, kind: *const u16) -> usize;
    fn LoadResource(module: usize, entry: usize) -> usize;
    fn SizeofResource(module: usize, entry: usize) -> u32;
    fn GlobalAlloc(flags: u32, size: usize) -> usize;
    fn GlobalFree(h: usize) -> usize;
    fn GlobalLock(h: usize) -> *mut u8;
    fn GlobalUnlock(h: usize) -> i32;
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

/// Tudo que as funções compartilham.
pub struct State {
    pub classes: Vec<class::Class>,
    pub windows: BTreeMap<Hwnd, window::Window>,
    /// Janelas principais, da frente para trás.
    pub tops: Vec<Hwnd>,
    pub queues: BTreeMap<u32, queue::Queue>,
    pub objects: BTreeMap<usize, gdi::Object>,
    pub text: text::Cache,
    pub fonts: fonts::Fonts,
    pub misc: misc::Misc,
    pub menus: menu::Menus,
    /// Contador de onde saem os handles.
    pub last: usize,
}

static LOCK: Section = Section::new();
static STATE: Global<State> = Global::new(State {
    classes: Vec::new(),
    windows: BTreeMap::new(),
    tops: Vec::new(),
    queues: BTreeMap::new(),
    objects: BTreeMap::new(),
    text: text::Cache::new(),
    fonts: fonts::Fonts::new(),
    misc: misc::Misc::new(),
    menus: menu::Menus::new(),
    last: 0,
});
static BUSY: Global<bool> = Global::new(false);

/// O estado, enquanto a trava estiver presa.
pub struct Locked(#[allow(dead_code)] Guard<'static>);
impl Deref for Locked {
    type Target = State;
    fn deref(&self) -> &State {
        // SAFETY: `state` garante um só `Locked` por vez.
        unsafe { &*STATE.ptr() }
    }
}
impl DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut State {
        // SAFETY: idem.
        unsafe { &mut *STATE.ptr() }
    }
}
impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: a trava ainda está presa.
        unsafe { *BUSY.ptr() = false };
    }
}

/// Toma o estado para esta thread. Pedi-lo de novo sem o soltar é um erro daqui, e para o
/// programa em vez de criar duas referências.
pub fn state() -> Locked {
    let guard = LOCK.lock();
    // SAFETY: a trava está presa.
    unsafe {
        if *BUSY.ptr() {
            apoio::fail_fast();
        }
        *BUSY.ptr() = true;
    }
    Locked(guard)
}

impl State {
    /// Um número novo para um handle. Os de janelas e os de objetos nunca se confundem.
    pub fn handle(&mut self) -> usize {
        self.last += 1;
        0x1_0000 + self.last * 4
    }
}

pub fn thread() -> u32 {
    // SAFETY: chamada simples.
    unsafe { GetCurrentThreadId() }
}
pub fn now() -> u32 {
    // SAFETY: idem. O contador dá a volta, como no Windows.
    unsafe { GetTickCount64() as u32 }
}

pub const INVALID_HANDLE: u32 = 6;
pub const INVALID_PARAMETER: u32 = 87;
pub const NOT_SUPPORTED: u32 = 50;
pub const INVALID_WINDOW: u32 = 1400;

/// Registra o erro e devolve zero.
pub fn fail(code: u32) -> i32 {
    // SAFETY: chamada simples.
    unsafe { SetLastError(code) };
    0
}

/// Funções que sempre respondem o mesmo.
#[macro_export]
macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
