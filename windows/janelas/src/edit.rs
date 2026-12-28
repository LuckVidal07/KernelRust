//! Caixa de texto, de uma ou de várias linhas.

use crate::controls::{Control, background, color, common, notify, painting, repaint, style};
use crate::text::Font;
use crate::types::*;
use crate::*;

/// Uma linha da tela: uma do texto ou, com quebra automática, parte de uma.
#[derive(Clone, Copy)]
struct Row {
    start: usize,
    /// Sem o LF.
    end: usize,
    width: i32,
}
/// A última mudança, que se pode desfazer (e desfazer de novo a refaz).
struct Undo {
    at: usize,
    removed: Vec<u16>,
    added: usize,
    /// Letras digitadas em seguida contam como uma mudança só.
    typing: bool,
}

pub struct Edit {
    /// As linhas são separadas só por LF; quem lê recebe CR LF.
    text: Vec<u16>,
    /// Nunca vazia, em ordem.
    rows: Vec<Row>,
    /// Cursor e o outro lado da seleção.
    at: usize,
    anchor: usize,
    /// Primeira linha à vista, e quantos pontos já rolaram para o lado.
    top: usize,
    left: i32,
    /// Coluna, em pontos, que as setas para cima e para baixo tentam manter.
    column: Option<i32>,
    limit: usize,
    password: u16,
    modified: bool,
    undo: Option<Undo>,
    margins: (i32, i32),
    /// EM_SETRECT.
    area: Option<Rect>,
    /// EM_SETTABSTOPS, em quartos da largura média.
    tabs: Vec<i32>,
}

const LF: u16 = 10;
const CR: u16 = 13;
const TAB: u16 = 9;
const MARGIN: i32 = 2;

mod es {
    pub const MULTILINE: u32 = 4;
    pub const UPPERCASE: u32 = 8;
    pub const LOWERCASE: u32 = 0x10;
    pub const PASSWORD: u32 = 0x20;
    pub const AUTO_SCROLL: u32 = 0x80;
    pub const KEEP_SELECTION: u32 = 0x100;
    pub const READ_ONLY: u32 = 0x800;
    pub const WANT_RETURN: u32 = 0x1000;
    pub const NUMBER: u32 = 0x2000;
}
const CHANGE: usize = 0x300;
const UPDATE: usize = 0x400;

/// O que é preciso para medir o texto de uma caixa.
struct Pen<'a> {
    s: &'a mut State,
    font: Font,
    client: Rect,
    style: u32,
}
impl Pen<'_> {
    fn multiline(&self) -> bool {
        self.style & es::MULTILINE != 0
    }
    fn wraps(&self) -> bool {
        self.multiline() && self.style & (es::AUTO_SCROLL | ws::HSCROLL) == 0
    }
}

impl Edit {
    fn area(&self, pen: &Pen) -> Rect {
        let c = pen.client;
        if let Some(a) = self.area.filter(|_| pen.multiline()) {
            return a;
        }
        let top = if pen.multiline() { 1 } else { ((c.h() - pen.font.h()) / 2).max(0) };
        Rect { l: self.margins.0, t: top, r: (c.r - self.margins.1).max(self.margins.0 + 1), b: c.b }
    }
    /// Linhas inteiras que cabem.
    fn page(&self, pen: &Pen) -> usize {
        (self.area(pen).h() / pen.font.h().max(1)).max(1) as usize
    }
    fn widths(&self, pen: &mut Pen, a: usize, b: usize) -> Vec<i32> {
        if self.password != 0 {
            return pen.s.advances(&pen.font, &alloc::vec![self.password; b - a]);
        }
        pen.s.advances(&pen.font, &self.text[a..b])
    }
    /// Onde fica o que vem depois de um caractere que está em `x`.
    fn after(&self, pen: &Pen, c: u16, x: i32, width: i32) -> i32 {
        if c != TAB || self.password != 0 {
            return sane(x + width);
        }
        let each = pen.font.w().max(1);
        let stop = |t: i32| (t.saturating_mul(each) / 4).max(1);
        match self.tabs[..] {
            [] => (x / (each * 8) + 1) * each * 8,
            [one] => (x / stop(one) + 1) * stop(one),
            _ => self.tabs.iter().map(|&t| stop(t)).find(|&t| t > x).unwrap_or(sane(x + each)),
        }
    }
    /// Lugar de cada caractere de uma linha, e do fim dela.
    fn columns(&self, pen: &mut Pen, row: Row) -> Vec<i32> {
        let widths = self.widths(pen, row.start, row.end);
        let mut x = 0;
        let mut out = alloc::vec![0];
        for (&c, w) in self.text[row.start..row.end].iter().zip(widths) {
            x = self.after(pen, c, x, w);
            out.push(x);
        }
        out
    }
    /// Reparte em linhas um parágrafo, sem o LF do fim.
    fn split(&self, pen: &mut Pen, a: usize, b: usize, out: &mut Vec<Row>) {
        let widths = self.widths(pen, a, b);
        let limit = if pen.wraps() { self.area(pen).w().max(1) } else { i32::MAX };
        let (mut start, mut x) = (a, 0);
        // Depois do último espaço, e a largura até ele.
        let mut space = None;
        let mut i = a;
        while i < b {
            let c = self.text[i];
            let next = self.after(pen, c, x, widths[i - a]);
            // Os espaços do fim podem passar da borda.
            if next > limit && c != 32 && c != TAB && i > start {
                let (end, width) = space.take().unwrap_or((i, x));
                out.push(Row { start, end, width });
                (start, i, x) = (end, end, 0);
                continue;
            }
            (x, i) = (next, i + 1);
            if c == 32 || c == TAB {
                space = Some((i, x));
            }
        }
        out.push(Row { start, end: b, width: x });
    }
    /// Refaz as linhas depois de trocar `removed` caracteres por `added` em `at`.
    fn arrange(&mut self, pen: &mut Pen, at: usize, removed: usize, added: usize) {
        let mut first = self.row_of(at);
        while first > 0 && self.text[self.rows[first].start - 1] != LF {
            first -= 1;
        }
        let mut start = self.rows[first].start;
        let changed = at + added;
        let end = self.text[changed..].iter().position(|&c| c == LF).map_or(self.text.len(), |i| changed + i);
        let last = self.rows.partition_point(|r| r.start <= end - added + removed);
        let mut new = Vec::new();
        loop {
            let stop = self.text[start..end].iter().position(|&c| c == LF).map_or(end, |i| start + i);
            self.split(pen, start, stop, &mut new);
            if stop == end {
                break;
            }
            start = stop + 1;
        }
        for r in &mut self.rows[last..] {
            (r.start, r.end) = (r.start - removed + added, r.end - removed + added);
        }
        self.rows.splice(first..last, new);
    }
    fn arrange_all(&mut self, pen: &mut Pen) {
        self.rows = alloc::vec![Row { start: 0, end: 0, width: 0 }];
        self.arrange(pen, 0, 0, self.text.len());
    }

