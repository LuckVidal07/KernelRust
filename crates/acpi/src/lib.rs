//! Leitura das tabelas ACPI, até onde o kernel precisa: relógios de referência,
//! controladores de interrupção e como desligar ou reiniciar. O código que elas
//! trazem (AML) não é executado.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::vec::Vec;

/// Lê memória física. `None` se o trecho não estiver acessível.
pub type Read<'a> = &'a dyn Fn(u64, usize) -> Option<Vec<u8>>;

const HEADER: usize = 36;
const MAX_TABLE: usize = 4 << 20;

fn number<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    number(b, at).map(u16::from_le_bytes)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    number(b, at).map(u32::from_le_bytes)
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    number(b, at).map(u64::from_le_bytes)
}

/// Onde fica um registrador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Register {
    Memory(u64),
    Port(u16),
}

impl Register {
    /// "Generic Address Structure" de 12 bytes.
    fn parse(b: &[u8], at: usize) -> Option<Self> {
        let address = u64_at(b, at + 4).filter(|&a| a != 0)?;
        match b.get(at)? {
            0 => Some(Self::Memory(address)),
            1 => u16::try_from(address).ok().map(Self::Port),
            _ => None,
        }
    }
    /// O campo novo, se a tabela o tiver, ou a porta do campo antigo.
    fn either(b: &[u8], new: usize, old: usize) -> Option<Self> {
        let port = || u32_at(b, old).and_then(|p| u16::try_from(p).ok()).filter(|&p| p != 0).map(Self::Port);
        Self::parse(b, new).or_else(port)
    }
}

/// Ligação de uma linha de interrupção antiga (ISA) com um I/O APIC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub input: u32,
    pub active_low: bool,
    pub level: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoApic {
    pub address: u32,
    /// Primeira entrada que ele atende.
    pub first: u32,
}

#[derive(Debug, Default)]
pub struct Info {
    /// Contador de 3,579545 MHz e se tem 32 bits em vez de 24.
    pub pm_timer: Option<(Register, bool)>,
    pub hpet: Option<u64>,
    pub io_apics: Vec<IoApic>,
    overrides: Vec<(u8, Line)>,
    /// Identificadores dos APICs locais dos núcleos que podem ser usados.
    pub cpus: Vec<u32>,
    /// Registrador e valor que reiniciam a máquina.
    pub reset: Option<(Register, u8)>,
    pub power: Option<Power>,
}

/// Como desligar a máquina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Power {
    pub control: [Option<Register>; 2],
    /// Valores do estado S5 para cada registrador.
    pub off: [u8; 2],
    /// Porta e valor que passam o controle de energia ao sistema.
    pub enable: Option<(u16, u8)>,
}

pub const PM_TIMER_HZ: u64 = 3_579_545;

fn table(read: Read, at: u64) -> Option<Vec<u8>> {
    let size = u32_at(&read(at, HEADER)?, 4)? as usize;
    (HEADER..=MAX_TABLE).contains(&size).then(|| read(at, size))?
}

impl Info {
    /// Lê a partir do endereço da RSDP. O que faltar ou estiver malformado fica vazio.
    pub fn new(rsdp: u64, read: Read) -> Self {
        let mut info = Self::default();
        let mut code = Vec::new();
        for t in Self::tables(rsdp, read).unwrap_or_default() {
            match &t[..4] {
                b"FACP" => {
                    info.fixed(&t);
                    let dsdt = u64_at(&t, 140).filter(|&a| a != 0).or(u32_at(&t, 40).map(u64::from));
                    // Vale a DSDT; as SSDT só completam.
                    code.splice(..0, dsdt.and_then(|a| table(read, a)));
                }
                b"APIC" => info.interrupts(&t),
                b"HPET" => {
                    info.hpet = match Register::parse(&t, 40) {
                        Some(Register::Memory(a)) => Some(a),
                        _ => None,
                    }
                }
                b"SSDT" => code.push(t),
                _ => {}
            }
        }
        let off = code.iter().find_map(|c| shutdown_values(c));
        info.power = info.power.zip(off).map(|(p, off)| Power { off, ..p });
        info
    }

