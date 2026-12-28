//! Texto. As letras vêm das fontes vetoriais de `fonts`. Sem elas, e para quem pede uma fonte
//! de terminal, são as da Spleen, de largura fixa, em seis tamanhos.

use crate::fonts::Scaled;
use crate::gdi::{Brush, Object, Place};
use crate::types::*;
use crate::*;
use base::font::Psf1;
use spleen_font::{FONT_5X8, FONT_6X12, FONT_8X16, FONT_12X24, FONT_16X32, FONT_32X64, PSF2Font};

const SIZES: [(i32, i32, &[u8]); 6] = [
    (5, 8, FONT_5X8),
    (6, 12, FONT_6X12),
    (8, 16, FONT_8X16),
    (12, 24, FONT_12X24),
    (16, 32, FONT_16X32),
    (32, 64, FONT_32X64),
];

/// Letras já procuradas: um inteiro por linha, com o ponto da esquerda no bit 31.
pub struct Cache(BTreeMap<(usize, char), Vec<u32>>);
impl Cache {
    pub const fn new() -> Self {
        Self(BTreeMap::new())
    }
    fn letter(&mut self, size: usize, c: char) -> &[u32] {
        // Um texto com letras de toda parte não pode ocupar memória sem limite.
        if self.0.len() > 4096 {
            self.0.clear();
        }
        self.0.entry((size, c)).or_insert_with(|| {
            let data = SIZES[size].2;
            if let Some(font) = Psf1::new(data) {
                let rows = font.glyph(c).or_else(|| font.glyph('?')).unwrap_or_default();
                return rows.iter().map(|&r| u32::from(r) << 24).collect();
            }
            let Ok(mut font) = PSF2Font::new(data) else { return Vec::new() };
            let mut find = |c: char| {
                let glyph = font.glyph_for_utf8(c.encode_utf8(&mut [0; 4]).as_bytes())?;
                Some(
                    glyph
                        .map(|row| row.enumerate().fold(0, |v, (i, on)| v | u32::from(on) << (31 - i.min(31))))
                        .collect(),
                )
            };
            find(c).or_else(|| find('?')).unwrap_or_default()
        })
    }
}

#[derive(Clone, Copy)]
enum Kind {
    /// Posição em `SIZES`.
    Fixed(usize),
    Outline(Scaled),
}

#[derive(Clone)]
pub struct Font {
    kind: Kind,
    /// LOGFONT como o programa a deu: cinco inteiros e oito bytes.
    numbers: [i32; 5],
    flags: [u8; 8],
    face: Vec<u16>,
}

/// O que ocupa o lugar da segunda metade de um par UTF-16, e não se desenha.
const NOTHING: u32 = u32::MAX;
const UNDERLINE: usize = 1;
const STRIKE: usize = 2;
/// NONANTIALIASED_QUALITY, em `flags[6]`.
const SHARP: u8 = 3;

impl Font {
    pub fn h(&self) -> i32 {
        match &self.kind {
            Kind::Fixed(i) => SIZES[*i].1,
            Kind::Outline(o) => o.ascent + o.descent,
        }
    }
    /// Largura média das letras.
    pub fn w(&self) -> i32 {
        match &self.kind {
            Kind::Fixed(i) => SIZES[*i].0,
            Kind::Outline(o) => o.average,
        }
    }
    fn ascent(&self) -> i32 {
        match &self.kind {
            Kind::Fixed(_) => self.h() * 13 / 16,
            Kind::Outline(o) => o.ascent,
        }
    }
    fn bold(&self) -> bool {
        self.numbers[4] >= 600
    }
    pub fn describe(&self, wide: bool) -> Vec<u8> {
        let mut out: Vec<u8> = self.numbers.iter().flat_map(|n| n.to_le_bytes()).chain(self.flags).collect();
        if wide {
            let mut face = [0u16; 32];
            face.iter_mut().zip(self.face.iter().take(31)).for_each(|(o, &c)| *o = c);
            out.extend(face.iter().flat_map(|c| c.to_le_bytes()));
        } else {
            let mut face = narrow(&self.face);
            face.truncate(31);
            face.resize(32, 0);
            out.extend(face);
        }
        out
    }
}

impl State {
    pub fn new_font(&mut self, numbers: [i32; 5], flags: [u8; 8], face: Vec<u16>) -> Font {
        let raster =
            ["terminal", "fixedsys", "spleen"].iter().any(|n| same_text(&face, &n.encode_utf16().collect::<Vec<_>>()));
        let outline = if raster { None } else { self.fonts.choose(&numbers, &flags, &face) };
        let kind = outline.map_or_else(
            || {
                let asked = match numbers[0].saturating_abs() {
                    0 => 16,
                    n => n,
                };
                Kind::Fixed((0..SIZES.len()).min_by_key(|&i| (SIZES[i].1 - asked).abs()).unwrap_or(2))
            },
            Kind::Outline,
        );
        Font { kind, numbers, flags, face }
    }
    /// Fontes que existem sem ninguém as criar, pelo número de `GetStockObject`.
    pub fn stock_font(&mut self, i: usize) -> Font {
        let (height, face, pitch) = match i {
            10 | 11 | 16 => (-13, "Courier New", 0x31),
            17 => (-11, "MS Shell Dlg", 0x20),
            _ => (16, "System", 0x20),
        };
        self.new_font([height, 0, 0, 0, 400], [0, 0, 0, 0, 0, 0, 0, pitch], face.encode_utf16().collect())
    }
    /// A dos títulos, menus e caixas de mensagem.
    pub fn interface_font(&mut self) -> Font {
        self.new_font([-12, 0, 0, 0, 400], [0; 8], "Segoe UI".encode_utf16().collect())
    }

