//! `DefWindowProc`: o que uma janela faz com as mensagens que o programa não trata.

use crate::types::*;
use crate::*;

/// SC_KEYMENU.
const KEY_MENU: usize = 0xf100;

fn size_of(h: Hwnd) -> Option<(Rect, u32)> {
    state().windows.get(&h).map(|w| (w.inner, w.style))
}

pub extern "system" fn DefWindowProcImpl(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    match m {
        wm::NCCREATE => {
            // SAFETY: `l` aponta para CREATESTRUCT, com o nome na codificação da janela.
            unsafe {
                let name = (*(l as *const CreateStruct)).name;
                if name != 0 && name >= 0x1_0000 {
                    let ansi = state().windows.get(&h).is_some_and(|w| w.ansi);
                    let text = if ansi { widen(name as *const u8) } else { apoio::wstr(name as *const u16).to_vec() };
                    // O nome de um controle de imagem é o número de um recurso.
                    if text.first() != Some(&0xffff) {
                        window::set_title(h, text);
                    }
                }
            }
            1
        }
        wm::NCCALCSIZE => {
            if l != 0
                && let Some((inner, outer)) = state().windows.get(&h).map(|x| (x.inner, x.outer))
            {
                // SAFETY: `l` começa pelo retângulo da janela, que passa a ser o do conteúdo.
                unsafe {
                    let r = l as *mut Rect;
                    let o = r.read().tame();
                    let f =
                        Rect { l: inner.l - outer.l, t: inner.t - outer.t, r: outer.r - inner.r, b: outer.b - inner.b };
                    r.write(Rect { l: o.l + f.l, t: o.t + f.t, r: o.r - f.r, b: o.b - f.b });
                }
            }
            0
        }
        wm::SETTEXT => {
            // SAFETY: texto em UTF-16; a versão ANSI já o converteu.
            window::set_title(h, unsafe { apoio::wstr(l as *const u16) }.to_vec());
            1
        }
        wm::GETTEXT => {
            let title = state().windows.get(&h).map(|w| w.title.clone()).unwrap_or_default();
            // SAFETY: área com `w` caracteres.
            unsafe { copy(&title, l as *mut u16, w.min(i32::MAX as usize) as i32) as isize }
        }
        wm::GETTEXTLENGTH => state().windows.get(&h).map_or(0, |w| w.title.len() as isize),
        wm::PAINT => {
            let mut p = core::mem::MaybeUninit::uninit();
            // SAFETY: BeginPaint preenche a área.
            unsafe {
                if paint::BeginPaint(h, p.as_mut_ptr()) != 0 {
                    paint::EndPaint(h, p.as_ptr());
                }
            }
            0
        }
        wm::ERASEBKGND => erase(h, w),
        wm::NCPAINT => {
            border(h);
            0
        }
        wm::NCACTIVATE | wm::MOUSEACTIVATE => 1,
        // Um controle pergunta se o programa quer os avisos dele em ANSI (1) ou em UTF-16 (2).
        wm::NOTIFYFORMAT if l == 3 => {
            if state().windows.get(&h).is_some_and(|w| w.ansi) {
                1
            } else {
                2
            }
        }
        wm::CLOSE => {
            window::DestroyWindow(h);
            0
        }
        wm::SYSCOMMAND => {
            match w & 0xfff0 {
                0xf060 => _ = send::send(h, wm::CLOSE, 0, 0),
                0xf020 => _ = window::ShowWindow(h, 6),
                0xf030 => _ = window::ShowWindow(h, 3),
                0xf120 => _ = window::ShowWindow(h, 9),
                KEY_MENU => menu::from_keyboard(h, char::from_u32(l as u32).filter(|&c| c != '\0')),
                _ => {}
            }
            0
        }
        wm::WINDOWPOSCHANGED => {
            // SAFETY: `l` aponta para WINDOWPOS.
            let flags = unsafe { (*(l as *const WindowPos)).flags };
            let Some((inner, style)) = size_of(h) else { return 0 };
            if flags & swp::NOCLIENTMOVE == 0 {
                send::send(h, wm::MOVE, 0, pack(inner.l, inner.t));
            }
            if flags & swp::NOCLIENTSIZE == 0 {
                let (kind, size) = match style {
                    s if s & ws::MINIMIZE != 0 => (1, 0),
                    s if s & ws::MAXIMIZE != 0 => (2, pack(inner.w(), inner.h())),
                    _ => (0, pack(inner.w(), inner.h())),
                };
                send::send(h, wm::SIZE, kind, size);
            }
            0
        }
        wm::ACTIVATE => {
            if w & 0xffff != 0 && size_of(h).is_some_and(|x| x.1 & ws::MINIMIZE == 0) {
                // O programa pode já ter escolhido um controle, ao criar a janela.
                let chosen = {
                    let mut s = state();
                    let f = s.mine().next_focus;
                    if s.is_inside(f, h) { core::mem::take(&mut s.mine().next_focus) } else { h }
                };
                window::SetFocus(chosen);
            }
            0
        }
        wm::NCHITTEST => {
            let (Some(o), Some((inner, _))) = ({ state().screen_area(h) }, size_of(h)) else { return 0 };
            let origin = state().client_origin(h);
            let (x, y) = (low(l), high(l));
            if Rect::sized(origin.x, origin.y, inner.w(), inner.h()).contains(x, y) {
                1
            } else if let Some(bar) = state().bar_under(h, x, y) {
                bar
            } else if o.contains(x, y) {
                let s = state();
                match s.windows.get(&h).filter(|w| w.parent == 0) {
                    Some(w) if w.canvas.contains(x, y) => 5, // HTMENU
                    Some(w) if y < w.canvas.t => 2,          // HTCAPTION
                    _ => 18,                                 // HTBORDER
                }
            } else {
                0
            }
        }
        wm::NCLBUTTONDOWN | wm::NCLBUTTONDBLCLK => {
            let at = Point { x: low(l), y: high(l) };
            match w {
                2 if m == wm::NCLBUTTONDOWN => drag(h),
                5 => menu::from_mouse(h, at),
                6 => scroll::follow(h, 0, at),
                7 => scroll::follow(h, 1, at),
                _ => {}
            }
            0
        }
        // Alt sozinho, ou F10, leva à barra de menus; com uma letra, abre um deles.
        wm::SYSKEYDOWN => {
            const F10: u8 = 0x79;
            let mut s = state();
            s.misc.alone = l >> 30 & 1 == 0 && w == vk::MENU.into() || s.misc.alone && w == vk::MENU.into();
            drop(s);
            if w == F10.into() {
                let shift = misc::GetKeyState(vk::SHIFT.into()) < 0;
                if shift {
                    send::send(h, wm::CONTEXTMENU, h, -1);
                } else {
                    send::send(window::GetAncestor(h, 2), wm::SYSCOMMAND, KEY_MENU, 0);
                }
            }
            0
        }
        wm::KEYUP | wm::SYSKEYUP => {
            const MENU_KEY: u8 = 0x5d;
            let alone = core::mem::take(&mut state().misc.alone);
            if w == MENU_KEY.into() {
                send::send(h, wm::CONTEXTMENU, h, -1);
            } else if w == vk::MENU.into() && alone {
                send::send(window::GetAncestor(h, 2), wm::SYSCOMMAND, KEY_MENU, 0);
            }
            0
        }
        wm::SYSCHAR => {
            if w >= 32 {
                send::send(window::GetAncestor(h, 2), wm::SYSCOMMAND, KEY_MENU, w as isize);
            }
            0
        }
        wm::RBUTTONUP => {
            let o = state().client_origin(h);
            send::send(h, wm::CONTEXTMENU, h, pack(o.x + low(l), o.y + high(l)));
            0
        }
        wm::NCRBUTTONUP => {
            send::send(h, wm::CONTEXTMENU, h, l);
            0
        }
        wm::CONTEXTMENU => {
            let parent = state().windows.get(&h).map_or(0, |w| w.parent);
            if parent != 0 { send::send(parent, m, w, l) } else { 0 }
        }
        wm::SETCURSOR => {
            if low(l) != 1 {
                return 0;
            }
            let cursor = {
                let mut s = state();
                let atom = s.windows.get(&h).map_or(0, |w| w.class);
                s.class(&Name::Number(atom)).map_or(0, |c| c.cursor)
            };
            if cursor != 0 {
                misc::SetCursor(cursor);
            }
            0
        }
        wm::MOUSEWHEEL => {
            let parent = state().windows.get(&h).map_or(0, |w| w.parent);
            if parent != 0 { send::send(parent, m, w, l) } else { 0 }
        }
        wm::SETREDRAW => {
            let mut s = state();
            if let Some(x) = s.windows.get_mut(&h) {
                x.redraw = w != 0;
            }
            if w != 0 {
                s.invalidate(h, None, true, true);
            }
            0
        }
        wm::SETFONT | wm::GETFONT => 0,
        wm::GETICON | wm::SETICON => {
            let mut s = state();
            let Some(x) = s.windows.get_mut(&h) else { return 0 };
            let slot = &mut x.icons[usize::from(w == 1)];
            if m == wm::SETICON { core::mem::replace(slot, l as usize) as isize } else { *slot as isize }
        }
        wm::CTLCOLORMSGBOX..=wm::CTLCOLORSTATIC => {
            let edit = matches!(m, wm::CTLCOLOREDIT | 0x134);
            gdi::SetTextColor(w, 0);
            gdi::SetBkColor(w, if edit { 0xff_ffff } else { bitmap::swap(gdi::FACE) });
            gdi::GetSysColorBrush(if edit { 5 } else { 15 }) as isize
        }
        wm::PRINTCLIENT => 0,
        _ => 0,
    }
}

