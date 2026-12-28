//! O codec HD Audio: um grafo de conversores, misturadores e conectores ("widgets"), descrito
//! por ele mesmo. Segue a especificação "High Definition Audio" 1.0a da Intel, capítulo 7.

use alloc::vec::Vec;

/// Envia comandos a um codec e devolve as respostas. `None` se ele não responder.
pub trait Codec {
    /// `verb` são os 20 bits do comando.
    fn send(&mut self, node: u8, verb: u32) -> Option<u32>;
}

// Comandos.
const PARAMETER: u32 = 0xf00;
const CONNECTIONS: u32 = 0xf02;
const PIN_CONFIG: u32 = 0xf1c;
const SELECT: u32 = 0x701;
const POWER: u32 = 0x705;
const STREAM: u32 = 0x706;
const PIN_CONTROL: u32 = 0x707;
const EXTERNAL_AMP: u32 = 0x70c;
/// Estes dois têm 4 bits, com 16 de argumento.
const FORMAT: u32 = 0x2;
const AMPLIFIER: u32 = 0x3;

// Parâmetros.
const CHILDREN: u32 = 0x04;
const GROUP_TYPE: u32 = 0x05;
const WIDGET: u32 = 0x09;
const PIN: u32 = 0x0c;
const INPUT_AMP: u32 = 0x0d;
const CONNECTION_COUNT: u32 = 0x0e;
const OUTPUT_AMP: u32 = 0x12;

const AUDIO_GROUP: u32 = 1;
/// Caminhos mais longos que isto não existem em codecs comuns.
const DEEPEST: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Converter,
    Mixer,
    Selector,
    Pin,
    Other,
}

struct Widget {
    node: u8,
    caps: u32,
    kind: Kind,
    from: Vec<u8>,
}

impl Widget {
    fn digital(&self) -> bool {
        self.caps & 1 << 9 != 0
    }
}

pub fn ask(c: &mut impl Codec, node: u8, parameter: u32) -> Option<u32> {
    c.send(node, PARAMETER << 8 | parameter)
}

/// Nós filhos de um nó.
fn children(c: &mut impl Codec, node: u8) -> Option<core::ops::Range<u8>> {
    let r = ask(c, node, CHILDREN)?;
    let (first, count) = ((r >> 16) as u8, r as u8);
    Some(first..first.saturating_add(count))
}

/// De onde um widget pode receber som.
fn connections(c: &mut impl Codec, node: u8) -> Vec<u8> {
    let head = ask(c, node, CONNECTION_COUNT).unwrap_or(0);
    let (long, count) = (head & 0x80 != 0, (head & 0x7f) as u8);
    let (bits, each) = if long { (16, 2) } else { (8, 4) };
    let mut out: Vec<u8> = Vec::new();
    for i in 0..count {
        let Some(r) = c.send(node, CONNECTIONS << 8 | u32::from(i - i % each)) else { break };
        let entry = r >> (u32::from(i % each) * bits) & ((1 << bits) - 1);
        // O bit mais alto diz que esta é a última de uma faixa que começa depois da anterior.
        let (range, to) = (entry >> (bits - 1) != 0, (entry & 0x7f) as u8);
        match out.last() {
            Some(&last) if range && to > last => out.extend(last + 1..=to),
            _ => out.push(to),
        }
    }
    out
}

/// Liga o codec e devolve o grupo de áudio dele.
pub fn power_on(c: &mut impl Codec) -> Option<u8> {
    let group = children(c, 0)?.find(|&n| ask(c, n, GROUP_TYPE).is_some_and(|t| t & 0xff == AUDIO_GROUP))?;
    c.send(group, POWER << 8)?;
    Some(group)
}

/// Quantos widgets o grupo tem, para o registro.
pub fn widgets(c: &mut impl Codec, group: u8) -> usize {
    children(c, group).map_or(0, |r| r.len())
}

fn read(c: &mut impl Codec, group: u8) -> Option<Vec<Widget>> {
    let nodes = children(c, group)?;
    let mut out = Vec::new();
    for node in nodes {
        let caps = ask(c, node, WIDGET)?;
        let kind = match caps >> 20 & 0xf {
            0 => Kind::Converter,
            2 => Kind::Mixer,
            3 => Kind::Selector,
            4 => Kind::Pin,
            _ => Kind::Other,
        };
        let from = if caps & 1 << 8 != 0 { connections(c, node) } else { Vec::new() };
        out.push(Widget { node, caps, kind, from });
    }
    Some(out)
}