    fn row_of(&self, at: usize) -> usize {
        self.rows.partition_point(|r| r.start <= at).max(1) - 1
    }
    fn x_of(&self, pen: &mut Pen, at: usize) -> i32 {
        let row = self.rows[self.row_of(at)];
        self.columns(pen, row)[at.min(row.end) - row.start]
    }
    /// Posição mais próxima de `x` em uma linha.
    fn near(&self, pen: &mut Pen, row: usize, x: i32) -> usize {
        let r = self.rows[row];
        let columns = self.columns(pen, r);
        let i = columns.windows(2).position(|c| x < (c[0] + c[1]) / 2).unwrap_or(r.end - r.start);
        self.whole((r.start + i).min(self.row_end(row)), false)
    }
    /// Fim de uma linha. Numa quebra automática, o fim já é o começo da próxima.
    fn row_end(&self, row: usize) -> usize {
        let r = self.rows[row];
        let continues = self.rows.get(row + 1).is_some_and(|n| n.start == r.end);
        if continues { r.end.saturating_sub(1).max(r.start) } else { r.end }
    }
    /// Nunca para no meio de um caractere que ocupa duas posições.
    fn whole(&self, at: usize, forward: bool) -> usize {
        let is = |i: usize, first: u16| self.text.get(i).is_some_and(|c| c & 0xfc00 == first);
        if at > 0 && is(at, 0xdc00) && is(at - 1, 0xd800) {
            if forward { at + 1 } else { at - 1 }
        } else {
            at.min(self.text.len())
        }
    }
    fn selection(&self) -> (usize, usize) {
        (self.at.min(self.anchor), self.at.max(self.anchor))
    }
    fn go(&mut self, to: usize, keep: bool) {
        self.at = to.min(self.text.len());
        self.column = None;
        if !keep {
            self.anchor = self.at;
        }
    }
    fn vertical(&mut self, pen: &mut Pen, rows: isize, keep: bool) {
        let x = self.column.unwrap_or_else(|| self.x_of(pen, self.at));
        let to = self.row_of(self.at).saturating_add_signed(rows).min(self.rows.len() - 1);
        let at = self.near(pen, to, x);
        self.go(at, keep);
        self.column = Some(x);
    }
    fn word(&self, forward: bool) -> usize {
        let part = |c: u16| c > 32 && c != LF;
        let mut i = self.at;
        if forward {
            while i < self.text.len() && part(self.text[i]) {
                i += 1;
            }
            while i < self.text.len() && !part(self.text[i]) {
                i += 1;
            }
        } else {
            while i > 0 && !part(self.text[i - 1]) {
                i -= 1;
            }
            while i > 0 && part(self.text[i - 1]) {
                i -= 1;
            }
        }
        i
    }
    /// Troca um trecho e devolve o que havia nele.
    fn swap(&mut self, pen: &mut Pen, a: usize, b: usize, new: &[u16]) -> Vec<u16> {
        let old: Vec<u16> = self.text.splice(a..b, new.iter().copied()).collect();
        self.arrange(pen, a, b - a, new.len());
        self.go(a + new.len(), false);
        self.modified = true;
        old
    }
    /// Troca a seleção por um texto, até o limite.
    fn replace(&mut self, pen: &mut Pen, new: &[u16], typing: bool) {
        let (a, b) = self.selection();
        let room = self.limit.saturating_sub(self.text.len() - (b - a));
        let new = &new[..new.len().min(room)];
        if a == b && new.is_empty() {
            return;
        }
        let removed = self.swap(pen, a, b, new);
        if let Some(u) = &mut self.undo
            && (typing && u.typing && removed.is_empty() && u.at + u.added == a)
        {
            u.added += new.len();
            return;
        }
        self.undo = Some(Undo { at: a, removed, added: new.len(), typing });
    }
    fn undo(&mut self, pen: &mut Pen) -> bool {
        let Some(u) = self.undo.take() else { return false };
        let old = self.swap(pen, u.at, u.at + u.added, &u.removed);
        self.anchor = u.at;
        self.undo = Some(Undo { at: u.at, removed: old, added: u.removed.len(), typing: false });
        true
    }
    /// Rola o que for preciso para o cursor aparecer.
    fn follow(&mut self, pen: &mut Pen) {
        let row = self.row_of(self.at);
        self.top = self.top.clamp((row + 1).saturating_sub(self.page(pen)), row);
        let wide = self.area(pen).w();
        let x = self.x_of(pen, self.at);
        if pen.wraps() || self.rows[row].width < wide && !pen.multiline() {
            self.left = 0;
        } else if x < self.left {
            self.left = (x - wide / 4).max(0);
        } else if x >= self.left + wide {
            self.left = x - wide * 3 / 4;
        }
    }
    /// Quanto uma linha se afasta da borda, pelo alinhamento e pelo que já rolou.
    fn shift(&self, pen: &Pen, row: Row) -> i32 {
        let room = (self.area(pen).w() - row.width - 1).max(0);
        match pen.style & 3 {
            1 => room / 2 - self.left,
            2 => room - self.left,
            _ => -self.left,
        }
    }
    fn hit(&self, pen: &mut Pen, x: i32, y: i32) -> usize {
        let area = self.area(pen);
        let down = if pen.multiline() { (y - area.t).div_euclid(pen.font.h().max(1)) } else { 0 };
        let row = self.top.saturating_add_signed(down as isize).min(self.rows.len() - 1);
        let shift = self.shift(pen, self.rows[row]);
        self.near(pen, row, x - area.l - shift)
    }

