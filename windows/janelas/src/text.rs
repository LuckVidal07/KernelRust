//! Texto. As letras são as da fonte Spleen, de largura fixa, em seis tamanhos: qualquer
//! fonte pedida vira a de altura mais próxima.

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
const FACE: &str = "Spleen";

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

#[derive(Clone)]
pub struct Font {
    size: usize,
    /// LOGFONT como o programa a deu: cinco inteiros e oito bytes.
    numbers: [i32; 5],
    flags: [u8; 8],
    face: Vec<u16>,
}

impl Font {
    pub fn system() -> Self {
        Self::new([-16, 0, 0, 0, 400], [0; 8], FACE.encode_utf16().collect())
    }
    pub fn new(numbers: [i32; 5], flags: [u8; 8], face: Vec<u16>) -> Self {
        let asked = match numbers[0].saturating_abs() {
            0 => 16,
            n => n,
        };
        let size = (0..SIZES.len()).min_by_key(|&i| (SIZES[i].1 - asked).abs()).unwrap_or(2);
        Self { size, numbers, flags, face }
    }
    pub fn w(&self) -> i32 {
        SIZES[self.size].0
    }
    pub fn h(&self) -> i32 {
        SIZES[self.size].1
    }
    fn ascent(&self) -> i32 {
        self.h() * 13 / 16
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

/// Quantos lugares um texto ocupa. A largura é a mesma para todos os caracteres.
fn columns(text: &[u16]) -> i32 {
    char::decode_utf16(text.iter().copied()).count().min(1 << 20) as i32
}

impl State {
    /// Escreve sem mexer no fundo, com o canto de cima à esquerda em um ponto da imagem.
    pub fn letters(&mut self, p: &Place, clip: &Rect, font: &Font, color: u32, x: i32, y: i32, text: &[u16]) {
        let (w, h) = (font.w(), font.h());
        let mut at = x;
        let underline = (font.flags[1] != 0).then(|| y + font.ascent() + 1);
        for c in char::decode_utf16(text.iter().copied()) {
            let area = Rect::sized(at, y, w + 1, h);
            let c = c.unwrap_or('?');
            if c > ' ' && !area.meet(clip).is_empty() {
                let rows = self.text.letter(font.size, c);
                for r in p.clip.rects().iter().map(|r| r.meet(clip).meet(&area)).filter(|r| !r.is_empty()) {
                    for (row, bits) in rows.iter().enumerate() {
                        let y = y + row as i32;
                        let mut bits = *bits;
                        if font.bold() {
                            bits |= bits >> 1;
                        }
                        if bits == 0 || y < r.t || y >= r.b {
                            continue;
                        }
                        for x in r.l..r.r.min(at + 32) {
                            if bits << (x - at) >> 31 != 0 {
                                p.view.write(x, y, &[color]);
                            }
                        }
                    }
                }
            }
            at = sane(at + w);
        }
        if let Some(y) = underline {
            let line = Rect { l: x, r: at, t: y, b: y + 1 }.meet(clip);
            p.clip.rects().iter().for_each(|r| p.view.fill(&r.meet(&line), color));
        }
        self.touched(p, &Rect { l: x, t: y, r: at + 1, b: y + h }.meet(clip));
    }

    /// `ExtTextOut`: opções ETO_OPAQUE (2) e ETO_CLIPPED (4).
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
        let width = match dx {
            Some(d) => d.iter().fold(0, |a, &b| sane(a + sane(b))),
            None => sane(columns(text).saturating_mul(font.w())),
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
        match dx {
            // Cada letra no lugar que o programa escolheu.
            Some(d) => {
                let mut x = left;
                for (c, d) in text.iter().zip(d) {
                    self.letters(&p, &clip, &font, look.text, x, top, &[*c]);
                    x = sane(x + sane(*d));
                }
            }
            None => self.letters(&p, &clip, &font, look.text, left, top, text),
        }
        if look.align & 1 != 0
            && let Some(l) = self.look(hdc)
        {
            l.at.x = sane(l.at.x + width);
        }
    }
    fn selected(&mut self, hdc: usize) -> Font {
        let h = self.look(hdc).map_or(0, |l| l.font);
        self.font(h)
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
        // ETO_GLYPH_INDEX: os números não são letras, e não há como saber quais seriam.
        let text = if options & 0x10 != 0 { &[] } else { units(text, n as i32) };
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
    pub const NOCLIP: u32 = 0x100;
    pub const CALCRECT: u32 = 0x400;
    pub const NOPREFIX: u32 = 0x800;
    pub const END_ELLIPSIS: u32 = 0x8000;
    pub const WORD_ELLIPSIS: u32 = 0x4_0000;
    pub const PATH_ELLIPSIS: u32 = 0x4000;
}

/// Divide em linhas de até `most` caracteres e tira os `&`. O segundo valor diz qual letra
/// de cada linha é sublinhada.
fn layout(text: &[u16], flags: u32, most: usize) -> Vec<(Vec<u16>, Option<usize>)> {
    const AMP: u16 = b'&' as u16;
    const SPACE: u16 = b' ' as u16;
    let mut lines = alloc::vec![(Vec::new(), None)];
    let mut it = text.iter().copied().peekable();
    while let Some(c) = it.next() {
        let Some((line, mark)) = lines.last_mut() else { break };
        match c {
            AMP if flags & dt::NOPREFIX == 0 => match it.next() {
                Some(AMP) => line.push(AMP),
                Some(n) => {
                    *mark = Some(line.len());
                    line.push(n);
                }
                None => {}
            },
            13 | 10 if flags & dt::SINGLELINE == 0 => {
                if c == 13 && it.peek() == Some(&10) {
                    it.next();
                }
                lines.push((Vec::new(), None));
                continue;
            }
            13 => {}
            9 => {
                let n = 8 - line.len() % 8;
                line.extend(core::iter::repeat_n(SPACE, n));
            }
            c => line.push(c),
        }
        if flags & dt::WORDBREAK != 0 && flags & dt::SINGLELINE == 0 && line.len() > most && most > 0 {
            let cut = line.iter().rposition(|&c| c == SPACE).filter(|&i| i > 0);
            let rest = match cut {
                Some(i) => {
                    let rest = line.split_off(i + 1);
                    line.pop();
                    rest
                }
                None => line.split_off(most),
            };
            // Um espaço que não coube não começa a linha seguinte.
            lines.push((rest, None));
        }
    }
    lines
}

unsafe fn draw_text(hdc: usize, text: &[u16], r: *mut Rect, flags: u32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    let area = unsafe { r.read() }.tame();
    let mut s = state();
    let font = s.selected(hdc);
    let (w, h) = (font.w(), font.h());
    let most = (area.w() / w).max(0) as usize;
    let mut lines = layout(text, flags, most);
    let tall = sane((lines.len() as i32).saturating_mul(h));
    let widest = lines.iter().map(|l| columns(&l.0)).max().unwrap_or(0).saturating_mul(w);
    if flags & dt::CALCRECT != 0 {
        let used = Rect { l: area.l, t: area.t, r: area.l + sane(widest), b: area.t + tall };
        // SAFETY: idem.
        unsafe { r.write(used) };
        return tall;
    }
    if flags & (dt::END_ELLIPSIS | dt::WORD_ELLIPSIS | dt::PATH_ELLIPSIS) != 0 {
        for (line, _) in lines.iter_mut().filter(|l| l.0.len() > most) {
            line.truncate(most.saturating_sub(3));
            line.extend([u16::from(b'.'); 3]);
        }
    }
    let Some((p, look)) = s.place(hdc) else { return tall };
    let mut y = match flags & (dt::VCENTER | dt::BOTTOM) {
        dt::VCENTER if flags & dt::SINGLELINE != 0 => area.t + (area.h() - h) / 2,
        dt::BOTTOM if flags & dt::SINGLELINE != 0 => area.b - h,
        _ => area.t,
    };
    let clip = if flags & dt::NOCLIP != 0 { p.view.area() } else { p.rect(&area) };
    for (line, mark) in &lines {
        let wide = sane(columns(line).saturating_mul(w));
        let x = match flags & (dt::CENTER | dt::RIGHT) {
            dt::CENTER => area.l + (area.w() - wide) / 2,
            dt::RIGHT => area.r - wide,
            _ => area.l,
        };
        let at = Rect::sized(x + p.x, y + p.y, wide, h);
        if look.opaque {
            s.fill_brush(&p, &look, &at.meet(&clip), &Brush::Solid(look.back));
        }
        s.letters(&p, &clip, &font, look.text, at.l, at.t, line);
        if let Some(i) = mark {
            let under = Rect::sized(at.l + *i as i32 * w, at.t + font.ascent() + 1, w, 1).meet(&clip);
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

// ---- medidas ----

unsafe fn extent(hdc: usize, text: &[u16], out: *mut Point) -> i32 {
    let f = state().selected(hdc);
    // SAFETY: contrato das funções que chamam esta; SIZE tem a forma de POINT.
    unsafe { out.write(Point { x: columns(text).saturating_mul(f.w()), y: f.h() }) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentPoint32W(hdc: usize, text: *const u16, n: i32, out: *mut Point) -> i32 {
    // SAFETY: contrato da função.
    unsafe { extent(hdc, units(text, n), out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentPoint32A(hdc: usize, text: *const u8, n: i32, out: *mut Point) -> i32 {
    // SAFETY: idem.
    unsafe { extent(hdc, &bytes(text, n), out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentPointW(hdc: usize, text: *const u16, n: i32, out: *mut Point) -> i32 {
    // SAFETY: idem.
    unsafe { extent(hdc, units(text, n), out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextExtentPointA(hdc: usize, text: *const u8, n: i32, out: *mut Point) -> i32 {
    // SAFETY: idem.
    unsafe { extent(hdc, &bytes(text, n), out) }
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
    let w = state().selected(hdc).w();
    // SAFETY: idem.
    unsafe {
        let fits = (most.max(0) / w).min(n);
        if !fit.is_null() {
            fit.write(fits);
        }
        if !each.is_null() {
            let count = if fit.is_null() { n } else { fits };
            (0..count).for_each(|i| each.add(i as usize).write((i + 1).saturating_mul(w)));
        }
        extent(hdc, units(text, n), out)
    }
}

unsafe fn metrics(hdc: usize, out: *mut u8, wide: bool) -> i32 {
    let f = state().selected(hdc);
    let (w, h, up) = (f.w(), f.h(), f.ascent());
    let mut b: Vec<u8> = Vec::new();
    for v in [h, up, h - up, 0, 0, w, w, if f.bold() { 700 } else { 400 }, 0, 96, 96] {
        b.extend(v.to_le_bytes());
    }
    // Primeiro e último caracteres, o que substitui os que faltam e o que separa palavras.
    if wide {
        b.extend([0x20u16, 0xfffd, 0x3f, 0x20].iter().flat_map(|c| c.to_le_bytes()));
    } else {
        b.extend([0x20, 0xff, 0x3f, 0x20]);
    }
    // Itálico, sublinhado, riscado, família (largura fixa é o bit 0 desligado) e alfabeto.
    b.extend([0, f.flags[1], 0, 0x30, 0]);
    // SAFETY: contrato das funções que chamam esta.
    unsafe { out.copy_from_nonoverlapping(b.as_ptr(), b.len()) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextMetricsW(hdc: usize, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe { metrics(hdc, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextMetricsA(hdc: usize, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { metrics(hdc, out, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharWidth32W(hdc: usize, first: u32, last: u32, out: *mut i32) -> i32 {
    let w = state().selected(hdc).w();
    for i in 0..=last.saturating_sub(first) as usize {
        // SAFETY: idem.
        unsafe { out.add(i).write(w) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharWidth32A(hdc: usize, first: u32, last: u32, out: *mut i32) -> i32 {
    // SAFETY: idem.
    unsafe { GetCharWidth32W(hdc, first, last, out) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCharABCWidthsW(hdc: usize, first: u32, last: u32, out: *mut [i32; 3]) -> i32 {
    let w = state().selected(hdc).w();
    for i in 0..=last.saturating_sub(first) as usize {
        // SAFETY: idem.
        unsafe { out.add(i).write([0, w, 0]) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTextFaceW(_: usize, cap: i32, out: *mut u16) -> i32 {
    let face: Vec<u16> = FACE.encode_utf16().collect();
    // SAFETY: idem.
    if out.is_null() { face.len() as i32 + 1 } else { unsafe { copy(&face, out, cap) + 1 } }
}

// ---- fontes ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectW(f: *const u8) -> usize {
    // SAFETY: contrato da função: LOGFONTW.
    let font = unsafe {
        let face = f.add(28).cast::<[u16; 32]>().read();
        let end = face.iter().position(|&c| c == 0).unwrap_or(32);
        Font::new(f.cast::<[i32; 5]>().read(), f.add(20).cast::<[u8; 8]>().read(), face[..end].to_vec())
    };
    state().add(Object::Font(font))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFontIndirectA(f: *const u8) -> usize {
    // SAFETY: contrato da função: LOGFONTA.
    let font = unsafe {
        let face = f.add(28).cast::<[u8; 32]>().read();
        let end = face.iter().position(|&c| c == 0).unwrap_or(32);
        Font::new(f.cast::<[i32; 5]>().read(), f.add(20).cast::<[u8; 8]>().read(), wide(&face[..end]))
    };
    state().add(Object::Font(font))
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
            state().add(Object::Font(Font::new([height, width, escapement, orientation, weight], flags, face)))
        }
    )*};
}
create_font! {
    CreateFontW, u16, |p| apoio::wstr(p).to_vec();
    CreateFontA, u8, widen;
}

type EnumFont = extern "system" fn(*const u8, *const u8, u32, isize) -> i32;
/// Anuncia a única família que existe.
fn enumerate(hdc: usize, f: EnumFont, param: isize) -> i32 {
    let mut font = [0u8; 348];
    let logical = Font::system().describe(true);
    font[..logical.len()].copy_from_slice(&logical);
    font[92..92 + FACE.len() * 2].copy_from_slice(&logical[28..28 + FACE.len() * 2]);
    let mut metrics = [0u8; 100];
    // SAFETY: a área é maior do que TEXTMETRICW.
    unsafe { GetTextMetricsW(hdc, metrics.as_mut_ptr()) };
    f(font.as_ptr(), metrics.as_ptr(), 1, param)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesExW(hdc: usize, _: usize, f: EnumFont, param: isize, _: u32) -> i32 {
    enumerate(hdc, f, param)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesW(hdc: usize, _: usize, f: EnumFont, param: isize) -> i32 {
    enumerate(hdc, f, param)
}
constant! {
    // Fontes do programa não são lidas: ele recebe a do sistema.
    AddFontResourceExW(usize, u32, usize) -> i32 = 0;
    AddFontMemResourceEx(usize, u32, usize, usize) -> usize = 0;
    RemoveFontResourceExW(usize, u32, usize) -> i32 = 0;
    RemoveFontMemResourceEx(usize) -> i32 = 0;
    GetFontData(usize, u32, u32, usize, u32) -> u32 = u32::MAX;
    GetGlyphOutlineW(usize, u32, u32, usize, u32, usize, usize) -> u32 = u32::MAX;
    GetKerningPairsW(usize, u32, usize) -> u32 = 0;
    GetTextCharset(usize) -> i32 = 0;
    GetOutlineTextMetricsW(usize, u32, usize) -> u32 = 0;
    GetGlyphIndicesW(usize, usize, i32, usize, u32) -> u32 = u32::MAX;
}

/// Letras no estilo de um DC, para os controles daqui.
pub fn look_width(s: &mut State, hdc: usize) -> (i32, i32) {
    let f = s.selected(hdc);
    (f.w(), f.h())
}
