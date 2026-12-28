//! Controles de jogo ligados por cabo.
//!
//! Os do Xbox One em diante seguem o protocolo GIP, publicado pela Microsoft ([MS-GIPUSB]). O
//! do Xbox 360 e os da Sony não têm documentação do fabricante: os formatos abaixo são os que
//! a comunidade mediu e descreveu.

use crate::descriptor::Interface;
pub use base::pad::{Pad, button as b};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Também os muitos controles de outras marcas compatíveis com ele.
    Xbox360,
    /// Xbox One e Series.
    Gip,
    DualShock4,
    DualSense,
}

/// Reconhece um controle por uma das interfaces dele.
pub fn model(vendor: u16, product: u16, i: &Interface) -> Option<Model> {
    match (i.class, vendor, product) {
        ([0xff, 0x5d, 1], ..) => Some(Model::Xbox360),
        // As outras interfaces do mesmo tipo são do áudio.
        ([0xff, 0x47, 0xd0], ..) if i.number == 0 => Some(Model::Gip),
        ([3, ..], 0x054c, 0x05c4 | 0x09cc) => Some(Model::DualShock4),
        ([3, ..], 0x054c, 0x0ce6 | 0x0df2) => Some(Model::DualSense),
        _ => None,
    }
}

const fn word(b: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([b[i], b[i + 1]])
}
/// De 0 a 255, com o meio em 128, para a escala do XInput.
fn axis(v: u8) -> i16 {
    (i32::from(v) * 257 - 32768) as i16
}
/// O mesmo, para eixos que crescem para baixo.
fn flipped(v: u8) -> i16 {
    (32767 - i32::from(v) * 257) as i16
}
fn map(bits: u8, to: [u16; 8]) -> u16 {
    to.iter().enumerate().filter(|(i, _)| bits >> i & 1 != 0).fold(0, |all, (_, b)| all | b)
}

impl Model {
    /// O que enviar para que o controle na posição `place` comece a funcionar.
    pub fn start(self, place: usize) -> Option<[u8; 5]> {
        match self {
            // Acende a luz do número do jogador. O controle funciona mesmo que a ignore.
            Self::Xbox360 => Some([1, 3, 6 + (place & 3) as u8, 0, 0]),
            // "Set Device State": ligar.
            Self::Gip => Some([5, 0x20, 0, 1, 0]),
            Self::DualShock4 | Self::DualSense => None,
        }
    }
    /// Quantos bytes de `start` valem.
    pub fn start_len(self) -> usize {
        if self == Self::Xbox360 { 3 } else { 5 }
    }

    /// Lê um relatório. `old` é o estado de antes, porque nem todo relatório traz tudo.
    pub fn read(self, r: &[u8], old: &Pad) -> Option<Pad> {
        match self {
            Self::Xbox360 if r.len() >= 14 && r[..2] == [0, 0x14] => Some(Pad {
                buttons: word(r, 2) as u16 & !(1 << 11),
                triggers: [r[4], r[5]],
                sticks: [6, 8, 10, 12].map(|i| word(r, i)),
            }),
            // O botão do meio vem sozinho.
            Self::Gip if r.len() >= 5 && r[0] == 7 => {
                let guide = if r[4] & 1 != 0 { b::GUIDE } else { 0 };
                Some(Pad { buttons: old.buttons & !b::GUIDE | guide, ..*old })
            }
            Self::Gip if r.len() >= 18 && r[0] == 0x20 => {
                let low = map(r[4], [0, 0, b::START, b::BACK, b::A, b::B, b::X, b::Y]);
                let high = map(
                    r[5],
                    [
                        b::UP,
                        b::DOWN,
                        b::LEFT,
                        b::RIGHT,
                        b::LEFT_SHOULDER,
                        b::RIGHT_SHOULDER,
                        b::LEFT_STICK,
                        b::RIGHT_STICK,
                    ],
                );
                Some(Pad {
                    buttons: low | high | old.buttons & b::GUIDE,
                    // De 0 a 1023.
                    triggers: [6, 8].map(|i| (word(r, i) as u16 >> 2).min(255) as u8),
                    sticks: [10, 12, 14, 16].map(|i| word(r, i)),
                })
            }
            Self::DualShock4 if r.len() >= 10 && r[0] == 1 => Some(sony(&r[1..5], &r[5..8], [r[8], r[9]])),
            Self::DualSense if r.len() >= 11 && r[0] == 1 => Some(sony(&r[1..5], &r[8..11], [r[5], r[6]])),
            _ => None,
        }
    }
}

