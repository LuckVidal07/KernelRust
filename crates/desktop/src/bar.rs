//! A barra de tarefas, o menu de programas e os avisos do sistema.
//!
//! São parte do sistema, e não de um programa: nenhum programa os vê, clica neles ou os
//! cobre, a não ser com uma janela sem moldura do tamanho da tela, como a de um jogo.

use crate::canvas::LETTER;
use crate::{ACTIVE, BRIGHT, Canvas, DIM, Desktop, EDGE, EXTENDED, HOT, INACTIVE, Part, Rect};
use abi::window::Show;
use alloc::string::String;
use alloc::vec::Vec;

pub const BAR: i32 = 36;
const ACCENT: u32 = 0xf2_8c_38;
const PANEL: u32 = 0x16_1b_25;
const DARK: u32 = 0x10_14_1c;

const START: i32 = 88;
const TASK: i32 = 180;
const CLOCK: i32 = 156;
const GAP: i32 = 4;

const MENU: i32 = 340;
const ROW: i32 = 26;
const FIELD: i32 = 34;
const MAX_TYPED: usize = 200;

const NOTICE: i32 = 470;
const LINE: i32 = 20;
const CHOICE: (i32, i32) = (150, 30);

// Teclas do conjunto 1.
const ESCAPE: u16 = 0x01;
const BACKSPACE: u16 = 0x0e;
const ENTER: u16 = 0x1c;
const UP: u16 = EXTENDED | 0x48;
const DOWN: u16 = EXTENDED | 0x50;
const LEFT_WIN: u16 = EXTENDED | 0x5b;
const RIGHT_WIN: u16 = EXTENDED | 0x5c;
const KEY_D: u16 = 0x20;
const KEY_E: u16 = 0x12;

/// Um lugar da barra, do menu ou do aviso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Nothing,
    Start,
    Console,
    Window(u32),
    /// Posição entre os itens à vista no menu.
    Item(usize),
    /// Primeira ou segunda resposta do aviso.
    Answer(bool),
}

pub struct Entry {
    pub title: String,
    /// Só separa grupos.
    pub heading: bool,
}

/// O que quem usa pediu, para o kernel fazer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// O menu vai abrir: `open_menu` recebe o que mostrar.
    Menu,
    /// Um item, pela posição na lista de `open_menu`.
    Choose(usize),
    /// Uma linha digitada que não é nenhum item.
    Run(String),
    /// Win+E.
    Files,
    Answer(bool),
}

struct Menu {
    entries: Vec<Entry>,
    typed: String,
    /// Posições em `entries` que combinam com o texto digitado.
    shown: Vec<usize>,
    selected: usize,
    top: usize,
}

struct Notice {
    lines: Vec<String>,
    /// Resposta que aceita, se é uma pergunta, e a que recusa ou só fecha.
    yes: Option<String>,
    no: String,
    /// Já aceita cliques. Um aviso recém-aberto não pode receber o clique que era para o
    /// que estava embaixo.
    ready: bool,
}

#[derive(Default)]
pub struct Bar {
    clock: String,
    menu: Option<Menu>,
    notice: Option<Notice>,
    /// A tecla Win desceu, e nenhuma outra depois dela.
    alone: bool,
    pub(crate) requests: Vec<Request>,
}

/// Letra em que um texto é comparado: sem acento e minúscula.
fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    }
}

fn matches(title: &str, typed: &str) -> bool {
    let (title, typed): (String, String) = (title.chars().map(plain).collect(), typed.chars().map(plain).collect());
    title.contains(typed.trim())
}

