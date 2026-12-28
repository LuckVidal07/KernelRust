//! Regiões: conjuntos de retângulos que não se cruzam.

use crate::types::*;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region(Vec<Rect>);

impl Region {
    pub fn new(r: Rect) -> Self {
        Self(if r.is_empty() { Vec::new() } else { vec![r] })
    }
    pub fn rects(&self) -> &[Rect] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn bounds(&self) -> Rect {
        self.0.iter().fold(Rect::EMPTY, |a, b| a.join(b))
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.0.iter().any(|r| r.contains(x, y))
    }
    pub fn shift(&self, x: i32, y: i32) -> Self {
        Self(self.0.iter().map(|r| r.shift(x, y)).collect())
    }
    pub fn meet(&self, r: &Rect) -> Self {
        Self(self.0.iter().map(|a| a.meet(r)).filter(|m| !m.is_empty()).collect())
    }
    pub fn meet_all(&self, o: &Self) -> Self {
        Self(o.0.iter().flat_map(|r| self.meet(r).0).collect())
    }
    pub fn minus(&self, r: &Rect) -> Self {
        let mut out = Vec::new();
        for a in &self.0 {
            let m = a.meet(r);
            if m.is_empty() {
                out.push(*a);
                continue;
            }
            // Acima, abaixo e aos lados do que sai.
            let parts = [
                Rect { b: m.t, ..*a },
                Rect { t: m.b, ..*a },
                Rect { r: m.l, ..m_rows(a, &m) },
                Rect { l: m.r, ..m_rows(a, &m) },
            ];
            out.extend(parts.into_iter().filter(|p| !p.is_empty()));
        }
        Self(out)
    }
    pub fn minus_all(&self, o: &Self) -> Self {
        o.0.iter().fold(self.clone(), |a, r| a.minus(r))
    }
    pub fn join(&self, o: &Self) -> Self {
        let mut out = o.minus_all(self);
        out.0.extend_from_slice(&self.0);
        out
    }
    /// SIMPLEREGION, COMPLEXREGION ou NULLREGION.
    pub fn kind(&self) -> i32 {
        match self.0.len() {
            0 => 1,
            1 => 2,
            _ => 3,
        }
    }
    /// Trechos de uma linha cada, que não se cruzam.
    pub fn from_rows(rows: Vec<Rect>) -> Self {
        Self(rows)
    }
    /// Um círculo achatado, linha por linha.
    pub fn ellipse(r: Rect) -> Self {
        Self((r.t..r.b).filter_map(|y| ellipse_row(&r, y).map(|(l, x)| Rect { l, r: x, t: y, b: y + 1 })).collect())
    }
}

/// As linhas de `m` na largura de `a`.
fn m_rows(a: &Rect, m: &Rect) -> Rect {
    Rect { t: m.t, b: m.b, ..*a }
}

/// Início e fim de uma elipse na linha `y`.
pub fn ellipse_row(r: &Rect, y: i32) -> Option<(i32, i32)> {
    let (w, h) = (i64::from(r.w()), i64::from(r.h()));
    let dy = 2 * i64::from(y - r.t) + 1 - h;
    let rest = h * h - dy * dy;
    if w <= 0 || rest <= 0 {
        return None;
    }
    // Largura da linha: w * raiz(1 - (dy/h)²).
    let width = ((w * w).checked_mul(rest)? / (h * h)).isqrt();
    let side = ((w - width + 1) / 2) as i32;
    (r.l + side < r.r - side).then_some((r.l + side, r.r - side))
}
