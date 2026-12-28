//! Ícones: ler dos recursos, criar a partir de imagens e desenhar. Os ponteiros próprios de um
//! programa também passam por aqui, mas na tela vale sempre um dos prontos do sistema.

use crate::bitmap::{Bitmap, View, describe, stride};
use crate::gdi::Object;
use crate::types::*;
use crate::*;
use alloc::rc::Rc;

/// Uma imagem com transparência. As cores não vêm multiplicadas pela opacidade.
#[derive(Clone)]
pub struct Icon {
    w: i32,
    h: i32,
    /// O ponto que aponta, em um ponteiro.
    hot: Option<(u16, u16)>,
    points: Rc<[u32]>,
    /// De onde veio, se é do sistema ou de `LoadIcon`: fica até o fim do programa.
    shared: Option<(usize, Vec<u16>, i32)>,
}

const ICON: usize = 3;
const CURSOR: usize = 1;
/// Somado ao tipo de uma imagem, é o do grupo dela.
const GROUP: usize = 11;
/// Tamanho comum de um ícone.
const SIZE: i32 = 32;

impl Icon {
    fn new(w: i32, h: i32, points: Vec<u32>) -> Self {
        Self { w, h, hot: None, points: points.into(), shared: None }
    }
    /// Lê uma imagem de ícone: um DIB com o dobro da altura, as cores e depois a máscara.
    unsafe fn read(p: *const u8, len: usize) -> Option<Self> {
        // SAFETY: contrato das funções que chamam esta: `len` bytes, que contêm toda a imagem.
        unsafe {
            if len < 40 || p.cast::<u32>().read_unaligned() < 40 {
                return None;
            }
            let (v, after) = describe(p, 0, core::ptr::null_mut())?;
            let (w, h) = (v.w, v.h / 2);
            let bits = p.add(after).cast_mut();
            let mask_line = stride(w, 1);
            if h == 0 || after + v.stride * h as usize > len {
                return None;
            }
            let has_mask = after + (v.stride + mask_line) * h as usize <= len;
            let mask = bits.add(v.stride * h as usize);
            let view = View { h, bits, ..v };
            let mut out = alloc::vec![0u32; (w * h) as usize];
            for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
                view.read(0, y as i32, row);
            }
            if view.bpp < 32 || out.iter().all(|c| c >> 24 == 0) {
                for (i, c) in out.iter_mut().enumerate() {
                    let (x, y) = (i % w as usize, i / w as usize);
                    let line = (h as usize - 1 - y) * mask_line;
                    let clear = has_mask && mask.add(line + x / 8).read() >> (7 - x % 8) & 1 != 0;
                    *c = if clear { 0 } else { *c & 0xff_ffff | 0xff00_0000 };
                }
            }
            Some(Self::new(w, h, out))
        }
    }
    /// Outro tamanho: cada ponto é a média dos que ele cobre.
    fn scaled(&self, w: i32, h: i32) -> Self {
        let (w, h) = (w.clamp(1, 1024), h.clamp(1, 1024));
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let span = |i: i32, out: i32, size: i32| {
            let a = i * size / out;
            a..(((i + 1) * size + out - 1) / out).clamp(a + 1, size.max(a + 1))
        };
        let mut points = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut n) = ([0u32; 4], 0);
                for sy in span(y, h, self.h) {
                    for sx in span(x, w, self.w) {
                        let c = self.points[(sy * self.w + sx) as usize];
                        let a = c >> 24;
                        sum[3] += a;
                        (0..3).for_each(|i| sum[i] += (c >> (8 * i) & 0xff) * a);
                        n += 1;
                    }
                }
                let part = |i: usize| sum[i].checked_div(sum[3]).unwrap_or(0) << (8 * i);
                points.push((sum[3] / n) << 24 | part(0) | part(1) | part(2));
            }
        }
        Self { w, h, points: points.into(), ..self.clone() }
    }
    /// A imagem na forma que `AlphaBlend` pede.
    fn multiplied(&self) -> Option<Bitmap> {
        let b = Bitmap::color(self.w, self.h)?;
        for (y, row) in self.points.chunks_exact(self.w as usize).enumerate() {
            let line: Vec<u32> = row
                .iter()
                .map(|c| {
                    let a = c >> 24;
                    let part = |i: u32| (c >> i & 0xff) * a / 255 << i;
                    a << 24 | part(0) | part(8) | part(16)
                })
                .collect();
            b.view.write(0, y as i32, &line);
        }
        Some(b)
    }
}

