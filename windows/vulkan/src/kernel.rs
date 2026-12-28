//! Chamadas ao kernel que dão acesso à placa de vídeo.

use core::arch::asm;
use ntabi::{Call, video};

/// Um NTSTATUS de erro, se houver. Os endereços precisam ser do próprio processo; o kernel
/// confere todos.
fn call(op: u32, a: u64, b: u64, c: u64) -> Result<(), u32> {
    let r: u64;
    // SAFETY: só `SHARE` grava na memória, em `c`, que `share` reserva.
    unsafe {
        asm!("syscall", inout("rax") Call::Video as u64 => r, in("r10") u64::from(op), in("rdx") a,
             in("r8") b, in("r9") c, out("rcx") _, out("r11") _);
    }
    if r == 0 { Ok(()) } else { Err(r as u32) }
}

pub fn open() -> Result<(), u32> {
    call(video::OPEN, 0, 0, 0)
}

pub fn close() {
    let _ = call(video::CLOSE, 0, 0, 0);
}

/// Envia comandos e espera o hospedeiro lê-los.
pub fn submit(commands: &[u8]) -> Result<(), u32> {
    call(video::SUBMIT, commands.as_ptr() as u64, commands.len() as u64, 0)
}

/// Memória do hospedeiro visível neste processo, devolvida ao sair de uso.
pub struct Area {
    addr: u64,
    pub resource: u32,
    pub len: usize,
}

impl Area {
    /// Uma área nova, se `memory` for zero, ou a memória do Vulkan com esse identificador.
    pub fn new(memory: u64, len: usize) -> Result<Self, u32> {
        let mut out = [0u64; 2];
        call(video::SHARE, memory, len as u64, out.as_mut_ptr() as u64)?;
        Ok(Self { addr: out[0], resource: out[1] as u32, len })
    }
    pub fn ptr(&self) -> *mut u8 {
        self.addr as *mut u8
    }
}

impl Drop for Area {
    fn drop(&mut self) {
        let _ = call(video::UNSHARE, self.addr, 0, 0);
    }
}
