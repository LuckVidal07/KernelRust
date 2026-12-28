//! Formatos de som dos programas Windows, e a conversão deles para o único que o kernel toca:
//! 48 kHz, 16 bits, dois canais.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::vec::Vec;

pub type Frame = [i16; 2];
pub const RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    U8,
    I16,
    I24,
    I32,
    F32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub kind: Kind,
    pub channels: u16,
    pub rate: u32,
}

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;
/// O fim comum aos subtipos de `WAVEFORMATEXTENSIBLE`, depois dos dois bytes do formato.
const SUBTYPE: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71];

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl Format {
    /// Tamanho de `WAVEFORMATEXTENSIBLE`.
    pub const LARGEST: usize = 40;

    /// Lê um `WAVEFORMATEX` ou `WAVEFORMATEXTENSIBLE`. `None` se não for um que tocamos.
    pub fn parse(b: &[u8]) -> Option<Self> {
        let (mut tag, channels, rate, bits) = (u16_at(b, 0)?, u16_at(b, 2)?, u32_at(b, 4)?, u16_at(b, 14)?);
        if tag == EXTENSIBLE {
            if b.get(26..40)? != SUBTYPE {
                return None;
            }
            tag = u16_at(b, 24)?;
        }
        let kind = match (tag, bits) {
            (PCM, 8) => Kind::U8,
            (PCM, 16) => Kind::I16,
            (PCM, 24) => Kind::I24,
            (PCM, 32) => Kind::I32,
            (FLOAT, 32) => Kind::F32,
            _ => return None,
        };
        let f = Self { kind, channels, rate };
        let good = (1..=8).contains(&channels) && (1000..=384_000).contains(&rate);
        (good && usize::from(u16_at(b, 12)?) == f.frame()).then_some(f)
    }

    /// Escreve um `WAVEFORMATEXTENSIBLE`.
    pub fn write(&self) -> [u8; Self::LARGEST] {
        let mut b = [0; Self::LARGEST];
        let frame = self.frame() as u16;
        let bits = frame / self.channels * 8;
        let tag = if self.kind == Kind::F32 { FLOAT } else { PCM };
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, &EXTENSIBLE.to_le_bytes());
        put(2, &self.channels.to_le_bytes());
        put(4, &self.rate.to_le_bytes());
        put(8, &(self.rate * u32::from(frame)).to_le_bytes());
        put(12, &frame.to_le_bytes());
        put(14, &bits.to_le_bytes());
        put(16, &22u16.to_le_bytes());
        put(18, &bits.to_le_bytes());
        // Que alto-falantes: da esquerda e da direita.
        put(20, &((1u32 << self.channels) - 1).to_le_bytes());
        put(24, &tag.to_le_bytes());
        put(26, &SUBTYPE);
        b
    }

    fn sample(self) -> usize {
        match self.kind {
            Kind::U8 => 1,
            Kind::I16 => 2,
            Kind::I24 => 3,
            Kind::I32 | Kind::F32 => 4,
        }
    }

    /// Bytes de uma amostra de todos os canais.
    pub fn frame(self) -> usize {
        self.sample() * usize::from(self.channels)
    }

    /// O valor que é silêncio, repetido em todos os bytes.
    pub fn silence(self) -> u8 {
        if self.kind == Kind::U8 { 0x80 } else { 0 }
    }

    /// Uma amostra, entre -1 e 1.
    fn read(self, b: &[u8]) -> f32 {
        const HALF: f32 = 32768.0;
        match (self.kind, b) {
            (Kind::U8, &[a]) => (f32::from(a) - 128.0) / 128.0,
            (Kind::I16, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / HALF,
            (Kind::I24, &[a, b, c]) => i32::from_le_bytes([0, a, b, c]) as f32 / (HALF * 65536.0),
            (Kind::I32, &[a, b, c, d]) => i32::from_le_bytes([a, b, c, d]) as f32 / (HALF * 65536.0),
            (Kind::F32, &[a, b, c, d]) => {
                let v = f32::from_le_bytes([a, b, c, d]);
                if v.is_finite() { v } else { 0.0 }
            }
            _ => 0.0,
        }
    }

    /// Junta os canais em dois. A ordem é a do Windows: frente, centro, graves, trás e lados.
    fn stereo(self, frame: &[u8]) -> [f32; 2] {
        const SIDE: f32 = 0.707;
        let mut v = [0.0; 8];
        v.iter_mut().zip(frame.chunks_exact(self.sample())).for_each(|(v, b)| *v = self.read(b));
        let [l, r, ..] = v;
        match self.channels {
            1 => [l, l],
            2 => [l, r],
            4 => [l + SIDE * v[2], r + SIDE * v[3]],
            // Os graves já estão nas outras; com 3 e 5 canais não há o dos graves.
            n => {
                let rest = if n >= 6 { 4 } else { 3 };
                let mut out = [l + SIDE * v[2], r + SIDE * v[2]];
                (rest..n.into()).for_each(|i| out[(i - rest) % 2] += SIDE * v[i]);
                out
            }
        }
    }
}