impl Menu {
    fn filter(&mut self) {
        let all = self.typed.trim().is_empty();
        let keep = |e: &Entry| all || !e.heading && matches(&e.title, &self.typed);
        self.shown = (0..self.entries.len()).filter(|&i| keep(&self.entries[i])).collect();
        self.top = 0;
        self.selected = 0;
        self.step(0);
    }
    fn heading(&self, at: usize) -> bool {
        self.shown.get(at).is_some_and(|&i| self.entries[i].heading)
    }
    /// Anda na lista, pulando os títulos de grupo.
    fn step(&mut self, by: isize) {
        let mut at = self.selected;
        loop {
            at = match at.checked_add_signed(by) {
                Some(n) if n < self.shown.len() => n,
                _ => return,
            };
            if !self.heading(at) {
                self.selected = at;
                return;
            }
            if by == 0 {
                return self.step(1);
            }
        }
    }
    /// O que a linha escolhida pede.
    fn request(&self) -> Option<Request> {
        match self.shown.get(self.selected) {
            Some(&i) if !self.entries[i].heading => Some(Request::Choose(i)),
            None if !self.typed.trim().is_empty() => Some(Request::Run(self.typed.trim().into())),
            _ => None,
        }
    }
}

impl Desktop {
    /// Põe a barra na tela. Sem ela, o console ocupa tudo quando não há janelas.
    pub fn start_bar(&mut self) {
        self.bar = Some(Bar::default());
        self.dirty(self.screen);
    }

    pub fn stop_bar(&mut self) {
        self.bar = None;
        self.dirty(self.screen);
        self.track();
    }

    /// O que sobra da tela para as janelas.
    pub fn work(&self) -> Rect {
        let bar = if self.bar.is_some() { BAR } else { 0 };
        Rect { h: self.screen.h - bar, ..self.screen }
    }

    fn strip(&self) -> Rect {
        Rect { y: self.screen.h - BAR, h: BAR, ..self.screen }
    }

    /// A janela em uso ocupa a tela inteira, e a barra fica atrás dela?
    fn bar_behind(&self) -> bool {
        self.focus
            .and_then(|f| self.window(f))
            .is_some_and(|w| w.on_screen() && w.area.meet(&self.screen) == self.screen)
    }

    pub(crate) fn dirty_bar(&mut self) {
        if self.bar.is_some() {
            self.dirty(self.strip());
        }
    }

    pub fn set_clock(&mut self, text: String) {
        if let Some(bar) = self.bar.as_mut().filter(|b| b.clock != text) {
            bar.clock = text;
            let s = self.strip();
            self.dirty(Rect { x: s.right() - CLOCK, w: CLOCK, ..s });
        }
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        self.bar.as_mut().map(|b| core::mem::take(&mut b.requests)).unwrap_or_default()
    }

    fn ask(&mut self, request: Request) {
        const MOST: usize = 8;
        if let Some(bar) = self.bar.as_mut().filter(|b| b.requests.len() < MOST) {
            bar.requests.push(request);
        }
    }

    // ---- menu ----

    pub fn open_menu(&mut self, entries: Vec<Entry>) {
        let Some(bar) = &mut self.bar else { return };
        let mut menu = Menu { entries, typed: String::new(), shown: Vec::new(), selected: 0, top: 0 };
        menu.filter();
        bar.menu = Some(menu);
        // O programa em uso não fica com teclas presas enquanto o menu tem o teclado.
        self.release_keys();
        self.dirty_menu();
        self.dirty_bar();
        self.track();
    }

    fn menu(&self) -> Option<&Menu> {
        self.bar.as_ref()?.menu.as_ref()
    }

    pub fn menu_open(&self) -> bool {
        self.menu().is_some()
    }

    fn close_menu(&mut self) {
        self.dirty_menu();
        if self.bar.as_mut().and_then(|b| b.menu.take()).is_some() {
            self.dirty_bar();
            self.track();
        }
    }

    fn toggle_menu(&mut self) {
        if self.menu_open() { self.close_menu() } else { self.ask(Request::Menu) }
    }

    /// Linhas que cabem no menu.
    fn rows(&self) -> usize {
        ((self.work().h - 16 - FIELD - 8) / ROW).max(1) as usize
    }