/// Fundo com o pincel da classe.
fn erase(h: Hwnd, dc: usize) -> isize {
    let (brush, area) = {
        let mut s = state();
        let Some((atom, inner)) = s.windows.get(&h).map(|w| (w.class, w.inner)) else { return 0 };
        let brush = s.class(&Name::Number(atom)).map_or(0, |c| c.background);
        (brush, Rect::sized(0, 0, inner.w(), inner.h()))
    };
    if brush == 0 {
        return 0;
    }
    // SAFETY: variável local.
    unsafe { draw::FillRect(dc, &area, brush) };
    1
}

/// Tudo o que fica em volta do conteúdo: borda, menu e barras de rolagem.
fn border(h: Hwnd) {
    let Some((outer, inner, canvas, top)) =
        state().windows.get(&h).map(|w| (w.outer, w.inner, w.canvas, w.parent == 0))
    else {
        return;
    };
    if inner == canvas {
        return;
    }
    let n = if top { 0 } else { inner.l - outer.l };
    let dc = paint::GetWindowDC(h);
    menu::paint_bar(h, dc);
    scroll::paint_bars(h, dc);
    let all = Rect::sized(0, 0, outer.w(), outer.h());
    let line = gdi::CreateSolidBrush(0x00a0_a0a0);
    let light = gdi::GetSysColorBrush(5);
    for i in 0..n {
        // SAFETY: variável local.
        unsafe { draw::FrameRect(dc, &all.shrink(i), if i == 0 { line } else { light }) };
    }
    paint::ReleaseDC(h, dc);
    gdi::DeleteObject(line);
}

