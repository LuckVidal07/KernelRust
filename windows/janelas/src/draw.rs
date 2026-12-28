//! Desenho: preenchimentos, linhas, formas e cópias de imagens.

use crate::bitmap::{View, describe, swap};
use crate::gdi::{Brush, Look, Object, Pen, Place};
use crate::region::{Region, ellipse_row};
use crate::types::*;
use crate::*;

const SRCCOPY: u32 = 0xcc;
const PATCOPY: u32 = 0xf0;

/// Operação de três entradas: cada bit de `op` é o resultado de uma combinação de pincel,
/// origem e destino.
fn mix(op: u32, p: u32, s: u32, d: u32) -> u32 {
    match op {
        SRCCOPY => s,
        PATCOPY => p,
        _ => (0..8).filter(|i| op >> i & 1 != 0).fold(0, |r, i| {
            let pick = |v: u32, bit: u32| if i & bit != 0 { v } else { !v };
            r | pick(p, 4) & pick(s, 2) & pick(d, 1)
        }),
    }
}
/// A operação usa esta entrada (4 = pincel, 2 = origem, 1 = destino)?
fn uses(op: u32, bit: u32) -> bool {
    (0..8u32).any(|i| (op >> i ^ op >> (i ^ bit)) & 1 != 0)
}
/// Operação de desenho (SetROP2) na forma acima.
fn widen_rop(rop2: u32) -> u32 {
    (0..8u32).filter(|i| (rop2 - 1) >> ((i >> 2 & 1) * 2 + (i & 1)) & 1 != 0).fold(0, |v, i| v | 1 << i)
}

const HATCHES: [[u8; 8]; 6] = [
    [0, 0, 0, 0xff, 0, 0, 0, 0],
    [0x10; 8],
    [0x80, 0x40, 0x20, 0x10, 8, 4, 2, 1],
    [1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80],
    [0x10, 0x10, 0x10, 0xff, 0x10, 0x10, 0x10, 0x10],
    [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
];

fn brush_row(b: &Brush, look: &Look, p: &Place, x: i32, y: i32, out: &mut [u32]) {
    // O desenho começa no canto da janela, e não no da imagem.
    let (px, py) = (x - p.x, y - p.y);
    match b {
        Brush::Solid(c) => out.fill(*c),
        Brush::Pattern(w, h, pixels) => {
            let row = &pixels[(py.rem_euclid(*h) * w) as usize..][..*w as usize];
            out.iter_mut().zip(px..).for_each(|(o, x)| *o = row[x.rem_euclid(*w) as usize]);
        }
        Brush::Hatch(style, c) => {
            let row = HATCHES[*style as usize % 6][py.rem_euclid(8) as usize];
            out.iter_mut().zip(px..).for_each(|(o, x)| {
                *o = if row >> (7 - x.rem_euclid(8)) & 1 != 0 { *c } else { look.back };
            });
        }
        Brush::Null => {}
    }
}

/// Uma imagem de origem e a parte dela a usar.
struct Source<'a> {
    view: &'a View,
    area: Rect,
}

impl State {
    /// Preenche uma área da imagem.
    fn fill(&mut self, p: &Place, look: &Look, r: &Rect, brush: &Brush, op: u32) {
        let mut touched = Rect::EMPTY;
        for c in p.clip.rects() {
            let r = c.meet(r);
            if r.is_empty() {
                continue;
            }
            touched = touched.join(&r);
            if let (Brush::Solid(c), PATCOPY) = (brush, op) {
                p.view.fill(&r, *c);
                continue;
            }
            let mut pattern = alloc::vec![0; r.w() as usize];
            let mut old = pattern.clone();
            for y in r.t..r.b {
                brush_row(brush, look, p, r.l, y, &mut pattern);
                if uses(op, 1) {
                    p.view.read(r.l, y, &mut old);
                }
                old.iter_mut().zip(&pattern).for_each(|(d, &b)| *d = mix(op, b, 0, *d) & 0xff_ffff);
                p.view.write(r.l, y, &old);
            }
        }
        self.touched(p, &touched);
    }
    /// Preenche com um pincel, se ele desenha algo.
    pub fn fill_brush(&mut self, p: &Place, look: &Look, r: &Rect, brush: &Brush) {
        if !matches!(brush, Brush::Null) {
            self.fill(p, look, r, brush, PATCOPY);
        }
    }

