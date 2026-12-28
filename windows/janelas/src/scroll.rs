//! Barras de rolagem, as das janelas e o controle.

use crate::controls::{color, repaint};
use crate::types::*;
use crate::*;

/// Largura das verticais e altura das horizontais.
pub const SIZE: i32 = 17;
const SMALLEST_THUMB: i32 = 14;

/// Partes, com os números dos avisos que cada uma dá.
const LINE_BACK: u32 = 0;
const LINE_ON: u32 = 1;
const PAGE_BACK: u32 = 2;
const PAGE_ON: u32 = 3;
const POSITION: u32 = 4;
const TRACK: u32 = 5;
const FIRST: u32 = 6;
const LAST: u32 = 7;
const END: u32 = 8;

const HORIZONTAL: i32 = 0;
const VERTICAL: i32 = 1;
const CONTROL: i32 = 2;

#[derive(Clone, Copy, PartialEq)]
pub struct Bar {
    min: i32,
    max: i32,
    page: i32,
    pos: i32,
    /// Lugar enquanto o mouse a arrasta.
    track: Option<i32>,
    disabled: bool,
    /// Parte apertada.
    pressed: Option<u32>,
}

impl Bar {
    /// As das janelas começam indo até 100, e os controles, vazios.
    pub const WINDOW: Self = Self { min: 0, max: 100, page: 0, pos: 0, track: None, disabled: false, pressed: None };
    fn last(&self) -> i32 {
        self.max.saturating_sub((self.page - 1).max(0)).max(self.min)
    }
    fn still(&self) -> bool {
        self.disabled || self.last() <= self.min
    }
    /// Começo e tamanho da peça que anda, em uma barra de `len` pontos.
    fn thumb(&self, len: i32) -> Option<(i32, i32)> {
        let arrow = arrow(len);
        let room = len - 2 * arrow;
        if self.still() || room < SMALLEST_THUMB {
            return None;
        }
        let range = i64::from(self.max) - i64::from(self.min) + 1;
        let size = if self.page > 0 { (i64::from(room) * i64::from(self.page) / range) as i32 } else { SIZE };
        let size = size.clamp(SMALLEST_THUMB, room);
        let at = i64::from(self.track.unwrap_or(self.pos).clamp(self.min, self.last())) - i64::from(self.min);
        let steps = i64::from(self.last()) - i64::from(self.min);
        Some((arrow + (i64::from(room - size) * at / steps.max(1)) as i32, size))
    }
    fn part(&self, at: i32, len: i32) -> Option<u32> {
        let arrow = arrow(len);
        match self.thumb(len) {
            _ if at < 0 || at >= len => None,
            _ if at < arrow => Some(LINE_BACK),
            _ if at >= len - arrow => Some(LINE_ON),
            None => None,
            Some((start, _)) if at < start => Some(PAGE_BACK),
            Some((start, size)) if at >= start + size => Some(PAGE_ON),
            Some(_) => Some(TRACK),
        }
    }
    /// Lugar para a peça começar em `start`.
    fn at(&self, start: i32, len: i32) -> i32 {
        let Some((_, size)) = self.thumb(len) else { return self.pos };
        let arrow = arrow(len);
        let room = i64::from((len - 2 * arrow - size).max(1));
        let steps = i64::from(self.last()) - i64::from(self.min);
        let moved = i64::from(start - arrow).clamp(0, room);
        (i64::from(self.min) + (moved * steps + room / 2) / room) as i32
    }
}
fn arrow(len: i32) -> i32 {
    SIZE.min(len / 2)
}

/// Uma triângulo pequeno: 0 esquerda, 1 cima, 2 direita, 3 baixo.
pub fn triangle(dc: usize, r: &Rect, way: u32, ink: u32) {
    let (x, y) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
    for i in 0..4 {
        let line = match way {
            0 => Rect::sized(x - 2 + i, y - i, 1, 2 * i + 1),
            1 => Rect::sized(x - i, y - 2 + i, 2 * i + 1, 1),
            2 => Rect::sized(x + 2 - i, y - i, 1, 2 * i + 1),
            _ => Rect::sized(x - i, y + 2 - i, 2 * i + 1, 1),
        };
        color(dc, &line, ink);
    }
}

