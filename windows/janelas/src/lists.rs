//! Listas (ListBox) e caixas de escolha (ComboBox).
//!
//! A lista de uma caixa de escolha é uma janela à parte, da classe ComboLBox, que se abre por
//! cima das outras sem receber o teclado. Os itens ficam sempre nela.

use crate::controls::{Control, background, color, common, notify, painting, repaint, style};
use crate::menu::{Drawn, Measured};
use crate::types::*;
use crate::*;

#[derive(Clone, Default)]
struct Entry {
    text: Vec<u16>,
    data: usize,
    chosen: bool,
    /// Zero: a altura comum.
    height: i32,
}

pub struct List {
    items: Vec<Entry>,
    /// Item com o foco e o outro lado de uma escolha com Shift.
    caret: usize,
    anchor: usize,
    top: usize,
    height: i32,
    /// Largura de uma coluna, com LBS_MULTICOLUMN.
    column: i32,
    /// Largura do que se pode rolar para o lado, e quanto já rolou.
    extent: i32,
    left: i32,
    tabs: Vec<i32>,
    /// A caixa de escolha dona desta lista.
    combo: Hwnd,
    /// As barras de rolagem que o programa pediu: elas somem quando tudo cabe.
    bars: [bool; 2],
    /// O que se digitou há pouco, para achar um item.
    typed: (Vec<u16>, u32),
    dragging: bool,
}

mod lbs {
    pub const NOTIFY: u32 = 1;
    pub const SORT: u32 = 2;
    pub const NO_REDRAW: u32 = 4;
    pub const MULTIPLE: u32 = 8;
    pub const FIXED: u32 = 0x10;
    pub const VARIABLE: u32 = 0x20;
    pub const HAS_STRINGS: u32 = 0x40;
    pub const TABS: u32 = 0x80;
    pub const ANY_HEIGHT: u32 = 0x100;
    pub const COLUMNS: u32 = 0x200;
    pub const WANT_KEYS: u32 = 0x400;
    pub const EXTENDED: u32 = 0x800;
    pub const KEEP_BAR: u32 = 0x1000;
    pub const NO_CHOICE: u32 = 0x4000;
}
mod cbs {
    pub const SIMPLE: u32 = 1;
    pub const LIST: u32 = 3;
    pub const FIXED: u32 = 0x10;
    pub const VARIABLE: u32 = 0x20;
    pub const AUTO_SCROLL: u32 = 0x40;
    pub const SORT: u32 = 0x100;
    pub const HAS_STRINGS: u32 = 0x200;
    pub const ANY_HEIGHT: u32 = 0x400;
    pub const KEEP_BAR: u32 = 0x800;
}
const ERROR: isize = -1;
const SELECTION: usize = 1;
const DOUBLE_CLICK: usize = 2;

/// As mensagens de lista ou de caixa de escolha que levam textos: adicionar, inserir, achar...
pub fn takes_text(style: u32, m: u32) -> bool {
    match m {
        0x180 | 0x181 | 0x18c | 0x18f | 0x1a2 => style & 0x30 == 0 || style & lbs::HAS_STRINGS != 0,
        0x143 | 0x14a | 0x14c | 0x14d | 0x158 => style & 0x30 == 0 || style & cbs::HAS_STRINGS != 0,
        _ => false,
    }
}
/// As que gravam um texto, e a que diz o tamanho dele.
pub fn gives_text(style: u32, m: u32) -> Option<u32> {
    match m {
        0x189 if style & 0x30 == 0 || style & lbs::HAS_STRINGS != 0 => Some(0x18a),
        0x148 if style & 0x30 == 0 || style & cbs::HAS_STRINGS != 0 => Some(0x149),
        _ => None,
    }
}

fn with<R>(h: Hwnd, f: impl FnOnce(&mut List) -> R) -> Option<R> {
    match &mut state().windows.get_mut(&h)?.control {
        Control::List(l) => Some(f(l)),
        _ => None,
    }
}
fn has_strings(style: u32) -> bool {
    style & (lbs::FIXED | lbs::VARIABLE) == 0 || style & lbs::HAS_STRINGS != 0
}
fn is_multiple(style: u32) -> bool {
    style & (lbs::MULTIPLE | lbs::EXTENDED) != 0
}
fn client(h: Hwnd) -> Rect {
    state().windows.get(&h).map_or(Rect::EMPTY, |w| Rect::sized(0, 0, w.inner.w(), w.inner.h()))
}

impl List {
    fn tall(&self, i: usize) -> i32 {
        self.items.get(i).map_or(self.height, |e| if e.height > 0 { e.height } else { self.height }).max(1)
    }
    /// Itens por coluna.
    fn rows(&self, area: &Rect) -> usize {
        (area.h() / self.height.max(1)).max(1) as usize
    }
    /// Quantos itens inteiros cabem a partir de `top`.
    fn page(&self, area: &Rect, style: u32) -> usize {
        if style & lbs::COLUMNS != 0 {
            return self.rows(area) * (area.w() / self.column.max(1)).max(1) as usize;
        }
        let mut left = area.h();
        let fits = (self.top..self.items.len()).take_while(|&i| {
            left -= self.tall(i);
            left >= 0
        });
        fits.count().max(1).max(if self.items.len() == self.top { self.rows(area) } else { 0 })
    }
    /// O maior `top` que não deixa espaço vazio no fim.
    fn last_top(&self, area: &Rect, style: u32) -> usize {
        if style & lbs::COLUMNS != 0 {
            let rows = self.rows(area);
            let columns = self.items.len().div_ceil(rows);
            return columns.saturating_sub((area.w() / self.column.max(1)).max(1) as usize) * rows;
        }
        let mut left = area.h();
        let mut top = self.items.len();
        while top > 0 {
            left -= self.tall(top - 1);
            if left < 0 {
                break;
            }
            top -= 1;
        }
        top.min(self.items.len().saturating_sub(1))
    }
    fn area_of(&self, i: usize, area: &Rect, style: u32) -> Rect {
        if style & lbs::COLUMNS != 0 {
            let rows = self.rows(area);
            let n = i as i32 - self.top as i32;
            let (column, row) = (n.div_euclid(rows as i32), n.rem_euclid(rows as i32));
            return Rect::sized(column * self.column, row * self.height, self.column, self.height);
        }
        let y = if i >= self.top {
            (self.top..i).fold(0, |y, k| sane(y + self.tall(k)))
        } else {
            (i..self.top).fold(0, |y, k| sane(y - self.tall(k)))
        };
        Rect { l: 0, r: area.w(), t: y, b: y + self.tall(i) }
    }
    /// Item sob um ponto; fora da área, o mais próximo.
    fn at(&self, x: i32, y: i32, area: &Rect, style: u32) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }
        let last = self.items.len() - 1;
        if style & lbs::COLUMNS != 0 {
            let rows = self.rows(area) as i32;
            let row = (y / self.height.max(1)).clamp(0, rows - 1);
            let i = self.top as i32 + x.div_euclid(self.column.max(1)) * rows + row;
            return usize::try_from(i).ok().filter(|&i| i <= last);
        }
        if y < 0 {
            return Some(self.top.saturating_sub(1));
        }
        let mut below = 0;
        for i in self.top..=last {
            below += self.tall(i);
            if y < below {
                return Some(i);
            }
        }
        Some(last)
    }
    fn follow(&mut self, i: usize, area: &Rect, style: u32) {
        if i < self.top {
            self.top = if style & lbs::COLUMNS != 0 { i - i % self.rows(area) } else { i };
        }
        while i > self.top && self.area_of(i, area, style).b > area.h() && style & lbs::COLUMNS == 0 {
            self.top += 1;
        }
        while style & lbs::COLUMNS != 0 && self.area_of(i, area, style).r > area.w() && i >= self.top + self.rows(area)
        {
            self.top += self.rows(area);
        }
    }
    fn chosen(&self) -> Option<usize> {
        self.items.iter().position(|e| e.chosen)
    }
    /// Escolhe só este item.
    fn choose(&mut self, i: Option<usize>) {
        for (n, e) in self.items.iter_mut().enumerate() {
            e.chosen = Some(n) == i;
        }
        if let Some(i) = i {
            (self.caret, self.anchor) = (i, i);
        }
    }
    /// Procura depois de `from`, dando a volta.
    fn find(&self, from: i32, text: &[u16], exact: bool) -> Option<usize> {
        let n = self.items.len();
        let start = if from < 0 { 0 } else { from as usize + 1 };
        (0..n).map(|k| (start + k) % n).find(|&i| {
            let t = &self.items[i].text;
            if exact { same_text(t, text) } else { t.len() >= text.len() && same_text(&t[..text.len()], text) }
        })
    }
}