    /// O menu tem sempre a altura da lista inteira, para não pular a cada letra.
    fn menu_area(&self) -> Option<Rect> {
        let n = self.menu()?.entries.len().clamp(1, self.rows()) as i32;
        let h = FIELD + 8 + n * ROW;
        Some(Rect::new(GAP, self.work().h - h - GAP, MENU, h))
    }

    fn dirty_menu(&mut self) {
        if let Some(r) = self.menu_area() {
            self.dirty(r);
        }
    }

    fn row(&self, area: &Rect, i: usize) -> Rect {
        Rect::new(area.x + 4, area.y + 4 + i as i32 * ROW, area.w - 8, ROW)
    }

    /// Muda o menu aberto e mantém à vista a linha escolhida.
    fn with_menu(&mut self, f: impl FnOnce(&mut Menu)) {
        let rows = self.rows();
        if let Some(m) = self.bar.as_mut().and_then(|b| b.menu.as_mut()) {
            f(m);
            m.top = m.top.clamp((m.selected + 1).saturating_sub(rows), m.selected);
            if m.top == 1 && m.heading(0) {
                m.top = 0;
            }
        }
        self.dirty_menu();
    }

    fn accept(&mut self) {
        if let Some(r) = self.menu().and_then(Menu::request) {
            self.ask(r);
            self.close_menu();
        }
    }

    pub(crate) fn wheel_menu(&mut self, wheel: i32) -> bool {
        let over = self.menu_area().is_some_and(|r| r.contains(self.at.0, self.at.1));
        if over && wheel != 0 {
            let rows = self.rows();
            if let Some(m) = self.bar.as_mut().and_then(|b| b.menu.as_mut()) {
                let last = m.shown.len().saturating_sub(rows);
                m.top = m.top.saturating_add_signed(-3 * wheel.signum() as isize).min(last);
            }
            self.dirty_menu();
            self.track();
        }
        over
    }

    /// Teclas do sistema. `true` se não são de mais ninguém.
    pub(crate) fn bar_key(&mut self, code: u16, down: bool, ch: Option<char>) -> bool {
        let win = matches!(code, LEFT_WIN | RIGHT_WIN);
        let held = self.modifiers & abi::window::modifiers::WIN != 0;
        let Some(bar) = &mut self.bar else { return false };
        if win {
            if !down && core::mem::take(&mut bar.alone) {
                self.toggle_menu();
            } else if down {
                bar.alone = true;
            }
            return true;
        }
        if down {
            bar.alone = false;
        }
        if held && matches!(code, KEY_D | KEY_E) {
            match code {
                _ if !down => {}
                KEY_D => self.show_console(),
                _ => self.ask(Request::Files),
            }
            return true;
        }
        if bar.menu.is_none() {
            return false;
        }
        if down {
            match code {
                ESCAPE => self.close_menu(),
                ENTER => self.accept(),
                _ if code == EXTENDED | ENTER => self.accept(),
                UP => self.with_menu(|m| m.step(-1)),
                DOWN => self.with_menu(|m| m.step(1)),
                BACKSPACE => self.with_menu(|m| {
                    m.typed.pop();
                    m.filter();
                }),
                _ => {
                    if let Some(c) = ch.filter(|c| !c.is_control()) {
                        self.with_menu(|m| {
                            if m.typed.len() < MAX_TYPED {
                                m.typed.push(c);
                                m.filter();
                            }
                        });
                    }
                }
            }
        }
        true
    }

    // ---- avisos ----

    /// Mostra um aviso ou, com `yes`, uma pergunta. Ainda não aceita cliques.
    pub fn open_notice(&mut self, text: &str, yes: Option<String>, no: String) {
        let Some(bar) = &mut self.bar else { return };
        let most = ((NOTICE - 32) / LETTER.0) as usize;
        bar.notice = Some(Notice { lines: wrap(text, most), yes, no, ready: false });
        self.dirty_notice();
        self.track();
    }

