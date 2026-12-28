//! Imagens na memória, em qualquer dos formatos do Windows.

use crate::types::*;
use alloc::rc::Rc;
use alloc::vec::Vec;

/// Uma imagem: onde estão os pontos e como lê-los. As cores aqui dentro são 0xAARRGGBB.
#[derive(Clone)]
pub struct View {
    pub w: i32,
    pub h: i32,
    pub bpp: u32,
    /// Bytes de uma linha à seguinte.
    pub stride: usize,
    pub bits: *mut u8,
    /// A primeira linha da memória é a de baixo.
    pub bottom_up: bool,
    pub palette: Rc<[u32]>,
    pub masks: [u32; 3],
}

pub fn stride(w: i32, bpp: u32) -> usize {
    (w as usize * bpp as usize).div_ceil(32) * 4
}

/// COLORREF para a ordem dos bytes na memória, e vice-versa.
pub fn swap(c: u32) -> u32 {
    c >> 16 & 0xff | c & 0xff00 | (c & 0xff) << 16
}

const M565: [u32; 3] = [0xf800, 0x7e0, 0x1f];
const M555: [u32; 3] = [0x7c00, 0x3e0, 0x1f];
const M888: [u32; 3] = [0xff_0000, 0xff00, 0xff];

fn expand(v: u32, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let top = u64::from(mask >> shift);
    (u64::from((v & mask) >> shift) * 255 / top) as u32
}
fn squeeze(v: u32, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    ((u64::from(v) * u64::from(mask >> shift) + 127) / 255) as u32 & (mask >> shift)
}

impl View {
    fn line(&self, y: i32) -> *mut u8 {
        let row = if self.bottom_up { self.h - 1 - y } else { y };
        // SAFETY: quem chama confere `y`; a imagem tem `h` linhas.
        unsafe { self.bits.add(row as usize * self.stride) }
    }
    pub fn is_plain(&self) -> bool {
        self.bpp == 32 && self.masks == M888
    }
    /// Lê uma linha. A área precisa estar dentro da imagem.
    pub fn read(&self, x: i32, y: i32, out: &mut [u32]) {
        let (p, x) = (self.line(y), x as usize);
        for (i, o) in out.iter_mut().enumerate() {
            let x = x + i;
            // SAFETY: contrato acima.
            *o = unsafe {
                match self.bpp {
                    32 => {
                        let v = p.cast::<u32>().add(x).read_unaligned();
                        if self.masks == M888 { v } else { self.unmask(v) }
                    }
                    24 => {
                        let q = p.add(x * 3);
                        u32::from_le_bytes([q.read(), q.add(1).read(), q.add(2).read(), 0])
                    }
                    16 => self.unmask(p.cast::<u16>().add(x).read_unaligned().into()),
                    8 => self.color(p.add(x).read().into()),
                    4 => self.color(u32::from(p.add(x / 2).read()) >> (4 * (1 - x % 2)) & 15),
                    _ => self.color(u32::from(p.add(x / 8).read()) >> (7 - x % 8) & 1),
                }
            };
        }
    }
    fn unmask(&self, v: u32) -> u32 {
        let [r, g, b] = self.masks.map(|m| expand(v, m));
        r << 16 | g << 8 | b
    }
    fn color(&self, i: u32) -> u32 {
        self.palette.get(i as usize).copied().unwrap_or(0)
    }
    pub fn write(&self, x: i32, y: i32, from: &[u32]) {
        let (p, x) = (self.line(y), x as usize);
        for (i, &c) in from.iter().enumerate() {
            let x = x + i;
            // SAFETY: como em `read`.
            unsafe {
                match self.bpp {
                    32 => {
                        let v = if self.masks == M888 { c } else { self.mask(c) };
                        p.cast::<u32>().add(x).write_unaligned(v);
                    }
                    24 => p.add(x * 3).copy_from_nonoverlapping(c.to_le_bytes().as_ptr(), 3),
                    16 => p.cast::<u16>().add(x).write_unaligned(self.mask(c) as u16),
                    8 => p.add(x).write(self.nearest(c) as u8),
                    4 => {
                        let (q, shift) = (p.add(x / 2), 4 * (1 - x % 2));
                        q.write(q.read() & !(15 << shift) | (self.nearest(c) as u8) << shift);
                    }
                    _ => {
                        let (q, bit) = (p.add(x / 8), 0x80 >> (x % 8));
                        q.write(if self.nearest(c) != 0 { q.read() | bit } else { q.read() & !bit });
                    }
                }
            }
        }
    }
    fn mask(&self, c: u32) -> u32 {
        let parts = [c >> 16 & 255, c >> 8 & 255, c & 255];
        (0..3).fold(0, |v, i| {
            let m = self.masks[i];
            v | squeeze(parts[i], m).checked_shl(m.trailing_zeros()).unwrap_or(0)
        })
    }
    fn nearest(&self, c: u32) -> usize {
        let far = |p: u32| -> u32 { [16, 8, 0].iter().map(|s| (p >> s & 255).abs_diff(c >> s & 255).pow(2)).sum() };
        (0..self.palette.len()).min_by_key(|&i| far(self.palette[i])).unwrap_or(0)
    }
    pub fn fill(&self, r: &Rect, color: u32) {
        let r = r.meet(&self.area());
        if r.is_empty() {
            return;
        }
        if self.bpp == 32 {
            let v = if self.masks == M888 { color } else { self.mask(color) };
            for y in r.t..r.b {
                // SAFETY: dentro da imagem, e as linhas de 32 bits são alinhadas.
                let line = unsafe {
                    core::slice::from_raw_parts_mut(self.line(y).cast::<[u8; 4]>().add(r.l as usize), r.w() as usize)
                };
                line.fill(v.to_le_bytes());
            }
        } else {
            let line = alloc::vec![color; r.w() as usize];
            (r.t..r.b).for_each(|y| self.write(r.l, y, &line));
        }
    }
    pub fn area(&self) -> Rect {
        Rect { l: 0, t: 0, r: self.w, b: self.h }
    }
    /// Preto e branco, sem cores próprias: ao copiar valem as cores do destino.
    pub fn is_mono(&self) -> bool {
        self.bpp == 1 && *self.palette == MONO
    }
}
const MONO: [u32; 2] = [0, 0xff_ffff];

