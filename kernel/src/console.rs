//! Saída de texto na tela e na porta serial.

use crate::arch::serial;
use crate::print;
use crate::sync::Lock;
use alloc::vec::Vec;
use base::ansi::{Parser, Step};
use base::bootinfo::{Framebuffer, PixelOrder};
use core::fmt::{self, Write};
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
        let (a, b) = self.dirty.unwrap_or((first, end));
        self.dirty = Some((a.min(first), b.max(end).min(self.fb.height)));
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

    fn draw(&mut self, col: usize, row: usize, cell: Cell) {
        let slot = row * self.cols + col;
        if self.cells[slot] == cell {
            return;
        }
        self.cells[slot] = cell;
        if !self.hidden {
            self.paint(col, row);
        }
    }

    fn paint(&mut self, col: usize, row: usize) {
        let cell = self.cells[row * self.cols + col];
        let mut buf = [0; 4];
        let glyph = self
            .font
            .glyph_for_utf8(cell.ch.encode_utf8(&mut buf).as_bytes())
            .or_else(|| self.font.glyph_for_utf8(b"?"));
        let Some(glyph) = glyph else { return };
        for (gy, line) in glyph.enumerate() {
            for (gx, on) in line.enumerate().take(GLYPH_W) {
                let color = if on { cell.color } else { BACKGROUND };
                self.pixel(MARGIN + col * GLYPH_W + gx, MARGIN + row * GLYPH_H + gy, color);
            }
        }
        let top = (MARGIN + row * GLYPH_H) as u32;
        self.touch(top, top + GLYPH_H as u32);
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
        if !hidden {
            s.redraw();
        }
    }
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