/// Quem desenha e mede os itens, e com que tipo e número: a lista ou a caixa de escolha.
fn drawer(h: Hwnd) -> (Hwnd, u32, usize, Hwnd) {
    let owner = with(h, |l| l.combo).unwrap_or(0);
    let who = if owner != 0 { owner } else { h };
    let id = state().windows.get(&who).map_or(0, |w| w.id);
    (window::GetParent(who), if owner != 0 { 3 } else { 2 }, id, who)
}

/// Refaz as barras de rolagem depois de uma mudança.
fn adjust(h: Hwnd) {
    let style = style(h);
    let area = client(h);
    let Some((bars, count, page, top, extent, left)) = with(h, |l| {
        l.top = l.top.min(l.last_top(&area, style));
        (l.bars, l.items.len(), l.page(&area, style), l.top, l.extent, l.left)
    }) else {
        return;
    };
    let set = |which: i32, max: i32, page: i32, pos: i32| {
        // Tamanho, campos (com SIF_DISABLENOSCROLL), limites, página e lugar.
        let info = [28, 7 | if style & lbs::KEEP_BAR != 0 { 8 } else { 0 }, 0, max, page, pos, 0];
        // SAFETY: SCROLLINFO local.
        unsafe { scroll::SetScrollInfo(h, which, info.as_ptr().cast(), 1) };
    };
    if bars[1] && style & lbs::COLUMNS == 0 {
        set(1, count.saturating_sub(1) as i32, page as i32, top as i32);
    }
    if bars[0] {
        if style & lbs::COLUMNS != 0 {
            let rows = with(h, |l| l.rows(&area)).unwrap_or(1);
            set(0, count.div_ceil(rows).saturating_sub(1) as i32, (page / rows) as i32, (top / rows) as i32);
        } else {
            set(0, (extent - 1).max(0), area.w(), left);
        }
    }
    if style & lbs::NO_REDRAW == 0 {
        repaint(h);
    }
}

/// Põe a lista em um tamanho com um número inteiro de itens.
fn whole_rows(h: Hwnd) {
    let s = style(h);
    if s & (lbs::ANY_HEIGHT | lbs::VARIABLE) != 0 {
        return;
    }
    let area = client(h);
    let Some(each) = with(h, |l| l.height.max(1)) else { return };
    let extra = area.h() % each;
    if extra != 0 && area.h() > each {
        let Some(o) = state().windows.get(&h).map(|w| w.outer) else { return };
        window::SetWindowPos(h, 0, 0, 0, o.w(), o.h() - extra, 0x16);
    }
}

fn paint_item(h: Hwnd, dc: usize, i: usize, r: Rect, focused: bool) {
    let st = style(h);
    let Some((e, tabs, left, caret)) =
        with(h, |l| l.items.get(i).cloned().map(|e| (e, l.tabs.clone(), l.left, l.caret == i))).flatten()
    else {
        return;
    };
    let off = st & ws::DISABLED != 0;
    if st & (lbs::FIXED | lbs::VARIABLE) != 0 {
        let (to, kind, id, who) = drawer(h);
        let state = u32::from(e.chosen) | u32::from(off) << 2 | u32::from(focused && caret) << 4;
        let item =
            Drawn { kind, id: id as u32, item: i as u32, action: 1, state, window: who, dc, area: r, data: e.data };
        send::send(to, wm::DRAWITEM, id, &raw const item as isize);
        return;
    }
    let ink = gdi::GetTextColor(dc);
    if e.chosen {
        color(dc, &r, 0x00_78d7);
        gdi::SetTextColor(dc, 0xff_ffff);
    } else if off {
        gdi::SetTextColor(dc, gdi::GetSysColor(17));
    }
    gdi::SetBkMode(dc, 1);
    let x = r.l + 2 - left;
    // SAFETY: textos e lista locais.
    unsafe {
        if st & lbs::TABS != 0 {
            text::TabbedTextOutW(dc, x, r.t, e.text.as_ptr(), e.text.len() as i32, tabs.len() as i32, tabs.as_ptr(), x);
        } else {
            let mut at = Rect { l: x, ..r };
            text::DrawTextW(dc, e.text.as_ptr(), e.text.len() as i32, &mut at, 0x824);
        }
        gdi::SetTextColor(dc, ink);
        if focused && caret && is_multiple(st) {
            draw::DrawFocusRect(dc, &r);
        }
    }
}

fn paint(h: Hwnd) {
    let style = style(h);
    let focused = state().mine().focus == h;
    painting(h, |dc, area| {
        let brush = background(h, dc, wm::CTLCOLORLISTBOX);
        // SAFETY: variável local.
        unsafe { draw::FillRect(dc, &area, brush) };
        let areas = with(h, |l| {
            let shown = (l.top..l.items.len()).map(|i| (i, l.area_of(i, &area, style)));
            shown.take_while(|(_, r)| r.t < area.b && r.l < area.r).collect::<Vec<_>>()
        });
        for (i, r) in areas.unwrap_or_default() {
            paint_item(h, dc, i, r, focused);
        }
    });
}