/// O caminho mais curto de um conector até um conversor, começando pelo conector.
fn path(all: &[Widget], pin: usize) -> Option<Vec<usize>> {
    let mut paths = alloc::vec![alloc::vec![pin]];
    for _ in 0..DEEPEST {
        let mut longer = Vec::new();
        for p in paths {
            for from in &all[*p.last()?].from {
                let Some(i) = all.iter().position(|w| w.node == *from).filter(|i| !p.contains(i)) else { continue };
                let next: Vec<usize> = p.iter().copied().chain([i]).collect();
                match all[i].kind {
                    Kind::Converter if !all[i].digital() => return Some(next),
                    Kind::Mixer | Kind::Selector => longer.push(next),
                    _ => {}
                }
            }
        }
        // Os misturadores de um codec podem levar uns aos outros.
        longer.truncate(256);
        paths = longer;
    }
    None
}

/// Ajusta um amplificador: 0 dB, ou mudo.
fn amplify(c: &mut impl Codec, group: u8, w: &Widget, input: Option<usize>, on: bool) {
    let (has, parameter, way) = match input {
        Some(_) => (w.caps & 1 << 1 != 0, INPUT_AMP, 1 << 14),
        None => (w.caps & 1 << 2 != 0, OUTPUT_AMP, 1 << 15),
    };
    if !has {
        return;
    }
    // Sem valores próprios, valem os do grupo.
    let source = if w.caps & 1 << 3 != 0 { w.node } else { group };
    let zero_db = ask(c, source, parameter).unwrap_or(0) & 0x7f;
    let state = if on { zero_db } else { 0x80 };
    let index = (input.unwrap_or(0) as u32 & 0xf) << 8;
    let both = 3 << 12;
    c.send(w.node, AMPLIFIER << 16 | way | both | index | state);
}