    fn outside(&self, a: usize, b: usize) -> Vec<u16> {
        let each = self.text[a..b].iter();
        each.flat_map(|&c| if c == LF { [Some(CR), Some(LF)] } else { [Some(c), None] }).flatten().collect()
    }
    /// Posição para o programa, que conta CR LF como dois.
    fn to_outside(&self, at: usize) -> usize {
        at + self.text[..at.min(self.text.len())].iter().filter(|&&c| c == LF).count()
    }
    fn to_inside(&self, at: usize) -> usize {
        let mut left = at;
        for (i, &c) in self.text.iter().enumerate() {
            let n = if c == LF { 2 } else { 1 };
            if left < n {
                return i;
            }
            left -= n;
        }
        self.text.len()
    }
}
/// Tira os CR de um texto do programa.
fn clean(text: &[u16], multiline: bool) -> Vec<u16> {
    let kept = text.iter().copied().filter(|&c| c != CR);
    if multiline { kept.collect() } else { kept.take_while(|&c| c != LF).collect() }
}

fn with<R>(h: Hwnd, f: impl FnOnce(&mut Edit, &mut Pen) -> R) -> Option<R> {
    let mut s = state();
    let w = s.windows.get_mut(&h)?;
    let (style, font, client) = (w.style, w.font, Rect::sized(0, 0, w.inner.w(), w.inner.h()));
    // Sai do lugar enquanto se mede o texto, com a trava presa.
    let mut e = match core::mem::replace(&mut w.control, Control::None) {
        Control::Edit(e) => e,
        _ => Edit {
            text: Vec::new(),
            rows: alloc::vec![Row { start: 0, end: 0, width: 0 }],
            at: 0,
            anchor: 0,
            top: 0,
            left: 0,
            column: None,
            limit: 30_000,
            password: if style & es::PASSWORD != 0 { u16::from(b'*') } else { 0 },
            modified: false,
            undo: None,
            margins: (MARGIN, MARGIN),
            area: None,
            tabs: Vec::new(),
        },
    };
    let font = s.font(font);
    let r = f(&mut e, &mut Pen { s: &mut s, font, client, style });
    s.windows.get_mut(&h)?.control = Control::Edit(e);
    Some(r)
}

