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

    pub fn vendor_and_device(self) -> (u16, u16) {
        let id = self.read(0);
        (id as u16, (id >> 16) as u16)
    }

    /// Posições das capacidades com este número.
    pub fn capabilities(self, id: u8) -> impl Iterator<Item = u32> {
        let mut at = if self.read(4) >> 20 & 1 != 0 { self.read(0x34) & 0xfc } else { 0 };
        // O limite impede que uma lista em círculo prenda o kernel.
        core::iter::repeat_with(move || {
            let here = (at >= 0x40).then_some(at)?;
            let head = self.read(here);
            at = head >> 8 & 0xfc;
            Some((here, head as u8))
        })
        .take(48)
        .map_while(|c| c)
        .filter(move |c| c.1 == id)
        .map(|c| c.0)
    }

    /// Endereço físico de uma área de memória do dispositivo.
    pub fn memory_bar(self, index: u32) -> Option<u64> {
        if index > 5 {
            return None;
        }
        let low = self.read(0x10 + index * 4);
        let high = match low >> 1 & 3 {
            0 => 0,
            2 if index < 5 => self.read(0x14 + index * 4),
            _ => return None,
        };
        let base = u64::from(high) << 32 | u64::from(low & !0xf);
        (low & 1 == 0 && base != 0).then_some(base)
    }

    /// Tira o dispositivo do modo de economia em que o firmware pode tê-lo deixado.
    pub fn power_on(self) {
        const POWER: u8 = 1;
        let Some(at) = self.capabilities(POWER).next() else { return };
        let state = self.read(at + 4);
        if state & 3 != 0 {
            // SAFETY: estado D0, o de funcionamento normal. O bit 15 se apaga com 1.
            unsafe { self.write(at + 4, state & !(3 | 1 << 15)) };
            crate::sync::wait(3, || false);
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
