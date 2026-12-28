//! Um controle de jogo, no formato do XInput, que os programas do Windows já conhecem.

/// Botões de `Pad::buttons`.
pub mod button {
    pub const UP: u16 = 1;
    pub const DOWN: u16 = 1 << 1;
    pub const LEFT: u16 = 1 << 2;
    pub const RIGHT: u16 = 1 << 3;
    pub const START: u16 = 1 << 4;
    pub const BACK: u16 = 1 << 5;
    pub const LEFT_STICK: u16 = 1 << 6;
    pub const RIGHT_STICK: u16 = 1 << 7;
    pub const LEFT_SHOULDER: u16 = 1 << 8;
    pub const RIGHT_SHOULDER: u16 = 1 << 9;
    pub const GUIDE: u16 = 1 << 10;
    pub const A: u16 = 1 << 12;
    pub const B: u16 = 1 << 13;
    pub const X: u16 = 1 << 14;
    pub const Y: u16 = 1 << 15;
}

/// Quantos controles o sistema atende, o mesmo limite do XInput.
pub const PADS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pad {
    pub buttons: u16,
    /// Gatilhos esquerdo e direito.
    pub triggers: [u8; 2],
    /// Alavanca esquerda (x, y) e direita. Para cima e para a direita é positivo.
    pub sticks: [i16; 4],
}
