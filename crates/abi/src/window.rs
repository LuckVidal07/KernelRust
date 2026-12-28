//! Janelas, do ponto de vista de um programa. Só as janelas principais existem para o
//! kernel: botões e outras partes internas são desenhados pelo próprio programa.

use alloc::string::String;
pub use base::pad::{PADS, Pad};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }
    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    /// A parte comum, vazia se não houver.
    pub fn meet(&self, o: &Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        if r <= x || b <= y { Self::new(x, y, 0, 0) } else { Self::new(x, y, r - x, b - y) }
    }
    /// O menor retângulo que contém os dois.
    pub fn join(&self, o: &Self) -> Self {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Self { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    pub const fn shift(&self, dx: i32, dy: i32) -> Self {
        Self { x: self.x.saturating_add(dx), y: self.y.saturating_add(dy), w: self.w, h: self.h }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    Hidden,
    #[default]
    Normal,
    Minimized,
    Maximized,
}

/// Como uma janela nasce.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Área do conteúdo, sem a moldura.
    pub area: Rect,
    /// O sistema escolhe a posição.
    pub anywhere: bool,
    pub frame: bool,
    pub resizable: bool,
    /// Fica acima das comuns.
    pub above: bool,
    /// Nunca recebe o teclado: menus e listas abertas.
    pub passive: bool,
    pub show: Show,
    /// Recebe o teclado ao aparecer, se quem o tem agora permitir.
    pub activate: bool,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Area(Rect),
    Title(String),
    /// O segundo valor pede o teclado.
    Show(Show, bool),
    /// Traz para a frente e pede o teclado.
    Activate,
    /// Moldura, tamanho ajustável e acima das outras.
    Style(bool, bool, bool),
    Pointer(Pointer),
    /// Leva o ponteiro a um ponto da tela.
    Warp(i32, i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Pointer {
    #[default]
    Arrow = 0,
    Text,
    Hand,
    Cross,
    /// Os quatro sentidos de ajuste de tamanho.
    Horizontal,
    Vertical,
    Falling,
    Rising,
    Hidden,
}

impl Pointer {
    pub fn from_number(n: u32) -> Self {
        use Pointer::*;
        [Arrow, Text, Hand, Cross, Horizontal, Vertical, Falling, Rising, Hidden]
            .into_iter()
            .find(|p| *p as u32 == n)
            .unwrap_or_default()
    }
}

/// Teclas de combinação seguradas.
pub mod modifiers {
    pub const SHIFT: u8 = 1;
    pub const CONTROL: u8 = 2;
    pub const ALT: u8 = 4;
    pub const WIN: u8 = 8;
}
/// Botões do mouse.
pub mod buttons {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const MIDDLE: u8 = 4;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Pediram para fechar a janela.
    Close,
    /// Posição ou tamanho novos do conteúdo.
    Area(Rect),
    Show(Show),
    Focus(bool),
    /// `code`: conjunto 1, com 0xE000 somado nas teclas estendidas.
    Key {
        code: u16,
        down: bool,
        repeat: bool,
        ch: Option<char>,
        modifiers: u8,
    },
    /// Posição a partir do canto do conteúdo, deslocamento do mouse e botões apertados.
    Mouse {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        wheel: i32,
        buttons: u8,
        modifiers: u8,
    },
    /// O ponteiro saiu da janela.
    Leave,
    /// Recado do próprio programa, sem sentido para o kernel.
    Posted {
        message: u32,
        a: u64,
        b: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowError {
    /// Não há tela.
    Unsupported,
    /// Janela inexistente ou de outro programa, ou pedido sem sentido.
    Invalid,
    /// Janelas ou recados demais.
    Limit,
    NoMemory,
    /// Os pontos não estão na memória do programa.
    BadAddress,
    /// Só as ferramentas do sistema podem.
    Denied,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub area: Rect,
    /// Área com a moldura.
    pub outer: Rect,
    pub show: Show,
    pub focused: bool,
}

/// O que há na tela além das janelas do programa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Desk {
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
    pub buttons: u8,
    pub modifiers: u8,
    /// Janela deste programa que tem o teclado, ou zero.
    pub focus: u32,
    /// Altura da tela sem a barra de tarefas.
    pub work: i32,
}

/// Um controle de jogo ligado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadState {
    pub vendor: u16,
    pub product: u16,
    pub pad: Pad,
    /// Quantas vezes já mudou.
    pub changes: u32,
    /// Quando mudou, em microssegundos desde o início do sistema.
    pub time: u64,
}

/// Um programa só alcança as próprias janelas, e só recebe teclas e cliques feitos nelas.
/// Cada janela é da thread que a criou, e os eventos vão para a fila dela.
pub trait Windows {
    fn desk(&mut self) -> Result<Desk, WindowError>;
    fn create(&mut self, options: Options) -> Result<u32, WindowError>;
    fn destroy(&mut self, window: u32) -> Result<(), WindowError>;
    fn change(&mut self, window: u32, change: Change) -> Result<(), WindowError>;
    fn info(&mut self, window: u32) -> Result<Info, WindowError>;
    /// Copia pontos (0xRRGGBB) da memória do programa para `area` do conteúdo. `from` é o
    /// endereço do primeiro, e `stride`, quantos há de uma linha à seguinte.
    fn present(&mut self, window: u32, area: Rect, from: u64, stride: u32) -> Result<(), WindowError>;
    /// Próximo evento da thread atual, com a janela a que se refere (zero, se nenhuma).
    fn next(&mut self) -> Option<(u32, Event)>;
    /// Há um evento para `next`?
    fn pending(&self) -> bool;
    /// Põe um recado na fila de uma thread deste programa.
    fn post(&mut self, thread: u32, window: u32, event: Event) -> Result<(), WindowError>;
    /// Abre um programa como o menu do sistema faria. Só para as ferramentas do sistema.
    fn open(&mut self, line: String, folder: String) -> Result<(), WindowError>;
    /// Os controles de jogo. Só vê o que está apertado quem tem o teclado.
    fn pads(&mut self) -> [Option<PadState>; PADS];
}
