//! Objetos de desenho e contextos (DCs).

use crate::bitmap::{Bitmap, View, default_palette, describe, swap};
use crate::region::Region;
use crate::text::Font;
use crate::types::*;
use crate::*;
use alloc::boxed::Box;

pub enum Object {
    Bitmap(Bitmap),
    Brush(Brush),
    Pen(Pen),
    Font(Font),
    Region(Region),
    Palette,
    Icon(icons::Icon),
    Dc(Box<Dc>),
}

#[derive(Clone)]
pub enum Brush {
    Null,
    Solid(u32),
    /// Desenho repetido: largura, altura e pontos.
    Pattern(i32, i32, Vec<u32>),
    /// Estilo e cor.
    Hatch(u32, u32),
}

#[derive(Clone, Copy)]
pub struct Pen {
    pub style: u32,
    pub width: i32,
    pub color: u32,
}
impl Pen {
    pub const NULL: u32 = 5;
    pub const INSIDE: u32 = 6;
}

#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    /// Uma janela, com ou sem a borda.
    Window(Hwnd, bool),
    Bitmap(usize),
}

/// O que `SaveDC` guarda.
#[derive(Clone)]
pub struct Look {
    pub pen: usize,
    pub brush: usize,
    pub font: usize,
    pub text: u32,
    pub back: u32,
    pub opaque: bool,
    pub align: u32,
    pub at: Point,
    pub view: Point,
    pub window: Point,
    pub rop2: u32,
    pub stretch: i32,
    pub layout: u32,
    /// Em pontos do desenho, sem os deslocamentos.
    pub clip: Option<Region>,
    pub dc_pen: u32,
    pub dc_brush: u32,
}

pub struct Dc {
    pub target: Target,
    pub look: Look,
    pub saved: Vec<Look>,
    /// A parte a redesenhar, entre `BeginPaint` e `EndPaint`.
    pub paint: Option<Rect>,
    /// Desenha por cima das janelas filhas.
    pub over_children: bool,
    /// De uma classe com CS_OWNDC: `ReleaseDC` não o desfaz.
    pub kept: bool,
}

const STOCK: usize = 0x8000;
const SYSTEM: usize = 0x8100;
const BLACK_PEN: usize = STOCK + 7;
const SYSTEM_FONT: usize = STOCK + 13;
const WHITE_BRUSH: usize = STOCK;
/// Imagem de um ponto, a que um DC de memória começa usando.
const STOCK_BITMAP: usize = STOCK + 32;

impl Dc {
    pub fn new(target: Target) -> Self {
        let look = Look {
            pen: BLACK_PEN,
            brush: WHITE_BRUSH,
            font: SYSTEM_FONT,
            text: 0,
            back: 0xff_ffff,
            opaque: true,
            align: 0,
            at: Point::default(),
            view: Point::default(),
            window: Point::default(),
            rop2: 13,
            stretch: 1,
            layout: 0,
            clip: None,
            dc_pen: 0,
            dc_brush: 0xff_ffff,
        };
        Self { target, look, saved: Vec::new(), paint: None, over_children: true, kept: false }
    }
}

/// Onde e com que limites um DC desenha.
pub struct Place {
    pub view: View,
    /// Em pontos da imagem.
    pub clip: Region,
    /// Soma-se a uma coordenada do programa para chegar à imagem.
    pub x: i32,
    pub y: i32,
    root: Option<Hwnd>,
}
impl Place {
    pub fn rect(&self, r: &Rect) -> Rect {
        r.shift(self.x, self.y)
    }
}

/// Cores do sistema, em 0xRRGGBB, na ordem de `GetSysColor`.
const COLORS: [u32; 31] = [
    0xc8_c8c8, 0x00_0000, 0x99_b4d1, 0xbf_cddb, 0xf0_f0f0, 0xff_ffff, 0x64_6464, 0, 0, 0, 0xb4_b4b4, 0xf4_f7fc,
    0xab_abab, 0x00_78d7, 0xff_ffff, 0xf0_f0f0, 0xa0_a0a0, 0x6d_6d6d, 0, 0, 0xff_ffff, 0x69_6969, 0xe3_e3e3, 0,
    0xff_ffe1, 0, 0x00_66cc, 0xb9_d1ea, 0xd7_e4f2, 0x00_78d7, 0xf0_f0f0,
];
pub const FACE: u32 = COLORS[15];
pub fn system_color(i: i32) -> u32 {
    usize::try_from(i).ok().and_then(|i| COLORS.get(i)).copied().unwrap_or(0)
}