fn sony(sticks: &[u8], buttons: &[u8], triggers: [u8; 2]) -> Pad {
    // O direcional é um número: 0 para cima e, no sentido do relógio, até 7. 8 é solto.
    const HAT: [u16; 8] =
        [b::UP, b::UP | b::RIGHT, b::RIGHT, b::DOWN | b::RIGHT, b::DOWN, b::DOWN | b::LEFT, b::LEFT, b::UP | b::LEFT];
    let hat = HAT.get(usize::from(buttons[0] & 15)).copied().unwrap_or(0);
    let face = map(buttons[0] >> 4, [b::X, b::A, b::B, b::Y, 0, 0, 0, 0]);
    // Os bits dos gatilhos repetem o que os eixos deles já dizem.
    let rest =
        map(buttons[1], [b::LEFT_SHOULDER, b::RIGHT_SHOULDER, 0, 0, b::BACK, b::START, b::LEFT_STICK, b::RIGHT_STICK]);
    let guide = if buttons[2] & 1 != 0 { b::GUIDE } else { 0 };
    Pad {
        buttons: hat | face | rest | guide,
        triggers,
        sticks: [axis(sticks[0]), flipped(sticks[1]), axis(sticks[2]), flipped(sticks[3])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn interface(number: u8, class: [u8; 3]) -> Interface {
        Interface { number, alternate: 0, class, endpoints: Vec::new() }
    }

    #[test]
    fn recognizes_the_right_interface() {
        assert_eq!(model(1, 2, &interface(0, [0xff, 0x5d, 1])), Some(Model::Xbox360));
        assert_eq!(model(1, 2, &interface(1, [0xff, 0x5d, 3])), None);
        assert_eq!(model(1, 2, &interface(0, [0xff, 0x47, 0xd0])), Some(Model::Gip));
        assert_eq!(model(1, 2, &interface(1, [0xff, 0x47, 0xd0])), None);
        assert_eq!(model(0x54c, 0x9cc, &interface(3, [3, 0, 0])), Some(Model::DualShock4));
        assert_eq!(model(0x54c, 0xce6, &interface(3, [3, 0, 0])), Some(Model::DualSense));
        assert_eq!(model(0x46d, 0xce6, &interface(0, [3, 1, 1])), None);
    }

    #[test]
    fn xbox_360() {
        let mut r = [0; 20];
        r[..14].copy_from_slice(&[0, 0x14, 0x01, 0x18, 255, 1, 0xff, 0x7f, 0, 0x80, 1, 0, 0xff, 0xff]);
        let p = Model::Xbox360.read(&r, &Pad::default()).unwrap();
        // O bit 11 não é de nenhum botão.
        assert_eq!(p, Pad { buttons: b::UP | b::A, triggers: [255, 1], sticks: [32767, -32768, 1, -1] });
        assert_eq!(Model::Xbox360.read(&[1, 3, 6], &p), None); // resposta da luz
        assert_eq!(Model::Xbox360.read(&r[..13], &p), None);
    }

    #[test]
    fn xbox_one() {
        let r = [0x20, 0, 5, 14, 0x14, 0x11, 0xff, 3, 4, 0, 0xff, 0x7f, 0, 0x80, 1, 0, 0xff, 0xff];
        let p = Model::Gip.read(&r, &Pad::default()).unwrap();
        let buttons = b::START | b::A | b::UP | b::LEFT_SHOULDER;
        assert_eq!(p, Pad { buttons, triggers: [255, 1], sticks: [32767, -32768, 1, -1] });
        // O botão do meio continua apertado até um aviso próprio.
        let p = Model::Gip.read(&[7, 0x30, 1, 2, 1, 0x5b], &p).unwrap();
        assert_eq!(p.buttons, buttons | b::GUIDE);
        assert_eq!(Model::Gip.read(&r, &p), Some(p));
        assert_eq!(Model::Gip.read(&[7, 0x30, 2, 2, 0, 0x5b], &p).unwrap().buttons, buttons);
        assert_eq!(Model::Gip.read(&[2, 0x20, 1, 0x1c], &p), None);
    }

    #[test]
    fn sony_controllers() {
        let p = Model::DualShock4.read(&[1, 0, 0, 255, 255, 0x21, 0x21, 1, 7, 255], &Pad::default()).unwrap();
        let buttons = b::UP | b::RIGHT | b::A | b::LEFT_SHOULDER | b::START | b::GUIDE;
        assert_eq!(p, Pad { buttons, triggers: [7, 255], sticks: [-32768, 32767, 32767, -32768] });
        let same = Model::DualSense.read(&[1, 0, 0, 255, 255, 7, 255, 0, 0x21, 0x21, 1], &Pad::default());
        assert_eq!(same, Some(p));
        // Tudo solto fica no meio.
        let p = Model::DualShock4.read(&[1, 128, 127, 128, 127, 8, 0, 0, 0, 0], &Pad::default()).unwrap();
        assert_eq!((p.buttons, p.sticks), (0, [128, 128, 128, 128]));
    }
}
