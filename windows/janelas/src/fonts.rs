//! Fontes vetoriais: leitura dos arquivos, escolha pela família pedida e desenho das letras.
//!
//! As do sistema são as Liberation, em `C:\Windows\Fonts`, que têm as medidas de Arial, Times
//! New Roman e Courier New. Os programas podem trazer outras. Sem o disco de dados não há
//! nenhuma, e o texto usa as letras de tamanho fixo de `text`.

use crate::types::*;
use crate::*;
use ab_glyph_rasterizer::{Point as Dot, Rasterizer, point};
use alloc::boxed::Box;
use alloc::rc::Rc;
use libm::{ceilf, floorf, roundf};
use ttf_parser::{GlyphId, OutlineBuilder, Tag, name_id};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(p: *const u16, access: u32, share: u32, s: usize, how: u32, flags: u32, template: usize) -> usize;
    fn GetFileSizeEx(h: usize, out: *mut u64) -> i32;
    fn ReadFile(h: usize, out: *mut u8, n: u32, done: *mut u32, over: usize) -> i32;
    fn CloseHandle(h: usize) -> i32;
}

const SANS: &str = "Liberation Sans";
const SERIF: &str = "Liberation Serif";
const MONO: &str = "Liberation Mono";
/// Família, arquivo, peso e itálico.
const SYSTEM: [(&str, &str, i32, bool); 12] = [
    (SANS, "LiberationSans-Regular", 400, false),
    (SANS, "LiberationSans-Bold", 700, false),
    (SANS, "LiberationSans-Italic", 400, true),
    (SANS, "LiberationSans-BoldItalic", 700, true),
    (SERIF, "LiberationSerif-Regular", 400, false),
    (SERIF, "LiberationSerif-Bold", 700, false),
    (SERIF, "LiberationSerif-Italic", 400, true),
    (SERIF, "LiberationSerif-BoldItalic", 700, true),
    (MONO, "LiberationMono-Regular", 400, false),
    (MONO, "LiberationMono-Bold", 700, false),
    (MONO, "LiberationMono-Italic", 400, true),
    (MONO, "LiberationMono-BoldItalic", 700, true),
];
/// Nomes pelos quais os programas perguntam se uma fonte existe, e o que recebem.
pub const FAMILIES: [(&str, &str); 6] =
    [("Arial", SANS), ("Courier New", MONO), (MONO, MONO), (SANS, SANS), (SERIF, SERIF), ("Times New Roman", SERIF)];

/// Maior arquivo de fonte aceito.
const MAX_FILE: u64 = 64 << 20;
/// Limite da memória das letras prontas.
const MAX_CACHE: usize = 4 << 20;

enum Load {
    /// Ainda não lido: nome do arquivo.
    Waiting(&'static str),
    Failed,
    /// `face` aponta para `data`, que nunca muda nem é entregue.
    Ready {
        face: Box<ttf_parser::Face<'static>>,
        #[allow(dead_code)]
        data: Rc<[u8]>,
    },
}

struct Entry {
    family: Vec<u16>,
    weight: i32,
    italic: bool,
    load: Load,
    /// Handle ou nome com que o programa a trouxe; vazio nas do sistema.
    source: Vec<u16>,
}

/// Uma fonte em um tamanho.
#[derive(Clone, Copy, PartialEq)]
pub struct Scaled {
    entry: usize,
    /// Pontos por unidade do desenho, em cada direção.
    sx: f32,
    sy: f32,
    /// Itálico e negrito feitos aqui, quando a família não os tem.
    slant: bool,
    thick: bool,
    pub ascent: i32,
    pub descent: i32,
    pub em: i32,
    pub gap: i32,
    pub average: i32,
    pub widest: i32,
    pub weight: i32,
    pub italic: bool,
    /// Bits de TEXTMETRIC.tmPitchAndFamily.
    pub pitch: u8,
}

/// Uma letra desenhada: canto em relação à origem na linha de base, e quanto cada ponto cobre.
#[derive(Default)]
pub struct Glyph {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub cover: Vec<u8>,
}

type Key = (usize, u32, u32, u8, u16);

pub struct Fonts {
    entries: Vec<Entry>,
    ready: BTreeMap<Key, Rc<Glyph>>,
    used: usize,
}

/// Traduz os contornos para pontos da imagem.
struct Pen<'a> {
    out: &'a mut Rasterizer,
    s: Scaled,
    dx: f32,
    dy: f32,
    start: Dot,
    at: Dot,
}
impl Pen<'_> {
    fn place(&self, x: f32, y: f32) -> Dot {
        let (x, y) = turn(&self.s, x, y);
        point(x + self.dx, self.dy - y)
    }
}
fn turn(s: &Scaled, x: f32, y: f32) -> (f32, f32) {
    let y = y * s.sy;
    (x * s.sx + if s.slant { y * 0.2 } else { 0.0 }, y)
}
impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.place(x, y);
        self.start = self.at;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.place(x, y);
        self.out.draw_line(self.at, p);
        self.at = p;
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, p) = (self.place(x1, y1), self.place(x, y));
        self.out.draw_quad(self.at, c, p);
        self.at = p;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, p) = (self.place(x1, y1), self.place(x2, y2), self.place(x, y));
        self.out.draw_cubic(self.at, a, b, p);
        self.at = p;
    }
    fn close(&mut self) {
        self.out.draw_line(self.at, self.start);
        self.at = self.start;
    }
}

