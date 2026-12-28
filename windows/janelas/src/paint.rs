//! O que precisa ser redesenhado, os DCs das janelas e a ida dos pontos para a tela.

use crate::bitmap::{Bitmap, View};
use crate::gdi::{Dc, Object, Target};
use crate::region::Region;
use crate::types::*;
use crate::*;
use alloc::boxed::Box;

impl State {
    /// Janela principal que contém `h` e a área de `h` dentro do conteúdo dela.
    pub fn in_root(&self, h: Hwnd, whole: bool) -> Option<(Hwnd, Rect)> {
        let w = self.windows.get(&h)?;
        if w.parent == 0 {
            let area = if whole { w.outer } else { w.inner };
            return Some((h, area.shift(-w.canvas.l, -w.canvas.t)));
        }
        let mut area = if whole { w.outer } else { w.inner };
        let mut at = w.parent;
        loop {
            let p = self.windows.get(&at)?;
            area = area.shift(p.inner.l, p.inner.t);
            if p.parent == 0 {
                return Some((at, area.shift(-p.canvas.l, -p.canvas.t)));
            }
            at = p.parent;
        }
    }

    /// A imagem do conteúdo de uma janela principal, criada quando falta.
    pub fn surface(&mut self, root: Hwnd) -> Option<View> {
        let w = self.windows.get_mut(&root)?;
        let (width, height) = (w.canvas.w().max(1), w.canvas.h().max(1));
        if w.surface.as_ref().is_none_or(|s| (s.view.w, s.view.h) != (width, height)) {
            let new = Bitmap::color(width, height)?;
            if let Some(old) = &w.surface {
                let mut row = alloc::vec![0; old.view.w.min(width) as usize];
                for y in 0..old.view.h.min(height) {
                    old.view.read(0, y, &mut row);
                    new.view.write(0, y, &row);
                }
            }
            w.surface = Some(new);
        }
        w.surface.as_ref().map(|s| s.view.clone())
    }

    /// Está visível, com tudo que a contém?
    pub fn is_visible(&self, h: Hwnd) -> bool {
        let mut at = h;
        while let Some(w) = self.windows.get(&at) {
            if w.style & ws::VISIBLE == 0 {
                return false;
            }
            if w.parent == 0 {
                return !w.message_only;
            }
            at = w.parent;
        }
        false
    }

    /// Onde `h` pode desenhar, em pontos da imagem da janela principal.
    pub fn visible_region(&self, h: Hwnd, whole: bool, over_children: bool) -> Region {
        if !self.is_visible(h) {
            return Region::default();
        }
        let Some((_, area)) = self.in_root(h, whole) else { return Region::default() };
        let mut region = Region::new(area);
        let mut at = h;
        while let Some(w) = self.windows.get(&at).filter(|w| w.parent != 0) {
            let (Some(p), Some((_, inside))) = (self.windows.get(&w.parent), self.in_root(w.parent, false)) else {
                break;
            };
            region = region.meet(&inside);
            if w.style & ws::CLIPSIBLINGS != 0 {
                for above in p.children.iter().take_while(|&&c| c != at) {
                    if let Some(a) = self.windows.get(above).filter(|a| a.style & ws::VISIBLE != 0) {
                        region = region.minus(&a.outer.shift(inside.l, inside.t));
                    }
                }
            }
            at = w.parent;
        }
        if !over_children
            && let Some(w) = self.windows.get(&h)
            && let Some((_, inside)) = self.in_root(h, false)
        {
            for c in w.children.iter().filter_map(|c| self.windows.get(c)) {
                if c.style & ws::VISIBLE != 0 && c.ex & ws::EX_TRANSPARENT == 0 {
                    region = region.minus(&c.outer.shift(inside.l, inside.t));
                }
            }
        }
        region
    }