fn draw(dc: usize, r: &Rect, vertical: bool, bar: &Bar) {
    const GROOVE: u32 = 0xf0_f0f0;
    let len = if vertical { r.h() } else { r.w() };
    let piece = |from: i32, size: i32| {
        if vertical {
            Rect { t: r.t + from, b: r.t + from + size, ..*r }
        } else {
            Rect { l: r.l + from, r: r.l + from + size, ..*r }
        }
    };
    color(dc, r, GROOVE);
    let end = arrow(len);
    let ink = if bar.still() { 0xbf_bfbf } else { 0x50_5050 };
    for (part, from, way) in [(LINE_BACK, 0, 0), (LINE_ON, len - end, 2)] {
        let at = piece(from, end);
        let down = bar.pressed == Some(part);
        if down {
            color(dc, &at, 0x60_6060);
        }
        triangle(dc, &at, way + u32::from(vertical), if down { 0xff_ffff } else { ink });
    }
    if let Some((start, size)) = bar.thumb(len) {
        let at = piece(start, size);
        let at =
            if vertical { Rect { l: at.l + 1, r: at.r - 1, ..at } } else { Rect { t: at.t + 1, b: at.b - 1, ..at } };
        color(dc, &at, if bar.pressed == Some(TRACK) { 0x80_8080 } else { 0xcd_cdcd });
    }
}

impl State {
    fn bar(&mut self, h: Hwnd, which: i32) -> Option<&mut Bar> {
        // O controle guarda a sua no primeiro lugar.
        self.windows.get_mut(&h)?.bars.get_mut(if which == VERTICAL { 1 } else { 0 })
    }
    /// Área de uma barra da janela, em relação ao canto dela.
    fn bar_area(&self, h: Hwnd, which: i32) -> Option<Rect> {
        let w = self.windows.get(&h)?;
        let (o, i) = (w.outer, w.inner);
        let r = match which {
            VERTICAL if w.style & ws::VSCROLL != 0 => Rect { l: i.r, r: i.r + SIZE, t: i.t, b: i.b },
            HORIZONTAL if w.style & ws::HSCROLL != 0 => Rect { t: i.b, b: i.b + SIZE, l: i.l, r: i.r },
            CONTROL => return Some(Rect::sized(0, 0, i.w(), i.h())),
            _ => return None,
        };
        let r = r.shift(-o.l, -o.t);
        (r.r <= o.w() && r.b <= o.h()).then_some(r)
    }
    /// Barra em um ponto da tela: 7 na vertical, 6 na horizontal e 4 no canto das duas.
    pub fn bar_under(&self, h: Hwnd, x: i32, y: i32) -> Option<isize> {
        let o = self.screen_area(h)?;
        let (x, y) = (x - o.l, y - o.t);
        let (v, z) = (self.bar_area(h, VERTICAL), self.bar_area(h, HORIZONTAL));
        if v.is_some_and(|r| r.contains(x, y)) {
            return Some(7);
        }
        if z.is_some_and(|r| r.contains(x, y)) {
            return Some(6);
        }
        let (v, z) = (v?, z?);
        Rect { l: v.l, r: v.r, t: z.t, b: z.b }.contains(x, y).then_some(4)
    }
}

/// Desenha as barras de uma janela, fora do conteúdo.
pub fn paint_bars(h: Hwnd, dc: usize) {
    let (areas, bars) = {
        let s = state();
        let Some(w) = s.windows.get(&h) else { return };
        ([s.bar_area(h, HORIZONTAL), s.bar_area(h, VERTICAL)], w.bars)
    };
    for (i, area) in areas.iter().enumerate() {
        if let Some(r) = area {
            draw(dc, r, i == 1, &bars[i]);
        }
    }
    if let [Some(z), Some(v)] = areas {
        color(dc, &Rect { l: v.l, r: v.r, t: z.t, b: z.b }, 0xf0_f0f0);
    }
}
fn refresh(h: Hwnd, which: i32) {
    if which == CONTROL {
        repaint(h);
        return;
    }
    if !state().is_visible(h) {
        return;
    }
    let dc = paint::GetWindowDC(h);
    paint_bars(h, dc);
    paint::ReleaseDC(h, dc);
}

