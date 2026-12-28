//! Desenho em uma área de pontos 0xRRGGBB, sempre dentro de um recorte.

use abi::window::{Pointer, Rect};
use spleen_font::{FONT_8X16, PSF2Font};

pub const LETTER: (i32, i32) = (8, 16);

pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    clip: Rect,
}

impl<'a> Canvas<'a> {
    /// `width` pontos por linha. O que sobrar de uma linha incompleta não é usado.
    pub fn new(pixels: &'a mut [u32], width: i32) -> Self {
        let height = pixels.len().checked_div(width.max(0) as usize).unwrap_or(0) as i32;
        Self { pixels, width, clip: Rect::new(0, 0, width, height) }
    }

    /// O mesmo desenho, limitado também a `r`.
    pub fn within(&mut self, r: &Rect) -> Canvas<'_> {
        Canvas { width: self.width, clip: self.clip.meet(r), pixels: self.pixels }
    }

    pub fn clip(&self) -> Rect {
        self.clip
    }

    /// Pontos de uma linha entre duas colunas já dentro do recorte.
    fn line(&mut self, y: i32, x: i32, w: i32) -> &mut [u32] {
        let at = y as usize * self.width as usize + x as usize;
        &mut self.pixels[at..at + w as usize]
    }

    pub fn fill(&mut self, r: &Rect, color: u32) {
        let r = self.clip.meet(r);
        for y in r.y..r.bottom() {
            self.line(y, r.x, r.w).fill(color);
        }
    }

    pub fn point(&mut self, x: i32, y: i32, color: u32) {
        if self.clip.contains(x, y) {
            self.line(y, x, 1)[0] = color;
        }
    }

    /// Copia uma imagem de `width` pontos por linha com o canto em (x, y).
    pub fn image(&mut self, x: i32, y: i32, source: &[u32], width: i32) {
        let height = source.len().checked_div(width.max(0) as usize).unwrap_or(0) as i32;
        let r = self.clip.meet(&Rect::new(x, y, width, height));
        for row in r.y..r.bottom() {
            let from = (row - y) as usize * width as usize + (r.x - x) as usize;
            self.line(row, r.x, r.w).copy_from_slice(&source[from..from + r.w as usize]);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, color: u32) {
        let area = Rect::new(x, y, i32::MAX / 2, LETTER.1);
        if self.clip.meet(&area).is_empty() {
            return;
        }
        let Ok(mut font) = PSF2Font::new(FONT_8X16) else { return };
        let mut at = x;
        for c in text.chars() {
            if at >= self.clip.right() {
                break;
            }
            let mut b = [0; 4];
            let known = font.glyph_for_utf8(c.encode_utf8(&mut b).as_bytes());
            for (gy, line) in known.or_else(|| font.glyph_for_utf8(b"?")).into_iter().flatten().enumerate() {
                for (gx, _) in line.enumerate().filter(|l| l.1) {
                    self.point(at + gx as i32, y + gy as i32, color);
                }
            }
            at += LETTER.0;
        }
    }

    /// Desenha o ponteiro com a ponta em (x, y).
    pub fn pointer(&mut self, shape: Pointer, x: i32, y: i32) {
        let Some((art, (hx, hy))) = drawing(shape) else { return };
        for (row, line) in art.iter().enumerate() {
            for (col, dot) in line.bytes().enumerate() {
                let color = match dot {
                    b'#' => 0,
                    b'o' => 0xff_ff_ff,
                    _ => continue,
                };
                self.point(x - hx + col as i32, y - hy + row as i32, color);
            }
        }
    }
}

/// Área que o ponteiro ocupa, com folga para qualquer forma.
pub fn pointer_area(x: i32, y: i32) -> Rect {
    Rect::new(x - 10, y - 10, 32, 32)
}

/// Desenho e ponto ativo.
fn drawing(shape: Pointer) -> Option<(&'static [&'static str], (i32, i32))> {
    Some(match shape {
        Pointer::Hidden => return None,
        Pointer::Arrow => (ARROW, (0, 0)),
        Pointer::Hand => (HAND, (5, 0)),
        Pointer::Text => (TEXT, (3, 8)),
        Pointer::Cross => (CROSS, (7, 7)),
        Pointer::Horizontal => (HORIZONTAL, (8, 4)),
        Pointer::Vertical => (VERTICAL, (4, 8)),
        Pointer::Falling => (FALLING, (6, 6)),
        Pointer::Rising => (RISING, (6, 6)),
    })
}

const ARROW: &[&str] = &[
    "#",
    "##",
    "#o#",
    "#oo#",
    "#ooo#",
    "#oooo#",
    "#ooooo#",
    "#oooooo#",
    "#ooooooo#",
    "#oooooooo#",
    "#ooooooooo#",
    "#oooooo#####",
    "#ooo#oo#",
    "#oo##oo#",
    "#o#  #oo#",
    "##   #oo#",
    "#     #oo#",
    "      #oo#",
    "       ##",
];
const HAND: &[&str] = &[
    "     ##",
    "    #oo#",
    "    #oo#",
    "    #oo#",
    "    #oo###",
    "    #oo#oo###",
    "    #oo#oo#oo##",
    " ## #oo#oo#oo#o#",
    "#oo##ooooooooo#o#",
    "#ooo#oooooooooooo#",
    " #oooooooooooooo#",
    "  #ooooooooooooo#",
    "  #oooooooooooo#",
    "   #ooooooooooo#",
    "    #oooooooooo#",
    "    ############",
];
const TEXT: &[&str] = &[
    "ooo ooo", "o##o##o", "ooo#ooo", "  o#o", "  o#o", "  o#o", "  o#o", "  o#o", "  o#o", "  o#o", "  o#o", "  o#o",
    "  o#o", "  o#o", "ooo#ooo", "o##o##o", "ooo ooo",
];
const CROSS: &[&str] = &[
    "      ooo",
    "      o#o",
    "      o#o",
    "      o#o",
    "      o#o",
    "      o#o",
    "ooooooo#ooooooo",
    "o#############o",
    "ooooooo#ooooooo",
    "      o#o",
    "      o#o",
    "      o#o",
    "      o#o",
    "      o#o",
    "      ooo",
];
const HORIZONTAL: &[&str] = &[
    "   oo       oo",
    "  o#o       o#o",
    " o##ooooooooo##o",
    "o###############o",
    "################o",
    "o###############o",
    " o##ooooooooo##o",
    "  o#o       o#o",
    "   oo       oo",
];
const VERTICAL: &[&str] = &[
    "    o",
    "   o#o",
    "  o###o",
    " o#####o",
    "ooo###ooo",
    "  o###o",
    "  o###o",
    "  o###o",
    "  o###o",
    "  o###o",
    "  o###o",
    "  o###o",
    "ooo###ooo",
    " o#####o",
    "  o###o",
    "   o#o",
    "    o",
];
const FALLING: &[&str] = &[
    "ooooooo",
    "o#####o",
    "o####o",
    "o###o",
    "o####o",
    "o#oo##o",
    "oo  o##o  oo",
    "     o##oo#o",
    "      o####o",
    "       o###o",
    "      o####o",
    "     o#####o",
    "     ooooooo",
];
const RISING: &[&str] = &[
    "     ooooooo",
    "     o#####o",
    "      o####o",
    "       o###o",
    "      o####o",
    "     o##oo#o",
    "oo  o##o  oo",
    "o#oo##o",
    "o####o",
    "o###o",
    "o####o",
    "o#####o",
    "ooooooo",
];