    /// Marca uma área do conteúdo para redesenhar. `None` é toda.
    pub fn invalidate(&mut self, h: Hwnd, area: Option<Rect>, erase: bool, children: bool) {
        let Some(w) = self.windows.get_mut(&h) else { return };
        let all = Rect::sized(0, 0, w.inner.w(), w.inner.h());
        let r = area.map_or(all, |a| a.meet(&all));
        if area.is_none() {
            w.border_dirty = true;
        }
        if r.is_empty() || w.style & ws::VISIBLE == 0 || !w.redraw {
            return;
        }
        w.invalid = w.invalid.join(&r);
        w.erase |= erase;
        let owner = w.thread;
        // Quem desenha por cima das filhas as obriga a se redesenharem.
        if children || w.style & ws::CLIPCHILDREN == 0 {
            for c in w.children.clone() {
                let Some(x) = self.windows.get_mut(&c) else { continue };
                if x.outer.meet(&r).is_empty() {
                    continue;
                }
                x.border_dirty = true;
                let inside = r.shift(-x.inner.l, -x.inner.t);
                self.invalidate(c, Some(inside), true, true);
            }
        }
        self.signal(owner);
    }
    /// Marca, na janela que a contém, a área ocupada por uma filha.
    pub fn uncover(&mut self, h: Hwnd) {
        let Some((parent, area)) = self.windows.get(&h).map(|w| (w.parent, w.outer)) else { return };
        if parent != 0 {
            self.invalidate(parent, Some(area), true, true);
        }
    }

    /// Primeira janela da thread com algo a redesenhar. Entre irmãs, a da frente vem antes, como
    /// no Windows: as que ficam sobre uma aba criada primeiro contam com isso.
    pub fn next_paint(&self, thread: u32) -> Option<Hwnd> {
        self.tops.iter().find_map(|&t| self.unpainted(t, thread))
    }
    fn unpainted(&self, h: Hwnd, thread: u32) -> Option<Hwnd> {
        let w = self.windows.get(&h)?;
        if w.style & ws::VISIBLE == 0 || w.message_only {
            return None;
        }
        if w.thread == thread && !w.invalid.is_empty() {
            return Some(h);
        }
        w.children.iter().find_map(|&c| self.unpainted(c, thread))
    }

    fn new_dc(&mut self, h: Hwnd, whole: bool) -> usize {
        let over = self.windows.get(&h).is_none_or(|w| w.style & ws::CLIPCHILDREN == 0);
        let mut dc = Box::new(Dc::new(Target::Window(h, whole)));
        dc.over_children = over;
        self.add(Object::Dc(dc))
    }
}

