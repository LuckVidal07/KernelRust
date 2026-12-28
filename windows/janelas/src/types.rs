//! Estruturas e números públicos da API do Windows.

use alloc::vec::Vec;
use apoio::{cstr, wstr};

pub type Hwnd = usize;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// RECT: a direita e a base ficam de fora.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

/// Mantém uma coordenada longe dos limites do tipo, para as contas não estourarem.
pub fn sane(v: i32) -> i32 {
    v.clamp(-(1 << 24), 1 << 24)
}

impl Rect {
    pub const EMPTY: Self = Self { l: 0, t: 0, r: 0, b: 0 };
    pub fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        Self { l: sane(l), t: sane(t), r: sane(r), b: sane(b) }
    }
    pub fn sized(x: i32, y: i32, w: i32, h: i32) -> Self {
        let (x, y) = (sane(x), sane(y));
        Self::new(x, y, x + sane(w), y + sane(h))
    }
    pub fn tame(self) -> Self {
        Self::new(self.l, self.t, self.r, self.b)
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn shift(&self, x: i32, y: i32) -> Self {
        Self::new(self.l + x, self.t + y, self.r + x, self.b + y)
    }
    pub fn meet(&self, o: &Self) -> Self {
        let m = Self { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) };
        if m.is_empty() { Self::EMPTY } else { m }
    }
    pub fn join(&self, o: &Self) -> Self {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Self { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) }
    }
    pub fn shrink(&self, n: i32) -> Self {
        Self::new(self.l + n, self.t + n, self.r - n, self.b - n)
    }
    /// Cantos em ordem, para desenhos dados ao contrário.
    pub fn ordered(&self) -> Self {
        Self { l: self.l.min(self.r), t: self.t.min(self.b), r: self.l.max(self.r), b: self.t.max(self.b) }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub w: usize,
    pub l: isize,
    pub time: u32,
    pub at: Point,
}

#[repr(C)]
pub struct CreateStruct {
    pub param: usize,
    pub instance: usize,
    pub menu: usize,
    pub parent: Hwnd,
    pub h: i32,
    pub w: i32,
    pub y: i32,
    pub x: i32,
    pub style: u32,
    /// Texto na codificação da janela.
    pub name: usize,
    pub class: usize,
    pub ex: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WindowPos {
    pub hwnd: Hwnd,
    pub after: Hwnd,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub flags: u32,
}

/// Um texto da API, ou um número pequeno no lugar dele.
pub enum Name {
    Number(u16),
    Text(Vec<u16>),
}
impl Name {
    pub unsafe fn wide(p: *const u16) -> Self {
        match u16::try_from(p.addr()) {
            Ok(n) => Self::Number(n),
            // SAFETY: contrato das funções que chamam esta.
            Err(_) => Self::Text(unsafe { wstr(p) }.to_vec()),
        }
    }
    pub unsafe fn narrow(p: *const u8) -> Self {
        match u16::try_from(p.addr()) {
            Ok(n) => Self::Number(n),
            // SAFETY: idem.
            Err(_) => Self::Text(unsafe { widen(p) }),
        }
    }
    /// Para passar a outra função daqui, que recebe um ponteiro.
    pub fn ended(&mut self) -> *const u16 {
        match self {
            Self::Number(n) => core::ptr::without_provenance(usize::from(*n)),
            Self::Text(t) => {
                if t.last() != Some(&0) {
                    t.push(0);
                }
                t.as_ptr()
            }
        }
    }
}

/// Texto do programa na página do sistema, que é UTF-8, sem o zero final.
pub unsafe fn widen(p: *const u8) -> Vec<u16> {
    // SAFETY: contrato das funções que chamam esta.
    wide(unsafe { cstr(p) })
}
pub fn wide(bytes: &[u8]) -> Vec<u16> {
    let chunks = bytes.utf8_chunks();
    let chars = chunks.flat_map(|c| c.valid().chars().chain((!c.invalid().is_empty()).then_some('\u{fffd}')));
    let mut out = Vec::new();
    chars.for_each(|c| out.extend_from_slice(c.encode_utf16(&mut [0; 2])));
    out
}
pub fn narrow(text: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    for c in char::decode_utf16(text.iter().copied()) {
        out.extend_from_slice(c.unwrap_or('?').encode_utf8(&mut [0; 4]).as_bytes());
    }
    out
}
/// Como `narrow`, com o zero final.
pub fn narrow_ended(text: &[u16]) -> Vec<u8> {
    let mut v = narrow(text);
    v.push(0);
    v
}
pub fn ended(text: &[u16]) -> Vec<u16> {
    text.iter().copied().chain([0]).collect()
}
/// Copia o que couber, sempre com o zero final. Devolve quantos copiou.
pub unsafe fn copy<T: Copy + Default>(text: &[T], out: *mut T, cap: i32) -> i32 {
    if cap <= 0 || out.is_null() {
        return 0;
    }
    let n = text.len().min(cap as usize - 1);
    // SAFETY: contrato das funções que chamam esta; `n < cap`.
    unsafe {
        out.copy_from_nonoverlapping(text.as_ptr(), n);
        out.add(n).write(T::default());
    }
    n as i32
}
pub fn same_text(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| upper(x) == upper(y))
}
fn upper(c: u16) -> u16 {
    u8::try_from(c).map_or(c, |c| c.to_ascii_uppercase().into())
}
/// Metades de um LPARAM, com sinal.
pub fn low(v: isize) -> i32 {
    i32::from(v as i16)
}
pub fn high(v: isize) -> i32 {
    i32::from((v >> 16) as i16)
}
pub fn pack(l: i32, h: i32) -> isize {
    ((h as u16 as u32) << 16 | l as u16 as u32) as i32 as isize
}

