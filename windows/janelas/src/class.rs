//! Classes de janelas.

use crate::types::*;
use crate::*;

#[derive(Clone)]
pub struct Class {
    pub name: Vec<u16>,
    pub atom: u16,
    pub proc: usize,
    /// O procedimento recebe textos na página do sistema, e não em UTF-16.
    pub ansi: bool,
    pub style: u32,
    pub extra: Vec<u8>,
    pub window_extra: i32,
    pub instance: usize,
    pub icon: usize,
    pub small_icon: usize,
    pub cursor: usize,
    pub background: usize,
    pub menu: usize,
}

pub const DOUBLE_CLICKS: u32 = 8;
pub const OWN_DC: u32 = 0x20;

/// WNDCLASS sem os campos que só WNDCLASSEX tem.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Basic {
    style: u32,
    proc: usize,
    class_extra: i32,
    window_extra: i32,
    instance: usize,
    icon: usize,
    cursor: usize,
    background: usize,
    menu: usize,
    name: usize,
}

const ALREADY_EXISTS: u32 = 1410;
const DOES_NOT_EXIST: u32 = 1411;

impl State {
    /// As classes que existem em todo programa entram no primeiro uso.
    pub fn builtin(&mut self) {
        if !self.classes.is_empty() {
            return;
        }
        for (name, proc, style, extra, cursor) in controls::CLASSES {
            let atom = 0xc000 + self.classes.len() as u16;
            self.classes.push(Class {
                name: name.encode_utf16().collect(),
                atom,
                proc: proc as usize,
                ansi: false,
                style,
                extra: Vec::new(),
                window_extra: extra,
                instance: 0,
                icon: 0,
                small_icon: 0,
                cursor,
                background: 0,
                menu: 0,
            });
        }
        self.classes[0].atom = controls::DIALOG_ATOM;
        self.classes[controls::CLASSES.len() - 1].atom = controls::MENU_ATOM;
    }
    pub fn class(&mut self, name: &Name) -> Option<&mut Class> {
        self.builtin();
        // As do programa valem antes das do sistema.
        self.classes.iter_mut().rev().find(|c| match name {
            Name::Number(n) => c.atom == *n,
            Name::Text(t) => same_text(&c.name, t),
        })
    }
}

fn register(c: Basic, small_icon: usize, name: Name, ansi: bool) -> u16 {
    let Name::Text(name) = name else { return fail(INVALID_PARAMETER) as u16 };
    let mut s = state();
    s.builtin();
    let known = s.classes.iter().any(|o| same_text(&o.name, &name) && o.instance != 0 && o.instance == c.instance);
    if known {
        return fail(ALREADY_EXISTS) as u16;
    }
    s.misc.last_atom += 1;
    let atom = 0xc100 + s.misc.last_atom;
    s.classes.push(Class {
        name,
        atom,
        proc: c.proc,
        ansi,
        style: c.style,
        extra: alloc::vec![0; c.class_extra.clamp(0, 4096) as usize],
        window_extra: c.window_extra.clamp(0, 4096),
        instance: c.instance,
        icon: c.icon,
        small_icon,
        cursor: c.cursor,
        background: c.background,
        menu: c.menu,
    });
    atom
}

