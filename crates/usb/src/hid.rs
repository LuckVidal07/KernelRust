//! Teclado e mouse no formato simples que todo dispositivo de boot oferece.

/// Códigos do conjunto 1 para os usos 0x04 a 0x65 do teclado.
#[rustfmt::skip]
const CODES: [u16; 98] = [
    0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, // a-m
    0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c, // n-z
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, // 1-9 e 0
    0x1c, 0x01, 0x0e, 0x0f, 0x39, 0x0c, 0x0d, 0x1a, 0x1b, 0x2b, // Enter a \
    0x2b, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35, 0x3a, // # ; ' ` , . / CapsLock
    0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58, // F1-F12
    0xe037, 0x46, 0xe046, 0xe052, 0xe047, 0xe049, 0xe053, 0xe04f, 0xe051, // PrtSc a PgDn
    0xe04d, 0xe04b, 0xe050, 0xe048, 0x45, // setas e NumLock
    0xe035, 0x37, 0x4a, 0x4e, 0xe01c, // / * - + Enter do bloco numérico
    0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49, 0x52, 0x53, // 1-9, 0 e vírgula
    0x56, 0xe05d, // \ ao lado do Shift e Menu
];
/// Ctrl, Shift, Alt e Windows, da esquerda e da direita.
const MODIFIERS: [u16; 8] = [0x1d, 0x2a, 0x38, 0xe05b, 0xe01d, 0x36, 0xe038, 0xe05c];

fn code(usage: u8) -> Option<u16> {
    match usage {
        0x04..=0x65 => Some(CODES[usize::from(usage - 4)]),
        0x7f => Some(0xe020), // mudo
        0x80 => Some(0xe030), // volume mais e menos
        0x81 => Some(0xe02e),
        0x85 => Some(0x7e), // ponto do bloco numérico, no ABNT2
        0x87 => Some(0x73), // / ? no ABNT2
        _ => None,
    }
}

/// Tempos da repetição de uma tecla apertada, em tiques de 10 ms.
const DELAY: u64 = 50;
const PERIOD: u64 = 3;

/// Transforma os relatórios, que dizem o que está apertado, em teclas que descem e sobem.
#[derive(Default)]
pub struct Keyboard {
    last: [u8; 8],
    /// Última tecla apertada e quando repeti-la. O USB não repete sozinho.
    repeat: Option<(u8, u64)>,
}

impl Keyboard {
    pub fn report(&mut self, new: [u8; 8], now: u64, mut emit: impl FnMut(u16, bool)) {
        // Teclas demais ao mesmo tempo: o teclado não sabe quais são.
        if new[2..].iter().any(|k| (1..=3).contains(k)) {
            return;
        }
        let old = core::mem::replace(&mut self.last, new);
        for (i, c) in MODIFIERS.into_iter().enumerate() {
            let (was, is) = (old[0] >> i & 1, new[0] >> i & 1);
            if was != is {
                emit(c, is != 0);
            }
        }
        for k in old[2..].iter().filter(|k| !new[2..].contains(k)) {
            if self.repeat.is_some_and(|(r, _)| r == *k) {
                self.repeat = None;
            }
            code(*k).into_iter().for_each(|c| emit(c, false));
        }
        for (i, k) in new[2..].iter().enumerate() {
            if !old[2..].contains(k)
                && !new[2..2 + i].contains(k)
                && let Some(c) = code(*k)
            {
                self.repeat = Some((*k, now + DELAY));
                emit(c, true);
            }
        }
    }

    /// Chamado a cada tique.
    pub fn tick(&mut self, now: u64, mut emit: impl FnMut(u16, bool)) {
        if let Some((k, at)) = &mut self.repeat
            && now >= *at
        {
            *at = now + PERIOD;
            code(*k).into_iter().for_each(|c| emit(c, true));
        }
    }

    /// O teclado foi retirado: solta tudo.
    pub fn release(&mut self, emit: impl FnMut(u16, bool)) {
        self.report([0; 8], 0, emit);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseReport {
    pub dx: i32,
    pub dy: i32,
    pub wheel: i32,
    pub buttons: u8,
}

pub fn mouse(b: &[u8]) -> Option<MouseReport> {
    let [buttons, x, y, rest @ ..] = b else { return None };
    let signed = |v: u8| i32::from(v as i8);
    let wheel = rest.first().map_or(0, |w| signed(*w));
    Some(MouseReport { dx: signed(*x), dy: signed(*y), wheel, buttons: buttons & 7 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn keys_go_down_and_up() {
        let mut k = Keyboard::default();
        let mut got = Vec::new();
        k.report([2, 0, 4, 0, 0, 0, 0, 0], 0, |c, d| got.push((c, d)));
        k.report([2, 0, 4, 5, 0, 0, 0, 0], 0, |c, d| got.push((c, d)));
        k.report([0, 0, 1, 1, 1, 1, 1, 1], 0, |c, d| got.push((c, d)));
        k.report([0, 0, 5, 0, 0, 0, 0, 0], 0, |c, d| got.push((c, d)));
        k.release(|c, d| got.push((c, d)));
        let expected = [(0x2a, true), (0x1e, true), (0x30, true), (0x2a, false), (0x1e, false), (0x30, false)];
        assert_eq!(got, expected);
    }

    #[test]
    fn repeats_the_last_key() {
        let mut k = Keyboard::default();
        k.report([0, 0, 4, 5, 0, 0, 0, 0], 100, |_, _| {});
        let mut got = Vec::new();
        (100..=160).for_each(|t| k.tick(t, |c, _| got.push((t, c))));
        assert_eq!(got, [(150, 0x30), (153, 0x30), (156, 0x30), (159, 0x30)]);
        k.report([0, 0, 4, 0, 0, 0, 0, 0], 161, |_, _| {});
        k.tick(900, |_, _| panic!("a tecla já foi solta"));
    }

    #[test]
    fn important_codes() {
        // z, 0, Enter, F12, seta para cima, 0 do bloco numérico, ç e / do ABNT2.
        let usages = [0x1d, 0x27, 0x28, 0x45, 0x52, 0x62, 0x33, 0x87];
        assert_eq!(usages.map(|u| code(u).unwrap()), [0x2c, 0x0b, 0x1c, 0x58, 0xe048, 0x52, 0x27, 0x73]);
        (0..=255).for_each(|u| _ = code(u));
    }

    #[test]
    fn mice() {
        assert_eq!(mouse(&[0xf9, 0xff, 2]), Some(MouseReport { dx: -1, dy: 2, wheel: 0, buttons: 1 }));
        assert_eq!(mouse(&[0, 0, 0, 0xff, 9]).unwrap().wheel, -1);
        assert_eq!(mouse(&[1, 2]), None);
    }
}