    fn tables(rsdp: u64, read: Read) -> Option<Vec<Vec<u8>>> {
        let r = read(rsdp, 20)?;
        if &r[..8] != b"RSD PTR " || r.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 {
            return None;
        }
        let new = if r[15] >= 2 { u64_at(&read(rsdp, 36)?, 24).filter(|&a| a != 0) } else { None };
        let (root, width) = match new {
            Some(a) => (a, 8),
            None => (u32_at(&r, 16)?.into(), 4),
        };
        let root = table(read, root)?;
        let entry = |e: &[u8]| if width == 8 { u64_at(e, 0) } else { u32_at(e, 0).map(u64::from) };
        Some(root[HEADER..].chunks_exact(width).filter_map(entry).filter_map(|a| table(read, a)).collect())
    }

    fn fixed(&mut self, t: &[u8]) {
        let flags = u32_at(t, 112).unwrap_or(0);
        self.pm_timer = Register::either(t, 208, 76).map(|r| (r, flags & 1 << 8 != 0));
        if flags & 1 << 10 != 0 {
            self.reset = Register::parse(t, 116).zip(t.get(128).copied());
        }
        let control = [Register::either(t, 172, 64), Register::either(t, 184, 68)];
        let enable = u32_at(t, 48).and_then(|p| u16::try_from(p).ok()).filter(|&p| p != 0);
        self.power = control[0].map(|_| Power {
            control,
            off: [0; 2],
            enable: enable.zip(t.get(52).copied()).filter(|(_, v)| *v != 0),
        });
    }

    fn interrupts(&mut self, t: &[u8]) {
        let mut rest = t.get(44..).unwrap_or_default();
        while let [kind, len, ..] = *rest
            && let Some((e, next)) = rest.split_at_checked(len.into())
            && len >= 2
        {
            // Presente, ou que pode ser ligado depois.
            let usable = |at| u32_at(e, at).is_some_and(|f| f & 1 != 0);
            match kind {
                0 if usable(4) => self.cpus.push(e[3].into()),
                9 if usable(8) => self.cpus.extend(u32_at(e, 4)),
                1 => {
                    let found = u32_at(e, 4).zip(u32_at(e, 8));
                    self.io_apics.extend(found.map(|(address, first)| IoApic { address, first }));
                }
                2 => {
                    if let (Some(input), Some(flags)) = (u32_at(e, 4), u16_at(e, 8)) {
                        let line = Line { input, active_low: flags & 3 == 3, level: flags >> 2 & 3 == 3 };
                        self.overrides.push((e[3], line));
                    }
                }
                _ => {}
            }
            rest = next;
        }
    }

    /// Para onde vai uma das 16 linhas antigas.
    pub fn line(&self, irq: u8) -> Line {
        let own = self.overrides.iter().find(|(i, _)| *i == irq).map(|(_, l)| *l);
        own.unwrap_or(Line { input: irq.into(), active_low: false, level: false })
    }
}