/// Prepara todas as saídas analógicas para tocar o canal `stream` do controlador. Devolve
/// quantas são. Caixas e fones tocam o mesmo.
pub fn prepare(c: &mut impl Codec, group: u8, stream: u8) -> Option<usize> {
    /// 48 kHz, 16 bits, dois canais.
    const STEREO: u32 = 0x0011;
    let all = read(c, group)?;
    let mut outputs = Vec::new();
    for (i, w) in all.iter().enumerate() {
        if w.kind != Kind::Pin || w.digital() {
            continue;
        }
        let (caps, config) = (ask(c, w.node, PIN)?, c.send(w.node, PIN_CONFIG << 8)?);
        let device = config >> 20 & 0xf;
        // 1 em cima: não há nada ligado a este conector na placa.
        let real = config >> 30 != 1;
        // Saída de linha, caixa ou fone.
        if caps & 1 << 4 != 0 && real && device <= 2 {
            outputs.push((i, caps, device));
        }
    }
    let mut ready = 0;
    for (pin, caps, device) in outputs {
        let Some(path) = path(&all, pin) else { continue };
        for (at, &i) in path.iter().enumerate() {
            let w = &all[i];
            c.send(w.node, POWER << 8);
            amplify(c, group, w, None, true);
            let Some(&next) = path.get(at + 1) else { continue };
            let chosen = w.from.iter().position(|&n| n == all[next].node).unwrap_or(0);
            if w.kind == Kind::Mixer {
                // Soma tudo que recebe: só o nosso som pode passar.
                (0..w.from.len()).for_each(|n| amplify(c, group, w, Some(n), n == chosen));
            } else {
                if w.from.len() > 1 {
                    c.send(w.node, SELECT << 8 | chosen as u32);
                }
                amplify(c, group, w, Some(chosen), true);
            }
        }
        let converter = all[*path.last()?].node;
        c.send(converter, FORMAT << 16 | STEREO);
        c.send(converter, STREAM << 8 | u32::from(stream) << 4);
        let node = all[pin].node;
        if caps & 1 << 16 != 0 {
            c.send(node, EXTERNAL_AMP << 8 | 2);
        }
        let headphone = if device == 2 && caps & 1 << 3 != 0 { 0x80 } else { 0 };
        c.send(node, PIN_CONTROL << 8 | 0x40 | headphone);
        ready += 1;
    }
    Some(ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Um codec de mentira: parâmetros por nó, conexões, configuração e o que foi mandado.
    #[derive(Default)]
    struct Fake {
        parameters: BTreeMap<(u8, u32), u32>,
        lists: BTreeMap<u8, Vec<u8>>,
        configs: BTreeMap<u8, u32>,
        sent: Vec<(u8, u32)>,
    }
    impl Codec for Fake {
        fn send(&mut self, node: u8, verb: u32) -> Option<u32> {
            let payload = verb & 0xff;
            Some(match verb >> 8 {
                PARAMETER if payload == CONNECTION_COUNT => self.lists.get(&node).map_or(0, |l| l.len() as u32),
                PARAMETER => *self.parameters.get(&(node, payload)).unwrap_or(&0),
                CONNECTIONS => {
                    let rest = self.lists[&node][payload as usize..].iter().take(4);
                    rest.enumerate().map(|(i, &n)| u32::from(n) << (8 * i)).sum()
                }
                PIN_CONFIG => *self.configs.get(&node).unwrap_or(&(1 << 30)),
                _ => {
                    self.sent.push((node, verb));
                    0
                }
            })
        }
    }
    impl Fake {
        fn widget(&mut self, node: u8, kind: u32, amps: u32, from: &[u8]) {
            let list = u32::from(!from.is_empty()) << 8;
            self.parameters.insert((node, WIDGET), kind << 20 | amps << 1 | 1 << 3 | list | 1);
            self.lists.insert(node, from.to_vec());
        }
        fn output(&mut self, node: u8, device: u32, from: &[u8]) {
            self.widget(node, 4, 0b10, from);
            self.parameters.insert((node, PIN), 1 << 16 | 1 << 4 | 1 << 3);
            self.configs.insert(node, device << 20);
        }
    }

    /// O arranjo dos codecs Realtek de PC de mesa (folha de dados do ALC887): conector,
    /// misturador e conversor, com um segundo misturador que traz as entradas.
    fn realtek() -> Fake {
        let mut c = Fake::default();
        c.parameters.insert((0, CHILDREN), 1 << 16 | 1);
        c.parameters.insert((1, GROUP_TYPE), 1);
        c.parameters.insert((1, CHILDREN), 2 << 16 | 0x1b);
        for n in 2..=0x1c {
            c.widget(n, 0xf, 0, &[]);
        }
        for (dac, mixer) in [(2, 0x0c), (3, 0x0d)] {
            c.widget(dac, 0, 0b10, &[]);
            c.parameters.insert((dac, OUTPUT_AMP), 0x57);
            c.widget(mixer, 2, 0b01, &[dac, 0x0b]);
        }
        c.widget(0x0b, 2, 0b01, &[0x18, 0x0c]);
        c.output(0x14, 0, &[0x0c, 0x0d]);
        c.output(0x1b, 2, &[0x0d, 0x0c]);
        // Uma entrada de microfone e um conector sem uso.
        c.output(0x18, 0xa, &[0x0c]);
        c.output(0x16, 0, &[0x0c]);
        c.configs.insert(0x16, 0x411111f0);
        c
    }

    #[test]
    fn finds_and_opens_every_output() {
        let mut c = realtek();
        let group = power_on(&mut c).unwrap();
        assert_eq!((group, widgets(&mut c, group)), (1, 0x1b));
        assert_eq!(prepare(&mut c, group, 1), Some(2));
        let sent = |node, verb| c.sent.contains(&(node, verb));
        // Caixa: conector 0x14, misturador 0x0c e conversor 2.
        assert!(sent(0x14, 0x707_40) && sent(0x14, 0x70c_02) && sent(0x14, 0x701_00));
        assert!(sent(2, 0x706_10) && sent(2, 0x2_0011) && sent(2, 0x3_b057));
        // No misturador passa só o conversor; o que vem das entradas fica mudo.
        assert!(sent(0x0c, 0x3_7000) && sent(0x0c, 0x3_7180));
        // Fone: com o amplificador próprio, pelo outro misturador.
        assert!(sent(0x1b, 0x707_c0) && sent(3, 0x706_10));
        // O microfone e o conector sem uso não são tocados.
        assert!(c.sent.iter().all(|s| s.0 != 0x18 && s.0 != 0x16));
    }

    #[test]
    fn connection_lists_may_have_ranges() {
        struct Ranges;
        impl Codec for Ranges {
            fn send(&mut self, _: u8, verb: u32) -> Option<u32> {
                Some(match verb {
                    0xf_000e => 3,
                    // 2 até 5, e 9.
                    0xf_0200 => 0x09_85_02,
                    _ => panic!("{verb:#x}"),
                })
            }
        }
        assert_eq!(connections(&mut Ranges, 7), [2, 3, 4, 5, 9]);
    }

    #[test]
    fn survives_nonsense() {
        struct Broken(u32);
        impl Codec for Broken {
            fn send(&mut self, _: u8, _: u32) -> Option<u32> {
                self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (self.0 >> 28 != 0).then_some(self.0)
            }
        }
        for seed in 0..200 {
            let mut c = Broken(seed);
            if let Some(g) = power_on(&mut c) {
                prepare(&mut c, g, 1);
            }
        }
    }
}