/// Amostras vizinhas usadas de cada lado, na menor das duas frequências.
const SIDE: usize = 12;

/// Converte um som contínuo, entregue em pedaços de qualquer tamanho.
pub struct Converter {
    format: Format,
    /// Frequência de saída e de entrada, divididas pelo que têm em comum.
    ratio: [usize; 2],
    /// Um filtro para cada posição possível entre duas amostras.
    filters: Vec<f32>,
    side: usize,
    /// Entrada que ainda vai ser usada, e a posição da próxima saída nela.
    input: Vec<[f32; 2]>,
    phase: usize,
}

/// Seno de `x` meias-voltas.
fn sin_pi(x: f32) -> f32 {
    let turns = (x / 2.0) as i32 as f32;
    let mut x = x - 2.0 * turns;
    if x > 1.0 {
        x -= 2.0;
    } else if x < -1.0 {
        x += 2.0;
    }
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let half = if x * sign > 0.5 { 1.0 - x * sign } else { x * sign };
    let a = half * core::f32::consts::PI;
    let s = a * a;
    sign * a * (1.0 - s / 6.0 * (1.0 - s / 20.0 * (1.0 - s / 42.0 * (1.0 - s / 72.0 * (1.0 - s / 110.0)))))
}

fn common(a: usize, b: usize) -> usize {
    if b == 0 { a } else { common(b, a % b) }
}

fn sample(v: f32) -> i16 {
    let v = v * 32768.0;
    // A conversão já limita o resultado; falta arredondar.
    (v + if v < 0.0 { -0.5 } else { 0.5 }) as i16
}

impl Converter {
    pub fn new(format: Format) -> Self {
        let (out, mut rate) = (RATE as usize, format.rate as usize);
        if out / common(out, rate) > 1000 {
            // Frequência incomum: a mais próxima com uma tabela pequena, 0,2% ao lado no máximo.
            rate = ((rate + 24) / 48 * 48).max(48);
        }
        let g = common(out, rate);
        let ratio = [out / g, rate / g];
        // Ao diminuir a frequência, o filtro também tira o que não cabe na nova.
        let cut = if rate > out { out as f32 / rate as f32 } else { 1.0 } * 0.95;
        let side = if ratio == [1, 1] { 0 } else { (SIDE * rate).div_ceil(out).max(SIDE) };
        let mut filters = Vec::with_capacity(ratio[0] * side * 2);
        for phase in 0..if side == 0 { 0 } else { ratio[0] } {
            let start = filters.len();
            for tap in 0..2 * side {
                let x = tap as f32 - (side as f32 - 1.0) - phase as f32 / ratio[0] as f32;
                let near = x.abs() < 1e-4;
                let wave = if near { cut } else { sin_pi(x * cut) / (x * core::f32::consts::PI) };
                // Janela de Hann: cos²(πx/2L).
                let edge = sin_pi(0.5 + x / (2.0 * side as f32));
                filters.push(wave * edge * edge);
            }
            let sum: f32 = filters[start..].iter().sum();
            filters[start..].iter_mut().for_each(|f| *f /= sum);
        }
        let mut c = Self { format, ratio, filters, side, input: Vec::new(), phase: 0 };
        c.reset();
        c
    }