/// Conta às barras de rolagem o que está à vista.
fn update_bars(h: Hwnd) {
    let Some((v, across, style)) = with(h, |e, pen| {
        let page = e.page(pen);
        e.top = e.top.min(e.rows.len().saturating_sub(1));
        let widest = e.rows.iter().map(|r| r.width).max().unwrap_or(0);
        let v = [e.rows.len().max(page) as i32 - 1, page as i32, e.top as i32];
        (v, [widest, e.area(pen).w(), e.left], pen.style)
    }) else {
        return;
    };
    for (which, flag, [max, page, pos]) in [(1, ws::VSCROLL, v), (0, ws::HSCROLL, across)] {
        if style & flag != 0 {
            // Com SIF_DISABLENOSCROLL: a barra fica, apagada, quando tudo cabe.
            let info = [28, 0xf, 0, max, page, pos, 0];
            // SAFETY: SCROLLINFO local.
            unsafe { scroll::SetScrollInfo(h, which, info.as_ptr().cast(), 1) };
        }
    }
}
/// Depois de uma mudança: rola, redesenha e avisa.
fn changed(h: Hwnd, text: bool) {
    with(h, |e, pen| e.follow(pen));
    update_bars(h);
    if text {
        notify(h, UPDATE);
    }
    repaint(h);
    if text {
        notify(h, CHANGE);
    }
}
/// Rola sem mexer no cursor.
fn scroll_to(h: Hwnd, top: i32, left: i32) {
    with(h, |e, pen| {
        let widest = e.rows.iter().map(|r| r.width).max().unwrap_or(0);
        e.top = (top.max(0) as usize).min(e.rows.len().saturating_sub(e.page(pen)));
        e.left = left.min(widest + 1 - e.area(pen).w()).max(0);
    });
    update_bars(h);
    repaint(h);
}

fn paint(h: Hwnd) {
    struct Line {
        text: Vec<u16>,
        columns: Vec<i32>,
        x: i32,
        y: i32,
        marked: (usize, usize),
        caret: Option<usize>,
    }
    let style = style(h);
    let focused = state().mine().focus == h;
    painting(h, |dc, r| {
        let quiet = style & (ws::DISABLED | es::READ_ONLY) != 0;
        let brush = background(h, dc, if quiet { wm::CTLCOLORSTATIC } else { wm::CTLCOLOREDIT });
        // SAFETY: variável local.
        unsafe { draw::FillRect(dc, &r, brush) };
        if style & ws::DISABLED != 0 {
            gdi::SetTextColor(dc, gdi::GetSysColor(17));
        }
        gdi::SetBkMode(dc, 1);
        let ink = gdi::GetTextColor(dc);
        let Some((lines, tall)) = with(h, |e, pen| {
            let (a, b) = if focused || style & es::KEEP_SELECTION != 0 { e.selection() } else { (0, 0) };
            let area = e.area(pen);
            let tall = pen.font.h();
            let caret = e.row_of(e.at);
            let mut lines = Vec::new();
            for i in e.top..(e.top + e.page(pen) + 1).min(e.rows.len()) {
                let row = e.rows[i];
                let mut text = e.text[row.start..row.end].to_vec();
                if e.password != 0 {
                    text.fill(e.password);
                }
                lines.push(Line {
                    text,
                    columns: e.columns(pen, row),
                    x: area.l + e.shift(pen, row),
                    y: area.t + (i - e.top) as i32 * tall,
                    marked: (a.clamp(row.start, row.end) - row.start, b.clamp(row.start, row.end) - row.start),
                    caret: (focused && i == caret).then(|| e.at.min(row.end) - row.start),
                });
            }
            (lines, tall)
        }) else {
            return;
        };
        for l in lines {
            let (a, b) = l.marked;
            let x = |i: usize| l.x + l.columns[i];
            if a < b {
                color(dc, &Rect { l: x(a), r: x(b), t: l.y, b: l.y + tall }, 0x00_78d7);
            }
            for (from, to, c) in [(0, a, ink), (a, b, 0xff_ffff), (b, l.text.len(), ink)] {
                gdi::SetTextColor(dc, c);
                let mut at = from;
                for part in l.text[from..to].split(|&c| c == TAB) {
                    // Só o que aparece, e aos poucos: uma linha pode ser enorme.
                    for (i, piece) in part.chunks(256).enumerate() {
                        let first = at + i * 256;
                        if x(first) < r.r && x(first + piece.len()) > r.l {
                            // SAFETY: parte de um texto local.
                            unsafe { text::TextOutW(dc, x(first), l.y, piece.as_ptr(), piece.len() as i32) };
                        }
                    }
                    at += part.len() + 1;
                }
            }
            if let Some(i) = l.caret {
                color(dc, &Rect::sized(x(i), l.y, 1, tall), 0);
            }
        }
        gdi::SetTextColor(dc, ink);
    });
}