/// Mostra ou esconde barras. Devolve se algo mudou.
fn show(h: Hwnd, which: i32, on: bool) -> bool {
    let bits = match which {
        HORIZONTAL => ws::HSCROLL,
        VERTICAL => ws::VSCROLL,
        3 => ws::HSCROLL | ws::VSCROLL,
        _ => {
            window::ShowWindow(h, if on { 5 } else { 0 });
            return true;
        }
    };
    {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return false };
        let new = if on { w.style | bits } else { w.style & !bits };
        if core::mem::replace(&mut w.style, new) == new {
            return false;
        }
    }
    window::SetWindowPos(h, 0, 0, 0, 0, 0, 0x37);
    true
}
#[unsafe(no_mangle)]
pub extern "system" fn ShowScrollBar(h: Hwnd, which: i32, on: i32) -> i32 {
    show(h, which, on != 0);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn EnableScrollBar(h: Hwnd, which: u32, arrows: u32) -> i32 {
    let list: &[i32] = if which == 3 { &[HORIZONTAL, VERTICAL] } else { &[which as i32] };
    let mut any = false;
    for &w in list {
        let new = arrows & 3 == 3;
        any |= state().bar(h, w).is_some_and(|b| core::mem::replace(&mut b.disabled, new) != new);
        refresh(h, w);
    }
    any.into()
}

const RANGE: u32 = 1;
const PAGE: u32 = 2;
const POS: u32 = 4;
const KEEP: u32 = 8;
const TRACK_POS: u32 = 16;

/// SCROLLINFO.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    size: u32,
    mask: u32,
    min: i32,
    max: i32,
    page: u32,
    pos: i32,
    track: i32,
}