    pub fn notice_open(&self) -> bool {
        self.notice().is_some()
    }

    /// O aviso passa a aceitar cliques.
    pub fn ready_notice(&mut self) {
        if let Some(n) = self.bar.as_mut().and_then(|b| b.notice.as_mut()).filter(|n| !n.ready) {
            n.ready = true;
            self.dirty_notice();
            self.track();
        }
    }

    pub fn close_notice(&mut self) {
        self.dirty_notice();
        if self.bar.as_mut().and_then(|b| b.notice.take()).is_some() {
            self.track();
        }
    }

    fn notice(&self) -> Option<&Notice> {
        self.bar.as_ref()?.notice.as_ref()
    }

    pub(crate) fn notice_area(&self) -> Option<Rect> {
        let h = 16 + self.notice()?.lines.len() as i32 * LINE + 12 + CHOICE.1 + 12;
        let work = self.work();
        Some(Rect::new(work.w - NOTICE - 8, work.h - h - 8, NOTICE, h))
    }

    fn dirty_notice(&mut self) {
        if let Some(r) = self.notice_area() {
            self.dirty(r);
        }
    }

    /// Botões do aviso, da direita para a esquerda.
    pub(crate) fn choices(&self, area: &Rect) -> impl Iterator<Item = (bool, Rect)> {
        let y = area.bottom() - 12 - CHOICE.1;
        let at = move |i: i32| Rect::new(area.right() - 12 - CHOICE.0 - i * (CHOICE.0 + 10), y, CHOICE.0, CHOICE.1);
        let question = self.notice().is_some_and(|n| n.yes.is_some());
        [Some((false, at(0))), question.then(|| (true, at(1)))].into_iter().flatten()
    }

    fn answer(&mut self, yes: bool) {
        self.close_notice();
        self.ask(Request::Answer(yes));
    }

    // ---- barra ----

    /// Mostra o console, que fica atrás de todas as janelas.
    pub fn show_console(&mut self) {
        let list: Vec<u32> = self.windows.iter().filter(|w| w.on_screen() && !w.passive).map(|w| w.id).collect();
        for id in list {
            let _ = self.show(id, Show::Minimized, false);
        }
        self.set_focus(None);
    }

    /// Botões da barra e onde ficam.
    pub(crate) fn slots(&self) -> Vec<(Spot, Rect)> {
        let s = self.strip();
        let mut ids: Vec<u32> =
            self.windows.iter().filter(|w| w.show != Show::Hidden && !w.passive).map(|w| w.id).collect();
        // A ordem de criação não muda, para os botões não trocarem de lugar.
        ids.sort_unstable();
        let first = s.x + GAP + START + GAP;
        let room = s.right() - CLOCK - first;
        let each = (room / (ids.len() as i32 + 1)).min(TASK + GAP);
        let tasks = core::iter::once(Spot::Console).chain(ids.into_iter().map(Spot::Window)).enumerate();
        let place = |x: i32, w: i32| Rect::new(x, s.y + 4, w, BAR - 8);
        core::iter::once((Spot::Start, place(s.x + GAP, START)))
            .chain(tasks.map(|(i, spot)| (spot, place(first + i as i32 * each, each - GAP))))
            .collect()
    }