/// Leva à tela o que foi desenhado nas janelas.
pub fn flush() {
    let mut s = state();
    let tops = s.tops.clone();
    for h in tops {
        let Some(w) = s.windows.get_mut(&h).filter(|w| w.kernel != 0 && !w.dirty.is_empty()) else { continue };
        let r = core::mem::take(&mut w.dirty);
        let Some(v) = w.surface.as_ref().map(|b| &b.view) else { continue };
        let r = r.meet(&v.area());
        if !r.is_empty() {
            // SAFETY: a área está dentro da imagem, de 32 bits e de cima para baixo.
            let from = unsafe { v.bits.add(r.t as usize * v.stride + r.l as usize * 4) };
            kernel::present(w.kernel, [r.l, r.t, r.w(), r.h()], from, (v.stride / 4) as i32);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDC(h: Hwnd) -> usize {
    let mut s = state();
    if h != 0 {
        let Some(w) = s.windows.get(&h) else { return fail(INVALID_WINDOW) as usize };
        if w.own_dc != 0 {
            return w.own_dc;
        }
        if w.class_style & class::OWN_DC != 0 {
            let dc = s.new_dc(h, false);
            if let Some(d) = s.dc(dc) {
                d.kept = true;
            }
            if let Some(w) = s.windows.get_mut(&h) {
                w.own_dc = dc;
            }
            return dc;
        }
    }
    s.new_dc(h, false)
}
/// DCX_WINDOW (1) inclui a borda, e DCX_CLIPCHILDREN (8) poupa as filhas.
#[unsafe(no_mangle)]
pub extern "system" fn GetDCEx(h: Hwnd, region: usize, flags: u32) -> usize {
    let mut s = state();
    if h != 0 && !s.windows.contains_key(&h) {
        return fail(INVALID_WINDOW) as usize;
    }
    let clip = s.region(region).cloned();
    let dc = s.new_dc(h, flags & 1 != 0);
    if let Some(d) = s.dc(dc) {
        d.over_children &= flags & 8 == 0;
        d.look.clip = clip;
    }
    dc
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDC(h: Hwnd) -> usize {
    GetDCEx(h, 0, 1)
}
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseDC(_: Hwnd, dc: usize) -> i32 {
    {
        let mut s = state();
        match s.dc(dc) {
            None => return 0,
            Some(d) if d.kept => {}
            Some(_) => _ = s.objects.remove(&dc),
        }
    }
    flush();
    1
}

/// PAINTSTRUCT.
#[repr(C)]
pub struct Paint {
    dc: usize,
    erase: i32,
    area: Rect,
    reserved: [i32; 10],
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn BeginPaint(h: Hwnd, out: *mut Paint) -> usize {
    let (dc, area, erase, border) = {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) as usize };
        let area = core::mem::take(&mut w.invalid);
        let (erase, border) = (core::mem::take(&mut w.erase), core::mem::take(&mut w.border_dirty));
        let border = border && (w.canvas != w.inner);
        let own = w.own_dc;
        // As filhas são desenhadas depois, até as que já se desenharam por conta própria.
        if w.style & ws::CLIPCHILDREN == 0 && !w.children.is_empty() && !area.is_empty() {
            for c in w.children.clone() {
                let Some(inside) = s.windows.get(&c).map(|x| area.meet(&x.outer).shift(-x.inner.l, -x.inner.t)) else {
                    continue;
                };
                if !inside.is_empty() {
                    s.invalidate(c, Some(inside), true, true);
                }
            }
        }
        let dc = if own != 0 { own } else { s.new_dc(h, false) };
        if let Some(d) = s.dc(dc) {
            d.paint = Some(area);
        }
        (dc, area, erase, border)
    };
    if border {
        send::send(h, wm::NCPAINT, 1, 0);
    }
    let left = erase && send::send(h, wm::ERASEBKGND, dc, 0) == 0;
    // SAFETY: contrato da função.
    unsafe { out.write(Paint { dc, erase: left.into(), area, reserved: [0; 10] }) };
    dc
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EndPaint(h: Hwnd, p: *const Paint) -> i32 {
    // SAFETY: contrato da função.
    let dc = unsafe { (*p).dc };
    if let Some(d) = state().dc(dc) {
        d.paint = None;
    }
    ReleaseDC(h, dc);
    1
}

unsafe fn optional(r: *const Rect) -> Option<Rect> {
    // SAFETY: contrato das funções que chamam esta.
    if r.is_null() { None } else { Some(unsafe { r.read() }.tame()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InvalidateRect(h: Hwnd, r: *const Rect, erase: i32) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { optional(r) };
    let mut s = state();
    if h == 0 {
        s.tops.clone().into_iter().for_each(|t| s.invalidate(t, None, true, true));
        return 1;
    }
    s.invalidate(h, r, erase != 0, false);
    s.windows.contains_key(&h).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn InvalidateRgn(h: Hwnd, region: usize, erase: i32) -> i32 {
    let mut s = state();
    let area = s.region(region).map(Region::bounds);
    s.invalidate(h, area, erase != 0, false);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ValidateRect(h: Hwnd, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { optional(r) };
    let mut s = state();
    let Some(w) = s.windows.get_mut(&h) else { return 0 };
    // A área é guardada como um retângulo só: tirar um pedaço do meio não a diminui.
    let left = r.map_or(Rect::EMPTY, |r| Region::new(w.invalid).minus(&r).bounds());
    w.invalid = left;
    if left.is_empty() {
        w.erase = false;
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn ValidateRgn(h: Hwnd, region: usize) -> i32 {
    let area = state().region(region).map(Region::bounds);
    // SAFETY: variável local.
    unsafe { ValidateRect(h, area.as_ref().map_or(core::ptr::null(), |r| r)) }
}
#[unsafe(no_mangle)]
pub extern "system" fn UpdateWindow(h: Hwnd) -> i32 {
    let me = thread();
    // Só as que estavam pendentes: um programa que se marca de novo ao desenhar não prende
    // esta função.
    for _ in 0..256 {
        let Some(next) = state().unpainted(h, me) else { break };
        send::send(next, wm::PAINT, 0, 0);
        if state().windows.get(&next).is_some_and(|w| !w.invalid.is_empty()) {
            break;
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RedrawWindow(h: Hwnd, r: *const Rect, region: usize, flags: u32) -> i32 {
    const INVALIDATE: u32 = 1;
    const ERASE: u32 = 4;
    const VALIDATE: u32 = 8;
    const ALL_CHILDREN: u32 = 0x80;
    const UPDATE_NOW: u32 = 0x100;
    const ERASE_NOW: u32 = 0x200;
    // SAFETY: contrato da função.
    let r = unsafe { optional(r) };
    {
        let mut s = state();
        let area = s.region(region).map(Region::bounds).or(r);
        if flags & INVALIDATE != 0 {
            s.invalidate(h, area, flags & ERASE != 0, flags & ALL_CHILDREN != 0);
        }
    }
    if flags & VALIDATE != 0 {
        // SAFETY: variável local.
        unsafe { ValidateRect(h, r.as_ref().map_or(core::ptr::null(), |r| r)) };
    }
    if flags & (UPDATE_NOW | ERASE_NOW) != 0 {
        UpdateWindow(h);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetUpdateRect(h: Hwnd, out: *mut Rect, _erase: i32) -> i32 {
    let s = state();
    let r = s.windows.get(&h).map_or(Rect::EMPTY, |w| w.invalid);
    if !out.is_null() {
        // SAFETY: contrato da função.
        unsafe { out.write(r) };
    }
    (!r.is_empty()).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn GetUpdateRgn(h: Hwnd, region: usize, _erase: i32) -> i32 {
    let mut s = state();
    let r = s.windows.get(&h).map_or(Rect::EMPTY, |w| w.invalid);
    let Some(Object::Region(x)) = s.objects.get_mut(&region) else { return 0 };
    *x = Region::new(r);
    x.kind()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ScrollWindowEx(
    h: Hwnd,
    dx: i32,
    dy: i32,
    area: *const Rect,
    clip: *const Rect,
    region: usize,
    out: *mut Rect,
    flags: u32,
) -> i32 {
    // SAFETY: contrato da função.
    let (area, clip) = unsafe { (optional(area), optional(clip)) };
    let (dx, dy) = (sane(dx), sane(dy));
    let all = {
        let s = state();
        let Some(w) = s.windows.get(&h) else { return 0 };
        Rect::sized(0, 0, w.inner.w(), w.inner.h())
    };
    let within = clip.unwrap_or(all).meet(&all);
    let from = area.unwrap_or(all).meet(&all);
    let to = from.shift(dx, dy).meet(&within);
    let dc = GetDCEx(h, 0, 0);
    draw::BitBlt(dc, to.l, to.t, to.w(), to.h(), dc, to.l - dx, to.t - dy, 0xcc_0020);
    ReleaseDC(h, dc);
    let exposed = Region::new(from.meet(&within)).minus(&to);
    let mut s = state();
    if flags & 1 != 0 {
        // SW_SCROLLCHILDREN
        for c in s.windows.get(&h).map(|w| w.children.clone()).unwrap_or_default() {
            if let Some(w) = s.windows.get_mut(&c).filter(|w| area.is_none_or(|a| !a.meet(&w.outer).is_empty())) {
                (w.outer, w.inner) = (w.outer.shift(dx, dy), w.inner.shift(dx, dy));
                w.canvas = w.outer;
            }
        }
    }
    if flags & 2 != 0 {
        // SW_INVALIDATE. O que já estava marcado se moveu junto.
        let pending = s.windows.get(&h).map_or(Rect::EMPTY, |w| w.invalid).shift(dx, dy);
        s.invalidate(h, Some(exposed.bounds().join(&pending.meet(&within))), flags & 4 != 0, false);
    }
    let kind = exposed.kind();
    if !out.is_null() {
        // SAFETY: idem.
        unsafe { out.write(exposed.bounds()) };
    }
    if let Some(Object::Region(r)) = s.objects.get_mut(&region) {
        *r = exposed;
    }
    kind
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ScrollWindow(h: Hwnd, dx: i32, dy: i32, area: *const Rect, clip: *const Rect) -> i32 {
    let children = u32::from(area.is_null());
    // SAFETY: idem.
    unsafe { ScrollWindowEx(h, dx, dy, area, clip, 0, core::ptr::null_mut(), children | 2 | 4) };
    1
}
constant! {
    LockWindowUpdate(Hwnd) -> i32 = 1;
    ExcludeUpdateRgn(usize, Hwnd) -> i32 = 2;
    PaintDesktop(usize) -> i32 = 0;
    PrintWindow(Hwnd, usize, u32) -> i32 = 0;
}

/// Mostra uma imagem do Vulkan no conteúdo de uma janela, sem passar pela cópia daqui. O passo
/// entre linhas é em pontos, e a imagem tem de cobrir tudo o que ele alcança. Usada
/// pela `vulkan-1.dll`. Zero se a janela não existe mais ou está escondida.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoPresent(h: Hwnd, w: i32, height: i32, pixels: *const u8, stride: i32) -> i32 {
    let id = {
        let mut s = state();
        let Some((root, area)) = s.in_root(h, false) else { return 0 };
        let Some(x) = s.windows.get_mut(&root).filter(|x| x.kernel != 0) else { return 0 };
        x.dirty = Rect::EMPTY;
        (x.kernel, area)
    };
    kernel::present(id.0, [id.1.l, id.1.t, w, height], pixels, stride).into()
}
