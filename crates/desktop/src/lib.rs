//! O sistema de janelas: onde cada uma está, quem recebe teclas e cliques, e como fica a
//! tela. Não toca o hardware nem depende do kernel.
//!
//! O fundo da tela é o console, que recebe o teclado quando nenhuma janela o tem. A moldura
//! é sempre desenhada aqui, e um programa não vê as janelas nem a entrada dos outros.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bar;
mod canvas;
#[cfg(test)]
mod tests;

pub use abi::window::Rect;
use abi::window::{Change, Desk, Event, Info, Options, Pointer, Show, WindowError, buttons, modifiers};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
pub use bar::{BAR, Entry, Request, Spot};
pub use canvas::{Canvas, LETTER};

type Res<T> = Result<T, WindowError>;

/// Altura da barra de título e largura da borda.
const TITLE: i32 = 28;
const BORDER: i32 = 1;
/// Faixa em volta da moldura em que o mouse ajusta o tamanho.
const GRIP: i32 = 6;
const BUTTON: i32 = 36;
/// Janela minimizada: só a barra, no canto da tela.
const CHIP: i32 = 240;
/// Um conteúdo menor que isto não caberia sob os botões da moldura.
const SMALLEST: (i32, i32) = (120, 1);

const MAX_WINDOWS: usize = 64;
/// Janelas de um mesmo programa, e quantas telas cheias elas podem somar em pontos.
const MAX_PER_PROCESS: usize = 32;
const MAX_SCREENS: usize = 6;
const MAX_EVENTS: usize = 4096;
/// Teclas e cliques param antes, para sobrar lugar aos recados do próprio programa.
const MAX_INPUT: usize = 1024;
const MAX_TITLE: usize = 200;

const EDGE: u32 = 0x3b_42_52;
const ACTIVE: u32 = 0x2b_33_44;
const INACTIVE: u32 = 0x1d_23_2e;
const BRIGHT: u32 = 0xec_ef_f4;
const DIM: u32 = 0x8a_93_a5;
const HOT: u32 = 0x43_4c_5e;
const CLOSE: u32 = 0xc4_3b_3b;

// Teclas com sentido para o sistema.
const TAB: u16 = 0x0f;
const F4: u16 = 0x3e;
const EXTENDED: u16 = 0xe000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub process: u32,
    pub thread: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Client,
    Title,
    Minimize,
    Maximize,
    Close,
    /// Bordas presas ao mouse: esquerda, cima, direita e baixo.
    Edge([bool; 4]),
    /// Algo do próprio sistema, com zero no lugar da janela.
    System(Spot),
}

struct Window {
    id: u32,
    owner: Owner,
    title: String,
    /// Conteúdo, em posição da tela.
    area: Rect,
    /// Onde estava antes de ser maximizada.
    restored: Rect,
    frame: bool,
    resizable: bool,
    above: bool,
    /// Não recebe o teclado: menus e listas abertas.
    passive: bool,
    show: Show,
    /// Como estava antes de ser minimizada.
    previous: Show,
    pointer: Pointer,
    pixels: Vec<u32>,
    /// Botões do último evento do mouse, e se ele foi só movimento.
    mouse: (u8, bool),
}

impl Window {
    fn outer(&self) -> Rect {
        let a = self.area;
        if !self.frame || self.show == Show::Maximized && a.y == 0 {
            return a;
        }
        Rect::new(a.x - BORDER, a.y - TITLE, a.w + 2 * BORDER, a.h + TITLE + BORDER)
    }
    fn on_screen(&self) -> bool {
        matches!(self.show, Show::Normal | Show::Maximized)
    }
    /// Botões da barra, da direita para a esquerda.
    fn parts(&self) -> &'static [Part] {
        if self.resizable { &[Part::Close, Part::Maximize, Part::Minimize] } else { &[Part::Close, Part::Minimize] }
    }
    fn button(&self, bar: &Rect, i: usize) -> Rect {
        Rect::new(bar.right() - BUTTON * (i as i32 + 1), bar.y, BUTTON, TITLE - 1)
    }
}

#[derive(Clone, Copy)]
enum Grab {
    /// O mouse é desta janela enquanto houver um botão apertado.
    Client(u32),
    /// Distância do ponteiro ao canto do conteúdo.
    Move(u32, i32, i32),
    /// Bordas presas, área e ponteiro no começo.
    Resize(u32, [bool; 4], Rect, (i32, i32)),
    Button(u32, Part),
    /// Um clique fora das janelas.
    Desk,
    /// A régua do volume.
    Volume,
}

/// O que a camada de cima precisa fazer depois de uma tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Done,
    /// O console tem o teclado, e a tecla é dele.
    Console,
}

