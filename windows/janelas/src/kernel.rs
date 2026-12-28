//! Pedidos de janelas ao kernel, com os números de `ntabi::window`.

use core::arch::asm;
use ntabi::{Call, window as w};

/// Os endereços precisam ser do próprio processo; o kernel confere todos.
fn call(op: u32, a: u64, b: u64, c: u64) -> Result<(), u32> {
    let r: u64;
    // SAFETY: o kernel só grava nas áreas de saída que as funções daqui reservam.
    unsafe {
        asm!("syscall", inout("rax") Call::Window as u64 => r, in("r10") u64::from(op), in("rdx") a,
             in("r8") b, in("r9") c, out("rcx") _, out("r11") _);
    }
    if r == 0 { Ok(()) } else { Err(r as u32) }
}

fn halves(p: u64) -> [i32; 2] {
    [p as i32, (p >> 32) as i32]
}

/// Largura, altura, x, y, botões, teclas de combinação janela com o teclado e altura sem
/// a barra de tarefas.
pub fn desk() -> Option<[i32; 8]> {
    let mut out = [0; 8];
    call(w::DESK, out.as_mut_ptr() as u64, 0, 0).ok()?;
    Some(out)
}

pub fn create(area: [i32; 4], flags: i32, show: i32, title: &[u16]) -> Result<u32, u32> {
    let [x, y, width, height] = area;
    let [t0, t1] = halves(title.as_ptr() as u64);
    let title_len = title.len().min(w::MAX_TITLE) as i32;
    let request = [x, y, width, height, flags, show, t0, t1, title_len];
    let mut id = 0u32;
    call(w::CREATE, request.as_ptr() as u64, &raw mut id as u64, 0)?;
    Ok(id)
}

pub fn destroy(id: u32) {
    let _ = call(w::DESTROY, id.into(), 0, 0);
}

pub fn change(id: u32, what: i32, values: [i32; 4]) -> bool {
    call(w::CHANGE, id.into(), what as u64, values.as_ptr() as u64).is_ok()
}
pub fn set_title(id: u32, title: &[u16]) {
    let [t0, t1] = halves(title.as_ptr() as u64);
    change(id, w::SET_TITLE, [t0, t1, title.len().min(w::MAX_TITLE) as i32, 0]);
}

/// Conteúdo e moldura (x, y, largura, altura), estado e se tem o teclado.
pub fn info(id: u32) -> Option<[i32; 10]> {
    let mut out = [0; 10];
    call(w::INFO, id.into(), out.as_mut_ptr() as u64, 0).ok()?;
    Some(out)
}

/// Leva pontos à tela. Quem chama garante que `from` cobre a área pedida.
pub fn present(id: u32, area: [i32; 4], from: *const u8, stride: i32) -> bool {
    let [x, y, width, height] = area;
    let [p0, p1] = halves(from as u64);
    let request = [x, y, width, height, p0, p1, stride];
    call(w::PRESENT, id.into(), request.as_ptr() as u64, 0).is_ok()
}

pub fn next() -> Option<[i32; w::EVENT]> {
    let mut out = [0; w::EVENT];
    call(w::NEXT, out.as_mut_ptr() as u64, 0, 0).ok()?;
    Some(out)
}

/// Acorda uma thread que espera por eventos.
pub fn wake(thread: u32) {
    let _ = call(w::POST, thread.into(), [0i32; 6].as_ptr() as u64, 0);
}