    /// Copia uma imagem, mudando o tamanho se preciso. `row` pode trocar os pontos de cada
    /// linha: recebe os novos e os que já estavam lá.
    fn copy(
        &mut self,
        p: &Place,
        to: Rect,
        source: &Source,
        needs_old: bool,
        mut row: impl FnMut(i32, i32, &mut [u32], &[u32]),
    ) {
        let (v, from) = (source.view, source.area);
        if to.is_empty() || from.w() == 0 || from.h() == 0 {
            return;
        }
        // Origem e destino na mesma imagem: uma cópia evita ler o que já foi escrito.
        let whole = from.ordered().meet(&v.area());
        let saved;
        let view = if v.bits == p.view.bits && !whole.is_empty() {
            saved = bitmap::Bitmap::new(v.w, whole.h(), 32, None, [0; 3], false);
            let Some(copy) = &saved else { return };
            let mut line = alloc::vec![0; v.w as usize];
            for y in whole.t..whole.b {
                v.read(0, y, &mut line);
                copy.view.write(0, y - whole.t, &line);
            }
            (&copy.view, whole.t)
        } else {
            (v, 0)
        };
        let (view, first) = view;
        let step = |i: i32, out: i32, start: i32, size: i32| {
            start + ((2 * i64::from(i) + 1) * i64::from(size)).div_euclid(2 * i64::from(out)) as i32
        };
        let same_width = from.w() == to.w();
        let mut touched = Rect::EMPTY;
        for c in p.clip.rects() {
            let r = c.meet(&to);
            if r.is_empty() {
                continue;
            }
            touched = touched.join(&r);
            let mut new = alloc::vec![0; r.w() as usize];
            let mut old = new.clone();
            let mut line = if same_width { Vec::new() } else { alloc::vec![0; view.w as usize] };
            for y in r.t..r.b {
                let sy = step(y - to.t, to.h(), from.t, from.h());
                // Fora da origem não há o que copiar.
                if !(0..v.h).contains(&sy) {
                    continue;
                }
                if needs_old {
                    p.view.read(r.l, y, &mut old);
                }
                let (mut start, mut end) = (0, new.len());
                if same_width {
                    let sx = from.l + r.l - to.l;
                    start = (-sx).max(0) as usize;
                    end = (v.w - sx).clamp(0, r.w()) as usize;
                    if start >= end {
                        continue;
                    }
                    view.read(sx.max(0), sy - first, &mut new[start..end]);
                } else {
                    view.read(0, sy - first, &mut line);
                    for (i, n) in new.iter_mut().enumerate() {
                        let sx = step(r.l + i as i32 - to.l, to.w(), from.l, from.w());
                        *n = line[sx.clamp(0, v.w - 1) as usize];
                    }
                }
                row(r.l + start as i32, y, &mut new[start..end], &old[start..end]);
                p.view.write(r.l + start as i32, y, &new[start..end]);
            }
        }
        self.touched(p, &touched);
    }

    /// Cópia com uma operação e o pincel do DC.
    fn blit(&mut self, hdc: usize, to: Rect, view: &View, from: Rect, back: u32, op: u32) {
        let Some((p, look)) = self.place(hdc) else { return };
        // Um tamanho negativo espelha a imagem.
        let (mut to, mut from) = (p.rect(&to), from);
        if to.w() < 0 {
            (to.l, to.r, from.l, from.r) = (to.r, to.l, from.r, from.l);
        }
        if to.h() < 0 {
            (to.t, to.b, from.t, from.b) = (to.b, to.t, from.b, from.t);
        }
        let brush = self.brush(look.brush, Some(&look));
        let op = op >> 16 & 0xff;
        let (to_mono, from_mono) = (p.view.is_mono(), view.is_mono());
        let mut pattern = Vec::new();
        let (dest, patterned) = (uses(op, 1), uses(op, 4));
        self.copy(&p, to, &Source { view, area: from }, dest, |x, y, new, old| {
            if from_mono && !to_mono {
                new.iter_mut().for_each(|c| *c = if *c == 0 { look.text } else { look.back });
            } else if to_mono && !from_mono {
                new.iter_mut().for_each(|c| *c = if *c & 0xff_ffff == back { 0xff_ffff } else { 0 });
            }
            if op != SRCCOPY {
                pattern.resize(new.len(), 0);
                if patterned {
                    brush_row(&brush, &look, &p, x, y, &mut pattern);
                }
                for ((n, &o), &b) in new.iter_mut().zip(old).zip(&pattern) {
                    *n = mix(op, b, *n, o);
                }
            }
        });
    }

