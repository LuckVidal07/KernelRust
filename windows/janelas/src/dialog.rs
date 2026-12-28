//! Diálogos: modelos dos recursos, teclado entre os controles e `MessageBox`.

use crate::types::*;
use crate::*;

// Bytes extras de um diálogo: os três primeiros valores são públicos, e os outros, daqui.
const RESULT: usize = 0;
const PROC: usize = 8;
const ENDED: usize = 24;
const ANSWER: usize = 32;
const DEFAULT_ID: usize = 40;

fn get(h: Hwnd, at: usize) -> usize {
    state().windows.get_mut(&h).filter(|w| w.extra.len() >= 48).map_or(0, |w| window::extra(&mut w.extra, at, None, 8))
}
fn set(h: Hwnd, at: usize, v: usize) {
    if let Some(w) = state().windows.get_mut(&h).filter(|w| w.extra.len() >= 48) {
        window::extra(&mut w.extra, at, Some(v), 8);
    }
}

const OK: usize = 1;
const CANCEL: usize = 2;
const GET_DEFAULT: u32 = wm::USER;
const SET_DEFAULT: u32 = wm::USER + 1;
const HAS_DEFAULT: isize = 0x534b_0000;

#[unsafe(no_mangle)]
pub extern "system" fn DefDlgProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let proc = get(h, PROC);
    set(h, RESULT, 0);
    let handled = send::call(proc, h, m, w, l);
    if handled != 0 {
        // Estas respondem pelo próprio valor; as outras, por DWLP_MSGRESULT.
        return match m {
            wm::CTLCOLORMSGBOX..=wm::CTLCOLORSTATIC | wm::INITDIALOG | 0x2e | 0x2f | 0x39 => handled,
            _ => get(h, RESULT) as isize,
        };
    }
    match m {
        wm::ERASEBKGND => {
            let brush = send::send(h, wm::CTLCOLORDLG, w, h as isize) as usize;
            let mut r = Rect::EMPTY;
            // SAFETY: variável local.
            unsafe {
                window::GetClientRect(h, &mut r);
                draw::FillRect(w, &r, if brush != 0 { brush } else { 16 });
            }
            1
        }
        wm::CLOSE => {
            // Fecha como a tecla Esc.
            queue::PostMessageW(h, wm::COMMAND, CANCEL, GetDlgItem(h, CANCEL as i32) as isize);
            0
        }
        wm::SETFOCUS => {
            focus_first(h);
            0
        }
        wm::NEXTDLGCTL => {
            let to = if l != 0 { w } else { GetNextDlgTabItem(h, window::GetFocus(), (w != 0).into()) };
            focus(to);
            0
        }
        GET_DEFAULT => match get(h, DEFAULT_ID) {
            0 => 0,
            id => HAS_DEFAULT | id as isize,
        },
        SET_DEFAULT => {
            set(h, DEFAULT_ID, w);
            1
        }
        wm::SETFONT => {
            if let Some(x) = state().windows.get_mut(&h) {
                x.font = w;
            }
            0
        }
        wm::GETFONT => state().windows.get(&h).map_or(0, |x| x.font as isize),
        _ => default::DefWindowProcImpl(h, m, w, l),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn DefDlgProcA(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let ours = DefDlgProcW as extern "system" fn(_, _, _, _) -> _ as usize;
    send::convert(ours, false, true, h, m, w, l)
}

/// Passa o teclado a um controle; em uma caixa de texto, com tudo selecionado.
fn focus(h: Hwnd) {
    const SELECT_ALL: isize = 8;
    if h != 0 {
        if send::send(h, wm::GETDLGCODE, 0, 0) & SELECT_ALL != 0 {
            send::send(h, 0xb1, 0, -1);
        }
        window::SetFocus(h);
    }
}
fn focus_first(h: Hwnd) {
    focus(GetNextDlgTabItem(h, 0, 0));
}

// ---- modelos ----

/// Leitura de um modelo, com os alinhamentos do formato.
struct Reader {
    p: *const u16,
    start: usize,
}
impl Reader {
    fn u16(&mut self) -> u16 {
        // SAFETY: o modelo é um recurso do programa ou foi montado por ele, como a API pede.
        unsafe {
            let v = self.p.read_unaligned();
            self.p = self.p.add(1);
            v
        }
    }
    fn u32(&mut self) -> u32 {
        u32::from(self.u16()) | u32::from(self.u16()) << 16
    }
    fn i16(&mut self) -> i32 {
        i32::from(self.u16() as i16)
    }
    /// Um texto, ou 0xFFFF e um número.
    fn name(&mut self) -> Name {
        let first = self.u16();
        match first {
            0 => Name::Text(Vec::new()),
            0xffff => Name::Number(self.u16()),
            c => {
                let mut t = alloc::vec![c];
                loop {
                    match self.u16() {
                        0 => return Name::Text(t),
                        c => t.push(c),
                    }
                }
            }
        }
    }
    fn align(&mut self) {
        while (self.p.addr() - self.start) % 4 != 0 {
            self.u16();
        }
    }
}

/// Unidades de diálogo: um quarto da largura e um oitavo da altura da letra.
fn units(font: usize) -> (i32, i32) {
    let f = state().font(font);
    (f.w(), f.h())
}

/// Cria o diálogo e seus controles. `proc` recebe WM_INITDIALOG com `param`.
unsafe fn build(instance: usize, template: *const u16, owner: Hwnd, proc: usize, param: isize, ansi: bool) -> Hwnd {
    const SET_FONT: u32 = 0x40;
    const CENTER: u32 = 0x800;
    const CONTROL: u32 = 0x400;
    if template.is_null() {
        return 0;
    }
    let mut r = Reader { p: template, start: template.addr() };
    let first = r.u32();
    // DLGTEMPLATEEX começa por uma versão impossível em DLGTEMPLATE.
    let extended = first == 0xffff_0001;
    let (style, ex) = if extended {
        r.u32();
        let ex = r.u32();
        (r.u32(), ex)
    } else {
        (first, r.u32())
    };
    let count = r.u16();
    let [x, y, w, height] = [r.i16(), r.i16(), r.i16(), r.i16()];
    let mut menu = r.name();
    let mut class = r.name();
    let mut title = r.name();
    let mut font = 0;
    if style & SET_FONT != 0 {
        let size = i32::from(r.u16());
        if extended {
            r.u32();
        }
        let face = match r.name() {
            Name::Text(t) => t,
            Name::Number(_) => Vec::new(),
        };
        let mut s = state();
        // Pontos tipográficos, arredondados como em MulDiv.
        let f = s.new_font([-((size * 96 + 36) / 72), 0, 0, 0, 400], [0; 8], face);
        font = s.add(gdi::Object::Font(f));
    }
    let (bx, by) = units(font);
    let (ux, uy) = (move |v: i32| v * bx / 4, move |v: i32| v * by / 8);
    let mut area = Rect::sized(ux(x), uy(y), ux(w), uy(height));
    let mut framed = window::frame(style, ex);
    let menu = match &mut menu {
        Name::Number(0) => 0,
        Name::Text(t) if t.is_empty() => 0,
        name => menu::LoadMenuW(instance, name.ended()),
    };
    if menu != 0 {
        framed.t += menu::BAR;
    }
    area = Rect { l: area.l, t: area.t, r: area.r + framed.l + framed.r, b: area.b + framed.t + framed.b };
    if style & ws::CHILD == 0 {
        let base = state().screen_area(owner).filter(|_| owner != 0);
        let screen = screen::work();
        // No meio de quem o abriu, ou da tela.
        let around = base.unwrap_or(screen);
        let (x, y) = if style & CENTER != 0 || base.is_some() || (area.l, area.t) == (0, 0) {
            (around.l + (around.w() - area.w()) / 2, around.t + (around.h() - area.h()) / 2)
        } else {
            (area.l, area.t)
        };
        let most = |v: i32, size: i32, all: i32| v.min(all - size).max(0);
        area = Rect::sized(most(x, area.w(), screen.w()), most(y, area.h(), screen.h()), area.w(), area.h());
    }
    let class = match &mut class {
        Name::Text(t) if t.is_empty() => core::ptr::without_provenance(0x8002),
        c => c.ended(),
    };
    // SAFETY: textos locais, terminados em zero.
    let h = unsafe {
        let shown = style & !ws::VISIBLE;
        window::CreateWindowExW(
            ex,
            class,
            title.ended(),
            shown,
            area.l,
            area.t,
            area.w(),
            area.h(),
            owner,
            menu,
            instance,
            0,
        )
    };
    if h == 0 {
        return 0;
    }
    set(h, PROC, proc);
    if let Some(w) = state().windows.get_mut(&h) {
        w.font = font;
        w.ansi &= ansi;
    }
    for _ in 0..count {
        r.align();
        let (style, ex) = if extended {
            r.u32();
            let ex = r.u32();
            (r.u32(), ex)
        } else {
            (r.u32(), r.u32())
        };
        let [x, y, w, height] = [r.i16(), r.i16(), r.i16(), r.i16()];
        let id = if extended { r.u32() as usize } else { r.u16().into() };
        let mut class = match r.name() {
            Name::Number(n @ 0x80..=0x85) => {
                let name = ["Button", "Edit", "Static", "ListBox", "ScrollBar", "ComboBox"][usize::from(n) - 0x80];
                Name::Text(name.encode_utf16().collect())
            }
            n => n,
        };
        let mut title = r.name();
        let extra = r.u16();
        // SAFETY: os dados extras vêm logo depois do tamanho deles.
        let data = unsafe {
            let at = r.p;
            r.p = r.p.byte_add(extra.into());
            at
        };
        let is_static = matches!(&class, Name::Text(t) if same_text(t, &wide(b"Static")));
        let title = title.ended();
        // SAFETY: idem.
        let c = unsafe {
            window::CreateWindowExW(
                ex | 4,
                class.ended(),
                if title.addr() < 0x1_0000 { core::ptr::null() } else { title },
                style | ws::CHILD,
                ux(x),
                uy(y),
                ux(w),
                uy(height),
                h,
                id,
                instance,
                if extra != 0 { data.addr() } else { 0 },
            )
        };
        if c == 0 {
            // Um controle de um tipo que não existe aqui: o diálogo falha, a não ser que peça
            // o contrário (DS_NOFAILCREATE).
            if style & 0x10 == 0 {
                window::DestroyWindow(h);
                return 0;
            }
            continue;
        }
        if font != 0 {
            send::send(c, wm::SETFONT, font, 0);
        }
        // Num controle de imagem, o texto é o nome dela nos recursos.
        let picture = match style & 0x1f {
            3 => Some(1),
            0xe => Some(0),
            _ => None,
        };
        if let (Some(kind), true) = (picture, is_static) {
            // SAFETY: um nome ou um número, tirado do modelo.
            let icon = || unsafe { icons::LoadIconW(instance, title) };
            let image = if kind == 1 { icon() } else { misc::LoadBitmapW(instance, title) };
            send::send(c, 0x172, kind, image as isize);
        }
        // BS_DEFPUSHBUTTON
        if send::send(c, wm::GETDLGCODE, 0, 0) & 0x10 != 0 {
            set(h, DEFAULT_ID, id);
        }
    }
    let start = GetNextDlgTabItem(h, 0, 0);
    if send::send(h, wm::INITDIALOG, start, param) != 0 && window::IsWindow(h) != 0 && style & CONTROL == 0 {
        if style & ws::VISIBLE != 0 {
            window::ShowWindow(h, 5);
        }
        focus(start);
    }
    if window::IsWindow(h) == 0 {
        return 0;
    }
    if style & ws::VISIBLE != 0 && window::IsWindowVisible(h) == 0 {
        window::ShowWindow(h, 5);
    }
    h
}

/// Fica no diálogo até `EndDialog`.
fn run(h: Hwnd, owner: Hwnd) -> isize {
    if h == 0 {
        return -1;
    }
    let owner = state().root(owner);
    let was_enabled = owner != 0 && window::EnableWindow(owner, 0) == 0;
    if get(h, ENDED) == 0 {
        window::ShowWindow(h, 5);
        window::SetForegroundWindow(h);
    }
    let mut m = Msg::default();
    let mut quit = None;
    while window::IsWindow(h) != 0 && get(h, ENDED) == 0 {
        // SAFETY: variável local.
        unsafe {
            if queue::GetMessageW(&mut m, 0, 0, 0) <= 0 {
                quit = Some(m.w as i32);
                break;
            }
            if IsDialogMessageW(h, &m) == 0 {
                queue::TranslateMessage(&m);
                queue::DispatchMessageW(&m);
            }
        }
    }
    let answer = get(h, ANSWER) as isize;
    if was_enabled {
        window::EnableWindow(owner, 1);
    }
    window::DestroyWindow(h);
    if owner != 0 {
        window::SetForegroundWindow(owner);
    }
    if let Some(code) = quit {
        // O fim é do programa todo, e não só do diálogo.
        queue::PostQuitMessage(code);
    }
    answer
}
#[unsafe(no_mangle)]
pub extern "system" fn EndDialog(h: Hwnd, answer: isize) -> i32 {
    set(h, ANSWER, answer as usize);
    set(h, ENDED, 1);
    window::ShowWindow(h, 0);
    // Acorda o laço de `run`.
    queue::PostMessageW(h, 0, 0, 0);
    1
}

fn template(module: usize, name: *const u16) -> *const u16 {
    const KIND: *const u16 = core::ptr::without_provenance(5);
    // SAFETY: a `kernel32` confere os recursos.
    unsafe {
        match FindResourceW(module, name, KIND) {
            0 => core::ptr::null(),
            entry => LoadResource(module, entry) as *const u16,
        }
    }
}
macro_rules! dialogs {
    ($($modal:ident, $modal_memory:ident, $create:ident, $create_memory:ident: $t:ty, $read:path, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $create_memory(
            module: usize, t: *const u16, owner: Hwnd, proc: usize, param: isize,
        ) -> Hwnd {
            // SAFETY: contrato da função.
            unsafe { build(module, t, owner, proc, param, $ansi) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $create(
            module: usize, name: *const $t, owner: Hwnd, proc: usize, param: isize,
        ) -> Hwnd {
            // SAFETY: idem.
            unsafe { $create_memory(module, template(module, $read(name).ended()), owner, proc, param) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $modal_memory(
            module: usize, t: *const u16, owner: Hwnd, proc: usize, param: isize,
        ) -> isize {
            // SAFETY: idem.
            run(unsafe { $create_memory(module, t, owner, proc, param) }, owner)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $modal(
            module: usize, name: *const $t, owner: Hwnd, proc: usize, param: isize,
        ) -> isize {
            // SAFETY: idem.
            run(unsafe { $create(module, name, owner, proc, param) }, owner)
        }
    )*};
}
dialogs! {
    DialogBoxParamW, DialogBoxIndirectParamW, CreateDialogParamW, CreateDialogIndirectParamW:
        u16, Name::wide, false;
    DialogBoxParamA, DialogBoxIndirectParamA, CreateDialogParamA, CreateDialogIndirectParamA:
        u8, Name::narrow, true;
}

// ---- teclado ----

/// Controles em ordem, com os de dentro de outros diálogos no lugar deles.
fn controls(s: &State, h: Hwnd, out: &mut Vec<Hwnd>) {
    for &c in s.windows.get(&h).map_or(&[][..], |w| &w.children) {
        let Some(w) = s.windows.get(&c) else { continue };
        if w.style & (ws::VISIBLE | ws::DISABLED) != ws::VISIBLE {
            continue;
        }
        if w.ex & ws::EX_CONTROLPARENT != 0 {
            controls(s, c, out);
        } else {
            out.push(c);
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetNextDlgTabItem(h: Hwnd, from: Hwnd, back: i32) -> Hwnd {
    let s = state();
    let mut list = Vec::new();
    controls(&s, h, &mut list);
    let stop = |c: &Hwnd| s.windows.get(c).is_some_and(|w| w.style & ws::TABSTOP != 0);
    // `from` pode estar dentro de um controle composto.
    let at = list.iter().position(|&c| c == from || s.is_inside(from, c));
    let n = list.len();
    let order = |i: usize| match (at, back != 0) {
        (Some(a), false) => (a + 1 + i) % n,
        (Some(a), true) => (a + n - 1 - i) % n,
        (None, false) => i,
        (None, true) => n - 1 - i,
    };
    (0..n).map(|i| list[order(i)]).find(stop).or(at.map(|a| list[a])).or(list.first().copied()).unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetNextDlgGroupItem(_: Hwnd, from: Hwnd, back: i32) -> Hwnd {
    let list = controls::group(from);
    let n = list.len();
    let Some(i) = list.iter().position(|&c| c == from) else { return from };
    list[if back != 0 { (i + n - 1) % n } else { (i + 1) % n }]
}
/// Usa o controle que tem `c` sublinhado: aperta um botão, ou passa o teclado ao que vem
/// depois de um texto. Devolve se achou algum.
fn letter(h: Hwnd, c: u16) -> bool {
    const LABEL: isize = 0x100;
    const BUTTON: isize = 0x2000;
    const RADIO: isize = 0x40;
    const NO_PREFIX: u32 = 0x80;
    let lower = |c: u16| char::from_u32(c.into()).and_then(|c| c.to_lowercase().next());
    let list = {
        let s = state();
        let mut list = Vec::new();
        controls(&s, h, &mut list);
        list
    };
    // A partir do que está com o teclado, para alternar entre os de mesma letra.
    let from = list.iter().position(|&c| c == window::GetFocus()).map_or(0, |i| i + 1);
    for i in 0..list.len() {
        let at = list[(from + i) % list.len()];
        let code = send::send(at, wm::GETDLGCODE, 0, 0);
        if code & (LABEL | BUTTON) == 0 && code & 0x30 == 0 {
            continue;
        }
        let hit = {
            let s = state();
            s.windows.get(&at).is_some_and(|w| {
                (code & LABEL == 0 || w.style & NO_PREFIX == 0)
                    && menu::mnemonic(&w.title).is_some_and(|m| lower(m) == lower(c))
            })
        };
        if !hit {
            continue;
        }
        if code & LABEL != 0 {
            focus(GetNextDlgTabItem(h, at, 0));
        } else {
            window::SetFocus(at);
            if code & RADIO == 0 || send::send(at, 0xf0, 0, 0) == 0 {
                send::send(at, 0xf5, 0, 0);
            }
        }
        return true;
    }
    false
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsDialogMessageW(h: Hwnd, m: *const Msg) -> i32 {
    const ARROWS: isize = 1;
    const TAB: isize = 2;
    const ALL: isize = 4;
    const BUTTON: isize = 0x2000;
    const DEFAULT: isize = 0x10;
    const RADIO: isize = 0x40;
    const TEXT: isize = 0x80;
    // SAFETY: contrato da função.
    let msg = unsafe { m.read() };
    if h == 0 || msg.hwnd != h && !state().is_inside(msg.hwnd, h) {
        return 0;
    }
    if msg.message == wm::KEYDOWN {
        let code = send::send(msg.hwnd, wm::GETDLGCODE, msg.w, m as isize);
        let shift = misc::GetKeyState(vk::SHIFT.into()) < 0;
        match msg.w as u8 {
            _ if code & ALL != 0 => {}
            vk::TAB if code & TAB == 0 => {
                focus(GetNextDlgTabItem(h, window::GetFocus(), shift.into()));
                return 1;
            }
            vk::LEFT | vk::UP | vk::RIGHT | vk::DOWN if code & ARROWS == 0 => {
                let back = matches!(msg.w as u8, vk::LEFT | vk::UP);
                if code & RADIO != 0 {
                    let to = GetNextDlgGroupItem(h, msg.hwnd, back.into());
                    window::SetFocus(to);
                    send::send(to, 0xf5, 0, 0);
                } else if code & BUTTON != 0 {
                    focus(GetNextDlgTabItem(h, msg.hwnd, back.into()));
                }
                return 1;
            }
            vk::RETURN => {
                // O botão com o teclado ou, sem ele, o principal.
                let (hwnd, id) = if code & (BUTTON | DEFAULT) != 0 && code & RADIO == 0 {
                    (msg.hwnd, GetDlgCtrlID(msg.hwnd) as usize)
                } else {
                    let id = match send::send(h, GET_DEFAULT, 0, 0) {
                        r if r & HAS_DEFAULT == HAS_DEFAULT => r as usize & 0xffff,
                        _ => OK,
                    };
                    (GetDlgItem(h, id as i32), id)
                };
                if hwnd == 0 || window::IsWindowEnabled(hwnd) != 0 {
                    send::send(h, wm::COMMAND, id, hwnd as isize);
                }
                return 1;
            }
            vk::ESCAPE => {
                send::send(h, wm::COMMAND, CANCEL, GetDlgItem(h, CANCEL as i32) as isize);
                return 1;
            }
            _ => {}
        }
    }
    // Alt e uma letra, ou só a letra quando o controle não recebe texto.
    if matches!(msg.message, wm::CHAR | wm::SYSCHAR)
        && (msg.message == wm::SYSCHAR || send::send(msg.hwnd, wm::GETDLGCODE, msg.w, m as isize) & (TEXT | ALL) == 0)
        && letter(h, msg.w as u16)
    {
        return 1;
    }
    // SAFETY: idem.
    unsafe {
        queue::TranslateMessage(m);
        queue::DispatchMessageW(m);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsDialogMessageA(h: Hwnd, m: *const Msg) -> i32 {
    // SAFETY: idem.
    unsafe { IsDialogMessageW(h, m) }
}

// ---- controles pelo número ----

#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd {
    let s = state();
    let find =
        |w: &window::Window| w.children.iter().copied().find(|c| s.windows.get(c).is_some_and(|c| c.id as i32 == id));
    s.windows.get(&h).and_then(find).unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgCtrlID(h: Hwnd) -> i32 {
    state().windows.get(&h).map_or(0, |w| w.id as i32)
}
#[unsafe(no_mangle)]
pub extern "system" fn SendDlgItemMessageW(h: Hwnd, id: i32, m: u32, w: usize, l: isize) -> isize {
    send::SendMessageW(GetDlgItem(h, id), m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn SendDlgItemMessageA(h: Hwnd, id: i32, m: u32, w: usize, l: isize) -> isize {
    send::SendMessageA(GetDlgItem(h, id), m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemTextW(h: Hwnd, id: i32, text: *const u16) -> i32 {
    window::SetWindowTextW(GetDlgItem(h, id), text)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemTextA(h: Hwnd, id: i32, text: *const u8) -> i32 {
    window::SetWindowTextA(GetDlgItem(h, id), text)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItemTextW(h: Hwnd, id: i32, out: *mut u16, cap: i32) -> u32 {
    window::GetWindowTextW(GetDlgItem(h, id), out, cap) as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItemTextA(h: Hwnd, id: i32, out: *mut u8, cap: i32) -> u32 {
    window::GetWindowTextA(GetDlgItem(h, id), out, cap) as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemInt(h: Hwnd, id: i32, v: u32, signed: i32) -> i32 {
    let text = if signed != 0 { alloc::format!("{}\0", v as i32) } else { alloc::format!("{v}\0") };
    SetDlgItemTextA(h, id, text.as_ptr())
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDlgItemInt(h: Hwnd, id: i32, ok: *mut i32, signed: i32) -> u32 {
    let mut text = [0u16; 32];
    let n = GetDlgItemTextW(h, id, text.as_mut_ptr(), 32) as usize;
    let text = alloc::string::String::from_utf16_lossy(&text[..n]);
    let text = text.trim();
    let v = if signed != 0 { text.parse::<i32>().map(|v| v as u32).ok() } else { text.parse().ok() };
    if !ok.is_null() {
        // SAFETY: contrato da função.
        unsafe { ok.write(v.is_some().into()) };
    }
    v.unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn CheckDlgButton(h: Hwnd, id: i32, on: u32) -> i32 {
    send::send(GetDlgItem(h, id), 0xf1, on as usize, 0);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn IsDlgButtonChecked(h: Hwnd, id: i32) -> u32 {
    send::send(GetDlgItem(h, id), 0xf0, 0, 0) as u32
}
#[unsafe(no_mangle)]
pub extern "system" fn CheckRadioButton(h: Hwnd, first: i32, last: i32, chosen: i32) -> i32 {
    (first..=last).take(256).for_each(|id| _ = CheckDlgButton(h, id, (id == chosen).into()));
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MapDialogRect(h: Hwnd, r: *mut Rect) -> i32 {
    let font = state().windows.get(&h).map_or(0, |w| w.font);
    let (x, y) = units(font);
    // SAFETY: contrato da função.
    unsafe {
        let v = r.read().tame();
        r.write(Rect { l: v.l * x / 4, t: v.t * y / 8, r: v.r * x / 4, b: v.b * y / 8 });
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetDialogBaseUnits() -> i32 {
    pack(8, 16) as i32
}

// ---- mensagens prontas ----

/// Procedimento do diálogo de `MessageBox`: responde com o número do botão.
extern "system" fn message_proc(h: Hwnd, m: u32, w: usize, _: isize) -> isize {
    match m {
        wm::INITDIALOG => 1,
        wm::COMMAND => {
            let id = w & 0xffff;
            // Esc e o X só valem quando há um botão que cancela, ou quando só há o OK.
            let exists = GetDlgItem(h, id as i32) != 0;
            if exists {
                EndDialog(h, id as isize);
            } else if id == CANCEL && GetDlgItem(h, OK as i32) != 0 {
                EndDialog(h, OK as isize);
            }
            1
        }
        _ => 0,
    }
}

fn message(owner: Hwnd, text: &[u16], title: &[u16], kind: u32) -> i32 {
    const NAMES: [&str; 12] = [
        "",
        "OK",
        "Cancelar",
        "&Anular",
        "&Repetir",
        "&Ignorar",
        "&Sim",
        "&Não",
        "",
        "",
        "&Tentar de novo",
        "&Continuar",
    ];
    let buttons: &[usize] = match kind & 15 {
        1 => &[1, 2],
        2 => &[3, 4, 5],
        3 => &[6, 7, 2],
        4 => &[6, 7],
        5 => &[4, 2],
        6 => &[2, 10, 11],
        _ => &[1],
    };
    let chosen = buttons[(kind >> 8 & 3) as usize % buttons.len()];
    // IDI_ERROR, QUESTION, WARNING e INFORMATION.
    let sign = Some(kind as usize >> 4 & 0xf).filter(|n| (1..=4).contains(n)).map(|n| 32512 + n);
    let screen = screen::work();
    let left = if sign.is_some() { 64 } else { 20 };
    let mut r = Rect::sized(0, 0, (screen.w() * 2 / 3).min(640) - left, 0);
    let dc = paint::GetDC(0);
    // SAFETY: variáveis locais. DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX.
    unsafe { text::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut r, 0xc10) };
    paint::ReleaseDC(0, dc);
    let each = 128;
    let w = (left + r.w() + 24).max(buttons.len() as i32 * (each + 10) + 20);
    let tall = r.h().max(32).min(screen.h() - 160);
    let h = tall + 92;
    let style = ws::POPUP | ws::CAPTION | ws::SYSMENU;
    let f = window::frame(style, 0);
    let (w, h) = (w + f.l + f.r, h + f.t + f.b);
    let title = ended(if title.is_empty() { &[b'E' as u16, b'r' as u16, b'r' as u16, b'o' as u16] } else { title });
    let around = state().screen_area(owner).unwrap_or(screen);
    let x = (around.l + (around.w() - w) / 2).clamp(0, (screen.w() - w).max(0));
    let y = (around.t + (around.h() - h) / 2).clamp(0, (screen.h() - h).max(0));
    let class: *const u16 = core::ptr::without_provenance(0x8002);
    let name = |s: &str| ended(&s.encode_utf16().collect::<Vec<_>>());
    let (label, button) = (name("Static"), name("Button"));
    // SAFETY: textos locais, terminados em zero.
    unsafe {
        let d = window::CreateWindowExW(0, class, title.as_ptr(), style, x, y, w, h, owner, 0, 0, 0);
        if d == 0 {
            return 0;
        }
        set(d, PROC, message_proc as extern "system" fn(_, _, _, _) -> _ as usize);
        set(d, DEFAULT_ID, chosen);
        let child = |class: &[u16], text: &[u16], style: u32, r: Rect, id: usize| {
            let t = ended(text);
            let style = style | ws::CHILD | ws::VISIBLE;
            window::CreateWindowExW(4, class.as_ptr(), t.as_ptr(), style, r.l, r.t, r.w(), r.h(), d, id, 0, 0)
        };
        if let Some(mark) = sign {
            let c = child(&label, &[], 3, Rect::sized(16, 18, 32, 34), 0xffff);
            send::send(c, 0x170, icons::LoadIconW(0, core::ptr::without_provenance(mark)), 0);
        }
        child(&label, text, 0x80, Rect::sized(left, 20, r.w() + 4, tall), 0xfffe);
        let mut x = w - f.l - f.r - buttons.len() as i32 * (each + 10) - 4;
        let mut first = 0;
        for &id in buttons {
            let text: Vec<u16> = NAMES[id].encode_utf16().collect();
            let style = ws::TABSTOP | u32::from(id == chosen);
            let c = child(&button, &text, style, Rect::sized(x, tall + 44, each, 32), id);
            if id == chosen {
                first = c;
            }
            x += each + 10;
        }
        window::ShowWindow(d, 5);
        window::SetFocus(first);
        run(d, owner) as i32
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MessageBoxW(owner: Hwnd, text: *const u16, title: *const u16, kind: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { message(owner, apoio::wstr(text), apoio::wstr(title), kind) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MessageBoxA(owner: Hwnd, text: *const u8, title: *const u8, kind: u32) -> i32 {
    // SAFETY: idem.
    unsafe { message(owner, &widen(text), &widen(title), kind) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MessageBoxExW(o: Hwnd, text: *const u16, title: *const u16, k: u32, _: u16) -> i32 {
    // SAFETY: idem.
    unsafe { MessageBoxW(o, text, title, k) }
}
/// MSGBOXPARAMSW: dono, módulo, texto, título e tipo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MessageBoxIndirectW(p: *const [usize; 6]) -> i32 {
    // SAFETY: idem.
    unsafe {
        let p = p.read();
        MessageBoxW(p[1], p[3] as *const u16, p[4] as *const u16, p[5] as u32)
    }
}
