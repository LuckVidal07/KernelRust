//! Do código de uma tecla (conjunto 1, com 0xE000 somado nas estendidas) à letra.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    American,
    /// Estados Unidos (Internacional): o americano com ' " ` ~ ^ como teclas mortas.
    International,
    Abnt2,
}

const CTRL: u16 = 0x1d;
const SHIFT_LEFT: u16 = 0x2a;
const SHIFT_RIGHT: u16 = 0x36;
const ALT: u16 = 0x38;
const CAPS: u16 = 0x3a;
const NUM: u16 = 0x45;
/// Somado ao código das teclas estendidas.
pub const EXTENDED: u16 = 0xe000;

/// Linhas do teclado a partir de cada código: sem e com Shift.
type Rows = [(u16, &'static str, &'static str)];

const AMERICAN: &Rows = &[
    (0x02, "1234567890-=", "!@#$%^&*()_+"),
    (0x10, "qwertyuiop[]", "QWERTYUIOP{}"),
    (0x1e, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
    (0x2b, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    (0x56, "\\", "|"),
];
const ABNT2: &Rows = &[
    (0x02, "1234567890-=", "!@#$%\u{a8}&*()_+"),
    (0x10, "qwertyuiop\u{b4}[", "QWERTYUIOP`{"),
    (0x1e, "asdfghjklç~'", "ASDFGHJKLÇ^\""),
    (0x2b, "]zxcvbnm,.;", "}ZXCVBNM<>:"),
    (0x56, "\\", "|"),
    (0x73, "/", "?"),
];
/// Com AltGr, no ABNT2.
const ABNT2_THIRD: &Rows =
    &[(0x02, "¹²³£¢¬", ""), (0x0d, "§", ""), (0x10, "/?°", ""), (0x1b, "ª", ""), (0x2b, "º", "")];
/// Com AltGr, no internacional.
const INTERNATIONAL_THIRD: &Rows = &[
    (0x02, "¡²³¤€¼½¾‘’¥×", "¹\0\0£\0\0\0\0\0\0\0÷"),
    (0x10, "äåé®þüúíóö«»", "ÄÅÉ\0ÞÜÚÍÓÖ\0\0"),
    (0x1e, "áßð\0\0\0\0\0ø¶\u{b4}", "Á§Ð\0\0\0\0\0Ø°\u{a8}"),
    (0x2b, "¬æ\0©\0\0ñµç\0¿", "¦Æ\0¢\0\0Ñ\0Ç\0\0"),
];
/// Bloco numérico a partir de 0x47.
const PAD: &str = "789-456+1230";

/// Acentos que esperam a letra seguinte, e o que formam com ela.
const DEAD: [(char, &str, &str); 7] = [
    ('\u{b4}', "aeiouycAEIOUYC", "áéíóúýçÁÉÍÓÚÝÇ"),
    ('\'', "aeiouycAEIOUYC", "áéíóúýçÁÉÍÓÚÝÇ"),
    ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    ('~', "aonAON", "ãõñÃÕÑ"),
    ('\u{a8}', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
    ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
];

fn find(rows: &Rows, code: u16, shift: bool) -> Option<char> {
    rows.iter().find_map(|(first, plain, shifted)| {
        let i = code.checked_sub(*first)?;
        if shift { shifted } else { plain }.chars().nth(i.into()).filter(|&c| c != '\0')
    })
}

pub struct Keyboard {
    pub layout: Layout,
    shift: [bool; 2],
    ctrl: [bool; 2],
    alt: [bool; 2],
    caps: bool,
    num: bool,
    /// CapsLock e NumLock só mudam de estado depois de soltos.
    held: [bool; 2],
    dead: Option<char>,
}

impl Keyboard {
    pub const fn new(layout: Layout) -> Self {
        Self {
            layout,
            shift: [false; 2],
            ctrl: [false; 2],
            alt: [false; 2],
            caps: false,
            num: true,
            held: [false; 2],
            dead: None,
        }
    }

    /// Letras produzidas por uma tecla. São duas quando um acento não combina com a
    /// letra que veio depois dele.
    pub fn key(&mut self, code: u16, down: bool) -> [Option<char>; 2] {
        let side = usize::from(code & EXTENDED != 0);
        match code {
            SHIFT_LEFT => self.shift[0] = down,
            SHIFT_RIGHT => self.shift[1] = down,
            CAPS | NUM => {
                let (i, on) = if code == CAPS { (0, &mut self.caps) } else { (1, &mut self.num) };
                *on ^= down && !self.held[i];
                self.held[i] = down;
            }
            _ if code & !EXTENDED == CTRL => self.ctrl[side] = down,
            _ if code & !EXTENDED == ALT => self.alt[side] = down,
            _ if down => return self.combine(code),
            _ => {}
        }
        [None; 2]
    }

    fn combine(&mut self, code: u16) -> [Option<char>; 2] {
        let Some(c) = self.plain(code) else { return [None; 2] };
        let dead = match self.layout {
            Layout::American => "",
            Layout::International => "'\"`~^",
            Layout::Abnt2 => "\u{b4}\u{a8}`~^",
        };
        // Com AltGr, os mesmos sinais saem direto.
        let accent = |c| !self.alt[1] && dead.contains(c);
        let Some(waiting) = self.dead.take() else {
            if accent(c) {
                self.dead = Some(c);
                return [None; 2];
            }
            return [Some(c), None];
        };
        // Espaço mostra o acento sozinho; o mesmo acento de novo mostra os dois.
        if c == ' ' {
            return [Some(waiting), None];
        }
        if c == waiting {
            return [Some(waiting), Some(c)];
        }
        let joined = DEAD.iter().find(|d| d.0 == waiting).and_then(|(_, from, to)| {
            let i = from.chars().position(|f| f == c)?;
            to.chars().nth(i)
        });
        match joined {
            Some(j) => [Some(j), None],
            None if accent(c) => {
                self.dead = Some(c);
                [Some(waiting), None]
            }
            None => [Some(waiting), Some(c)],
        }
    }

    /// A tecla sem considerar acentos pendentes.
    fn plain(&self, code: u16) -> Option<char> {
        let (shift, ctrl) = (self.shift[0] || self.shift[1], self.ctrl[0] || self.ctrl[1]);
        match code {
            0x01 => return Some('\u{1b}'),
            0x0e => return Some('\u{8}'),
            0x0f => return Some('\t'),
            0x1c | 0xe01c => return Some('\n'),
            0x39 => return Some(' '),
            0xe035 => return Some('/'),
            0x37 => return Some('*'),
            0x4a => return Some('-'),
            0x4e => return Some('+'),
            0x47..=0x52 if self.num => return PAD.chars().nth(usize::from(code - 0x47)),
            0x53 if self.num => return Some(if self.layout == Layout::Abnt2 { ',' } else { '.' }),
            0x7e => return Some('.'),
            _ if code & EXTENDED != 0 => return None,
            _ => {}
        }
        let rows = if self.layout == Layout::Abnt2 { ABNT2 } else { AMERICAN };
        // AltGr é o Alt da direita; em alguns teclados ele chega junto com Ctrl.
        if self.alt[1] {
            match self.layout {
                Layout::American => {}
                Layout::International => {
                    let c = find(INTERNATIONAL_THIRD, code, false)?;
                    return find(INTERNATIONAL_THIRD, code, shift != (self.caps && c.is_lowercase()));
                }
                Layout::Abnt2 => return find(ABNT2_THIRD, code, false),
            }
        }
        let c = find(rows, code, false)?;
        if ctrl {
            return c.is_ascii_lowercase().then(|| char::from(c as u8 & 0x1f));
        }
        find(rows, code, shift != (self.caps && c.is_lowercase()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;

    /// Teclas a apertar e soltar; as maiores que 0xff00 ficam apertadas até o fim.
    fn typed(layout: Layout, keys: &[u16]) -> String {
        let mut k = Keyboard::new(layout);
        let mut out = String::new();
        for &c in keys {
            let hold = c >> 8 == 0xff;
            let code = if hold { c & 0xff } else { c };
            out.extend(k.key(code, true).into_iter().flatten());
            if !hold {
                assert_eq!(k.key(code, false), [None; 2]);
            }
        }
        out
    }

    #[test]
    fn american() {
        assert_eq!(typed(Layout::American, &[0x23, 0x17, 0x28, 0x29, 0x2b, 0x35, 0x1c]), "hi'`\\/\n");
        assert_eq!(typed(Layout::American, &[0xff2a, 0x23, 0x07, 0x28, 0x35]), "H^\"?");
        assert_eq!(typed(Layout::American, &[0x3a, 0x23, 0x02, 0x3a, 0x23]), "H1h");
        assert_eq!(typed(Layout::American, &[0xff1d, 0x2e]), "\u{3}");
    }

    #[test]
    fn brazilian() {
        // ç ; / ' ] [ e o acento agudo.
        assert_eq!(typed(Layout::Abnt2, &[0x27, 0x35, 0x73, 0x29, 0x2b, 0x1b, 0x1a, 0x1e]), "ç;/'][á");
        assert_eq!(typed(Layout::Abnt2, &[0x28, 0x1e, 0x18]), "ão");
        assert_eq!(typed(Layout::Abnt2, &[0x28, 0x39, 0x28, 0x28, 0x28, 0x10]), "~~~~q");
        assert_eq!(typed(Layout::Abnt2, &[0xff2a, 0x28, 0x12, 0x1a, 0x39, 0x73, 0x27]), "Ê`?Ç");
        assert_eq!(typed(Layout::Abnt2, &[0x3a, 0x27, 0x35]), "Ç;");
        assert_eq!(typed(Layout::Abnt2, &[0x4f, 0x53, 0x7e, 0x56]), "1,.\\");
        // Trocar de acento no meio mostra o primeiro.
        assert_eq!(typed(Layout::Abnt2, &[0x1a, 0x28, 0x1e]), "\u{b4}ã");
    }

    #[test]
    fn international() {
        let t = |keys: &[u16]| typed(Layout::International, keys);
        // 'a 'c ~a `e, e os acentos sozinhos com espaço.
        assert_eq!(t(&[0x28, 0x1e, 0x28, 0x2e, 0x29, 0x12, 0x28, 0x39, 0x29, 0x39]), "áçè'`");
        assert_eq!(t(&[0xff2a, 0x29, 0x1e, 0x07, 0x12, 0x28, 0x18, 0x28, 0x39]), "ÃÊÖ\"");
        // Sem combinação, saem os dois; repetido, também.
        assert_eq!(t(&[0x28, 0x1f, 0x28, 0x28, 0x1e]), "'s''a");
        assert_eq!(t(&[0x35, 0x27, 0x1a, 0x2b]), "/;[\\");
        let mut k = Keyboard::new(Layout::International);
        k.key(0xe038, true);
        assert_eq!(k.key(0x33, true), [Some('ç'), None]);
        assert_eq!(k.key(0x28, true), [Some('\u{b4}'), None]);
        assert_eq!(k.key(0x21, true), [None; 2]);
        k.key(0x2a, true);
        assert_eq!(k.key(0x33, true), [Some('Ç'), None]);
    }

    #[test]
    fn third_level() {
        let mut k = Keyboard::new(Layout::Abnt2);
        k.key(0xe038, true);
        assert_eq!(k.key(0x10, true), [Some('/'), None]);
        assert_eq!(k.key(0x1b, true), [Some('ª'), None]);
        assert_eq!(k.key(0x1e, true), [None; 2]);
        k.key(0xe038, false);
        assert_eq!(k.key(0x10, true), [Some('q'), None]);
    }

    #[test]
    fn every_code_is_harmless() {
        for layout in [Layout::American, Layout::International, Layout::Abnt2] {
            let mut k = Keyboard::new(layout);
            for round in 0..4u32 {
                (0..=u16::MAX).for_each(|c| _ = k.key(c, (u32::from(c) + round).is_multiple_of(3)));
            }
        }
    }
}