/// Mensagens.
pub mod wm {
    pub const CREATE: u32 = 0x01;
    pub const DESTROY: u32 = 0x02;
    pub const MOVE: u32 = 0x03;
    pub const SIZE: u32 = 0x05;
    pub const ACTIVATE: u32 = 0x06;
    pub const SETFOCUS: u32 = 0x07;
    pub const KILLFOCUS: u32 = 0x08;
    pub const ENABLE: u32 = 0x0a;
    pub const SETREDRAW: u32 = 0x0b;
    pub const SETTEXT: u32 = 0x0c;
    pub const GETTEXT: u32 = 0x0d;
    pub const GETTEXTLENGTH: u32 = 0x0e;
    pub const PAINT: u32 = 0x0f;
    pub const CLOSE: u32 = 0x10;
    pub const QUIT: u32 = 0x12;
    pub const ERASEBKGND: u32 = 0x14;
    pub const SHOWWINDOW: u32 = 0x18;
    pub const ACTIVATEAPP: u32 = 0x1c;
    pub const SETCURSOR: u32 = 0x20;
    pub const MOUSEACTIVATE: u32 = 0x21;
    pub const GETMINMAXINFO: u32 = 0x24;
    pub const NEXTDLGCTL: u32 = 0x28;
    pub const SETFONT: u32 = 0x30;
    pub const GETFONT: u32 = 0x31;
    pub const WINDOWPOSCHANGING: u32 = 0x46;
    pub const WINDOWPOSCHANGED: u32 = 0x47;
    pub const STYLECHANGING: u32 = 0x7c;
    pub const STYLECHANGED: u32 = 0x7d;
    pub const CONTEXTMENU: u32 = 0x7b;
    pub const GETICON: u32 = 0x7f;
    pub const SETICON: u32 = 0x80;
    pub const NCCREATE: u32 = 0x81;
    pub const NCDESTROY: u32 = 0x82;
    pub const NCCALCSIZE: u32 = 0x83;
    pub const NCHITTEST: u32 = 0x84;
    pub const NCPAINT: u32 = 0x85;
    pub const NOTIFYFORMAT: u32 = 0x55;
    pub const NCACTIVATE: u32 = 0x86;
    pub const DRAWITEM: u32 = 0x2b;
    pub const MEASUREITEM: u32 = 0x2c;
    pub const DELETEITEM: u32 = 0x2d;
    pub const COMPAREITEM: u32 = 0x39;
    pub const VKEYTOITEM: u32 = 0x2e;
    pub const UNDO: u32 = 0x304;
    pub const SYSTIMER: u32 = 0x118;
    pub const GETDLGCODE: u32 = 0x87;
    pub const NCLBUTTONDOWN: u32 = 0xa1;
    pub const NCRBUTTONUP: u32 = 0xa5;
    pub const NCLBUTTONDBLCLK: u32 = 0xa3;
    pub const INPUT: u32 = 0xff;
    pub const KEYDOWN: u32 = 0x100;
    pub const KEYUP: u32 = 0x101;
    pub const CHAR: u32 = 0x102;
    pub const SYSKEYDOWN: u32 = 0x104;
    pub const SYSKEYUP: u32 = 0x105;
    pub const SYSCHAR: u32 = 0x106;
    pub const INITDIALOG: u32 = 0x110;
    pub const COMMAND: u32 = 0x111;
    pub const SYSCOMMAND: u32 = 0x112;
    pub const TIMER: u32 = 0x113;
    pub const HSCROLL: u32 = 0x114;
    pub const VSCROLL: u32 = 0x115;
    pub const INITMENU: u32 = 0x116;
    pub const INITMENUPOPUP: u32 = 0x117;
    pub const MENUSELECT: u32 = 0x11f;
    pub const MENUCOMMAND: u32 = 0x126;
    pub const UNINITMENUPOPUP: u32 = 0x125;
    pub const CTLCOLORMSGBOX: u32 = 0x132;
    pub const CTLCOLOREDIT: u32 = 0x133;
    pub const CTLCOLORLISTBOX: u32 = 0x134;
    pub const CTLCOLORBTN: u32 = 0x135;
    pub const CTLCOLORDLG: u32 = 0x136;
    pub const CTLCOLORSTATIC: u32 = 0x138;
    pub const MOUSEMOVE: u32 = 0x200;
    pub const LBUTTONDOWN: u32 = 0x201;
    pub const LBUTTONUP: u32 = 0x202;
    pub const LBUTTONDBLCLK: u32 = 0x203;
    pub const RBUTTONDOWN: u32 = 0x204;
    pub const RBUTTONUP: u32 = 0x205;
    pub const MOUSEWHEEL: u32 = 0x20a;
    pub const MOUSELAST: u32 = 0x20e;
    pub const ENTERMENULOOP: u32 = 0x211;
    pub const EXITMENULOOP: u32 = 0x212;
    pub const PARENTNOTIFY: u32 = 0x210;
    pub const CAPTURECHANGED: u32 = 0x215;
    pub const MOUSELEAVE: u32 = 0x2a3;
    pub const CUT: u32 = 0x300;
    pub const COPY: u32 = 0x301;
    pub const PASTE: u32 = 0x302;
    pub const CLEAR: u32 = 0x303;
    pub const PRINTCLIENT: u32 = 0x318;
    pub const USER: u32 = 0x400;
}