impl State {
    pub fn add(&mut self, o: Object) -> usize {
        let h = self.handle();
        self.objects.insert(h, o);
        h
    }
    pub fn dc(&mut self, h: usize) -> Option<&mut Dc> {
        match self.objects.get_mut(&h) {
            Some(Object::Dc(d)) => Some(d),
            _ => None,
        }
    }
    pub fn look(&mut self, h: usize) -> Option<&mut Look> {
        self.dc(h).map(|d| &mut d.look)
    }
    pub fn bitmap(&self, h: usize) -> Option<&Bitmap> {
        match self.objects.get(&h) {
            Some(Object::Bitmap(b)) => Some(b),
            _ => None,
        }
    }
    pub fn region(&self, h: usize) -> Option<&Region> {
        match self.objects.get(&h) {
            Some(Object::Region(r)) => Some(r),
            _ => None,
        }
    }
    /// Pincel de um handle; os números pequenos são cores do sistema mais um.
    pub fn brush(&self, h: usize, look: Option<&Look>) -> Brush {
        const GREYS: [u32; 5] = [0xff_ffff, 0xc0_c0c0, 0x80_8080, 0x40_4040, 0];
        match h {
            1..=31 => Brush::Solid(system_color(h as i32 - 1)),
            _ if (SYSTEM..SYSTEM + 31).contains(&h) => Brush::Solid(system_color((h - SYSTEM) as i32)),
            _ if (STOCK..STOCK + 5).contains(&h) => Brush::Solid(GREYS[h - STOCK]),
            _ if h == STOCK + 18 => Brush::Solid(look.map_or(0xff_ffff, |l| l.dc_brush)),
            _ => match self.objects.get(&h) {
                Some(Object::Brush(b)) => b.clone(),
                _ => Brush::Null,
            },
        }
    }
    pub fn pen(&self, look: &Look) -> Pen {
        let solid = |color| Pen { style: 0, width: 1, color };
        match look.pen {
            h if h == STOCK + 6 => solid(0xff_ffff),
            BLACK_PEN => solid(0),
            h if h == STOCK + 19 => solid(look.dc_pen),
            h => match self.objects.get(&h) {
                Some(Object::Pen(p)) => *p,
                _ => Pen { style: Pen::NULL, width: 1, color: 0 },
            },
        }
    }
    pub fn font(&mut self, h: usize) -> Font {
        match self.objects.get(&h) {
            Some(Object::Font(f)) => f.clone(),
            _ => self.stock_font(h.wrapping_sub(STOCK)),
        }
    }

    /// Prepara o desenho em um DC. `None` se nada pode aparecer.
    pub fn place(&mut self, hdc: usize) -> Option<(Place, Look)> {
        let d = self.dc(hdc)?;
        let (target, look, paint, over) = (d.target, d.look.clone(), d.paint, d.over_children);
        let (dx, dy) = (look.view.x - look.window.x, look.view.y - look.window.y);
        let place = match target {
            Target::Bitmap(h) => {
                let view = self.bitmap(h)?.view.clone();
                let clip = Region::new(view.area());
                Place { view, clip, x: dx, y: dy, root: None }
            }
            Target::Window(hwnd, whole) => {
                let (root, area) = self.in_root(hwnd, whole)?;
                let mut clip = self.visible_region(hwnd, whole, over);
                if let Some(p) = paint {
                    clip = clip.meet(&p.shift(area.l, area.t));
                }
                let view = self.surface(root)?;
                clip = clip.meet(&view.area());
                Place { view, clip, x: area.l + dx, y: area.t + dy, root: Some(root) }
            }
        };
        let mut place = place;
        if let Some(c) = &look.clip {
            place.clip = place.clip.meet_all(&c.shift(place.x - dx, place.y - dy));
        }
        Some((place, look))
    }
    /// Anota que uma área da imagem mudou, para levá-la à tela depois.
    pub fn touched(&mut self, p: &Place, area: &Rect) {
        if let Some(w) = p.root.and_then(|r| self.windows.get_mut(&r)) {
            w.dirty = w.dirty.join(&area.meet(&p.view.area()));
        }
    }
}

// ---- objetos ----

