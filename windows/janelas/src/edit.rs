//! Caixa de texto, de uma ou de várias linhas.

use crate::controls::{Control, background, color, common, notify, painting, repaint, style};
use crate::types::*;
use crate::*;

pub struct Edit {
    /// As linhas são separadas só por LF; quem lê recebe CR LF.
    text: Vec<u16>,
    /// Cursor e o outro lado da seleção.
    at: usize,
    anchor: usize,
    /// Primeira linha e primeira coluna à vista.
    top: usize,
    left: usize,
    limit: usize,
    password: u16,
    modified: bool,
}

const LF: u16 = 10;
const CR: u16 = 13;
const MARGIN: i32 = 2;

mod es {
    pub const MULTILINE: u32 = 4;
    pub const UPPERCASE: u32 = 8;
    pub const PASSWORD: u32 = 0x20;
    pub const READ_ONLY: u32 = 0x800;
    pub const WANT_RETURN: u32 = 0x1000;
    pub const NUMBER: u32 = 0x2000;
}
const CHANGE: usize = 0x300;
const UPDATE: usize = 0x400;

impl Edit {
    fn line_of(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].iter().filter(|&&c| c == LF).count()
    }
    fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let breaks = self.text.iter().enumerate().filter(|(_, c)| **c == LF);
        breaks.map(|(i, _)| i + 1).nth(line - 1).unwrap_or(self.text.len())
    }
    fn line_end(&self, start: usize) -> usize {
        self.text[start..].iter().position(|&c| c == LF).map_or(self.text.len(), |i| start + i)
    }
    fn lines(&self) -> usize {
        self.line_of(self.text.len()) + 1
    }
    fn selection(&self) -> (usize, usize) {
        (self.at.min(self.anchor), self.at.max(self.anchor))
    }
    fn go(&mut self, to: usize, keep: bool) {
        self.at = to.min(self.text.len());
        if !keep {
            self.anchor = self.at;
        }
    }
    fn vertical(&self, lines: isize) -> usize {
        let line = self.line_of(self.at);
        let column = self.at - self.line_start(line);
        let to = line.saturating_add_signed(lines).min(self.lines() - 1);
        let start = self.line_start(to);
        (start + column).min(self.line_end(start))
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
    /// Troca a seleção por um texto, até o limite.
    fn replace(&mut self, new: &[u16]) {
        let (a, b) = self.selection();
        let room = self.limit.saturating_sub(self.text.len() - (b - a));
        let new = &new[..new.len().min(room)];
        self.text.splice(a..b, new.iter().copied());
        self.go(a + new.len(), false);
        self.modified = true;
    }
    /// Rola o que for preciso para o cursor aparecer.
    fn follow(&mut self, columns: usize, rows: usize) {
        let line = self.line_of(self.at);
        let column = self.at - self.line_start(line);
        self.top = self.top.clamp((line + 1).saturating_sub(rows.max(1)), line);
        self.left = self.left.clamp((column + 1).saturating_sub(columns.max(1)), column);
    }
    fn outside(&self) -> Vec<u16> {
        self.text.iter().flat_map(|&c| if c == LF { [Some(CR), Some(LF)] } else { [Some(c), None] }).flatten().collect()
    }
    /// Posição para o programa, que conta CR LF como dois.
    fn to_outside(&self, at: usize) -> usize {
        at + self.line_of(at)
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

fn with<R>(h: Hwnd, f: impl FnOnce(&mut Edit) -> R) -> Option<R> {
    let mut s = state();
    let w = s.windows.get_mut(&h)?;
    if !matches!(w.control, Control::Edit(_)) {
        let password = if w.style & es::PASSWORD != 0 { u16::from(b'*') } else { 0 };
        w.control = Control::Edit(Edit {
            text: Vec::new(),
            at: 0,
            anchor: 0,
            top: 0,
            left: 0,
            limit: 30_000,
            password,
            modified: false,
        });
    }
    match &mut w.control {
        Control::Edit(e) => Some(f(e)),
        _ => None,
    }
}

/// Tamanho da letra e quantas cabem.
fn grid(h: Hwnd) -> (i32, i32, usize, usize) {
    let mut s = state();
    let Some((font, inner)) = s.windows.get(&h).map(|w| (w.font, w.inner)) else { return (8, 16, 1, 1) };
    let f = s.font(font);
    let fits = |space: i32, each: i32| ((space - 2 * MARGIN).max(0) / each).max(1) as usize;
    (f.w(), f.h(), fits(inner.w(), f.w()), fits(inner.h(), f.h()))
}

/// Depois de uma mudança: rola, redesenha e avisa.
fn changed(h: Hwnd, text: bool) {
    let (_, _, columns, rows) = grid(h);
    with(h, |e| e.follow(columns, rows));
    if text {
        notify(h, UPDATE);
    }
    repaint(h);
    if text {
        notify(h, CHANGE);
    }
}

fn paint(h: Hwnd) {
    let style = style(h);
    let focused = state().mine().focus == h;
    let (cw, ch, columns, rows) = grid(h);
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
        let Some((lines, caret)) = with(h, |e| {
            let selection = if focused { e.selection() } else { (0, 0) };
            let mut lines = Vec::new();
            for line in e.top..(e.top + rows + 1).min(e.lines()) {
                let start = e.line_start(line);
                let end = e.line_end(start);
                let from = (start + e.left).min(end);
                let to = (from + columns + 1).min(end);
                let mut text = e.text[from..to].to_vec();
                if e.password != 0 {
                    text.fill(e.password);
                }
                let mark = (selection.0.clamp(from, to) - from, selection.1.clamp(from, to) - from);
                lines.push((text, mark));
            }
            let line = e.line_of(e.at);
            let column = e.at - e.line_start(line);
            (lines, (column as i32 - e.left as i32, line as i32 - e.top as i32))
        }) else {
            return;
        };
        // Uma linha só fica no meio da altura.
        let first = if style & es::MULTILINE != 0 { MARGIN } else { ((r.h() - ch) / 2).max(0) };
        let width = columns as i32;
        for (i, (text, (a, b))) in lines.iter().enumerate() {
            let y = first + i as i32 * ch;
            let shift = match style & 3 {
                1 => (width - text.len() as i32).max(0) / 2 * cw,
                2 => (width - text.len() as i32).max(0) * cw,
                _ => 0,
            };
            let x = |i: usize| MARGIN + shift + i as i32 * cw;
            if a < b {
                color(dc, &Rect { l: x(*a), r: x(*b), t: y, b: y + ch }, 0x00_78d7);
            }
            for (from, to, c) in [(0, *a, ink), (*a, *b, 0xff_ffff), (*b, text.len(), ink)] {
                if from < to {
                    gdi::SetTextColor(dc, c);
                    // SAFETY: parte de um texto local.
                    unsafe { text::TextOutW(dc, x(from), y, text[from..].as_ptr(), (to - from) as i32) };
                }
            }
            if focused && caret.1 == i as i32 {
                color(dc, &Rect::sized(MARGIN + shift + caret.0 * cw, y, 1, ch), 0);
            }
        }
        gdi::SetTextColor(dc, ink);
    });
}

