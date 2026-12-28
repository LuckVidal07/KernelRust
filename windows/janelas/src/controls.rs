//! Controles prontos: textos fixos, botões, caixas de marcar e de escolher.

use crate::edit::{Edit, edit};
use crate::lists::{Combo, List};
use crate::types::*;
use crate::*;

type Proc = extern "system" fn(Hwnd, u32, usize, isize) -> isize;

/// Classes que existem em todo programa: nome, procedimento, estilo, bytes extras e ponteiro.
/// A primeira é a dos diálogos.
pub const CLASSES: [(&str, Proc, u32, i32, usize); 9] = [
    ("#32770", dialog::DefDlgProcW, class::DOUBLE_CLICKS, 48, misc::ARROW),
    ("Button", button, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("Static", label, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("Edit", edit, class::DOUBLE_CLICKS, 0, misc::TEXT),
    ("ListBox", lists::list, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("ComboBox", lists::combo_box, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("ComboLBox", lists::list, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("ScrollBar", scroll::bar, class::DOUBLE_CLICKS, 0, misc::ARROW),
    ("#32768", menu::popup, 0, 0, misc::ARROW),
];

/// Números fixos das classes dos diálogos e dos menus.
pub const DIALOG_ATOM: u16 = 0x8002;
pub const MENU_ATOM: u16 = 0x8000;

/// Estado próprio de um controle.
pub enum Control {
    None,
    Button(Button),
    Edit(Edit),
    List(List),
    Combo(Combo),
}

#[derive(Clone, Copy, Default)]
pub struct Button {
    /// 0 solto, 1 marcado, 2 indefinido.
    checked: u32,
    /// Apertado com o mouse ou com o espaço.
    pressed: bool,
}

const NOTIFY_CLICK: usize = 0;

/// Avisa a janela que contém o controle, por WM_COMMAND.
pub fn notify(h: Hwnd, code: usize) {
    let Some((parent, id)) = state().windows.get(&h).map(|w| (w.parent, w.id)) else { return };
    if parent != 0 {
        send::send(parent, wm::COMMAND, id & 0xffff | code << 16, h as isize);
    }
}
pub fn style(h: Hwnd) -> u32 {
    state().windows.get(&h).map_or(0, |w| w.style)
}
pub fn repaint(h: Hwnd) {
    // SAFETY: sem retângulo.
    unsafe { paint::InvalidateRect(h, core::ptr::null(), 0) };
}
/// Pincel do fundo, escolhido pela janela que contém o controle.
pub fn background(h: Hwnd, dc: usize, message: u32) -> usize {
    let parent = window::GetParent(h);
    let brush = send::send(parent, message, dc, h as isize) as usize;
    if brush != 0 { brush } else { default::DefWindowProcImpl(parent, message, dc, 0) as usize }
}
fn button_mut<R>(h: Hwnd, f: impl FnOnce(&mut Button) -> R) -> Option<R> {
    let mut s = state();
    let w = s.windows.get_mut(&h)?;
    if !matches!(w.control, Control::Button(_)) {
        w.control = Control::Button(Button::default());
    }
    match &mut w.control {
        Control::Button(b) => Some(f(b)),
        _ => None,
    }
}

/// Desenha entre `BeginPaint` e `EndPaint`, com a fonte do controle.
pub fn painting(h: Hwnd, f: impl FnOnce(usize, Rect)) {
    let mut p = core::mem::MaybeUninit::uninit();
    let mut r = Rect::EMPTY;
    // SAFETY: BeginPaint preenche a área; o resto são variáveis locais.
    unsafe {
        let dc = paint::BeginPaint(h, p.as_mut_ptr());
        if dc == 0 {
            return;
        }
        window::GetClientRect(h, &mut r);
        let font = state().windows.get(&h).map_or(0, |w| w.font);
        let old = if font != 0 { gdi::SelectObject(dc, font) } else { 0 };
        f(dc, r);
        if old != 0 {
            gdi::SelectObject(dc, old);
        }
        paint::EndPaint(h, p.as_ptr());
    }
}
fn title(h: Hwnd) -> Vec<u16> {
    state().windows.get(&h).map(|w| w.title.clone()).unwrap_or_default()
}
fn write(dc: usize, text: &[u16], mut r: Rect, flags: u32) {
    // SAFETY: variáveis locais.
    unsafe { text::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut r, flags) };
}
fn fill(dc: usize, r: &Rect, brush: usize) {
    // SAFETY: variável local.
    unsafe { draw::FillRect(dc, r, brush) };
}
/// Pinta com uma cor qualquer.
pub fn color(dc: usize, r: &Rect, rgb: u32) {
    let b = gdi::CreateSolidBrush(bitmap::swap(rgb));
    fill(dc, r, b);
    gdi::DeleteObject(b);
}
fn outline(dc: usize, r: &Rect, rgb: u32) {
    let b = gdi::CreateSolidBrush(bitmap::swap(rgb));
    // SAFETY: idem.
    unsafe { draw::FrameRect(dc, r, b) };
    gdi::DeleteObject(b);
}

/// A marca redonda das opções que se excluem.
fn circle(dc: usize, mark: &Rect, checked: bool) {
    let (pen, white) = (gdi::CreatePen(0, 1, 0x0033_3333), gdi::GetSysColorBrush(5));
    let old = (gdi::SelectObject(dc, pen), gdi::SelectObject(dc, white));
    draw::Ellipse(dc, mark.l, mark.t, mark.r, mark.b);
    if checked {
        gdi::SelectObject(dc, gdi::GetStockObject(4));
        let i = mark.shrink(mark.w() / 4);
        draw::Ellipse(dc, i.l, i.t, i.r, i.b);
    }
    gdi::SelectObject(dc, old.0);
    gdi::SelectObject(dc, old.1);
    gdi::DeleteObject(pen);
}

/// Desenha uma peça de controle, para quem monta os seus próprios.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DrawFrameControl(dc: usize, r: *mut Rect, kind: u32, state: u32) -> i32 {
    const CAPTION: u32 = 1;
    const MENU: u32 = 2;
    const SCROLL: u32 = 3;
    const BUTTON: u32 = 4;
    const PUSH: u32 = 0x10;
    let (off, pressed, checked) = (state & 0x100 != 0, state & 0x200 != 0, state & 0x400 != 0);
    let ink = if off { 0xa0_a0a0 } else { 0x33_3333 };
    // SAFETY: contrato da função.
    let all = unsafe { r.read() }.tame();
    // As marcas são quadradas e ficam no meio.
    let side = all.w().min(all.h());
    let square = Rect::sized((all.l + all.r - side) / 2, (all.t + all.b - side) / 2, side, side);
    let middle = ((all.l + all.r) / 2, (all.t + all.b) / 2);
    let push = || {
        color(dc, &all, if pressed || checked { 0xcc_e4f7 } else { 0xe1_e1e1 });
        outline(dc, &all, if off { 0xcc_cccc } else { 0xad_adad });
    };
    match (kind, state & 0x1f) {
        (SCROLL, 8 | 16) => {
            // O canto que muda o tamanho da janela.
            for i in 0..3 {
                for j in 0..=i {
                    color(dc, &Rect::sized(all.r - 4 - 4 * j, all.b - 12 + 4 * i, 2, 2), 0xa0_a0a0);
                }
            }
        }
        (SCROLL, what) => {
            push();
            // Aqui a ordem é cima, baixo, esquerda e direita.
            scroll::triangle(dc, &all, [1, 3, 0, 2].get(what as usize).copied().unwrap_or(3), ink);
        }
        (CAPTION, what) => {
            push();
            let (x, y) = middle;
            match what {
                0 => (-4..=4).for_each(|i| {
                    color(dc, &Rect::sized(x + i, y + i, 1, 1), ink);
                    color(dc, &Rect::sized(x + i, y - i, 1, 1), ink);
                }),
                1 => color(dc, &Rect::sized(x - 4, y + 3, 9, 1), ink),
                2 => outline(dc, &Rect::sized(x - 4, y - 4, 9, 9), ink),
                3 => {
                    outline(dc, &Rect::sized(x - 2, y - 4, 7, 7), ink);
                    outline(dc, &Rect::sized(x - 4, y - 2, 7, 7), ink);
                }
                _ => write(dc, &[u16::from(b'?')], all, 0x25),
            }
        }
        // Preto sobre branco: é usada como máscara.
        (MENU, what) => {
            color(dc, &all, 0xff_ffff);
            match what {
                1 => _ = tick(dc, square.l + (side - 13) / 2, square.t + (side - 13) / 2, 0),
                2 => {
                    let old = gdi::SelectObject(dc, gdi::GetStockObject(4));
                    let i = square.shrink(side / 3);
                    draw::Ellipse(dc, i.l, i.t, i.r, i.b);
                    gdi::SelectObject(dc, old);
                }
                _ => scroll::triangle(dc, &all, 2, 0),
            }
        }
        (BUTTON, what) if what & PUSH != 0 => push(),
        (BUTTON, 1 | 2 | 4) => circle(dc, &square, checked),
        (BUTTON, what) => {
            color(dc, &square, if pressed { 0xcc_e4f7 } else { 0xff_ffff });
            outline(dc, &square, ink);
            if checked && what & 8 != 0 {
                color(dc, &square.shrink(side / 4), ink);
            } else if checked {
                tick(dc, square.l + (side - 13) / 2, square.t + (side - 13) / 2, 0);
            }
        }
        _ => return 0,
    }
    // DFCS_ADJUSTRECT
    if state & 0x2000 != 0 {
        // SAFETY: idem.
        unsafe { r.write(all.shrink(2)) };
    }
    1
}

/// Mensagens comuns aos controles.
pub fn common(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    match m {
        wm::SETFONT => {
            if let Some(x) = state().windows.get_mut(&h) {
                x.font = w;
            }
            repaint(h);
            0
        }
        wm::GETFONT => state().windows.get(&h).map_or(0, |x| x.font as isize),
        wm::SETTEXT => {
            let r = default::DefWindowProcImpl(h, m, w, l);
            repaint(h);
            r
        }
        wm::ENABLE => {
            repaint(h);
            0
        }
        wm::ERASEBKGND => 1,
        _ => default::DefWindowProcImpl(h, m, w, l),
    }
}

extern "system" fn label(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    const NOTIFY: u32 = 0x100;
    match m {
        wm::PAINT => {
            let kind = style(h) & 0x1f;
            let disabled = style(h) & ws::DISABLED != 0;
            painting(h, |dc, r| {
                let brush = background(h, dc, wm::CTLCOLORSTATIC);
                fill(dc, &r, brush);
                if disabled {
                    gdi::SetTextColor(dc, gdi::GetSysColor(17));
                }
                match kind {
                    // SS_BLACKRECT, GRAYRECT e WHITERECT; e os mesmos só com contorno.
                    4 => color(dc, &r, 0),
                    5 => color(dc, &r, 0x80_8080),
                    6 => color(dc, &r, 0xff_ffff),
                    7..=9 | 0x10..=0x12 => outline(dc, &r, 0xa0_a0a0),
                    // Ícones e imagens.
                    3 | 0xe | 0xf => _ = image(h, dc, r, false, style(h) & 0x200 != 0),
                    _ => {
                        // Esquerda, centro e direita; SS_SIMPLE e SS_LEFTNOWORDWRAP não quebram.
                        let mut flags = match kind {
                            1 => 0x11,
                            2 => 0x12,
                            0xb | 0xc => 0x20,
                            _ => 0x10,
                        };
                        if style(h) & 0x80 != 0 {
                            flags |= 0x800;
                        }
                        if style(h) & 0x200 != 0 {
                            flags = flags & !0x10 | 0x24;
                        }
                        write(dc, &title(h), r, flags);
                    }
                }
            });
            0
        }
        // STM_SETICON, GETICON, SETIMAGE e GETIMAGE
        0x170 => set_image(h, true, w, true),
        0x172 => set_image(h, w == 1, l as usize, true),
        0x171 | 0x173 => state().windows.get(&h).map_or(0, |w| w.image.1 as isize),
        wm::NCHITTEST if style(h) & NOTIFY == 0 => -1,
        wm::LBUTTONDOWN if style(h) & NOTIFY != 0 => {
            notify(h, NOTIFY_CLICK);
            0
        }
        wm::GETDLGCODE => 0x100,
        _ => common(h, m, w, l),
    }
}

/// Troca a imagem de um controle e devolve a anterior. `fit`: ele fica do tamanho dela.
fn set_image(h: Hwnd, icon: bool, image: usize, fit: bool) -> isize {
    const KEEP_SIZE: u32 = 0x40 | 0x200 | 0x800;
    let old = {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return 0 };
        core::mem::replace(&mut w.image, (icon, image)).1
    };
    if fit
        && style(h) & KEEP_SIZE == 0
        && let Some((w, height)) = image_size(icon, image)
    {
        window::SetWindowPos(h, 0, 0, 0, w, height, 0x16);
    }
    repaint(h);
    old as isize
}
fn image_size(icon: bool, image: usize) -> Option<(i32, i32)> {
    if icon { icons::size(image) } else { state().bitmap(image).map(|b| (b.view.w, b.view.h)) }
}
/// Desenha a imagem de um controle, se houver. `center`: no meio da área.
fn image(h: Hwnd, dc: usize, r: Rect, off: bool, center: bool) -> bool {
    let (icon, image) = state().windows.get(&h).map_or((false, 0), |w| w.image);
    let Some((w, height)) = image_size(icon, image) else { return false };
    let (x, y) = if center { (r.l + (r.w() - w) / 2, r.t + (r.h() - height) / 2) } else { (r.l, r.t) };
    let kind = if icon { 3 } else { 4 } | if off { 0x20 } else { 0 };
    draw::DrawStateW(dc, 0, 0, image as isize, 0, x, y, 0, 0, kind) != 0
}

/// Tipos de botão, no estilo.
mod bs {
    pub const DEFAULT: u32 = 1;
    pub const CHECK: u32 = 2;
    pub const AUTO_CHECK: u32 = 3;
    pub const RADIO: u32 = 4;
    pub const THREE_STATE: u32 = 5;
    pub const AUTO_THREE: u32 = 6;
    pub const GROUP: u32 = 7;
    pub const AUTO_RADIO: u32 = 9;
    pub const OWNER_DRAW: u32 = 0xb;
}

/// Um visto, em traços de dois pontos.
pub fn tick(dc: usize, x: i32, y: i32, ink: u32) {
    for (dx, dy) in [(2, 5), (3, 6), (4, 7), (5, 8), (6, 7), (7, 6), (8, 5), (9, 4), (10, 3)] {
        color(dc, &Rect::sized(x + dx, y + dy, 1, 2), ink);
    }
}

fn draw_button(h: Hwnd) {
    let style = style(h);
    let kind = style & 0xf;
    let b = button_mut(h, |b| *b).unwrap_or_default();
    let focused = state().mine().focus == h;
    let disabled = style & ws::DISABLED != 0;
    let text = title(h);
    painting(h, |dc, r| {
        if kind == bs::OWNER_DRAW {
            draw_item(h, dc, r, b.pressed, focused, disabled);
            return;
        }
        // BS_PUSHLIKE: um botão que fica apertado enquanto marcado.
        let is_push = !matches!(kind, 2..=7 | 9) || style & 0x1000 != 0;
        let brush = background(h, dc, if is_push { wm::CTLCOLORBTN } else { wm::CTLCOLORSTATIC });
        if kind != bs::GROUP {
            fill(dc, &r, brush);
        }
        gdi::SetBkMode(dc, 1);
        if disabled {
            gdi::SetTextColor(dc, gdi::GetSysColor(17));
        }
        if is_push {
            let blue = kind == bs::DEFAULT || focused;
            color(dc, &r, if b.pressed || b.checked == 1 { 0xcc_e4f7 } else { 0xe1_e1e1 });
            outline(dc, &r, if blue && !disabled { 0x00_78d7 } else { 0xad_adad });
            if !image(h, dc, r, disabled, true) {
                write(dc, &text, r, if style & 0x2000 != 0 { 0x11 } else { 0x25 });
            }
            if focused {
                // SAFETY: variável local.
                unsafe { draw::DrawFocusRect(dc, &r.shrink(3)) };
            }
            return;
        }
        let (letter, line) = text::look_width(&mut state(), dc);
        if kind == bs::GROUP {
            outline(dc, &Rect { t: r.t + line / 2, ..r }, 0xdc_dcdc);
            if !text.is_empty() {
                let at = Rect::sized(r.l + 8, r.t, text::measure(dc, &text) + letter, line).meet(&r);
                fill(dc, &at, brush);
                write(dc, &text, Rect { l: at.l + letter / 2, ..at }, 0x20);
            }
            return;
        }
        let side = 13;
        let mark = Rect::sized(r.l, r.t + (r.h() - side) / 2, side, side);
        let round = matches!(kind, bs::RADIO | bs::AUTO_RADIO);
        if round {
            circle(dc, &mark, b.checked != 0);
        } else {
            color(dc, &mark, if b.pressed { 0xcc_e4f7 } else { 0xff_ffff });
            outline(dc, &mark, 0x33_3333);
            match b.checked {
                1 => {
                    tick(dc, mark.l, mark.t, 0);
                }
                2 => color(dc, &mark.shrink(3), 0x33_3333),
                _ => {}
            }
        }
        let at = Rect { l: mark.r + 5, ..r };
        write(dc, &text, at, 0x24);
        if focused {
            let wide = text::measure(dc, &text) + 2;
            let around = Rect::sized(at.l - 1, r.t + (r.h() - line) / 2 - 1, wide, line + 2).meet(&r);
            // SAFETY: variável local.
            unsafe { draw::DrawFocusRect(dc, &around) };
        }
    });
}

/// WM_DRAWITEM: a janela que contém o botão o desenha.
fn draw_item(h: Hwnd, dc: usize, r: Rect, pressed: bool, focused: bool, disabled: bool) {
    let id = state().windows.get(&h).map_or(0, |w| w.id);
    let state = u32::from(pressed) | u32::from(disabled) << 2 | u32::from(focused) << 4;
    let item = menu::Drawn { kind: 4, id: id as u32, item: 0, action: 1, state, window: h, dc, area: r, data: 0 };
    send::send(window::GetParent(h), wm::DRAWITEM, id, &raw const item as isize);
}

/// Aplica um clique ao estado do botão e avisa.
fn click(h: Hwnd) {
    let set = |v: u32| send::send(h, 0xf1, v as usize, 0);
    let now = button_mut(h, |b| b.checked).unwrap_or(0);
    match style(h) & 0xf {
        bs::AUTO_CHECK => _ = set(u32::from(now == 0)),
        bs::AUTO_THREE => _ = set((now + 1) % 3),
        bs::AUTO_RADIO => {
            // Desmarca os outros do grupo.
            for other in group(h) {
                send::send(other, 0xf1, usize::from(other == h), 0);
            }
        }
        _ => {}
    }
    notify(h, NOTIFY_CLICK);
}
/// Botões do mesmo grupo: começa no último com WS_GROUP e vai até o próximo.
pub fn group(h: Hwnd) -> Vec<Hwnd> {
    let s = state();
    let Some(p) = s.windows.get(&h).and_then(|w| s.windows.get(&w.parent)) else { return alloc::vec![h] };
    let starts = |c: &Hwnd| s.windows.get(c).is_some_and(|w| w.style & ws::GROUP != 0);
    let at = p.children.iter().position(|&c| c == h).unwrap_or(0);
    let first = p.children[..=at].iter().rposition(starts).unwrap_or(0);
    let end = p.children[at + 1..].iter().position(starts).map_or(p.children.len(), |i| at + 1 + i);
    let is_radio = |c: &&Hwnd| {
        s.windows.get(c).is_some_and(|w| matches!(w.control, Control::Button(_)) && w.style & 0xf == bs::AUTO_RADIO)
    };
    p.children[first..end].iter().filter(is_radio).copied().collect()
}

extern "system" fn button(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    const GET_CHECK: u32 = 0xf0;
    const SET_CHECK: u32 = 0xf1;
    const GET_STATE: u32 = 0xf2;
    const SET_STATE: u32 = 0xf3;
    const SET_STYLE: u32 = 0xf4;
    const CLICK: u32 = 0xf5;
    let press = |on: bool| {
        if button_mut(h, |b| core::mem::replace(&mut b.pressed, on)) != Some(on) {
            repaint(h);
        }
    };
    let kind = style(h) & 0xf;
    match m {
        wm::CREATE => {
            button_mut(h, |_| ());
            0
        }
        wm::PAINT => {
            draw_button(h);
            0
        }
        wm::NCHITTEST if kind == bs::GROUP => -1,
        wm::LBUTTONDOWN | wm::LBUTTONDBLCLK => {
            window::SetFocus(h);
            window::SetCapture(h);
            press(true);
            0
        }
        wm::MOUSEMOVE if window::GetCapture() == h => {
            let mut r = Rect::EMPTY;
            // SAFETY: variável local.
            unsafe { window::GetClientRect(h, &mut r) };
            press(r.contains(low(l), high(l)));
            0
        }
        wm::LBUTTONUP if window::GetCapture() == h => {
            let pressed = button_mut(h, |b| b.pressed) == Some(true);
            press(false);
            window::ReleaseCapture();
            if pressed {
                click(h);
            }
            0
        }
        wm::KEYDOWN if w == vk::SPACE.into() => {
            press(true);
            0
        }
        wm::KEYUP if w == vk::SPACE.into() => {
            if button_mut(h, |b| b.pressed) == Some(true) {
                press(false);
                click(h);
            }
            0
        }
        wm::SETFOCUS | wm::KILLFOCUS => {
            press(false);
            repaint(h);
            0
        }
        wm::GETDLGCODE => match kind {
            0 => 0x2020,
            bs::DEFAULT => 0x2010,
            bs::RADIO | bs::AUTO_RADIO => 0x2040,
            bs::GROUP => 0x100,
            _ => 0x2000,
        },
        0xf7 => set_image(h, w == 1, l as usize, false),
        0xf6 => state().windows.get(&h).map_or(0, |w| w.image.1 as isize),
        GET_CHECK => button_mut(h, |b| b.checked).unwrap_or(0) as isize,
        SET_CHECK => {
            let most = if matches!(kind, bs::THREE_STATE | bs::AUTO_THREE) { 2 } else { 1 };
            let checkable = matches!(kind, bs::CHECK..=bs::AUTO_THREE | bs::AUTO_RADIO);
            if checkable
                && button_mut(h, |b| core::mem::replace(&mut b.checked, (w as u32).min(most))) != Some(w as u32)
            {
                repaint(h);
            }
            0
        }
        GET_STATE => {
            let b = button_mut(h, |b| *b).unwrap_or_default();
            (b.checked | u32::from(b.pressed) << 2) as isize
        }
        SET_STATE => {
            press(w != 0);
            0
        }
        SET_STYLE => {
            if let Some(x) = state().windows.get_mut(&h) {
                x.style = x.style & !0xffff | w as u32 & 0xffff;
            }
            repaint(h);
            0
        }
        CLICK => {
            click(h);
            0
        }
        _ => common(h, m, w, l),
    }
}
