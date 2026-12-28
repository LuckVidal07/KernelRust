//! Descritores: o que cada dispositivo diz ser.

use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// Número, com o bit 7 ligado se for do dispositivo para o computador.
    pub address: u8,
    pub kind: Kind,
    pub max_packet: u16,
    pub interval: u8,
    /// Pacotes a mais por vez, nos dispositivos USB 3.
    pub burst: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Control,
    Isochronous,
    Bulk,
    Interrupt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub number: u8,
    pub alternate: u8,
    /// Classe, subclasse e protocolo.
    pub class: [u8; 3],
    pub endpoints: Vec<Endpoint>,
}

impl Interface {
    pub fn endpoint(&self, kind: Kind, input: bool) -> Option<Endpoint> {
        self.endpoints.iter().copied().find(|e| e.kind == kind && (e.address & 0x80 != 0) == input)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub value: u8,
    pub interfaces: Vec<Interface>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub class: u8,
    pub protocol: u8,
    pub vendor: u16,
    pub product: u16,
    /// Posições dos textos do fabricante e do produto.
    pub names: [u8; 2],
}

/// Tamanho inicial e completo do descritor de dispositivo.
pub const DEVICE_SIZE: usize = 18;

pub fn device(b: &[u8]) -> Option<Device> {
    if b.len() < DEVICE_SIZE || b[1] != 1 {
        return None;
    }
    let word = |i| u16::from_le_bytes([b[i], b[i + 1]]);
    Some(Device { class: b[4], protocol: b[6], vendor: word(8), product: word(10), names: [b[14], b[15]] })
}

/// Tamanho total anunciado no começo da configuração.
pub fn total_length(b: &[u8]) -> Option<u16> {
    (b.len() >= 4 && b[1] == 2).then(|| u16::from_le_bytes([b[2], b[3]]))
}

pub fn configuration(b: &[u8]) -> Option<Configuration> {
    if b.len() < 9 || b[1] != 2 {
        return None;
    }
    let mut out = Configuration { value: b[5], interfaces: Vec::new() };
    let mut rest = b;
    // Para no primeiro pedaço que não couber.
    while let [len, kind, ..] = *rest
        && len >= 2
        && let Some((d, next)) = rest.split_at_checked(len.into())
    {
        match (kind, d) {
            (4, [_, _, number, alternate, _, class, sub, protocol, ..]) => out.interfaces.push(Interface {
                number: *number,
                alternate: *alternate,
                class: [*class, *sub, *protocol],
                endpoints: Vec::new(),
            }),
            (5, [_, _, address, attributes, low, high, interval, ..]) => {
                // O ponto 0 é o de controle, e não pode ser anunciado aqui.
                if let Some(i) = out.interfaces.last_mut()
                    && address & 15 != 0
                {
                    i.endpoints.push(Endpoint {
                        address: *address,
                        kind: [Kind::Control, Kind::Isochronous, Kind::Bulk, Kind::Interrupt]
                            [usize::from(attributes & 3)],
                        max_packet: u16::from_le_bytes([*low, *high]) & 0x7ff,
                        interval: *interval,
                        burst: 0,
                    });
                }
            }
            // Complemento do ponto anterior, em USB 3.
            (0x30, [_, _, burst, ..]) => {
                if let Some(e) = out.interfaces.last_mut().and_then(|i| i.endpoints.last_mut()) {
                    e.burst = (*burst).min(15);
                }
            }
            _ => {}
        }
        rest = next;
    }
    Some(out)
}

/// Texto de um descritor, sem caracteres que mexeriam no terminal.
pub fn text(b: &[u8]) -> Option<String> {
    let len = usize::from(*b.first()?);
    let body = b.get(2..len).filter(|_| b[1] == 3)?;
    let units = body.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    let text: String = char::decode_utf16(units).map(|c| c.unwrap_or('?')).filter(|c| !c.is_control()).collect();
    Some(String::from(text.trim()))
}

/// O que o kernel precisa saber de um hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hub {
    pub ports: u8,
    /// Folga entre transferências de dispositivos lentos, no formato do controlador.
    pub think_time: u8,
    /// Espera, em milissegundos, até a energia das portas ficar boa.
    pub power_delay: u16,
}

pub fn hub(b: &[u8]) -> Option<Hub> {
    // 0x29 em USB 2 e 0x2a em USB 3, com o mesmo começo.
    if b.len() < 7 || !matches!(b[1], 0x29 | 0x2a) {
        return None;
    }
    Some(Hub { ports: b[2].min(15), think_time: b[3] >> 5 & 3, power_delay: u16::from(b[5]) * 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Teclado com uma segunda interface, como os que têm teclas de mídia.
    const KEYBOARD: &[u8] = &[
        9, 2, 59, 0, 2, 1, 0, 0xa0, 50, 9, 4, 0, 0, 1, 3, 1, 1, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22, 65, 0, 7, 5, 0x81, 3,
        8, 0, 10, 9, 4, 1, 0, 1, 3, 0, 0, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22, 90, 0, 7, 5, 0x82, 3, 16, 0, 4,
    ];
    const DRIVE: &[u8] = &[
        9, 2, 44, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 8, 6, 0x50, 0, 7, 5, 0x81, 2, 0, 4, 0, 6, 0x30, 15, 0, 0, 0, 7,
        5, 2, 2, 0, 4, 0, 6, 0x30, 99, 0, 0, 0,
    ];

    #[test]
    fn reads_configurations() {
        assert_eq!(total_length(KEYBOARD), Some(KEYBOARD.len() as u16));
        let c = configuration(KEYBOARD).unwrap();
        assert_eq!((c.value, c.interfaces.len()), (1, 2));
        assert_eq!(c.interfaces[0].class, [3, 1, 1]);
        let e = c.interfaces[0].endpoint(Kind::Interrupt, true).unwrap();
        assert_eq!((e.address, e.max_packet, e.interval), (0x81, 8, 10));

        let c = configuration(DRIVE).unwrap();
        let i = &c.interfaces[0];
        assert_eq!(i.class, [8, 6, 0x50]);
        let (input, output) = (i.endpoint(Kind::Bulk, true).unwrap(), i.endpoint(Kind::Bulk, false).unwrap());
        assert_eq!((input.address, input.burst, input.max_packet), (0x81, 15, 1024));
        assert_eq!((output.address, output.burst), (2, 15));
    }

    #[test]
    fn texts_and_hubs() {
        assert_eq!(text(&[8, 3, b'O', 0, 0x1b, 0, b' ', 0, 9]).unwrap(), "O");
        assert_eq!(text(&[1, 3]), None);
        assert_eq!(text(&[200, 3, 0]), None);
        assert_eq!(hub(&[9, 0x29, 4, 0x20, 0, 50, 0]), Some(Hub { ports: 4, think_time: 1, power_delay: 100 }));
        let d = device(&[18, 1, 0, 2, 0, 0, 0, 64, 0x81, 7, 0x67, 0x55, 0, 1, 1, 2, 3, 1]).unwrap();
        assert_eq!((d.vendor, d.product, d.names), (0x0781, 0x5567, [1, 2]));
    }

    #[test]
    fn survives_damage() {
        let mut seed = 1u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        for _ in 0..50_000 {
            let mut b = if next() % 2 == 0 { KEYBOARD } else { DRIVE }.to_vec();
            for _ in 0..1 + next() % 4 {
                let at = next() % b.len();
                b[at] = next() as u8;
            }
            b.truncate(next() % (b.len() + 1));
            let _ = (configuration(&b), text(&b), hub(&b), device(&b), total_length(&b));
        }
    }
}