/// Acrescenta um item: no lugar dado, no fim (-1) ou em ordem alfabética.
fn add(h: Hwnd, at: Option<i32>, l: isize) -> isize {
    let style = style(h);
    let mut e = Entry::default();
    if has_strings(style) {
        // SAFETY: contrato da mensagem: um texto em UTF-16.
        e.text = if l == 0 { Vec::new() } else { unsafe { apoio::wstr(l as *const u16) }.to_vec() };
    } else {
        e.data = l as usize;
    }
    let count = with(h, |l| l.items.len()).unwrap_or(0);
    let place = match at {
        Some(i) if i >= 0 => {
            if i as usize > count {
                return ERROR;
            }
            i as usize
        }
        None if style & lbs::SORT != 0 && has_strings(style) => {
            let key = lowered(&e.text);
            with(h, |l| l.items.partition_point(|o| lowered(&o.text) <= key)).unwrap_or(0)
        }
        None if style & lbs::SORT != 0 => sorted_by_program(h, count, l as usize),
        _ => count,
    };
    if style & lbs::VARIABLE != 0 {
        let (to, kind, id, _) = drawer(h);
        let mut m = Measured { kind, id: id as u32, item: place as u32, width: 0, height: 0, data: e.data };
        send::send(to, wm::MEASUREITEM, id, &raw mut m as isize);
        e.height = m.height.min(4096) as i32;
    }
    with(h, |l| {
        let place = place.min(l.items.len());
        l.items.insert(place, e);
        if l.items.len() > 1 && l.caret >= place {
            l.caret += 1;
        }
    });
    adjust(h);
    place as isize
}
fn lowered(t: &[u16]) -> Vec<char> {
    char::decode_utf16(t.iter().copied()).flat_map(|c| c.unwrap_or('\u{fffd}').to_lowercase()).collect()
}
/// WM_COMPAREITEM: o programa diz a ordem dos itens que ele desenha.
fn sorted_by_program(h: Hwnd, count: usize, new: usize) -> usize {
    #[repr(C)]
    struct Compared {
        kind: u32,
        id: u32,
        window: Hwnd,
        first: u32,
        first_data: usize,
        second: u32,
        second_data: usize,
        locale: u32,
    }
    let (to, kind, id, who) = drawer(h);
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        let data = with(h, |l| l.items.get(middle).map_or(0, |e| e.data)).unwrap_or(0);
        let c = Compared {
            kind,
            id: id as u32,
            window: who,
            first: middle as u32,
            first_data: data,
            second: u32::MAX,
            second_data: new,
            locale: 0,
        };
        if send::send(to, wm::COMPAREITEM, id, &raw const c as isize) as i32 <= 0 {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}
/// WM_DELETEITEM, para o programa soltar o que guardou em um item.
fn forget(h: Hwnd, i: usize, data: usize) {
    #[repr(C)]
    struct Deleted {
        kind: u32,
        id: u32,
        item: u32,
        window: Hwnd,
        data: usize,
    }
    if style(h) & (lbs::FIXED | lbs::VARIABLE) != 0 || data != 0 {
        let (to, kind, id, who) = drawer(h);
        let d = Deleted { kind, id: id as u32, item: i as u32, window: who, data };
        send::send(to, wm::DELETEITEM, id, &raw const d as isize);
    }
}
fn clear(h: Hwnd) {
    let old = with(h, |l| {
        (l.caret, l.anchor, l.top, l.left) = (0, 0, 0, 0);
        core::mem::take(&mut l.items)
    });
    for (i, e) in old.unwrap_or_default().iter().enumerate() {
        forget(h, i, e.data);
    }
}

/// Avisa que quem usa o computador escolheu algo.
fn told(h: Hwnd, code: usize) {
    if style(h) & lbs::NOTIFY != 0 {
        notify(h, code);
    }
}

/// Vai a um item pelo teclado ou pelo mouse, com o que Ctrl e Shift pedem.
fn go(h: Hwnd, to: usize, control: bool, shift: bool, toggle: bool) {
    let style = style(h);
    let area = client(h);
    let changed = with(h, |l| {
        let to = to.min(l.items.len().saturating_sub(1));
        if l.items.is_empty() {
            return false;
        }
        let before: Vec<bool> = l.items.iter().map(|e| e.chosen).collect();
        if style & lbs::EXTENDED != 0 {
            if shift {
                let (a, b) = (l.anchor.min(to), l.anchor.max(to));
                for (i, e) in l.items.iter_mut().enumerate() {
                    e.chosen = (a..=b).contains(&i) || control && e.chosen;
                }
                l.caret = to;
            } else if control {
                if toggle {
                    l.items[to].chosen ^= true;
                    l.anchor = to;
                }
                l.caret = to;
            } else {
                l.choose(Some(to));
            }
        } else if style & lbs::MULTIPLE != 0 {
            if toggle {
                l.items[to].chosen ^= true;
            }
            l.caret = to;
        } else if style & lbs::NO_CHOICE == 0 {
            l.choose(Some(to));
        }
        l.follow(to, &area, style);
        l.items.iter().map(|e| e.chosen).ne(before)
    });
    adjust(h);
    if changed == Some(true) {
        told(h, SELECTION);
    }
}

fn held(k: u8) -> bool {
    misc::GetKeyState(k.into()) < 0
}
/// Item a que uma tecla leva.
fn key_target(h: Hwnd, key: u8) -> Option<usize> {
    let (style, area) = (style(h), client(h));
    with(h, |l| {
        let last = l.items.len().checked_sub(1)?;
        let rows = l.rows(&area);
        let page = l.page(&area, style).saturating_sub(1).max(1);
        let from = if is_multiple(style) || l.chosen().is_some() { Some(l.caret) } else { None };
        let next = |by: usize| from.map_or(0, |c| (c + by).min(last));
        let back = |by: usize| from.map_or(0, |c| c.saturating_sub(by));
        Some(match key {
            vk::UP => back(1),
            vk::DOWN => next(1),
            vk::LEFT if style & lbs::COLUMNS != 0 => back(rows),
            vk::RIGHT if style & lbs::COLUMNS != 0 => next(rows),
            vk::PRIOR => back(page),
            vk::NEXT => next(page),
            vk::HOME => 0,
            vk::END => last,
            _ => return None,
        })
    })
    .flatten()
}
/// Item que começa com o que se digitou.
fn typed_target(h: Hwnd, c: u16) -> Option<usize> {
    let time = now();
    with(h, |l| {
        if time.wrapping_sub(l.typed.1) > 1000 {
            l.typed.0.clear();
        }
        l.typed.1 = time;
        l.typed.0.push(c);
        // A mesma letra repetida passa pelos itens que começam com ela.
        let repeated = l.typed.0.iter().all(|&t| t == c);
        let from = l.caret as i32 - i32::from(l.typed.0.len() > 1 && !repeated || l.chosen().is_none());
        let text = if repeated { &l.typed.0[..1] } else { &l.typed.0[..] };
        l.find(from, text, false)
    })
    .flatten()
}
fn scroll_to(h: Hwnd, top: i32) {
    let (style, area) = (style(h), client(h));
    let moved = with(h, |l| {
        let new = (top.max(0) as usize).min(l.last_top(&area, style));
        core::mem::replace(&mut l.top, new) != new
    });
    if moved == Some(true) {
        adjust(h);
    }
}
/// O que fazer com um aviso de uma barra de rolagem: novo lugar.
pub fn scrolled(h: Hwnd, which: i32, code: usize, now: i32, line: i32, page: i32) -> i32 {
    match code & 0xffff {
        0 => now - line,
        1 => now + line,
        2 => now - page,
        3 => now + page,
        4 | 5 => {
            let mut info = [28, 0x10, 0, 0, 0, 0, 0];
            // SAFETY: SCROLLINFO local: o lugar vem inteiro, sem o corte em 16 bits do aviso.
            unsafe { scroll::GetScrollInfo(h, which, info.as_mut_ptr().cast()) };
            info[6]
        }
        6 => 0,
        7 => i32::MAX,
        _ => now,
    }
}
pub extern "system" fn list(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let st = style(h);
    let area = client(h);
    let index = w as i32;
    let item = |f: &mut dyn FnMut(&mut Entry) -> isize| {
        with(h, |l| usize::try_from(index).ok().and_then(|i| l.items.get_mut(i)).map_or(ERROR, f)).unwrap_or(ERROR)
    };
    // SAFETY: nas mensagens que o usam, `l` aponta para um texto em UTF-16.
    let text = || unsafe { apoio::wstr(l as *const u16) }.to_vec();
    match m {
        wm::NCCREATE => {
            let combo = {
                // SAFETY: contrato da mensagem: CREATESTRUCT.
                let c = unsafe { &*(l as *const CreateStruct) };
                let mut s = state();
                let combo = matches!(s.windows.get(&c.param).map(|w| &w.control), Some(Control::Combo(_)));
                if let Some(x) = s.windows.get_mut(&h) {
                    x.control = Control::List(List {
                        items: Vec::new(),
                        caret: 0,
                        anchor: 0,
                        top: 0,
                        height: 16,
                        column: 100,
                        extent: 0,
                        left: 0,
                        tabs: Vec::new(),
                        combo: if combo { c.param } else { 0 },
                        bars: [c.style & ws::HSCROLL != 0, c.style & ws::VSCROLL != 0],
                        typed: (Vec::new(), 0),
                        dragging: false,
                    });
                    // Aparecem quando for preciso.
                    if st & lbs::KEEP_BAR == 0 {
                        x.style &= !(ws::HSCROLL | ws::VSCROLL);
                    }
                    s.settle(h, true);
                }
                combo
            };
            if !combo {
                default::DefWindowProcImpl(h, m, w, l);
            }
            1
        }
        wm::CREATE => {
            let mut tall = {
                let mut s = state();
                s.font(0).h()
            };
            if st & lbs::FIXED != 0 {
                let (to, kind, id, _) = drawer(h);
                let mut m = Measured { kind, id: id as u32, item: u32::MAX, width: 0, height: tall as u32, data: 0 };
                send::send(to, wm::MEASUREITEM, id, &raw mut m as isize);
                tall = m.height.clamp(1, 4096) as i32;
            }
            with(h, |l| l.height = tall);
            whole_rows(h);
            adjust(h);
            0
        }
        wm::DESTROY => {
            clear(h);
            0
        }
        wm::PAINT => {
            paint(h);
            0
        }
        wm::SIZE => {
            whole_rows(h);
            adjust(h);
            0
        }
        wm::SETFONT => {
            let tall = {
                let mut s = state();
                if let Some(x) = s.windows.get_mut(&h) {
                    x.font = w;
                }
                s.font(w).h()
            };
            if st & (lbs::FIXED | lbs::VARIABLE) == 0 {
                with(h, |l| l.height = tall);
                whole_rows(h);
            }
            adjust(h);
            0
        }
        wm::SETFOCUS | wm::KILLFOCUS => {
            repaint(h);
            told(h, if m == wm::SETFOCUS { 4 } else { 5 });
            0
        }
        wm::GETDLGCODE => 0x81,
        wm::LBUTTONDOWN | wm::LBUTTONDBLCLK => {
            window::SetFocus(h);
            let Some(i) = with(h, |x| x.at(low(l), high(l), &area, st)).flatten() else { return 0 };
            if m == wm::LBUTTONDBLCLK {
                told(h, DOUBLE_CLICK);
                return 0;
            }
            window::SetCapture(h);
            with(h, |l| l.dragging = true);
            go(h, i, w & 8 != 0, w & 4 != 0, true);
            0
        }
        wm::MOUSEMOVE if with(h, |l| l.dragging) == Some(true) => {
            if st & lbs::MULTIPLE == 0
                && let Some(i) = with(h, |x| x.at(low(l), high(l), &area, st).filter(|&i| i != x.caret)).flatten()
            {
                go(h, i, false, st & lbs::EXTENDED != 0, false);
            }
            0
        }
        wm::LBUTTONUP | wm::CAPTURECHANGED => {
            with(h, |l| l.dragging = false);
            if m == wm::LBUTTONUP && window::GetCapture() == h {
                window::ReleaseCapture();
            }
            0
        }
        wm::MOUSEWHEEL => {
            let by = i32::from((w >> 16) as i16) / 40;
            let top = with(h, |l| l.top as i32).unwrap_or(0);
            scroll_to(h, top - by);
            0
        }
        wm::VSCROLL => {
            let (top, page) = with(h, |l| (l.top as i32, l.page(&area, st) as i32)).unwrap_or_default();
            scroll_to(h, scrolled(h, 1, w, top, 1, page));
            0
        }
        wm::HSCROLL => {
            if st & lbs::COLUMNS != 0 {
                let (top, rows) = with(h, |l| (l.top as i32, l.rows(&area) as i32)).unwrap_or((0, 1));
                scroll_to(h, scrolled(h, 0, w, top / rows, 1, 1).saturating_mul(rows));
            } else {
                let left = with(h, |l| l.left).unwrap_or(0);
                let to = scrolled(h, 0, w, left, 8, area.w());
                with(h, |l| l.left = to.min(l.extent - area.w()).max(0));
                adjust(h);
            }
            0
        }
        wm::KEYDOWN => {
            let mut to = None;
            if st & lbs::WANT_KEYS != 0 {
                let caret = with(h, |l| l.caret).unwrap_or(0);
                match send::send(window::GetParent(h), wm::VKEYTOITEM, w & 0xffff | caret << 16, h as isize) as i32 {
                    -1 => {}
                    n if n >= 0 => to = Some(n as usize),
                    _ => return 0,
                }
            }
            if w == vk::SPACE.into() && is_multiple(st) {
                let caret = with(h, |l| l.caret).unwrap_or(0);
                go(h, caret, true, false, true);
            } else if let Some(i) = to.or_else(|| key_target(h, w as u8)) {
                go(h, i, held(vk::CONTROL), held(vk::SHIFT), false);
            }
            0
        }
        wm::CHAR => {
            if w > 32
                && has_strings(st)
                && let Some(i) = typed_target(h, w as u16)
            {
                go(h, i, false, false, false);
            }
            0
        }
        0x180 => add(h, None, l),
        0x181 => add(h, Some(index), l),
        0x182 => {
            let old = with(h, |l| {
                let i = usize::try_from(index).ok().filter(|&i| i < l.items.len())?;
                let e = l.items.remove(i);
                for p in [&mut l.caret, &mut l.anchor] {
                    if *p > i {
                        *p -= 1;
                    }
                    *p = (*p).min(l.items.len().saturating_sub(1));
                }
                Some((i, e.data))
            });
            let Some((i, data)) = old.flatten() else { return ERROR };
            forget(h, i, data);
            adjust(h);
            with(h, |l| l.items.len()).unwrap_or(0) as isize
        }
        0x184 => {
            clear(h);
            adjust(h);
            0
        }
        // LB_SETSEL
        0x185 => {
            if !is_multiple(st) {
                return ERROR;
            }
            let i = l as i32;
            let done = with(h, |l| {
                if i == -1 {
                    l.items.iter_mut().for_each(|e| e.chosen = w != 0);
                    return true;
                }
                let found = l.items.get_mut(i as usize).map(|e| e.chosen = w != 0).is_some();
                if found && w != 0 {
                    (l.caret, l.anchor) = (i as usize, i as usize);
                    l.follow(i as usize, &area, st);
                }
                found
            });
            adjust(h);
            if done == Some(true) { 0 } else { ERROR }
        }
        // LB_SETCURSEL
        0x186 => {
            let ok = with(h, |l| {
                let to = usize::try_from(index).ok().filter(|&i| i < l.items.len());
                l.choose(to);
                if let Some(i) = to {
                    l.follow(i, &area, st);
                }
                to.is_some()
            });
            adjust(h);
            if ok == Some(true) { index as isize } else { ERROR }
        }
        0x187 => item(&mut |e| e.chosen.into()),
        0x188 => {
            if is_multiple(st) {
                return with(h, |l| l.caret).unwrap_or(0) as isize;
            }
            with(h, |l| l.chosen()).flatten().map_or(ERROR, |i| i as isize)
        }
        // LB_GETTEXT e LB_GETTEXTLEN
        0x189 => item(&mut |e| {
            // SAFETY: contrato da mensagem: uma área onde o texto cabe, ou o valor do item.
            unsafe {
                if has_strings(st) {
                    let out = l as *mut u16;
                    out.copy_from_nonoverlapping(e.text.as_ptr(), e.text.len());
                    out.add(e.text.len()).write(0);
                    e.text.len() as isize
                } else {
                    (l as *mut usize).write(e.data);
                    8
                }
            }
        }),
        0x18a => item(&mut |e| if has_strings(st) { e.text.len() as isize } else { 8 }),
        0x18b => with(h, |l| l.items.len()).unwrap_or(0) as isize,
        // LB_SELECTSTRING, LB_FINDSTRING e LB_FINDSTRINGEXACT
        0x18c | 0x18f | 0x1a2 => {
            let found = if has_strings(st) {
                let t = text();
                with(h, |l| l.find(index, &t, m == 0x1a2)).flatten()
            } else {
                with(h, |x| x.items.iter().position(|e| e.data == l as usize)).flatten()
            };
            let Some(i) = found else { return ERROR };
            if m == 0x18c {
                send::send(h, 0x186, i, 0);
            }
            i as isize
        }
        0x18e => with(h, |l| l.top).unwrap_or(0) as isize,
        // LB_GETSELCOUNT e LB_GETSELITEMS
        0x190 if !is_multiple(st) => ERROR,
        0x190 => with(h, |l| l.items.iter().filter(|e| e.chosen).count()).unwrap_or(0) as isize,
        0x191 if !is_multiple(st) => ERROR,
        0x191 => {
            let list = with(h, |l| {
                l.items.iter().enumerate().filter(|e| e.1.chosen).map(|e| e.0 as i32).take(w).collect::<Vec<_>>()
            })
            .unwrap_or_default();
            // SAFETY: contrato da mensagem: uma área com `w` lugares.
            unsafe { (l as *mut i32).copy_from_nonoverlapping(list.as_ptr(), list.len()) };
            list.len() as isize
        }
        // LB_SETTABSTOPS, em quartos da largura média.
        0x192 => {
            let each = {
                let mut s = state();
                let f = s.windows.get(&h).map_or(0, |w| w.font);
                s.font(f).w()
            };
            // SAFETY: contrato da mensagem: `w` inteiros.
            let stops =
                if w == 0 || l == 0 { &[][..] } else { unsafe { core::slice::from_raw_parts(l as *const i32, w) } };
            let stops = stops.iter().map(|s| s.saturating_mul(each) / 4).collect();
            with(h, |l| l.tabs = stops);
            repaint(h);
            1
        }
        0x193 => with(h, |l| l.extent).unwrap_or(0) as isize,
        0x194 => {
            with(h, |l| l.extent = sane(index));
            adjust(h);
            0
        }
        0x195 => {
            with(h, |l| l.column = sane(index).max(1));
            adjust(h);
            0
        }
        0x197 => {
            scroll_to(h, index);
            0
        }
        // LB_GETITEMRECT
        0x198 => {
            let r = with(h, |l| l.area_of(index.max(0) as usize, &area, st)).unwrap_or(Rect::EMPTY);
            // SAFETY: contrato da mensagem.
            unsafe { (l as *mut Rect).write(r) };
            if index >= 0 { 0 } else { ERROR }
        }
        0x199 => item(&mut |e| e.data as isize),
        0x19a => item(&mut |e| {
            e.data = l as usize;
            0
        }),
        // LB_SELITEMRANGE e LB_SELITEMRANGEEX
        0x19b | 0x183 => {
            let (a, b, on) = if m == 0x19b {
                (l as usize & 0xffff, l as usize >> 16 & 0xffff, w != 0)
            } else {
                (w.min(l as usize), w.max(l as usize), w <= l as usize)
            };
            with(h, |l| l.items.iter_mut().take(b + 1).skip(a).for_each(|e| e.chosen = on));
            repaint(h);
            0
        }
        0x19c => {
            with(h, |l| l.anchor = index.max(0) as usize);
            0
        }
        0x19d => with(h, |l| l.anchor).unwrap_or(0) as isize,
        0x19e => {
            with(h, |l| {
                l.caret = (index.max(0) as usize).min(l.items.len().saturating_sub(1));
                l.follow(l.caret, &area, st);
            });
            adjust(h);
            0
        }
        0x19f => with(h, |l| l.caret).unwrap_or(0) as isize,
        // LB_SETITEMHEIGHT e LB_GETITEMHEIGHT
        0x1a0 => {
            let tall = (l as i32 & 0xffff).max(1);
            if st & lbs::VARIABLE != 0 {
                item(&mut |e| {
                    e.height = tall;
                    0
                });
            } else {
                with(h, |l| l.height = tall);
            }
            adjust(h);
            0
        }
        0x1a1 => with(h, |l| if st & lbs::VARIABLE != 0 { l.tall(w) } else { l.height }).unwrap_or(0) as isize,
        // LB_SETCOUNT: itens sem nada, que o programa desenha pelo número.
        0x1a7 => {
            with(h, |l| l.items.resize(w.min(1 << 24), Entry::default()));
            adjust(h);
            0
        }
        // LB_ITEMFROMPOINT
        0x1a9 => {
            let (x, y) = (low(l), high(l));
            let i = with(h, |l| l.at(x, y, &area, st)).flatten().unwrap_or(0xffff);
            (i | usize::from(!area.contains(x, y)) << 16) as isize
        }
        0x1a5 | 0x1a6 => 0x409,
        0x1a8 => index as isize,
        0x18d | 0x196 => ERROR,
        _ => common(h, m, w, l),
    }
}

// ---- caixa de escolha ----

pub struct Combo {
    edit: Hwnd,
    list: Hwnd,
    open: bool,
    /// Altura da lista aberta e largura mínima dela.
    drop: i32,
    wide: i32,
    /// Altura do campo.
    height: i32,
    /// O que estava escolhido ao abrir.
    before: isize,
    extended: bool,
}
const BUTTON: i32 = 17;
const FIELD: usize = 1001;
const DROPDOWN: usize = 7;
const CLOSE_UP: usize = 8;
const END_OK: usize = 9;
const END_CANCEL: usize = 10;

fn combo<R>(h: Hwnd, f: impl FnOnce(&mut Combo) -> R) -> Option<R> {
    match &mut state().windows.get_mut(&h)?.control {
        Control::Combo(c) => Some(f(c)),
        _ => None,
    }
}
pub fn is_combo(h: Hwnd) -> bool {
    combo(h, |_| ()).is_some()
}
pub fn is_open(h: Hwnd) -> bool {
    combo(h, |c| c.open) == Some(true)
}
fn parts(h: Hwnd) -> (Hwnd, Hwnd, bool) {
    combo(h, |c| (c.edit, c.list, c.open)).unwrap_or_default()
}
fn item_text(list: Hwnd, i: isize) -> Vec<u16> {
    let get = |l: &mut List| usize::try_from(i).ok().and_then(|i| l.items.get(i)).map(|e| e.text.clone());
    with(list, get).flatten().unwrap_or_default()
}
/// Põe no campo o texto do item escolhido.
fn show_choice(h: Hwnd) {
    let (edit, list, _) = parts(h);
    if edit != 0 {
        let i = send::send(list, 0x188, 0, 0);
        if i >= 0 {
            let t = ended(&item_text(list, i));
            send::send(edit, wm::SETTEXT, 0, t.as_ptr() as isize);
            send::send(edit, 0xb1, 0, -1);
        }
    }
    repaint(h);
}

fn drop_down(h: Hwnd) {
    let (_, list, is_open) = parts(h);
    let st = style(h);
    if is_open || st & 3 == cbs::SIMPLE || list == 0 {
        return;
    }
    let before = send::send(list, 0x188, 0, 0);
    let Some((drop, wide)) = combo(h, |c| {
        (c.open, c.before) = (true, before);
        (c.drop, c.wide)
    }) else {
        return;
    };
    notify(h, DROPDOWN);
    let Some(field) = state().screen_area(h) else { return };
    let screen = screen::size();
    let (count, each) = with(list, |l| (l.items.len() as i32, l.height)).unwrap_or((0, 16));
    // A lista não passa do que há para mostrar, nem do tamanho que o programa deu.
    let tall = if st & cbs::ANY_HEIGHT != 0 { drop } else { drop.min(count.max(1).saturating_mul(each) + 2) };
    let tall = tall.clamp(each + 2, screen.h() / 2);
    let y = if field.b + tall > screen.b && field.t >= tall { field.t - tall } else { field.b };
    window::SetWindowPos(list, 0, field.l, y, field.w().max(wide), tall, 0x14);
    adjust(list);
    with(list, |l| {
        if let Some(i) = l.chosen() {
            l.top = i.min(l.top.max(i.saturating_sub(3)));
        }
    });
    adjust(list);
    window::ShowWindow(list, 8);
    window::SetCapture(h);
    repaint(h);
}
/// Fecha a lista. `keep`: fica com a escolha feita nela; senão, volta à anterior.
fn close_up(h: Hwnd, keep: bool) {
    let (_, list, is_open) = parts(h);
    if !is_open {
        return;
    }
    let before = combo(h, |c| {
        c.open = false;
        c.before
    })
    .unwrap_or(-1);
    window::ShowWindow(list, 0);
    if window::GetCapture() == h {
        window::ReleaseCapture();
    }
    let new = send::send(list, 0x188, 0, 0);
    if !keep {
        send::send(list, 0x186, before as usize, 0);
    }
    notify(h, if keep { END_OK } else { END_CANCEL });
    notify(h, CLOSE_UP);
    if keep && new != before {
        show_choice(h);
        notify(h, SELECTION);
    }
    repaint(h);
}
/// Muda a escolha com o teclado.
fn move_choice(h: Hwnd, to: usize) {
    let (_, list, is_open) = parts(h);
    let before = send::send(list, 0x188, 0, 0);
    send::send(list, 0x186, to, 0);
    if send::send(list, 0x188, 0, 0) != before {
        show_choice(h);
        if !is_open {
            notify(h, SELECTION);
        }
    }
}

fn paint_combo(h: Hwnd) {
    let st = style(h);
    let (edit, list, is_open) = parts(h);
    let focused = state().mine().focus == h;
    let chosen = send::send(list, 0x188, 0, 0);
    let text = item_text(list, chosen);
    painting(h, |dc, r| {
        let height = combo(h, |c| c.height).unwrap_or(16) + 6;
        let r = if st & 3 == cbs::SIMPLE { Rect { b: r.t + height, ..r } } else { r };
        let off = st & ws::DISABLED != 0;
        let only_list = st & 3 == cbs::LIST;
        let brush = background(h, dc, if off { wm::CTLCOLORSTATIC } else { wm::CTLCOLOREDIT });
        if only_list && !off {
            color(dc, &r, if is_open { 0xcc_e4f7 } else { 0xe1_e1e1 });
        } else {
            // SAFETY: variável local.
            unsafe { draw::FillRect(dc, &r, brush) };
        }
        let line = gdi::CreateSolidBrush(if focused || is_open { 0x00d7_7800 } else { 0x00ad_adad });
        // SAFETY: idem.
        unsafe { draw::FrameRect(dc, &r, line) };
        gdi::DeleteObject(line);
        if st & 3 != cbs::SIMPLE {
            let ink = if off { 0xa0_a0a0 } else { 0x40_4040 };
            scroll::triangle(dc, &Rect { l: r.r - BUTTON - 1, ..r }, 3, ink);
        }
        if edit != 0 {
            return;
        }
        let field = Rect { l: r.l + 3, t: r.t + 3, r: r.r - BUTTON - 2, b: r.b - 3 };
        if st & (cbs::FIXED | cbs::VARIABLE) != 0 {
            const IN_FIELD: u32 = 0x1000;
            let id = state().windows.get(&h).map_or(0, |w| w.id);
            let data = send::send(list, 0x199, chosen as usize, 0) as usize;
            let state = IN_FIELD | u32::from(off) << 2 | u32::from(focused) << 4 | u32::from(focused && !is_open);
            let item = Drawn {
                kind: 3,
                id: id as u32,
                item: chosen as u32,
                action: 1,
                state,
                window: h,
                dc,
                area: field,
                data: if chosen >= 0 { data } else { 0 },
            };
            send::send(window::GetParent(h), wm::DRAWITEM, id, &raw const item as isize);
            return;
        }
        gdi::SetBkMode(dc, 1);
        gdi::SetTextColor(dc, if off { gdi::GetSysColor(17) } else { 0 });
        let mut at = Rect { l: field.l + 2, ..field };
        // SAFETY: variáveis locais.
        unsafe {
            text::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut at, 0x8824);
            if focused && !is_open {
                draw::DrawFocusRect(dc, &field);
            }
        }
    });
}