fn key(h: Hwnd, vk: u8) -> bool {
    const INSERT: u8 = 0x2d;
    let held = |k: u8| misc::GetKeyState(k.into()) < 0;
    let (shift, control) = (held(vk::SHIFT), held(vk::CONTROL));
    let read_only = style(h) & es::READ_ONLY != 0;
    let whole = match vk {
        INSERT if control => wm::COPY,
        INSERT if shift => wm::PASTE,
        vk::DELETE if shift => wm::CUT,
        _ => 0,
    };
    if whole != 0 {
        send::send(h, whole, 0, 0);
        return true;
    }
    let edited = with(h, |e, pen| {
        let (a, b) = e.selection();
        let page = e.page(pen) as isize;
        let row = e.row_of(e.at);
        let to = match vk {
            vk::LEFT if control => e.word(false),
            vk::RIGHT if control => e.word(true),
            vk::LEFT if a != b && !shift => a,
            vk::RIGHT if a != b && !shift => b,
            vk::LEFT => e.whole(e.at.saturating_sub(1), false),
            vk::RIGHT => e.whole(e.at + 1, true),
            vk::UP | vk::DOWN | vk::PRIOR | vk::NEXT => {
                if pen.multiline() {
                    let by = match vk {
                        vk::UP => -1,
                        vk::DOWN => 1,
                        vk::PRIOR => -page,
                        _ => page,
                    };
                    e.vertical(pen, by, shift);
                }
                return Some(false);
            }
            vk::HOME if control => 0,
            vk::END if control => e.text.len(),
            vk::HOME => e.rows[row].start,
            vk::END => e.row_end(row),
            vk::DELETE if !read_only => {
                if a == b {
                    e.anchor = if control { e.word(true) } else { e.whole(e.at + 1, true) }.min(e.text.len());
                }
                let some = e.at != e.anchor;
                e.replace(pen, &[], false);
                return Some(some);
            }
            _ => return None,
        };
        e.go(to, shift);
        Some(false)
    });
    match edited.flatten() {
        Some(text) => {
            changed(h, text);
            true
        }
        None => false,
    }
}

fn typed(h: Hwnd, c: u16) {
    const COPY: u16 = 3;
    const PASTE: u16 = 0x16;
    const CUT: u16 = 0x18;
    const UNDO: u16 = 0x1a;
    const ALL: u16 = 1;
    const WORD_BACK: u16 = 127;
    let style = style(h);
    let insert = |c: u16| {
        with(h, |e, pen| e.replace(pen, &[c], true));
        changed(h, true);
    };
    match c {
        COPY => _ = send::send(h, wm::COPY, 0, 0),
        PASTE => _ = send::send(h, wm::PASTE, 0, 0),
        CUT => _ = send::send(h, wm::CUT, 0, 0),
        UNDO => _ = send::send(h, wm::UNDO, 0, 0),
        ALL => _ = send::send(h, 0xb1, 0, -1),
        _ if style & es::READ_ONLY != 0 => {}
        8 | WORD_BACK => {
            let some = with(h, |e, pen| {
                if e.at == e.anchor {
                    e.anchor = if c == 8 { e.whole(e.at.saturating_sub(1), false) } else { e.word(false) };
                }
                let some = e.at != e.anchor;
                e.replace(pen, &[], false);
                some
            });
            changed(h, some == Some(true));
        }
        CR | LF if style & es::MULTILINE != 0 => insert(LF),
        TAB if style & es::MULTILINE != 0 => insert(TAB),
        0..32 => {}
        c if style & es::NUMBER != 0 && !(48..58).contains(&c) => {}
        c => insert(match char::from_u32(c.into()) {
            Some(l) if style & es::UPPERCASE != 0 => l.to_uppercase().next().map_or(c, |l| l as u16),
            Some(l) if style & es::LOWERCASE != 0 => l.to_lowercase().next().map_or(c, |l| l as u16),
            _ => c,
        }),
    }
}

/// O menu do botão direito.
fn context(h: Hwnd, l: isize) {
    const GRAYED: u32 = 1;
    const SEPARATOR: u32 = 0x800;
    const RETURN: u32 = 0x100;
    const ALL: usize = 0xb1;
    let Some((some, hidden, undo, any, caret)) = with(h, |e, pen| {
        let (a, b) = e.selection();
        let y = e.row_of(e.at).saturating_sub(e.top) as i32 * pen.font.h();
        let caret = Point { x: e.x_of(pen, e.at) - e.left, y: y + pen.font.h() };
        (a != b, e.password != 0, e.undo.is_some(), !e.text.is_empty(), caret)
    }) else {
        return;
    };
    let writes = style(h) & (es::READ_ONLY | ws::DISABLED) == 0;
    let menu = menu::CreatePopupMenu();
    for (name, id, on) in [
        ("&Desfazer", wm::UNDO as usize, undo && writes),
        ("", 0, true),
        ("Recor&tar", wm::CUT as usize, some && writes && !hidden),
        ("&Copiar", wm::COPY as usize, some && !hidden),
        ("C&olar", wm::PASTE as usize, writes && !misc::paste_text().is_empty()),
        ("E&xcluir", wm::CLEAR as usize, some && writes),
        ("", 0, true),
        ("&Selecionar tudo", ALL, any),
    ] {
        let text = ended(&name.encode_utf16().collect::<Vec<_>>());
        let flags = if on { 0 } else { GRAYED } | if id == 0 { SEPARATOR } else { 0 };
        // SAFETY: texto local, terminado em zero.
        unsafe { menu::AppendMenuW(menu, flags, id, text.as_ptr() as usize) };
    }
    window::SetFocus(h);
    let at = if l == -1 {
        let o = state().client_origin(h);
        Point { x: o.x + caret.x, y: o.y + caret.y }
    } else {
        Point { x: low(l), y: high(l) }
    };
    let choice = menu::TrackPopupMenu(menu, RETURN, at.x, at.y, 0, h, 0);
    menu::DestroyMenu(menu);
    match choice as usize {
        0 => {}
        ALL => _ = send::send(h, ALL as u32, 0, -1),
        m => _ = send::send(h, m as u32, 0, 0),
    }
}