pub struct Desktop {
    screen: Rect,
    /// Da de trás para a da frente.
    windows: Vec<Window>,
    last_id: u32,
    /// `None`: o console tem o teclado.
    focus: Option<u32>,
    queues: BTreeMap<u32, VecDeque<(u32, Event)>>,
    /// Threads com eventos novos.
    awake: Vec<u32>,
    damage: Vec<Rect>,
    at: (i32, i32),
    shape: Pointer,
    hover: Option<(u32, Part)>,
    buttons: u8,
    grab: Option<Grab>,
    modifiers: u8,
    /// Teclas apertadas entregues à janela com o teclado.
    held: Vec<u16>,
    bar: Option<bar::Bar>,
    /// Processo que quem usa acabou de abrir: a primeira janela dele recebe o teclado.
    expected: Option<u32>,
}

impl Desktop {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            screen: Rect::new(0, 0, width, height),
            windows: Vec::new(),
            last_id: 0,
            focus: None,
            queues: BTreeMap::new(),
            awake: Vec::new(),
            damage: Vec::new(),
            at: (width / 2, height / 2),
            shape: Pointer::Arrow,
            hover: None,
            buttons: 0,
            grab: None,
            modifiers: 0,
            held: Vec::new(),
            bar: None,
            expected: None,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.screen.w, self.screen.h)
    }

    /// Há algo além do console na tela?
    pub fn visible(&self) -> bool {
        self.bar.is_some() || self.any()
    }

    /// Há alguma janela à vista?
    pub fn any(&self) -> bool {
        self.windows.iter().any(|w| w.show != Show::Hidden)
    }

    /// Título da janela com o teclado.
    pub fn focused_title(&self) -> Option<&str> {
        self.window(self.focus?).map(|w| w.title.as_str())
    }

    pub fn count(&self) -> usize {
        self.windows.len()
    }

    // ---- pedidos dos programas ----

    fn find(&self, id: u32) -> Option<usize> {
        self.windows.iter().position(|w| w.id == id)
    }
    /// Posição de uma janela do processo.
    fn own(&self, process: u32, id: u32) -> Res<usize> {
        self.find(id).filter(|&i| self.windows[i].owner.process == process).ok_or(WindowError::Invalid)
    }
    fn window(&self, id: u32) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// Limita posição e tamanho ao que faz sentido na tela.
    fn sane(&self, r: Rect, frame: bool) -> Rect {
        let least = if frame { SMALLEST } else { (1, 1) };
        let (w, h) = (r.w.clamp(least.0, 2 * self.screen.w), r.h.clamp(least.1, 2 * self.screen.h));
        // Um pedaço da barra de título fica sempre ao alcance do mouse.
        let x = r.x.clamp(80 - w, self.screen.w - 40);
        let top = if frame { TITLE } else { -h + 1 };
        Rect::new(x, r.y.clamp(top, (self.work().h - 1).max(top)), w, h)
    }

    fn room(&self, process: u32, except: u32, r: &Rect) -> Res<usize> {
        let used: usize =
            self.windows.iter().filter(|w| w.owner.process == process && w.id != except).map(|w| w.pixels.len()).sum();
        let need = r.w as usize * r.h as usize;
        let most = MAX_SCREENS * self.screen.w as usize * self.screen.h as usize;
        if used + need > most { Err(WindowError::Limit) } else { Ok(need) }
    }

    pub fn create(&mut self, owner: Owner, o: Options) -> Res<u32> {
        let mine = self.windows.iter().filter(|w| w.owner.process == owner.process).count();
        if self.windows.len() >= MAX_WINDOWS || mine >= MAX_PER_PROCESS {
            return Err(WindowError::Limit);
        }
        let mut area = o.area;
        if o.anywhere {
            // Em cascata, para que uma não esconda a outra.
            let step = (self.last_id % 8) as i32 * 32;
            (area.x, area.y) = (60 + step, 60 + step);
        }
        let area = self.sane(area, o.frame);
        let count = self.room(owner.process, 0, &area)?;
        let pixels = blank(count)?;
        let id = self.last_id.checked_add(1).ok_or(WindowError::Limit)?;
        self.windows.try_reserve(1).map_err(|_| WindowError::NoMemory)?;
        self.last_id = id;
        self.windows.push(Window {
            id,
            owner,
            title: cut(o.title),
            area,
            restored: area,
            frame: o.frame,
            resizable: o.resizable,
            above: o.above,
            passive: o.passive,
            show: Show::Hidden,
            previous: Show::Normal,
            pointer: Pointer::Arrow,
            pixels,
            mouse: (0, false),
        });
        self.queues.entry(owner.thread).or_default();
        self.raise(id);
        self.show(id, o.show, o.activate)?;
        Ok(id)
    }

    pub fn destroy(&mut self, process: u32, id: u32) -> Res<()> {
        let i = self.own(process, id)?;
        self.remove(i);
        Ok(())
    }

    fn remove(&mut self, i: usize) {
        self.dirty_window(i);
        self.dirty_bar();
        let w = self.windows.remove(i);
        if let Some(q) = self.queues.get_mut(&w.owner.thread) {
            // Os recados do próprio programa continuam.
            q.retain(|(id, e)| *id != w.id || matches!(e, Event::Posted { .. }));
        }
        self.forget(w.id, w.owner.process);
    }

    /// A janela saiu da tela: ninguém mais aponta para ela, e o teclado passa adiante.
    fn forget(&mut self, id: u32, process: u32) {
        if matches!(self.grab, Some(Grab::Client(g) | Grab::Move(g, ..) | Grab::Resize(g, ..) | Grab::Button(g, _)) if g == id)
        {
            self.grab = (self.buttons != 0).then_some(Grab::Desk);
        }
        if self.hover.is_some_and(|h| h.0 == id) {
            self.hover = None;
        }
        if self.focus == Some(id) {
            // Passa a outra janela do mesmo programa ou, sem outra, ao console.
            let next = self.windows.iter().rev().find(|w| w.owner.process == process && w.on_screen()).map(|w| w.id);
            self.set_focus(next);
        }
        self.track();
    }

    /// Um processo terminou.
    pub fn end_process(&mut self, process: u32) {
        while let Some(i) = self.windows.iter().position(|w| w.owner.process == process) {
            self.remove(i);
        }
    }

    /// Uma thread terminou: as janelas e os eventos dela somem.
    pub fn end_thread(&mut self, thread: u32) {
        while let Some(i) = self.windows.iter().position(|w| w.owner.thread == thread) {
            self.remove(i);
        }
        self.queues.remove(&thread);
    }

    pub fn change(&mut self, process: u32, id: u32, change: Change) -> Res<()> {
        let i = self.own(process, id)?;
        match change {
            Change::Area(r) => {
                let r = self.sane(r, self.windows[i].frame);
                self.place(i, r)?;
                self.windows[i].restored = r;
                if self.windows[i].show == Show::Maximized {
                    self.windows[i].show = Show::Normal;
                    self.push(id, Event::Show(Show::Normal));
                }
            }
            Change::Title(t) => {
                self.windows[i].title = cut(t);
                self.dirty_bar();
                self.dirty_window(i);
            }
            Change::Show(show, activate) => self.show(id, show, activate)?,
            Change::Activate => {
                if self.windows[i].on_screen() {
                    self.raise(id);
                    self.request_focus(id);
                }
            }
            Change::Style(frame, resizable, above) => {
                self.dirty_window(i);
                let w = &mut self.windows[i];
                (w.frame, w.resizable, w.above) = (frame, resizable, above);
                self.dirty_window(i);
                self.raise(id);
            }
            Change::Pointer(p) => {
                self.windows[i].pointer = p;
                self.track();
            }
            Change::Warp(x, y) => {
                // Só quem tem o teclado move o ponteiro.
                if self.focus == Some(id) {
                    self.go(x, y);
                    self.track();
                }
            }
        }
        Ok(())
    }

    pub fn info(&self, process: u32, id: u32) -> Res<Info> {
        let w = &self.windows[self.own(process, id)?];
        Ok(Info { area: w.area, outer: w.outer(), show: w.show, focused: self.focus == Some(id) })
    }

    pub fn desk(&self, process: u32) -> Desk {
        let focus = self.focus.filter(|&f| self.own(process, f).is_ok()).unwrap_or(0);
        // As teclas apertadas em outro programa não são da conta deste.
        let modifiers = if focus != 0 { self.modifiers } else { 0 };
        let (x, y) = self.at;
        Desk {
            width: self.screen.w,
            height: self.screen.h,
            x,
            y,
            buttons: self.buttons,
            modifiers,
            focus,
            work: self.work().h,
        }
    }

    /// Recebe pontos novos. `row` preenche cada linha: recebe o número dela em `area` e onde
    /// gravar.
    pub fn present(
        &mut self,
        process: u32,
        id: u32,
        area: Rect,
        mut row: impl FnMut(i32, i32, &mut [u32]) -> Res<()>,
    ) -> Res<()> {
        let i = self.own(process, id)?;
        let w = &mut self.windows[i];
        let (width, inside) = (w.area.w, area.meet(&Rect::new(0, 0, w.area.w, w.area.h)));
        let mut result = Ok(());
        for y in inside.y..inside.bottom() {
            let at = y as usize * width as usize + inside.x as usize;
            result = row(inside.x - area.x, y - area.y, &mut w.pixels[at..at + inside.w as usize]);
            if result.is_err() {
                break;
            }
        }
        if w.on_screen() {
            let shown = inside.shift(w.area.x, w.area.y);
            self.dirty(shown);
        }
        result
    }

    // ---- filas ----

    pub fn next(&mut self, thread: u32) -> Option<(u32, Event)> {
        self.queues.get_mut(&thread)?.pop_front()
    }
    pub fn pending(&self, thread: u32) -> bool {
        self.queues.get(&thread).is_some_and(|q| !q.is_empty())
    }
    /// Quem chama já conferiu que a thread é do programa.
    pub fn post(&mut self, thread: u32, window: u32, event: Event) -> Res<()> {
        let q = self.queues.entry(thread).or_default();
        if q.len() >= MAX_EVENTS {
            return Err(WindowError::Limit);
        }
        q.try_reserve(1).map_err(|_| WindowError::NoMemory)?;
        q.push_back((window, event));
        self.wake(thread);
        Ok(())
    }
    fn wake(&mut self, thread: u32) {
        if !self.awake.contains(&thread) {
            self.awake.push(thread);
        }
    }
    /// Threads que receberam algo desde a última chamada.
    pub fn take_awake(&mut self) -> Vec<u32> {
        core::mem::take(&mut self.awake)
    }

    fn push(&mut self, id: u32, event: Event) {
        let Some(thread) = self.window(id).map(|w| w.owner.thread) else { return };
        let Some(q) = self.queues.get_mut(&thread) else { return };
        // O que só mostra o estado mais novo substitui o anterior ainda não lido. Um clique
        // não: ele vale no ponto em que aconteceu.
        let mut moving = false;
        if let Event::Mouse { buttons, .. } = event
            && let Some(w) = self.windows.iter_mut().find(|w| w.id == id)
        {
            let same = w.mouse.0 == buttons;
            moving = same && w.mouse.1;
            w.mouse = (buttons, same);
        }
        match (q.back_mut(), event) {
            (Some((last, Event::Area(old))), Event::Area(new)) if *last == id => {
                *old = new;
                return;
            }
            (
                Some((last, Event::Mouse { x, y, dx, dy, wheel: 0, buttons, modifiers })),
                Event::Mouse { x: nx, y: ny, dx: ndx, dy: ndy, wheel: 0, buttons: nb, modifiers: nm },
            ) if moving && *last == id && *buttons == nb && *modifiers == nm => {
                (*x, *y, *dx, *dy) = (nx, ny, dx.saturating_add(ndx), dy.saturating_add(ndy));
                return;
            }
            _ => {}
        }
        // Um programa que não lê a fila perde os eventos novos, sem gastar memória do kernel.
        if q.len() < MAX_INPUT && q.try_reserve(1).is_ok() {
            q.push_back((id, event));
            self.wake(thread);
        }
    }

    // ---- posição e ordem ----

    fn raise(&mut self, id: u32) {
        let Some(i) = self.find(id) else { return };
        let w = self.windows.remove(i);
        let to = if w.above {
            self.windows.len()
        } else {
            self.windows.iter().position(|o| o.above).unwrap_or(self.windows.len())
        };
        self.windows.insert(to, w);
        if to != i {
            self.dirty_window(to);
        }
    }

    /// Muda o lugar do conteúdo, guardando os pontos que continuam cabendo.
    fn place(&mut self, i: usize, r: Rect) -> Res<()> {
        let old = self.windows[i].area;
        if old == r {
            return Ok(());
        }
        if (old.w, old.h) != (r.w, r.h) {
            let w = &self.windows[i];
            let mut pixels = blank(self.room(w.owner.process, w.id, &r)?)?;
            Canvas::new(&mut pixels, r.w).image(0, 0, &w.pixels, old.w);
            self.windows[i].pixels = pixels;
        }
        self.dirty_window(i);
        self.windows[i].area = r;
        self.dirty_window(i);
        self.push(self.windows[i].id, Event::Area(r));
        self.track();
        Ok(())
    }

    fn show(&mut self, id: u32, show: Show, activate: bool) -> Res<()> {
        let i = self.find(id).ok_or(WindowError::Invalid)?;
        let old = self.windows[i].show;
        if old != show {
            self.dirty_chips();
            self.dirty_window(i);
            if show == Show::Minimized && old != Show::Hidden {
                self.windows[i].previous = old;
            }
            if show == Show::Maximized {
                let framed = self.windows[i].frame;
                if old != Show::Minimized {
                    self.windows[i].restored = self.windows[i].area;
                }
                let s = if framed { self.work() } else { self.screen };
                let full = if framed { Rect::new(BORDER, TITLE, s.w - 2 * BORDER, s.h - TITLE - BORDER) } else { s };
                self.place(i, full)?;
            } else if show == Show::Normal && matches!(old, Show::Maximized | Show::Minimized) {
                let r = self.windows[i].restored;
                self.place(i, r)?;
            }
            self.windows[i].show = show;
            self.dirty_window(i);
            self.dirty_chips();
            self.dirty_bar();
            self.push(id, Event::Show(show));
        }
        if !self.windows[i].on_screen() {
            let process = self.windows[i].owner.process;
            self.forget(id, process);
        } else if activate {
            self.raise(id);
            self.request_focus(id);
        }
        self.track();
        Ok(())
    }

    // ---- teclado ----

    /// Quem usa abriu este processo agora. A espera pela janela dele acaba se a pessoa
    /// continuar o que estava fazendo.
    pub fn expect(&mut self, process: u32) {
        self.expected = Some(process);
    }

    /// Um programa pede o teclado. Só o recebe do console, de outra janela sua ou logo
    /// depois de ser aberto: um que está em segundo plano não pode capturar o que se digita
    /// em outro.
    fn request_focus(&mut self, id: u32) {
        let Some(process) = self.window(id).map(|w| w.owner.process) else { return };
        let allowed = self.focus.and_then(|f| self.window(f)).is_none_or(|w| w.owner.process == process);
        if allowed || self.expected == Some(process) {
            self.expected = None;
            self.set_focus(Some(id));
        }
    }

    fn set_focus(&mut self, id: Option<u32>) {
        if self.focus == id {
            return;
        }
        // Quem perde o teclado não fica com uma tecla presa.
        self.release_keys();
        if let Some(old) = self.focus {
            self.push(old, Event::Focus(false));
        }
        let old = core::mem::replace(&mut self.focus, id);
        if let Some(new) = id {
            self.push(new, Event::Focus(true));
        }
        for i in [old, id].into_iter().flatten().filter_map(|w| self.find(w)).collect::<Vec<_>>() {
            self.dirty_window(i);
        }
        self.dirty_bar();
    }

    /// Solta, para a janela com o teclado, as teclas que ela viu serem apertadas.
    fn release_keys(&mut self) {
        let modifiers = self.modifiers;
        for code in core::mem::take(&mut self.held) {
            if let Some(id) = self.focus {
                self.push(id, Event::Key { code, down: false, repeat: false, ch: None, modifiers });
            }
        }
    }

    pub fn key(&mut self, code: u16, down: bool, ch: Option<char>) -> Key {
        if down {
            self.expected = None;
        }
        let bit = match code & !EXTENDED {
            0x2a | 0x36 if code < EXTENDED => modifiers::SHIFT,
            0x1d => modifiers::CONTROL,
            0x38 => modifiers::ALT,
            0x5b | 0x5c if code >= EXTENDED => modifiers::WIN,
            _ => 0,
        };
        self.modifiers = if down { self.modifiers | bit } else { self.modifiers & !bit };
        if down && self.modifiers & modifiers::ALT != 0 {
            match code {
                TAB => {
                    self.next_window();
                    return Key::Done;
                }
                F4 if self.focus.is_some() => {
                    if let Some(id) = self.focus {
                        self.push(id, Event::Close);
                    }
                    return Key::Done;
                }
                _ => {}
            }
        }
        if self.bar_key(code, down, ch) {
            return Key::Done;
        }
        let Some(id) = self.focus else { return Key::Console };
        let held = self.held.iter().position(|&c| c == code);
        match (down, held) {
            (true, None) => self.held.push(code),
            (false, Some(i)) => _ = self.held.swap_remove(i),
            // Solta uma tecla que esta janela não viu ser apertada.
            (false, None) => return Key::Done,
            _ => {}
        }
        let repeat = down && held.is_some();
        self.push(id, Event::Key { code, down, repeat, ch, modifiers: self.modifiers });
        Key::Done
    }

    /// Alt+Tab: percorre as janelas e o console, da menos recente para a mais recente.
    fn next_window(&mut self) {
        let mut order: Vec<Option<u32>> =
            self.windows.iter().filter(|w| w.show != Show::Hidden && !w.passive).map(|w| Some(w.id)).collect();
        order.sort_by_key(|&id| id);
        order.insert(0, None);
        let now = order.iter().position(|&o| o == self.focus).unwrap_or(0);
        self.activate(order[(now + 1) % order.len()]);
    }

    /// Escolha de quem usa o computador, que vale sobre qualquer programa.
    fn activate(&mut self, id: Option<u32>) {
        if let Some(id) = id {
            if let Some(w) = self.window(id).filter(|w| w.show == Show::Minimized) {
                let _ = self.show(id, w.previous, false);
            }
            self.raise(id);
        }
        self.set_focus(id);
    }

    // ---- mouse ----

    fn go(&mut self, x: i32, y: i32) {
        self.dirty(canvas::pointer_area(self.at.0, self.at.1));
        self.at = (x.clamp(0, self.screen.w - 1), y.clamp(0, self.screen.h - 1));
        self.dirty(canvas::pointer_area(self.at.0, self.at.1));
    }

    /// Janelas minimizadas e o lugar de cada barra.
    fn chips(&self) -> impl Iterator<Item = (usize, Rect)> {
        let right = self.screen.w - CHIP - 8;
        // Com a barra de tarefas, é nela que ficam.
        let none = self.bar.is_some();
        let hidden = self.windows.iter().enumerate().filter(move |w| w.1.show == Show::Minimized && !none);
        // A ordem de criação não muda, para as barras não trocarem de lugar.
        let mut list: Vec<_> = hidden.map(|(i, w)| (w.id, i)).collect();
        list.sort_unstable();
        list.into_iter()
            .enumerate()
            .map(move |(n, (_, i))| (i, Rect::new(right, 8 + n as i32 * (TITLE + 6), CHIP, TITLE)))
    }

    fn hit(&self) -> Option<(u32, Part)> {
        let (x, y) = self.at;
        if let Some(spot) = self.bar_hit() {
            return Some((0, Part::System(spot)));
        }
        if let Some((i, _)) = self.chips().find(|c| c.1.contains(x, y)) {
            return Some((self.windows[i].id, Part::Title));
        }
        self.windows.iter().rev().filter(|w| w.on_screen()).find_map(|w| {
            if w.area.contains(x, y) {
                return Some((w.id, Part::Client));
            }
            let o = w.outer();
            let grip = if w.resizable && w.frame && w.show == Show::Normal { GRIP } else { 0 };
            let reach = Rect::new(o.x - grip, o.y - grip, o.w + 2 * grip, o.h + 2 * grip);
            if !reach.contains(x, y) {
                return None;
            }
            // Perto do canto, as duas bordas.
            let near = |d: i32| d < 2 * GRIP;
            let side = x < w.area.x || x >= w.area.right() || y >= w.area.bottom();
            let on_edge = side || y < o.y + 3;
            if grip > 0 && on_edge {
                return Some((
                    w.id,
                    Part::Edge([near(x - o.x), near(y - o.y), near(o.right() - 1 - x), near(o.bottom() - 1 - y)]),
                ));
            }
            let part = (0..w.parts().len()).find(|&i| w.button(&o, i).contains(x, y)).map(|i| w.parts()[i]);
            Some((w.id, part.unwrap_or(Part::Title)))
        })
    }

    /// Atualiza a forma do ponteiro e o botão sob ele.
    fn track(&mut self) {
        let hit = match self.grab {
            Some(Grab::Client(id)) => Some((id, Part::Client)),
            Some(Grab::Move(id, ..)) => Some((id, Part::Title)),
            Some(Grab::Resize(id, edges, ..)) => Some((id, Part::Edge(edges))),
            Some(Grab::Desk) => None,
            Some(Grab::Volume) => Some((0, Part::System(Spot::Volume))),
            Some(Grab::Button(..)) | None => self.hit(),
        };
        if hit != self.hover {
            let old = core::mem::replace(&mut self.hover, hit);
            if let Some((id, Part::Client)) = old
                && hit.map(|h| (h.0, h.1 == Part::Client)) != Some((id, true))
            {
                self.push(id, Event::Leave);
            }
            for (id, part) in [old, hit].into_iter().flatten() {
                if let Part::System(spot) = part {
                    self.dirty_spot(spot);
                } else if !matches!(part, Part::Client)
                    && let Some(i) = self.find(id)
                {
                    self.dirty_title(i);
                }
            }
        }
        let shape = match hit {
            Some((id, Part::Client)) => self.window(id).map_or(Pointer::Arrow, |w| w.pointer),
            Some((_, Part::Edge(e))) => match e {
                [true, true, ..] | [_, _, true, true] => Pointer::Falling,
                [true, _, _, true] | [_, true, true, _] => Pointer::Rising,
                [_, true, ..] | [.., true] => Pointer::Vertical,
                _ => Pointer::Horizontal,
            },
            _ => Pointer::Arrow,
        };
        if shape != self.shape {
            self.shape = shape;
            self.dirty(canvas::pointer_area(self.at.0, self.at.1));
        }
    }

    pub fn mouse(&mut self, dx: i32, dy: i32, wheel: i32, now: u8) {
        if dx != 0 || dy != 0 {
            self.go(self.at.0.saturating_add(dx), self.at.1.saturating_add(dy));
        }
        let before = core::mem::replace(&mut self.buttons, now);
        self.drag();
        self.track();
        let pressed = now & !before;
        if pressed != 0 && self.grab.is_none() {
            self.press(pressed);
        }
        if !self.wheel_menu(wheel) && !self.wheel_sound(wheel) {
            self.tell_client(dx, dy, wheel);
        }
        if now == 0
            && let Some(grab) = self.grab.take()
        {
            self.track();
            if let Grab::Button(id, part) = grab
                && self.hover == Some((id, part))
            {
                self.click(id, part);
            }
        }
    }

    fn tell_client(&mut self, dx: i32, dy: i32, wheel: i32) {
        let Some((id, Part::Client)) = self.hover else { return };
        let Some(a) = self.window(id).map(|w| w.area) else { return };
        let (x, y) = (self.at.0 - a.x, self.at.1 - a.y);
        self.push(id, Event::Mouse { x, y, dx, dy, wheel, buttons: self.buttons, modifiers: self.modifiers });
    }

    fn press(&mut self, pressed: u8) {
        let system = match self.hover {
            Some((_, Part::System(spot))) => Some(spot),
            _ => None,
        };
        self.expected = None;
        self.bar_press(system, pressed & buttons::LEFT != 0);
        if system.is_some() {
            let slide = system == Some(Spot::Volume) && pressed & buttons::LEFT != 0;
            self.grab = Some(if slide { Grab::Volume } else { Grab::Desk });
            return;
        }
        let Some((id, part)) = self.hover else {
            self.grab = Some(Grab::Desk);
            self.set_focus(None);
            return;
        };
        let minimized = self.window(id).is_some_and(|w| w.show == Show::Minimized);
        if self.window(id).is_some_and(|w| w.passive) {
            self.raise(id);
        } else {
            self.activate(Some(id));
        }
        if minimized {
            self.grab = Some(Grab::Desk);
            return;
        }
        let Some(w) = self.window(id) else { return };
        let (area, normal) = (w.area, w.show == Show::Normal);
        self.grab = Some(match part {
            Part::Client => Grab::Client(id),
            _ if pressed & buttons::LEFT == 0 => Grab::Desk,
            Part::Title if normal => Grab::Move(id, self.at.0 - area.x, self.at.1 - area.y),
            Part::Title => Grab::Desk,
            Part::Edge(edges) => Grab::Resize(id, edges, area, self.at),
            part => Grab::Button(id, part),
        });
    }

    fn drag(&mut self) {
        let (x, y) = self.at;
        let (id, area) = match self.grab {
            Some(Grab::Volume) => return self.slide(),
            Some(Grab::Move(id, dx, dy)) => {
                let Some(w) = self.window(id) else { return };
                (id, Rect { x: x - dx, y: y - dy, ..w.area })
            }
            Some(Grab::Resize(id, [left, top, right, bottom], start, from)) => {
                let (dx, dy) = (x - from.0, y - from.1);
                let mut r = start;
                if left {
                    // A borda oposta fica parada.
                    r.w = (start.w - dx).max(SMALLEST.0);
                    r.x = start.right() - r.w;
                } else if right {
                    r.w += dx;
                }
                if top {
                    r.h = (start.h - dy).max(SMALLEST.1);
                    r.y = start.bottom() - r.h;
                } else if bottom {
                    r.h += dy;
                }
                (id, r)
            }
            _ => return,
        };
        let area = self.sane(area, true);
        if let Some(i) = self.find(id)
            && self.place(i, area).is_ok()
        {
            self.windows[i].restored = area;
        }
    }

    fn click(&mut self, id: u32, part: Part) {
        let Some(w) = self.window(id) else { return };
        let maximized = w.show == Show::Maximized;
        let _ = match part {
            Part::Close => {
                self.push(id, Event::Close);
                Ok(())
            }
            Part::Minimize => self.show(id, Show::Minimized, false),
            Part::Maximize => self.show(id, if maximized { Show::Normal } else { Show::Maximized }, false),
            _ => Ok(()),
        };
    }

    // ---- desenho ----

    fn dirty(&mut self, r: Rect) {
        const MOST: usize = 16;
        let mut r = r.meet(&self.screen);
        if r.is_empty() {
            return;
        }
        // Junta as que se tocam, para não desenhar duas vezes o mesmo lugar.
        while let Some(i) = self.damage.iter().position(|d| !d.meet(&r).is_empty()) {
            r = r.join(&self.damage.swap_remove(i));
        }
        if self.damage.len() >= MOST {
            r = self.damage.drain(..).fold(r, |a, b| a.join(&b));
        }
        self.damage.push(r);
    }
    fn dirty_window(&mut self, i: usize) {
        if self.windows[i].on_screen() {
            self.dirty(self.windows[i].outer());
        } else if self.windows[i].show == Show::Minimized {
            self.dirty_chips();
        }
    }
    fn dirty_title(&mut self, i: usize) {
        if self.windows[i].on_screen() {
            let o = self.windows[i].outer();
            self.dirty(Rect { h: TITLE, ..o });
        } else {
            self.dirty_window(i);
        }
    }
    fn dirty_chips(&mut self) {
        let all = self.chips().fold(Rect::default(), |a, c| a.join(&c.1));
        self.dirty(all);
    }

    /// Outra coisa mudou ali: o texto do console, ou a tela inteira.
    pub fn background_changed(&mut self, r: Rect) {
        self.dirty(r);
    }

    pub fn is_dirty(&self) -> bool {
        !self.damage.is_empty()
    }

    /// Refaz o que mudou em `out`, que tem o tamanho da tela, e devolve as áreas refeitas.
    /// `background` desenha o console.
    pub fn compose(&mut self, out: &mut [u32], mut background: impl FnMut(&mut Canvas)) -> Vec<Rect> {
        let damage = core::mem::take(&mut self.damage);
        let mut screen = Canvas::new(out, self.screen.w);
        for area in &damage {
            let mut c = screen.within(area);
            // O que está atrás de uma janela que cobre toda a área não aparece.
            let covers = |w: &Window| w.on_screen() && w.area.meet(area) == *area;
            let first = self.windows.iter().rposition(covers);
            if first.is_none() {
                background(&mut c);
            }
            for w in self.windows[first.unwrap_or(0)..].iter().filter(|w| w.on_screen()) {
                self.paint(&mut c, w);
            }
            for (i, r) in self.chips() {
                let w = &self.windows[i];
                self.paint_title(&mut c, w, &r, 0);
            }
            self.paint_bar(&mut c);
            c.pointer(self.shape, self.at.0, self.at.1);
        }
        damage
    }

    fn paint(&self, c: &mut Canvas, w: &Window) {
        let o = w.outer();
        if c.clip().meet(&o).is_empty() {
            return;
        }
        if o != w.area {
            for edge in [
                Rect { w: BORDER, ..o },
                Rect { x: o.right() - BORDER, w: BORDER, ..o },
                Rect { y: o.bottom() - BORDER, h: BORDER, ..o },
            ] {
                c.fill(&edge, EDGE);
            }
            self.paint_title(c, w, &Rect { h: TITLE, ..o }, w.parts().len());
        }
        c.image(w.area.x, w.area.y, &w.pixels, w.area.w);
    }

    fn paint_title(&self, c: &mut Canvas, w: &Window, bar: &Rect, buttons: usize) {
        let active = self.focus == Some(w.id);
        // Uma janela que ganhou moldura depois pode ser mais estreita que os botões.
        let c = &mut c.within(bar);
        c.fill(bar, if active { ACTIVE } else { INACTIVE });
        c.fill(&Rect { h: 1, ..*bar }, EDGE);
        c.fill(&Rect { y: bar.bottom() - 1, h: 1, ..*bar }, EDGE);
        let color = if active { BRIGHT } else { DIM };
        let text = Rect { x: bar.x + 10, w: bar.w - 18 - BUTTON * buttons as i32, ..*bar };
        c.within(&text).text(text.x, bar.y + (TITLE - LETTER.1) / 2, &w.title, color);
        for i in 0..buttons {
            let (part, r) = (w.parts()[i], w.button(bar, i));
            if self.hover == Some((w.id, part)) {
                c.fill(&r, if part == Part::Close { CLOSE } else { HOT });
            }
            let (x, y) = (r.x + BUTTON / 2 - 5, r.y + TITLE / 2 - 5);
            match part {
                Part::Close => {
                    for d in 0..10 {
                        for x in [x + d, x + d + 1] {
                            c.point(x, y + d, color);
                            c.point(x, y + 9 - d, color);
                        }
                    }
                }
                Part::Maximize => {
                    let r = Rect::new(x, y, 10, 10);
                    c.fill(&Rect { h: 2, ..r }, color);
                    c.fill(&Rect { y: y + 9, h: 1, ..r }, color);
                    c.fill(&Rect { w: 1, ..r }, color);
                    c.fill(&Rect { x: x + 9, w: 1, ..r }, color);
                }
                _ => c.fill(&Rect::new(x, y + 5, 10, 1), color),
            }
        }
    }
}

fn blank(count: usize) -> Res<Vec<u32>> {
    let mut v = Vec::new();
    v.try_reserve_exact(count).map_err(|_| WindowError::NoMemory)?;
    v.resize(count, 0);
    Ok(v)
}

/// Título sem caracteres de controle e de tamanho razoável.
fn cut(title: String) -> String {
    title.chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect()
}