/// Refaz os lugares do campo e, nas simples, da lista.
fn arrange(h: Hwnd) {
    let (edit, list, _) = parts(h);
    let st = style(h);
    let r = client(h);
    let height = combo(h, |c| c.height).unwrap_or(16);
    if edit != 0 {
        let right = if st & 3 == cbs::SIMPLE { 3 } else { BUTTON + 3 };
        window::SetWindowPos(edit, 0, 3, 3, r.w() - right - 3, height, 0x14);
    }
    if st & 3 == cbs::SIMPLE {
        window::SetWindowPos(list, 0, 0, height + 6, r.w(), (r.h() - height - 6).max(0), 0x14);
    }
    repaint(h);
}
/// Altura do campo para uma fonte. Muda também a da janela.
fn fit(h: Hwnd, height: i32) {
    combo(h, |c| c.height = height);
    let wide = state().windows.get(&h).map_or(0, |w| w.outer.w());
    if style(h) & 3 != cbs::SIMPLE {
        window::SetWindowPos(h, 0, 0, 0, wide, height + 6, 0x16);
    }
    arrange(h);
}

fn create(h: Hwnd, l: isize) {
    // SAFETY: contrato da mensagem: CREATESTRUCT.
    let c = unsafe { &*(l as *const CreateStruct) };
    let st = c.style;
    let owner_drawn = st & (cbs::FIXED | cbs::VARIABLE) != 0;
    let mut height = state().font(0).h();
    if owner_drawn {
        let mut m = Measured { kind: 3, id: c.menu as u32, item: u32::MAX, width: 0, height: height as u32, data: 0 };
        send::send(c.parent, wm::MEASUREITEM, c.menu, &raw mut m as isize);
        height = m.height.clamp(1, 4096) as i32;
    }
    if let Some(x) = state().windows.get_mut(&h) {
        x.control = Control::Combo(Combo {
            edit: 0,
            list: 0,
            open: false,
            drop: (c.h - height - 6).max(height + 2),
            wide: 0,
            height,
            before: -1,
            extended: false,
        });
    }
    let name = |s: &str| ended(&s.encode_utf16().collect::<Vec<_>>());
    let mut list_style = lbs::NOTIFY | ws::BORDER | st & (ws::VSCROLL | ws::HSCROLL);
    for (mine, theirs) in [
        (cbs::FIXED, lbs::FIXED),
        (cbs::VARIABLE, lbs::VARIABLE),
        (cbs::SORT, lbs::SORT),
        (cbs::HAS_STRINGS, lbs::HAS_STRINGS),
        (cbs::KEEP_BAR, lbs::KEEP_BAR),
    ] {
        list_style |= if st & mine != 0 { theirs } else { 0 };
    }
    // Quem ajusta a altura é a caixa.
    list_style |= lbs::ANY_HEIGHT;
    let simple = st & 3 == cbs::SIMPLE;
    // SAFETY: textos locais, terminados em zero.
    unsafe {
        let mut edit = 0;
        if st & 3 != cbs::LIST {
            let auto = if st & cbs::AUTO_SCROLL != 0 { 0x80 } else { 0 };
            let shown = ws::CHILD | ws::VISIBLE | auto | st & ws::DISABLED;
            edit =
                window::CreateWindowExW(4, name("Edit").as_ptr(), core::ptr::null(), shown, 0, 0, 0, 0, h, FIELD, 0, 0);
        }
        let (list_style, ex) = if simple {
            (list_style | ws::CHILD | ws::VISIBLE, 4)
        } else {
            (list_style | ws::POPUP, ws::EX_NOACTIVATE | ws::EX_TOPMOST)
        };
        let class = name("ComboLBox");
        let list = window::CreateWindowExW(
            ex,
            class.as_ptr(),
            core::ptr::null(),
            list_style,
            0,
            0,
            c.w,
            100,
            h,
            if simple { 1000 } else { 0 },
            0,
            h,
        );
        combo(h, |c| (c.edit, c.list) = (edit, list));
        if owner_drawn {
            with(list, |l| l.height = height);
        }
        if edit != 0 && c.name >= 0x1_0000 {
            let title = state().windows.get(&h).map(|w| ended(&w.title)).unwrap_or_default();
            send::send(edit, wm::SETTEXT, 0, title.as_ptr() as isize);
        }
    }
    fit(h, height);
}