pub extern "system" fn edit(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let multiline = style(h) & es::MULTILINE != 0;
    // SAFETY: nas mensagens que o usam, `l` aponta para um texto em UTF-16.
    let text = || clean(unsafe { apoio::wstr(l as *const u16) }, multiline);
    match m {
        wm::CREATE => {
            let start = state().windows.get(&h).map(|w| w.title.clone()).unwrap_or_default();
            with(h, |e, pen| {
                e.text = clean(&start, multiline);
                e.arrange_all(pen);
            });
            update_bars(h);
            0
        }
        wm::PAINT => {
            paint(h);
            0
        }
        wm::SETTEXT => {
            let new = text();
            with(h, |e, pen| {
                e.text = new;
                (e.at, e.anchor, e.top, e.left, e.modified) = (0, 0, 0, 0, false);
                (e.undo, e.column) = (None, None);
                e.arrange_all(pen);
            });
            // Uma caixa de várias linhas não avisa quando é o programa que muda o texto.
            changed(h, !multiline);
            1
        }
        wm::GETTEXT => {
            let t = with(h, |e, _| e.outside(0, e.text.len())).unwrap_or_default();
            // SAFETY: área com `w` caracteres.
            unsafe { copy(&t, l as *mut u16, w.min(i32::MAX as usize) as i32) as isize }
        }
        wm::GETTEXTLENGTH => with(h, |e, _| e.to_outside(e.text.len())).unwrap_or(0) as isize,
        wm::CHAR => {
            typed(h, w as u16);
            0
        }
        // No campo de uma caixa de escolha, estas teclas são da lista.
        wm::KEYDOWN | wm::SYSKEYDOWN if belongs_to_list(h, m, w as u8) => send::send(window::GetParent(h), m, w, l),
        wm::KEYDOWN => {
            if !key(h, w as u8) {
                return common(h, m, w, l);
            }
            0
        }
        wm::LBUTTONDOWN => {
            window::SetFocus(h);
            window::SetCapture(h);
            with(h, |e, pen| {
                let to = e.hit(pen, low(l), high(l));
                e.go(to, w & 4 != 0);
            });
            changed(h, false);
            0
        }
        wm::LBUTTONDBLCLK => {
            with(h, |e, _| {
                let end = e.word(true);
                e.go(end, false);
                e.anchor = e.word(false);
            });
            changed(h, false);
            0
        }
        wm::MOUSEMOVE if window::GetCapture() == h => {
            with(h, |e, pen| {
                let to = e.hit(pen, low(l), high(l));
                e.go(to, true);
            });
            changed(h, false);
            0
        }
        wm::LBUTTONUP => {
            if window::GetCapture() == h {
                window::ReleaseCapture();
            }
            0
        }
        wm::MOUSEWHEEL if multiline => {
            let by = i32::from((w >> 16) as i16) / 40;
            let (top, left) = with(h, |e, _| (e.top as i32, e.left)).unwrap_or_default();
            scroll_to(h, top - by, left);
            0
        }
        wm::VSCROLL | wm::HSCROLL => {
            let (top, left, page, wide, each) =
                with(h, |e, pen| (e.top as i32, e.left, e.page(pen) as i32, e.area(pen).w(), pen.font.w()))
                    .unwrap_or_default();
            if m == wm::VSCROLL {
                scroll_to(h, lists::scrolled(h, 1, w, top, 1, page), left);
                notify(h, 0x602);
            } else {
                scroll_to(h, top, lists::scrolled(h, 0, w, left, each, wide));
                notify(h, 0x601);
            }
            0
        }
        wm::SIZE => {
            with(h, |e, pen| {
                e.area = None;
                if pen.wraps() {
                    e.arrange_all(pen);
                }
            });
            update_bars(h);
            repaint(h);
            0
        }
        wm::SETFONT => {
            common(h, m, w, l);
            with(h, |e, pen| e.arrange_all(pen));
            changed(h, false);
            0
        }
        wm::CONTEXTMENU => {
            context(h, l);
            0
        }
        wm::SETFOCUS => {
            repaint(h);
            notify(h, 0x100);
            0
        }
        wm::KILLFOCUS => {
            repaint(h);
            notify(h, 0x200);
            0
        }
        // Setas e caracteres, e a tecla Enter e o Tab só nas de várias linhas.
        wm::GETDLGCODE => {
            // SAFETY: contrato da mensagem: `l` é a mensagem que se quer tratar, ou nulo.
            let is_return = l != 0 && unsafe { &*(l as *const Msg) }.w == vk::RETURN.into();
            let wants = is_return && multiline && style(h) & es::WANT_RETURN != 0;
            let lists =
                w != 0 && matches!(w as u8, vk::RETURN | vk::ESCAPE) && belongs_to_list(h, wm::KEYDOWN, w as u8);
            // DLGC_WANTARROWS, WANTCHARS e HASSETSEL; o Tab, nas de várias linhas fora de um diálogo.
            0x89 | if wants || lists { 4 } else { 0 }
        }
        wm::COPY | wm::CUT => {
            let part = with(h, |e, _| {
                let (a, b) = e.selection();
                if e.password != 0 { Vec::new() } else { e.outside(a, b) }
            });
            let part = part.unwrap_or_default();
            if !part.is_empty() {
                misc::copy_text(&part);
                if m == wm::CUT && style(h) & es::READ_ONLY == 0 {
                    with(h, |e, pen| e.replace(pen, &[], false));
                    changed(h, true);
                }
            }
            0
        }
        wm::PASTE => {
            if style(h) & es::READ_ONLY == 0 {
                let t = clean(&misc::paste_text(), multiline);
                with(h, |e, pen| e.replace(pen, &t, false));
                changed(h, true);
            }
            0
        }
        wm::CLEAR => {
            with(h, |e, pen| e.replace(pen, &[], false));
            changed(h, true);
            0
        }
        // EM_UNDO, e o que ele pode desfazer
        wm::UNDO | 0xc7 => {
            let done = with(h, |e, pen| e.undo(pen)) == Some(true);
            if done {
                changed(h, true);
            }
            done.into()
        }
        0xc6 => with(h, |e, _| e.undo.is_some()).unwrap_or(false).into(),
        0xcd => {
            with(h, |e, _| e.undo = None);
            0
        }
        // EM_GETSEL
        0xb0 => {
            let (a, b) = with(h, |e, _| {
                let (a, b) = e.selection();
                (e.to_outside(a), e.to_outside(b))
            })
            .unwrap_or_default();
            for (p, v) in [(w as *mut u32, a), (l as *mut u32, b)] {
                if !p.is_null() {
                    // SAFETY: o programa dá onde gravar, ou nulo.
                    unsafe { p.write(v as u32) };
                }
            }
            pack(a.min(0xffff) as i32, b.min(0xffff) as i32)
        }
        // EM_SETSEL
        0xb1 => {
            with(h, |e, _| {
                e.column = None;
                let place = |e: &Edit, v: i32| if v < 0 { e.text.len() } else { e.to_inside(v as usize) };
                if w as i32 == -1 {
                    e.anchor = e.at;
                } else {
                    e.anchor = place(e, w as i32);
                    e.at = place(e, l as i32);
                }
            });
            repaint(h);
            0
        }
        // EM_GETRECT e EM_SETRECT
        0xb2 => {
            let r = with(h, |e, pen| e.area(pen)).unwrap_or(Rect::EMPTY);
            // SAFETY: contrato da mensagem.
            unsafe { (l as *mut Rect).write(r) };
            0
        }
        0xb3 | 0xb4 => {
            // SAFETY: contrato da mensagem: um retângulo, ou nulo para voltar ao normal.
            let new = unsafe { (l as *const Rect).as_ref() }.map(|r| Rect::new(r.l, r.t, r.r, r.b));
            with(h, |e, pen| {
                e.area = new;
                e.arrange_all(pen);
            });
            update_bars(h);
            if m == 0xb3 {
                repaint(h);
            }
            0
        }
        // EM_SCROLL e EM_LINESCROLL
        0xb5 => {
            let place = || with(h, |e, pen| (e.top as i32, e.left, e.page(pen) as i32)).unwrap_or_default();
            let (top, left, page) = place();
            scroll_to(h, lists::scrolled(h, 1, w & 3, top, 1, page), left);
            1 << 16 | (place().0 - top) as isize & 0xffff
        }
        0xb6 => {
            let (top, left, each) = with(h, |e, pen| (e.top as i32, e.left, pen.font.w())).unwrap_or_default();
            scroll_to(h, top.saturating_add(l as i32), left.saturating_add((w as i32).saturating_mul(each)));
            1
        }
        0xb7 => {
            changed(h, false);
            0
        }
        0xb8 => with(h, |e, _| e.modified).unwrap_or(false).into(),
        0xb9 => {
            with(h, |e, _| e.modified = w != 0);
            0
        }
        0xba => with(h, |e, _| e.rows.len()).unwrap_or(1) as isize,
        // EM_LINEINDEX
        0xbb => with(h, |e, _| {
            let line = if w as i32 == -1 { e.row_of(e.at) } else { w };
            e.rows.get(line).map_or(-1, |r| e.to_outside(r.start) as isize)
        })
        .unwrap_or(-1),
        // EM_LINELENGTH
        0xc1 => with(h, |e, _| {
            let r = e.rows[e.row_of(if w as i32 == -1 { e.at } else { e.to_inside(w) })];
            (r.end - r.start) as isize
        })
        .unwrap_or(0),
        // EM_REPLACESEL
        0xc2 => {
            let t = text();
            with(h, |e, pen| {
                e.replace(pen, &t, false);
                if w == 0 {
                    e.undo = None;
                }
            });
            changed(h, true);
            0
        }
        // EM_GETLINE: a primeira unidade da área diz quantas cabem.
        0xc4 => {
            let line = with(h, |e, _| e.rows.get(w).map(|r| e.text[r.start..r.end].to_vec()));
            let line = line.flatten().unwrap_or_default();
            // SAFETY: contrato da mensagem.
            unsafe {
                let out = l as *mut u16;
                let n = line.len().min(out.read().into());
                out.copy_from_nonoverlapping(line.as_ptr(), n);
                n as isize
            }
        }
        // EM_SETLIMITTEXT
        0xc5 => {
            with(h, |e, _| e.limit = if w == 0 { 1 << 24 } else { w.min(1 << 24) });
            0
        }
        0xd5 => with(h, |e, _| e.limit).unwrap_or(0) as isize,
        0xc9 => with(h, |e, _| e.row_of(if w as i32 == -1 { e.selection().0 } else { e.to_inside(w) })).unwrap_or(0)
            as isize,
        0xcc => {
            with(h, |e, pen| {
                e.password = w as u16;
                e.arrange_all(pen);
            });
            repaint(h);
            0
        }
        0xd2 => with(h, |e, _| e.password).unwrap_or(0) as isize,
        0xce => with(h, |e, pen| if pen.multiline() { e.top } else { 0 }).unwrap_or(0) as isize,
        // EM_SETREADONLY
        0xcf => {
            if let Some(x) = state().windows.get_mut(&h) {
                x.style = if w != 0 { x.style | es::READ_ONLY } else { x.style & !es::READ_ONLY };
            }
            repaint(h);
            1
        }
        // EM_SETTABSTOPS
        0xcb => {
            // SAFETY: contrato da mensagem: `w` inteiros.
            let tabs = if l == 0 { &[][..] } else { unsafe { core::slice::from_raw_parts(l as *const i32, w) } };
            with(h, |e, pen| {
                e.tabs = tabs.to_vec();
                e.arrange_all(pen);
            });
            repaint(h);
            1
        }
        // EM_SETMARGINS e EM_GETMARGINS
        0xd3 => {
            with(h, |e, pen| {
                const FROM_FONT: i32 = 0xffff;
                let size = |v: i32| if v == FROM_FONT { MARGIN } else { v };
                if w & 1 != 0 {
                    e.margins.0 = size(l as i32 & 0xffff);
                }
                if w & 2 != 0 {
                    e.margins.1 = size(l as i32 >> 16 & 0xffff);
                }
                e.arrange_all(pen);
            });
            repaint(h);
            0
        }
        0xd4 => with(h, |e, _| pack(e.margins.0, e.margins.1)).unwrap_or(0),
        // EM_POSFROMCHAR e EM_CHARFROMPOS
        0xd6 => with(h, |e, pen| {
            let at = e.to_inside(w);
            if w > e.to_outside(e.text.len()) {
                return -1;
            }
            let (row, area) = (e.row_of(at), e.area(pen));
            let x = area.l + e.shift(pen, e.rows[row]) + e.x_of(pen, at);
            pack(x, area.t + (row as i32 - e.top as i32) * pen.font.h())
        })
        .unwrap_or(-1),
        0xd7 => with(h, |e, pen| {
            let at = e.hit(pen, low(l), high(l));
            pack(e.to_outside(at) as i32, e.row_of(at) as i32)
        })
        .unwrap_or(-1),
        _ => common(h, m, w, l),
    }
}
/// Uma tecla do campo de uma caixa de escolha que mexe na lista dela.
fn belongs_to_list(h: Hwnd, m: u32, key: u8) -> bool {
    const F4: u8 = 0x73;
    let parent = window::GetParent(h);
    match key {
        vk::UP | vk::DOWN => lists::is_combo(parent),
        F4 | vk::PRIOR | vk::NEXT => m == wm::KEYDOWN && lists::is_combo(parent),
        vk::RETURN | vk::ESCAPE => m == wm::KEYDOWN && lists::is_open(parent),
        _ => false,
    }
}
