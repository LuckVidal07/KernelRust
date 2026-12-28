//! Saída de texto na tela e na porta serial.

use crate::arch::serial;
use crate::print;
use crate::sync::Lock;
use alloc::vec::Vec;
use base::ansi::{Parser, Step};
use base::bootinfo::{Framebuffer, PixelOrder};
use core::fmt::{self, Write};
use core::ops::Range;
use desktop::{Canvas, Rect};
use spleen_font::{FONT_12X24, PSF2Font};

const GLYPH_W: usize = 12;
const GLYPH_H: usize = 24;
const MARGIN: usize = 16;
const BACKGROUND: u32 = 0x10_14_1c;

pub const TEXT: u32 = 0xd8_de_e9;
pub const ACCENT: u32 = 0xf2_8c_38;
pub const OK: u32 = 0x8f_c9_6b;
pub const ERROR: u32 = 0xff_6b_6b;

#[derive(Clone, Copy, PartialEq)]
struct Cell {
    ch: char,
    color: u32,
}
const BLANK: Cell = Cell { ch: ' ', color: TEXT };

struct Screen {
    fb: Framebuffer,
    font: PSF2Font<'static>,
    cols: usize,
    rows: usize,
    /// Cópia do que está na tela: ler a memória de vídeo é muito lento.
    cells: Vec<Cell>,
    x: usize,
    y: usize,
    color: u32,
    parser: Parser,
    /// Outra coisa está na tela: o texto continua guardado, sem ser desenhado.
    hidden: bool,
    /// Primeira linha de pontos alterada e a seguinte à última.
    dirty: Option<(u32, u32)>,
    /// O mesmo, do que mudou no texto enquanto ele estava escondido.
    unseen: Option<(u32, u32)>,
}

fn stretch(range: &mut Option<(u32, u32)>, first: u32, end: u32) {
    let (a, b) = range.unwrap_or((first, end));
    *range = Some((a.min(first), b.max(end)));
}

static SCREEN: Lock<Option<Screen>> = Lock::new(None);

impl Screen {
    fn new(fb: Framebuffer) -> Option<Self> {
        let cols = (fb.width as usize).checked_sub(2 * MARGIN)? / GLYPH_W;
        let rows = (fb.height as usize).checked_sub(2 * MARGIN)? / GLYPH_H;
        if fb.size == 0 || cols == 0 || rows == 0 {
            return None;
        }
        let font = PSF2Font::new(FONT_12X24).ok()?;
        let cells = alloc::vec![BLANK; cols * rows];
        let mut s = Self {
            fb,
            font,
            cols,
            rows,
            cells,
            x: 0,
            y: 0,
            color: TEXT,
            parser: Parser::new(),
            hidden: false,
            dirty: None,
            unseen: None,
        };
        s.wipe();
        Some(s)
    }

    fn wipe(&mut self) {
        for y in 0..self.fb.height as usize {
            for x in 0..self.fb.width as usize {
                self.pixel(x, y, BACKGROUND);
            }
        }
        self.touch(0, self.fb.height);
    }

    fn touch(&mut self, first: u32, end: u32) {
        stretch(&mut self.dirty, first, end.min(self.fb.height));
    }

    /// Desenha tudo de novo a partir do texto guardado.
    fn redraw(&mut self) {
        self.wipe();
        for slot in 0..self.cells.len() {
            if self.cells[slot] != BLANK {
                self.paint(slot % self.cols, slot / self.cols);
            }
        }
    }

    fn pixel(&mut self, x: usize, y: usize, rgb: u32) {
        if x >= self.fb.width as usize || y >= self.fb.height as usize {
            return;
        }
        let v = match self.fb.order {
            PixelOrder::Bgr => rgb,
            PixelOrder::Rgb => rgb.swap_bytes() >> 8,
        };
        // SAFETY: x e y foram conferidos, e o carregador garantiu que
        // stride * height * 4 bytes estão mapeados.
        unsafe { (self.fb.virt as *mut u32).add(y * self.fb.stride as usize + x).write_volatile(v) }
    }

    fn copy(&mut self, image: &[u32], columns: Range<usize>, rows: Range<usize>) {
        let (width, height, stride) = (self.fb.width as usize, self.fb.height as usize, self.fb.stride as usize);
        assert!(columns.end <= width && rows.end <= height && image.len() >= width * height);
        for y in rows.clone() {
            let from = &image[y * width..][columns.clone()];
            // SAFETY: a área foi conferida acima; ver também `pixel`.
            unsafe {
                let to = (self.fb.virt as *mut u32).add(y * stride + columns.start);
                match self.fb.order {
                    PixelOrder::Bgr => to.copy_from_nonoverlapping(from.as_ptr(), from.len()),
                    PixelOrder::Rgb => {
                        for (i, v) in from.iter().enumerate() {
                            to.add(i).write_volatile(v.swap_bytes() >> 8);
                        }
                    }
                }
            }
        }
        self.touch(rows.start as u32, rows.end as u32);
    }