/// Onde está o ponteiro, com a lista aberta: um item, a barra de rolagem ou outro lugar.
fn over_list(list: Hwnd, p: Point) -> (bool, bool, Option<usize>) {
    let (o, inside, on_bar) = {
        let s = state();
        let on = s.screen_area(list).is_some_and(|r| r.contains(p.x, p.y));
        (s.client_origin(list), on, s.bar_under(list, p.x, p.y).is_some())
    };
    let area = client(list);
    let at = with(list, |l| l.at(p.x - o.x, p.y - o.y, &area, 0)).flatten();
    (inside, on_bar, at.filter(|_| inside && !on_bar))
}

pub extern "system" fn combo_box(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let (edit, list, is_open) = parts(h);
    let st = style(h);
    let screen_point = || {
        let o = state().client_origin(h);
        Point { x: o.x + low(l), y: o.y + high(l) }
    };
    match m {
        wm::NCCREATE => {
            // As barras de rolagem pedidas são da lista.
            {
                let mut s = state();
                if let Some(x) = s.windows.get_mut(&h) {
                    x.style &= !(ws::HSCROLL | ws::VSCROLL);
                }
                s.settle(h, true);
            }
            common(h, m, w, l)
        }
        wm::CREATE => {
            create(h, l);
            0
        }
        wm::DESTROY => {
            window::DestroyWindow(list);
            0
        }
        wm::PAINT => {
            paint_combo(h);
            0
        }
        wm::WINDOWPOSCHANGING if list != 0 && st & 3 != cbs::SIMPLE => {
            // SAFETY: contrato da mensagem: WINDOWPOS.
            let p = unsafe { &mut *(l as *mut WindowPos) };
            if p.flags & swp::NOSIZE == 0 {
                combo(h, |c| {
                    // Uma altura maior do que a do campo é a da lista aberta.
                    if p.h > c.height + 6 {
                        c.drop = p.h - c.height - 6;
                    }
                    p.h = c.height + 6;
                });
            }
            0
        }
        wm::SIZE => {
            if list != 0 {
                arrange(h);
            }
            0
        }
        wm::SETFONT => {
            let tall = {
                let mut s = state();
                if let Some(x) = s.windows.get_mut(&h) {
                    x.font = w;
                }
                s.font(w).h()
            };
            send::send(edit, wm::SETFONT, w, l);
            send::send(list, wm::SETFONT, w, l);
            if st & (cbs::FIXED | cbs::VARIABLE) == 0 {
                fit(h, tall);
            }
            0
        }
        wm::ENABLE => {
            if edit != 0 {
                window::EnableWindow(edit, w as i32);
            }
            repaint(h);
            0
        }
        wm::SETFOCUS => {
            if edit != 0 {
                window::SetFocus(edit);
            } else {
                repaint(h);
                notify(h, 3);
            }
            0
        }
        wm::KILLFOCUS => {
            close_up(h, false);
            repaint(h);
            notify(h, 4);
            0
        }
        wm::CAPTURECHANGED => {
            if l as usize != h && is_open {
                close_up(h, false);
            }
            0
        }
        // Setas e letras; e todas as teclas, enquanto a lista estiver aberta.
        wm::GETDLGCODE => {
            if is_open && matches!(w as u8, vk::RETURN | vk::ESCAPE) {
                4
            } else {
                0x81
            }
        }
        wm::LBUTTONDOWN | wm::LBUTTONDBLCLK => {
            if !is_open {
                window::SetFocus(h);
                drop_down(h);
                return 0;
            }
            let at = screen_point();
            let (inside, on_bar, _) = over_list(list, at);
            if on_bar {
                combo(h, |c| c.open = false);
                scroll::follow(list, 1, at);
                combo(h, |c| c.open = true);
                window::SetCapture(h);
            } else if !inside {
                close_up(h, false);
            }
            0
        }
        wm::MOUSEMOVE if is_open => {
            if let (_, _, Some(i)) = over_list(list, screen_point()) {
                let area = client(list);
                with(list, |l| {
                    l.choose(Some(i));
                    l.follow(i, &area, 0);
                });
                adjust(list);
            }
            0
        }
        wm::LBUTTONUP if is_open => {
            if over_list(list, screen_point()).2.is_some() {
                close_up(h, true);
            }
            0
        }
        wm::MOUSEWHEEL => {
            if is_open {
                return send::send(list, m, w, l);
            }
            let by = if (w >> 16) as i16 > 0 { vk::UP } else { vk::DOWN };
            if let Some(i) = key_target(list, by) {
                move_choice(h, i);
            }
            0
        }
        wm::KEYDOWN | wm::SYSKEYDOWN => {
            const F4: u8 = 0x73;
            let alt = m == wm::SYSKEYDOWN;
            match w as u8 {
                vk::UP | vk::DOWN if alt => {
                    if is_open {
                        close_up(h, true)
                    } else {
                        drop_down(h)
                    }
                }
                F4 if !alt => {
                    if is_open {
                        close_up(h, true)
                    } else {
                        drop_down(h)
                    }
                }
                vk::RETURN if is_open => close_up(h, true),
                vk::ESCAPE if is_open => close_up(h, false),
                k => match key_target(list, k) {
                    Some(i) if !alt => move_choice(h, i),
                    _ => return common(h, m, w, l),
                },
            }
            0
        }
        wm::CHAR if edit == 0 => {
            if w > 32
                && let Some(i) = typed_target(list, w as u16)
            {
                move_choice(h, i);
            }
            0
        }
        wm::COMMAND if l as Hwnd == edit && edit != 0 => {
            match w >> 16 {
                0x100 => notify(h, 3),
                0x200 => {
                    close_up(h, false);
                    notify(h, 4);
                }
                0x300 => notify(h, 5),
                0x400 => notify(h, 6),
                _ => {}
            }
            0
        }
        // A lista de uma caixa simples.
        wm::COMMAND if l as Hwnd == list => {
            if matches!(w >> 16, SELECTION | DOUBLE_CLICK) {
                show_choice(h);
                notify(h, w >> 16);
            }
            0
        }
        wm::GETTEXT | wm::GETTEXTLENGTH => {
            if edit != 0 {
                return send::send(edit, m, w, l);
            }
            let t = item_text(list, send::send(list, 0x188, 0, 0));
            if m == wm::GETTEXTLENGTH {
                return t.len() as isize;
            }
            // SAFETY: contrato da mensagem: uma área com `w` caracteres.
            unsafe { copy(&t, l as *mut u16, w.min(i32::MAX as usize) as i32) as isize }
        }
        wm::SETTEXT => {
            if edit != 0 {
                send::send(edit, m, w, l)
            } else {
                ERROR
            }
        }
        wm::CUT | wm::COPY | wm::PASTE | wm::CLEAR => send::send(edit, m, w, l),
        wm::CTLCOLORLISTBOX | wm::CTLCOLOREDIT => send::send(window::GetParent(h), m, w, l),
        0x140 => send::send(edit, 0xb0, w, l),
        0x141 => {
            send::send(edit, 0xc5, w, 0);
            1
        }
        0x142 => {
            send::send(edit, 0xb1, low(l) as usize, high(l) as isize);
            1
        }
        0x143 => send::send(list, 0x180, w, l),
        0x144 => {
            let r = send::send(list, 0x182, w, l);
            repaint(h);
            r
        }
        0x146 => send::send(list, 0x18b, 0, 0),
        0x147 => send::send(list, 0x188, 0, 0),
        0x148 => send::send(list, 0x189, w, l),
        0x149 => send::send(list, 0x18a, w, l),
        0x14a => send::send(list, 0x181, w, l),
        0x14b => {
            send::send(list, 0x184, 0, 0);
            if edit != 0 {
                send::send(edit, wm::SETTEXT, 0, [0u16].as_ptr() as isize);
            }
            repaint(h);
            0
        }
        0x14c => send::send(list, 0x18f, w, l),
        0x158 => send::send(list, 0x1a2, w, l),
        // CB_SELECTSTRING e CB_SETCURSEL
        0x14d | 0x14e => {
            let r = send::send(list, if m == 0x14d { 0x18c } else { 0x186 }, w, l);
            if m == 0x14e && r < 0 && edit != 0 {
                send::send(edit, wm::SETTEXT, 0, [0u16].as_ptr() as isize);
            }
            show_choice(h);
            r
        }
        0x14f => {
            if w != 0 {
                drop_down(h)
            } else {
                close_up(h, true)
            }
            1
        }
        0x150 => send::send(list, 0x199, w, l),
        0x151 => send::send(list, 0x19a, w, l),
        // CB_GETDROPPEDCONTROLRECT
        0x152 => {
            let Some(o) = state().screen_area(h) else { return 0 };
            let (drop, wide) = combo(h, |c| (c.drop, c.wide)).unwrap_or_default();
            // SAFETY: contrato da mensagem.
            unsafe { (l as *mut Rect).write(Rect { r: o.l + o.w().max(wide), b: o.b + drop, ..o }) };
            1
        }
        // CB_SETITEMHEIGHT e CB_GETITEMHEIGHT: -1 é o campo.
        0x153 => {
            if w as i32 == -1 {
                fit(h, (l as i32).clamp(1, 4096));
            } else {
                send::send(list, 0x1a0, w, l);
            }
            0
        }
        0x154 if w as i32 == -1 => combo(h, |c| c.height).unwrap_or(0) as isize,
        0x154 => send::send(list, 0x1a1, w, 0),
        0x155 => {
            combo(h, |c| c.extended = w != 0);
            0
        }
        0x156 => combo(h, |c| c.extended).unwrap_or(false).into(),
        0x157 => is_open.into(),
        0x159 | 0x15a => 0x409,
        0x15b => send::send(list, 0x18e, 0, 0),
        0x15c => send::send(list, 0x197, w, 0),
        0x15d => send::send(list, 0x193, 0, 0),
        0x15e => send::send(list, 0x194, w, 0),
        0x15f | 0x160 => {
            let own = client(h).w();
            combo(h, |c| {
                if m == 0x160 {
                    c.wide = sane(w as i32).max(0);
                }
                c.wide.max(own)
            })
            .unwrap_or(0) as isize
        }
        0x161 => w as isize,
        // CB_SETMINVISIBLE
        0x1701 => {
            let each = with(list, |l| l.height).unwrap_or(16);
            combo(h, |c| c.drop = (w.min(100) as i32) * each + 2);
            1
        }
        // SAFETY: contrato da mensagem: COMBOBOXINFO.
        0x164 => unsafe { GetComboBoxInfo(h, l as *mut u8) as isize },
        _ => common(h, m, w, l),
    }
}

/// COMBOBOXINFO: áreas do campo e do botão, estado e as três janelas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetComboBoxInfo(h: Hwnd, out: *mut u8) -> i32 {
    if !is_combo(h) {
        return fail(INVALID_WINDOW);
    }
    let (edit, list, _) = parts(h);
    let r = client(h);
    let button = Rect { l: r.r - BUTTON - 1, t: 1, r: r.r - 1, b: r.b - 1 };
    // SAFETY: contrato da função.
    unsafe {
        out.add(4).cast::<[Rect; 2]>().write([Rect { l: 3, t: 3, r: button.l, b: r.b - 3 }, button]);
        out.add(36).cast::<u32>().write(0);
        out.add(40).cast::<[Hwnd; 3]>().write([h, edit, list]);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetListBoxInfo(h: Hwnd) -> u32 {
    let area = client(h);
    with(h, |l| if style(h) & lbs::COLUMNS != 0 { l.rows(&area) as u32 } else { l.items.len() as u32 }).unwrap_or(0)
}