/// Move a janela com o mouse, quando o programa diz que o ponto clicado é a barra de título.
fn drag(h: Hwnd) {
    let Some(start) = kernel::desk() else { return };
    let h = state().root(h);
    let Some(area) = state().screen_area(h) else { return };
    loop {
        let Some(d) = kernel::desk().filter(|d| d[4] & 1 != 0) else { break };
        let (x, y) = (area.l + d[2] - start[2], area.t + d[3] - start[3]);
        window::SetWindowPos(h, 0, x, y, 0, 0, swp::NOSIZE | swp::NOZORDER | swp::NOACTIVATE);
        paint::UpdateWindow(h);
        paint::flush();
        queue::pump();
        misc::pause(10);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    DefWindowProcImpl(h, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcA(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    // A criação lê o texto conforme a janela; o resto passa pela conversão comum.
    if matches!(m, wm::NCCREATE | wm::CREATE) {
        return DefWindowProcImpl(h, m, w, l);
    }
    send::convert(DefWindowProcImpl as extern "system" fn(_, _, _, _) -> _ as usize, false, true, h, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn DefFrameProcW(h: Hwnd, _: Hwnd, m: u32, w: usize, l: isize) -> isize {
    DefWindowProcW(h, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn DefMDIChildProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    DefWindowProcW(h, m, w, l)
}