    fn draw(&mut self, col: usize, row: usize, cell: Cell) {
        let slot = row * self.cols + col;
        if self.cells[slot] == cell {
            return;
        }
        self.cells[slot] = cell;
        if !self.hidden {
            self.paint(col, row);
        } else {
            let top = (MARGIN + row * GLYPH_H) as u32;
            stretch(&mut self.unseen, top, top + GLYPH_H as u32);
        }
    }

    fn paint(&mut self, col: usize, row: usize) {
        self.glyph(col, row, |s, x, y, on, cell| s.pixel(x, y, if on { cell.color } else { BACKGROUND }));
        let top = (MARGIN + row * GLYPH_H) as u32;
        self.touch(top, top + GLYPH_H as u32);
    }

    /// Chama `dot` para cada ponto de um caractere.
    fn glyph(&mut self, col: usize, row: usize, mut dot: impl FnMut(&mut Self, usize, usize, bool, Cell)) {
        let cell = self.cells[row * self.cols + col];
        let mut buf = [0; 4];
        let glyph = self
            .font
            .glyph_for_utf8(cell.ch.encode_utf8(&mut buf).as_bytes())
            .or_else(|| self.font.glyph_for_utf8(b"?"));
        let Some(glyph) = glyph else { return };
        for (gy, line) in glyph.enumerate() {
            for (gx, on) in line.enumerate().take(GLYPH_W) {
                dot(self, MARGIN + col * GLYPH_W + gx, MARGIN + row * GLYPH_H + gy, on, cell);
            }
        }
    }

    fn newline(&mut self) {
        self.x = 0;
        if self.y + 1 < self.rows {
            self.y += 1;
            return;
        }
        for row in 0..self.rows {
            for col in 0..self.cols {
                let below = self.cells.get((row + 1) * self.cols + col).copied().unwrap_or(BLANK);
                self.draw(col, row, below);
            }
        }
    }

    fn put(&mut self, ch: char) {
        match ch {
            '\n' => self.newline(),
            '\r' => self.x = 0,
            '\t' => {
                for _ in 0..8 - self.x % 8 {
                    self.put(' ');
                }
            }
            '\u{8}' => {
                if self.x > 0 {
                    self.x -= 1;
                    self.draw(self.x, self.y, BLANK);
                }
            }
            c if c.is_control() => {}
            _ => {
                if self.x == self.cols {
                    self.newline();
                }
                self.draw(self.x, self.y, Cell { ch, color: self.color });
                self.x += 1;
            }
        }
    }
}

impl Screen {
    /// Recebe texto que pode ter sequências de terminal.
    fn feed(&mut self, ch: char) {
        let (cols, rows) = (self.cols, self.rows);
        let here = self.y * cols + self.x.min(cols - 1);
        match self.parser.feed(ch) {
            Step::Nothing => {}
            Step::Show(c) => self.put(c),
            Step::Color(c) => self.color = c.unwrap_or(TEXT),
            Step::Move(dx, dy) => {
                self.x = self.x.saturating_add_signed(dx as isize).min(cols - 1);
                self.y = self.y.saturating_add_signed(dy as isize).min(rows - 1);
            }
            Step::Column(x) => self.x = x.min(cols - 1),
            Step::Goto(x, y) => (self.x, self.y) = (x.min(cols - 1), y.min(rows - 1)),
            Step::EraseLine(mode) => {
                let line = self.y * cols;
                self.erase(mode, line, here, line + cols);
            }
            Step::EraseScreen(mode) => self.erase(mode, 0, here, rows * cols),
        }
    }
    fn erase(&mut self, mode: u32, start: usize, here: usize, end: usize) {
        let range = match mode {
            0 => here..end,
            1 => start..here + 1,
            _ => start..end,
        };
        for slot in range {
            self.draw(slot % self.cols, slot / self.cols, BLANK);
        }
    }
}

pub fn init(fb: &Framebuffer) {
    let screen = Screen::new(*fb);
    *SCREEN.lock() = screen;
}

/// Passa para outra tela, levando o texto que já foi escrito.
pub fn attach(fb: &Framebuffer) {
    let Some(mut new) = Screen::new(*fb) else { return };
    let mut screen = SCREEN.lock();
    if let Some(old) = screen.as_ref() {
        // Se a tela nova tiver menos linhas, ficam as últimas.
        let skip = (old.y + 1).saturating_sub(new.rows);
        for row in skip..=old.y {
            for col in 0..old.cols.min(new.cols) {
                new.cells[(row - skip) * new.cols + col] = old.cells[row * old.cols + col];
            }
        }
        (new.x, new.y, new.color) = (old.x.min(new.cols), old.y - skip, old.color);
        new.redraw();
    }
    *screen = Some(new);
}

/// Esconde o texto, para outra imagem ocupar a tela, ou o mostra de novo.
pub fn hide(hidden: bool) {
    if let Some(s) = SCREEN.lock().as_mut() {
        s.hidden = hidden;
        s.unseen = None;
        if !hidden {
            s.redraw();
        }
    }
}