    /// O que há do sistema sob o ponteiro.
    pub(crate) fn bar_hit(&self) -> Option<Spot> {
        let (x, y) = self.at;
        self.bar.as_ref()?;
        if let Some(area) = self.notice_area().filter(|a| a.contains(x, y)) {
            let ready = self.notice().is_some_and(|n| n.ready);
            let spot = self.choices(&area).find(|c| ready && c.1.contains(x, y)).map(|c| Spot::Answer(c.0));
            return Some(spot.unwrap_or(Spot::Nothing));
        }
        if let (Some(area), Some(m)) = (self.menu_area(), self.menu())
            && area.contains(x, y)
        {
            let row = (0..self.rows()).find(|&i| self.row(&area, i).contains(x, y));
            let at = row.map(|r| r + m.top).filter(|&at| at < m.shown.len() && !m.heading(at));
            return Some(at.map_or(Spot::Nothing, Spot::Item));
        }
        if self.bar_behind() || !self.strip().contains(x, y) {
            return None;
        }
        let spot = self.slots().into_iter().find(|s| s.1.contains(x, y)).map(|s| s.0);
        Some(spot.unwrap_or(Spot::Nothing))
    }

    /// Um botão do mouse desceu. `spot` é o que há do sistema ali.
    pub(crate) fn bar_press(&mut self, spot: Option<Spot>, left: bool) {
        let inside = matches!(spot, Some(Spot::Item(_) | Spot::Start))
            || self.menu_area().is_some_and(|r| r.contains(self.at.0, self.at.1));
        if !inside {
            self.close_menu();
        }
        let Some(spot) = spot.filter(|_| left) else { return };
        match spot {
            Spot::Nothing => {}
            Spot::Start => self.toggle_menu(),
            Spot::Console => self.show_console(),
            Spot::Window(id) if self.focus == Some(id) => _ = self.show(id, Show::Minimized, false),
            Spot::Window(id) => self.activate(Some(id)),
            Spot::Item(at) => {
                self.with_menu(|m| m.selected = at);
                self.accept();
            }
            Spot::Answer(yes) => self.answer(yes),
        }
    }

    /// O destaque sob o ponteiro mudou.
    pub(crate) fn dirty_spot(&mut self, spot: Spot) {
        match spot {
            Spot::Nothing => {}
            Spot::Item(_) => self.dirty_menu(),
            Spot::Answer(_) => self.dirty_notice(),
            _ => self.dirty_bar(),
        }
    }

    // ---- desenho ----

    fn hot(&self, spot: Spot) -> bool {
        self.hover == Some((0, Part::System(spot)))
    }

    pub(crate) fn paint_bar(&self, c: &mut Canvas) {
        let Some(bar) = &self.bar else { return };
        let s = self.strip();
        if !self.bar_behind() && !c.clip().meet(&s).is_empty() {
            c.fill(&s, DARK);
            c.fill(&Rect { h: 1, ..s }, EDGE);
            for (spot, r) in self.slots() {
                self.paint_slot(c, spot, &r);
            }
            let x = s.right() - bar.clock.chars().count() as i32 * LETTER.0 - 12;
            c.text(x, s.y + (BAR - LETTER.1) / 2, &bar.clock, BRIGHT);
        }
        self.paint_menu(c);
        self.paint_notice(c);
    }

    fn paint_slot(&self, c: &mut Canvas, spot: Spot, r: &Rect) {
        let (title, on, color) = match spot {
            Spot::Start => ("Fusao", self.menu_open(), ACCENT),
            Spot::Console => ("Console", self.focus.is_none(), BRIGHT),
            Spot::Window(id) => match self.window(id) {
                Some(w) => (w.title.as_str(), self.focus == Some(id), if w.on_screen() { BRIGHT } else { DIM }),
                None => return,
            },
            _ => return,
        };
        c.fill(
            r,
            if self.hot(spot) {
                HOT
            } else if on {
                ACTIVE
            } else {
                INACTIVE
            },
        );
        if on {
            c.fill(&Rect { y: r.bottom() - 2, h: 2, ..*r }, ACCENT);
        }
        let text = Rect { x: r.x + 10, w: r.w - 16, ..*r };
        let title = if title.is_empty() { "(sem título)" } else { title };
        // O botão do menu tem o texto no meio.
        let x = if spot == Spot::Start { r.x + (r.w - 5 * LETTER.0) / 2 } else { text.x };
        c.within(&text).text(x, r.y + (r.h - LETTER.1) / 2, title, color);
    }

