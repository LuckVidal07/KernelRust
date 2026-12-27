//! Acesso à configuração dos dispositivos PCI pelas portas 0xCF8/0xCFC.

use super::cpu::{inl, outl};
use crate::sync::Lock;

static PORTS: Lock<()> = Lock::new(());

#[derive(Clone, Copy)]
pub struct Function(u32);

impl Function {
    pub fn read(self, offset: u32) -> u32 {
        let _guard = PORTS.lock();
        // SAFETY: ler a configuração não tem efeitos nos registradores usados aqui.
        unsafe {
            outl(0xcf8, 1 << 31 | self.0 | offset & 0xfc);
            inl(0xcfc)
        }
    }

    /// # Safety
    /// Muda como o dispositivo usa o barramento.
    pub unsafe fn write(self, offset: u32, v: u32) {
        let _guard = PORTS.lock();
        // SAFETY: responsabilidade de quem chama.
        unsafe {
            outl(0xcf8, 1 << 31 | self.0 | offset & 0xfc);
            outl(0xcfc, v);
        }
    }

    /// Classe, subclasse e interface de programação.
    pub fn class(self) -> u32 {
        self.read(8) >> 8
    }
}

/// Todos os dispositivos presentes.
pub fn functions() -> impl Iterator<Item = Function> {
    (0..256u32 * 32).flat_map(|slot| {
        let at = move |f: u32| Function(slot << 11 | f << 8);
        let first = at(0);
        let count = match first.read(0) as u16 {
            0xffff => 0,
            _ if first.read(12) >> 16 & 0x80 != 0 => 8,
            _ => 1,
        };
        (0..count).map(at).filter(|f| f.read(0) as u16 != 0xffff)
    })
}