#[unsafe(no_mangle)]
pub extern "system" fn GetStockObject(i: i32) -> usize {
    if matches!(i, 0..=8 | 10..=19) { STOCK + i as usize } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSysColor(i: i32) -> u32 {
    swap(system_color(i))
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSysColorBrush(i: i32) -> usize {
    if (0..31).contains(&i) { SYSTEM + i as usize } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateSolidBrush(color: u32) -> usize {
    state().add(Object::Brush(Brush::Solid(swap(color))))
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateHatchBrush(style: i32, color: u32) -> usize {
    state().add(Object::Brush(Brush::Hatch(style as u32, swap(color))))
}
#[unsafe(no_mangle)]
pub extern "system" fn CreatePatternBrush(bitmap: usize) -> usize {
    let mut s = state();
    let Some(v) = s.bitmap(bitmap).map(|b| b.view.clone()) else { return 0 };
    let pixels = pixels(&v);
    s.add(Object::Brush(Brush::Pattern(v.w, v.h, pixels)))
}
pub fn pixels(v: &View) -> Vec<u32> {
    let mut out = alloc::vec![0; v.w as usize * v.h as usize];
    for (y, row) in out.chunks_exact_mut(v.w as usize).enumerate() {
        v.read(0, y as i32, row);
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateBrushIndirect(b: *const (u32, u32, usize)) -> usize {
    // SAFETY: contrato da função: LOGBRUSH, com os campos nesta ordem.
    let [style_color, hatch] = unsafe { b.cast::<[usize; 2]>().read() };
    let color = (style_color >> 32) as u32;
    match style_color as u32 {
        0 => CreateSolidBrush(color),
        2 => CreateHatchBrush(hatch as i32, color),
        3 => CreatePatternBrush(hatch),
        _ => state().add(Object::Brush(Brush::Null)),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn CreatePen(style: i32, width: i32, color: u32) -> usize {
    state().add(Object::Pen(Pen { style: style as u32 & 15, width: width.clamp(1, 1000), color: swap(color) }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreatePenIndirect(p: *const [u32; 4]) -> usize {
    // SAFETY: LOGPEN: estilo, largura (um ponto) e cor.
    let [style, width, _, color] = unsafe { p.read() };
    CreatePen(style as i32, width as i32, color)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExtCreatePen(style: u32, w: u32, b: *const [u32; 2], _: u32, _: *const u32) -> usize {
    // SAFETY: LOGBRUSH começa por estilo e cor.
    CreatePen(style as i32, w.min(1000) as i32, unsafe { b.read() }[1])
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteObject(h: usize) -> i32 {
    let mut s = state();
    if h < 0x1_0000 {
        return i32::from(h != 0);
    }
    match s.objects.get(&h) {
        Some(Object::Dc(_)) | None => 0,
        Some(_) => {
            s.objects.remove(&h);
            1
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetObjectType(h: usize) -> u32 {
    match state().objects.get(&h) {
        Some(Object::Pen(_)) => 1,
        Some(Object::Brush(_)) => 2,
        Some(Object::Dc(d)) => {
            if matches!(d.target, Target::Bitmap(_)) {
                10
            } else {
                3
            }
        }
        Some(Object::Icon(_)) => 0,
        Some(Object::Palette) => 5,
        Some(Object::Font(_)) => 6,
        Some(Object::Bitmap(_)) => 7,
        Some(Object::Region(_)) => 8,
        None => match h.wrapping_sub(STOCK) {
            0..=5 | 18 => 2,
            6..=8 | 19 => 1,
            10..=17 => 6,
            32 => 7,
            _ => 0,
        },
    }
}
unsafe fn describe_object(h: usize, cap: i32, out: *mut u8, wide: bool) -> i32 {
    let mut bytes: Vec<u8> = Vec::new();
    {
        let mut s = state();
        let stock = is_stock_font(h).then(|| s.font(h));
        let mut put = |v: &[u32]| v.iter().for_each(|v| bytes.extend_from_slice(&v.to_le_bytes()));
        match s.objects.get(&h) {
            Some(Object::Bitmap(b)) => {
                let v = &b.view;
                let bits = if b.direct { v.bits.addr() } else { 0 };
                put(&[0, v.w as u32, v.h as u32, v.stride as u32, 1 | v.bpp << 16, 0]);
                put(&[bits as u32, (bits >> 32) as u32]);
                if b.direct && cap >= 104 {
                    let h = if v.bottom_up { v.h } else { -v.h } as u32;
                    let fields = if v.bpp == 16 { 3 } else { 0 };
                    put(&[40, v.w as u32, h, 1 | v.bpp << 16, fields, b.bytes() as u32, 0, 0, 0, 0]);
                    put(&v.masks);
                    put(&[0, 0, 0, 0, 0]);
                }
            }
            Some(Object::Pen(p)) => put(&[p.style, p.width as u32, 0, swap(p.color)]),
            Some(Object::Palette) => put(&[0]),
            Some(Object::Font(f)) => bytes = f.describe(wide),
            None if stock.is_some() => bytes = stock.map(|f| f.describe(wide)).unwrap_or_default(),
            _ => match s.brush(h, None) {
                Brush::Solid(c) => put(&[0, swap(c), 0, 0]),
                Brush::Hatch(style, c) => put(&[2, swap(c), style, 0]),
                Brush::Pattern(..) => put(&[3, 0, 0, 0]),
                Brush::Null => put(&[1, 0, 0, 0]),
            },
        }
    }
    if out.is_null() {
        return bytes.len() as i32;
    }
    let n = bytes.len().min(cap.max(0) as usize);
    // SAFETY: contrato da função.
    unsafe { out.copy_from_nonoverlapping(bytes.as_ptr(), n) };
    n as i32
}
fn is_stock_font(h: usize) -> bool {
    (STOCK + 10..=STOCK + 17).contains(&h)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetObjectW(h: usize, cap: i32, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe { describe_object(h, cap, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetObjectA(h: usize, cap: i32, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { describe_object(h, cap, out, false) }
}

// ---- imagens ----

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleBitmap(hdc: usize, w: i32, h: i32) -> usize {
    let mut s = state();
    // Um DC de memória recém-criado tem uma imagem de dois tons, e o resultado também.
    let mono = matches!(s.dc(hdc).map(|d| d.target), Some(Target::Bitmap(STOCK_BITMAP)));
    let (w, h) = (w.max(1), h.max(1));
    match Bitmap::new(w, h, if mono { 1 } else { 32 }, None, [0; 3], false) {
        Some(b) => s.add(Object::Bitmap(b)),
        None => fail(8) as usize,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const u8) -> usize {
    let bpp = if planes == 1 { bpp } else { 0 };
    let masks = if bpp == 16 { bitmap::masks_565() } else { [0; 3] };
    let Some(b) = Bitmap::new(w.max(1), h.max(1), bpp, None, masks, false) else {
        return fail(INVALID_PARAMETER) as usize;
    };
    if !bits.is_null() {
        // Aqui as linhas terminam em 16 bits, e não em 32.
        let line = (w.max(1) as usize * bpp as usize).div_ceil(16) * 2;
        for y in 0..b.view.h as usize {
            // SAFETY: contrato da função; a imagem nova tem linhas iguais ou maiores.
            unsafe { b.view.bits.add(y * b.view.stride).copy_from_nonoverlapping(bits.add(y * line), line) };
        }
    }
    state().add(Object::Bitmap(b))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateBitmapIndirect(b: *const (i32, i32, i32, i32, u16, u16, usize)) -> usize {
    // SAFETY: contrato da função; os campos são lidos no lugar em que BITMAP os põe.
    unsafe {
        let p = b.cast::<u8>();
        let n = |at: usize| p.add(at).cast::<i32>().read();
        let kind = p.add(16).cast::<[u16; 2]>().read();
        CreateBitmap(n(4), n(8), kind[0].into(), kind[1].into(), p.add(24).cast::<*const u8>().read())
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDIBSection(
    _: usize,
    info: *const u8,
    usage: u32,
    out: *mut *mut u8,
    section: usize,
    offset: u32,
) -> usize {
    // SAFETY: contrato da função.
    unsafe {
        if !out.is_null() {
            out.write(core::ptr::null_mut());
        }
        let Some((v, _)) = describe(info, usage, core::ptr::null_mut()) else {
            return fail(INVALID_PARAMETER) as usize;
        };
        let Some(mut b) = Bitmap::new(v.w, v.h, v.bpp, Some(v.palette), v.masks, v.bottom_up) else {
            return fail(8) as usize;
        };
        if section != 0 {
            let p = MapViewOfFile(section, 2, 0, 0, 0);
            if p.is_null() {
                return 0;
            }
            b.use_memory(p.add(offset as usize));
        }
        b.direct = true;
        if !out.is_null() {
            out.write(b.view.bits);
        }
        state().add(Object::Bitmap(b))
    }
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn MapViewOfFile(h: usize, access: u32, high: u32, low: u32, size: usize) -> *mut u8;
}

/// Copia linhas entre a memória do programa e uma imagem.
unsafe fn dib_lines(
    bitmap: usize,
    start: u32,
    lines: u32,
    bits: *mut u8,
    info: *mut u8,
    usage: u32,
    store: bool,
) -> i32 {
    let s = state();
    let Some(b) = s.bitmap(bitmap).map(|b| b.view.clone()) else { return 0 };
    // SAFETY: contrato das funções que chamam esta.
    let Some((v, _)) = (unsafe { describe(info, usage, bits) }) else { return 0 };
    let mut row = alloc::vec![0; v.w.min(b.w) as usize];
    let mut done = 0;
    for i in 0..lines.min(v.h as u32).saturating_sub(0) {
        let Some(line) = start.checked_add(i).filter(|&l| l < v.h as u32 && l < b.h as u32) else { break };
        // A linha `line` conta de baixo em uma imagem de baixo para cima, e `bits` começa em
        // `start`.
        let y = if v.bottom_up { b.h - 1 - line as i32 } else { line as i32 };
        let at = if v.bottom_up { v.h - 1 - i as i32 } else { i as i32 };
        if store {
            v.read(0, at, &mut row);
            b.write(0, y, &row);
        } else {
            b.read(0, y, &mut row);
            v.write(0, at, &row);
        }
        done += 1;
    }
    done
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetDIBits(
    _: usize,
    b: usize,
    start: u32,
    lines: u32,
    bits: *const u8,
    info: *const u8,
    usage: u32,
) -> i32 {
    // SAFETY: contrato da função; `bits` só é lido.
    unsafe { dib_lines(b, start, lines, bits.cast_mut(), info.cast_mut(), usage, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDIBits(
    _: usize,
    b: usize,
    start: u32,
    lines: u32,
    bits: *mut u8,
    info: *mut u8,
    usage: u32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if info.cast::<u32>().read() >= 40 && info.add(14).cast::<u16>().read() == 0 {
            // Só pergunta o formato.
            let Some(v) = state().bitmap(b).map(|b| b.view.clone()) else { return 0 };
            info.add(4).cast::<[i32; 2]>().write_unaligned([v.w, v.h]);
            info.add(12).cast::<[u16; 2]>().write_unaligned([1, v.bpp as u16]);
            let size = (v.stride * v.h as usize) as u32;
            info.add(16).cast::<[u32; 6]>().write_unaligned([0, size, 0, 0, 0, 0]);
            return v.h;
        }
        // As imagens de poucas cores saem com a tabela delas ou, vindas de outro formato, com a
        // comum. Há programas que chamam a função só para receber essa tabela.
        let bpp = u32::from(info.add(14).cast::<u16>().read_unaligned());
        if info.cast::<u32>().read_unaligned() >= 40 && matches!(bpp, 1 | 4 | 8) && usage == 0 {
            let own = state().bitmap(b).filter(|b| b.view.bpp == bpp).map(|b| b.view.palette.clone());
            let table = own.unwrap_or_else(|| default_palette(bpp));
            let to = info.add(info.cast::<u32>().read_unaligned() as usize).cast::<u32>();
            table.iter().enumerate().for_each(|(i, &c)| to.add(i).write_unaligned(c));
            info.add(32).cast::<u32>().write_unaligned(0);
        }
        if bits.is_null() {
            let Some((v, _)) = describe(info, usage, bits) else { return 0 };
            info.add(20).cast::<u32>().write_unaligned((v.stride * v.h as usize) as u32);
            return v.h;
        }
        dib_lines(b, start, lines, bits, info, usage, false)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDIBitmap(
    hdc: usize,
    header: *const [i32; 3],
    init: u32,
    bits: *const u8,
    info: *const u8,
    usage: u32,
) -> usize {
    // SAFETY: contrato da função.
    unsafe {
        let [_, w, h] = header.read_unaligned();
        let b = CreateCompatibleBitmap(0, w, h.saturating_abs());
        if init & 4 != 0 && b != 0 {
            SetDIBits(hdc, b, 0, h.unsigned_abs(), bits, info, usage);
        }
        b
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetBitmapBits(b: usize, len: i32, out: *mut u8) -> i32 {
    let s = state();
    let Some(b) = s.bitmap(b) else { return 0 };
    let n = b.bytes().min(len.max(0) as usize);
    // SAFETY: contrato da função.
    unsafe { out.copy_from_nonoverlapping(b.view.bits, n) };
    n as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetBitmapBits(b: usize, len: u32, from: *const u8) -> i32 {
    let s = state();
    let Some(b) = s.bitmap(b) else { return 0 };
    let n = b.bytes().min(len as usize);
    // SAFETY: contrato da função.
    unsafe { b.view.bits.copy_from_nonoverlapping(from, n) };
    n as i32
}

// ---- contextos ----

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleDC(_: usize) -> usize {
    let mut s = state();
    if !s.objects.contains_key(&STOCK_BITMAP) {
        let Some(b) = Bitmap::new(1, 1, 1, None, [0; 3], false) else { return 0 };
        s.objects.insert(STOCK_BITMAP, Object::Bitmap(b));
    }
    s.add(Object::Dc(Box::new(Dc::new(Target::Bitmap(STOCK_BITMAP)))))
}
/// Um DC da tela, que serve para consultas.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDCW(_: usize, _: usize, _: usize, _: usize) -> usize {
    state().add(Object::Dc(Box::new(Dc::new(Target::Window(0, false)))))
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateDCA(_: usize, _: usize, _: usize, _: usize) -> usize {
    CreateDCW(0, 0, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteDC(h: usize) -> i32 {
    let mut s = state();
    if s.dc(h).is_none() {
        return fail(INVALID_HANDLE);
    }
    s.objects.remove(&h);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn SaveDC(h: usize) -> i32 {
    let mut s = state();
    let Some(d) = s.dc(h) else { return 0 };
    d.saved.push(d.look.clone());
    d.saved.len() as i32
}
#[unsafe(no_mangle)]
pub extern "system" fn RestoreDC(h: usize, which: i32) -> i32 {
    let mut s = state();
    let Some(d) = s.dc(h) else { return 0 };
    let n = d.saved.len() as i32;
    let index = if which < 0 { n.saturating_add(which) } else { which - 1 };
    if !(0..n).contains(&index) {
        return 0;
    }
    d.look = d.saved.swap_remove(index as usize);
    d.saved.truncate(index as usize);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectObject(hdc: usize, h: usize) -> usize {
    let kind = GetObjectType(h);
    let mut s = state();
    if kind == 8 {
        let clip = s.region(h).cloned();
        let Some(l) = s.look(hdc) else { return 0 };
        l.clip = clip;
        return l.clip.as_ref().map_or(0, |c| c.kind() as usize);
    }
    let Some(d) = s.dc(hdc) else { return fail(INVALID_HANDLE) as usize };
    let slot = match kind {
        1 => &mut d.look.pen,
        2 => &mut d.look.brush,
        6 => &mut d.look.font,
        7 => match &mut d.target {
            Target::Bitmap(b) => b,
            Target::Window(..) => return 0,
        },
        _ => return fail(INVALID_HANDLE) as usize,
    };
    core::mem::replace(slot, h)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentObject(hdc: usize, kind: u32) -> usize {
    let mut s = state();
    let Some(d) = s.dc(hdc) else { return 0 };
    match kind {
        1 => d.look.pen,
        2 => d.look.brush,
        5 => STOCK + 15,
        6 => d.look.font,
        7 => match d.target {
            Target::Bitmap(b) => b,
            Target::Window(..) => STOCK_BITMAP,
        },
        _ => 0,
    }
}

/// Consulta e troca de um valor do DC.
macro_rules! property {
    ($($set:ident, $get:ident: $t:ty = |$l:ident| $place:expr, $in:expr, $out:expr, $bad:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $set(hdc: usize, v: $t) -> $t {
            let mut s = state();
            let Some($l) = s.look(hdc) else { return $bad };
            let to: fn($t) -> _ = $in;
            let from: fn(_) -> $t = $out;
            from(core::mem::replace(&mut $place, to(v)))
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $get(hdc: usize) -> $t {
            let mut s = state();
            let Some($l) = s.look(hdc) else { return $bad };
            let from: fn(_) -> $t = $out;
            from($place)
        }
    )*};
}
const NO_COLOR: u32 = u32::MAX;
property! {
    SetTextColor, GetTextColor: u32 = |l| l.text, swap, swap, NO_COLOR;
    SetBkColor, GetBkColor: u32 = |l| l.back, swap, swap, NO_COLOR;
    SetDCPenColor, GetDCPenColor: u32 = |l| l.dc_pen, swap, swap, NO_COLOR;
    SetDCBrushColor, GetDCBrushColor: u32 = |l| l.dc_brush, swap, swap, NO_COLOR;
    SetBkMode, GetBkMode: i32 = |l| l.opaque, |v| v == 2, |o: bool| if o { 2 } else { 1 }, 0;
    SetTextAlign, GetTextAlign: u32 = |l| l.align, |v| v, |v| v, NO_COLOR;
    SetROP2, GetROP2: i32 = |l| l.rop2, |v| v.clamp(1, 16) as u32, |v: u32| v as i32, 0;
    SetStretchBltMode, GetStretchBltMode: i32 = |l| l.stretch, |v| v, |v| v, 0;
    SetLayout, GetLayout: u32 = |l| l.layout, |v| v, |v| v, NO_COLOR;
}

macro_rules! origin {
    ($($set:ident, $get:ident, $offset:ident = $field:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $set(hdc: usize, x: i32, y: i32, old: *mut Point) -> i32 {
            let mut s = state();
            let Some(l) = s.look(hdc) else { return 0 };
            let before = core::mem::replace(&mut l.$field, Point { x: sane(x), y: sane(y) });
            if !old.is_null() {
                // SAFETY: contrato da função.
                unsafe { old.write(before) };
            }
            1
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $get(hdc: usize, out: *mut Point) -> i32 {
            let mut s = state();
            let Some(l) = s.look(hdc) else { return 0 };
            // SAFETY: idem.
            unsafe { out.write(l.$field) };
            1
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $offset(hdc: usize, x: i32, y: i32, old: *mut Point) -> i32 {
            let Some(at) = state().look(hdc).map(|l| l.$field) else { return 0 };
            // SAFETY: idem.
            unsafe { $set(hdc, at.x + sane(x), at.y + sane(y), old) }
        }
    )*};
}
origin! {
    SetViewportOrgEx, GetViewportOrgEx, OffsetViewportOrgEx = view;
    SetWindowOrgEx, GetWindowOrgEx, OffsetWindowOrgEx = window;
}
fn convert(hdc: usize, p: *mut Point, n: i32, sign: i32) -> i32 {
    let Some((v, w)) = state().look(hdc).map(|l| (l.view, l.window)) else { return 0 };
    for i in 0..n.max(0) as usize {
        // SAFETY: contrato das funções que chamam esta.
        unsafe {
            let q = p.add(i).read();
            p.add(i).write(Point { x: sane(q.x) + sign * (v.x - w.x), y: sane(q.y) + sign * (v.y - w.y) });
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LPtoDP(hdc: usize, p: *mut Point, n: i32) -> i32 {
    convert(hdc, p, n, 1)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DPtoLP(hdc: usize, p: *mut Point, n: i32) -> i32 {
    convert(hdc, p, n, -1)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceCaps(hdc: usize, index: i32) -> i32 {
    let memory = {
        let mut s = state();
        match s.dc(hdc).map(|d| d.target) {
            Some(Target::Bitmap(h)) => s.bitmap(h).map(|b| b.view.bpp),
            _ => None,
        }
    };
    let screen = screen::size();
    match index {
        0 => 0x4000,                 // DRIVERVERSION
        2 => 1,                      // TECHNOLOGY: DT_RASDISPLAY
        4 => screen.w() * 254 / 960, // HORZSIZE, em milímetros
        6 => screen.h() * 254 / 960,
        8 | 118 => screen.w(),
        10 | 117 => screen.h(),
        12 => memory.unwrap_or(32) as i32,
        14 => 1,
        24 => -1,
        36..=37 => 0,
        38 => 0x7e99, // RASTERCAPS
        40 | 42 => 36,
        44 => 51,
        88 | 90 => 96,
        108 => 24,
        116 => 60,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetDCOrgEx(_: usize, _: usize) -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromDC(hdc: usize) -> Hwnd {
    match state().dc(hdc).map(|d| d.target) {
        Some(Target::Window(h, _)) => h,
        _ => 0,
    }
}

constant! {
    // Só há a escala de um para um: MM_TEXT.
    SetMapMode(usize, i32) -> i32 = 1;
    GetMapMode(usize) -> i32 = 1;
    SetWindowExtEx(usize, i32, i32, usize) -> i32 = 1;
    SetViewportExtEx(usize, i32, i32, usize) -> i32 = 1;
    SetGraphicsMode(usize, i32) -> i32 = 1;
    GetGraphicsMode(usize) -> i32 = 1;
    SetWorldTransform(usize, usize) -> i32 = fail(NOT_SUPPORTED);
    ModifyWorldTransform(usize, usize, u32) -> i32 = fail(NOT_SUPPORTED);
    SetBrushOrgEx(usize, i32, i32, usize) -> i32 = 1;
    SetArcDirection(usize, i32) -> i32 = 1;
    SetPolyFillMode(usize, i32) -> i32 = 1;
    SetTextCharacterExtra(usize, i32) -> i32 = 0;
    SetMapperFlags(usize, u32) -> u32 = 0;
    CancelDC(usize) -> i32 = 1;
    // A tela tem as cores todas; não há paleta para ajustar.
    CreatePalette(usize) -> usize = state().add(Object::Palette);
    SelectPalette(usize, usize, i32) -> usize = STOCK + 15;
    RealizePalette(usize) -> u32 = 0;
    CreateHalftonePalette(usize) -> usize = state().add(Object::Palette);
    GetSystemPaletteEntries(usize, u32, u32, usize) -> u32 = 0;
    GetPaletteEntries(usize, u32, u32, usize) -> u32 = 0;
    UnrealizeObject(usize) -> i32 = 1;
    // Não há OpenGL.
    ChoosePixelFormat(usize, usize) -> i32 = fail(NOT_SUPPORTED);
    SetPixelFormat(usize, i32, usize) -> i32 = fail(NOT_SUPPORTED);
    GetPixelFormat(usize) -> i32 = 0;
    DescribePixelFormat(usize, i32, u32, usize) -> i32 = 0;
    SwapBuffers(usize) -> i32 = fail(NOT_SUPPORTED);
    GetDeviceGammaRamp(usize, usize) -> i32 = 0;
    SetDeviceGammaRamp(usize, usize) -> i32 = 0;
    GdiSetBatchLimit(u32) -> u32 = 1;
    GdiGetBatchLimit() -> u32 = 1;
    GetICMProfileW(usize, usize, usize) -> i32 = 0;
}
#[unsafe(no_mangle)]
pub extern "system" fn GdiFlush() -> i32 {
    paint::flush();
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetNearestColor(_: usize, color: u32) -> u32 {
    color & 0xff_ffff
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDIBColorTable(hdc: usize, start: u32, n: u32, out: *mut u32) -> u32 {
    let mut s = state();
    let Some(Target::Bitmap(h)) = s.dc(hdc).map(|d| d.target) else { return 0 };
    let Some(b) = s.bitmap(h) else { return 0 };
    let colors = b.view.palette.iter().skip(start as usize).take(n as usize);
    colors.clone().enumerate().for_each(|(i, &c)| {
        // SAFETY: contrato da função.
        unsafe { out.add(i).write(c) }
    });
    colors.count() as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetDIBColorTable(hdc: usize, start: u32, n: u32, colors: *const u32) -> u32 {
    let mut s = state();
    let Some(Target::Bitmap(h)) = s.dc(hdc).map(|d| d.target) else { return 0 };
    let Some(Object::Bitmap(b)) = s.objects.get_mut(&h) else { return 0 };
    let mut palette = b.view.palette.to_vec();
    let n = n.min((palette.len() as u32).saturating_sub(start));
    for i in 0..n as usize {
        // SAFETY: contrato da função.
        palette[start as usize + i] = unsafe { colors.add(i).read() } & 0xff_ffff;
    }
    b.view.palette = palette.into();
    n
}

// ---- regiões ----

#[unsafe(no_mangle)]
pub extern "system" fn CreateRectRgn(l: i32, t: i32, r: i32, b: i32) -> usize {
    state().add(Object::Region(Region::new(Rect::new(l, t, r, b).ordered())))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateRectRgnIndirect(r: *const Rect) -> usize {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() };
    CreateRectRgn(r.l, r.t, r.r, r.b)
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateEllipticRgn(l: i32, t: i32, r: i32, b: i32) -> usize {
    state().add(Object::Region(Region::ellipse(Rect::new(l, t, r, b).ordered())))
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> usize {
    let region = draw::rounded(Rect::new(l, t, r, b).ordered(), w, h);
    state().add(Object::Region(region))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreatePolygonRgn(p: *const Point, n: i32, _: i32) -> usize {
    // SAFETY: contrato da função.
    let list = unsafe { draw::points(p, n) };
    let list: Vec<_> = list.iter().map(|q| (sane(q.x), sane(q.y))).collect();
    let top = list.iter().map(|q| q.1).min().unwrap_or(0);
    let bottom = list.iter().map(|q| q.1).max().unwrap_or(0);
    let region = Region::from_rows(draw::polygon_rows(&list, top, bottom));
    state().add(Object::Region(region))
}
/// RGNDATA: cabeçalho de 32 bytes, com a quantidade em 8, e os retângulos.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExtCreateRegion(_: *const u8, len: u32, data: *const u8) -> usize {
    // SAFETY: contrato da função.
    let rects = unsafe {
        let n = data.add(8).cast::<u32>().read_unaligned().min(len.saturating_sub(32) / 16) as usize;
        core::slice::from_raw_parts(data.add(32).cast::<Rect>(), n)
    };
    let region = rects.iter().fold(Region::default(), |all, r| all.join(&Region::new(Rect::new(r.l, r.t, r.r, r.b))));
    state().add(Object::Region(region))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRegionData(h: usize, cap: u32, out: *mut u8) -> u32 {
    let s = state();
    let Some(region) = s.region(h) else { return 0 };
    let (n, b) = (region.rects().len(), region.bounds());
    let need = 32 + n * 16;
    if out.is_null() {
        return need as u32;
    }
    if (cap as usize) < need {
        return 0;
    }
    // SAFETY: contrato da função; coube.
    unsafe {
        out.cast::<[u32; 4]>().write_unaligned([32, 1, n as u32, n as u32 * 16]);
        out.add(16).cast::<Rect>().write_unaligned(b);
        out.add(32).cast::<Rect>().copy_from_nonoverlapping(region.rects().as_ptr(), n);
    }
    need as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn SetRectRgn(h: usize, l: i32, t: i32, r: i32, b: i32) -> i32 {
    match state().objects.get_mut(&h) {
        Some(Object::Region(x)) => {
            *x = Region::new(Rect::new(l, t, r, b).ordered());
            1
        }
        _ => 0,
    }
}
/// RGN_AND, OR, XOR, DIFF e COPY.
fn combine(a: &Region, b: &Region, mode: i32) -> Region {
    match mode {
        1 => a.meet_all(b),
        2 => a.join(b),
        3 => a.minus_all(b).join(&b.minus_all(a)),
        4 => a.minus_all(b),
        _ => a.clone(),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn CombineRgn(out: usize, a: usize, b: usize, mode: i32) -> i32 {
    let mut s = state();
    let empty = Region::default();
    let (Some(x), y) = (s.region(a), s.region(b).unwrap_or(&empty)) else { return 0 };
    let new = combine(x, y, mode);
    let kind = new.kind();
    match s.objects.get_mut(&out) {
        Some(Object::Region(r)) => *r = new,
        _ => return 0,
    }
    kind
}
#[unsafe(no_mangle)]
pub extern "system" fn OffsetRgn(h: usize, x: i32, y: i32) -> i32 {
    match state().objects.get_mut(&h) {
        Some(Object::Region(r)) => {
            *r = r.shift(sane(x), sane(y));
            r.kind()
        }
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn EqualRgn(a: usize, b: usize) -> i32 {
    let s = state();
    match (s.region(a), s.region(b)) {
        (Some(a), Some(b)) => (a.minus_all(b).is_empty() && b.minus_all(a).is_empty()).into(),
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn PtInRegion(h: usize, x: i32, y: i32) -> i32 {
    state().region(h).is_some_and(|r| r.contains(x, y)).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RectInRegion(h: usize, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    state().region(h).is_some_and(|a| !a.meet(&r).is_empty()).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRgnBox(h: usize, out: *mut Rect) -> i32 {
    let s = state();
    let Some(r) = s.region(h) else { return 0 };
    // SAFETY: contrato da função.
    unsafe { out.write(r.bounds()) };
    r.kind()
}
#[unsafe(no_mangle)]
pub extern "system" fn ExtSelectClipRgn(hdc: usize, h: usize, mode: i32) -> i32 {
    let mut s = state();
    let region = s.region(h).cloned();
    let Some(l) = s.look(hdc) else { return 0 };
    l.clip = match (region, &l.clip) {
        (None, _) if h == 0 && mode == 5 => None,
        (None, _) => return 0,
        (Some(r), _) if mode == 5 => Some(r),
        (Some(r), None) => Some(combine(&everything(), &r, mode)),
        (Some(r), Some(old)) => Some(combine(old, &r, mode)),
    };
    l.clip.as_ref().map_or(2, Region::kind)
}
#[unsafe(no_mangle)]
pub extern "system" fn SelectClipRgn(hdc: usize, h: usize) -> i32 {
    ExtSelectClipRgn(hdc, h, 5)
}
fn everything() -> Region {
    Region::new(Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX))
}
fn clip_rect(hdc: usize, r: Rect, keep: bool) -> i32 {
    let mut s = state();
    let Some(l) = s.look(hdc) else { return 0 };
    let r = r.ordered().shift(l.view.x - l.window.x, l.view.y - l.window.y);
    let old = l.clip.take().unwrap_or_else(everything);
    let new = if keep { old.meet(&r) } else { old.minus(&r) };
    let kind = new.kind();
    l.clip = Some(new);
    kind
}
#[unsafe(no_mangle)]
pub extern "system" fn IntersectClipRect(hdc: usize, l: i32, t: i32, r: i32, b: i32) -> i32 {
    clip_rect(hdc, Rect::new(l, t, r, b), true)
}
#[unsafe(no_mangle)]
pub extern "system" fn ExcludeClipRect(hdc: usize, l: i32, t: i32, r: i32, b: i32) -> i32 {
    clip_rect(hdc, Rect::new(l, t, r, b), false)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetClipRgn(hdc: usize, out: usize) -> i32 {
    let mut s = state();
    let Some(l) = s.look(hdc) else { return -1 };
    let Some(clip) = l.clip.clone() else { return 0 };
    if let Some(Object::Region(r)) = s.objects.get_mut(&out) {
        *r = clip;
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClipBox(hdc: usize, out: *mut Rect) -> i32 {
    let (r, kind) = match state().place(hdc) {
        Some((p, _)) => (p.clip.bounds().shift(-p.x, -p.y), p.clip.kind()),
        // O DC da tela alcança a tela toda, embora nada se desenhe por ele.
        None => (screen::size(), 2),
    };
    // SAFETY: contrato da função.
    unsafe { out.write(r) };
    kind
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RectVisible(hdc: usize, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    let r = unsafe { r.read() }.tame();
    state().place(hdc).is_some_and(|(p, _)| !p.clip.meet(&p.rect(&r)).is_empty()).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn PtVisible(hdc: usize, x: i32, y: i32) -> i32 {
    state().place(hdc).is_some_and(|(p, _)| p.clip.contains(sane(x) + p.x, sane(y) + p.y)).into()
}