fn read_file(path: &[u16]) -> Option<Rc<[u8]>> {
    const READ: u32 = 0x8000_0000;
    let path = ended(path);
    // SAFETY: caminho terminado em zero, e áreas locais do tamanho dado.
    unsafe {
        let h = CreateFileW(path.as_ptr(), READ, 7, 0, 3, 0, 0);
        if h == usize::MAX {
            return None;
        }
        let mut size = 0;
        let mut data = Vec::new();
        if GetFileSizeEx(h, &mut size) != 0 && size <= MAX_FILE && data.try_reserve_exact(size as usize).is_ok() {
            data.resize(size as usize, 0);
            let mut done = 0;
            if ReadFile(h, data.as_mut_ptr(), size as u32, &mut done, 0) == 0 || u64::from(done) != size {
                data.clear();
            }
        }
        CloseHandle(h);
        (!data.is_empty()).then(|| data.into())
    }
}

fn parse(data: Rc<[u8]>, index: u32) -> Load {
    // SAFETY: a fatia vale enquanto `data` existir, e as duas ficam juntas em `Load::Ready`.
    let bytes = unsafe { core::slice::from_raw_parts(data.as_ptr(), data.len()) };
    match ttf_parser::Face::parse(bytes, index) {
        Ok(face) => Load::Ready { face: Box::new(face), data },
        Err(_) => Load::Failed,
    }
}

/// Em que família das que existem cai um nome qualquer.
fn substitute(name: &[u16], pitch: u8) -> &'static str {
    let name: Vec<u8> = name.iter().map(|&c| u8::try_from(c).unwrap_or(b'?').to_ascii_lowercase()).collect();
    let has = |list: &[&str]| list.iter().any(|w| name.windows(w.len()).any(|p| p == w.as_bytes()));
    if has(&["courier", "consol", "mono", "fixed", "typewriter", " code"]) {
        MONO
    } else if has(&["sans"]) {
        SANS
    } else if has(&["times", "serif", "roman", "georgia", "garamond", "cambria", "palatino", "book"]) {
        SERIF
    } else if !name.is_empty() && has(&["arial", "segoe", "tahoma", "verdana", "shell dlg", "helv", "calibri"]) {
        SANS
    } else {
        // Só o que LOGFONT diz: largura fixa (1) ou a família (0x10 com serifa, 0x30 máquina).
        match pitch {
            p if p & 3 == 1 || p & 0xf0 == 0x30 => MONO,
            p if p & 0xf0 == 0x10 => SERIF,
            _ => SANS,
        }
    }
}

