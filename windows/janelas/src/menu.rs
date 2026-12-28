//! Menus: a barra de uma janela, os que se abrem dela e os de contexto.
//!
//! Um menu aberto é uma janela principal sem moldura, que nunca recebe o teclado: quem o abriu
//! continua ativa e recebe as teclas. Enquanto houver um aberto, um laço próprio trata as
//! mensagens, e o mouse fica preso à janela dona.

use crate::controls::color;
use crate::types::*;
use crate::*;

/// Altura da barra, com uma só linha de itens.
pub const BAR: i32 = 20;

pub mod mf {
    pub const GRAYED: u32 = 1;
    pub const DISABLED: u32 = 2;
    pub const BITMAP: u32 = 4;
    pub const CHECKED: u32 = 8;
    pub const POPUP: u32 = 0x10;
    pub const BAR_BREAK: u32 = 0x20;
    pub const BREAK: u32 = 0x40;
    pub const HILITE: u32 = 0x80;
    pub const OWNER_DRAW: u32 = 0x100;
    pub const RADIO: u32 = 0x200;
    pub const BY_POSITION: u32 = 0x400;
    pub const SEPARATOR: u32 = 0x800;
    pub const DEFAULT: u32 = 0x1000;
    pub const SYSTEM: u32 = 0x2000;
    pub const RIGHT: u32 = 0x4000;
    pub const MOUSE: u32 = 0x8000;
    /// O que é tipo; o resto é estado.
    pub const KIND: u32 = BITMAP | BAR_BREAK | BREAK | OWNER_DRAW | RADIO | SEPARATOR | RIGHT;
    pub const STATE: u32 = GRAYED | DISABLED | CHECKED | HILITE | DEFAULT;
}

#[derive(Clone, Default)]
struct Item {
    kind: u32,
    state: u32,
    id: usize,
    sub: usize,
    text: Vec<u16>,
    data: usize,
    bitmap: usize,
    /// Imagens no lugar da marca: sem e com ela.
    marks: [usize; 2],
}

#[derive(Clone, Default)]
struct Menu {
    items: Vec<Item>,
    style: u32,
    background: usize,
    data: usize,
}

/// Um menu na tela. O primeiro pode ser a barra de uma janela.
struct Open {
    menu: usize,
    hwnd: Hwnd,
    bar: bool,
    /// Área de cada item, a partir do canto da janela.
    areas: Vec<Rect>,
    chosen: Option<usize>,
}

pub struct Menus {
    all: BTreeMap<usize, Menu>,
    /// Do mais de fora para o mais de dentro. Só uma thread por vez abre menus.
    open: Vec<Open>,
    owner: Hwnd,
    ending: bool,
}
impl Menus {
    pub const fn new() -> Self {
        Self { all: BTreeMap::new(), open: Vec::new(), owner: 0, ending: false }
    }
}

const INVALID_MENU: u32 = 1401;
const NOT_FOUND: u32 = 1456;

impl State {
    fn add_menu(&mut self, m: Menu) -> usize {
        let h = self.handle();
        self.menus.all.insert(h, m);
        h
    }
    /// Acaba com um menu e com os que ele contém.
    pub fn destroy_menu(&mut self, h: usize) -> bool {
        let Some(m) = self.menus.all.remove(&h) else { return false };
        for i in m.items.iter().filter(|i| i.sub != 0) {
            self.destroy_menu(i.sub);
        }
        true
    }
    /// Acha um item pela posição ou pelo número, procurando também nos menus de dentro.
    fn locate(&self, h: usize, id: u32, by_position: bool) -> Option<(usize, usize)> {
        fn deep(s: &State, h: usize, id: u32, depth: u32) -> Option<(usize, usize)> {
            let m = s.menus.all.get(&h)?;
            if let Some(i) = m.items.iter().position(|i| i.sub == 0 && i.id as u32 == id) {
                return Some((h, i));
            }
            let inside = m.items.iter().filter(|i| i.sub != 0 && depth < 32);
            let found = inside.clone().find_map(|i| deep(s, i.sub, id, depth + 1));
            found.or_else(|| m.items.iter().position(|i| i.sub != 0 && i.id as u32 == id).map(|i| (h, i)))
        }
        if by_position {
            let n = self.menus.all.get(&h)?.items.len();
            return (id as usize).lt(&n).then_some((h, id as usize));
        }
        deep(self, h, id, 0)
    }
    fn item(&mut self, h: usize, id: u32, by_position: bool) -> Option<&mut Item> {
        let (h, i) = self.locate(h, id, by_position)?;
        self.menus.all.get_mut(&h)?.items.get_mut(i)
    }

    /// Altura da barra de uma janela com esta largura. Zero sem menu.
    pub fn bar_height(&mut self, menu: usize, width: i32) -> i32 {
        if self.menus.all.get(&menu).is_none_or(|m| m.items.is_empty()) {
            return 0;
        }
        self.bar_areas(menu, width).last().map_or(0, |r| r.b)
    }
    fn bar_areas(&mut self, menu: usize, width: i32) -> Vec<Rect> {
        const SIDE: i32 = 8;
        let font = self.interface_font();
        let items = self.menus.all.get(&menu).map(|m| m.items.clone()).unwrap_or_default();
        let (mut x, mut y) = (0, 0);
        let mut out: Vec<Rect> = Vec::new();
        for i in items {
            let image = self.image_size(i.bitmap);
            let w = self.label_width(&font, &i.text).max(image.x) + 2 * SIDE;
            let forced = i.kind & (mf::BREAK | mf::BAR_BREAK) != 0;
            if x > 0 && (x + w > width || forced) {
                (x, y) = (0, y + BAR);
            }
            out.push(Rect::sized(x, y, w, BAR));
            x += w;
        }
        out
    }
    /// Largura de um texto sem os `&`.
    fn label_width(&mut self, font: &text::Font, label: &[u16]) -> i32 {
        let mut shown = Vec::with_capacity(label.len());
        let mut it = label.iter().copied();
        while let Some(c) = it.next() {
            shown.extend(if c == u16::from(b'&') { it.next() } else { Some(c) });
        }
        self.text_width(font, &shown)
    }
    fn image_size(&self, bitmap: usize) -> Point {
        self.bitmap(bitmap).map_or(Point::default(), |b| Point { x: b.view.w, y: b.view.h })
    }
}

// ---- criar e mudar ----

#[unsafe(no_mangle)]
pub extern "system" fn CreateMenu() -> usize {
    state().add_menu(Menu::default())
}
#[unsafe(no_mangle)]
pub extern "system" fn CreatePopupMenu() -> usize {
    state().add_menu(Menu::default())
}
#[unsafe(no_mangle)]
pub extern "system" fn DestroyMenu(h: usize) -> i32 {
    if state().destroy_menu(h) { 1 } else { fail(INVALID_MENU) }
}
#[unsafe(no_mangle)]
pub extern "system" fn IsMenu(h: usize) -> i32 {
    state().menus.all.contains_key(&h).into()
}