    fn dot(&self, p: &Place, x: i32, y: i32, color: u32, op: u32) {
        if p.clip.contains(x, y) {
            let mut v = [0];
            p.view.read(x, y, &mut v);
            p.view.write(x, y, &[mix(op, color, 0, v[0]) & 0xff_ffff]);
        }
    }

    /// Linha entre dois pontos da imagem, sem o último.
    fn line(&mut self, p: &Place, look: &Look, pen: &Pen, a: Point, b: Point) {
        if pen.style == Pen::NULL {
            return;
        }
        let op = widen_rop(look.rop2);
        let (w, before) = (pen.width, (pen.width - 1) / 2);
        let area = Rect { l: a.x.min(b.x), t: a.y.min(b.y), r: a.x.max(b.x) + 1, b: a.y.max(b.y) + 1 };
        let around = Rect { l: area.l - before, t: area.t - before, r: area.r - before + w, b: area.b - before + w };
        if (a.x == b.x || a.y == b.y) && matches!(pen.style, 0 | Pen::INSIDE) {
            // Reta: um retângulo, sem o ponto final.
            let mut r = area;
            match (b.x - a.x, b.y - a.y) {
                (1.., _) => r.r -= 1,
                (..=-1, _) => r.l += 1,
                (_, 1..) => r.b -= 1,
                (_, ..=-1) => r.t += 1,
                _ => return,
            }
            if a.x == b.x {
                (r.l, r.r) = (a.x - before, a.x - before + w);
            } else {
                (r.t, r.b) = (a.y - before, a.y - before + w);
            }
            self.fill(p, look, &r, &Brush::Solid(pen.color), op);
            return;
        }
        // Traços e espaços.
        let dashes: &[i32] = match pen.style {
            1 => &[18, 6],
            2 => &[3, 3],
            3 => &[9, 6, 3, 6],
            4 => &[9, 3, 3, 3, 3, 3],
            _ => &[1],
        };
        let total: i32 = dashes.iter().sum();
        let on = |n: i32| {
            let mut n = n % total;
            let i = dashes.iter().position(|d| {
                n -= d;
                n < 0
            });
            i.is_none_or(|i| i % 2 == 0)
        };
        let (dx, dy) = ((b.x - a.x).abs(), -(b.y - a.y).abs());
        // Longe da tela não há o que ver, e a conta demoraria.
        if dx > 1 << 16 || dy < -(1 << 16) {
            return;
        }
        let (sx, sy) = ((b.x - a.x).signum(), (b.y - a.y).signum());
        let (mut x, mut y, mut error, mut n) = (a.x, a.y, dx + dy, 0);
        while (x, y) != (b.x, b.y) {
            if on(n) {
                if w == 1 {
                    self.dot(p, x, y, pen.color, op);
                } else {
                    let r = Rect::sized(x - before, y - before, w, w);
                    for c in p.clip.rects() {
                        p.view.fill(&c.meet(&r), pen.color);
                    }
                }
            } else if look.opaque {
                self.dot(p, x, y, look.back, op);
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
            n += 1;
        }
        self.touched(p, &around);
    }

    /// Contorna e preenche uma forma dada linha por linha.
    fn shape(&mut self, hdc: usize, r: Rect, row: impl Fn(&Rect, i32) -> Option<(i32, i32)>) -> bool {
        let Some((p, look)) = self.place(hdc) else { return true };
        let r = p.rect(&r);
        let (brush, pen) = (self.brush(look.brush, Some(&look)), self.pen(&look));
        let edge = if pen.style == Pen::NULL { 0 } else { pen.width };
        let inner = r.shrink(edge);
        let line = Brush::Solid(pen.color);
        for y in r.t.max(p.view.area().t)..r.b.min(p.view.h) {
            let Some((l, e)) = row(&r, y) else { continue };
            let at = |l, r| Rect { l, r, t: y, b: y + 1 };
            let middle = if inner.t <= y && y < inner.b { row(&inner, y) } else { None };
            match middle {
                Some((a, b)) => {
                    self.fill(&p, &look, &at(l, a), &line, PATCOPY);
                    self.fill_brush(&p, &look, &at(a, b), &brush);
                    self.fill(&p, &look, &at(b, e), &line, PATCOPY);
                }
                None => self.fill(&p, &look, &at(l, e), &line, PATCOPY),
            }
        }
        true
    }
}

/// Início e fim de um retângulo de cantos redondos na linha `y`.
fn rounded_row(r: &Rect, y: i32, w: i32, h: i32) -> Option<(i32, i32)> {
    let (w, h) = (w.clamp(0, r.w()), h.clamp(0, r.h()));
    let corner = if y < r.t + h / 2 {
        Rect { r: r.l + w, b: r.t + h, ..*r }
    } else if y >= r.b - h / 2 {
        Rect { r: r.l + w, t: r.b - h, ..*r }
    } else {
        return Some((r.l, r.r));
    };
    let (l, e) = ellipse_row(&corner, y)?;
    Some((l, r.r - (corner.r - e)))
}
pub fn rounded(r: Rect, w: i32, h: i32) -> Region {
    let rows = (r.t..r.b).filter_map(|y| rounded_row(&r, y, w, h).map(|(l, e)| Rect { l, r: e, t: y, b: y + 1 }));
    rows.fold(Region::default(), |a, r| a.join(&Region::new(r)))
}

// ---- preenchimentos ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn FillRect(hdc: usize, r: *const Rect, brush: usize) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    let mut s = state();
    let Some((p, look)) = s.place(hdc) else { return 1 };
    let brush = s.brush(brush, Some(&look));
    let r = p.rect(&r);
    s.fill_brush(&p, &look, &r, &brush);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FrameRect(hdc: usize, r: *const Rect, brush: usize) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    let sides =
        [Rect { b: r.t + 1, ..r }, Rect { t: r.b - 1, ..r }, Rect { r: r.l + 1, ..r }, Rect { l: r.r - 1, ..r }];
    for side in &sides {
        // SAFETY: variável local.
        unsafe { FillRect(hdc, side, brush) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InvertRect(hdc: usize, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    PatBlt(hdc, r.l, r.t, r.w(), r.h(), 0x55_0009)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawFocusRect(hdc: usize, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    let mut s = state();
    let Some((p, _)) = s.place(hdc) else { return 1 };
    let r = p.rect(&r);
    if r.w() > 1 << 14 || r.h() > 1 << 14 {
        return 1;
    }
    // Pontos alternados que, desenhados outra vez, somem.
    let edge = (r.l..r.r).flat_map(|x| [(x, r.t), (x, r.b - 1)]);
    let sides = (r.t + 1..r.b - 1).flat_map(|y| [(r.l, y), (r.r - 1, y)]);
    for (x, y) in edge.chain(sides).filter(|(x, y)| (x + y) % 2 == 0) {
        s.dot(&p, x, y, 0xff_ffff, 0x5a);
    }
    s.touched(&p, &r);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn PatBlt(hdc: usize, x: i32, y: i32, w: i32, h: i32, op: u32) -> i32 {
    let mut s = state();
    let Some((p, look)) = s.place(hdc) else { return 1 };
    let r = p.rect(&Rect::sized(x, y, w, h).ordered());
    let brush = s.brush(look.brush, Some(&look));
    let op = op >> 16 & 0xff;
    if !(matches!(brush, Brush::Null) && uses(op, 4)) {
        s.fill(&p, &look, &r, &brush, op);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn FillRgn(hdc: usize, region: usize, brush: usize) -> i32 {
    let mut s = state();
    let Some(region) = s.region(region).cloned() else { return 0 };
    let Some((p, look)) = s.place(hdc) else { return 1 };
    let brush = s.brush(brush, Some(&look));
    for r in region.rects() {
        s.fill_brush(&p, &look, &p.rect(r), &brush);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn PaintRgn(hdc: usize, region: usize) -> i32 {
    let brush = state().look(hdc).map_or(0, |l| l.brush);
    FillRgn(hdc, region, brush)
}

// ---- linhas e formas ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn MoveToEx(hdc: usize, x: i32, y: i32, old: *mut Point) -> i32 {
    let mut s = state();
    let Some(l) = s.look(hdc) else { return 0 };
    let before = core::mem::replace(&mut l.at, Point { x: sane(x), y: sane(y) });
    if !old.is_null() {
        // SAFETY: contrato da função.
        unsafe { old.write(before) };
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentPositionEx(hdc: usize, out: *mut Point) -> i32 {
    let mut s = state();
    let Some(l) = s.look(hdc) else { return 0 };
    // SAFETY: contrato da função.
    unsafe { out.write(l.at) };
    1
}
fn lines(hdc: usize, points: impl Iterator<Item = Point>, close: bool) {
    let mut s = state();
    let Some((p, look)) = s.place(hdc) else { return };
    let pen = s.pen(&look);
    let mut points = points.map(|q| Point { x: sane(q.x) + p.x, y: sane(q.y) + p.y });
    let Some(first) = points.next() else { return };
    let last = points.fold(first, |a, b| {
        s.line(&p, &look, &pen, a, b);
        b
    });
    if close {
        s.line(&p, &look, &pen, last, first);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn LineTo(hdc: usize, x: i32, y: i32) -> i32 {
    let to = Point { x: sane(x), y: sane(y) };
    let Some(from) = state().look(hdc).map(|l| core::mem::replace(&mut l.at, to)) else { return 0 };
    lines(hdc, [from, to].into_iter(), false);
    1
}
pub unsafe fn points<'a>(p: *const Point, n: i32) -> &'a [Point] {
    // SAFETY: contrato das funções que chamam esta.
    if n <= 0 { &[] } else { unsafe { core::slice::from_raw_parts(p, n as usize) } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Polyline(hdc: usize, p: *const Point, n: i32) -> i32 {
    // SAFETY: contrato da função.
    lines(hdc, unsafe { points(p, n) }.iter().copied(), false);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PolylineTo(hdc: usize, p: *const Point, n: i32) -> i32 {
    // SAFETY: contrato da função.
    let list = unsafe { points(p, n) };
    let Some(from) = state().look(hdc).map(|l| l.at) else { return 0 };
    lines(hdc, [from].into_iter().chain(list.iter().copied()), false);
    if let (Some(&last), Some(l)) = (list.last(), state().look(hdc)) {
        l.at = Point { x: sane(last.x), y: sane(last.y) };
    }
    1
}
/// O interior de um polígono, em trechos de uma linha. Vale a regra par-ímpar.
pub fn polygon_rows(list: &[(i32, i32)], top: i32, bottom: i32) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut cuts = Vec::new();
    for y in top..bottom {
        cuts.clear();
        for (i, &(x1, y1)) in list.iter().enumerate() {
            let (x2, y2) = list[(i + 1) % list.len()];
            if (y1 <= y) != (y2 <= y) {
                let along = i64::from(y - y1) * i64::from(x2 - x1);
                cuts.push(x1 + (along / i64::from(y2 - y1)) as i32);
            }
        }
        cuts.sort_unstable();
        let rows = cuts.chunks_exact(2).map(|pair| Rect { l: pair[0], r: pair[1], t: y, b: y + 1 });
        out.extend(rows.filter(|r| !r.is_empty()));
    }
    out
}
/// Várias linhas de uma vez, com a quantidade de pontos de cada uma.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PolyPolyline(hdc: usize, mut p: *const Point, counts: *const u32, n: u32) -> i32 {
    for i in 0..n as usize {
        // SAFETY: contrato da função.
        unsafe {
            let count = counts.add(i).read();
            Polyline(hdc, p, count as i32);
            p = p.add(count as usize);
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PolyPolygon(hdc: usize, mut p: *const Point, counts: *const i32, n: i32) -> i32 {
    for i in 0..n.max(0) as usize {
        // SAFETY: idem.
        unsafe {
            let count = counts.add(i).read();
            Polygon(hdc, p, count);
            p = p.add(count.max(0) as usize);
        }
    }
    1
}
/// Contorno de uma região, com a espessura dada.
#[unsafe(no_mangle)]
pub extern "system" fn FrameRgn(hdc: usize, region: usize, brush: usize, w: i32, h: i32) -> i32 {
    let mut s = state();
    let Some(all) = s.region(region).cloned() else { return 0 };
    let sides = [(w, 0), (-w, 0), (0, h), (0, -h)];
    let inside = sides.iter().fold(all.clone(), |r, &(x, y)| r.meet_all(&all.shift(sane(x), sane(y))));
    let Some((p, look)) = s.place(hdc) else { return 1 };
    let brush = s.brush(brush, Some(&look));
    for r in all.minus_all(&inside).rects() {
        s.fill_brush(&p, &look, &p.rect(r), &brush);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Polygon(hdc: usize, p: *const Point, n: i32) -> i32 {
    // SAFETY: contrato da função.
    let list = unsafe { points(p, n) };
    {
        let mut s = state();
        if let Some((p, look)) = s.place(hdc) {
            let brush = s.brush(look.brush, Some(&look));
            let list: Vec<_> = list.iter().map(|q| (sane(q.x) + p.x, sane(q.y) + p.y)).collect();
            let top = list.iter().map(|q| q.1).min().unwrap_or(0).max(0);
            let bottom = list.iter().map(|q| q.1).max().unwrap_or(0).min(p.view.h);
            for r in polygon_rows(&list, top, bottom) {
                s.fill_brush(&p, &look, &r, &brush);
            }
        }
    }
    lines(hdc, list.iter().copied(), true);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn Rectangle(hdc: usize, l: i32, t: i32, r: i32, b: i32) -> i32 {
    state().shape(hdc, Rect::new(l, t, r, b).ordered(), |r, _| (r.l < r.r).then_some((r.l, r.r))).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn Ellipse(hdc: usize, l: i32, t: i32, r: i32, b: i32) -> i32 {
    state().shape(hdc, Rect::new(l, t, r, b).ordered(), ellipse_row).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn RoundRect(hdc: usize, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> i32 {
    let outer = Rect::new(l, t, r, b).ordered();
    let (w, h) = (sane(w), sane(h));
    let row = move |r: &Rect, y: i32| {
        // O contorno de dentro tem cantos menores.
        let less = 2 * (r.l - outer.l).abs().min(1);
        rounded_row(r, y, w - less, h - less)
    };
    state().shape(hdc, outer, row).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn SetPixel(hdc: usize, x: i32, y: i32, color: u32) -> u32 {
    let mut s = state();
    let Some((p, _)) = s.place(hdc) else { return u32::MAX };
    let (x, y) = (sane(x) + p.x, sane(y) + p.y);
    s.dot(&p, x, y, swap(color), PATCOPY);
    s.touched(&p, &Rect::sized(x, y, 1, 1));
    if p.clip.contains(x, y) { color & 0xff_ffff } else { u32::MAX }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelV(hdc: usize, x: i32, y: i32, color: u32) -> i32 {
    (SetPixel(hdc, x, y, color) != u32::MAX).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn GetPixel(hdc: usize, x: i32, y: i32) -> u32 {
    let mut s = state();
    let Some((p, _)) = s.place(hdc) else { return u32::MAX };
    let (x, y) = (sane(x) + p.x, sane(y) + p.y);
    if !p.clip.contains(x, y) {
        return u32::MAX;
    }
    let mut v = [0];
    p.view.read(x, y, &mut v);
    swap(v[0])
}

// ---- imagens ----

/// Imagem de um DC e a área pedida dela, em pontos da imagem, com a cor de fundo.
fn source(s: &mut State, hdc: usize, r: Rect) -> Option<(View, Rect, u32)> {
    let (p, look) = s.place(hdc)?;
    let r = p.rect(&r);
    Some((p.view, r, look.back))
}
#[unsafe(no_mangle)]
pub extern "system" fn StretchBlt(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    op: u32,
) -> i32 {
    // CAPTUREBLT e NOMIRRORBITMAP não mudam nada aqui.
    let op = op & 0x3fff_ffff;
    if !uses(op >> 16 & 0xff, 2) {
        return PatBlt(hdc, x, y, w, h, op);
    }
    let mut s = state();
    if let Some((view, area, back)) = source(&mut s, from, Rect::sized(sx, sy, sw, sh)) {
        s.blit(hdc, Rect::sized(x, y, w, h), &view, area, back, op);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn BitBlt(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    op: u32,
) -> i32 {
    StretchBlt(hdc, x, y, w, h, from, sx, sy, w, h, op)
}
#[unsafe(no_mangle)]
pub extern "system" fn TransparentBlt(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    key: u32,
) -> i32 {
    let mut s = state();
    let Some((view, area, _)) = source(&mut s, from, Rect::sized(sx, sy, sw, sh)) else { return 1 };
    let Some((p, _)) = s.place(hdc) else { return 1 };
    let (to, key) = (p.rect(&Rect::sized(x, y, w, h)), swap(key));
    s.copy(&p, to, &Source { view: &view, area }, true, |_, _, new, old| {
        new.iter_mut().zip(old).filter(|(n, _)| **n & 0xff_ffff == key).for_each(|(n, &o)| *n = o);
    });
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GdiTransparentBlt(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    key: u32,
) -> i32 {
    TransparentBlt(hdc, x, y, w, h, from, sx, sy, sw, sh, key)
}
/// `blend`: BLENDFUNCTION em quatro bytes: operação, zero, opacidade e formato.
#[unsafe(no_mangle)]
pub extern "system" fn AlphaBlend(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    blend: u32,
) -> i32 {
    let mut s = state();
    if let Some((view, area, _)) = source(&mut s, from, Rect::sized(sx, sy, sw, sh)) {
        s.blend_image(hdc, Rect::sized(x, y, w, h), &view, area, blend);
    }
    1
}
impl State {
    /// O trabalho de `AlphaBlend`, com uma imagem que não precisa estar em um DC.
    pub fn blend_image(&mut self, hdc: usize, to: Rect, view: &View, area: Rect, blend: u32) {
        let Some((p, _)) = self.place(hdc) else { return };
        let to = p.rect(&to);
        let (opacity, own) = (blend >> 16 & 0xff, blend >> 24 & 1 != 0);
        self.copy(&p, to, &Source { view, area }, true, |_, _, new, old| {
            for (n, &o) in new.iter_mut().zip(old) {
                let alpha = if own { (*n >> 24) * opacity / 255 } else { opacity };
                // As cores da origem já vêm multiplicadas pela opacidade dela.
                *n = [24, 16, 8, 0].iter().fold(0, |v, &i| {
                    let part = |c: u32| c >> i & 255;
                    v | (part(*n) * opacity / 255 + part(o) * (255 - alpha) / 255).min(255) << i
                });
            }
        });
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GdiAlphaBlend(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: usize,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    blend: u32,
) -> i32 {
    AlphaBlend(hdc, x, y, w, h, from, sx, sy, sw, sh, blend)
}
/// Só os retângulos: `kind` 0 varia da esquerda para a direita, e 1, de cima para baixo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GradientFill(
    hdc: usize,
    vertices: *const (i32, i32, [u16; 4]),
    n: u32,
    mesh: *const [u32; 2],
    count: u32,
    kind: u32,
) -> i32 {
    if kind > 1 {
        return fail(NOT_SUPPORTED);
    }
    let mut s = state();
    let Some((p, look)) = s.place(hdc) else { return 1 };
    for i in 0..count as usize {
        // SAFETY: contrato da função. TRIVERTEX tem dois inteiros e quatro cores de 16 bits.
        let (a, b) = unsafe {
            let [a, b] = mesh.add(i).read();
            if a >= n || b >= n {
                return fail(INVALID_PARAMETER);
            }
            let vertex = |i: u32| vertices.cast::<[u16; 8]>().add(i as usize).read_unaligned();
            (vertex(a), vertex(b))
        };
        let at = |v: &[u16; 8]| {
            (
                sane((u32::from(v[1]) << 16 | u32::from(v[0])) as i32),
                sane((u32::from(v[3]) << 16 | u32::from(v[2])) as i32),
            )
        };
        let ((x1, y1), (x2, y2)) = (at(&a), at(&b));
        let r = p.rect(&Rect { l: x1, t: y1, r: x2, b: y2 }.ordered());
        let seen = r.meet(&p.clip.bounds());
        let (start, end, size) = if kind == 0 { (seen.l, seen.r, r.w()) } else { (seen.t, seen.b, r.h()) };
        for i in start..end {
            let from = i - if kind == 0 { r.l } else { r.t };
            let color = (4..7).fold(0u32, |c, k| {
                let (x, y) = (i64::from(a[k]), i64::from(b[k]));
                c << 8 | ((x + (y - x) * i64::from(from) / i64::from(size.max(1))) >> 8) as u32
            });
            let line = if kind == 0 { Rect { l: i, r: i + 1, ..seen } } else { Rect { t: i, b: i + 1, ..seen } };
            s.fill(&p, &look, &line, &Brush::Solid(color), PATCOPY);
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn StretchDIBits(
    hdc: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    bits: *const u8,
    info: *const u8,
    usage: u32,
    op: u32,
) -> i32 {
    // SAFETY: contrato da função; os pontos só são lidos.
    let Some((v, _)) = (unsafe { describe(info, usage, bits.cast_mut()) }) else {
        return fail(INVALID_PARAMETER);
    };
    if bits.is_null() {
        return 0;
    }
    let mut area = Rect::sized(sx, sy, sw, sh);
    if v.bottom_up {
        // Em uma imagem de baixo para cima, a posição na origem também conta de baixo.
        (area.t, area.b) = (v.h - area.b, v.h - area.t);
    }
    state().blit(hdc, Rect::sized(x, y, w, h), &v, area, 0xff_ffff, op);
    v.h
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetDIBitsToDevice(
    hdc: usize,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    sx: i32,
    sy: i32,
    start: u32,
    lines: u32,
    bits: *const u8,
    info: *const u8,
    usage: u32,
) -> i32 {
    // SAFETY: contrato da função.
    let Some((mut v, _)) = (unsafe { describe(info, usage, bits.cast_mut()) }) else {
        return fail(INVALID_PARAMETER);
    };
    let (w, h) = (sane(w.min(1 << 24) as i32), sane(h.min(1 << 24) as i32));
    let mut area = Rect::sized(sx, sy, w, h);
    if v.bottom_up {
        (area.t, area.b) = (v.h - area.b, v.h - area.t);
    }
    // `bits` traz só algumas linhas, a partir de `start`.
    let lines = (lines.min(v.h as u32)) as i32;
    let start = start.min(v.h as u32) as i32;
    let above = if v.bottom_up { v.h - start - lines } else { start };
    v.h = lines;
    let area = area.shift(0, -above);
    if lines > 0 {
        state().blit(hdc, Rect::sized(x, y, w, h), &v, area, 0xff_ffff, SRCCOPY << 16);
    }
    lines
}

/// Imagem de um recurso ou de um arquivo já lido, começando por BITMAPINFOHEADER.
pub unsafe fn load_dib(info: *const u8) -> Option<bitmap::Bitmap> {
    // SAFETY: contrato das funções que chamam esta: os pontos vêm depois da descrição.
    let v = unsafe {
        let (_, after) = describe(info, 0, core::ptr::null_mut())?;
        describe(info, 0, info.add(after).cast_mut())?.0
    };
    let b = bitmap::Bitmap::color(v.w, v.h)?;
    let mut line = alloc::vec![0; v.w as usize];
    for y in 0..v.h {
        v.read(0, y, &mut line);
        b.view.write(0, y, &line);
    }
    Some(b)
}
pub fn load_bitmap(module: usize, name: *const u16) -> usize {
    const BITMAP: *const u16 = core::ptr::without_provenance(2);
    // SAFETY: a `kernel32` confere os recursos.
    unsafe {
        let entry = FindResourceW(module, name, BITMAP);
        if entry == 0 || SizeofResource(module, entry) < 40 {
            return 0;
        }
        let data = LoadResource(module, entry) as *const u8;
        load_dib(data).map_or(0, |b| state().add(Object::Bitmap(b)))
    }
}

/// Texto, ícone ou imagem, com a aparência de desligado se for pedido.
#[unsafe(no_mangle)]
pub extern "system" fn DrawStateW(
    hdc: usize,
    brush: usize,
    proc: usize,
    l: isize,
    w: usize,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> i32 {
    const OFF: u32 = 0x20;
    const FADED: u32 = 0x0080_0000;
    let off = flags & OFF != 0;
    match flags & 0xf {
        0 if proc != 0 => {
            // SAFETY: contrato da função: DRAWSTATEPROC. O DC passa a começar em (x, y).
            unsafe {
                let f: extern "system" fn(usize, isize, usize, i32, i32) -> i32 = core::mem::transmute(proc);
                let mut old = Point::default();
                gdi::OffsetViewportOrgEx(hdc, x, y, &mut old);
                let r = f(hdc, l, w, cx, cy);
                gdi::SetViewportOrgEx(hdc, old.x, old.y, core::ptr::null_mut());
                r
            }
        }
        kind @ (1 | 2) => {
            let old = gdi::SetTextColor(hdc, if off { gdi::GetSysColor(17) } else { gdi::GetTextColor(hdc) });
            let mode = gdi::SetBkMode(hdc, 1);
            let mut r =
                Rect { l: x, t: y, r: if cx > 0 { x + cx } else { 1 << 20 }, b: if cy > 0 { y + cy } else { 1 << 20 } };
            let n = if w == 0 { -1 } else { w as i32 };
            // SAFETY: contrato da função: um texto. DT_SINGLELINE, DT_NOCLIP e DT_NOPREFIX.
            unsafe { text::DrawTextW(hdc, l as *const u16, n, &mut r, 0x120 | if kind == 1 { 0x800 } else { 0 }) };
            gdi::SetBkMode(hdc, mode);
            gdi::SetTextColor(hdc, old);
            1
        }
        3 if off => {
            let Some((iw, ih)) = icons::size(l as usize) else { return 0 };
            // Pela metade da opacidade.
            icons::faded(
                hdc,
                Rect::sized(x, y, if cx > 0 { cx } else { iw }, if cy > 0 { cy } else { ih }),
                l as usize,
            );
            1
        }
        3 => icons::DrawIconEx(hdc, x, y, l as usize, cx, cy, 0, 0, 3),
        4 => {
            let mut s = state();
            let Some(v) = s.bitmap(l as usize).map(|b| b.view.clone()) else { return 0 };
            let to = Rect::sized(x, y, if cx > 0 { cx } else { v.w }, if cy > 0 { cy } else { v.h });
            let area = v.area();
            s.blend_image(hdc, to, &v, area, if off { FADED } else { 0xff_0000 });
            1
        }
        _ => {
            let _ = brush;
            0
        }
    }
}