    /// O que desenhar em cada unidade do texto e quanto ela ocupa. `glyphs`: o texto já traz os
    /// números dos desenhos.
    fn spell(&mut self, font: &Font, text: &[u16], glyphs: bool) -> Vec<(u32, i32)> {
        let mut out = Vec::with_capacity(text.len());
        let Kind::Outline(o) = &font.kind else {
            for c in char::decode_utf16(text.iter().copied()) {
                let c = c.unwrap_or('?');
                out.push((c.into(), font.w()));
                out.extend((1..c.len_utf16()).map(|_| (NOTHING, 0)));
            }
            return out;
        };
        if glyphs {
            out.extend(text.iter().map(|&g| (g.into(), self.fonts.advance(o, g))));
            return out;
        }
        for c in char::decode_utf16(text.iter().copied()) {
            let c = c.unwrap_or('\u{fffd}');
            // Os caracteres de controle ocupam um espaço em branco.
            let shown = if c < ' ' { ' ' } else { c };
            let glyph = self.fonts.index(o, shown);
            out.push((glyph.into(), self.fonts.advance(o, glyph)));
            out.extend((1..c.len_utf16()).map(|_| (NOTHING, 0)));
        }
        out
    }
    /// Quanto cada unidade do texto ocupa.
    pub fn advances(&mut self, font: &Font, text: &[u16]) -> Vec<i32> {
        self.spell(font, text, false).into_iter().map(|g| g.1).collect()
    }
    pub fn text_width(&mut self, font: &Font, text: &[u16]) -> i32 {
        self.spell(font, text, false).iter().fold(0, |a, g| sane(a + g.1))
    }

    /// Escreve sem mexer no fundo, com o canto de cima à esquerda em um ponto da imagem.
    /// `dx`: quanto avançar em cada unidade, no lugar do avanço da fonte.
    fn letters(
        &mut self,
        p: &Place,
        clip: &Rect,
        font: &Font,
        color: u32,
        x: i32,
        y: i32,
        text: &[u16],
        dx: Option<&[i32]>,
        glyphs: bool,
    ) {
        let h = font.h();
        let mut at = x;
        let (mut left, mut right) = (x, x);
        let areas: Vec<Rect> = p.clip.rects().iter().map(|r| r.meet(clip)).filter(|r| !r.is_empty()).collect();
        for (i, (code, advance)) in self.spell(font, text, glyphs).into_iter().enumerate() {
            let used = match &font.kind {
                _ if code == NOTHING => Rect::EMPTY,
                Kind::Fixed(size) => self.fixed(p, &areas, font, *size, color, at, y, code),
                Kind::Outline(o) => {
                    let g = self.fonts.glyph(o, code as u16);
                    let area = Rect::sized(at + g.x, y + o.ascent + g.y, g.w, g.h);
                    for r in areas.iter().map(|r| r.meet(&area)).filter(|r| !r.is_empty()) {
                        blend(p, &r, &area, &g.cover, color, font.flags[6] == SHARP);
                    }
                    area
                }
            };
            if !used.is_empty() {
                (left, right) = (left.min(used.l), right.max(used.r));
            }
            at = sane(at + dx.map_or(advance, |d| sane(d.get(i).copied().unwrap_or(0))));
        }
        right = right.max(at);
        let below = y + font.ascent() + 1;
        for (on, y) in [(font.flags[UNDERLINE] != 0, below), (font.flags[STRIKE] != 0, y + font.ascent() * 2 / 3)] {
            if on {
                let line = Rect { l: x, r: at, t: y, b: y + 1 };
                areas.iter().for_each(|r| p.view.fill(&r.meet(&line), color));
            }
        }
        // Acentos e itálicos podem passar um pouco da linha.
        self.touched(p, &Rect { l: left, t: y - h / 4, r: right + 1, b: y + h + h / 4 }.meet(clip));
    }
    /// Uma letra da Spleen.
    fn fixed(
        &mut self,
        p: &Place,
        areas: &[Rect],
        font: &Font,
        size: usize,
        color: u32,
        x: i32,
        y: i32,
        code: u32,
    ) -> Rect {
        let area = Rect::sized(x, y, font.w() + 1, font.h());
        let c = char::from_u32(code).unwrap_or('?');
        if c <= ' ' {
            return Rect::EMPTY;
        }
        let rows = self.text.letter(size, c);
        for r in areas.iter().map(|r| r.meet(&area)).filter(|r| !r.is_empty()) {
            for (row, bits) in rows.iter().enumerate() {
                let y = y + row as i32;
                let bits = if font.bold() { bits | bits >> 1 } else { *bits };
                if bits == 0 || y < r.t || y >= r.b {
                    continue;
                }
                for x in (r.l..r.r.min(area.l + 32)).filter(|x| bits << (x - area.l) >> 31 != 0) {
                    p.view.write(x, y, &[color]);
                }
            }
        }
        area
    }

    /// `ExtTextOut`: opções ETO_OPAQUE (2), ETO_CLIPPED (4) e ETO_GLYPH_INDEX (0x10).
    fn write(
        &mut self,
        hdc: usize,
        x: i32,
        y: i32,
        options: u32,
        area: Option<Rect>,
        text: &[u16],
        dx: Option<&[i32]>,
    ) {
        let Some((p, look)) = self.place(hdc) else { return };
        let font = self.font(look.font);
        let glyphs = options & 0x10 != 0;
        let width = match dx {
            Some(d) => d.iter().fold(0, |a, &b| sane(a + sane(b))),
            None => self.spell(&font, text, glyphs).iter().fold(0, |a, g| sane(a + g.1)),
        };
        let at = if look.align & 1 != 0 { look.at } else { Point { x: sane(x), y: sane(y) } };
        // TA_RIGHT (2) e TA_CENTER (6); TA_BOTTOM (8) e TA_BASELINE (24).
        let left = match look.align & 6 {
            6 => at.x - width / 2,
            2 => at.x - width,
            _ => at.x,
        };
        let top = match look.align & 24 {
            24 => at.y - font.ascent(),
            8 => at.y - font.h(),
            _ => at.y,
        };
        let (left, top) = (left + p.x, top + p.y);
        let mut clip = p.view.area();
        if let Some(a) = area {
            let a = p.rect(&a);
            if options & 2 != 0 {
                self.fill_brush(&p, &look, &a, &Brush::Solid(look.back));
            }
            if options & 4 != 0 {
                clip = clip.meet(&a);
            }
        }
        if look.opaque && !(options & 2 != 0 && area.is_some()) {
            let r = Rect::sized(left, top, width, font.h()).meet(&clip);
            self.fill_brush(&p, &look, &r, &Brush::Solid(look.back));
        }
        self.letters(&p, &clip, &font, look.text, left, top, text, dx, glyphs);
        if look.align & 1 != 0
            && let Some(l) = self.look(hdc)
        {
            l.at.x = sane(l.at.x + width);
        }
    }
    pub fn selected(&mut self, hdc: usize) -> Font {
        let h = self.look(hdc).map_or(0, |l| l.font);
        self.font(h)
    }
}