/// Um item a partir das opções MF_*, com o texto já em UTF-16.
unsafe fn build(flags: u32, id: usize, text: usize, ansi: bool) -> Item {
    let mut item = Item { kind: flags & mf::KIND, state: flags & mf::STATE, id, ..Item::default() };
    if flags & mf::POPUP != 0 {
        item.sub = id;
    }
    if flags & mf::OWNER_DRAW != 0 {
        item.data = text;
    } else if flags & mf::BITMAP != 0 {
        item.bitmap = text;
    } else if flags & mf::SEPARATOR == 0 {
        if text == 0 {
            item.kind |= mf::SEPARATOR;
        } else {
            // SAFETY: contrato das funções que chamam esta.
            item.text = unsafe { string(text, ansi) };
        }
    }
    item
}
unsafe fn string(p: usize, ansi: bool) -> Vec<u16> {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        match p {
            0..0x1_0000 => Vec::new(),
            _ if ansi => widen(p as *const u8),
            _ => apoio::wstr(p as *const u16).to_vec(),
        }
    }
}
/// Põe um item antes de outro, ou no fim.
fn insert(h: usize, at: u32, by_position: bool, item: Item) -> i32 {
    let mut s = state();
    let place = s.locate(h, at, by_position);
    let (h, i) = place.unwrap_or((h, usize::MAX));
    let Some(m) = s.menus.all.get_mut(&h) else { return fail(INVALID_MENU) };
    let i = i.min(m.items.len());
    m.items.insert(i, item);
    1
}

