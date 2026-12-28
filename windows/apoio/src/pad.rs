//! Os controles de jogo, como o kernel os entrega.

use ntabi::{Call, window as w};

pub const PADS: usize = 4;
/// O botão do meio, que o XInput só mostra por uma função sem nome.
pub const GUIDE: u16 = 1 << 10;

/// Botões e eixos no formato do XInput.
#[derive(Clone, Copy, Default)]
pub struct Pad {
    pub vendor: u16,
    pub product: u16,
    pub buttons: u16,
    pub triggers: [u8; 2],
    /// Alavanca esquerda (x, y) e direita.
    pub sticks: [i16; 4],
    pub changes: u32,
    /// Quando mudou, em microssegundos.
    pub time: u64,
}

pub fn all() -> [Option<Pad>; PADS] {
    let mut raw = [[0u32; w::PAD]; PADS];
    let r: u64;
    // SAFETY: o kernel só grava em `raw`, que tem o tamanho pedido.
    unsafe {
        core::arch::asm!("syscall", inout("rax") Call::Window as u64 => r, in("r10") u64::from(w::PADS),
            in("rdx") raw.as_mut_ptr(), in("r8") 0, in("r9") 0, out("rcx") _, out("r11") _);
    }
    let two = |v: u32| [v as u16, (v >> 16) as u16];
    raw.map(|[here, id, buttons, left, right, changes, low, high]| {
        let ([vendor, product], [buttons, triggers]) = (two(id), two(buttons));
        let ([lx, ly], [rx, ry]) = (two(left), two(right));
        (r == 0 && here != 0).then_some(Pad {
            vendor,
            product,
            buttons,
            triggers: triggers.to_le_bytes(),
            sticks: [lx, ly, rx, ry].map(|v| v as i16),
            changes,
            time: u64::from(low) | u64::from(high) << 32,
        })
    })
}