/// Mistura a cor de uma letra ao que já está na imagem.
fn blend(p: &Place, part: &Rect, area: &Rect, cover: &[u8], color: u32, sharp: bool) {
    let sharp = sharp || p.view.is_mono();
    let mut row = alloc::vec![0u32; part.w() as usize];
    for y in part.t..part.b {
        let from = ((y - area.t) * area.w() + part.l - area.l) as usize;
        let Some(cover) = cover.get(from..from + row.len()).filter(|c| c.iter().any(|&a| a != 0)) else { continue };
        p.view.read(part.l, y, &mut row);
        for (d, &a) in row.iter_mut().zip(cover) {
            let a = u32::from(if sharp { if a >= 128 { 255 } else { 0 } } else { a });
            let mix = |shift: u32| {
                let (old, new) = (*d >> shift & 0xff, color >> shift & 0xff);
                ((old * (255 - a) + new * a + 127) / 255) << shift
            };
            *d = match a {
                0 => *d,
                255 => color,
                _ => *d & 0xff00_0000 | mix(0) | mix(8) | mix(16),
            };
        }
        p.view.write(part.l, y, &row);
    }
}

/// Texto de um programa: com o tamanho dado ou, se for -1, até o zero.
unsafe fn units<'a>(p: *const u16, n: i32) -> &'a [u16] {
    // SAFETY: contrato das funções que chamam esta.
    match n {
        _ if p.is_null() => &[],
        -1 => unsafe { apoio::wstr(p) },
        n => unsafe { core::slice::from_raw_parts(p, n.max(0) as usize) },
    }
}
unsafe fn bytes(p: *const u8, n: i32) -> Vec<u16> {
    // SAFETY: idem.
    match n {
        _ if p.is_null() => Vec::new(),
        -1 => unsafe { widen(p) },
        n => wide(unsafe { core::slice::from_raw_parts(p, n.max(0) as usize) }),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExtTextOutW(
    hdc: usize,
    x: i32,
    y: i32,
    options: u32,
    r: *const Rect,
    text: *const u16,
    n: u32,
    dx: *const i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let text = units(text, n as i32);
        let dx = (!dx.is_null() && options & 0x2000 == 0).then(|| core::slice::from_raw_parts(dx, text.len()));
        state().write(hdc, x, y, options, (!r.is_null()).then(|| r.read().tame()), text, dx);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExtTextOutA(
    hdc: usize,
    x: i32,
    y: i32,
    options: u32,
    r: *const Rect,
    text: *const u8,
    n: u32,
    _dx: *const i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let text = bytes(text, n as i32);
        state().write(hdc, x, y, options, (!r.is_null()).then(|| r.read().tame()), &text, None);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TextOutW(hdc: usize, x: i32, y: i32, text: *const u16, n: i32) -> i32 {
    // SAFETY: contrato da função.
    state().write(hdc, x, y, 0, None, unsafe { units(text, n) }, None);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TextOutA(hdc: usize, x: i32, y: i32, text: *const u8, n: i32) -> i32 {
    // SAFETY: contrato da função.
    let text = unsafe { bytes(text, n) };
    state().write(hdc, x, y, 0, None, &text, None);
    1
}

/// Opções de `DrawText`.
mod dt {
    pub const CENTER: u32 = 1;
    pub const RIGHT: u32 = 2;
    pub const VCENTER: u32 = 4;
    pub const BOTTOM: u32 = 8;
    pub const WORDBREAK: u32 = 0x10;
    pub const SINGLELINE: u32 = 0x20;
    pub const TABSTOP: u32 = 0x80;
    pub const NOCLIP: u32 = 0x100;
    pub const CALCRECT: u32 = 0x400;
    pub const NOPREFIX: u32 = 0x800;
    pub const EDITCONTROL: u32 = 0x2000;
    pub const HIDEPREFIX: u32 = 0x10_0000;
    pub const END_ELLIPSIS: u32 = 0x8000;
    pub const WORD_ELLIPSIS: u32 = 0x4_0000;
    pub const PATH_ELLIPSIS: u32 = 0x4000;
}

struct Line {
    text: Vec<u16>,
    dx: Vec<i32>,
    width: i32,
    /// A letra sublinhada: a que vem depois de um `&`.
    mark: Option<usize>,
}
impl Line {
    const NEW: Self = Self { text: Vec::new(), dx: Vec::new(), width: 0, mark: None };
    fn push(&mut self, c: u16, dx: i32) {
        self.text.push(c);
        self.dx.push(dx);
        self.width = sane(self.width + dx);
    }
    fn cut(&mut self, n: usize) -> Self {
        let (text, dx) = (self.text.split_off(n), self.dx.split_off(n));
        self.width = self.dx.iter().sum();
        // A marca vai com a letra dela.
        let mark = self.mark.filter(|&m| m >= n);
        if mark.is_some() {
            self.mark = None;
        }
        Self { width: dx.iter().sum(), text, dx, mark: mark.map(|m| m - n) }
    }
}

/// Divide em linhas de até `most` pontos e tira os `&`.
fn layout(text: &[u16], advances: &[i32], flags: u32, most: i32, tab: i32) -> Vec<Line> {
    const AMP: u16 = b'&' as u16;
    const SPACE: u16 = b' ' as u16;
    let mut lines = alloc::vec![Line::NEW];
    let mut it = text.iter().copied().zip(advances.iter().copied()).peekable();
    while let Some((c, dx)) = it.next() {
        let Some(line) = lines.last_mut() else { break };
        match c {
            AMP if flags & dt::NOPREFIX == 0 => match it.next() {
                Some((AMP, dx)) => line.push(AMP, dx),
                Some((n, dx)) => {
                    line.mark = Some(line.text.len());
                    line.push(n, dx);
                }
                None => {}
            },
            13 | 10 if flags & dt::SINGLELINE == 0 => {
                if c == 13 && it.peek().is_some_and(|n| n.0 == 10) {
                    it.next();
                }
                lines.push(Line::NEW);
                continue;
            }
            13 => {}
            9 => line.push(SPACE, tab - line.width % tab),
            c => line.push(c, dx),
        }
        if flags & dt::WORDBREAK != 0 && flags & dt::SINGLELINE == 0 && line.width > most && most > 0 {
            // Um espaço que não coube não começa a linha seguinte.
            if line.text.last() == Some(&SPACE) {
                continue;
            }
            let rest = match line.text.iter().rposition(|&c| c == SPACE).filter(|&i| i > 0) {
                Some(i) => {
                    let rest = line.cut(i + 1);
                    let end = line.text.iter().rposition(|&c| c != SPACE).map_or(0, |i| i + 1);
                    line.cut(end);
                    rest
                }
                // Uma palavra maior do que a linha só é cortada se o programa quiser.
                None if line.text.len() > 1 && flags & dt::EDITCONTROL != 0 => line.cut(line.text.len() - 1),
                None => continue,
            };
            lines.push(rest);
        }
    }
    lines
}

unsafe fn draw_text(hdc: usize, text: &[u16], r: *mut Rect, flags: u32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    let area = unsafe { r.read() }.tame();
    let mut s = state();
    let font = s.selected(hdc);
    let h = font.h();
    let advances = s.advances(&font, text);
    let tab = font.w() * if flags & dt::TABSTOP != 0 { (flags >> 8 & 0xff) as i32 } else { 8 };
    let mut lines = layout(text, &advances, flags, area.w(), tab.max(1));
    let tall = sane((lines.len() as i32).saturating_mul(h));
    if flags & dt::CALCRECT != 0 {
        let widest = lines.iter().map(|l| l.width).max().unwrap_or(0);
        let used = Rect { l: area.l, t: area.t, r: area.l + widest, b: area.t + tall };
        // SAFETY: idem.
        unsafe { r.write(used) };
        return tall;
    }
    if flags & (dt::END_ELLIPSIS | dt::WORD_ELLIPSIS | dt::PATH_ELLIPSIS) != 0 {
        const DOT: u16 = b'.' as u16;
        let dot = s.text_width(&font, &[DOT]);
        for line in lines.iter_mut().filter(|l| l.width > area.w()) {
            while line.width + 3 * dot > area.w() && !line.text.is_empty() {
                line.cut(line.text.len() - 1);
            }
            (0..3).for_each(|_| line.push(DOT, dot));
        }
    }
    let Some((p, look)) = s.place(hdc) else { return tall };
    let single = flags & dt::SINGLELINE != 0;
    let mut y = match flags & (dt::VCENTER | dt::BOTTOM) {
        dt::VCENTER if single => area.t + (area.h() - h) / 2,
        dt::BOTTOM if single => area.b - h,
        _ => area.t,
    };
    let clip = if flags & dt::NOCLIP != 0 { p.view.area() } else { p.rect(&area) };
    for line in &lines {
        let x = match flags & (dt::CENTER | dt::RIGHT) {
            dt::CENTER => area.l + (area.w() - line.width) / 2,
            dt::RIGHT => area.r - line.width,
            _ => area.l,
        };
        let at = Rect::sized(x + p.x, y + p.y, line.width, h);
        if look.opaque {
            s.fill_brush(&p, &look, &at.meet(&clip), &Brush::Solid(look.back));
        }
        s.letters(&p, &clip, &font, look.text, at.l, at.t, &line.text, Some(&line.dx), false);
        if let Some(i) = line.mark.filter(|_| flags & dt::HIDEPREFIX == 0) {
            let before: i32 = line.dx[..i].iter().sum();
            let under = Rect::sized(at.l + before, at.t + font.ascent() + 1, line.dx[i], 1).meet(&clip);
            s.fill_brush(&p, &look, &under, &Brush::Solid(look.text));
        }
        y = sane(y + h);
    }
    tall
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawTextW(hdc: usize, text: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { draw_text(hdc, units(text, n), r, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawTextA(hdc: usize, text: *const u8, n: i32, r: *mut Rect, flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { draw_text(hdc, &bytes(text, n), r, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawTextExW(
    hdc: usize,
    text: *const u16,
    n: i32,
    r: *mut Rect,
    flags: u32,
    _: usize,
) -> i32 {
    // SAFETY: idem.
    unsafe { DrawTextW(hdc, text, n, r, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawTextExA(
    hdc: usize,
    text: *const u8,
    n: i32,
    r: *mut Rect,
    flags: u32,
    _: usize,
) -> i32 {
    // SAFETY: idem.
    unsafe { DrawTextA(hdc, text, n, r, flags) }
}

/// Texto com paradas de tabulação: `stops` em pontos, a partir de `origin`. Sem DC para
/// desenhar, só mede.
unsafe fn tabbed(
    hdc: usize,
    x: i32,
    y: i32,
    text: &[u16],
    n: i32,
    stops: *const i32,
    origin: i32,
    draw: bool,
) -> isize {
    // SAFETY: contrato das funções que chamam esta.
    let stops = if n <= 0 || stops.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(stops, n as usize) } };
    let mut s = state();
    let font = s.selected(hdc);
    let every = if let [one] = stops { one.abs().max(1) } else { font.w() * 8 };
    let mut at = sane(x);
    for (i, part) in text.split(|&c| c == 9).enumerate() {
        if i > 0 {
            let past = at - origin;
            let next = stops.iter().map(|s| s.abs()).find(|&s| s > past && stops.len() > 1);
            at = origin + next.unwrap_or((past.div_euclid(every) + 1) * every);
        }
        if draw {
            s.write(hdc, at, y, 0, None, part, None);
        }
        at = sane(at + s.text_width(&font, part));
    }
    pack(at - sane(x), font.h())
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TabbedTextOutW(
    hdc: usize,
    x: i32,
    y: i32,
    text: *const u16,
    len: i32,
    n: i32,
    stops: *const i32,
    origin: i32,
) -> isize {
    // SAFETY: contrato da função.
    unsafe { tabbed(hdc, x, y, units(text, len), n, stops, origin, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TabbedTextOutA(
    hdc: usize,
    x: i32,
    y: i32,
    text: *const u8,
    len: i32,
    n: i32,
    stops: *const i32,
    origin: i32,
) -> isize {
    // SAFETY: idem.
    unsafe { tabbed(hdc, x, y, &bytes(text, len), n, stops, origin, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTabbedTextExtentW(
    hdc: usize,
    text: *const u16,
    len: i32,
    n: i32,
    stops: *const i32,
) -> u32 {
    // SAFETY: idem.
    unsafe { tabbed(hdc, 0, 0, units(text, len), n, stops, 0, false) as u32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTabbedTextExtentA(
    hdc: usize,
    text: *const u8,
    len: i32,
    n: i32,
    stops: *const i32,
) -> u32 {
    // SAFETY: idem.
    unsafe { tabbed(hdc, 0, 0, &bytes(text, len), n, stops, 0, false) as u32 }
}

// ---- medidas ----

unsafe fn extent(hdc: usize, text: &[u16], glyphs: bool, out: *mut Point) -> i32 {
    let mut s = state();
    let f = s.selected(hdc);
    let x = s.spell(&f, text, glyphs).iter().fold(0, |a, g| sane(a + g.1));
    // SAFETY: contrato das funções que chamam esta; SIZE tem a forma de POINT.
    unsafe { out.write(Point { x, y: f.h() }) };
    1
}
macro_rules! extents {
    ($($name:ident, $t:ty, $read:expr, $glyphs:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(hdc: usize, text: *const $t, n: i32, out: *mut Point) -> i32 {
            // SAFETY: contrato da função.
            unsafe { extent(hdc, &$read(text, n), $glyphs, out) }
        }
    )*};
}
extents! {
    GetTextExtentPoint32W, u16, units, false;
    GetTextExtentPointW, u16, units, false;
    GetTextExtentPointI, u16, units, true;
    GetTextExtentPoint32A, u8, bytes, false;
    GetTextExtentPointA, u8, bytes, false;
}
unsafe fn extent_ex(hdc: usize, text: &[u16], most: i32, fit: *mut i32, each: *mut i32, out: *mut Point) -> i32 {
    let mut s = state();
    let f = s.selected(hdc);
    let (mut total, mut fits) = (0, 0);
    for (i, dx) in s.advances(&f, text).into_iter().enumerate() {
        total = sane(total + dx);
        if fit.is_null() || total <= most {
            fits = i as i32 + 1;
            if !each.is_null() {
                // SAFETY: contrato das funções que chamam esta: um lugar por unidade.
                unsafe { each.add(i).write(total) };
            }
        }
    }
    // SAFETY: idem.
    unsafe {
        if !fit.is_null() {
            fit.write(fits);
        }
        if !out.is_null() {
            out.write(Point { x: total, y: f.h() });
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentExPointW(
    hdc: usize,
    text: *const u16,
    n: i32,
    most: i32,
    fit: *mut i32,
    each: *mut i32,
    out: *mut Point,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { extent_ex(hdc, units(text, n), most, fit, each, out) }
}
/// Em UTF-8, uma letra de vários bytes conta toda no primeiro deles.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentExPointA(
    hdc: usize,
    text: *const u8,
    n: i32,
    most: i32,
    fit: *mut i32,
    each: *mut i32,
    out: *mut Point,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        let raw = if text.is_null() { &[][..] } else { core::slice::from_raw_parts(text, n.max(0) as usize) };
        let wide = wide(raw);
        let mut sums = alloc::vec![0; wide.len()];
        let mut fits = 0;
        extent_ex(hdc, &wide, i32::MAX, core::ptr::null_mut(), sums.as_mut_ptr(), out);
        let mut unit = 0;
        for (i, &b) in raw.iter().enumerate() {
            if b & 0xc0 != 0x80 {
                unit += 1 + usize::from(b >= 0xf0);
            }
            let sum = unit.checked_sub(1).and_then(|u| sums.get(u)).copied().unwrap_or(0);
            if !fit.is_null() && sum > most {
                break;
            }
            fits = i as i32 + 1;
            if !each.is_null() {
                each.add(i).write(sum);
            }
        }
        if !fit.is_null() {
            fit.write(fits);
        }
    }
    1
}

/// TEXTMETRIC.
fn metrics(f: &Font, wide: bool) -> Vec<u8> {
    let (h, up) = (f.h(), f.ascent());
    let (inner, gap, widest, weight, italic, pitch) = match &f.kind {
        Kind::Fixed(_) => (0, 0, f.w(), if f.bold() { 700 } else { 400 }, false, 0x30),
        Kind::Outline(o) => ((h - o.em).max(0), o.gap, o.widest, o.weight, o.italic, o.pitch),
    };
    let mut b: Vec<u8> = Vec::new();
    for v in [h, up, h - up, inner, gap, f.w(), widest, weight, 0, 96, 96] {
        b.extend(v.to_le_bytes());
    }
    // Primeiro e último caracteres, o que substitui os que faltam e o que separa palavras.
    if wide {
        b.extend([0x20u16, 0xfffd, 0x3f, 0x20].iter().flat_map(|c| c.to_le_bytes()));
    } else {
        b.extend([0x20, 0xff, 0x3f, 0x20]);
    }
    b.extend([italic.into(), f.flags[UNDERLINE], f.flags[STRIKE], pitch, 0]);
    b
}
unsafe fn get_metrics(hdc: usize, out: *mut u8, wide: bool) -> i32 {
    let f = state().selected(hdc);
    let b = metrics(&f, wide);
    // SAFETY: contrato das funções que chamam esta.
    unsafe { out.copy_from_nonoverlapping(b.as_ptr(), b.len()) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextMetricsW(hdc: usize, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe { get_metrics(hdc, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextMetricsA(hdc: usize, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { get_metrics(hdc, out, false) }
}
/// OUTLINETEXTMETRICW: as medidas e, no fim, quatro nomes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOutlineTextMetricsW(hdc: usize, cap: u32, out: *mut u8) -> u32 {
    const FIXED: usize = 232;
    let mut s = state();
    let f = s.selected(hdc);
    let Kind::Outline(o) = &f.kind else { return 0 };
    let family = ended(&s.fonts.family(o));
    let names = [&family, &family, &ended(&[u16::from(b'R')]), &family];
    let size = FIXED + names.iter().map(|n| n.len() * 2).sum::<usize>();
    if out.is_null() {
        return size as u32;
    }
    let mut b = alloc::vec![0u8; FIXED];
    let mut put = |at: usize, v: i32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(0, size as i32);
    let (up, down) = (o.ascent, o.descent);
    // Inclinação, unidades, subida, descida, espaço, altura das maiúsculas e das minúsculas.
    for (i, v) in [0, 1, 0, 2048, up, -down, o.gap, up * 3 / 4, o.em / 2, 0, -down, o.widest, up, up, -down, o.gap, 9]
        .into_iter()
        .enumerate()
    {
        put(80 + i * 4, v);
    }
    // Posição e grossura do sublinhado e do riscado.
    for (at, v) in [(180, 1), (184, o.em / 3), (188, 1), (192, -1)] {
        put(at, v);
    }
    let mut at = FIXED;
    for (i, n) in names.iter().enumerate() {
        b[200 + i * 8..208 + i * 8].copy_from_slice(&at.to_le_bytes());
        at += n.len() * 2;
    }
    let text = metrics(&f, true);
    b[4..4 + text.len()].copy_from_slice(&text);
    b.extend(names.iter().flat_map(|n| n.iter()).flat_map(|c| c.to_le_bytes()));
    let n = b.len().min(cap as usize);
    // SAFETY: contrato da função.
    unsafe { out.copy_from_nonoverlapping(b.as_ptr(), n) };
    n as u32
}

/// Largura de cada caractere de um intervalo: antes, na letra e depois dela.
fn widths(hdc: usize, first: u32, last: u32, glyphs: bool) -> Vec<[i32; 3]> {
    let mut s = state();
    let f = s.selected(hdc);
    (first..=last.min(first.saturating_add(0xffff)))
        .map(|c| {
            let (code, dx) = s.spell(&f, &[c as u16], glyphs)[0];
            match &f.kind {
                Kind::Fixed(_) => [0, dx, 0],
                Kind::Outline(o) => match s.fonts.bounds(o, code as u16) {
                    (0, 0) => [0, dx, 0],
                    (l, r) => [l, r - l, dx - r],
                },
            }
        })
        .collect()
}
macro_rules! char_widths {
    ($($name:ident, $t:ty, $glyphs:expr, $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(hdc: usize, first: u32, last: u32, out: *mut $t) -> i32 {
            for (i, w) in widths(hdc, first, last, $glyphs).into_iter().enumerate() {
                // SAFETY: contrato da função: um lugar para cada caractere.
                unsafe { out.add(i).write($value(w)) };
            }
            1
        }
    )*};
}
char_widths! {
    GetCharWidth32W, i32, false, |w: [i32; 3]| w.iter().sum();
    GetCharWidth32A, i32, false, |w: [i32; 3]| w.iter().sum();
    GetCharWidthW, i32, false, |w: [i32; 3]| w.iter().sum();
    GetCharWidthA, i32, false, |w: [i32; 3]| w.iter().sum();
    GetCharWidthFloatW, f32, false, |w: [i32; 3]| w.iter().sum::<i32>() as f32 / 16.0;
    GetCharABCWidthsW, [i32; 3], false, |w| w;
    GetCharABCWidthsA, [i32; 3], false, |w| w;
    GetCharABCWidthsFloatW, [f32; 3], false, |w: [i32; 3]| w.map(|v| v as f32);
}
/// As letras pedidas vêm em lista ou são seguidas a partir de `first`.
unsafe fn listed(first: u32, n: u32, list: *const u16) -> Vec<u16> {
    if list.is_null() {
        return (0..n.min(0x1_0000)).map(|i| (first + i) as u16).collect();
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe { core::slice::from_raw_parts(list, n as usize) }.to_vec()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharABCWidthsI(
    hdc: usize,
    first: u32,
    n: u32,
    list: *const u16,
    out: *mut [i32; 3],
) -> i32 {
    // SAFETY: contrato da função.
    for (i, g) in unsafe { listed(first, n, list) }.into_iter().enumerate() {
        // SAFETY: idem.
        unsafe { out.add(i).write(widths(hdc, g.into(), g.into(), true)[0]) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharWidthI(hdc: usize, first: u32, n: u32, list: *const u16, out: *mut i32) -> i32 {
    // SAFETY: idem.
    for (i, g) in unsafe { listed(first, n, list) }.into_iter().enumerate() {
        // SAFETY: idem.
        unsafe { out.add(i).write(widths(hdc, g.into(), g.into(), true)[0].iter().sum()) };
    }
    1
}
/// Espaço que sobra antes e depois das letras.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharWidthInfo(_: usize, out: *mut [i32; 3]) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write([0; 3]) };
    1
}
/// Largura média das letras, como os diálogos a contam, e a altura.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GdiGetCharDimensions(hdc: usize, out: *mut u8, height: *mut i32) -> i32 {
    let f = state().selected(hdc);
    // SAFETY: contrato da função: ponteiros para as respostas, ou nulos.
    unsafe {
        if !out.is_null() {
            get_metrics(hdc, out, true);
        }
        if !height.is_null() {
            height.write(f.h());
        }
    }
    f.w()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextFaceW(hdc: usize, cap: i32, out: *mut u16) -> i32 {
    let face = state().selected(hdc).face;
    // SAFETY: idem.
    if out.is_null() { face.len() as i32 + 1 } else { unsafe { copy(&face, out, cap) + 1 } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextFaceA(hdc: usize, cap: i32, out: *mut u8) -> i32 {
    let face = narrow(&state().selected(hdc).face);
    // SAFETY: idem.
    if out.is_null() { face.len() as i32 + 1 } else { unsafe { copy(&face, out, cap) + 1 } }
}

// ---- desenhos das letras ----

const ERROR: u32 = u32::MAX;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetGlyphIndicesW(hdc: usize, text: *const u16, n: i32, out: *mut u16, flags: u32) -> u32 {
    let mut s = state();
    let f = s.selected(hdc);
    let Kind::Outline(o) = &f.kind else { return ERROR };
    // SAFETY: contrato da função.
    let text = unsafe { units(text, n) };
    for (i, &c) in text.iter().enumerate() {
        let g = char::from_u32(c.into()).map_or(0, |c| s.fonts.index(o, c));
        // GGI_MARK_NONEXISTING_GLYPHS.
        let g = if g == 0 && flags & 1 != 0 { 0xffff } else { g };
        // SAFETY: idem: um lugar para cada caractere.
        unsafe { out.add(i).write(g) };
    }
    text.len() as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFontData(hdc: usize, table: u32, offset: u32, out: *mut u8, n: u32) -> u32 {
    let mut s = state();
    let f = s.selected(hdc);
    let Kind::Outline(o) = &f.kind else { return ERROR };
    let Some(data) = s.fonts.table(o, table) else { return ERROR };
    let Some(data) = data.get(offset as usize..) else { return ERROR };
    if out.is_null() || n == 0 {
        return data.len() as u32;
    }
    let n = data.len().min(n as usize);
    // SAFETY: contrato da função.
    unsafe { out.copy_from_nonoverlapping(data.as_ptr(), n) };
    n as u32
}
/// GLYPHMETRICS: tamanho, origem e avanço. As imagens são de um bit ou em 5, 17 ou 65 tons; os
/// contornos (GGO_NATIVE e GGO_BEZIER) não são dados.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetGlyphOutlineW(
    hdc: usize,
    c: u32,
    format: u32,
    out: *mut [i32; 5],
    n: u32,
    area: *mut u8,
    _: usize,
) -> u32 {
    const BY_INDEX: u32 = 0x80;
    let mut s = state();
    let f = s.selected(hdc);
    let Kind::Outline(o) = &f.kind else { return ERROR };
    let glyph = match char::from_u32(c) {
        _ if format & BY_INDEX != 0 => c as u16,
        c => c.map_or(0, |c| s.fonts.index(o, c)),
    };
    let g = s.fonts.glyph(o, glyph);
    let advance = s.fonts.advance(o, glyph) as u16;
    // SAFETY: contrato da função.
    unsafe { out.write([g.w.max(1), g.h.max(1), g.x, -g.y, advance.into()]) };
    let levels = match format & 0x7f {
        0 => return 0,
        1 => 1,
        4 => 4,
        5 => 16,
        6 => 64,
        _ => return ERROR,
    };
    let width = g.w as usize;
    let stride = if levels == 1 { width.div_ceil(32) * 4 } else { width.next_multiple_of(4) };
    let size = stride * g.h as usize;
    if area.is_null() || n == 0 || size == 0 {
        return size as u32;
    }
    if (n as usize) < size {
        return ERROR;
    }
    let mut image = alloc::vec![0u8; size];
    for (to, from) in image.chunks_mut(stride).zip(g.cover.chunks(width)) {
        for (x, &a) in from.iter().enumerate() {
            if levels > 1 {
                to[x] = ((u32::from(a) * levels + 127) / 255) as u8;
            } else if a >= 128 {
                to[x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    // SAFETY: idem.
    unsafe { area.copy_from_nonoverlapping(image.as_ptr(), size) };
    size as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetGlyphOutlineA(
    hdc: usize,
    c: u32,
    format: u32,
    out: *mut [i32; 5],
    n: u32,
    area: *mut u8,
    m: usize,
) -> u32 {
    // SAFETY: idem.
    unsafe { GetGlyphOutlineW(hdc, c, format, out, n, area, m) }
}

// ---- fontes ----

/// Lê um LOGFONT, com o nome em UTF-16 ou na página do sistema.
unsafe fn logical(f: *const u8, wide_name: bool) -> ([i32; 5], [u8; 8], Vec<u16>) {
    fn until_zero<T: Copy + Default + PartialEq>(t: &[T]) -> &[T] {
        &t[..t.iter().position(|c| *c == T::default()).unwrap_or(t.len())]
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let face = if wide_name {
            until_zero(&f.add(28).cast::<[u16; 32]>().read_unaligned()).to_vec()
        } else {
            wide(until_zero(&f.add(28).cast::<[u8; 32]>().read()))
        };
        (f.cast::<[i32; 5]>().read_unaligned(), f.add(20).cast::<[u8; 8]>().read(), face)
    }
}
fn create(font: ([i32; 5], [u8; 8], Vec<u16>)) -> usize {
    let mut s = state();
    let font = s.new_font(font.0, font.1, font.2);
    s.add(Object::Font(font))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectW(f: *const u8) -> usize {
    // SAFETY: contrato da função: LOGFONTW.
    create(unsafe { logical(f, true) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectA(f: *const u8) -> usize {
    // SAFETY: contrato da função: LOGFONTA.
    create(unsafe { logical(f, false) })
}
/// ENUMLOGFONTEXDV começa por um LOGFONT.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectExW(f: *const u8) -> usize {
    // SAFETY: idem.
    create(unsafe { logical(f, true) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectExA(f: *const u8) -> usize {
    // SAFETY: idem.
    create(unsafe { logical(f, false) })
}
macro_rules! create_font {
    ($($name:ident, $t:ty, $read:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            out: u32,
            clip: u32,
            quality: u32,
            pitch: u32,
            face: *const $t,
        ) -> usize {
            let flags = [italic, underline, strike, charset, out, clip, quality, pitch].map(|v| v as u8);
            // SAFETY: contrato da função.
            let mut face: Vec<u16> = unsafe { $read(face) };
            face.truncate(31);
            create(([height, width, escapement, orientation, weight], flags, face))
        }
    )*};
}
create_font! {
    CreateFontW, u16, |p| apoio::wstr(p).to_vec();
    CreateFontA, u8, widen;
}

type EnumFont = extern "system" fn(*const u8, *const u8, u32, isize) -> i32;
/// Anuncia as famílias que existem ou, com um nome, os estilos de uma.
fn enumerate(wanted: &[u16], f: EnumFont, param: isize, wide_names: bool) -> i32 {
    const TRUE_TYPE: u32 = 4;
    let mut fonts = state().fonts.list();
    if wanted.is_empty() {
        fonts.sort_by_key(|f| (f.1 - 400).abs() + i32::from(f.2));
        let mut seen: Vec<Vec<u16>> = Vec::new();
        fonts.retain(|f| {
            !seen.iter().any(|s| same_text(s, &f.0)) && {
                seen.push(f.0.clone());
                true
            }
        });
    } else {
        fonts.retain(|f| same_text(&f.0, wanted));
    }
    let mut answer = 1;
    for (name, weight, italic) in fonts {
        let (logical, metrics) = {
            let mut s = state();
            let font = s.new_font([32, 0, 0, 0, weight], [italic.into(), 0, 0, 0, 0, 0, 0, 0x20], name.clone());
            let Kind::Outline(o) = &font.kind else { continue };
            let mut metrics = metrics(&font, wide_names);
            // NEWTEXTMETRICEX: estilo, unidades, altura e largura médias.
            metrics.resize(metrics.len().next_multiple_of(4), 0);
            for v in [if italic { 1 } else { 0 } | if weight >= 600 { 0x20 } else { 0x40 }, 2048, 2048, 1000] {
                metrics.extend(i32::to_le_bytes(v));
            }
            metrics.resize(100, 0);
            let mut logical = Font { numbers: [32, o.average, 0, 0, weight], ..font.clone() }.describe(wide_names);
            let style = match (weight >= 600, italic) {
                (false, false) => "Regular",
                (true, false) => "Bold",
                (false, true) => "Italic",
                (true, true) => "Bold Italic",
            };
            let style: Vec<u16> = style.encode_utf16().collect();
            let mut full = name.clone();
            if style.len() != 7 {
                full.push(32);
                full.extend(&style);
            }
            // Nome completo, estilo e alfabeto.
            for (text, room) in [(full, 64), (style, 32), ("Western".encode_utf16().collect(), 32)] {
                let start = logical.len();
                if wide_names {
                    logical.extend(text.iter().take(room - 1).flat_map(|c| c.to_le_bytes()));
                    logical.resize(start + room * 2, 0);
                } else {
                    logical.extend(narrow(&text).iter().take(room - 1));
                    logical.resize(start + room, 0);
                }
            }
            (logical, metrics)
        };
        answer = f(logical.as_ptr(), metrics.as_ptr(), TRUE_TYPE, param);
        if answer == 0 {
            break;
        }
    }
    answer
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumFontFamiliesExW(_: usize, l: *const u8, f: EnumFont, param: isize, _: u32) -> i32 {
    // SAFETY: contrato da função: LOGFONTW.
    enumerate(&unsafe { logical(l, true) }.2, f, param, true)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumFontFamiliesExA(_: usize, l: *const u8, f: EnumFont, param: isize, _: u32) -> i32 {
    // SAFETY: idem: LOGFONTA.
    enumerate(&unsafe { logical(l, false) }.2, f, param, false)
}
macro_rules! enum_fonts {
    ($($name:ident, $t:ty, $read:expr, $wide:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(_: usize, name: *const $t, f: EnumFont, param: isize) -> i32 {
            // SAFETY: contrato da função.
            enumerate(&unsafe { $read(name, -1) }, f, param, $wide)
        }
    )*};
}
enum_fonts! {
    EnumFontFamiliesW, u16, units, true;
    EnumFontsW, u16, units, true;
    EnumFontFamiliesA, u8, bytes, false;
    EnumFontsA, u8, bytes, false;
}
constant! {
    GetKerningPairsW(usize, u32, usize) -> u32 = 0;
    GetTextCharset(usize) -> i32 = 0;
    // A página do sistema é UTF-8.
    GdiGetCodePage(usize) -> u32 = 65001;
}
/// FONTSIGNATURE: os alfabetos, em 24 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextCharsetInfo(_: usize, out: *mut [u32; 6], _: u32) -> i32 {
    if !out.is_null() {
        // SAFETY: contrato da função.
        unsafe { out.write([7, 0, 0, 0, 1, 0]) };
    }
    0
}

/// Altura da linha e largura média, para os controles daqui.
pub fn look_width(s: &mut State, hdc: usize) -> (i32, i32) {
    let f = s.selected(hdc);
    (f.w(), f.h())
}
/// Largura de um texto com a fonte de um DC, sem contar os `&` das letras sublinhadas.
pub fn measure(hdc: usize, text: &[u16]) -> i32 {
    let mut r = Rect::EMPTY;
    // SAFETY: variáveis locais. DT_CALCRECT | DT_SINGLELINE.
    unsafe { DrawTextW(hdc, text.as_ptr(), text.len() as i32, &mut r, dt::CALCRECT | dt::SINGLELINE) };
    r.w()
}