/// Muda o que `mask` diz e devolve o lugar em que ficou.
fn set(h: Hwnd, which: i32, i: Info, redraw: bool) -> i32 {
    let (pos, changed, needed) = {
        let mut s = state();
        let Some(b) = s.bar(h, which) else { return fail(INVALID_WINDOW) };
        let old = *b;
        if i.mask & RANGE != 0 {
            (b.min, b.max) = (i.min, i.max.max(i.min));
        }
        if i.mask & PAGE != 0 {
            b.page = i.page.min(i32::MAX as u32) as i32;
        }
        b.page = b.page.min(b.max.saturating_sub(b.min).saturating_add(1)).max(0);
        if i.mask & POS != 0 {
            b.pos = i.pos;
        }
        b.pos = b.pos.clamp(b.min, b.last());
        if i.mask & (RANGE | PAGE) != 0 && i.mask & KEEP != 0 {
            b.disabled = b.last() <= b.min;
        } else if i.mask & (RANGE | PAGE) != 0 && b.last() > b.min {
            b.disabled = false;
        }
        (b.pos, *b != old, b.last() > b.min)
    };
    if which != CONTROL && i.mask & (RANGE | PAGE) != 0 && i.mask & KEEP == 0 && show(h, which, needed) {
        return pos;
    }
    if changed && redraw {
        refresh(h, which);
    }
    pos
}
fn get(h: Hwnd, which: i32) -> Option<Bar> {
    state().bar(h, which).copied()
}
unsafe fn read(h: Hwnd, which: i32, out: *mut Info) -> i32 {
    let Some(b) = get(h, which) else { return fail(INVALID_WINDOW) };
    // SAFETY: contrato das funções que chamam esta: SCROLLINFO, talvez sem o último campo.
    unsafe {
        let mask = (*out).mask;
        if mask & RANGE != 0 {
            ((*out).min, (*out).max) = (b.min, b.max);
        }
        if mask & PAGE != 0 {
            (*out).page = b.page as u32;
        }
        if mask & POS != 0 {
            (*out).pos = b.pos;
        }
        if mask & TRACK_POS != 0 && (*out).size >= 28 {
            (*out).track = b.track.unwrap_or(b.pos);
        }
        (mask & 0x17 != 0).into()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetScrollInfo(h: Hwnd, which: i32, i: *const Info, redraw: i32) -> i32 {
    if which == CONTROL {
        return send::send(h, 0xe9, redraw as usize, i as isize) as i32;
    }
    // SAFETY: contrato da função. O último campo pode faltar, e não é lido.
    set(h, which, unsafe { i.read() }, redraw != 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetScrollInfo(h: Hwnd, which: i32, out: *mut Info) -> i32 {
    if which == CONTROL {
        return send::send(h, 0xea, 0, out as isize) as i32;
    }
    // SAFETY: contrato da função.
    unsafe { read(h, which, out) }
}
fn only(mask: u32, min: i32, max: i32, pos: i32) -> Info {
    Info { size: 28, mask, min, max, page: 0, pos, track: 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetScrollPos(h: Hwnd, which: i32, pos: i32, redraw: i32) -> i32 {
    let old = get(h, which).map_or(0, |b| b.pos);
    set(h, which, only(POS, 0, 0, pos), redraw != 0);
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn GetScrollPos(h: Hwnd, which: i32) -> i32 {
    get(h, which).map_or(0, |b| b.pos)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetScrollRange(h: Hwnd, which: i32, min: i32, max: i32, redraw: i32) -> i32 {
    set(h, which, only(RANGE, min, max, 0), redraw != 0);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetScrollRange(h: Hwnd, which: i32, min: *mut i32, max: *mut i32) -> i32 {
    let Some(b) = get(h, which) else { return fail(INVALID_WINDOW) };
    // SAFETY: contrato da função.
    unsafe {
        min.write(b.min);
        max.write(b.max);
    }
    1
}
/// SCROLLBARINFO: tamanho, área na tela, setas, peça e seis estados.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetScrollBarInfo(h: Hwnd, object: i32, out: *mut [i32; 15]) -> i32 {
    let which = match object {
        -5 => VERTICAL,
        -6 => HORIZONTAL,
        _ => CONTROL,
    };
    let mut s = state();
    let (Some(area), Some(o)) = (s.bar_area(h, which), s.screen_area(h)) else { return 0 };
    let Some(b) = s.bar(h, which).copied() else { return 0 };
    let r = area.shift(o.l, o.t);
    let vertical = area.h() > area.w();
    let len = if vertical { area.h() } else { area.w() };
    let (start, size) = b.thumb(len).unwrap_or_default();
    let state = if b.still() { 1 } else { 0 };
    // SAFETY: contrato da função.
    unsafe { out.write([60, r.l, r.t, r.r, r.b, arrow(len), start, start + size, 0, state, 0, 0, 0, 0, 0]) };
    1
}

/// Segue o mouse desde o clique até soltar o botão. `at` é na tela.
pub fn follow(h: Hwnd, which: i32, at: Point) {
    const FIRST_WAIT: u32 = 350;
    const NEXT_WAIT: u32 = 50;
    let (area, vertical) = {
        let s = state();
        let (Some(a), Some(o)) = (s.bar_area(h, which), s.screen_area(h)) else { return };
        (
            a.shift(o.l, o.t),
            if which == CONTROL { s.windows.get(&h).is_some_and(|w| w.style & 1 != 0) } else { which == VERTICAL },
        )
    };
    let len = if vertical { area.h() } else { area.w() };
    let along = |p: Point| if vertical { p.y - area.t } else { p.x - area.l };
    let across = |p: Point| if vertical { (p.x - area.l, area.w()) } else { (p.y - area.t, area.h()) };
    let Some(bar) = get(h, which).filter(|b| !b.still()) else { return };
    let Some(part) = bar.part(along(at), len) else { return };
    // Quem recebe os avisos: a própria janela ou, no controle, a que o contém.
    let (to, from) = if which == CONTROL { (window::GetParent(h), h as isize) } else { (h, 0) };
    let message = if vertical { wm::VSCROLL } else { wm::HSCROLL };
    let tell = |code: u32, pos: i32| send::send(to, message, (code | (pos as u16 as u32) << 16) as usize, from);
    let press = |on: Option<u32>| {
        if state().bar(h, which).is_some_and(|b| core::mem::replace(&mut b.pressed, on) != on) {
            refresh(h, which);
        }
    };
    let offset = along(at) - bar.thumb(len).map_or(0, |t| t.0);
    window::SetCapture(h);
    press(Some(part));
    if part != TRACK {
        tell(part, 0);
    }
    let (mut at, mut next) = (at, now().wrapping_add(FIRST_WAIT));
    while window::GetCapture() == h {
        let left = next.wrapping_sub(now());
        let left = if part == TRACK {
            1000
        } else if left > FIRST_WAIT {
            0
        } else {
            left
        };
        let Some(m) = queue::next_within(left) else {
            next = now().wrapping_add(NEXT_WAIT);
            // Repete enquanto o ponteiro continuar sobre a mesma parte.
            let same = get(h, which).and_then(|b| b.part(along(at), len)) == Some(part);
            let (side, wide) = across(at);
            if part != TRACK && same && (0..wide).contains(&side) {
                tell(part, 0);
            }
            continue;
        };
        match m.message {
            wm::QUIT => break,
            wm::MOUSEMOVE => {
                at = m.at;
                if part == TRACK {
                    let (side, wide) = across(at);
                    // Longe demais da barra, volta ao lugar em que estava.
                    let near = (-150..wide + 150).contains(&side);
                    let pos = {
                        let mut s = state();
                        let Some(b) = s.bar(h, which) else { break };
                        let pos = if near { b.at(along(at) - offset, len) } else { b.pos };
                        (b.track.replace(pos) != Some(pos)).then_some(pos)
                    };
                    if let Some(pos) = pos {
                        refresh(h, which);
                        tell(TRACK, pos);
                    }
                }
            }
            wm::LBUTTONUP => break,
            _ => queue::handle(&m),
        }
    }
    let last = state().bar(h, which).and_then(|b| b.track);
    if let Some(pos) = last {
        tell(POSITION, pos);
    }
    if let Some(b) = state().bar(h, which) {
        b.track = None;
    }
    press(None);
    refresh(h, which);
    if window::GetCapture() == h {
        window::ReleaseCapture();
    }
    tell(END, 0);
}

/// Classe ScrollBar.
pub extern "system" fn bar(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    const VERTICAL_STYLE: u32 = 1;
    let vertical = controls::style(h) & VERTICAL_STYLE != 0;
    match m {
        wm::CREATE => {
            if let Some(b) = state().bar(h, CONTROL) {
                b.max = 0;
            }
            0
        }
        wm::PAINT => {
            let b = get(h, CONTROL).unwrap_or(Bar::WINDOW);
            controls::painting(h, |dc, r| draw(dc, &r, vertical, &b));
            0
        }
        wm::LBUTTONDOWN | wm::LBUTTONDBLCLK => {
            if controls::style(h) & ws::TABSTOP != 0 {
                window::SetFocus(h);
            }
            let o = state().client_origin(h);
            follow(h, CONTROL, Point { x: o.x + low(l), y: o.y + high(l) });
            0
        }
        wm::KEYDOWN => {
            let code = match w as u8 {
                vk::PRIOR => PAGE_BACK,
                vk::NEXT => PAGE_ON,
                vk::HOME => FIRST,
                vk::END => LAST,
                vk::LEFT | vk::UP => LINE_BACK,
                vk::RIGHT | vk::DOWN => LINE_ON,
                _ => return 0,
            };
            let message = if vertical { wm::VSCROLL } else { wm::HSCROLL };
            send::send(window::GetParent(h), message, code as usize, h as isize);
            0
        }
        wm::ENABLE => {
            if let Some(b) = state().bar(h, CONTROL) {
                b.disabled = w == 0;
            }
            repaint(h);
            0
        }
        wm::GETDLGCODE => 1,
        wm::ERASEBKGND => 1,
        0xe0 => SetScrollPos(h, CONTROL, w as i32, l as i32) as isize,
        0xe1 => GetScrollPos(h, CONTROL) as isize,
        0xe2 | 0xe6 => {
            let old = GetScrollPos(h, CONTROL);
            SetScrollRange(h, CONTROL, w as i32, l as i32, (m == 0xe6).into());
            old as isize
        }
        // SAFETY: contrato da mensagem: dois ponteiros para inteiros.
        0xe3 => unsafe { GetScrollRange(h, CONTROL, w as *mut i32, l as *mut i32) as isize },
        0xe4 => EnableScrollBar(h, CONTROL as u32, w as u32) as isize,
        // SAFETY: contrato da mensagem: SCROLLINFO.
        0xe9 => set(h, CONTROL, unsafe { (l as *const Info).read() }, w != 0) as isize,
        // SAFETY: idem.
        0xea => unsafe { read(h, CONTROL, l as *mut Info) as isize },
        _ => controls::common(h, m, w, l),
    }
}