// ---- os do sistema ----

/// Desenha um dos ícones prontos: um círculo, ou um triângulo, e um sinal.
fn system(n: usize, size: i32) -> Icon {
    const FINE: i32 = 4;
    type Shape = fn(f32, f32) -> bool;
    let bar = |x: f32, y: f32, l: f32, t: f32, r: f32, b: f32| x >= l && x < r && y >= t && y < b;
    let circle: Shape = |x, y| (x - 0.5) * (x - 0.5) + (y - 0.5) * (y - 0.5) < 0.23;
    let triangle: Shape = |x, y| y < 0.94 && y > 0.06 && libm::fabsf(x - 0.5) < (y - 0.02) * 0.54;
    let window: Shape = |x, y| (0.06..0.94).contains(&x) && (0.12..0.88).contains(&y);
    let (shape, color, ink): (Shape, u32, u32) = match n {
        32513 => (circle, 0xd1_3438, 0xff_ffff),
        32514 | 32516 => (circle, 0x00_78d7, 0xff_ffff),
        32515 => (triangle, 0xff_c83d, 0x20_2020),
        _ => (window, 0x3a_4a68, 0xf4_f6fa),
    };
    let sign = |x: f32, y: f32| match n {
        32513 => {
            let (u, v) = (x - 0.5, y - 0.5);
            libm::fabsf(u) < 0.2 && libm::fabsf(v) < 0.2 && libm::fabsf(libm::fabsf(u) - libm::fabsf(v)) < 0.055
        }
        32514 => {
            // Um arco, a haste e o ponto.
            let d = libm::sqrtf((x - 0.5) * (x - 0.5) + (y - 0.38) * (y - 0.38));
            (0.085..0.165).contains(&d) && (y < 0.4 || x > 0.5) && !(x < 0.5 && y > 0.36)
                || bar(x, y, 0.46, 0.5, 0.54, 0.62)
                || bar(x, y, 0.46, 0.68, 0.54, 0.77)
        }
        32515 => bar(x, y, 0.455, 0.36, 0.545, 0.66) || bar(x, y, 0.455, 0.73, 0.545, 0.82),
        32516 => bar(x, y, 0.455, 0.42, 0.545, 0.76) || bar(x, y, 0.455, 0.25, 0.545, 0.34),
        _ => bar(x, y, 0.12, 0.3, 0.88, 0.82),
    };
    let mut points = Vec::with_capacity((size * size) as usize);
    for i in 0..size * size {
        let (mut on, mut marked) = (0, 0);
        for k in 0..FINE * FINE {
            let at = |v: i32, k: i32| ((v * FINE + k) as f32 + 0.5) / (size * FINE) as f32;
            let (x, y) = (at(i % size, k % FINE), at(i / size, k / FINE));
            if shape(x, y) {
                on += 1;
                marked += u32::from(sign(x, y));
            }
        }
        let all = (FINE * FINE) as u32;
        let mix = |s: u32| {
            let (a, b) = (color >> s & 0xff, ink >> s & 0xff);
            ((a * (on - marked) + b * marked).checked_div(on).unwrap_or(0)) << s
        };
        points.push((on * 255 / all) << 24 | mix(16) | mix(8) | mix(0));
    }
    Icon::new(size, size, points)
}

// ---- recursos ----