impl Fonts {
    pub const fn new() -> Self {
        Self { entries: Vec::new(), ready: BTreeMap::new(), used: 0 }
    }
    fn prepare(&mut self) {
        if !self.entries.is_empty() {
            return;
        }
        for (family, file, weight, italic) in SYSTEM {
            let family = family.encode_utf16().collect();
            self.entries.push(Entry { family, weight, italic, load: Load::Waiting(file), source: Vec::new() });
        }
    }
    fn face(&mut self, i: usize) -> Option<&ttf_parser::Face<'static>> {
        let e = self.entries.get_mut(i)?;
        if let Load::Waiting(file) = e.load {
            let path: Vec<u16> = "C:\\Windows\\Fonts\\".encode_utf16().chain(file.encode_utf16()).collect();
            let path: Vec<u16> = path.into_iter().chain(".ttf".encode_utf16()).collect();
            e.load = read_file(&path).map_or(Load::Failed, |d| parse(d, 0));
        }
        match &e.load {
            Load::Ready { face, .. } => Some(face),
            _ => None,
        }
    }

    /// Fonte para um pedido de LOGFONT. `None` se não há nenhuma: sem o disco de dados.
    pub fn choose(&mut self, numbers: &[i32; 5], flags: &[u8; 8], name: &[u16]) -> Option<Scaled> {
        self.prepare();
        let (weight, italic) = (if numbers[4] == 0 { 400 } else { numbers[4] }, flags[0] != 0);
        // Os programas põem `@` antes do nome para texto vertical.
        let name = name.strip_prefix(&[u16::from(b'@')]).unwrap_or(name);
        let best = |list: &[Entry], family: &[u16]| {
            let fits = |e: &&Entry| !matches!(e.load, Load::Failed) && same_text(&e.family, family);
            let far = |e: &Entry| (e.weight - weight).abs() + if e.italic == italic { 0 } else { 1000 };
            let found = list.iter().filter(fits).min_by_key(|e| far(e))?;
            list.iter().position(|e| core::ptr::eq(e, found))
        };
        let other: Vec<u16> = substitute(name, flags[7]).encode_utf16().collect();
        let i = best(&self.entries, name).or_else(|| best(&self.entries, &other))?;
        self.face(i)?;
        let e = &self.entries[i];
        let (thick, slant) = (weight >= 600 && e.weight < 600, italic && !e.italic);
        let real = if thick { weight } else { e.weight };
        let face = self.face(i)?;

        let upm = f32::from(face.units_per_em());
        let (mut up, mut down) = (f32::from(face.ascender()), -f32::from(face.descender()));
        if let Some(t) = face.tables().os2 {
            let (a, d) = (f32::from(t.windows_ascender()), f32::from(t.windows_descender()).abs());
            if a + d > 0.0 {
                (up, down) = (a, d);
            }
        }
        // Altura positiva é a da linha; negativa, a da letra.
        let asked = numbers[0].clamp(-2000, 2000);
        let scale = match asked {
            0 => 16.0 / (up + down),
            n if n > 0 => n as f32 / (up + down),
            n => -n as f32 / upm,
        };
        // As minúsculas ocupam um número inteiro de linhas, para ficarem nítidas.
        let x_height = face.x_height().map_or(0.0, f32::from) * scale;
        let sharp = if x_height >= 2.0 { roundf(x_height) / x_height } else { 1.0 };
        let average = |face: &ttf_parser::Face| {
            let letters = ('a'..='z').chain('A'..='Z');
            let sum = letters.filter_map(|c| face.glyph_hor_advance(face.glyph_index(c)?)).map(f32::from).sum::<f32>();
            sum / 52.0
        };
        let mean = average(face).max(1.0);
        let sx = if numbers[1] == 0 { scale } else { numbers[1].abs().min(2000) as f32 / mean };
        let mono = face.is_monospaced();
        let bounds = face.global_bounding_box();
        let widest = if mono { mean } else { f32::from(bounds.x_max) - f32::from(bounds.x_min) };
        let ascent = roundf(up * scale).max(1.0) as i32;
        let height = if asked > 0 { asked } else { roundf((up + down) * scale) as i32 };
        let gap = f32::from(face.line_gap()) - (up + down - f32::from(face.ascender()) + f32::from(face.descender()));
        let serif = same_text(&self.entries[i].family, &SERIF.encode_utf16().collect::<Vec<_>>());
        Some(Scaled {
            entry: i,
            sx,
            sy: scale * sharp,
            slant,
            thick,
            ascent,
            descent: (height - ascent).max(0),
            em: roundf(upm * scale) as i32,
            gap: roundf(gap.max(0.0) * scale) as i32,
            average: (roundf(mean * sx) as i32).max(1),
            widest: (ceilf(widest * sx) as i32).max(1),
            weight: real,
            italic: italic || self.entries[i].italic,
            pitch: if mono { 0x36 } else { 0x07 | if serif { 0x10 } else { 0x20 } },
        })
    }

    pub fn index(&mut self, s: &Scaled, c: char) -> u16 {
        self.face(s.entry).and_then(|f| f.glyph_index(c)).map_or(0, |g| g.0)
    }
    pub fn advance(&mut self, s: &Scaled, glyph: u16) -> i32 {
        let wide = self.face(s.entry).and_then(|f| f.glyph_hor_advance(GlyphId(glyph))).unwrap_or(0);
        roundf(f32::from(wide) * s.sx) as i32 + i32::from(s.thick && wide != 0)
    }
    /// A letra pronta, desenhada na primeira vez.
    pub fn glyph(&mut self, s: &Scaled, glyph: u16) -> Rc<Glyph> {
        let key = (s.entry, s.sx.to_bits(), s.sy.to_bits(), u8::from(s.slant) | u8::from(s.thick) << 1, glyph);
        if let Some(g) = self.ready.get(&key) {
            return g.clone();
        }
        let g = Rc::new(self.draw(s, glyph).unwrap_or_default());
        if self.used > MAX_CACHE {
            self.ready.clear();
            self.used = 0;
        }
        self.used += g.cover.len() + 128;
        self.ready.insert(key, g.clone());
        g
    }
    fn draw(&mut self, s: &Scaled, glyph: u16) -> Option<Glyph> {
        struct Nothing;
        impl OutlineBuilder for Nothing {
            fn move_to(&mut self, _: f32, _: f32) {}
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        let face = self.face(s.entry)?;
        let b = face.outline_glyph(GlyphId(glyph), &mut Nothing)?;
        let (x0, x1, y0, y1) = (b.x_min.into(), b.x_max.into(), b.y_min.into(), b.y_max.into());
        let corners = [(x0, y0), (x0, y1), (x1, y0), (x1, y1)].map(|(x, y)| turn(s, x, y));
        let most = |f: fn(&(f32, f32)) -> f32, more: bool| {
            let pick = |a: f32, b: f32| if more { a.max(b) } else { a.min(b) };
            corners.iter().map(f).fold(if more { f32::MIN } else { f32::MAX }, pick)
        };
        let (left, right) = (floorf(most(|c| c.0, false)), ceilf(most(|c| c.0, true)));
        let (low, top) = (floorf(most(|c| c.1, false)), ceilf(most(|c| c.1, true)));
        let (w, h) = ((right - left) as usize + 1, (top - low) as usize + 1);
        if w > 8192 || h > 8192 {
            return None;
        }
        let mut out = Rasterizer::new(w, h);
        let zero = point(0.0, 0.0);
        face.outline_glyph(
            GlyphId(glyph),
            &mut Pen { out: &mut out, s: *s, dx: -left, dy: top, start: zero, at: zero },
        );
        let mut cover = alloc::vec![0u8; w * h];
        out.for_each_pixel(|i, a| {
            if let Some(c) = cover.get_mut(i) {
                *c = (a.min(1.0) * 255.0 + 0.5) as u8;
            }
        });
        if s.thick {
            // O negrito que falta: cada ponto se espalha para a direita.
            for row in cover.chunks_mut(w) {
                (1..w).rev().for_each(|x| row[x] = row[x].max(row[x - 1]));
            }
        }
        Some(Glyph { x: left as i32, y: -top as i32, w: w as i32, h: h as i32, cover })
    }
    /// Caixa da letra, em pontos, sem desenhá-la: esquerda, direita, topo e base.
    pub fn bounds(&mut self, s: &Scaled, glyph: u16) -> (i32, i32) {
        let b = self.face(s.entry).and_then(|f| f.glyph_bounding_box(GlyphId(glyph)));
        b.map_or((0, 0), |b| (floorf(f32::from(b.x_min) * s.sx) as i32, ceilf(f32::from(b.x_max) * s.sx) as i32))
    }
    /// Uma tabela do arquivo; o número zero é o arquivo todo.
    pub fn table(&mut self, s: &Scaled, tag: u32) -> Option<Vec<u8>> {
        self.face(s.entry)?;
        let Load::Ready { face, data } = &self.entries[s.entry].load else { return None };
        if tag == 0 {
            return Some(data.to_vec());
        }
        face.raw_face().table(Tag(tag.swap_bytes())).map(<[u8]>::to_vec)
    }
    pub fn family(&self, s: &Scaled) -> Vec<u16> {
        self.entries.get(s.entry).map(|e| e.family.clone()).unwrap_or_default()
    }

    /// Acrescenta as fontes de um arquivo do programa. Devolve quantas são.
    fn add(&mut self, data: Rc<[u8]>, source: &[u16]) -> usize {
        self.prepare();
        let before = self.entries.len();
        for i in 0..ttf_parser::fonts_in_collection(&data).unwrap_or(1).min(64) {
            let load = parse(data.clone(), i);
            let Load::Ready { face, .. } = &load else { continue };
            let name = |id| {
                let names = face.names().into_iter().filter(|n| n.name_id == id && n.is_unicode());
                // Em UTF-16, com o byte mais alto primeiro.
                let units = |b: &[u8]| b.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect::<Vec<_>>();
                names.map(|n| units(n.name)).next()
            };
            let Some(family) = name(name_id::FAMILY) else { continue };
            let (weight, italic) = (face.weight().to_number().into(), face.is_italic());
            let family = family.into_iter().take(31).collect();
            self.entries.push(Entry { family, weight, italic, load, source: source.to_vec() });
        }
        self.entries.len() - before
    }
    /// As letras prontas ficam: a posição na lista não é usada de novo.
    fn remove(&mut self, source: &[u16]) -> bool {
        let mut any = false;
        for e in self.entries.iter_mut().filter(|e| !e.source.is_empty() && e.source == source) {
            e.load = Load::Failed;
            e.source.clear();
            any = true;
        }
        any
    }
    /// Famílias e estilos, para listar: nome, peso e itálico.
    pub fn list(&mut self) -> Vec<(Vec<u16>, i32, bool)> {
        self.prepare();
        if self.face(0).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (name, real) in FAMILIES {
            for s in SYSTEM.iter().filter(|s| s.0 == real) {
                out.push((name.encode_utf16().collect(), s.2, s.3));
            }
        }
        let own = self.entries.iter().filter(|e| !e.source.is_empty());
        out.extend(own.map(|e| (e.family.clone(), e.weight, e.italic)));
        out
    }
}