/// Uma imagem e a memória dela.
pub struct Bitmap {
    pub view: View,
    /// Vazia se a memória é do programa.
    memory: Vec<u128>,
    /// Os pontos estão ao alcance do programa, como em `CreateDIBSection`.
    pub direct: bool,
}

impl Bitmap {
    /// Imagem nova, toda em zero. `None` se não fizer sentido ou não couber.
    pub fn new(w: i32, h: i32, bpp: u32, palette: Option<Rc<[u32]>>, masks: [u32; 3], bottom_up: bool) -> Option<Self> {
        if w <= 0 || h <= 0 || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
            return None;
        }
        let stride = stride(w, bpp);
        let size = stride.checked_mul(h as usize).filter(|&s| s <= 1 << 30)?;
        let mut memory = Vec::new();
        memory.try_reserve_exact(size.div_ceil(16)).ok()?;
        memory.resize(size.div_ceil(16), 0);
        let palette = palette.unwrap_or_else(|| default_palette(bpp));
        let bits = memory.as_mut_ptr().cast();
        let masks = if masks == [0; 3] { default_masks(bpp) } else { masks };
        Some(Self { view: View { w, h, bpp, stride, bits, bottom_up, palette, masks }, memory, direct: false })
    }
    pub fn color(w: i32, h: i32) -> Option<Self> {
        Self::new(w, h, 32, None, [0; 3], false)
    }
    pub fn bytes(&self) -> usize {
        self.view.stride * self.view.h as usize
    }
    /// Passa a usar memória do programa (`CreateDIBSection` com uma área compartilhada).
    pub fn use_memory(&mut self, bits: *mut u8) {
        self.view.bits = bits;
        self.memory = Vec::new();
    }
}

fn default_masks(bpp: u32) -> [u32; 3] {
    if bpp == 16 { M555 } else { M888 }
}
pub fn default_palette(bpp: u32) -> Rc<[u32]> {
    match bpp {
        1 => Rc::new(MONO),
        4 => Rc::new([
            0, 0x80_0000, 0x8000, 0x80_8000, 0x80, 0x80_0080, 0x8080, 0xc0_c0c0, 0x80_8080, 0xff_0000, 0xff00,
            0xff_ff00, 0xff, 0xff_00ff, 0xffff, 0xff_ffff,
        ]),
        // Três bits de vermelho, três de verde e dois de azul.
        8 => (0..256u32).map(|i| (i >> 5) * 255 / 7 << 16 | (i >> 2 & 7) * 255 / 7 << 8 | (i & 3) * 85).collect(),
        _ => Rc::new([]),
    }
}

/// BITMAPINFO lida da memória do programa: a imagem, com os pontos em `bits`. Em
/// `DIB_PAL_COLORS` as cores são índices de uma paleta que não existe aqui, e valem as comuns.
pub unsafe fn describe(info: *const u8, usage: u32, bits: *mut u8) -> Option<(View, usize)> {
    if info.is_null() {
        return None;
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let u32_at = |at: usize| info.add(at).cast::<u32>().read_unaligned();
        let u16_at = |at: usize| u32::from(info.add(at).cast::<u16>().read_unaligned());
        let size = u32_at(0) as usize;
        let core = size == 12;
        let (w, h, bpp, compression, used) = if core {
            (u16_at(4) as i32, u16_at(6) as i32, u16_at(10), 0, 0)
        } else if size >= 40 {
            (u32_at(4) as i32, u32_at(8) as i32, u16_at(14), u32_at(16), u32_at(32))
        } else {
            return None;
        };
        // BI_RGB ou BI_BITFIELDS.
        if !(matches!(compression, 0 | 3) && matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32)) {
            return None;
        }
        let (w, rows) = (sane(w), sane(h.checked_abs()?));
        if w <= 0 || rows == 0 {
            return None;
        }
        let mut masks = default_masks(bpp);
        let mut after = size;
        if compression == 3 {
            masks = [40, 44, 48].map(u32_at);
            if size == 40 {
                after += 12;
            }
        }
        let palette = if bpp <= 8 {
            let count = if used == 0 { 1 << bpp } else { used.min(1 << bpp) } as usize;
            if usage != 0 {
                after += count * 2;
                default_palette(bpp)
            } else {
                let each = if core { 3 } else { 4 };
                let first = after;
                after += count * each;
                let color = |i: usize| {
                    let p = info.add(first + i * each);
                    u32::from_le_bytes([p.read(), p.add(1).read(), p.add(2).read(), 0])
                };
                (0..count).map(color).collect()
            }
        } else {
            if !core {
                after += used as usize * 4;
            }
            Rc::new([]) as Rc<[u32]>
        };
        let view = View { w, h: rows, bpp, stride: stride(w, bpp), bits, bottom_up: h > 0, palette, masks };
        Some((view, after))
    }
}

/// Imagem de 5-6-5 bits.
pub const fn masks_565() -> [u32; 3] {
    M565
}
