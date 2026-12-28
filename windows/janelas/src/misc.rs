//! O resto da `user32`: ponteiros, teclado, área de transferência, retângulos, textos.

use crate::types::*;
use crate::*;
use ntabi::window as k;

/// Handle da área de trabalho, que não é uma janela de verdade.
pub const DESKTOP: Hwnd = 0x1_0002;

pub struct Misc {
    pub last_atom: u16,
    /// Uso (2 = mouse, 6 = teclado), opções e janela de destino.
    pub raw_devices: Vec<(u16, u32, Hwnd)>,
    /// Mensagens registradas por nome.
    messages: Vec<Vec<u16>>,
    clipboard: Vec<(u32, usize)>,
    clipboard_open: bool,
    clipboard_count: u32,
    cursor: usize,
    /// Quantas vezes o ponteiro foi mostrado, menos quantas foi escondido.
    shown: i32,
    /// Ponteiros criados pelo programa que não têm nada para mostrar.
    blank_cursors: Vec<usize>,
    caret: (Hwnd, i32, i32),
    menus: BTreeMap<usize, Vec<(usize, u32)>>,
    tables: BTreeMap<usize, Vec<Accelerator>>,
}
impl Misc {
    pub const fn new() -> Self {
        Self {
            last_atom: 0,
            raw_devices: Vec::new(),
            messages: Vec::new(),
            clipboard: Vec::new(),
            clipboard_open: false,
            clipboard_count: 0,
            cursor: ARROW,
            shown: 0,
            blank_cursors: Vec::new(),
            caret: (0, 0, 0),
            menus: BTreeMap::new(),
            tables: BTreeMap::new(),
        }
    }
}

/// Dorme por alguns milissegundos.
pub fn pause(ms: u32) {
    // SAFETY: chamada simples.
    unsafe { Sleep(ms) };
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn Sleep(ms: u32);
    fn GlobalSize(h: usize) -> usize;
}

// ---- ponteiros e ícones ----

/// Handles dos ponteiros do sistema: esta base mais o número do IDC_*.
const SYSTEM_CURSORS: usize = 0x9000 - 32512;
pub const ARROW: usize = SYSTEM_CURSORS + 32512;
pub const TEXT: usize = SYSTEM_CURSORS + 32513;