/// A melhor imagem de um grupo para um tamanho: a menor que o cobre ou, se não houver, a maior.
unsafe fn best(p: *const u8, len: usize, size: i32, cursor: bool) -> Option<u16> {
    // SAFETY: contrato das funções que chamam esta: um grupo com `len` bytes.
    let b = unsafe { core::slice::from_raw_parts(p, len) };
    let n = usize::from(u16::from_le_bytes([*b.get(4)?, *b.get(5)?]));
    let entries = b.get(6..)?.chunks_exact(14).take(n);
    let rank = |e: &&[u8]| {
        let w = if cursor { i32::from(u16::from_le_bytes([e[0], e[1]])) } else { i32::from(e[0]) };
        let w = if w == 0 { 256 } else { w };
        let depth = u16::from_le_bytes([e[6], e[7]]);
        // As de 256 pontos vêm em PNG, que não é lido aqui.
        (w < 256, w >= size, if w >= size { -w } else { w }, depth)
    };
    entries.max_by_key(rank).map(|e| u16::from_le_bytes([e[12], e[13]]))
}
unsafe fn resource(module: usize, name: *const u16, kind: usize) -> Option<(*const u8, usize)> {
    // SAFETY: a `kernel32` confere os recursos.
    unsafe {
        let entry = FindResourceW(module, name, core::ptr::without_provenance(kind));
        let len = if entry == 0 { 0 } else { SizeofResource(module, entry) as usize };
        (len > 0).then(|| (LoadResource(module, entry) as *const u8, len))
    }
}
unsafe fn from_bytes(p: *const u8, len: usize, cursor: bool) -> Option<Icon> {
    // SAFETY: contrato das funções que chamam esta. Um ponteiro começa pelo ponto que aponta.
    unsafe {
        if !cursor {
            return Icon::read(p, len);
        }
        let hot = p.cast::<[u16; 2]>().read_unaligned();
        let icon = Icon::read(p.add(4), len.checked_sub(4)?)?;
        Some(Icon { hot: Some((hot[0], hot[1])), ..icon })
    }
}
/// Carrega um ícone ou ponteiro pelo nome. `size` zero: o tamanho em que estiver.
unsafe fn load(module: usize, name: *const u16, size: i32, cursor: bool) -> Option<Icon> {
    let kind = if cursor { CURSOR } else { ICON };
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let (group, len) = resource(module, name, kind + GROUP)?;
        let id = best(group, len, if size == 0 { SIZE } else { size }, cursor)?;
        let (p, len) = resource(module, core::ptr::without_provenance(id.into()), kind)?;
        let icon = from_bytes(p, len, cursor)?;
        Some(if size == 0 { icon } else { icon.scaled(size, size) })
    }
}
/// `shared`: o mesmo pedido devolve sempre o mesmo handle.
unsafe fn load_handle(module: usize, name: *const u16, size: i32, shared: bool, cursor: bool) -> usize {
    // SAFETY: contrato das funções que chamam esta.
    let key = match unsafe { Name::wide(name) } {
        Name::Number(n) => alloc::vec![0, n],
        Name::Text(t) => t,
    };
    let key = (module, key, size);
    if shared {
        let s = state();
        let known = s.objects.iter().find(|(_, o)| matches!(o, Object::Icon(i) if i.shared.as_ref() == Some(&key)));
        if let Some((h, _)) = known {
            return *h;
        }
    }
    let icon = match name.addr() {
        n @ 32512..=32518 if module == 0 && !cursor => Some(system(n, if size == 0 { SIZE } else { size })),
        // SAFETY: idem.
        _ => unsafe { load(module, name, size, cursor) },
    };
    let Some(icon) = icon else { return fail(1814) as usize };
    let shared = (shared || module == 0).then_some(key);
    state().add(Object::Icon(Icon { shared, ..icon }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadIconW(module: usize, name: *const u16) -> usize {
    // SAFETY: contrato da função.
    unsafe { load_handle(module, name, SIZE, true, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadIconA(module: usize, name: *const u8) -> usize {
    // SAFETY: idem.
    unsafe { LoadIconW(module, Name::narrow(name).ended()) }
}
/// `LoadImage` para ícones e ponteiros.
pub unsafe fn load_image(module: usize, name: *const u16, w: i32, flags: u32, cursor: bool) -> usize {
    const FROM_FILE: u32 = 0x10;
    const DEFAULT_SIZE: u32 = 0x40;
    const SHARED: u32 = 0x8000;
    if flags & FROM_FILE != 0 {
        return fail(NOT_SUPPORTED) as usize;
    }
    let size = if w == 0 && flags & DEFAULT_SIZE != 0 { SIZE } else { w.clamp(0, 1024) };
    // SAFETY: contrato das funções que chamam esta.
    unsafe { load_handle(module, name, size, flags & SHARED != 0, cursor) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadIconMetric(module: usize, name: *const u16, metric: i32, out: *mut usize) -> u32 {
    // SAFETY: contrato da função.
    unsafe {
        let h = load_handle(module, name, if metric == 0 { 16 } else { SIZE }, false, false);
        out.write(h);
        if h != 0 { 0 } else { 0x8007_0716 }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadIconWithScaleDown(
    m: usize,
    name: *const u16,
    w: i32,
    _: i32,
    out: *mut usize,
) -> u32 {
    // SAFETY: idem.
    unsafe {
        let h = load_handle(m, name, w.clamp(1, 1024), false, false);
        out.write(h);
        if h != 0 { 0 } else { 0x8007_0716 }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LookupIconIdFromDirectoryEx(p: *const u8, icon: i32, w: i32, _: i32, _: u32) -> i32 {
    // SAFETY: contrato da função: o cabeçalho diz quantas imagens vêm depois.
    unsafe {
        let n = usize::from(p.add(4).cast::<u16>().read_unaligned());
        best(p, 6 + n * 14, if w == 0 { SIZE } else { w }, icon == 0).map_or(0, i32::from)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LookupIconIdFromDirectory(p: *const u8, icon: i32) -> i32 {
    // SAFETY: idem.
    unsafe { LookupIconIdFromDirectoryEx(p, icon, 0, 0, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateIconFromResourceEx(
    p: *const u8,
    len: u32,
    icon: i32,
    _: u32,
    w: i32,
    h: i32,
    flags: u32,
) -> usize {
    const DEFAULT_SIZE: u32 = 0x40;
    // SAFETY: contrato da função.
    let Some(i) = (unsafe { from_bytes(p, len as usize, icon == 0) }) else {
        return fail(INVALID_PARAMETER) as usize;
    };
    let or = |v: i32, own: i32| match v {
        0 if flags & DEFAULT_SIZE != 0 => SIZE,
        0 => own,
        v => v,
    };
    let i = i.scaled(or(w, i.w), or(h, i.h));
    state().add(Object::Icon(i))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateIconFromResource(p: *const u8, len: u32, icon: i32, version: u32) -> usize {
    // SAFETY: idem.
    unsafe { CreateIconFromResourceEx(p, len, icon, version, 0, 0, 0) }
}

// ---- criar, copiar e destruir ----

/// ICONINFO.
#[repr(C)]
pub struct IconInfo {
    icon: i32,
    x: u32,
    y: u32,
    mask: usize,
    color: usize,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateIconIndirect(info: *const IconInfo) -> usize {
    // SAFETY: contrato da função.
    let info = unsafe { &*info };
    let mut s = state();
    let Some(mask) = s.bitmap(info.mask).map(|b| b.view.clone()) else { return fail(INVALID_PARAMETER) as usize };
    let mut mask_points = gdi::pixels(&mask);
    let dark = |c: u32| c & 0xff_ffff == 0;
    let (w, h, points) = match s.bitmap(info.color).map(|b| b.view.clone()) {
        Some(v) => {
            let mut points = gdi::pixels(&v);
            if v.bpp < 32 || points.iter().all(|c| c >> 24 == 0) {
                mask_points.resize(points.len().max(1), 0);
                let same = mask.w == v.w;
                for (i, c) in points.iter_mut().enumerate() {
                    let opaque = !same || dark(mask_points[i]);
                    *c = if opaque { *c & 0xff_ffff | 0xff00_0000 } else { 0 };
                }
            }
            (v.w, v.h, points)
        }
        None => {
            // Em dois tons, a máscara traz as duas partes, uma sobre a outra.
            let half = mask_points.len() / 2;
            let (and, xor) = mask_points.split_at(half);
            let points = and.iter().zip(xor).map(|(&a, &x)| match (dark(a), dark(x)) {
                (true, true) => 0xff00_0000,
                (true, false) => 0xffff_ffff,
                (false, true) => 0,
                // Inverteria o fundo; um cinza se vê sobre qualquer cor.
                (false, false) => 0xff80_8080,
            });
            (mask.w, mask.h / 2, points.collect())
        }
    };
    if h == 0 {
        return fail(INVALID_PARAMETER) as usize;
    }
    let hot = (info.icon == 0).then_some((info.x as u16, info.y as u16));
    let blank = hot.is_some() && points.iter().all(|c| c >> 24 == 0);
    let handle = s.add(Object::Icon(Icon { hot, ..Icon::new(w, h, points) }));
    if blank {
        s.misc.blank_cursors.push(handle);
    }
    handle
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateIcon(
    _: usize,
    w: i32,
    h: i32,
    planes: u8,
    bpp: u8,
    and: *const u8,
    xor: *const u8,
) -> usize {
    // SAFETY: contrato da função.
    let (mask, color) =
        unsafe { (gdi::CreateBitmap(w, h, 1, 1, and), gdi::CreateBitmap(w, h, planes.into(), bpp.into(), xor)) };
    let info = IconInfo { icon: 1, x: 0, y: 0, mask, color };
    // SAFETY: estrutura local.
    let icon = unsafe { CreateIconIndirect(&info) };
    gdi::DeleteObject(mask);
    gdi::DeleteObject(color);
    icon
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetIconInfo(h: usize, out: *mut IconInfo) -> i32 {
    let mut s = state();
    let Some(i) = s.icon(h) else { return fail(INVALID_HANDLE) };
    let (Some(color), Some(mask)) = (Bitmap::color(i.w, i.h), Bitmap::new(i.w, i.h, 1, None, [0; 3], false)) else {
        return fail(8);
    };
    for (y, row) in i.points.chunks_exact(i.w as usize).enumerate() {
        color.view.write(0, y as i32, row);
        let clear: Vec<u32> = row.iter().map(|c| if c >> 24 < 128 { 0xff_ffff } else { 0 }).collect();
        mask.view.write(0, y as i32, &clear);
    }
    let (x, y) = i.hot.map_or((i.w as u32 / 2, i.h as u32 / 2), |(x, y)| (x.into(), y.into()));
    let icon = i32::from(i.hot.is_none());
    let info = IconInfo { icon, x, y, mask: s.add(Object::Bitmap(mask)), color: s.add(Object::Bitmap(color)) };
    // SAFETY: contrato da função.
    unsafe { out.write(info) };
    1
}
impl State {
    pub fn icon(&self, h: usize) -> Option<Icon> {
        match self.objects.get(&h) {
            Some(Object::Icon(i)) => Some(i.clone()),
            _ => None,
        }
    }
}
/// `CopyImage` para ícones e ponteiros. Zero mantém o tamanho.
pub fn copy_image(h: usize, w: i32, height: i32) -> usize {
    let mut s = state();
    let Some(i) = s.icon(h) else {
        // Os ponteiros prontos não são objetos, e continuam os mesmos.
        return h;
    };
    let or = |v: i32, own: i32| if v == 0 { own } else { v };
    let new = i.scaled(or(w, i.w), or(height, i.h));
    s.add(Object::Icon(Icon { shared: None, ..new }))
}
#[unsafe(no_mangle)]
pub extern "system" fn CopyIcon(h: usize) -> usize {
    copy_image(h, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn DestroyIcon(h: usize) -> i32 {
    let mut s = state();
    if s.icon(h).is_some_and(|i| i.shared.is_none()) {
        s.objects.remove(&h);
        s.misc.blank_cursors.retain(|&c| c != h);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn DestroyCursor(h: usize) -> i32 {
    DestroyIcon(h)
}

// ---- desenhar ----

#[unsafe(no_mangle)]
pub extern "system" fn DrawIconEx(
    dc: usize,
    x: i32,
    y: i32,
    icon: usize,
    w: i32,
    h: i32,
    _step: u32,
    brush: usize,
    flags: u32,
) -> i32 {
    const MASK: u32 = 1;
    const IMAGE: u32 = 2;
    const DEFAULT_SIZE: u32 = 8;
    const OVER: u32 = 0x01ff_0000;
    let mut s = state();
    let Some(i) = s.icon(icon) else { return fail(INVALID_HANDLE) };
    let or = |v: i32, own: i32| match v {
        0 if flags & DEFAULT_SIZE != 0 => SIZE,
        0 => own,
        v => v,
    };
    let mut i = i.scaled(or(w, i.w), or(h, i.h));
    let area = Rect::sized(x, y, i.w, i.h);
    match flags & (MASK | IMAGE) {
        MASK => {
            let of = |c: &u32| if c >> 24 < 128 { 0xffff_ffff } else { 0xff00_0000 };
            i.points = i.points.iter().map(of).collect();
        }
        IMAGE => i.points = i.points.iter().map(|c| c | 0xff00_0000).collect(),
        _ => {}
    }
    let Some(image) = i.multiplied() else { return fail(8) };
    if brush != 0 {
        drop(s);
        // SAFETY: variável local.
        unsafe { draw::FillRect(dc, &area, brush) };
        s = state();
    }
    s.blend_image(dc, area, &image.view, image.view.area(), OVER);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn DrawIcon(dc: usize, x: i32, y: i32, icon: usize) -> i32 {
    DrawIconEx(dc, x, y, icon, 0, 0, 0, 0, 3 | 8)
}
/// Tamanho de um ícone, para quem precisa reservar lugar.
pub fn size(h: usize) -> Option<(i32, i32)> {
    state().icon(h).map(|i| (i.w, i.h))
}
/// Desenha um ícone desligado: meio transparente.
pub fn faded(dc: usize, area: Rect, icon: usize) {
    let mut s = state();
    if let Some(image) = s.icon(icon).and_then(|i| i.scaled(area.w(), area.h()).multiplied()) {
        s.blend_image(dc, area, &image.view, image.view.area(), 0x0180_0000);
    }
}