    /// Esquece o que veio antes.
    pub fn reset(&mut self) {
        self.input.clear();
        self.input.resize(self.side.saturating_sub(1), [0.0; 2]);
        self.phase = 0;
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Quantas amostras `count` da entrada viram, no máximo.
    pub fn most(&self, count: usize) -> usize {
        (count * self.ratio[0]).div_ceil(self.ratio[1]) + 1
    }

    /// E o contrário: a quantas da entrada `count` da saída equivalem.
    pub fn back(&self, count: u64) -> u64 {
        count * self.ratio[1] as u64 / self.ratio[0] as u64
    }

    /// Converte `data`, que tem amostras inteiras, e acrescenta a `out`.
    pub fn convert(&mut self, data: &[u8], out: &mut Vec<Frame>) {
        let format = self.format;
        let frames = data.chunks_exact(format.frame()).map(|f| format.stereo(f));
        if self.side == 0 {
            return out.extend(frames.map(|f| f.map(sample)));
        }
        self.input.extend(frames);
        self.run(out);
    }

    /// Entrega o que ainda esperava pelas amostras seguintes.
    pub fn finish(&mut self, out: &mut Vec<Frame>) {
        self.input.extend(core::iter::repeat_n([0.0; 2], self.side));
        self.run(out);
        self.reset();
    }

    fn run(&mut self, out: &mut Vec<Frame>) {
        let taps = 2 * self.side;
        let mut at = 0;
        while let Some(near) = self.input.get(at..at + taps) {
            let filter = &self.filters[self.phase * taps..][..taps];
            let mut sum = [0.0; 2];
            for (f, v) in filter.iter().zip(near) {
                sum[0] += f * v[0];
                sum[1] += f * v[1];
            }
            out.push(sum.map(sample));
            self.phase += self.ratio[1];
            at += self.phase / self.ratio[0];
            self.phase %= self.ratio[0];
        }
        // Ao diminuir muito a frequência, a próxima pode ficar além do que já chegou.
        let used = at.min(self.input.len());
        self.input.drain(..used);
        // `at` só passa do fim se um passo for maior que o filtro, o que `side` impede.
        debug_assert_eq!(used, at);
    }
}

/// Formato e dados de um arquivo WAV.
pub fn wav(file: &[u8]) -> Option<(Format, &[u8])> {
    if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    loop {
        let len = u32_at(file, at + 4)? as usize;
        let body = file.get(at + 8..)?;
        // Alguns programas gravam um tamanho maior que o arquivo.
        let body = &body[..len.min(body.len())];
        match &file[at..at + 4] {
            b"fmt " => format = Some(Format::parse(body)?),
            b"data" => {
                let f = format?;
                return Some((f, &body[..body.len() / f.frame() * f.frame()]));
            }
            _ => {}
        }
        at = at.checked_add(8)?.checked_add(len)?.checked_add(len % 2)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, count: usize) -> Vec<u8> {
        let v = |i: usize| (i as f64 * hz * std::f64::consts::TAU / f64::from(rate)).sin() as f32 * 0.5;
        (0..count).flat_map(|i| [v(i), -v(i)]).flat_map(f32::to_le_bytes).collect()
    }

    #[test]
    fn formats_round_trip() {
        for kind in [Kind::U8, Kind::I16, Kind::I24, Kind::I32, Kind::F32] {
            let f = Format { kind, channels: 2, rate: 44_100 };
            assert_eq!(Format::parse(&f.write()), Some(f));
        }
        // O formato curto, de 16 bytes.
        let mut short = Format { kind: Kind::I16, channels: 1, rate: 8000 }.write();
        short[..2].copy_from_slice(&PCM.to_le_bytes());
        assert_eq!(Format::parse(&short[..16]).unwrap().rate, 8000);
        short[14] = 12;
        assert_eq!(Format::parse(&short[..16]), None);
        for n in 0..16 {
            assert_eq!(Format::parse(&short[..n]), None);
        }
    }

    #[test]
    fn samples_and_channels() {
        let one = |kind, channels, data: &[u8]| {
            let mut out = Vec::new();
            Converter::new(Format { kind, channels, rate: RATE }).convert(data, &mut out);
            out
        };
        assert_eq!(one(Kind::U8, 1, &[0, 128, 255]), [[-32768; 2], [0; 2], [32512; 2]]);
        assert_eq!(one(Kind::I24, 2, &[0, 0, 0x40, 0, 0, 0xc0]), [[16384, -16384]]);
        assert_eq!(one(Kind::I32, 1, &[0, 0, 0, 0x80]), [[-32768; 2]]);
        let floats: Vec<u8> = [2.0f32, f32::NAN].into_iter().flat_map(f32::to_le_bytes).collect();
        assert_eq!(one(Kind::F32, 2, &floats), [[32767, 0]]);
        // 5.1: só o centro, só os graves e só o de trás à direita.
        let six = |i: usize| (0..6).flat_map(|n| if n == i { [0, 0x40] } else { [0, 0] }).collect::<Vec<u8>>();
        assert_eq!(one(Kind::I16, 6, &[six(2), six(3), six(5)].concat()), [[11583; 2], [0; 2], [0, 11583]]);
    }

    /// Cada frequência comum vira 48 kHz com a mesma nota, com um erro inaudível.
    #[test]
    fn other_rates_keep_the_note() {
        for rate in [8000, 11_025, 22_050, 32_000, 44_100, 88_200, 96_000, 192_000, 44_056] {
            let f = Format { kind: Kind::F32, channels: 2, rate };
            let mut c = Converter::new(f);
            let data = tone(rate, 1000.0, rate as usize / 4);
            let mut out = Vec::new();
            // Em pedaços desiguais: não pode haver emenda.
            let mut rest = &data[..];
            for n in (1..).map(|i| i * 37 % 1000 * f.frame()) {
                let (now, later) = rest.split_at(n.min(rest.len()));
                let before = out.len();
                c.convert(now, &mut out);
                assert!(out.len() - before <= c.most(now.len() / f.frame()), "{rate}");
                rest = later;
                if rest.is_empty() {
                    break;
                }
            }
            c.finish(&mut out);
            assert!(out.len().abs_diff(12_000) <= 12, "{rate}: {}", out.len());
            let hz = 1000.0 * f64::from(rate) / c.ratio[1] as f64 * c.ratio[0] as f64 / 48_000.0;
            let worst = (200..11_800).map(|i| {
                let want = (i as f64 / 48_000.0 * std::f64::consts::TAU * (1000.0 / hz * 1000.0)).sin() * 16384.0;
                (f64::from(out[i][0]) - want).abs()
            });
            let worst = worst.fold(0.0, f64::max);
            assert!(worst < 60.0 && out[500][0].abs_diff(-out[500][1]) <= 1, "{rate}: {worst}");
        }
    }

    /// O que não cabe na frequência nova some, em vez de virar outra nota.
    #[test]
    fn removes_what_does_not_fit() {
        let mut c = Converter::new(Format { kind: Kind::F32, channels: 2, rate: 96_000 });
        let mut out = Vec::new();
        c.convert(&tone(96_000, 30_000.0, 9600), &mut out);
        assert!(out[100..].iter().all(|f| f[0].abs() < 200), "{:?}", out[100..].iter().map(|f| f[0]).max());
    }

    #[test]
    fn wav_files() {
        let format = Format { kind: Kind::I16, channels: 1, rate: 8000 }.write();
        let chunk = |name: &[u8], body: &[u8]| {
            let mut c = [name, &(body.len() as u32).to_le_bytes(), body].concat();
            c.resize(c.len().next_multiple_of(2), 0);
            c
        };
        let file = [
            b"RIFF____WAVE".to_vec(),
            chunk(b"LIST", b"abc"),
            chunk(b"fmt ", &format),
            chunk(b"data", &[1, 0, 2, 0, 9]),
        ]
        .concat();
        let (f, data) = wav(&file).unwrap();
        assert_eq!((f.rate, data), (8000, &[1u8, 0, 2, 0][..]));
        for n in 0..file.len() {
            wav(&file[..n]);
        }
        let mut broken = file.clone();
        broken[16..20].fill(0xff);
        assert!(wav(&broken).is_none());
    }
}