/// Aplica o ponteiro atual às janelas desta thread.
fn apply() {
    let mut s = state();
    let shape = match s.misc.cursor {
        _ if s.misc.shown < 0 => 8,
        0 => 8,
        c if s.misc.blank_cursors.contains(&c) => 8,
        c => match c.wrapping_sub(SYSTEM_CURSORS) {
            32513 => 1,
            32649 => 2,
            32515 => 3,
            32644 => 4,
            32645 => 5,
            32642 => 6,
            32643 => 7,
            _ => 0,
        },
    };
    let me = thread();
    for w in s.windows.values_mut().filter(|w| w.kernel != 0 && w.thread == me && w.pointer != shape) {
        w.pointer = shape;
        kernel::change(w.kernel, k::SET_POINTER, [shape, 0, 0, 0]);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetCursor(c: usize) -> usize {
    let old = core::mem::replace(&mut state().misc.cursor, c);
    apply();
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCursor() -> usize {
    state().misc.cursor
}
#[unsafe(no_mangle)]
pub extern "system" fn ShowCursor(show: i32) -> i32 {
    let n = {
        let mut s = state();
        s.misc.shown = s.misc.shown.saturating_add(if show != 0 { 1 } else { -1 });
        s.misc.shown
    };
    apply();
    n
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorW(module: usize, name: usize) -> usize {
    match name {
        32512..=32651 if module == 0 => SYSTEM_CURSORS + name,
        // Um desenho do programa: vale a seta.
        _ => state().handle(),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorA(module: usize, name: usize) -> usize {
    LoadCursorW(module, name)
}
unsafe fn blank(cursor: usize, w: i32, h: i32, and: *const u8, xor: *const u8) {
    let n = bitmap::stride(w.clamp(1, 256), 1) / 2 * h.clamp(1, 256) as usize;
    if and.is_null() || xor.is_null() {
        return;
    }
    // SAFETY: contrato de `CreateCursor`: as linhas têm um bit por ponto e terminam em 16 bits.
    let empty = unsafe { (0..n).all(|i| and.add(i).read() == 0xff && xor.add(i).read() == 0) };
    if empty {
        state().misc.blank_cursors.push(cursor);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateCursor(
    _: usize,
    _x: i32,
    _y: i32,
    w: i32,
    h: i32,
    and: *const u8,
    xor: *const u8,
) -> usize {
    let c = state().handle();
    // SAFETY: contrato da função.
    unsafe { blank(c, w, h, and, xor) };
    c
}
/// ICONINFO: ícone ou ponteiro, dois inteiros, máscara e cores.
#[unsafe(no_mangle)]
pub extern "system" fn CreateIconIndirect(_info: usize) -> usize {
    state().handle()
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadImageW(module: usize, name: *const u16, kind: u32, _w: i32, _h: i32, flags: u32) -> usize {
    const FROM_FILE: u32 = 0x10;
    match kind {
        0 if flags & FROM_FILE == 0 => draw::load_bitmap(module, name),
        0 => fail(NOT_SUPPORTED) as usize,
        2 => LoadCursorW(module, name.addr()),
        _ => state().handle(),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadImageA(module: usize, name: *const u8, kind: u32, w: i32, h: i32, f: u32) -> usize {
    // SAFETY: contrato da função.
    let mut name = unsafe { Name::narrow(name) };
    LoadImageW(module, name.ended(), kind, w, h, f)
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadBitmapW(module: usize, name: *const u16) -> usize {
    draw::load_bitmap(module, name)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadBitmapA(module: usize, name: *const u8) -> usize {
    // SAFETY: idem.
    let mut name = unsafe { Name::narrow(name) };
    draw::load_bitmap(module, name.ended())
}
constant! {
    // Os ícones existem como handles, mas ainda não são desenhados em lugar algum.
    LoadIconW(usize, usize) -> usize = state().handle();
    LoadIconA(usize, usize) -> usize = state().handle();
    CreateIcon(usize, i32, i32, u8, u8, usize, usize) -> usize = state().handle();
    CreateIconFromResource(usize, u32, i32, u32) -> usize = state().handle();
    CreateIconFromResourceEx(usize, u32, i32, u32, i32, i32, u32) -> usize = state().handle();
    LookupIconIdFromDirectory(usize, i32) -> i32 = 0;
    LookupIconIdFromDirectoryEx(usize, i32, i32, i32, u32) -> i32 = 0;
    CopyIcon(usize) -> usize = state().handle();
    DestroyIcon(usize) -> i32 = 1;
    DestroyCursor(usize) -> i32 = 1;
    DrawIcon(usize, i32, i32, usize) -> i32 = 1;
    DrawIconEx(usize, i32, i32, usize, i32, i32, u32, usize, u32) -> i32 = 1;
    GetIconInfo(usize, usize) -> i32 = fail(NOT_SUPPORTED);
    LoadCursorFromFileW(usize) -> usize = 0;
    SetSystemCursor(usize, u32) -> i32 = 0;
}
#[unsafe(no_mangle)]
pub extern "system" fn CopyImage(h: usize, kind: u32, _: i32, _: i32, _: u32) -> usize {
    if kind != 0 {
        return h;
    }
    let mut s = state();
    let Some(v) = s.bitmap(h).map(|b| b.view.clone()) else { return 0 };
    let Some(b) = bitmap::Bitmap::color(v.w, v.h) else { return 0 };
    let points = gdi::pixels(&v);
    for (y, row) in points.chunks_exact(v.w as usize).enumerate() {
        b.view.write(0, y as i32, row);
    }
    s.add(gdi::Object::Bitmap(b))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCursorPos(out: *mut Point) -> i32 {
    let Some(d) = kernel::desk() else { return 0 };
    // SAFETY: contrato da função.
    unsafe { out.write(Point { x: d[2], y: d[3] }) };
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn SetCursorPos(x: i32, y: i32) -> i32 {
    // O kernel só deixa mover o ponteiro quem tem o teclado.
    let active = window::GetForegroundWindow();
    let id = state().windows.get(&active).map_or(0, |w| w.kernel);
    (id != 0 && kernel::change(id, k::SET_PLACE, [x, y, 0, 0])).into()
}
/// CURSORINFO.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCursorInfo(out: *mut u8) -> i32 {
    let (cursor, shown) = {
        let s = state();
        (s.misc.cursor, s.misc.shown >= 0)
    };
    // SAFETY: contrato da função.
    unsafe {
        out.add(4).cast::<u32>().write(shown.into());
        out.add(8).cast::<usize>().write(cursor);
        GetCursorPos(out.add(16).cast())
    }
}
/// O ponteiro não é preso a uma área; o deslocamento do mouse chega mesmo na beira da tela.
#[unsafe(no_mangle)]
pub extern "system" fn ClipCursor(_: usize) -> i32 {
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClipCursor(out: *mut Rect) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(screen::size()) };
    1
}
/// TRACKMOUSEEVENT: tamanho, opções, janela e tempo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TrackMouseEvent(e: *mut [u32; 6]) -> i32 {
    const LEAVE: u32 = 2;
    const QUERY: u32 = 0x4000_0000;
    const CANCEL: u32 = 0x8000_0000;
    let mut s = state();
    // SAFETY: contrato da função.
    unsafe {
        let v = e.read();
        let h = v[2] as usize | (v[3] as usize) << 32;
        let q = s.mine();
        if v[1] & QUERY != 0 {
            (*e)[1] = if q.track != 0 { LEAVE } else { 0 };
            (*e)[2] = q.track as u32;
        } else if v[1] & LEAVE != 0 {
            q.track = if v[1] & CANCEL != 0 { 0 } else { h };
        }
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn DragDetect(_: Hwnd, _: Point) -> i32 {
    0
}
constant! {
    GetDoubleClickTime() -> u32 = 500;
    SetDoubleClickTime(u32) -> i32 = 1;
    SwapMouseButton(i32) -> i32 = 0;
    GetMouseMovePointsEx(u32, usize, usize, i32, u32) -> i32 = -1;
}

// ---- dados sem tratamento ----

/// RAWINPUTDEVICE: página, uso, opções e janela.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RegisterRawInputDevices(list: *const (u16, u16, u32, Hwnd), n: u32, size: u32) -> i32 {
    const REMOVE: u32 = 1;
    if size != 16 {
        return fail(INVALID_PARAMETER);
    }
    let mut s = state();
    for i in 0..n as usize {
        // SAFETY: contrato da função; os campos são lidos no lugar em que a API os põe.
        let (page, usage, flags, target) = unsafe {
            let p = list.cast::<u8>().add(i * 16);
            let [page, usage] = p.cast::<[u16; 2]>().read();
            (page, usage, p.add(4).cast::<u32>().read(), p.add(8).cast::<usize>().read())
        };
        if page != 1 || !matches!(usage, 2 | 6) {
            continue;
        }
        s.misc.raw_devices.retain(|d| d.0 != usage);
        if flags & REMOVE == 0 {
            s.misc.raw_devices.push((usage, flags, target));
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRawInputData(h: usize, what: u32, out: *mut u8, size: *mut u32, _: u32) -> u32 {
    const HEADER: u32 = 0x1000_0005;
    let mut s = state();
    let Some(data) = s.mine().raw_input.iter().find(|r| r.0 == h).map(|r| r.1) else {
        return fail(INVALID_HANDLE).wrapping_sub(1) as u32;
    };
    let need = if what == HEADER { 24 } else { data[1] };
    // SAFETY: contrato da função.
    unsafe {
        if out.is_null() {
            size.write(need);
            return 0;
        }
        if size.read() < need {
            fail(122); // ERROR_INSUFFICIENT_BUFFER
            return u32::MAX;
        }
        out.copy_from_nonoverlapping(data.as_ptr().cast(), need as usize);
    }
    need
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRawInputDeviceList(out: *mut [usize; 2], n: *mut u32, _: u32) -> u32 {
    // SAFETY: contrato da função. Mouse e teclado, com os handles que WM_INPUT traz.
    unsafe {
        if out.is_null() {
            n.write(2);
            return 0;
        }
        if n.read() < 2 {
            n.write(2);
            return u32::MAX;
        }
        out.write([2, 0]);
        out.add(1).write([6, 1]);
    }
    2
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRawInputDeviceInfoW(h: usize, what: u32, out: *mut u8, size: *mut u32) -> u32 {
    const NAME: u32 = 0x2000_0007;
    const INFO: u32 = 0x2000_000b;
    // SAFETY: contrato da função.
    unsafe {
        match what {
            NAME => {
                let name: Vec<u16> = if h == 2 { "\\\\?\\Mouse" } else { "\\\\?\\Teclado" }.encode_utf16().collect();
                let need = name.len() as u32 + 1;
                let room = core::mem::replace(&mut *size, need);
                if out.is_null() {
                    return 0;
                }
                if room < need {
                    return u32::MAX;
                }
                copy(&name, out.cast(), room as i32);
                need
            }
            INFO => {
                size.write(32);
                if !out.is_null() {
                    // Tamanho, tipo e, no mouse, id, botões e frequência; no teclado, as teclas.
                    let v: [u32; 8] = if h == 2 { [32, 0, 2, 3, 100, 0, 0, 0] } else { [32, 1, 4, 0, 1, 12, 3, 104] };
                    out.cast::<[u32; 8]>().write(v);
                }
                32
            }
            _ => u32::MAX,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetRawInputDeviceInfoA(h: usize, what: u32, out: *mut u8, size: *mut u32) -> u32 {
    const NAME: u32 = 0x2000_0007;
    // SAFETY: contrato da função; os nomes são curtos e só têm ASCII.
    unsafe {
        if what != NAME || out.is_null() {
            return GetRawInputDeviceInfoW(h, what, out, size);
        }
        let mut wide = [0u16; 32];
        let mut room = wide.len() as u32;
        let n = GetRawInputDeviceInfoW(h, what, wide.as_mut_ptr().cast(), &mut room);
        if core::mem::replace(&mut *size, n) < n {
            return u32::MAX;
        }
        (0..n as usize).for_each(|i| out.add(i).write(wide[i] as u8));
        n
    }
}
constant! {
    GetRawInputBuffer(usize, usize, u32) -> u32 = 0;
    GetRegisteredRawInputDevices(usize, usize, u32) -> u32 = 0;
    DefRawInputProc(usize, i32, u32) -> isize = 0;
    RegisterDeviceNotificationW(usize, usize, u32) -> usize = 1;
    RegisterDeviceNotificationA(usize, usize, u32) -> usize = 1;
    UnregisterDeviceNotification(usize) -> i32 = 1;
    RegisterPowerSettingNotification(usize, usize, u32) -> usize = 1;
    UnregisterPowerSettingNotification(usize) -> i32 = 1;
    GetPointerType(u32, usize) -> i32 = 0;
    GetTouchInputInfo(usize, u32, usize, i32) -> i32 = 0;
    CloseTouchInputHandle(usize) -> i32 = 1;
}

// ---- teclado ----

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyState(key: i32) -> i16 {
    let v = state().mine().keys[key as usize & 0xff];
    (i16::from(v >> 7) << 15) | i16::from(v & 1)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetAsyncKeyState(key: i32) -> i16 {
    queue::pump();
    let i = key as usize & 0xff;
    let mut s = state();
    let q = s.mine();
    let since = core::mem::take(&mut q.since[i]);
    (i16::from(q.live[i] >> 7) << 15) | i16::from(since)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetKeyboardState(out: *mut [u8; 256]) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(state().mine().keys) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetKeyboardState(keys: *const [u8; 256]) -> i32 {
    // SAFETY: idem.
    state().mine().keys = unsafe { keys.read() };
    1
}

/// Caractere de uma tecla no teclado americano, sem combinações.
fn plain(vk: u8) -> Option<char> {
    Some(match vk {
        b'0'..=b'9' | b' ' => vk.into(),
        b'A'..=b'Z' => vk.to_ascii_lowercase().into(),
        0x60..=0x69 => (b'0' + vk - 0x60).into(),
        0x08 | 0x09 | 0x0d | 0x1b => vk.into(),
        0xba => ';',
        0xbb => '=',
        0xbc => ',',
        0xbd => '-',
        0xbe | 0x6e => '.',
        0xbf | 0x6f => '/',
        0xc0 => '`',
        0xdb => '[',
        0xdc => '\\',
        0xdd => ']',
        0xde => '\'',
        0x6a => '*',
        0x6b => '+',
        0x6d => '-',
        _ => return None,
    })
}
fn shifted(c: char) -> char {
    const PAIRS: [(&str, &str); 1] = [("1234567890-=[]\\;',./`", "!@#$%^&*()_+{}|:\"<>?~")];
    let (from, to) = PAIRS[0];
    from.find(c).and_then(|i| to.as_bytes().get(i)).map_or(c.to_ascii_uppercase(), |&b| b.into())
}
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyW(code: u32, kind: u32) -> u32 {
    let to_code = |vk: u8| {
        let plain = match vk {
            0xa0 => vk::SHIFT,
            0xa1 => return 0x36,
            0xa2 => vk::CONTROL,
            0xa3 => return 0xe01d,
            0xa4 => vk::MENU,
            0xa5 => return 0xe038,
            _ => vk,
        };
        let find = |base: u32| (1..0x7f).map(|c| c + base).find(|&c| input::virtual_key(c as u16, base == 0) == plain);
        find(0).or_else(|| find(0xe000)).unwrap_or(0)
    };
    match kind {
        0 => to_code(code as u8) & 0xff,
        4 => to_code(code as u8),
        1 => input::virtual_key(code as u16 & 0xff, false).into(),
        2 => plain(code as u8).map_or(0, |c| c.to_ascii_uppercase().into()),
        3 => match (input::virtual_key(code as u16, false), code) {
            (vk::SHIFT, 0x36) => 0xa1,
            (vk::SHIFT, _) => 0xa0,
            (vk::CONTROL, c) => 0xa2 + u32::from(c >= 0xe000),
            (vk::MENU, c) => 0xa4 + u32::from(c >= 0xe000),
            (v, _) => v.into(),
        },
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyA(code: u32, kind: u32) -> u32 {
    MapVirtualKeyW(code, kind)
}
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyExW(code: u32, kind: u32, _: usize) -> u32 {
    MapVirtualKeyW(code, kind)
}
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyExA(code: u32, kind: u32, _: usize) -> u32 {
    MapVirtualKeyW(code, kind)
}
#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanW(c: u16) -> i16 {
    let Some(c) = char::from_u32(c.into()) else { return -1 };
    for vk in 8..=0xde {
        match plain(vk) {
            Some(p) if p == c => return vk.into(),
            Some(p) if shifted(p) == c => return i16::from(vk) | 0x100,
            _ => {}
        }
    }
    -1
}
#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanA(c: u8) -> i16 {
    VkKeyScanW(c.into())
}
#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanExW(c: u16, _: usize) -> i16 {
    VkKeyScanW(c)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ToUnicode(
    vk: u32,
    _: u32,
    keys: *const [u8; 256],
    out: *mut u16,
    cap: i32,
    _: u32,
) -> i32 {
    // SAFETY: contrato da função.
    let keys = if keys.is_null() { [0; 256] } else { unsafe { keys.read() } };
    let down = |k: u8| keys[usize::from(k)] & 0x80 != 0;
    let Some(mut c) = plain(vk as u8).filter(|_| cap > 0) else { return 0 };
    if down(vk::CONTROL) {
        if !c.is_ascii_lowercase() {
            return 0;
        }
        c = char::from(c as u8 & 0x1f);
    } else {
        let caps = keys[usize::from(vk::CAPITAL)] & 1 != 0 && c.is_ascii_lowercase();
        if down(vk::SHIFT) != caps {
            c = shifted(c);
        }
    }
    // SAFETY: há lugar para ao menos um.
    unsafe { out.write(c as u16) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ToUnicodeEx(
    vk: u32,
    code: u32,
    keys: *const [u8; 256],
    out: *mut u16,
    cap: i32,
    flags: u32,
    _: usize,
) -> i32 {
    // SAFETY: idem.
    unsafe { ToUnicode(vk, code, keys, out, cap, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ToAscii(vk: u32, code: u32, keys: *const [u8; 256], out: *mut u16, flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { ToUnicode(vk, code, keys, out, 1, flags) }
}

/// Nome de uma tecla, a partir do LPARAM de uma mensagem.
fn key_name(l: i32) -> Vec<u16> {
    let extended = l >> 24 & 1 != 0;
    let code = (l >> 16 & 0xff) as u16 | if extended { 0xe000 } else { 0 };
    let vk = input::virtual_key(code, true);
    let name = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0x10 => "Shift",
        0x11 => "Ctrl",
        0x12 => "Alt",
        0x14 => "Caps Lock",
        0x1b => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2d => "Insert",
        0x2e => "Delete",
        0x5b | 0x5c => "Windows",
        0x70..=0x87 => return alloc::format!("F{}", vk - 0x6f).encode_utf16().collect(),
        0x60..=0x69 => return alloc::format!("Num {}", vk - 0x60).encode_utf16().collect(),
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        _ => return plain(vk).map(|c| c.to_ascii_uppercase() as u16).into_iter().collect(),
    };
    name.encode_utf16().collect()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetKeyNameTextW(l: i32, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { copy(&key_name(l), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetKeyNameTextA(l: i32, out: *mut u8, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { copy(&narrow(&key_name(l)), out, cap) }
}
const LAYOUT: usize = 0x0409_0409;
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetKeyboardLayoutNameW(out: *mut u16) -> i32 {
    let name: Vec<u16> = "00000409".encode_utf16().collect();
    // SAFETY: contrato da função: nove caracteres.
    unsafe { copy(&name, out, 9) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetKeyboardLayoutList(n: i32, out: *mut usize) -> i32 {
    if n > 0 {
        // SAFETY: idem.
        unsafe { out.write(LAYOUT) };
    }
    1
}
constant! {
    GetKeyboardLayout(u32) -> usize = LAYOUT;
    ActivateKeyboardLayout(usize, u32) -> usize = LAYOUT;
    LoadKeyboardLayoutW(usize, u32) -> usize = LAYOUT;
    GetKeyboardType(i32) -> i32 = 4;
    BlockInput(i32) -> i32 = 0;
    // Um programa não digita nem clica no lugar de quem usa o computador.
    SendInput(u32, usize, i32) -> u32 = fail(5) as u32;
    keybd_event(u8, u8, u32, usize) -> () = ();
    mouse_event(u32, u32, u32, u32, usize) -> () = ();
    RegisterHotKey(Hwnd, i32, u32, u32) -> i32 = fail(NOT_SUPPORTED);
    UnregisterHotKey(Hwnd, i32) -> i32 = 1;
    // Nem observa o que os outros recebem.
    SetWindowsHookExW(i32, usize, usize, u32) -> usize = fail(NOT_SUPPORTED) as usize;
    SetWindowsHookExA(i32, usize, usize, u32) -> usize = fail(NOT_SUPPORTED) as usize;
    UnhookWindowsHookEx(usize) -> i32 = 0;
    CallNextHookEx(usize, i32, usize, isize) -> isize = 0;
    SetWinEventHook(u32, u32, usize, usize, u32, u32, u32) -> usize = 0;
    UnhookWinEvent(usize) -> i32 = 0;
    NotifyWinEvent(u32, Hwnd, i32, i32) -> () = ();
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLastInputInfo(out: *mut [u32; 2]) -> i32 {
    // SAFETY: contrato da função.
    unsafe { (*out)[1] = state().mine().time };
    1
}

// ---- atalhos ----

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Accelerator {
    flags: u8,
    key: u16,
    command: u16,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateAcceleratorTableW(list: *const Accelerator, n: i32) -> usize {
    // SAFETY: contrato da função.
    let list = unsafe { core::slice::from_raw_parts(list, n.max(0) as usize) }.to_vec();
    let mut s = state();
    let h = s.handle();
    s.misc.tables.insert(h, list);
    h
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadAcceleratorsW(module: usize, name: *const u16) -> usize {
    const KIND: *const u16 = core::ptr::without_provenance(9);
    // SAFETY: a `kernel32` confere os recursos.
    let list = unsafe {
        let entry = FindResourceW(module, name, KIND);
        if entry == 0 {
            return 0;
        }
        let n = SizeofResource(module, entry) as usize / 8;
        let data = LoadResource(module, entry) as *const [u16; 4];
        let items = (0..n).map(|i| data.add(i).read_unaligned());
        items.map(|[flags, key, command, _]| Accelerator { flags: flags as u8, key, command }).collect::<Vec<_>>()
    };
    let mut s = state();
    let h = s.handle();
    s.misc.tables.insert(h, list);
    h
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadAcceleratorsA(module: usize, name: *const u8) -> usize {
    // SAFETY: contrato da função.
    let mut name = unsafe { Name::narrow(name) };
    LoadAcceleratorsW(module, name.ended())
}
#[unsafe(no_mangle)]
pub extern "system" fn DestroyAcceleratorTable(h: usize) -> i32 {
    state().misc.tables.remove(&h).is_some().into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TranslateAcceleratorW(h: Hwnd, table: usize, m: *const Msg) -> i32 {
    const VIRTUAL: u8 = 1;
    // SAFETY: contrato da função.
    let m = unsafe { m.read() };
    let by_key = matches!(m.message, wm::KEYDOWN | wm::SYSKEYDOWN);
    if !by_key && !matches!(m.message, wm::CHAR | wm::SYSCHAR) {
        return 0;
    }
    let held = |k: u8| GetKeyState(k.into()) < 0;
    // FSHIFT, FCONTROL e FALT.
    let now = u8::from(held(vk::SHIFT)) << 2 | u8::from(held(vk::CONTROL)) << 3 | u8::from(held(vk::MENU)) << 4;
    let command = {
        let s = state();
        let Some(list) = s.misc.tables.get(&table) else { return 0 };
        let hit = |a: &&Accelerator| {
            let virtual_key = a.flags & VIRTUAL != 0;
            virtual_key == by_key
                && usize::from(a.key) == m.w
                && if virtual_key { a.flags & 0x1c == now } else { a.flags & 0x10 == now & 0x10 }
        };
        list.iter().find(hit).map(|a| a.command)
    };
    let Some(command) = command else { return 0 };
    send::send(h, wm::COMMAND, usize::from(command) | 1 << 16, 0);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TranslateAcceleratorA(h: Hwnd, table: usize, m: *const Msg) -> i32 {
    // SAFETY: idem.
    unsafe { TranslateAcceleratorW(h, table, m) }
}
constant! {
    TranslateMDISysAccel(Hwnd, usize) -> i32 = 0;
}

// ---- menus ----

// Os menus guardam os itens e o estado deles, mas ainda não aparecem na tela.
fn new_menu() -> usize {
    let mut s = state();
    let h = s.handle();
    s.misc.menus.insert(h, Vec::new());
    h
}
constant! {
    CreateMenu() -> usize = new_menu();
    CreatePopupMenu() -> usize = new_menu();
    LoadMenuW(usize, usize) -> usize = new_menu();
    LoadMenuA(usize, usize) -> usize = new_menu();
    DrawMenuBar(Hwnd) -> i32 = 1;
    TrackPopupMenu(usize, u32, i32, i32, i32, Hwnd, usize) -> i32 = 0;
    TrackPopupMenuEx(usize, u32, i32, i32, Hwnd, usize) -> i32 = 0;
    EndMenu() -> i32 = 1;
    HiliteMenuItem(Hwnd, usize, u32, u32) -> i32 = 0;
    SetMenuDefaultItem(usize, u32, u32) -> i32 = 1;
    SetMenuInfo(usize, usize) -> i32 = 1;
    GetMenuInfo(usize, usize) -> i32 = 0;
    GetMenuItemInfoW(usize, u32, i32, usize) -> i32 = 0;
    SetMenuItemInfoW(usize, u32, i32, usize) -> i32 = 1;
    GetMenuBarInfo(Hwnd, i32, i32, usize) -> i32 = 0;
    GetMenuItemRect(Hwnd, usize, u32, usize) -> i32 = 0;
    GetMenuStringW(usize, u32, usize, i32, u32) -> i32 = 0;
}
#[unsafe(no_mangle)]
pub extern "system" fn DestroyMenu(h: usize) -> i32 {
    state().misc.menus.remove(&h).is_some().into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsMenu(h: usize) -> i32 {
    state().misc.menus.contains_key(&h).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuW(h: usize, flags: u32, id: usize, _: usize) -> i32 {
    match state().misc.menus.get_mut(&h) {
        Some(m) => {
            m.push((id, flags));
            1
        }
        None => fail(1401), // ERROR_INVALID_MENU_HANDLE
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuA(h: usize, flags: u32, id: usize, text: usize) -> i32 {
    AppendMenuW(h, flags, id, text)
}
#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuW(h: usize, _: u32, flags: u32, id: usize, text: usize) -> i32 {
    AppendMenuW(h, flags, id, text)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InsertMenuItemW(h: usize, _: u32, _: i32, item: *const [u32; 5]) -> i32 {
    // SAFETY: MENUITEMINFO: tamanho, campos presentes, tipo, estado e número.
    let v = unsafe { item.read() };
    AppendMenuW(h, v[3], v[4] as usize, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemCount(h: usize) -> i32 {
    state().misc.menus.get(&h).map_or(-1, |m| m.len() as i32)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemID(h: usize, i: i32) -> u32 {
    state().misc.menus.get(&h).and_then(|m| m.get(i as usize)).map_or(u32::MAX, |m| m.0 as u32)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSubMenu(h: usize, i: i32) -> usize {
    let s = state();
    let item = s.misc.menus.get(&h).and_then(|m| m.get(i as usize)).copied();
    item.filter(|i| s.misc.menus.contains_key(&i.0)).map_or(0, |i| i.0)
}
/// Estado antigo de um item; muda os bits de `mask` para os de `new`.
fn mark(h: usize, id: u32, new: u32, mask: u32, by_position: bool) -> u32 {
    let mut s = state();
    let Some(m) = s.misc.menus.get_mut(&h) else { return u32::MAX };
    let item = if by_position { m.get_mut(id as usize) } else { m.iter_mut().find(|i| i.0 == id as usize) };
    let Some(i) = item else { return u32::MAX };
    let old = i.1;
    i.1 = old & !mask | new & mask;
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuItem(h: usize, id: u32, flags: u32) -> u32 {
    match mark(h, id, flags, 8, flags & 0x400 != 0) {
        u32::MAX => u32::MAX,
        old => old & 8,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn EnableMenuItem(h: usize, id: u32, flags: u32) -> i32 {
    match mark(h, id, flags, 3, flags & 0x400 != 0) {
        u32::MAX => -1,
        old => (old & 3) as i32,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuState(h: usize, id: u32, flags: u32) -> u32 {
    mark(h, id, 0, 0, flags & 0x400 != 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteMenu(h: usize, id: u32, flags: u32) -> i32 {
    let mut s = state();
    let Some(m) = s.misc.menus.get_mut(&h) else { return 0 };
    let at = if flags & 0x400 != 0 { Some(id as usize) } else { m.iter().position(|i| i.0 == id as usize) };
    let Some(i) = at.filter(|&i| i < m.len()) else { return 0 };
    m.remove(i);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn RemoveMenu(h: usize, id: u32, flags: u32) -> i32 {
    DeleteMenu(h, id, flags)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetMenu(h: Hwnd, menu: usize) -> i32 {
    let mut s = state();
    let Some(w) = s.windows.get_mut(&h).filter(|w| w.parent == 0) else { return fail(INVALID_WINDOW) };
    w.id = menu;
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMenu(h: Hwnd) -> usize {
    state().windows.get(&h).filter(|w| w.parent == 0).map_or(0, |w| w.id)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMenu(_: Hwnd, revert: i32) -> usize {
    if revert != 0 { 0 } else { new_menu() }
}

// ---- área de transferência ----

// Vale dentro do programa: o que um copia não chega aos outros.
#[unsafe(no_mangle)]
pub extern "system" fn OpenClipboard(_: Hwnd) -> i32 {
    let mut s = state();
    if core::mem::replace(&mut s.misc.clipboard_open, true) { fail(5) } else { 1 }
}
#[unsafe(no_mangle)]
pub extern "system" fn CloseClipboard() -> i32 {
    core::mem::take(&mut state().misc.clipboard_open).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn EmptyClipboard() -> i32 {
    let old = {
        let mut s = state();
        s.misc.clipboard_count += 1;
        core::mem::take(&mut s.misc.clipboard)
    };
    // SAFETY: os blocos passaram a ser daqui em `SetClipboardData`.
    old.into_iter().for_each(|(_, h)| _ = unsafe { GlobalFree(h) });
    1
}
const CF_TEXT: u32 = 1;
const CF_UNICODE: u32 = 13;
#[unsafe(no_mangle)]
pub extern "system" fn SetClipboardData(format: u32, h: usize) -> usize {
    let mut s = state();
    s.misc.clipboard.retain(|c| c.0 != format);
    s.misc.clipboard.push((format, h));
    s.misc.clipboard_count += 1;
    h
}
#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardData(format: u32) -> usize {
    let find = |f: u32| state().misc.clipboard.iter().find(|c| c.0 == f).map(|c| c.1);
    if let Some(h) = find(format) {
        return h;
    }
    // Um texto serve nas duas codificações.
    // SAFETY: os blocos são textos terminados em zero, postos pelo próprio programa.
    unsafe {
        let bytes: Vec<u8> = match format {
            CF_UNICODE => {
                let Some(h) = find(CF_TEXT) else { return 0 };
                let t = ended(&widen(GlobalLock(h)));
                GlobalUnlock(h);
                t.iter().flat_map(|u| u.to_le_bytes()).collect()
            }
            CF_TEXT => {
                let Some(h) = find(CF_UNICODE) else { return 0 };
                let t = narrow_ended(apoio::wstr(GlobalLock(h).cast()));
                GlobalUnlock(h);
                t
            }
            _ => return 0,
        };
        SetClipboardData(format, global(&bytes))
    }
}
/// Bloco novo com estes bytes.
fn global(bytes: &[u8]) -> usize {
    // SAFETY: o bloco tem o tamanho pedido.
    unsafe {
        let h = GlobalAlloc(2, bytes.len());
        if h != 0 {
            GlobalLock(h).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(h);
        }
        h
    }
}
/// Para os controles daqui.
pub fn copy_text(text: &[u16]) {
    if OpenClipboard(0) != 0 {
        EmptyClipboard();
        let bytes: Vec<u8> = ended(text).iter().flat_map(|u| u.to_le_bytes()).collect();
        SetClipboardData(CF_UNICODE, global(&bytes));
        CloseClipboard();
    }
}
pub fn paste_text() -> Vec<u16> {
    let h = GetClipboardData(CF_UNICODE);
    if h == 0 {
        return Vec::new();
    }
    // SAFETY: como em `GetClipboardData`; o tamanho do bloco limita a leitura.
    unsafe {
        let units = core::slice::from_raw_parts(GlobalLock(h).cast::<u16>(), GlobalSize(h) / 2);
        let text = units.iter().copied().take_while(|&c| c != 0).collect();
        GlobalUnlock(h);
        text
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn IsClipboardFormatAvailable(format: u32) -> i32 {
    let text = |f: u32| matches!(f, CF_TEXT | CF_UNICODE);
    state().misc.clipboard.iter().any(|c| c.0 == format || text(c.0) && text(format)).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn CountClipboardFormats() -> i32 {
    state().misc.clipboard.len() as i32
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumClipboardFormats(after: u32) -> u32 {
    let s = state();
    let list = &s.misc.clipboard;
    let next = list.iter().position(|c| c.0 == after).map_or(0, |i| i + 1);
    list.get(next).map_or(0, |c| c.0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardSequenceNumber() -> u32 {
    state().misc.clipboard_count
}
constant! {
    GetClipboardOwner() -> Hwnd = 0;
    GetOpenClipboardWindow() -> Hwnd = 0;
    SetClipboardViewer(Hwnd) -> Hwnd = 0;
    ChangeClipboardChain(Hwnd, Hwnd) -> i32 = 1;
    AddClipboardFormatListener(Hwnd) -> i32 = 1;
    RemoveClipboardFormatListener(Hwnd) -> i32 = 1;
    GetClipboardFormatNameW(u32, usize, i32) -> i32 = 0;
}

// ---- nomes registrados ----

fn registered(name: &[u16]) -> u32 {
    let mut s = state();
    let list = &mut s.misc.messages;
    let at = list.iter().position(|n| same_text(n, name)).unwrap_or_else(|| {
        list.push(name.to_vec());
        list.len() - 1
    });
    0xc000 + at as u32
}
macro_rules! registered {
    ($($wide:ident, $narrow:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $wide(name: *const u16) -> u32 {
            // SAFETY: contrato da função.
            registered(unsafe { apoio::wstr(name) })
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $narrow(name: *const u8) -> u32 {
            // SAFETY: idem.
            registered(&unsafe { widen(name) })
        }
    )*};
}
registered! {
    RegisterWindowMessageW, RegisterWindowMessageA;
    RegisterClipboardFormatW, RegisterClipboardFormatA;
}

// ---- cursor de texto ----

#[unsafe(no_mangle)]
pub extern "system" fn CreateCaret(h: Hwnd, _: usize, _w: i32, _h: i32) -> i32 {
    state().misc.caret = (h, 0, 0);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn SetCaretPos(x: i32, y: i32) -> i32 {
    let mut s = state();
    let h = s.misc.caret.0;
    s.misc.caret = (h, x, y);
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCaretPos(out: *mut Point) -> i32 {
    let (_, x, y) = state().misc.caret;
    // SAFETY: contrato da função.
    unsafe { out.write(Point { x, y }) };
    1
}
constant! {
    // O cursor de um programa que o desenha pela API ainda não aparece; o da caixa de texto sim.
    DestroyCaret() -> i32 = 1;
    ShowCaret(Hwnd) -> i32 = 1;
    HideCaret(Hwnd) -> i32 = 1;
    GetCaretBlinkTime() -> u32 = 530;
    SetCaretBlinkTime(u32) -> i32 = 1;
    MessageBeep(u32) -> i32 = 1;
}

// ---- estações, sessões e avisos ----

constant! {
    GetDesktopWindow() -> usize = DESKTOP;
    GetShellWindow() -> usize = 0;
    GetProcessWindowStation() -> usize = 1;
    SetProcessWindowStation(usize) -> i32 = 1;
    OpenWindowStationW(usize, i32, u32) -> usize = fail(NOT_SUPPORTED) as usize;
    CreateWindowStationW(usize, u32, u32, usize) -> usize = fail(NOT_SUPPORTED) as usize;
    CloseWindowStation(usize) -> i32 = 1;
    GetThreadDesktop(u32) -> usize = 1;
    SetThreadDesktop(usize) -> i32 = 1;
    OpenInputDesktop(u32, i32, u32) -> usize = 1;
    OpenDesktopW(usize, u32, i32, u32) -> usize = 1;
    CreateDesktopW(usize, usize, usize, u32, u32, usize) -> usize = fail(NOT_SUPPORTED) as usize;
    CloseDesktop(usize) -> i32 = 1;
    SwitchDesktop(usize) -> i32 = 0;
    GetUserObjectInformationW(usize, i32, usize, u32, usize) -> i32 = fail(NOT_SUPPORTED);
    GetUserObjectInformationA(usize, i32, usize, u32, usize) -> i32 = fail(NOT_SUPPORTED);
    AllowSetForegroundWindow(u32) -> i32 = 1;
    LockSetForegroundWindow(u32) -> i32 = 1;
    ExitWindowsEx(u32, u32) -> i32 = fail(5);
    LockWorkStation() -> i32 = fail(5);
    ShutdownBlockReasonCreate(Hwnd, usize) -> i32 = 1;
    ShutdownBlockReasonDestroy(Hwnd) -> i32 = 1;
    GetGuiResources(usize, u32) -> u32 = 0;
    UserHandleGrantAccess(usize, usize, i32) -> i32 = 1;
    WinHelpW(Hwnd, usize, u32, usize) -> i32 = 0;
    DdeInitializeW(usize, usize, u32, u32) -> u32 = 0x4005;
    DdeUninitialize(u32) -> i32 = 1;
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetGUIThreadInfo(_: u32, out: *mut [usize; 9]) -> i32 {
    let mut s = state();
    let q = s.mine();
    // SAFETY: GUITHREADINFO: tamanho e opções, seis janelas e um retângulo.
    unsafe {
        let size = (*out)[0] & 0xffff_ffff;
        out.write([size, q.active, q.focus, q.capture, 0, 0, 0, 0, 0]);
    }
    1
}

// ---- retângulos ----

macro_rules! rects {
    ($($name:ident($r:ident $(, $arg:ident)*) = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($r: *mut Rect $(, $arg: i32)*) -> i32 {
            // SAFETY: contrato da função.
            unsafe { $r.write($value) };
            1
        }
    )*};
}
rects! {
    SetRect(r, a, b, c, d) = Rect { l: a, t: b, r: c, b: d };
    SetRectEmpty(r) = Rect::EMPTY;
    OffsetRect(r, x, y) = r.read().shift(sane(x), sane(y));
    InflateRect(r, x, y) = {
        let (v, x, y) = (r.read().tame(), sane(x), sane(y));
        Rect { l: v.l - x, t: v.t - y, r: v.r + x, b: v.b + y }
    };
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CopyRect(out: *mut Rect, r: *const Rect) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(r.read()) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IntersectRect(out: *mut Rect, a: *const Rect, b: *const Rect) -> i32 {
    // SAFETY: idem.
    unsafe {
        let r = a.read().meet(&b.read());
        out.write(r);
        (!r.is_empty()).into()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnionRect(out: *mut Rect, a: *const Rect, b: *const Rect) -> i32 {
    // SAFETY: idem.
    unsafe {
        let r = a.read().join(&b.read());
        out.write(r);
        (!r.is_empty()).into()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SubtractRect(out: *mut Rect, a: *const Rect, b: *const Rect) -> i32 {
    // SAFETY: idem. Só há resultado diferente quando o que sobra ainda é um retângulo.
    unsafe {
        let whole = a.read();
        let left = region::Region::new(whole).minus(&b.read());
        let r = if left.rects().len() <= 1 { left.bounds() } else { whole };
        out.write(r);
        (!r.is_empty()).into()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsRectEmpty(r: *const Rect) -> i32 {
    // SAFETY: idem.
    unsafe { r.read() }.is_empty().into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EqualRect(a: *const Rect, b: *const Rect) -> i32 {
    // SAFETY: idem.
    unsafe { a.read() == b.read() }.into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PtInRect(r: *const Rect, p: Point) -> i32 {
    // SAFETY: idem.
    unsafe { r.read() }.contains(p.x, p.y).into()
}

// ---- enfeites ----

/// Borda em relevo: só a cor muda entre alta e baixa.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawEdge(dc: usize, r: *mut Rect, edge: u32, flags: u32) -> i32 {
    const ADJUST: u32 = 0x2000;
    const MIDDLE: u32 = 0x800;
    // SAFETY: contrato da função.
    unsafe {
        let v = r.read().tame();
        if flags & MIDDLE != 0 {
            draw::FillRect(dc, &v, 16);
        }
        let brush = gdi::GetSysColorBrush(if edge & 5 != 0 { 10 } else { 16 });
        let sides = [
            (1, Rect { r: v.l + 1, ..v }),
            (2, Rect { b: v.t + 1, ..v }),
            (4, Rect { l: v.r - 1, ..v }),
            (8, Rect { t: v.b - 1, ..v }),
        ];
        for (bit, side) in &sides {
            if flags & bit != 0 {
                draw::FillRect(dc, side, brush);
            }
        }
        if flags & ADJUST != 0 {
            r.write(v.shrink(1));
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawFrameControl(dc: usize, r: *mut Rect, _kind: u32, _state: u32) -> i32 {
    // SAFETY: idem.
    unsafe { DrawEdge(dc, r, 5, 0x80f) }
}
constant! {
    DrawCaption(Hwnd, usize, usize, u32) -> i32 = 0;
    DrawAnimatedRects(Hwnd, i32, usize, usize) -> i32 = 1;
    GrayStringW(usize, usize, usize, isize, i32, i32, i32, i32, i32) -> i32 = 0;
    // Não há barras de rolagem fora do conteúdo.
    SetScrollInfo(Hwnd, i32, usize, i32) -> i32 = 0;
    GetScrollInfo(Hwnd, i32, usize) -> i32 = 0;
    SetScrollPos(Hwnd, i32, i32, i32) -> i32 = 0;
    GetScrollPos(Hwnd, i32) -> i32 = 0;
    SetScrollRange(Hwnd, i32, i32, i32, i32) -> i32 = 1;
    GetScrollRange(Hwnd, i32, usize, usize) -> i32 = 0;
    ShowScrollBar(Hwnd, i32, i32) -> i32 = 1;
    EnableScrollBar(Hwnd, u32, u32) -> i32 = 0;
    GetScrollBarInfo(Hwnd, i32, usize) -> i32 = 0;
}

// ---- textos ----

fn upper(c: u16) -> u16 {
    char::from_u32(c.into()).and_then(|c| c.to_uppercase().next()).map_or(c, |u| u16::try_from(u as u32).unwrap_or(c))
}
fn lower(c: u16) -> u16 {
    char::from_u32(c.into()).and_then(|c| c.to_lowercase().next()).map_or(c, |u| u16::try_from(u as u32).unwrap_or(c))
}
/// `CharUpper` e `CharLower` recebem um texto, ou um caractere no lugar do endereço.
macro_rules! case {
    ($($wide:ident, $wide_n:ident, $narrow:ident, $narrow_n:ident: $f:ident, $ascii:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $wide(p: *mut u16) -> *mut u16 {
            if let Ok(c) = u16::try_from(p.addr()) {
                return core::ptr::without_provenance_mut($f(c).into());
            }
            // SAFETY: contrato da função.
            unsafe { $wide_n(p, apoio::wstr(p).len() as u32) };
            p
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $wide_n(p: *mut u16, n: u32) -> u32 {
            for i in 0..n as usize {
                // SAFETY: idem.
                unsafe { p.add(i).write($f(p.add(i).read())) };
            }
            n
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $narrow(p: *mut u8) -> *mut u8 {
            if let Ok(c) = u8::try_from(p.addr()) {
                return core::ptr::without_provenance_mut(c.$ascii().into());
            }
            // SAFETY: idem.
            unsafe { $narrow_n(p, apoio::cstr(p).len() as u32) };
            p
        }
        /// Em UTF-8, só as letras sem acento mudam sem mudar o tamanho do texto.
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $narrow_n(p: *mut u8, n: u32) -> u32 {
            for i in 0..n as usize {
                // SAFETY: idem.
                unsafe { p.add(i).write(p.add(i).read().$ascii()) };
            }
            n
        }
    )*};
}
case! {
    CharUpperW, CharUpperBuffW, CharUpperA, CharUpperBuffA: upper, to_ascii_uppercase;
    CharLowerW, CharLowerBuffW, CharLowerA, CharLowerBuffA: lower, to_ascii_lowercase;
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CharNextW(p: *const u16) -> *const u16 {
    // SAFETY: contrato da função.
    unsafe { if p.read() == 0 { p } else { p.add(1) } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CharPrevW(start: *const u16, p: *const u16) -> *const u16 {
    // SAFETY: idem.
    if p > start { unsafe { p.sub(1) } } else { p }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CharNextA(p: *const u8) -> *const u8 {
    // SAFETY: idem. Pula o caractere inteiro, que em UTF-8 pode ter vários bytes.
    unsafe {
        if p.read() == 0 {
            return p;
        }
        let mut q = p.add(1);
        while q.read() & 0xc0 == 0x80 {
            q = q.add(1);
        }
        q
    }
}
fn class(c: u16, f: fn(char) -> bool) -> i32 {
    char::from_u32(c.into()).is_some_and(f).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaW(c: u16) -> i32 {
    class(c, char::is_alphabetic)
}
#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaNumericW(c: u16) -> i32 {
    class(c, char::is_alphanumeric)
}
#[unsafe(no_mangle)]
pub extern "system" fn IsCharUpperW(c: u16) -> i32 {
    class(c, char::is_uppercase)
}
#[unsafe(no_mangle)]
pub extern "system" fn IsCharLowerW(c: u16) -> i32 {
    class(c, char::is_lowercase)
}

/// Texto de um recurso: blocos de dezesseis, cada texto com o tamanho antes.
fn resource_text(module: usize, id: u32) -> Option<&'static [u16]> {
    const KIND: *const u16 = core::ptr::without_provenance(6);
    // SAFETY: a `kernel32` confere os recursos; aqui, que o texto cabe no bloco.
    unsafe {
        let entry = FindResourceW(module, core::ptr::without_provenance((id as usize >> 4) + 1), KIND);
        if entry == 0 {
            return None;
        }
        let units = SizeofResource(module, entry) as usize / 2;
        let block = core::slice::from_raw_parts(LoadResource(module, entry) as *const u16, units);
        let mut at = 0;
        for _ in 0..id & 15 {
            at += 1 + usize::from(*block.get(at)?);
        }
        let n = usize::from(*block.get(at)?);
        block.get(at + 1..at + 1 + n)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadStringW(module: usize, id: u32, out: *mut u16, cap: i32) -> i32 {
    let Some(t) = resource_text(module, id) else { return 0 };
    // SAFETY: contrato da função. Sem tamanho, devolve o endereço do próprio recurso.
    unsafe {
        if cap == 0 {
            out.cast::<*const u16>().write(t.as_ptr());
            return t.len() as i32;
        }
        copy(t, out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadStringA(module: usize, id: u32, out: *mut u8, cap: i32) -> i32 {
    // SAFETY: idem.
    resource_text(module, id).map_or(0, |t| unsafe { copy(&narrow(t), out, cap) })
}

/// O `printf` simples da `user32`: até 1023 caracteres, sem números com vírgula.
unsafe fn format(f: &[u16], mut args: *const u64, wide_default: bool) -> Vec<u16> {
    let mut out = Vec::new();
    let mut i = 0;
    let at = |i: usize| f.get(i).and_then(|&c| u8::try_from(c).ok()).unwrap_or(0);
    while i < f.len() {
        if at(i) != b'%' {
            out.push(f[i]);
            i += 1;
            continue;
        }
        i += 1;
        let (mut left, mut zero, mut alt) = (false, false, false);
        loop {
            match at(i) {
                b'-' => left = true,
                b'0' => zero = true,
                b'#' => alt = true,
                _ => break,
            }
            i += 1;
        }
        let number = |i: &mut usize| {
            let mut n = 0usize;
            while at(*i).is_ascii_digit() {
                n = (n * 10 + usize::from(at(*i) - b'0')).min(1023);
                *i += 1;
            }
            n
        };
        let width = number(&mut i);
        let mut precision = None;
        if at(i) == b'.' {
            i += 1;
            precision = Some(number(&mut i));
        }
        let (mut long, mut short, mut big) = (false, false, false);
        loop {
            match at(i) {
                b'l' | b'w' => long = true,
                b'h' => short = true,
                b'I' if at(i + 1) == b'6' => {
                    big = true;
                    i += 2;
                }
                b'I' => big = true,
                _ => break,
            }
            i += 1;
        }
        let kind = at(i);
        i += 1;
        if kind == b'%' {
            out.push(kind.into());
            continue;
        }
        // SAFETY: contrato das funções que chamam esta: há um argumento para cada formato.
        let v = unsafe {
            let v = args.read();
            args = args.add(1);
            v
        };
        let narrower = if big { v } else { v & 0xffff_ffff };
        let digits = |t: alloc::string::String| -> Vec<u16> {
            let missing = precision.unwrap_or(1).saturating_sub(t.len());
            core::iter::repeat_n(u16::from(b'0'), missing).chain(t.encode_utf16()).collect()
        };
        let mut sign: Vec<u16> = Vec::new();
        let body: Vec<u16> = match kind {
            b'd' | b'i' => {
                let n = if big { v as i64 } else { i64::from(v as i32) };
                if n < 0 {
                    sign.push(b'-'.into());
                }
                digits(alloc::format!("{}", n.unsigned_abs()))
            }
            b'u' => digits(alloc::format!("{narrower}")),
            b'x' | b'X' => {
                if alt {
                    sign.extend([u16::from(b'0'), kind.into()]);
                }
                digits(if kind == b'x' { alloc::format!("{narrower:x}") } else { alloc::format!("{narrower:X}") })
            }
            b'p' => alloc::format!("{v:016X}").encode_utf16().collect(),
            b'c' | b'C' => alloc::vec![v as u16],
            b's' | b'S' => {
                let wide_text = if long || short { long } else { (kind == b's') == wide_default };
                // SAFETY: idem: o argumento é um texto terminado em zero.
                let mut t =
                    unsafe { if wide_text { apoio::wstr(v as *const u16).to_vec() } else { widen(v as *const u8) } };
                t.truncate(precision.unwrap_or(usize::MAX));
                t
            }
            _ => Vec::new(),
        };
        let missing = width.saturating_sub(sign.len() + body.len());
        let fill = |c: u8| core::iter::repeat_n(u16::from(c), missing);
        match (left, zero) {
            (true, _) => out.extend(sign.into_iter().chain(body).chain(fill(b' '))),
            (_, true) => out.extend(sign.into_iter().chain(fill(b'0')).chain(body)),
            _ => out.extend(fill(b' ').chain(sign).chain(body)),
        }
    }
    out.truncate(1023);
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn wvsprintfW(out: *mut u16, f: *const u16, args: *const u64) -> i32 {
    // SAFETY: contrato da função: `out` tem 1024 caracteres.
    unsafe { copy(&format(apoio::wstr(f), args, true), out, 1024) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn wvsprintfA(out: *mut u8, f: *const u8, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { copy(&narrow(&format(&widen(f), args, false)), out, 1024) }
}
/// Junta os argumentos dos registradores aos da pilha, na área que quem chama reserva.
macro_rules! variadic {
    ($($name:ident => $to:ident;)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "mov [rsp + 24], r8",
                "mov [rsp + 32], r9",
                "lea r8, [rsp + 24]",
                "jmp {}",
                sym $to,
            )
        }
    )*};
}
variadic! {
    wsprintfW => wvsprintfW;
    wsprintfA => wvsprintfA;
}