    fn paint_panel(&self, c: &mut Canvas, r: &Rect) {
        c.fill(r, EDGE);
        c.fill(&Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2), PANEL);
    }

    fn paint_menu(&self, c: &mut Canvas) {
        let (Some(area), Some(m)) = (self.menu_area(), self.menu()) else { return };
        if c.clip().meet(&area).is_empty() {
            return;
        }
        self.paint_panel(c, &area);
        for i in 0..self.rows() {
            let Some(&entry) = m.shown.get(m.top + i) else { break };
            let (e, r) = (&m.entries[entry], self.row(&area, i));
            if m.selected == m.top + i || self.hot(Spot::Item(m.top + i)) {
                c.fill(&r, if m.selected == m.top + i { ACTIVE } else { HOT });
            }
            let (x, color) = if e.heading { (r.x + 8, DIM) } else { (r.x + 20, BRIGHT) };
            let text = Rect { w: r.w - 10, ..r };
            c.within(&text).text(x, r.y + (ROW - LETTER.1) / 2, &e.title, color);
        }
        let field = Rect::new(area.x + 4, area.bottom() - FIELD, area.w - 8, FIELD - 4);
        if m.shown.is_empty() {
            let r = self.row(&area, 0);
            c.fill(&r, ACTIVE);
            c.within(&r).text(r.x + 8, r.y + (ROW - LETTER.1) / 2, "Enter executa o que foi digitado", BRIGHT);
        }
        c.fill(&field, DARK);
        let y = field.y + (field.h - LETTER.1) / 2;
        let c = &mut c.within(&Rect { x: field.x + 8, w: field.w - 16, ..field });
        if m.typed.is_empty() {
            c.text(field.x + 8, y, "Digite para procurar", DIM);
        } else {
            // O fim do texto fica sempre à vista.
            let wide = m.typed.chars().count() as i32 * LETTER.0 + 2;
            let x = field.x + 8 - (wide - (field.w - 16)).max(0);
            c.text(x, y, &m.typed, BRIGHT);
            c.fill(&Rect::new(x + wide - 2, y, 1, LETTER.1), BRIGHT);
        }
    }

    fn paint_notice(&self, c: &mut Canvas) {
        let (Some(area), Some(n)) = (self.notice_area(), self.notice()) else { return };
        if c.clip().meet(&area).is_empty() {
            return;
        }
        self.paint_panel(c, &area);
        c.fill(&Rect { h: 3, ..area }, ACCENT);
        for (i, line) in n.lines.iter().enumerate() {
            c.text(area.x + 16, area.y + 16 + i as i32 * LINE, line, BRIGHT);
        }
        for (yes, r) in self.choices(&area) {
            let title = if yes { n.yes.as_deref().unwrap_or_default() } else { &n.no };
            c.fill(&r, if self.hot(Spot::Answer(yes)) { HOT } else { ACTIVE });
            let x = r.x + (r.w - title.chars().count() as i32 * LETTER.0) / 2;
            c.within(&r).text(x, r.y + (r.h - LETTER.1) / 2, title, if n.ready { BRIGHT } else { DIM });
        }
    }
}

/// Quebra um texto em linhas de até `most` letras.
pub(crate) fn wrap(text: &str, most: usize) -> Vec<String> {
    const LINES: usize = 8;
    let mut out: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            // Um caminho comprido não tem espaços onde quebrar.
            let letters: Vec<char> = word.chars().filter(|c| !c.is_control()).collect();
            let used = line.chars().count();
            if used > 0 && used + 1 + letters.len() > most {
                out.push(core::mem::take(&mut line));
            }
            for piece in letters.chunks(most) {
                if line.chars().count() + piece.len() + 1 > most && !line.is_empty() {
                    out.push(core::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.extend(piece);
            }
        }
        out.push(line);
    }
    out.truncate(LINES);
    out
}
