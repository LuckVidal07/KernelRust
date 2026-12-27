//! Sequências de controle de terminal (ECMA-48), que os programas usam para cores e para
//! mover o cursor.

/// O que fazer com mais um caractere recebido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Faz parte de uma sequência ainda incompleta, ou de uma que não tem efeito aqui.
    Nothing,
    Show(char),
    /// Cor do texto em RGB; `None` é a normal.
    Color(Option<u32>),
    /// Movimento em colunas e linhas.
    Move(i32, i32),
    Column(usize),
    /// Coluna e linha, a partir de zero.
    Goto(usize, usize),
    /// Apaga do cursor ao fim (0), do começo ao cursor (1) ou tudo (2).
    EraseLine(u32),
    EraseScreen(u32),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Text,
    Escape,
    Numbers,
    /// Depois de `ESC ]`: um texto para o terminal, como o título da janela.
    Title,
    /// Um caractere a pular, como em `ESC ( B`.
    Skip,
}

const MAX: usize = 16;
pub struct Parser {
    state: State,
    numbers: [u32; MAX],
    count: usize,
    /// Sequência particular, como `ESC [ ? 25 h`.
    private: bool,
}

/// As 16 cores básicas, em tons legíveis sobre fundo escuro.
const BASIC: [u32; 16] = [
    0x5c_63_70, 0xe0_5a_5a, 0x8f_c9_6b, 0xe0_b4_4c, 0x5c_9c_e8, 0xc0_78_d8, 0x4c_c0_c0, 0xd8_de_e9, //
    0x80_88_98, 0xff_7b_7b, 0xa8_e0_84, 0xff_d0_6b, 0x7c_b8_ff, 0xdc_98_f0, 0x70_dc_dc, 0xff_ff_ff,
];
/// Tabela de 256 cores: as básicas, um cubo de 6×6×6 e 24 tons de cinza.
fn indexed(n: u32) -> u32 {
    match n {
        0..16 => BASIC[n as usize],
        16..232 => {
            let level = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
            let n = n - 16;
            level(n / 36) << 16 | level(n / 6 % 6) << 8 | level(n % 6)
        }
        _ => (8 + 10 * (n.min(255) - 232)) * 0x1_01_01,
    }
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}
impl Parser {
    pub const fn new() -> Self {
        Self { state: State::Text, numbers: [0; MAX], count: 0, private: false }
    }

    pub fn feed(&mut self, c: char) -> Step {
        if c == '\u{1b}' {
            self.state = State::Escape;
            return Step::Nothing;
        }
        match self.state {
            State::Text => return Step::Show(c),
            State::Escape => {
                self.state = match c {
                    '[' => {
                        (self.numbers, self.count, self.private) = ([0; MAX], 0, false);
                        State::Numbers
                    }
                    ']' => State::Title,
                    '(' | ')' => State::Skip,
                    _ => State::Text,
                };
            }
            State::Skip => self.state = State::Text,
            State::Title => {
                if c == '\u{7}' {
                    self.state = State::Text;
                }
            }
            State::Numbers => match c {
                '0'..='9' => {
                    if let Some(n) = self.numbers.get_mut(self.count) {
                        *n = n.saturating_mul(10).saturating_add(c as u32 - '0' as u32);
                    }
                }
                ';' | ':' => self.count += 1,
                '<'..='?' => self.private = true,
                '@'..='~' => {
                    self.state = State::Text;
                    return self.finish(c);
                }
                ' '..='/' => {}
                // Um caractere de controle no meio desiste da sequência.
                _ => {
                    self.state = State::Text;
                    return Step::Show(c);
                }
            },
        }
        Step::Nothing
    }

    fn finish(&self, c: char) -> Step {
        if self.private {
            return Step::Nothing;
        }
        let first = self.numbers[0];
        let steps = i32::try_from(first.clamp(1, 10_000)).unwrap_or(1);
        let position = |n: u32| n.saturating_sub(1) as usize;
        match c {
            'm' => self.color(),
            'A' => Step::Move(0, -steps),
            'B' => Step::Move(0, steps),
            'C' => Step::Move(steps, 0),
            'D' => Step::Move(-steps, 0),
            'G' => Step::Column(position(first)),
            'H' | 'f' => Step::Goto(position(self.numbers[1]), position(first)),
            'J' => Step::EraseScreen(first),
            'K' => Step::EraseLine(first),
            _ => Step::Nothing,
        }
    }

    fn color(&self) -> Step {
        let list = &self.numbers[..(self.count + 1).min(MAX)];
        let (mut step, mut i) = (Step::Nothing, 0);
        while let Some(&n) = list.get(i) {
            i += 1;
            match n {
                0 | 39 => step = Step::Color(None),
                30..=37 => step = Step::Color(Some(BASIC[n as usize - 30])),
                90..=97 => step = Step::Color(Some(BASIC[n as usize - 90 + 8])),
                // Texto e fundo; o fundo não muda, mas os números dele precisam ser pulados.
                38 | 48 => {
                    let rgb = match list[i..] {
                        [5, k, ..] => {
                            i += 2;
                            indexed(k)
                        }
                        [2, r, g, b, ..] => {
                            i += 4;
                            r.min(255) << 16 | g.min(255) << 8 | b.min(255)
                        }
                        _ => break,
                    };
                    if n == 38 {
                        step = Step::Color(Some(rgb));
                    }
                }
                _ => {}
            }
        }
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str) -> impl Iterator<Item = Step> {
        let mut p = Parser::new();
        s.chars().map(move |c| p.feed(c)).filter(|s| *s != Step::Nothing).collect::<std::vec::Vec<_>>().into_iter()
    }

    #[test]
    fn colors() {
        assert!(run("\x1b[31ma\x1b[0m").eq([Step::Color(Some(BASIC[1])), Step::Show('a'), Step::Color(None)]));
        assert!(run("\x1b[1;92m\x1b[m").eq([Step::Color(Some(BASIC[10])), Step::Color(None)]));
        assert!(run("\x1b[48;5;31;38;2;1;2;3m").eq([Step::Color(Some(0x01_02_03))]));
        assert!(run("\x1b[38;5;196m\x1b[38;5;255m").eq([0xff_00_00, 0xee_ee_ee].map(|c| Step::Color(Some(c)))));
        // Só o fundo, ou listas incompletas, não mudam nada.
        assert!(run("\x1b[48;5;1m\x1b[38;5m\x1b[4m").eq([]));
    }

    #[test]
    fn movement_and_the_rest() {
        assert!(run("\x1b[2A\x1b[D\x1b[5G").eq([Step::Move(0, -2), Step::Move(-1, 0), Step::Column(4)]));
        assert!(run("\x1b[H\x1b[3;7H").eq([Step::Goto(0, 0), Step::Goto(6, 2)]));
        assert!(run("\x1b[2J\x1b[K").eq([Step::EraseScreen(2), Step::EraseLine(0)]));
        assert!(run("\x1b[?25l\x1b]0;nome\x07\x1b(Bz\x1b[3\n").eq([Step::Show('z'), Step::Show('\n')]));
        let long = "\x1b[99999999999999;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1m";
        assert!(run(long).eq([]));
    }
}