fn key(h: Hwnd, vk: u8) -> bool {
    let held = |k: u8| misc::GetKeyState(k.into()) < 0;
    let (shift, control) = (held(vk::SHIFT), held(vk::CONTROL));
    let read_only = style(h) & es::READ_ONLY != 0;
    let (_, _, _, rows) = grid(h);
    let edited = with(h, |e| {
        let (a, b) = e.selection();
        let to = match vk {
            vk::LEFT if control => e.word(false),
            vk::RIGHT if control => e.word(true),
            vk::LEFT if a != b && !shift => a,
            vk::RIGHT if a != b && !shift => b,
            vk::LEFT => e.at.saturating_sub(1),
            vk::RIGHT => e.at + 1,
            vk::UP => e.vertical(-1),
            vk::DOWN => e.vertical(1),
            vk::PRIOR => e.vertical(-(rows as isize)),
            vk::NEXT => e.vertical(rows as isize),
            vk::HOME if control => 0,
            vk::END if control => e.text.len(),
            vk::HOME => e.line_start(e.line_of(e.at)),
            vk::END => e.line_end(e.line_start(e.line_of(e.at))),
            vk::DELETE if !read_only => {
                if a == b {
                    e.anchor = (e.at + 1).min(e.text.len());
                }
                let some = e.at != e.anchor;
                e.replace(&[]);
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
    const ALL: u16 = 1;
    let style = style(h);
    match c {
        COPY => _ = send::send(h, wm::COPY, 0, 0),
        PASTE => _ = send::send(h, wm::PASTE, 0, 0),
        CUT => _ = send::send(h, wm::CUT, 0, 0),
        ALL => _ = send::send(h, 0xb1, 0, -1),
        _ if style & es::READ_ONLY != 0 => {}
        8 => {
            let some = with(h, |e| {
                if e.at == e.anchor {
                    e.anchor = e.at.saturating_sub(1);
                }
                let some = e.at != e.anchor;
                e.replace(&[]);
                some
            });
            changed(h, some == Some(true));
        }
        CR | LF if style & es::MULTILINE != 0 => {
            with(h, |e| e.replace(&[LF]));
            changed(h, true);
        }
        9 if style & es::MULTILINE != 0 => {
            with(h, |e| e.replace(&[32; 4]));
            changed(h, true);
        }
        0..32 | 127 => {}
        c if style & es::NUMBER != 0 && !(48..58).contains(&c) => {}
        c => {
            let c = if style & es::UPPERCASE != 0 {
                u8::try_from(c).map_or(c, |b| b.to_ascii_uppercase().into())
            } else {
                c
            };
            with(h, |e| e.replace(&[c]));
            changed(h, true);
        }
    }
}

/// Posição do texto sob um ponto.
fn position(h: Hwnd, x: i32, y: i32) -> usize {
    let (cw, ch, columns, _) = grid(h);
    let style = style(h);
    with(h, |e| {
        let row = if style & es::MULTILINE != 0 { (y - MARGIN).div_euclid(ch) } else { 0 };
        let line = e.top.saturating_add_signed(row as isize).min(e.lines() - 1);
        let start = e.line_start(line);
        let end = e.line_end(start);
        let shown = (end - start).saturating_sub(e.left).min(columns) as i32;
        let shift = match style & 3 {
            1 => (columns as i32 - shown) / 2,
            2 => columns as i32 - shown,
            _ => 0,
        };
        let column = (x - MARGIN + cw / 2).div_euclid(cw) - shift;
        (start + e.left).saturating_add_signed(column as isize).clamp(start, end)
    })
    .unwrap_or(0)
}

pub extern "system" fn edit(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let multiline = style(h) & es::MULTILINE != 0;
    // SAFETY: nas mensagens que o usam, `l` aponta para um texto em UTF-16.
    let text = || clean(unsafe { apoio::wstr(l as *const u16) }, multiline);
    match m {
        wm::CREATE => {
            let start = state().windows.get(&h).map(|w| w.title.clone()).unwrap_or_default();
            with(h, |e| e.text = clean(&start, multiline));
            0
        }
        wm::PAINT => {
            paint(h);
            0
        }
        wm::SETTEXT => {
            let new = text();
            with(h, |e| {
                e.text = new;
                (e.at, e.anchor, e.top, e.left, e.modified) = (0, 0, 0, 0, false);
            });
            // Uma caixa de várias linhas não avisa quando é o programa que muda o texto.
            changed(h, !multiline);
            1
        }
        wm::GETTEXT => {
            let t = with(h, |e| e.outside()).unwrap_or_default();
            // SAFETY: área com `w` caracteres.
            unsafe { copy(&t, l as *mut u16, w.min(i32::MAX as usize) as i32) as isize }
        }
        wm::GETTEXTLENGTH => with(h, |e| e.to_outside(e.text.len())).unwrap_or(0) as isize,
        wm::CHAR => {
            typed(h, w as u16);
            0
        }
        wm::KEYDOWN => {
            if !key(h, w as u8) {
                return common(h, m, w, l);
            }
            0
        }
        wm::LBUTTONDOWN => {
            window::SetFocus(h);
            window::SetCapture(h);
            let to = position(h, low(l), high(l));
            with(h, |e| e.go(to, w & 4 != 0));
            changed(h, false);
            0
        }
        wm::LBUTTONDBLCLK => {
            with(h, |e| {
                let end = e.word(true);
                e.go(end, false);
                e.anchor = e.word(false);
            });
            changed(h, false);
            0
        }
        wm::MOUSEMOVE if window::GetCapture() == h => {
            let to = position(h, low(l), high(l));
            with(h, |e| e.go(to, true));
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
            let up = (w >> 16) as i16 > 0;
            with(h, |e| e.top = if up { e.top.saturating_sub(3) } else { (e.top + 3).min(e.lines() - 1) });
            repaint(h);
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
        wm::GETDLGCODE => 0x89 | if multiline && style(h) & es::WANT_RETURN != 0 { 4 } else { 0 },
        wm::COPY | wm::CUT => {
            let part = with(h, |e| {
                let (a, b) = e.selection();
                if e.password != 0 { Vec::new() } else { e.text[a..b].to_vec() }
            });
            let part = part.unwrap_or_default();
            if !part.is_empty() {
                let out: Vec<u16> =
                    part.iter().flat_map(|&c| if c == LF { [CR, LF].to_vec() } else { [c].to_vec() }).collect();
                misc::copy_text(&out);
                if m == wm::CUT && style(h) & es::READ_ONLY == 0 {
                    with(h, |e| e.replace(&[]));
                    changed(h, true);
                }
            }
            0
        }
        wm::PASTE => {
            if style(h) & es::READ_ONLY == 0 {
                let t = clean(&misc::paste_text(), multiline);
                with(h, |e| e.replace(&t));
                changed(h, true);
            }
            0
        }
        wm::CLEAR => {
            with(h, |e| e.replace(&[]));
            changed(h, true);
            0
        }
        // EM_GETSEL
        0xb0 => {
            let (a, b) = with(h, |e| {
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
            with(h, |e| {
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
        0xb7 => {
            changed(h, false);
            0
        }
        0xb8 => with(h, |e| e.modified).unwrap_or(false).into(),
        0xb9 => {
            with(h, |e| e.modified = w != 0);
            0
        }
        0xba => with(h, |e| e.lines()).unwrap_or(1) as isize,
        // EM_LINEINDEX
        0xbb => with(h, |e| {
            let line = if w as i32 == -1 { e.line_of(e.at) } else { w };
            if line < e.lines() { e.to_outside(e.line_start(line)) as isize } else { -1 }
        })
        .unwrap_or(-1),
        // EM_LINELENGTH
        0xc1 => with(h, |e| {
            let start = e.line_start(e.line_of(e.to_inside(w)));
            (e.line_end(start) - start) as isize
        })
        .unwrap_or(0),
        // EM_REPLACESEL
        0xc2 => {
            let t = text();
            with(h, |e| e.replace(&t));
            changed(h, true);
            0
        }
        // EM_GETLINE: a primeira unidade da área diz quantas cabem.
        0xc4 => {
            let line = with(h, |e| {
                let start = e.line_start(w);
                if w < e.lines() { e.text[start..e.line_end(start)].to_vec() } else { Vec::new() }
            })
            .unwrap_or_default();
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
            with(h, |e| e.limit = if w == 0 { 1 << 24 } else { w.min(1 << 24) });
            0
        }
        0xd5 => with(h, |e| e.limit).unwrap_or(0) as isize,
        0xc9 => {
            with(h, |e| if w as i32 == -1 { e.line_of(e.at) } else { e.line_of(e.to_inside(w)) }).unwrap_or(0) as isize
        }
        0xcc => {
            with(h, |e| e.password = w as u16);
            repaint(h);
            0
        }
        0xd2 => with(h, |e| e.password).unwrap_or(0) as isize,
        0xce => with(h, |e| e.top).unwrap_or(0) as isize,
        // EM_SETREADONLY
        0xcf => {
            if let Some(x) = state().windows.get_mut(&h) {
                x.style = if w != 0 { x.style | es::READ_ONLY } else { x.style & !es::READ_ONLY };
            }
            repaint(h);
            1
        }
        _ => common(h, m, w, l),
    }
}