// ---- fontes trazidas pelo programa ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddFontMemResourceEx(p: *const u8, n: u32, _: usize, count: *mut u32) -> usize {
    if p.is_null() || u64::from(n) > MAX_FILE {
        return 0;
    }
    // SAFETY: contrato da função.
    let data = Rc::from(unsafe { core::slice::from_raw_parts(p, n as usize) });
    let mut s = state();
    let h = s.handle();
    let added = s.fonts.add(data, &[0, h as u16, (h >> 16) as u16]);
    if !count.is_null() {
        // SAFETY: idem.
        unsafe { count.write(added as u32) };
    }
    if added != 0 { h } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontMemResourceEx(h: usize) -> i32 {
    state().fonts.remove(&[0, h as u16, (h >> 16) as u16]).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddFontResourceExW(path: *const u16, _: u32, _: usize) -> i32 {
    // SAFETY: contrato da função.
    let path = unsafe { apoio::wstr(path) };
    let Some(data) = read_file(path) else { return 0 };
    state().fonts.add(data, path) as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddFontResourceExA(path: *const u8, flags: u32, _: usize) -> i32 {
    // SAFETY: idem.
    unsafe { AddFontResourceExW(ended(&widen(path)).as_ptr(), flags, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddFontResourceW(path: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { AddFontResourceExW(path, 0, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddFontResourceA(path: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { AddFontResourceExA(path, 0, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveFontResourceExW(path: *const u16, _: u32, _: usize) -> i32 {
    // SAFETY: idem.
    state().fonts.remove(unsafe { apoio::wstr(path) }).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveFontResourceExA(path: *const u8, _: u32, _: usize) -> i32 {
    // SAFETY: idem.
    state().fonts.remove(&unsafe { widen(path) }).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveFontResourceW(path: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { RemoveFontResourceExW(path, 0, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RemoveFontResourceA(path: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { RemoveFontResourceExA(path, 0, 0) }
}