macro_rules! by_flags {
    ($($append:ident, $insert:ident, $modify:ident, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $append(h: usize, flags: u32, id: usize, text: usize) -> i32 {
            // SAFETY: contrato da função.
            insert(h, u32::MAX, true, unsafe { build(flags, id, text, $ansi) })
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $insert(h: usize, at: u32, flags: u32, id: usize, text: usize) -> i32 {
            // SAFETY: idem.
            insert(h, at, flags & mf::BY_POSITION != 0, unsafe { build(flags, id, text, $ansi) })
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $modify(h: usize, at: u32, flags: u32, id: usize, text: usize) -> i32 {
            // SAFETY: idem.
            let new = unsafe { build(flags, id, text, $ansi) };
            let mut s = state();
            let Some(i) = s.item(h, at, flags & mf::BY_POSITION != 0) else { return fail(NOT_FOUND) };
            let old = core::mem::replace(i, new).sub;
            if old != 0 && old != id {
                s.destroy_menu(old);
            }
            1
        }
    )*};
}
by_flags! {
    AppendMenuW, InsertMenuW, ModifyMenuW, false;
    AppendMenuA, InsertMenuA, ModifyMenuA, true;
}

/// MENUITEMINFO.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    size: u32,
    mask: u32,
    kind: u32,
    state: u32,
    id: u32,
    sub: usize,
    checked: usize,
    unchecked: usize,
    data: usize,
    text: usize,
    len: u32,
    bitmap: usize,
}
mod miim {
    pub const STATE: u32 = 1;
    pub const ID: u32 = 2;
    pub const SUBMENU: u32 = 4;
    pub const MARKS: u32 = 8;
    pub const TYPE: u32 = 0x10;
    pub const DATA: u32 = 0x20;
    pub const STRING: u32 = 0x40;
    pub const BITMAP: u32 = 0x80;
    pub const KIND: u32 = 0x100;
}
/// Muda em um item o que `mask` diz.
unsafe fn apply(item: &mut Item, i: &Info, ansi: bool) {
    let has = |m: u32| i.mask & m != 0;
    if has(miim::STATE) {
        item.state = i.state & mf::STATE;
    }
    if has(miim::ID) {
        item.id = i.id as usize;
    }
    if has(miim::SUBMENU) {
        item.sub = i.sub;
    }
    if has(miim::MARKS) {
        item.marks = [i.unchecked, i.checked];
    }
    if has(miim::DATA) {
        item.data = i.data;
    }
    if has(miim::TYPE | miim::KIND) {
        item.kind = i.kind & mf::KIND;
    }
    if has(miim::BITMAP) {
        item.bitmap = i.bitmap;
    }
    if has(miim::TYPE) && i.kind & mf::BITMAP != 0 {
        item.bitmap = i.text;
    } else if has(miim::STRING) || has(miim::TYPE) && i.kind & (mf::SEPARATOR | mf::OWNER_DRAW) == 0 {
        // SAFETY: contrato das funções que chamam esta.
        item.text = unsafe { string(i.text, ansi) };
    }
}
macro_rules! by_info {
    ($($insert:ident, $set:ident, $get:ident, $string:ident, $t:ty, $convert:expr, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $insert(h: usize, at: u32, by_position: i32, i: *const Info) -> i32 {
            let mut item = Item::default();
            // SAFETY: contrato da função.
            unsafe { apply(&mut item, &read(i), $ansi) };
            insert(h, at, by_position != 0, item)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $set(h: usize, at: u32, by_position: i32, i: *const Info) -> i32 {
            // SAFETY: idem.
            let info = unsafe { read(i) };
            let mut s = state();
            let Some(item) = s.item(h, at, by_position != 0) else { return fail(NOT_FOUND) };
            // SAFETY: idem.
            unsafe { apply(item, &info, $ansi) };
            1
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $get(h: usize, at: u32, by_position: i32, out: *mut Info) -> i32 {
            let Some(item) = state().item(h, at, by_position != 0).cloned() else { return fail(NOT_FOUND) };
            // SAFETY: idem.
            unsafe {
                let mut i = read(out);
                (i.kind, i.state) = (item.kind, item.state);
                (i.sub, [i.unchecked, i.checked], i.data) = (item.sub, item.marks, item.data);
                if i.mask & miim::ID != 0 {
                    i.id = item.id as u32;
                }
                if i.mask & (miim::STRING | miim::TYPE) != 0 && item.kind & (mf::SEPARATOR | mf::BITMAP) == 0 {
                    let text: Vec<$t> = $convert(&item.text);
                    if i.text != 0 && i.len > 0 {
                        copy(&text, i.text as *mut $t, i.len as i32);
                    }
                    i.len = text.len() as u32;
                } else {
                    i.len = 0;
                }
                let size = (i.size as usize).min(size_of::<Info>());
                if size >= size_of::<Info>() {
                    i.bitmap = item.bitmap;
                }
                out.cast::<u8>().copy_from_nonoverlapping((&raw const i).cast(), size);
            }
            1
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $string(h: usize, at: u32, out: *mut $t, cap: i32, flags: u32) -> i32 {
            let Some(item) = state().item(h, at, flags & mf::BY_POSITION != 0).cloned() else { return 0 };
            let text: Vec<$t> = $convert(&item.text);
            // SAFETY: idem.
            if out.is_null() || cap == 0 { text.len() as i32 } else { unsafe { copy(&text, out, cap) } }
        }
    )*};
}
by_info! {
    InsertMenuItemW, SetMenuItemInfoW, GetMenuItemInfoW, GetMenuStringW, u16, |t: &[u16]| t.to_vec(), false;
    InsertMenuItemA, SetMenuItemInfoA, GetMenuItemInfoA, GetMenuStringA, u8, narrow, true;
}
/// A estrutura antiga não tem o último campo.
unsafe fn read(p: *const Info) -> Info {
    let mut i = core::mem::MaybeUninit::<Info>::zeroed();
    // SAFETY: contrato das funções que chamam esta: o primeiro campo é o tamanho; e todos os
    // valores servem para os campos.
    unsafe {
        let size = (p.cast::<u32>().read() as usize).min(size_of::<Info>());
        i.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(p.cast(), size);
        i.assume_init()
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveMenu(h: usize, id: u32, flags: u32) -> i32 {
    let mut s = state();
    let Some((h, i)) = s.locate(h, id, flags & mf::BY_POSITION != 0) else { return fail(NOT_FOUND) };
    if let Some(m) = s.menus.all.get_mut(&h) {
        m.items.remove(i);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteMenu(h: usize, id: u32, flags: u32) -> i32 {
    let sub = state().item(h, id, flags & mf::BY_POSITION != 0).map_or(0, |i| i.sub);
    let done = RemoveMenu(h, id, flags);
    if sub != 0 {
        state().destroy_menu(sub);
    }
    done
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemCount(h: usize) -> i32 {
    match state().menus.all.get(&h) {
        Some(m) => m.items.len() as i32,
        None => {
            fail(INVALID_MENU);
            -1
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemID(h: usize, i: i32) -> u32 {
    state().item(h, i as u32, true).filter(|i| i.sub == 0).map_or(u32::MAX, |i| i.id as u32)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSubMenu(h: usize, i: i32) -> usize {
    state().item(h, i as u32, true).map_or(0, |i| i.sub)
}
/// Estado antigo de um item; muda os bits de `mask` para os de `new`.
fn mark(h: usize, id: u32, new: u32, mask: u32, by_position: bool) -> Option<u32> {
    let mut s = state();
    let i = s.item(h, id, by_position)?;
    let old = i.state;
    i.state = old & !mask | new & mask;
    Some(old)
}
#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuItem(h: usize, id: u32, flags: u32) -> u32 {
    mark(h, id, flags, mf::CHECKED, flags & mf::BY_POSITION != 0).map_or(u32::MAX, |old| old & mf::CHECKED)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnableMenuItem(h: usize, id: u32, flags: u32) -> i32 {
    const OFF: u32 = mf::GRAYED | mf::DISABLED;
    mark(h, id, flags, OFF, flags & mf::BY_POSITION != 0).map_or(-1, |old| (old & OFF) as i32)
}
#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuRadioItem(h: usize, first: u32, last: u32, chosen: u32, flags: u32) -> i32 {
    let by_position = flags & mf::BY_POSITION != 0;
    let mut s = state();
    for id in first..=last.min(first.saturating_add(4096)) {
        if let Some(i) = s.item(h, id, by_position) {
            i.kind = if id == chosen { i.kind | mf::RADIO } else { i.kind };
            i.state = if id == chosen { i.state | mf::CHECKED } else { i.state & !mf::CHECKED };
        }
    }
    s.item(h, chosen, by_position).is_some().into()
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuState(h: usize, id: u32, flags: u32) -> u32 {
    let mut s = state();
    let Some(i) = s.item(h, id, flags & mf::BY_POSITION != 0).cloned() else { return u32::MAX };
    match s.menus.all.get(&i.sub) {
        // Nos que abrem outro menu, a segunda parte é quantos itens ele tem.
        Some(m) => (i.kind | i.state | mf::POPUP) & 0xff | (m.items.len() as u32) << 8,
        None => i.kind | i.state,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn HiliteMenuItem(_: Hwnd, h: usize, id: u32, flags: u32) -> i32 {
    mark(h, id, flags, mf::HILITE, flags & mf::BY_POSITION != 0).is_some().into()
}
#[unsafe(no_mangle)]
pub extern "system" fn SetMenuDefaultItem(h: usize, id: u32, by_position: u32) -> i32 {
    let mut s = state();
    let Some(m) = s.menus.all.get_mut(&h) else { return fail(INVALID_MENU) };
    for (n, i) in m.items.iter_mut().enumerate() {
        let on = if by_position != 0 { n == id as usize } else { i.id as u32 == id };
        i.state = i.state & !mf::DEFAULT | if on { mf::DEFAULT } else { 0 };
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuDefaultItem(h: usize, by_position: u32, _: u32) -> u32 {
    let s = state();
    let found = s.menus.all.get(&h).and_then(|m| m.items.iter().position(|i| i.state & mf::DEFAULT != 0));
    let id = |i: usize| s.menus.all.get(&h).map_or(u32::MAX, |m| m.items[i].id as u32);
    found.map_or(u32::MAX, |i| if by_position != 0 { i as u32 } else { id(i) })
}
#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemBitmaps(h: usize, id: u32, flags: u32, off: usize, on: usize) -> i32 {
    let mut s = state();
    let Some(i) = s.item(h, id, flags & mf::BY_POSITION != 0) else { return fail(NOT_FOUND) };
    i.marks = [off, on];
    1
}
/// MENUINFO: tamanho, campos, estilo, altura, fundo, ajuda e valor do programa.
#[repr(C)]
pub struct MenuInfo {
    size: u32,
    mask: u32,
    style: u32,
    height: u32,
    background: usize,
    help: u32,
    data: usize,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetMenuInfo(h: usize, i: *const MenuInfo) -> i32 {
    // SAFETY: contrato da função.
    let i = unsafe { &*i };
    let mut s = state();
    let Some(m) = s.menus.all.get_mut(&h) else { return fail(INVALID_MENU) };
    if i.mask & 2 != 0 {
        m.background = i.background;
    }
    if i.mask & 8 != 0 {
        m.data = i.data;
    }
    if i.mask & 0x10 != 0 {
        m.style = i.style;
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMenuInfo(h: usize, out: *mut MenuInfo) -> i32 {
    let Some(m) = state().menus.all.get(&h).cloned() else { return fail(INVALID_MENU) };
    // SAFETY: contrato da função.
    unsafe { ((*out).style, (*out).background, (*out).data) = (m.style, m.background, m.data) };
    1
}

// ---- modelos ----

/// Lê um modelo de menu, comum ou estendido.
struct Template {
    p: *const u8,
    start: usize,
}
impl Template {
    fn u16(&mut self) -> u16 {
        // SAFETY: o modelo é um recurso do programa ou foi montado por ele, como a API pede.
        unsafe {
            let v = self.p.cast::<u16>().read_unaligned();
            self.p = self.p.add(2);
            v
        }
    }
    fn u32(&mut self) -> u32 {
        u32::from(self.u16()) | u32::from(self.u16()) << 16
    }
    fn text(&mut self) -> Vec<u16> {
        core::iter::from_fn(|| Some(self.u16()).filter(|&c| c != 0)).collect()
    }
    fn align(&mut self) {
        while (self.p.addr() - self.start) % 4 != 0 {
            self.u16();
        }
    }
    fn common(&mut self, depth: u32) -> usize {
        const LAST: u32 = 0x80;
        let mut menu = Menu::default();
        loop {
            let flags = u32::from(self.u16());
            let popup = flags & mf::POPUP != 0;
            let id = if popup { 0 } else { self.u16().into() };
            let text = self.text();
            let sub = if popup && depth < 32 { self.common(depth + 1) } else { 0 };
            let mut kind = flags & mf::KIND & !mf::BITMAP;
            if text.is_empty() && !popup && id == 0 {
                kind |= mf::SEPARATOR;
            }
            let state = flags & (mf::GRAYED | mf::DISABLED | mf::CHECKED);
            menu.items.push(Item { kind, state, id: if popup { sub } else { id }, sub, text, ..Item::default() });
            if flags & LAST != 0 {
                return state_add(menu);
            }
        }
    }
    fn extended(&mut self, depth: u32) -> usize {
        let mut menu = Menu::default();
        loop {
            self.align();
            let (kind, state, id) = (self.u32(), self.u32(), self.u32() as usize);
            let info = self.u16();
            let text = self.text();
            self.align();
            let mut sub = 0;
            if info & 1 != 0 && depth < 32 {
                self.u32();
                sub = self.extended(depth + 1);
            }
            menu.items.push(Item { kind: kind & mf::KIND, state: state & mf::STATE, id, sub, text, ..Item::default() });
            if info & 0x80 != 0 {
                return state_add(menu);
            }
        }
    }
}
fn state_add(m: Menu) -> usize {
    state().add_menu(m)
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuIndirectW(p: *const u8) -> usize {
    if p.is_null() {
        return 0;
    }
    let mut t = Template { p, start: p.addr() };
    let (version, offset) = (t.u16(), t.u16());
    // SAFETY: contrato da função: o deslocamento é parte do modelo.
    t.p = unsafe { t.p.add(offset.into()) };
    if version == 0 { t.common(0) } else { t.extended(0) }
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuIndirectA(p: *const u8) -> usize {
    LoadMenuIndirectW(p)
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuW(module: usize, name: *const u16) -> usize {
    const KIND: *const u16 = core::ptr::without_provenance(4);
    // SAFETY: a `kernel32` confere os recursos.
    unsafe {
        match FindResourceW(module, name, KIND) {
            0 => 0,
            entry => LoadMenuIndirectW(LoadResource(module, entry) as *const u8),
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadMenuA(module: usize, name: *const u8) -> usize {
    // SAFETY: contrato da função.
    LoadMenuW(module, unsafe { Name::narrow(name) }.ended())
}
/// O menu que uma classe dá às janelas dela.
pub fn from_class(module: usize, name: usize, ansi: bool) -> usize {
    if ansi {
        // SAFETY: nome dado no registro da classe.
        unsafe { LoadMenuA(module, name as *const u8) }
    } else {
        LoadMenuW(module, name as *const u16)
    }
}

// ---- menus das janelas ----

#[unsafe(no_mangle)]
pub extern "system" fn GetMenu(h: Hwnd) -> usize {
    let s = state();
    let id = s.windows.get(&h).filter(|w| w.parent == 0).map_or(0, |w| w.id);
    if s.menus.all.contains_key(&id) { id } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetMenu(h: Hwnd, menu: usize) -> i32 {
    {
        let mut s = state();
        if menu != 0 && !s.menus.all.contains_key(&menu) {
            return fail(INVALID_MENU);
        }
        let Some(w) = s.windows.get_mut(&h).filter(|w| w.parent == 0) else { return fail(INVALID_WINDOW) };
        w.id = menu;
    }
    DrawMenuBar(h)
}
/// Refaz a barra, que pode ter mudado de altura.
#[unsafe(no_mangle)]
pub extern "system" fn DrawMenuBar(h: Hwnd) -> i32 {
    let same = {
        let mut s = state();
        let Some(before) = s.windows.get(&h).map(|w| w.inner) else { return fail(INVALID_WINDOW) };
        s.settle(h, false);
        let same = s.windows.get(&h).is_some_and(|w| w.inner == before);
        if let Some(w) = s.windows.get_mut(&h) {
            w.inner = before;
        }
        same
    };
    if same {
        repaint_bar(h);
    } else {
        window::SetWindowPos(h, 0, 0, 0, 0, 0, 0x37);
    }
    1
}
fn repaint_bar(h: Hwnd) {
    if GetMenu(h) != 0 && state().is_visible(h) {
        let dc = paint::GetWindowDC(h);
        paint_bar(h, dc);
        paint::ReleaseDC(h, dc);
    }
}
/// Uma cópia do menu do sistema, que o programa pode mudar.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMenu(h: Hwnd, revert: i32) -> usize {
    let mut s = state();
    let Some(w) = s.windows.get(&h) else { return fail(INVALID_WINDOW) as usize };
    let (old, style) = (w.system_menu, w.style);
    if revert != 0 {
        s.destroy_menu(old);
        if let Some(w) = s.windows.get_mut(&h) {
            w.system_menu = 0;
        }
        return 0;
    }
    if old != 0 || style & ws::SYSMENU == 0 {
        return old;
    }
    let item = |id: usize, text: &str| Item { id, text: text.encode_utf16().collect(), ..Item::default() };
    let mut menu = Menu::default();
    menu.items = alloc::vec![
        item(0xf120, "&Restaurar"),
        item(0xf010, "&Mover"),
        item(0xf000, "&Tamanho"),
        item(0xf020, "Mi&nimizar"),
        item(0xf030, "Ma&ximizar"),
        Item { kind: mf::SEPARATOR, ..Item::default() },
        item(0xf060, "&Fechar\tAlt+F4"),
    ];
    let new = s.add_menu(menu);
    if let Some(w) = s.windows.get_mut(&h) {
        w.system_menu = new;
    }
    new
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuCheckMarkDimensions() -> i32 {
    15 << 16 | 15
}

// ---- desenho ----

const FACE: u32 = 0xf2_f2f2;
const HOT: u32 = 0x91_c9f7;
const LINE: u32 = 0xd0_d0d0;
const GREY: u32 = 0x8a_8a8a;
/// Coluna das marcas e imagens, e a das setas dos menus de dentro.
const GUTTER: i32 = 28;
const ARROW: i32 = 20;
const EDGE: i32 = 2;

fn words(dc: usize, text: &[u16], r: Rect, ink: u32, flags: u32) {
    gdi::SetTextColor(dc, bitmap::swap(ink));
    let mut r = r;
    // SAFETY: variáveis locais. DT_SINGLELINE | DT_VCENTER.
    unsafe { text::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut r, flags | 0x24) };
}
fn with_font(dc: usize, bold: bool, f: impl FnOnce()) {
    let font = {
        let mut s = state();
        let font = if bold {
            s.new_font([-12, 0, 0, 0, 700], [0; 8], "Segoe UI".encode_utf16().collect())
        } else {
            s.interface_font()
        };
        s.add(gdi::Object::Font(font))
    };
    let old = gdi::SelectObject(dc, font);
    gdi::SetBkMode(dc, 1);
    f();
    gdi::SelectObject(dc, old);
    gdi::DeleteObject(font);
}
/// Uma imagem no meio de uma área.
fn image(dc: usize, bitmap: usize, r: &Rect) {
    let (size, deep) = {
        let s = state();
        (s.image_size(bitmap), s.bitmap(bitmap).is_some_and(|b| b.view.bpp == 32))
    };
    if size.x == 0 {
        return;
    }
    let from = gdi::CreateCompatibleDC(dc);
    let old = gdi::SelectObject(from, bitmap);
    let (x, y) = (r.l + (r.w() - size.x) / 2, r.t + (r.h() - size.y) / 2);
    if deep {
        // AC_SRC_ALPHA, com a transparência de cada ponto.
        draw::AlphaBlend(dc, x, y, size.x, size.y, from, 0, 0, size.x, size.y, 0x01ff_0000);
    } else {
        draw::BitBlt(dc, x, y, size.x, size.y, from, 0, 0, 0xcc_0020);
    }
    gdi::SelectObject(from, old);
    gdi::DeleteDC(from);
}

/// DRAWITEMSTRUCT.
#[repr(C)]
pub struct Drawn {
    pub kind: u32,
    pub id: u32,
    pub item: u32,
    pub action: u32,
    pub state: u32,
    pub window: usize,
    pub dc: usize,
    pub area: Rect,
    pub data: usize,
}
/// MEASUREITEMSTRUCT.
#[repr(C)]
pub struct Measured {
    pub kind: u32,
    pub id: u32,
    pub item: u32,
    pub width: u32,
    pub height: u32,
    pub data: usize,
}
const OF_MENU: u32 = 1;

fn paint_item(owner: Hwnd, menu: usize, i: &Item, dc: usize, r: &Rect, chosen: bool, bar: bool) {
    if i.kind & mf::OWNER_DRAW != 0 {
        let off = i.state & (mf::GRAYED | mf::DISABLED);
        let state = u32::from(chosen) | off << 1 | i.state & mf::CHECKED;
        let item = Drawn {
            kind: OF_MENU,
            id: 0,
            item: i.id as u32,
            action: 1,
            state,
            window: menu,
            dc,
            area: *r,
            data: i.data,
        };
        send::send(owner, wm::DRAWITEM, 0, &raw const item as isize);
        return;
    }
    let grey = i.state & (mf::GRAYED | mf::DISABLED) != 0;
    if i.kind & mf::SEPARATOR != 0 {
        color(
            dc,
            &Rect { l: r.l + if bar { 0 } else { GUTTER }, t: r.t + r.h() / 2, b: r.t + r.h() / 2 + 1, ..*r },
            LINE,
        );
        return;
    }
    if chosen {
        color(dc, r, if grey { 0xe6_e6e6 } else { HOT });
    }
    let ink = if grey { GREY } else { 0 };
    with_font(dc, i.state & mf::DEFAULT != 0, || {
        if bar {
            image(dc, i.bitmap, r);
            words(dc, &i.text, *r, ink, 1);
            return;
        }
        let side = Rect { r: r.l + GUTTER, ..*r };
        let checked = i.state & mf::CHECKED != 0;
        match i.marks[usize::from(checked)] {
            0 if checked && i.kind & mf::RADIO != 0 => {
                let (x, y) = ((side.l + side.r) / 2, (side.t + side.b) / 2);
                color(dc, &Rect::sized(x - 3, y - 2, 6, 4), ink);
                color(dc, &Rect::sized(x - 2, y - 3, 4, 6), ink);
            }
            0 if checked => {
                let (x, y) = ((side.l + side.r) / 2 - 5, (side.t + side.b) / 2 - 5);
                controls::tick(dc, x, y, ink);
            }
            mark => image(dc, if mark != 0 { mark } else { i.bitmap }, &side),
        }
        let mut parts = i.text.splitn(2, |&c| c == 9 || c == 8);
        let label = parts.next().unwrap_or_default();
        words(dc, label, Rect { l: r.l + GUTTER + 4, ..*r }, ink, 0);
        if i.kind & mf::BITMAP != 0 {
            image(dc, i.bitmap, r);
        }
        if let Some(keys) = parts.next() {
            words(dc, keys, Rect { r: r.r - ARROW, ..*r }, ink, 0x802);
        }
        if i.sub != 0 {
            scroll::triangle(dc, &Rect { l: r.r - ARROW, ..*r }, 2, ink);
        }
    });
}

/// Barra de uma janela, em um DC que começa no canto dela.
pub fn paint_bar(h: Hwnd, dc: usize) {
    let (menu, items, areas, all, chosen) = {
        let mut s = state();
        let Some(w) = s.windows.get(&h).filter(|w| w.parent == 0) else { return };
        let (menu, canvas, outer, inner) = (w.id, w.canvas, w.outer, w.inner);
        let Some(items) = s.menus.all.get(&menu).map(|m| m.items.clone()) else { return };
        let (dx, dy) = (canvas.l - outer.l, canvas.t - outer.t);
        let areas: Vec<Rect> = s.bar_areas(menu, canvas.w()).iter().map(|r| r.shift(dx, dy)).collect();
        let all = Rect::sized(dx, dy, canvas.w(), inner.t - canvas.t);
        let chosen = s.menus.open.first().filter(|o| o.bar && o.hwnd == h).and_then(|o| o.chosen);
        (menu, items, areas, all, chosen)
    };
    color(dc, &all, 0xff_ffff);
    for (n, (i, r)) in items.iter().zip(&areas).enumerate() {
        paint_item(h, menu, i, dc, r, chosen == Some(n), true);
    }
}

/// Classe das janelas dos menus abertos.
pub extern "system" fn popup(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    const GET_MENU: u32 = 0x1e1;
    match m {
        wm::ERASEBKGND => 1,
        GET_MENU => state().menus.open.iter().find(|o| o.hwnd == h).map_or(0, |o| o.menu as isize),
        wm::PAINT => {
            let found = {
                let s = state();
                let open = s.menus.open.iter().find(|o| o.hwnd == h);
                open.and_then(|o| {
                    let m = s.menus.all.get(&o.menu)?;
                    Some((o.menu, m.items.clone(), m.background, o.areas.clone(), o.chosen, s.menus.owner))
                })
            };
            controls::painting(h, |dc, r| {
                let Some((menu, items, background, areas, chosen, owner)) = found else { return };
                color(dc, &r, FACE);
                if background != 0 {
                    // SAFETY: variável local.
                    unsafe { draw::FillRect(dc, &r, background) };
                }
                for (n, (i, area)) in items.iter().zip(&areas).enumerate() {
                    paint_item(owner, menu, i, dc, area, chosen == Some(n), false);
                }
                let line = gdi::CreateSolidBrush(0x00a0_a0a0);
                // SAFETY: idem.
                unsafe { draw::FrameRect(dc, &r, line) };
                gdi::DeleteObject(line);
            });
            0
        }
        _ => default::DefWindowProcImpl(h, m, w, l),
    }
}

/// Tamanho e lugar de cada item de um menu aberto. Um mais alto do que a tela vira colunas.
fn measure(owner: Hwnd, menu: usize) -> (Vec<Rect>, i32, i32) {
    let items = state().menus.all.get(&menu).map(|m| m.items.clone()).unwrap_or_default();
    let tallest = screen::work().h() - 8;
    let mut sizes = Vec::new();
    for i in &items {
        if i.kind & mf::OWNER_DRAW != 0 {
            let mut m = Measured { kind: OF_MENU, id: 0, item: i.id as u32, width: 0, height: 0, data: i.data };
            send::send(owner, wm::MEASUREITEM, 0, &raw mut m as isize);
            sizes.push((m.width.min(4096) as i32 + 15, 0, (m.height.min(4096) as i32).max(1)));
            continue;
        }
        if i.kind & mf::SEPARATOR != 0 {
            sizes.push((0, 0, 7));
            continue;
        }
        let mut s = state();
        let font = s.interface_font();
        let mut parts = i.text.splitn(2, |&c| c == 9 || c == 8);
        let label = s.label_width(&font, parts.next().unwrap_or_default());
        let keys = parts.next().map_or(0, |k| s.text_width(&font, k) + 24);
        let image = s.image_size(i.bitmap);
        let wide = if i.kind & mf::BITMAP != 0 { label.max(image.x) } else { label };
        sizes.push((GUTTER + 8 + wide + ARROW, keys, 22.max(image.y + 4)));
    }
    let (mut x, mut y, mut deepest, mut start) = (EDGE, EDGE, 0, 0);
    let mut areas: Vec<Rect> = Vec::new();
    let finish = |areas: &mut Vec<Rect>, from: usize, x: i32| {
        let part = &sizes[from..areas.len()];
        let wide = part.iter().map(|s| s.0).max().unwrap_or(0) + part.iter().map(|s| s.1).max().unwrap_or(0);
        areas[from..].iter_mut().for_each(|r| r.r = x + wide);
        x + wide
    };
    for (n, (i, size)) in items.iter().zip(&sizes).enumerate() {
        let forced = i.kind & (mf::BREAK | mf::BAR_BREAK) != 0;
        if n > start && (y + size.2 + EDGE > tallest || forced) {
            x = finish(&mut areas, start, x);
            (y, start) = (EDGE, n);
        }
        areas.push(Rect::sized(x, y, 0, size.2));
        y += size.2;
        deepest = deepest.max(y);
    }
    let right = finish(&mut areas, start, x);
    (areas, right.max(40) + EDGE, deepest.max(8) + EDGE)
}

// ---- menus abertos ----

mod tpm {
    pub const CENTER: u32 = 4;
    pub const RIGHT: u32 = 8;
    pub const MIDDLE: u32 = 0x10;
    pub const BOTTOM: u32 = 0x20;
    pub const NO_NOTIFY: u32 = 0x80;
    pub const RETURN: u32 = 0x100;
}
/// Quanto o ponteiro fica parado em um item antes de o menu de dentro abrir.
const PATIENCE: u32 = 200;

/// Abre um menu com o canto em um ponto. `beside` é a área que ele não deve cobrir.
fn open(menu: usize, index: usize, at: Point, flags: u32, beside: Option<Rect>) {
    let (owner, level) = {
        let s = state();
        (s.menus.owner, s.menus.open.len())
    };
    if flags & tpm::NO_NOTIFY == 0 {
        let system = state().windows.get(&owner).is_some_and(|w| w.system_menu == menu);
        let l = (index & 0xffff) as isize | isize::from(system) << 16;
        send::send(owner, wm::INITMENUPOPUP, menu, l);
    }
    if !state().menus.all.contains_key(&menu) {
        return;
    }
    let (areas, w, h) = measure(owner, menu);
    let screen = screen::work();
    let (mut x, mut y) = (at.x, at.y);
    if flags & tpm::RIGHT != 0 {
        x -= w;
    } else if flags & tpm::CENTER != 0 {
        x -= w / 2;
    }
    if flags & tpm::BOTTOM != 0 {
        y -= h;
    } else if flags & tpm::MIDDLE != 0 {
        y -= h / 2;
    }
    if x + w > screen.r {
        // Do outro lado do menu de fora, se couber.
        x = beside.filter(|b| level > 1 && b.l >= w).map_or(screen.r - w, |b| b.l - w + 3);
    }
    if y + h > screen.b {
        y = match beside {
            Some(b) if level == 1 && b.t >= h => b.t - h,
            None if at.y >= h => at.y - h,
            _ => screen.b - h,
        };
    }
    let class: *const u16 = core::ptr::without_provenance(controls::MENU_ATOM.into());
    state().menus.open.push(Open { menu, hwnd: 0, bar: false, areas, chosen: None });
    // SAFETY: nomes válidos.
    let hwnd = unsafe {
        window::CreateWindowExW(
            ws::EX_TOPMOST | ws::EX_NOACTIVATE,
            class,
            core::ptr::null(),
            ws::POPUP,
            x.max(0),
            y.max(0),
            w,
            h,
            owner,
            0,
            0,
            0,
        )
    };
    if let Some(o) = state().menus.open.last_mut() {
        o.hwnd = hwnd;
    }
    window::ShowWindow(hwnd, 8);
    paint::UpdateWindow(hwnd);
}
/// Fecha os menus a partir de um nível.
fn close(level: usize) {
    loop {
        let (last, owner) = {
            let mut s = state();
            let owner = s.menus.owner;
            if s.menus.open.len() <= level {
                return;
            }
            (s.menus.open.pop(), owner)
        };
        let Some(o) = last else { return };
        if o.bar {
            repaint_bar(o.hwnd);
        } else {
            window::DestroyWindow(o.hwnd);
            send::send(owner, wm::UNINITMENUPOPUP, o.menu, 0);
        }
    }
}
fn item_of(level: usize) -> Option<(usize, usize, Item)> {
    let s = state();
    let o = s.menus.open.get(level)?;
    let i = o.chosen?;
    Some((o.menu, i, s.menus.all.get(&o.menu)?.items.get(i)?.clone()))
}
fn is_off(i: &Item) -> bool {
    i.state & (mf::GRAYED | mf::DISABLED) != 0
}
/// Destaca um item e conta à janela dona.
fn select(level: usize, new: Option<usize>, by_mouse: bool) -> bool {
    let (hwnd, bar, menu, owner) = {
        let mut s = state();
        let owner = s.menus.owner;
        let Some(o) = s.menus.open.get_mut(level) else { return false };
        if o.chosen == new {
            return false;
        }
        o.chosen = new;
        (o.hwnd, o.bar, o.menu, owner)
    };
    if bar {
        repaint_bar(hwnd);
    } else {
        controls::repaint(hwnd);
    }
    if let Some((_, n, i)) = item_of(level) {
        let system = state().windows.get(&owner).is_some_and(|w| w.system_menu == menu);
        let popup = i.sub != 0;
        let flags = i.kind
            | i.state
            | mf::HILITE
            | if popup { mf::POPUP } else { 0 }
            | if by_mouse { mf::MOUSE } else { 0 }
            | if system { mf::SYSTEM } else { 0 };
        let id = if popup { n } else { i.id & 0xffff };
        send::send(owner, wm::MENUSELECT, id | (flags as usize & 0xffff) << 16, menu as isize);
    }
    true
}
/// Abre o menu do item destacado. `first`: já destaca o primeiro item, para o teclado.
fn enter(level: usize, flags: u32, first: bool) -> bool {
    let Some((_, n, item)) = item_of(level).filter(|(_, _, i)| i.sub != 0 && !is_off(i)) else { return false };
    if state().menus.open.get(level + 1).is_some_and(|o| o.menu == item.sub) {
        return true;
    }
    close(level + 1);
    let place = {
        let s = state();
        let Some(o) = s.menus.open.get(level) else { return false };
        let (Some(w), Some(r)) = (s.windows.get(&o.hwnd), o.areas.get(n)) else { return false };
        (r.shift(w.outer.l, w.outer.t), o.bar, w.outer)
    };
    let (r, bar, window) = place;
    let (at, beside) = if bar { (Point { x: r.l, y: r.b }, r) } else { (Point { x: r.r - 3, y: r.t - EDGE }, window) };
    open(item.sub, n, at, flags & tpm::NO_NOTIFY, Some(beside));
    if first {
        step(level + 1, 1);
    }
    true
}
/// Vai ao próximo item, pulando as linhas de separação.
fn step(level: usize, by: i32) {
    let next = {
        let s = state();
        let Some(o) = s.menus.open.get(level) else { return };
        let Some(m) = s.menus.all.get(&o.menu) else { return };
        let n = m.items.len() as i32;
        if n == 0 {
            return;
        }
        let from = o.chosen.map_or(if by > 0 { -1 } else { n }, |c| c as i32);
        (1..=n).map(|k| (from + by * k).rem_euclid(n) as usize).find(|&i| m.items[i].kind & mf::SEPARATOR == 0)
    };
    if next.is_some() {
        select(level, next, false);
    }
}
/// Nível e item sob um ponto da tela.
fn under(p: Point) -> Option<(usize, Option<usize>)> {
    let s = state();
    s.menus.open.iter().enumerate().rev().find_map(|(level, o)| {
        let w = s.windows.get(&o.hwnd)?;
        let (x, y) = (p.x - w.outer.l, p.y - w.outer.t);
        let i = o.areas.iter().position(|r| r.contains(x, y));
        let inside = if o.bar { i.is_some() } else { w.outer.contains(p.x, p.y) };
        let line = i.and_then(|i| s.menus.all.get(&o.menu)?.items.get(i)).is_none_or(|i| i.kind & mf::SEPARATOR != 0);
        inside.then_some((level, i.filter(|_| !line)))
    })
}
/// Item de uma letra: a que vem depois do `&` ou, sem nenhuma, a primeira do texto.
fn by_letter(level: usize, c: char) -> Option<usize> {
    let s = state();
    let m = s.menus.all.get(&s.menus.open.get(level)?.menu)?;
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let same =
        |t: &[u16]| char::decode_utf16(t.iter().copied()).next().is_some_and(|t| t.is_ok_and(|t| lower(t) == lower(c)));
    let marked = m.items.iter().position(|i| mnemonic(&i.text).is_some_and(|t| same(&[t])));
    marked.or_else(|| m.items.iter().position(|i| mnemonic(&i.text).is_none() && same(&i.text)))
}
pub fn mnemonic(text: &[u16]) -> Option<u16> {
    const AMP: u16 = b'&' as u16;
    let mut i = 0;
    while let Some(&c) = text.get(i) {
        if c == AMP {
            match text.get(i + 1) {
                Some(&AMP) => i += 1,
                n => return n.copied(),
            }
        }
        i += 1;
    }
    None
}

/// Como começa: a barra, com um item já aberto ou só destacado, ou um menu em um ponto.
enum Start {
    Bar { item: usize, open: Option<bool> },
    At { menu: usize, at: Point, beside: Option<Rect> },
}

/// Cuida dos menus até uma escolha ou desistência. Devolve o menu, a posição e o item.
fn run(owner: Hwnd, start: Start, flags: u32) -> Option<(usize, usize, Item)> {
    {
        let mut s = state();
        if !s.menus.open.is_empty() {
            return None;
        }
        (s.menus.owner, s.menus.ending) = (owner, false);
    }
    let notify = flags & tpm::NO_NOTIFY == 0;
    let of_bar = matches!(start, Start::Bar { .. });
    if notify {
        send::send(owner, wm::ENTERMENULOOP, (!of_bar).into(), 0);
        let first = match &start {
            Start::Bar { .. } => GetMenu(owner),
            Start::At { menu, .. } => *menu,
        };
        send::send(owner, wm::INITMENU, first, 0);
    }
    misc::SetCursor(misc::ARROW);
    window::SetCapture(owner);
    let active = window::GetActiveWindow();
    match start {
        Start::Bar { item, open: now } => {
            let (menu, areas) = {
                let mut s = state();
                let (menu, width, dx, dy) = s
                    .windows
                    .get(&owner)
                    .map_or((0, 0, 0, 0), |w| (w.id, w.canvas.w(), w.canvas.l - w.outer.l, w.canvas.t - w.outer.t));
                (menu, s.bar_areas(menu, width).iter().map(|r| r.shift(dx, dy)).collect())
            };
            state().menus.open.push(Open { menu, hwnd: owner, bar: true, areas, chosen: None });
            select(0, Some(item), true);
            if let Some(first) = now {
                enter(0, flags, first);
            }
        }
        Start::At { menu, at, beside } => open(menu, 0, at, flags, beside),
    }
    // O botão que abriu o menu ainda pode estar apertado: soltá-lo no lugar não escolhe nada.
    let mut fresh = true;
    let mut due: Option<u32> = None;
    let chosen = 'menu: loop {
        let going = {
            let s = state();
            !s.menus.ending && !s.menus.open.is_empty() && s.windows.contains_key(&owner)
        };
        if !going || window::GetActiveWindow() != active || window::GetCapture() != owner {
            break None;
        }
        let wait = due.map_or(500, |d| {
            let left = d.wrapping_sub(now());
            if left > PATIENCE { 0 } else { left }
        });
        let Some(m) = queue::next_within(wait) else {
            if due.take().is_some() {
                // Parado sobre um item: abre o menu dele e fecha os outros.
                let at = state().mine().at;
                let over = under(at);
                if let Some((level, Some(_))) = over
                    && !enter(level, flags, false)
                {
                    close(level + 1);
                }
            }
            continue;
        };
        let count = state().menus.open.len();
        let last = count.saturating_sub(1);
        match m.message {
            wm::QUIT => break None,
            wm::MOUSEMOVE => {
                let Some((level, item)) = under(m.at) else {
                    // Fora de todos: só o mais de dentro perde o destaque.
                    if last > 0 || !of_bar {
                        select(last, None, true);
                    }
                    continue;
                };
                let bar = level == 0 && of_bar;
                if item.is_none() && bar || !select(level, item, true) {
                    continue;
                }
                fresh = false;
                if bar && count > 1 {
                    enter(level, flags, false);
                } else if !bar {
                    due = Some(now().wrapping_add(PATIENCE));
                }
            }
            wm::LBUTTONDOWN | wm::LBUTTONDBLCLK | wm::RBUTTONDOWN => {
                let Some((level, item)) = under(m.at) else {
                    // O clique vale para o que está embaixo, depois de fechar os menus.
                    state().mine().input.push_front(input::Input { msg: m, ch: None, hit: 1 });
                    break None;
                };
                let was = state().menus.open.get(level).and_then(|o| o.chosen);
                if level == 0 && of_bar && count > 1 && was == item {
                    break None;
                }
                select(level, item, true);
                fresh = enter(level, flags, false);
            }
            wm::LBUTTONUP | wm::RBUTTONUP => {
                if let Some((level, Some(n))) = under(m.at)
                    && !core::mem::take(&mut fresh)
                {
                    select(level, Some(n), true);
                    if let Some(i) = item_of(level).filter(|i| i.2.sub == 0 && !is_off(&i.2)) {
                        break Some(i);
                    }
                    enter(level, flags, false);
                }
                fresh = false;
            }
            wm::KEYDOWN | wm::SYSKEYDOWN => {
                let typed = state().mine().typed.take();
                due = None;
                let bar_only = of_bar && last == 0;
                match m.w as u8 {
                    vk::ESCAPE if last == 0 => break None,
                    vk::ESCAPE => close(last),
                    vk::MENU | 0x79 => break None,
                    vk::UP if !bar_only => step(last, -1),
                    vk::DOWN if !bar_only => step(last, 1),
                    vk::UP | vk::DOWN => _ = enter(0, flags, true),
                    vk::HOME => {
                        select(last, None, false);
                        step(last, 1);
                    }
                    vk::END => {
                        select(last, None, false);
                        step(last, -1);
                    }
                    k @ (vk::LEFT | vk::RIGHT) => {
                        let by = if k == vk::LEFT { -1 } else { 1 };
                        if by > 0 && !bar_only && enter(last, flags, true) {
                        } else if by < 0 && last > usize::from(of_bar) {
                            close(last);
                        } else if of_bar {
                            close(1);
                            step(0, by);
                            if !bar_only {
                                enter(0, flags, true);
                            }
                        }
                    }
                    k => {
                        let found = typed.filter(|_| k != vk::RETURN).map(|t| by_letter(last, t.2));
                        match found {
                            Some(None) => continue,
                            Some(n) => _ = select(last, n, false),
                            None if k == vk::RETURN => {}
                            None => continue,
                        }
                        if let Some(i) = item_of(last).filter(|i| i.2.sub == 0 && !is_off(&i.2)) {
                            break 'menu Some(i);
                        }
                        enter(last, flags, true);
                    }
                }
            }
            wm::KEYUP | wm::SYSKEYUP | wm::CHAR | wm::SYSCHAR => {}
            0xa0..=0xad | 0x202..=0x20e => {}
            _ => queue::handle(&m),
        }
    };
    close(0);
    {
        let mut s = state();
        s.menus.open.clear();
        s.menus.owner = 0;
    }
    if window::GetCapture() == owner {
        window::ReleaseCapture();
    }
    if notify {
        send::send(owner, wm::MENUSELECT, 0xffff << 16, 0);
        send::send(owner, wm::EXITMENULOOP, (!of_bar).into(), 0);
    }
    chosen
}
/// Conta a escolha à janela, pela fila.
fn tell(owner: Hwnd, first: usize, choice: &(usize, usize, Item)) {
    const NOTIFY_BY_POSITION: u32 = 0x0800_0000;
    let (menu, n, item) = choice;
    let (by_position, system) = {
        let s = state();
        let style = s.menus.all.get(&first).map_or(0, |m| m.style);
        (style & NOTIFY_BY_POSITION != 0, s.windows.get(&owner).is_some_and(|w| w.system_menu == first))
    };
    if system {
        queue::PostMessageW(owner, wm::SYSCOMMAND, item.id, 0);
    } else if by_position {
        queue::PostMessageW(owner, wm::MENUCOMMAND, *n, *menu as isize);
    } else {
        queue::PostMessageW(owner, wm::COMMAND, item.id & 0xffff, 0);
    }
}

/// Entra na barra da janela. `letter`: abre logo o menu dela; e o espaço, o do sistema.
pub fn from_keyboard(h: Hwnd, letter: Option<char>) {
    const SPACE: char = ' ';
    if letter == Some(SPACE) {
        let menu = GetSystemMenu(h, 0);
        let Some(at) = state().windows.get(&h).map(|w| Point { x: w.canvas.l, y: w.canvas.t }) else { return };
        if menu != 0
            && let Some(c) = run(h, Start::At { menu, at, beside: None }, 0)
        {
            tell(h, menu, &c);
        }
        return;
    }
    let menu = GetMenu(h);
    if menu == 0 || GetMenuItemCount(menu) <= 0 {
        return;
    }
    let mut item = 0;
    if let Some(c) = letter {
        let mut s = state();
        s.menus.open.push(Open { menu, hwnd: h, bar: true, areas: Vec::new(), chosen: None });
        drop(s);
        let found = by_letter(0, c);
        state().menus.open.clear();
        let Some(i) = found else { return };
        item = i;
    }
    if let Some(c) = run(h, Start::Bar { item, open: letter.map(|_| true) }, 0) {
        tell(h, menu, &c);
    }
}
/// Um clique na barra.
pub fn from_mouse(h: Hwnd, at: Point) {
    let menu = GetMenu(h);
    let item = {
        let mut s = state();
        let Some((l, t, width)) = s.windows.get(&h).map(|w| (w.canvas.l, w.canvas.t, w.canvas.w())) else { return };
        s.bar_areas(menu, width).iter().position(|r| r.contains(at.x - l, at.y - t))
    };
    let Some(item) = item else { return };
    if let Some(c) = run(h, Start::Bar { item, open: Some(false) }, 0) {
        tell(h, menu, &c);
    }
}

fn track(menu: usize, flags: u32, x: i32, y: i32, owner: Hwnd, beside: Option<Rect>) -> i32 {
    if IsMenu(menu) == 0 {
        return fail(INVALID_MENU);
    }
    if window::IsWindow(owner) == 0 {
        return fail(INVALID_WINDOW);
    }
    if !state().menus.open.is_empty() {
        return fail(1446); // ERROR_POPUP_ALREADY_ACTIVE
    }
    let choice = run(owner, Start::At { menu, at: Point { x: sane(x), y: sane(y) }, beside }, flags);
    if flags & tpm::RETURN != 0 {
        return choice.map_or(0, |c| c.2.id as i32);
    }
    if let Some(c) = choice {
        tell(owner, menu, &c);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn TrackPopupMenu(menu: usize, flags: u32, x: i32, y: i32, _: i32, h: Hwnd, _: usize) -> i32 {
    track(menu, flags, x, y, h, None)
}
/// TPMPARAMS: tamanho e a área que o menu não deve cobrir.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TrackPopupMenuEx(
    menu: usize,
    flags: u32,
    x: i32,
    y: i32,
    h: Hwnd,
    p: *const [i32; 5],
) -> i32 {
    // SAFETY: contrato da função.
    let beside = (!p.is_null()).then(|| unsafe { p.read() }).map(|p| Rect::new(p[1], p[2], p[3], p[4]));
    track(menu, flags, x, y, h, beside)
}
#[unsafe(no_mangle)]
pub extern "system" fn EndMenu() -> i32 {
    let mut s = state();
    let any = !s.menus.open.is_empty();
    s.menus.ending = any;
    any.into()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMenuItemRect(h: Hwnd, menu: usize, i: u32, out: *mut Rect) -> i32 {
    let mut s = state();
    let open = s.menus.open.iter().find(|o| o.menu == menu && !o.bar).map(|o| (o.hwnd, o.areas.clone()));
    let found = match open {
        Some((hwnd, areas)) => s.windows.get(&hwnd).map(|w| (areas, w.outer.l, w.outer.t)),
        None => {
            let place = s.windows.get(&h).map(|w| (w.canvas.w(), w.canvas.l, w.canvas.t));
            place.map(|(w, x, y)| (s.bar_areas(menu, w), x, y))
        }
    };
    let Some((areas, x, y)) = found else { return 0 };
    let Some(r) = areas.get(i as usize) else { return 0 };
    // SAFETY: contrato da função.
    unsafe { out.write(r.shift(x, y)) };
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn MenuItemFromPoint(h: Hwnd, menu: usize, p: Point) -> i32 {
    let mut r = Rect::EMPTY;
    // SAFETY: variável local.
    let hit = |i: &i32| unsafe { GetMenuItemRect(h, menu, *i as u32, &mut r) } != 0 && r.contains(p.x, p.y);
    (0..GetMenuItemCount(menu)).find(hit).unwrap_or(-1)
}
/// MENUBARINFO: tamanho, área, menu, janela e o que está em destaque.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMenuBarInfo(h: Hwnd, object: i32, item: i32, out: *mut u8) -> i32 {
    const OF_BAR: i32 = -3;
    let menu = GetMenu(h);
    if menu == 0 || object != OF_BAR {
        return 0;
    }
    let r = if item > 0 {
        let mut r = Rect::EMPTY;
        // SAFETY: variável local.
        unsafe { GetMenuItemRect(h, menu, item as u32 - 1, &mut r) };
        r
    } else {
        state().windows.get(&h).map_or(Rect::EMPTY, |w| Rect { b: w.inner.t, ..w.canvas })
    };
    // SAFETY: contrato da função.
    unsafe {
        out.add(4).cast::<Rect>().write(r);
        out.add(24).cast::<[usize; 2]>().write([menu, 0]);
        out.add(40).cast::<u32>().write(0);
    }
    1
}