macro_rules! register {
    ($($name:ident, $extended:ident, $t:ty, $read:path, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(c: *const Basic) -> u16 {
            // SAFETY: contrato da função.
            let c = unsafe { c.read() };
            // SAFETY: idem.
            register(c, 0, unsafe { $read(c.name as *const $t) }, $ansi)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $extended(c: *const u8) -> u16 {
            // SAFETY: idem. WNDCLASSEX tem o tamanho antes do estilo, e o ícone no fim.
            unsafe {
                let mut b = c.cast::<Basic>().read();
                b.style = c.add(4).cast::<u32>().read();
                register(b, c.add(72).cast::<usize>().read(), $read(b.name as *const $t), $ansi)
            }
        }
    )*};
}
register! {
    RegisterClassW, RegisterClassExW, u16, Name::wide, false;
    RegisterClassA, RegisterClassExA, u8, Name::narrow, true;
}

fn unregister(name: Name, instance: usize) -> i32 {
    let mut s = state();
    let matches = |c: &Class| {
        c.instance != 0
            && (instance == 0 || c.instance == instance)
            && match &name {
                Name::Number(n) => c.atom == *n,
                Name::Text(t) => same_text(&c.name, t),
            }
    };
    let Some(i) = s.classes.iter().position(matches) else { return fail(DOES_NOT_EXIST) };
    let atom = s.classes[i].atom;
    if s.windows.values().any(|w| w.class == atom) {
        return fail(1412); // ERROR_CLASS_HAS_WINDOWS
    }
    s.classes.remove(i);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnregisterClassW(name: *const u16, instance: usize) -> i32 {
    // SAFETY: contrato da função.
    unregister(unsafe { Name::wide(name) }, instance)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnregisterClassA(name: *const u8, instance: usize) -> i32 {
    // SAFETY: idem.
    unregister(unsafe { Name::narrow(name) }, instance)
}

fn info(name: Name, out: *mut u8, extended: bool) -> i32 {
    let mut s = state();
    let Some(c) = s.class(&name) else { return fail(DOES_NOT_EXIST) };
    let b = Basic {
        style: c.style,
        proc: c.proc,
        class_extra: c.extra.len() as i32,
        window_extra: c.window_extra,
        instance: c.instance,
        icon: c.icon,
        cursor: c.cursor,
        background: c.background,
        menu: c.menu,
        name: 0,
    };
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let own_name = out.cast::<Basic>().read().name;
        out.cast::<Basic>().write(Basic { name: own_name, ..b });
        if extended {
            out.cast::<[u32; 2]>().write([80, c.style]);
            out.add(72).cast::<usize>().write(c.small_icon);
        }
    }
    c.atom.into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassInfoW(_: usize, name: *const u16, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    info(unsafe { Name::wide(name) }, out, false)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassInfoA(_: usize, name: *const u8, out: *mut u8) -> i32 {
    // SAFETY: idem.
    info(unsafe { Name::narrow(name) }, out, false)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassInfoExW(_: usize, name: *const u16, out: *mut u8) -> i32 {
    // SAFETY: idem.
    info(unsafe { Name::wide(name) }, out, true)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassInfoExA(_: usize, name: *const u8, out: *mut u8) -> i32 {
    // SAFETY: idem.
    info(unsafe { Name::narrow(name) }, out, true)
}
fn class_name(h: Hwnd) -> Vec<u16> {
    let mut s = state();
    let Some(atom) = s.windows.get(&h).map(|w| w.class) else {
        fail(INVALID_WINDOW);
        return Vec::new();
    };
    s.class(&Name::Number(atom)).map(|c| c.name.clone()).unwrap_or_default()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassNameW(h: Hwnd, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { copy(&class_name(h), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClassNameA(h: Hwnd, out: *mut u8, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { copy(&narrow(&class_name(h)), out, cap) }
}

/// Lê um valor da classe e, se `new` vier, o troca.
fn value(h: Hwnd, index: i32, new: Option<usize>) -> usize {
    let mut s = state();
    let Some(atom) = s.windows.get(&h).map(|w| w.class) else { return fail(INVALID_WINDOW) as usize };
    let Some(c) = s.class(&Name::Number(atom)) else { return 0 };
    let swap = |slot: &mut usize| new.map_or(*slot, |n| core::mem::replace(slot, n));
    match index {
        -8 => swap(&mut c.menu),
        -10 => swap(&mut c.background),
        -12 => swap(&mut c.cursor),
        -14 => swap(&mut c.icon),
        -16 => swap(&mut c.instance),
        -18 => c.window_extra as usize,
        -20 => c.extra.len(),
        -24 => swap(&mut c.proc),
        -26 => {
            let old = c.style;
            c.style = new.map_or(old, |n| n as u32);
            old as usize
        }
        -32 => c.atom.into(),
        -34 => swap(&mut c.small_icon),
        0.. => window::extra(&mut c.extra, index as usize, new, 8),
        _ => fail(1413) as usize, // ERROR_INVALID_INDEX
    }
}
macro_rules! class_long {
    ($($get:ident, $set:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $get(h: Hwnd, index: i32) -> $t {
            value(h, index, None) as $t
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $set(h: Hwnd, index: i32, v: $t) -> $t {
            value(h, index, Some(v as usize)) as $t
        }
    )*};
}
class_long! {
    GetClassLongPtrW, SetClassLongPtrW: usize;
    GetClassLongPtrA, SetClassLongPtrA: usize;
    GetClassLongW, SetClassLongW: u32;
    GetClassLongA, SetClassLongA: u32;
}