/// Deixa `points` linhas de pontos do fim da tela para outro uso.
pub fn reserve(points: u32) {
    let mut screen = SCREEN.lock();
    let Some(s) = screen.as_mut() else { return };
    let rows = ((s.fb.height as usize).saturating_sub(2 * MARGIN + points as usize) / GLYPH_H).max(1);
    // Se não couber tudo, ficam as últimas linhas escritas.
    let skip = (s.y + 1).saturating_sub(rows);
    s.cells.drain(..skip * s.cols);
    s.cells.resize(rows * s.cols, BLANK);
    (s.rows, s.y) = (rows, s.y - skip);
    if s.hidden {
        s.unseen = Some((0, s.fb.height));
    } else {
        s.redraw();
    }
}

/// Linhas em que o texto mudou enquanto estava escondido.
pub fn take_hidden() -> Option<(u32, u32)> {
    SCREEN.lock().as_mut()?.unseen.take()
}

/// Desenha o texto em outro lugar que não a tela.
pub fn paint(canvas: &mut Canvas) {
    let clip = canvas.clip();
    canvas.fill(&clip, BACKGROUND);
    let mut screen = SCREEN.lock();
    let Some(s) = screen.as_mut() else { return };
    let span = |from: i32, to: i32, size: usize, most: usize| {
        let at = |v: i32| (v - MARGIN as i32).max(0) as usize;
        at(from) / size..at(to).div_ceil(size).min(most)
    };
    for row in span(clip.y, clip.bottom(), GLYPH_H, s.rows) {
        for col in span(clip.x, clip.right(), GLYPH_W, s.cols) {
            if s.cells[row * s.cols + col].ch != ' ' {
                s.glyph(col, row, |_, x, y, on, cell| {
                    if on {
                        canvas.point(x as i32, y as i32, cell.color);
                    }
                });
            }
        }
    }
}

/// Leva à tela uma parte de uma imagem do tamanho dela.
pub fn copy(image: &[u32], area: &Rect) {
    /// Linhas por vez, para não segurar as interrupções por muito tempo.
    const STEP: usize = 32;
    let rows = area.y as usize..area.bottom() as usize;
    for first in rows.clone().step_by(STEP) {
        let mut screen = SCREEN.lock();
        let Some(s) = screen.as_mut() else { return };
        let end = (first + STEP).min(rows.end);
        s.copy(image, area.x as usize..area.right() as usize, first..end);
    }
}

/// Largura e altura em pontos, se há tela.
pub fn screen_size() -> Option<(u32, u32)> {
    SCREEN.lock().as_ref().map(|s| (s.fb.width, s.fb.height))
}

pub fn mark_dirty(first: u32, end: u32) {
    if let Some(s) = SCREEN.lock().as_mut() {
        s.touch(first, end);
    }
}

pub fn is_dirty() -> bool {
    SCREEN.lock().as_ref().is_some_and(|s| s.dirty.is_some())
}

/// Linhas de pontos alteradas desde a última chamada.
pub fn take_dirty() -> Option<(u32, u32)> {
    SCREEN.lock().as_mut()?.dirty.take()
}

pub fn set_color(color: u32) {
    if let Some(s) = SCREEN.lock().as_mut() {
        s.color = color;
        // Uma sequência que um programa deixou pela metade não vale para o próximo.
        s.parser = Parser::new();
    }
}

/// (linhas, colunas)
pub fn size() -> (u16, u16) {
    SCREEN.lock().as_ref().map_or((25, 80), |s| (s.rows as u16, s.cols as u16))
}

/// Escreve bytes de um programa, trocando o que não for UTF-8 válido.
pub fn write_bytes(data: &[u8]) {
    for part in data.utf8_chunks() {
        print!("{}{}", part.valid(), if part.invalid().is_empty() { "" } else { "\u{fffd}" });
    }
}

pub fn clear() {
    if let Some(s) = SCREEN.lock().as_mut() {
        for row in 0..s.rows {
            for col in 0..s.cols {
                s.draw(col, row, BLANK);
            }
        }
        (s.x, s.y) = (0, 0);
    }
}

/// # Safety
/// Ver `Lock::force_unlock`.
pub unsafe fn force_unlock() {
    // SAFETY: repassado a quem chama.
    unsafe {
        SCREEN.force_unlock();
        serial::PORT.force_unlock();
    }
}

struct Out;
impl Write for Out {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        serial::PORT.lock().write_str(s)?;
        if let Some(screen) = SCREEN.lock().as_mut() {
            s.chars().for_each(|c| screen.feed(c));
        }
        Ok(())
    }
}

pub fn print(args: fmt::Arguments) {
    let _ = Out.write_fmt(args);
}

/// Só na porta serial: detalhes para diagnóstico.
pub fn log(args: fmt::Arguments) {
    let _ = serial::PORT.lock().write_fmt(args);
}

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::console::log(format_args!("[kernel] {}\n", format_args!($($t)*))) };
}
#[macro_export]
macro_rules! print {
    ($($t:tt)*) => { $crate::console::print(format_args!($($t)*)) };
}
#[macro_export]
macro_rules! println {
    () => { $crate::print!("\n") };
    ($($t:tt)*) => { $crate::console::print(format_args!("{}\n", format_args!($($t)*))) };
}
