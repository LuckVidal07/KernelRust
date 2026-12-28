//! O que o driver USB precisa entender dos dispositivos, sem tocar no controlador.
//!
//! Tudo aqui recebe bytes vindos de fora, que podem estar errados ou ter sido feitos
//! para enganar: nenhuma função pode falhar por causa deles.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod descriptor;
pub mod hid;
pub mod pad;
pub mod storage;

/// Pedido de controle, com os oito bytes que abrem a conversa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub kind: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    pub length: u16,
}

impl Setup {
    pub const fn new(kind: u8, request: u8, value: u16, index: u16, length: u16) -> Self {
        Self { kind, request, value, index, length }
    }

    /// O dispositivo responde com dados?
    pub fn reads(&self) -> bool {
        self.kind & 0x80 != 0
    }

    pub fn bytes(&self) -> [u8; 8] {
        let ([a, b], [c, d], [e, f]) = (self.value.to_le_bytes(), self.index.to_le_bytes(), self.length.to_le_bytes());
        [self.kind, self.request, a, b, c, d, e, f]
    }
}