/// Estilos.
pub mod ws {
    pub const POPUP: u32 = 0x8000_0000;
    pub const CHILD: u32 = 0x4000_0000;
    pub const MINIMIZE: u32 = 0x2000_0000;
    pub const VISIBLE: u32 = 0x1000_0000;
    pub const DISABLED: u32 = 0x0800_0000;
    pub const CLIPSIBLINGS: u32 = 0x0400_0000;
    pub const CLIPCHILDREN: u32 = 0x0200_0000;
    pub const MAXIMIZE: u32 = 0x0100_0000;
    pub const CAPTION: u32 = 0x00c0_0000;
    pub const BORDER: u32 = 0x0080_0000;
    pub const DLGFRAME: u32 = 0x0040_0000;
    pub const SYSMENU: u32 = 0x0008_0000;
    pub const VSCROLL: u32 = 0x0020_0000;
    pub const HSCROLL: u32 = 0x0010_0000;
    pub const THICKFRAME: u32 = 0x0004_0000;
    pub const GROUP: u32 = 0x0002_0000;
    pub const TABSTOP: u32 = 0x0001_0000;
    pub const EX_TOPMOST: u32 = 8;
    pub const EX_TRANSPARENT: u32 = 0x20;
    pub const EX_CLIENTEDGE: u32 = 0x200;
    pub const EX_CONTROLPARENT: u32 = 0x1_0000;
    pub const EX_STATICEDGE: u32 = 0x2_0000;
    pub const EX_NOACTIVATE: u32 = 0x0800_0000;
}

/// SetWindowPos.
pub mod swp {
    pub const NOSIZE: u32 = 1;
    pub const NOMOVE: u32 = 2;
    pub const NOZORDER: u32 = 4;
    pub const NOREDRAW: u32 = 8;
    pub const NOACTIVATE: u32 = 0x10;
    pub const FRAMECHANGED: u32 = 0x20;
    pub const SHOWWINDOW: u32 = 0x40;
    pub const HIDEWINDOW: u32 = 0x80;
    /// O cliente não mudou de lugar ou de tamanho: só nas mensagens.
    pub const NOCLIENTSIZE: u32 = 0x800;
    pub const NOCLIENTMOVE: u32 = 0x1000;
}

pub mod vk {
    pub const TAB: u8 = 0x09;
    pub const RETURN: u8 = 0x0d;
    pub const SHIFT: u8 = 0x10;
    pub const CONTROL: u8 = 0x11;
    pub const MENU: u8 = 0x12;
    pub const CAPITAL: u8 = 0x14;
    pub const ESCAPE: u8 = 0x1b;
    pub const SPACE: u8 = 0x20;
    pub const PRIOR: u8 = 0x21;
    pub const NEXT: u8 = 0x22;
    pub const END: u8 = 0x23;
    pub const HOME: u8 = 0x24;
    pub const LEFT: u8 = 0x25;
    pub const UP: u8 = 0x26;
    pub const RIGHT: u8 = 0x27;
    pub const DOWN: u8 = 0x28;
    pub const DELETE: u8 = 0x2e;
    pub const NUMLOCK: u8 = 0x90;
}