/// Procura `Name (_S5, Package () {a, b, ...})` no código, sem interpretar o resto.
fn shutdown_values(code: &[u8]) -> Option<[u8; 2]> {
    const NAME: u8 = 0x08;
    const PACKAGE: u8 = 0x12;
    code.windows(5).enumerate().filter(|(_, w)| w == b"_S5_\x12").find_map(|(i, _)| {
        let before = &code[..i];
        if !(before.ends_with(&[NAME]) || before.ends_with(&[NAME, b'\\'])) {
            return None;
        }
        debug_assert_eq!(code[i + 4], PACKAGE);
        // O tamanho ocupa de um a quatro bytes, conforme os dois bits altos do primeiro.
        let size = 1 + usize::from(code.get(i + 5)? >> 6);
        let mut rest = code.get(i + 5 + size + 1..)?;
        let mut value = || {
            let (v, used) = match *rest {
                [v @ (0 | 1), ..] => (v, 1),
                [0x0a, v, ..] => (v, 2),
                _ => return None,
            };
            rest = &rest[used..];
            Some(v)
        };
        let first = value()?;
        Some([first, value().unwrap_or(first)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    fn header(sig: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut t = vec![0; HEADER];
        t[..4].copy_from_slice(sig);
        t[4..8].copy_from_slice(&((HEADER + body.len()) as u32).to_le_bytes());
        t.extend_from_slice(body);
        t
    }

    fn put(m: &mut [u8], at: usize, b: &[u8]) {
        m[at..at + b.len()].copy_from_slice(b);
    }

    fn machine() -> Vec<u8> {
        let mut m = vec![0; 0x8000];
        let mut r = *b"RSD PTR \0FUSAO \x02\0\0\0\0\x24\0\0\0\0\x10\0\0\0\0\0\0\0\0\0\0";
        r[8] = 0u8.wrapping_sub(r[..20].iter().fold(0, |s: u8, b| s.wrapping_add(*b)));
        put(&mut m, 0x100, &r);
        let list: Vec<u8> = [0x2000u64, 0x3000, 0x4000, 0x7_0000].iter().flat_map(|a| a.to_le_bytes()).collect();
        put(&mut m, 0x1000, &header(b"XSDT", &list));
        let mut f = header(b"FACP", &[0; 208]);
        put(&mut f, 40, &0x5000u32.to_le_bytes());
        put(&mut f, 48, &0xb2u32.to_le_bytes());
        f[52] = 0xa0;
        put(&mut f, 64, &0x604u32.to_le_bytes());
        put(&mut f, 76, &0x608u32.to_le_bytes());
        put(&mut f, 112, &(1u32 << 8 | 1 << 10).to_le_bytes());
        put(&mut f, 116, &[1, 8, 0, 1, 0xf9, 0x0c, 0, 0, 0, 0, 0, 0, 0x0f]);
        put(&mut m, 0x2000, &f);
        let mut a = vec![0; 8];
        a.extend([0, 8, 0, 0, 1, 0, 0, 0, 0, 8, 1, 2, 0, 0, 0, 0]);
        a.extend([1, 12, 0, 0, 0, 0, 0xc0, 0xfe, 0, 0, 0, 0]);
        a.extend([2, 10, 0, 9, 9, 0, 0, 0, 0x0f, 0]);
        a.extend([9, 16, 0, 0, 0x2c, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        put(&mut m, 0x3000, &header(b"APIC", &a));
        put(&mut m, 0x4000, &header(b"HPET", &[0, 0, 0, 0, 0, 64, 0, 0, 0, 0, 0xd0, 0xfe, 0, 0, 0, 0]));
        put(&mut m, 0x5000, &header(b"DSDT", b"xx_S5_\x12\x08_S5_\x12\x06\x04\x0a\x05\x01\0\0"));
        m
    }

    fn info(m: &[u8]) -> Info {
        Info::new(0x100, &|at, len| m.get(at as usize..at as usize + len).map(Vec::from))
    }

    #[test]
    fn reads_a_machine() {
        let i = info(&machine());
        assert_eq!(i.pm_timer, Some((Register::Port(0x608), true)));
        assert_eq!(i.hpet, Some(0xfed0_0000));
        assert_eq!(i.cpus, [0, 300]);
        assert_eq!(i.io_apics, [IoApic { address: 0xfec0_0000, first: 0 }]);
        assert_eq!(i.line(9), Line { input: 9, active_low: true, level: true });
        assert_eq!(i.line(1), Line { input: 1, active_low: false, level: false });
        assert_eq!(i.reset, Some((Register::Port(0xcf9), 0x0f)));
        let control = [Some(Register::Port(0x604)), None];
        assert_eq!(i.power, Some(Power { control, off: [5, 1], enable: Some((0xb2, 0xa0)) }));
    }

    /// Uma tabela errada não pode derrubar o kernel antes de ele mostrar qualquer coisa.
    #[test]
    fn survives_damage() {
        let good = machine();
        let mut seed = 1u64;
        for _ in 0..20_000 {
            let mut m = good.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let page = [0x1000, 0x2000, 0x3000, 0x4000, 0x5000][(seed >> 60) as usize % 5];
                m[page + (seed >> 40) as usize % 250] = (seed >> 32) as u8;
            }
            info(&m);
        }
        assert!(Info::new(0x9_0000, &|_, _| None).power.is_none());
    }
}
