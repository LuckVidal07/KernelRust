//! Criação, posição, estado e parentesco das janelas.

use crate::bitmap::Bitmap;
use crate::controls::Control;
use crate::types::*;
use crate::*;
use ntabi::window as k;

pub struct Window {
    pub class: u16,
    pub class_style: u32,
    pub proc: usize,
    pub ansi: bool,
    /// Zero em uma janela principal.
    pub parent: Hwnd,
    pub owner: Hwnd,
    /// Só recebe mensagens, e nunca aparece.
    pub message_only: bool,
    pub style: u32,
    pub ex: u32,
    /// Número de uma filha, ou o menu.
    pub id: usize,
    pub instance: usize,
    pub user: usize,
    pub extra: Vec<u8>,
    pub title: Vec<u16>,
    /// Com e sem a moldura, no conteúdo de quem a contém; ou na tela, nas principais.
    pub outer: Rect,
    pub inner: Rect,
    /// O que o kernel dá a uma principal: o conteúdo, mais o menu e as barras de rolagem. Nas
    /// outras é igual a `outer`.
    pub canvas: Rect,
    /// O programa cuida da moldura toda.
    own_frame: bool,
    /// Barras de rolagem: horizontal e vertical.
    pub bars: [scroll::Bar; 2],
    /// Cópia do menu do sistema, se o programa a pediu.
    /// Imagem de um texto ou botão: se é um ícone, e o handle.
    pub image: (bool, usize),
    pub system_menu: usize,
    pub thread: u32,
    /// Janela do kernel, criada quando esta aparece pela primeira vez.
    pub kernel: u32,
    pub surface: Option<Bitmap>,
    /// Desenhado e ainda não levado à tela.
    pub dirty: Rect,
    pub invalid: Rect,
    pub erase: bool,
    pub border_dirty: bool,
    pub redraw: bool,
    /// Da frente para trás.
    pub children: Vec<Hwnd>,
    /// WM_SIZE e WM_MOVE já foram enviadas uma vez.
    sized: bool,
    /// Volta maximizada ao sair de minimizada.
    was_maximized: bool,
    restored: Rect,
    dying: bool,
    pub font: usize,
    pub control: Control,
    pub props: Vec<(Vec<u16>, usize)>,
    pub own_dc: usize,
    pub icons: [usize; 2],
    pub pointer: i32,
}

/// Altura da barra e largura das bordas que o kernel desenha em volta das principais.
const TITLE: i32 = 28;
const EDGE: i32 = 1;
const MESSAGE_ONLY: Hwnd = -3isize as usize;
const USE_DEFAULT: i32 = i32::MIN;
const NO_PARENT_NOTIFY: u32 = 4;

/// Quanto a moldura ocupa de cada lado.
pub fn frame(style: u32, ex: u32) -> Rect {
    if style & ws::CHILD == 0 {
        // Uma janela comum sempre tem a barra de título, mesmo sem pedir.
        let barred = style & ws::CAPTION == ws::CAPTION || style & ws::POPUP == 0;
        return if barred { Rect { l: EDGE, t: TITLE, r: EDGE, b: EDGE } } else { Rect::EMPTY };
    }
    let mut n = 0;
    if style & (ws::THICKFRAME | ws::DLGFRAME) != 0 && style & ws::CAPTION != ws::BORDER {
        n += 3;
    } else if style & ws::BORDER != 0 {
        n += 1;
    }
    if ex & ws::EX_CLIENTEDGE != 0 {
        n += 2;
    } else if ex & ws::EX_STATICEDGE != 0 {
        n += 1;
    }
    Rect { l: n, t: n, r: n, b: n }
}
fn inside(outer: &Rect, f: &Rect) -> Rect {
    let (l, t) = (outer.l + f.l, outer.t + f.t);
    Rect { l, t, r: (outer.r - f.r).max(l), b: (outer.b - f.b).max(t) }
}
fn around(inner: &Rect, f: &Rect) -> Rect {
    Rect { l: inner.l - f.l, t: inner.t - f.t, r: inner.r + f.r, b: inner.b + f.b }
}

impl Window {
    /// Opções da moldura no kernel.
    fn flags(&self) -> i32 {
        let framed = self.outer != self.canvas;
        let mut f = 0;
        if framed {
            f |= k::FRAME;
        }
        if self.style & ws::THICKFRAME != 0 {
            f |= k::RESIZABLE;
        }
        if self.ex & ws::EX_TOPMOST != 0 {
            f |= k::ABOVE;
        }
        if self.ex & ws::EX_NOACTIVATE != 0 {
            f |= k::PASSIVE;
        }
        f
    }
}

impl State {
    /// Refaz as áreas de dentro a partir da moldura, do menu e das barras de rolagem. Sem
    /// `frame`, a moldura já está certa: é a que o kernel deu.
    pub fn settle(&mut self, h: Hwnd, framed: bool) {
        let Some(w) = self.windows.get_mut(&h) else { return };
        let top = w.parent == 0;
        if w.own_frame {
            (w.canvas, w.inner) = (w.outer, w.outer);
            return;
        }
        let border = frame(w.style, w.ex);
        if framed || !top {
            w.canvas = if top { inside(&w.outer, &border) } else { w.outer };
        }
        let mut c = if top { w.canvas } else { inside(&w.outer, &border) };
        let (menu, width, style) = (if top { w.id } else { 0 }, c.w(), w.style);
        c.t = (c.t + self.bar_height(menu, width)).min(c.b);
        if style & ws::VSCROLL != 0 && c.w() >= scroll::SIZE {
            c.r -= scroll::SIZE;
        }
        if style & ws::HSCROLL != 0 && c.h() >= scroll::SIZE {
            c.b -= scroll::SIZE;
        }
        if let Some(w) = self.windows.get_mut(&h) {
            w.inner = c;
        }
    }
    pub fn is_inside(&self, h: Hwnd, ancestor: Hwnd) -> bool {
        let mut at = h;
        while let Some(w) = self.windows.get(&at) {
            if w.parent == ancestor && ancestor != 0 {
                return true;
            }
            at = w.parent;
        }
        false
    }
    pub fn root(&self, h: Hwnd) -> Hwnd {
        self.in_root(h, false).map_or(0, |r| r.0)
    }
    /// Canto do conteúdo na tela.
    pub fn client_origin(&self, h: Hwnd) -> Point {
        let mut at = Point::default();
        let mut now = h;
        while let Some(w) = self.windows.get(&now) {
            at = Point { x: at.x + w.inner.l, y: at.y + w.inner.t };
            now = w.parent;
        }
        at
    }
    /// Área na tela, com a moldura.
    pub fn screen_area(&self, h: Hwnd) -> Option<Rect> {
        let w = self.windows.get(&h)?;
        let o = self.client_origin(w.parent);
        Some(w.outer.shift(o.x, o.y))
    }
    /// A janela ou alguma que a contém não aceita entrada?
    pub fn is_disabled(&self, h: Hwnd) -> bool {
        let mut at = h;
        while let Some(w) = self.windows.get(&at) {
            if w.style & ws::DISABLED != 0 {
                return true;
            }
            at = w.parent;
        }
        false
    }
    /// Janelas em um ponto do conteúdo de `root`, da mais interna e da frente para fora.
    pub fn under(&self, root: Hwnd, x: i32, y: i32) -> Vec<Hwnd> {
        fn go(s: &State, h: Hwnd, x: i32, y: i32, out: &mut Vec<Hwnd>) {
            let Some(w) = s.windows.get(&h) else { return };
            // O menu e as barras de rolagem não têm filhas.
            let client = Rect::sized(0, 0, w.inner.w(), w.inner.h()).contains(x, y);
            for &c in w.children.iter().filter(|_| client) {
                let Some(k) = s.windows.get(&c) else { continue };
                // O mouse passa direto pelas filhas desativadas.
                if k.style & (ws::VISIBLE | ws::DISABLED) == ws::VISIBLE && k.outer.contains(x, y) {
                    go(s, c, x - k.inner.l, y - k.inner.t, out);
                }
            }
            out.push(h);
        }
        let mut out = Vec::new();
        go(self, root, x, y, &mut out);
        out
    }
}

// ---- criação e fim ----

struct Request {
    ex: u32,
    class: Name,
    name: usize,
    title: Vec<u16>,
    style: u32,
    area: [i32; 4],
    parent: Hwnd,
    menu: usize,
    instance: usize,
    param: usize,
}

fn create(r: Request) -> Hwnd {
    const NO_CLASS: u32 = 1407;
    const NOT_CHILD: u32 = 1406;
    let screen = screen::size();
    let me = thread();
    let (h, proc, ansi, class_name) = {
        let mut s = state();
        let Some(c) = s.class(&r.class).cloned() else { return fail(NO_CLASS) as usize };
        let child = r.style & ws::CHILD != 0;
        let message_only = r.parent == MESSAGE_ONLY || s.windows.get(&r.parent).is_some_and(|p| p.message_only);
        if child && !message_only && !s.windows.contains_key(&r.parent) {
            return fail(if r.parent == 0 { NOT_CHILD } else { INVALID_WINDOW }) as usize;
        }
        let parent = if child && !message_only { r.parent } else { 0 };
        let owner = if child || message_only { 0 } else { s.root(r.parent) };
        let mut style = r.style;
        if !child {
            style |= ws::CLIPSIBLINGS;
            if style & ws::POPUP == 0 {
                style |= ws::CAPTION;
            }
        }
        let [mut x, mut y, mut w, mut height] = r.area;
        if x == USE_DEFAULT || w == USE_DEFAULT {
            let step = if child { 0 } else { (s.last % 8) as i32 * 26 };
            if w == USE_DEFAULT {
                (w, height) = if child { (0, 0) } else { (screen.w() * 3 / 4, screen.h() * 3 / 4) };
            }
            if x == USE_DEFAULT {
                (x, y) = if child { (0, 0) } else { (40 + step, 40 + step) };
            }
        }
        let outer = Rect::sized(x, y, w.max(0), height.max(0));
        let h = s.handle();
        s.windows.insert(
            h,
            Window {
                class: c.atom,
                class_style: c.style,
                proc: c.proc,
                ansi: c.ansi,
                parent,
                owner,
                message_only,
                style: style & !ws::VISIBLE,
                ex: r.ex,
                id: r.menu,
                instance: r.instance,
                user: 0,
                extra: alloc::vec![0; c.window_extra as usize],
                title: Vec::new(),
                outer,
                inner: outer,
                canvas: outer,
                own_frame: false,
                bars: [scroll::Bar::WINDOW; 2],
                system_menu: 0,
                image: (false, 0),
                thread: me,
                kernel: 0,
                surface: None,
                dirty: Rect::EMPTY,
                invalid: Rect::EMPTY,
                erase: false,
                border_dirty: false,
                redraw: true,
                children: Vec::new(),
                sized: false,
                was_maximized: false,
                restored: outer,
                dying: false,
                font: 0,
                control: Control::None,
                props: Vec::new(),
                own_dc: 0,
                icons: [0; 2],
                pointer: -1,
            },
        );
        s.settle(h, true);
        s.mine();
        if parent == 0 {
            s.tops.insert(0, h);
        } else if let Some(p) = s.windows.get_mut(&parent) {
            // Uma filha nova fica atrás das irmãs.
            p.children.push(h);
        }
        (h, c.proc, c.ansi, c.name)
    };
    let style = r.style;
    let class_menu = state().class(&r.class).map_or(0, |c| c.menu);
    if style & ws::CHILD == 0 && r.menu == 0 && class_menu != 0 {
        let menu = menu::from_class(r.instance, class_menu, ansi);
        let mut s = state();
        if let Some(w) = s.windows.get_mut(&h) {
            w.id = menu;
        }
        s.settle(h, true);
    }
    if style & ws::CHILD == 0 {
        let mut limits = min_max(&screen);
        send::send(h, wm::GETMINMAXINFO, 0, limits.as_mut_ptr() as isize);
    }
    // Os textos vão na codificação da janela.
    let (wide_name, wide_class) = (ended(&r.title), ended(&class_name));
    let (ansi_name, ansi_class) = (narrow_ended(&r.title), narrow_ended(&class_name));
    let mut info = CreateStruct {
        param: r.param,
        instance: r.instance,
        menu: r.menu,
        parent: r.parent,
        h: 0,
        w: 0,
        y: 0,
        x: 0,
        style,
        name: match r.name {
            0 => 0,
            _ if ansi => ansi_name.as_ptr() as usize,
            _ => wide_name.as_ptr() as usize,
        },
        class: if ansi { ansi_class.as_ptr() as usize } else { wide_class.as_ptr() as usize },
        ex: r.ex,
    };
    let area = state().windows.get(&h).map_or(Rect::EMPTY, |w| w.outer);
    (info.x, info.y, info.w, info.h) = (area.l, area.t, area.w(), area.h());
    let info_at = &raw const info as isize;
    let current = || state().windows.get(&h).map(|w| w.proc).unwrap_or(proc);
    if send::call(current(), h, wm::NCCREATE, 0, info_at) == 0 {
        finish(h);
        return 0;
    }
    frame_from_program(h);
    if send::call(current(), h, wm::CREATE, 0, info_at) == -1 {
        DestroyWindow(h);
        return 0;
    }
    if !state().windows.contains_key(&h) {
        return 0;
    }
    if style & ws::CHILD != 0 {
        report_size(h);
        if r.ex & NO_PARENT_NOTIFY == 0 {
            send::send(r.parent, wm::PARENTNOTIFY, wm::CREATE as usize | (r.menu & 0xffff) << 16, h as isize);
        }
    }
    if style & ws::VISIBLE != 0 {
        let how = if style & ws::MAXIMIZE != 0 {
            3
        } else if style & ws::MINIMIZE != 0 {
            2
        } else {
            5
        };
        ShowWindow(h, how);
    }
    if state().windows.contains_key(&h) { h } else { 0 }
}

/// MINMAXINFO com os limites comuns.
fn min_max(screen: &Rect) -> [Point; 5] {
    let p = |x, y| Point { x, y };
    [p(0, 0), p(screen.w(), screen.h()), p(0, 0), p(120, TITLE + EDGE), p(screen.w() * 2, screen.h() * 2)]
}

/// Pergunta ao programa se ele usa a janela toda (WM_NCCALCSIZE), sem a nossa moldura.
fn frame_from_program(h: Hwnd) {
    let Some((outer, parent)) = state().windows.get(&h).map(|w| (w.outer, w.parent)) else { return };
    if parent != 0 {
        return;
    }
    {
        let mut s = state();
        if let Some(w) = s.windows.get_mut(&h) {
            w.own_frame = false;
        }
        s.settle(h, true);
    }
    // NCCALCSIZE_PARAMS: três retângulos e um ponteiro para WINDOWPOS.
    let mut position =
        WindowPos { hwnd: h, x: outer.l, y: outer.t, w: outer.w(), h: outer.h(), ..WindowPos::default() };
    let mut params = ([outer; 3], &raw mut position);
    send::send(h, wm::NCCALCSIZE, 1, &raw mut params as isize);
    let wanted = params.0[0];
    if let Some(w) = state().windows.get_mut(&h)
        && wanted == outer
        && w.inner != outer
    {
        (w.inner, w.canvas) = (outer, outer);
        w.own_frame = true;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateWindowExW(
    ex: u32,
    class: *const u16,
    name: *const u16,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: Hwnd,
    menu: usize,
    instance: usize,
    param: usize,
) -> Hwnd {
    // SAFETY: contrato da função.
    let (class, title) = unsafe { (Name::wide(class), text_or_number(name)) };
    create(Request { ex, class, name: name.addr(), title, style, area: [x, y, w, h], parent, menu, instance, param })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateWindowExA(
    ex: u32,
    class: *const u8,
    name: *const u8,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: Hwnd,
    menu: usize,
    instance: usize,
    param: usize,
) -> Hwnd {
    // SAFETY: idem.
    let (class, title) = unsafe {
        let title = if name.addr() < 0x1_0000 { Vec::new() } else { widen(name) };
        (Name::narrow(class), title)
    };
    create(Request { ex, class, name: name.addr(), title, style, area: [x, y, w, h], parent, menu, instance, param })
}
/// O nome de um controle de imagem pode ser o número de um recurso.
unsafe fn text_or_number(p: *const u16) -> Vec<u16> {
    // SAFETY: contrato das funções que chamam esta.
    match unsafe { Name::wide(p) } {
        Name::Text(t) if t.first() != Some(&0xffff) => t,
        _ => Vec::new(),
    }
}

/// Tira a janela de todas as listas.
fn finish(h: Hwnd) {
    let mut s = state();
    let Some(w) = s.windows.remove(&h) else { return };
    if w.parent == 0 {
        s.destroy_menu(w.id);
    }
    s.destroy_menu(w.system_menu);
    s.tops.retain(|&t| t != h);
    if let Some(p) = s.windows.get_mut(&w.parent) {
        p.children.retain(|&c| c != h);
    }
    s.objects.remove(&w.own_dc);
    if w.kernel != 0 {
        kernel::destroy(w.kernel);
    }
    s.misc.raw_devices.retain(|d| d.2 != h);
    let q = s.queue(w.thread);
    q.posted.retain(|m| m.hwnd != h);
    q.input.retain(|m| m.msg.hwnd != h);
    q.timers.retain(|t| t.hwnd != h);
    for slot in [&mut q.focus, &mut q.next_focus, &mut q.active, &mut q.capture, &mut q.track] {
        if *slot == h {
            *slot = 0;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyWindow(h: Hwnd) -> i32 {
    let (owned, parent, notify) = {
        let mut s = state();
        let me = thread();
        let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) };
        if w.thread != me {
            return fail(5); // ERROR_ACCESS_DENIED
        }
        if core::mem::replace(&mut w.dying, true) {
            return 1;
        }
        let (parent, notify) = (w.parent, w.ex & NO_PARENT_NOTIFY == 0 && w.parent != 0);
        let id = w.id & 0xffff;
        let owned: Vec<Hwnd> = s.windows.iter().filter(|(_, w)| w.owner == h).map(|(h, _)| *h).collect();
        (owned, parent, notify.then_some(id))
    };
    if let Some(id) = notify {
        send::send(parent, wm::PARENTNOTIFY, wm::DESTROY as usize | id << 16, h as isize);
    }
    owned.into_iter().for_each(|o| _ = DestroyWindow(o));
    if parent != 0 {
        ShowWindow(h, 0);
    }
    destroy_messages(h);
    end(h);
    1
}
/// WM_DESTROY, primeiro na de fora e depois nas de dentro.
fn destroy_messages(h: Hwnd) {
    send::send(h, wm::DESTROY, 0, 0);
    let children = state().windows.get(&h).map(|w| w.children.clone()).unwrap_or_default();
    children.into_iter().for_each(destroy_messages);
}
fn end(h: Hwnd) {
    let children = state().windows.get(&h).map(|w| w.children.clone()).unwrap_or_default();
    children.into_iter().for_each(end);
    send::send(h, wm::NCDESTROY, 0, 0);
    finish(h);
}

// ---- posição e estado ----

/// Primeiras WM_SIZE e WM_MOVE.
fn report_size(h: Hwnd) {
    let Some((size, at)) = state().windows.get_mut(&h).filter(|w| !w.sized).map(|w| {
        w.sized = true;
        (pack(w.inner.w(), w.inner.h()), pack(w.inner.l, w.inner.t))
    }) else {
        return;
    };
    send::send(h, wm::SIZE, 0, size);
    send::send(h, wm::MOVE, 0, at);
}

/// Avisa do que mudou entre duas posições.
fn report(h: Hwnd, before: (Rect, Rect), extra: u32, force_size: bool) {
    let Some((outer, inner)) = state().windows.get(&h).map(|w| (w.outer, w.inner)) else { return };
    let (old, old_inner) = before;
    let moved = (old_inner.l, old_inner.t) != (inner.l, inner.t);
    let resized = (old_inner.w(), old_inner.h()) != (inner.w(), inner.h());
    let mut flags = extra;
    let mut set = |no: bool, f: u32| flags |= if no { f } else { 0 };
    set(!moved, swp::NOCLIENTMOVE);
    set(!resized && !force_size, swp::NOCLIENTSIZE);
    set((old.l, old.t) == (outer.l, outer.t), swp::NOMOVE);
    set((old.w(), old.h()) == (outer.w(), outer.h()), swp::NOSIZE);
    let p = WindowPos { hwnd: h, after: 0, x: outer.l, y: outer.t, w: outer.w(), h: outer.h(), flags };
    send::send(h, wm::WINDOWPOSCHANGED, 0, &raw const p as isize);
}

/// Iguala o que se sabe aqui de uma janela principal ao que o kernel mostra.
pub fn sync(h: Hwnd) {
    let (before, resized, shown) = {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h).filter(|w| w.kernel != 0) else { return };
        let Some(i) = kernel::info(w.kernel) else { return };
        let before = (w.outer, w.inner);
        let style = w.style;
        w.style &= !(ws::MINIMIZE | ws::MAXIMIZE);
        match i[8] {
            k::MINIMIZED => w.style |= ws::MINIMIZE,
            k::MAXIMIZED => w.style |= ws::MAXIMIZE,
            _ => {}
        }
        w.canvas = Rect::sized(i[0], i[1], i[2], i[3]);
        w.outer = Rect::sized(i[4], i[5], i[6], i[7]);
        if i[8] == k::NORMAL {
            w.restored = w.outer;
        }
        s.settle(h, false);
        let Some(w) = s.windows.get_mut(&h) else { return };
        if w.style & ws::MINIMIZE == 0 {
            w.was_maximized = w.style & ws::MAXIMIZE != 0;
        }
        let first = !core::mem::replace(&mut w.sized, true);
        let resized = (before.1.w(), before.1.h()) != (w.inner.w(), w.inner.h()) || first;
        let shown = style != w.style || first;
        if resized {
            s.invalidate(h, None, true, true);
        }
        (before, resized, shown)
    };
    if resized || shown || state().windows.get(&h).is_some_and(|w| (w.outer, w.inner) != before) {
        report(h, before, swp::NOZORDER | swp::NOACTIVATE, resized || shown);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32 {
    const TOPMOST: Hwnd = usize::MAX;
    const NOT_TOPMOST: Hwnd = usize::MAX - 1;
    let Some((outer, parent)) = state().windows.get(&h).map(|w| (w.outer, w.parent)) else {
        return fail(INVALID_WINDOW);
    };
    let mut p = WindowPos { hwnd: h, after, x: sane(x), y: sane(y), w: sane(w).max(0), h: sane(height).max(0), flags };
    if flags & swp::NOMOVE != 0 {
        (p.x, p.y) = (outer.l, outer.t);
    }
    if flags & swp::NOSIZE != 0 {
        (p.w, p.h) = (outer.w(), outer.h());
    }
    send::send(h, wm::WINDOWPOSCHANGING, 0, &raw mut p as isize);
    let flags = p.flags;
    let area = Rect::sized(p.x, p.y, p.w, p.h);
    // Um tamanho novo também refaz a moldura, que pode ter mudado de estilo antes.
    let reframe = flags & swp::FRAMECHANGED != 0 || (p.w, p.h) != (outer.w(), outer.h());
    let mut on_kernel = false;
    let before = {
        let mut s = state();
        let Some(x) = s.windows.get_mut(&h) else { return 0 };
        let before = (x.outer, x.inner);
        if flags & swp::NOZORDER == 0 && parent == 0 {
            match p.after {
                TOPMOST => x.ex |= ws::EX_TOPMOST,
                NOT_TOPMOST => x.ex &= !ws::EX_TOPMOST,
                _ => {}
            }
        }
        // Quem desenha a própria moldura continua sem a nossa.
        x.own_frame &= !reframe;
        let changed = area != x.outer || reframe;
        if changed {
            if parent != 0 {
                s.uncover(h);
            }
            let Some(x) = s.windows.get_mut(&h) else { return 0 };
            x.outer = area;
            if x.style & (ws::MINIMIZE | ws::MAXIMIZE) == 0 {
                x.restored = area;
            }
            s.settle(h, true);
        }
        if parent != 0 && flags & swp::NOZORDER == 0 {
            s.reorder(h, p.after);
        }
        before
    };
    if reframe {
        frame_from_program(h);
    }
    {
        let mut s = state();
        let Some(x) = s.windows.get_mut(&h) else { return 0 };
        let (outer, inner, id, f) = (x.outer, x.canvas, x.kernel, x.flags());
        if id != 0 {
            on_kernel = true;
            if reframe || flags & swp::NOZORDER == 0 {
                kernel::change(id, k::SET_STYLE, [f, 0, 0, 0]);
            }
            if (outer, x.inner) != before {
                kernel::change(id, k::SET_AREA, [inner.l, inner.t, inner.w(), inner.h()]);
                // O kernel pode ter ajustado o pedido.
                if let Some(i) = kernel::info(id) {
                    x.canvas = Rect::sized(i[0], i[1], i[2], i[3]);
                    x.outer = Rect::sized(i[4], i[5], i[6], i[7]);
                    s.settle(h, false);
                }
            }
        }
        let Some(x) = s.windows.get_mut(&h) else { return 0 };
        let resized = (before.1.w(), before.1.h()) != (x.inner.w(), x.inner.h());
        let moved = before.0 != x.outer;
        if (resized || flags & swp::FRAMECHANGED != 0 || moved && parent != 0) && flags & swp::NOREDRAW == 0 {
            s.invalidate(h, None, true, true);
            s.uncover(h);
        }
    }
    if flags & (swp::NOMOVE | swp::NOSIZE | swp::FRAMECHANGED) != swp::NOMOVE | swp::NOSIZE {
        report(h, before, flags, false);
    }
    if flags & swp::SHOWWINDOW != 0 {
        ShowWindow(h, if flags & swp::NOACTIVATE != 0 { 8 } else { 5 });
    } else if flags & swp::HIDEWINDOW != 0 {
        ShowWindow(h, 0);
    } else if on_kernel && flags & (swp::NOACTIVATE | swp::NOZORDER) == 0 {
        SetForegroundWindow(h);
    }
    1
}

impl State {
    /// Muda a ordem de uma filha: na frente de todas, atrás de todas ou logo atrás de outra.
    fn reorder(&mut self, h: Hwnd, after: Hwnd) {
        let Some(parent) = self.windows.get(&h).map(|w| w.parent) else { return };
        let Some(p) = self.windows.get_mut(&parent) else { return };
        let Some(i) = p.children.iter().position(|&c| c == h) else { return };
        p.children.remove(i);
        let to = match after {
            1 => p.children.len(),
            a => p.children.iter().position(|&c| c == a).map_or(0, |i| i + 1),
        };
        p.children.insert(to, h);
        if to != i {
            self.invalidate(h, None, true, true);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn MoveWindow(h: Hwnd, x: i32, y: i32, w: i32, height: i32, redraw: i32) -> i32 {
    let quiet = if redraw != 0 { 0 } else { swp::NOREDRAW };
    SetWindowPos(h, 0, x, y, w, height, swp::NOZORDER | swp::NOACTIVATE | quiet)
}
#[unsafe(no_mangle)]
pub extern "system" fn BringWindowToTop(h: Hwnd) -> i32 {
    SetWindowPos(h, 0, 0, 0, 0, 0, swp::NOMOVE | swp::NOSIZE)
}

/// Mudanças de várias janelas de uma vez: aqui, cada uma na hora.
#[unsafe(no_mangle)]
pub extern "system" fn BeginDeferWindowPos(_: i32) -> usize {
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn DeferWindowPos(
    d: usize,
    h: Hwnd,
    after: Hwnd,
    x: i32,
    y: i32,
    w: i32,
    height: i32,
    flags: u32,
) -> usize {
    SetWindowPos(h, after, x, y, w, height, flags);
    d
}
#[unsafe(no_mangle)]
pub extern "system" fn EndDeferWindowPos(_: usize) -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn ShowWindow(h: Hwnd, how: i32) -> i32 {
    let Some((style, parent, maximize_again, hidden_owner)) =
        state().windows.get(&h).map(|w| (w.style, w.parent, w.was_maximized, w.message_only))
    else {
        return fail(INVALID_WINDOW);
    };
    let was = style & ws::VISIBLE != 0;
    let show = how != 0;
    if was != show {
        send::send(h, wm::SHOWWINDOW, show.into(), 0);
    } else if !show {
        return 0;
    }
    if parent != 0 || hidden_owner {
        let mut s = state();
        if was != show {
            if !show {
                s.uncover(h);
            }
            if let Some(w) = s.windows.get_mut(&h) {
                w.style ^= ws::VISIBLE;
            }
            if show {
                s.invalidate(h, None, true, true);
            }
        }
        let lost = !show
            && (s.mine().focus == h || {
                let f = s.mine().focus;
                s.is_inside(f, h)
            });
        drop(s);
        if lost {
            input_focus(parent);
        }
        return was.into();
    }
    let activate = !matches!(how, 4 | 7 | 8) && state().windows.get(&h).is_some_and(|w| w.ex & ws::EX_NOACTIVATE == 0);
    let target = match how {
        0 => k::HIDDEN,
        2 | 6 | 7 => k::MINIMIZED,
        3 => k::MAXIMIZED,
        9 if style & ws::MINIMIZE != 0 && maximize_again => k::MAXIMIZED,
        // SW_SHOW não tira a janela do estado em que está.
        5 | 8 if style & ws::MAXIMIZE != 0 => k::MAXIMIZED,
        5 | 8 if style & ws::MINIMIZE != 0 => k::MINIMIZED,
        _ => k::NORMAL,
    };
    let ok = {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return was.into() };
        if show {
            w.style |= ws::VISIBLE
        } else {
            w.style &= !ws::VISIBLE
        }
        if w.kernel == 0 && show {
            let r = w.canvas;
            let flags = w.flags() | if activate { k::ACTIVATE } else { 0 };
            let area = [r.l, r.t, r.w().max(1), r.h().max(1)];
            // Nasce no tamanho comum e só depois é maximizada, para ter para onde voltar.
            w.kernel = kernel::create(area, flags, k::NORMAL, &w.title).unwrap_or(0);
            if target != k::NORMAL && w.kernel != 0 {
                kernel::change(w.kernel, k::SET_SHOW, [target, activate.into(), 0, 0]);
            }
            let id = w.kernel;
            s.invalidate(h, None, true, true);
            id != 0
        } else if w.kernel != 0 {
            let id = w.kernel;
            if show && !was {
                s.invalidate(h, None, true, true);
            }
            kernel::change(id, k::SET_SHOW, [target, activate.into(), 0, 0])
        } else {
            true
        }
    };
    if show && !ok {
        // Sem tela, ou janelas demais: o programa segue, com a janela invisível.
        report_size(h);
        return was.into();
    }
    if show {
        sync(h);
    }
    // Ativação e o que mais o kernel tenha a contar.
    queue::pump();
    was.into()
}
#[unsafe(no_mangle)]
pub extern "system" fn ShowWindowAsync(h: Hwnd, how: i32) -> i32 {
    ShowWindow(h, how)
}
#[unsafe(no_mangle)]
pub extern "system" fn CloseWindow(h: Hwnd) -> i32 {
    ShowWindow(h, 6);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn OpenIcon(h: Hwnd) -> i32 {
    ShowWindow(h, 9);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn ShowOwnedPopups(h: Hwnd, show: i32) -> i32 {
    let list: Vec<Hwnd> = state().windows.iter().filter(|(_, w)| w.owner == h).map(|(h, _)| *h).collect();
    list.into_iter().for_each(|o| _ = ShowWindow(o, if show != 0 { 8 } else { 0 }));
    1
}
/// WINDOWPLACEMENT: tamanho, opções, estado, dois pontos e a posição comum.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowPlacement(h: Hwnd, out: *mut [i32; 11]) -> i32 {
    let s = state();
    let Some(w) = s.windows.get(&h) else { return fail(INVALID_WINDOW) };
    let show = match w.style {
        s if s & ws::MINIMIZE != 0 => 2,
        s if s & ws::MAXIMIZE != 0 => 3,
        _ => 1,
    };
    let r = w.restored;
    // SAFETY: contrato da função.
    unsafe { out.write([44, 0, show, -1, -1, -1, -1, r.l, r.t, r.r, r.b]) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetWindowPlacement(h: Hwnd, p: *const [i32; 11]) -> i32 {
    // SAFETY: idem.
    let p = unsafe { p.read() };
    let r = Rect::new(p[7], p[8], p[9], p[10]);
    SetWindowPos(h, 0, r.l, r.t, r.w(), r.h(), swp::NOZORDER | swp::NOACTIVATE);
    ShowWindow(h, p[2]);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn EnableWindow(h: Hwnd, on: i32) -> i32 {
    let was = {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) };
        let was = w.style & ws::DISABLED != 0;
        if was == (on == 0) {
            return was.into();
        }
        w.style ^= ws::DISABLED;
        if w.parent != 0 {
            s.invalidate(h, None, true, true);
        }
        was
    };
    if on == 0 {
        let inside = {
            let mut s = state();
            let f = s.mine().focus;
            f == h || s.is_inside(f, h)
        };
        if inside {
            input_focus(0);
        }
    }
    send::send(h, wm::ENABLE, on as usize, 0);
    was.into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowEnabled(h: Hwnd) -> i32 {
    state().windows.get(&h).is_some_and(|w| w.style & ws::DISABLED == 0).into()
}

// ---- foco ----

/// Passa o teclado a uma janela da thread, avisando as duas.
fn input_focus(h: Hwnd) -> Hwnd {
    let old = {
        let mut s = state();
        core::mem::replace(&mut s.mine().focus, h)
    };
    if old != h {
        if old != 0 {
            send::send(old, wm::KILLFOCUS, h, 0);
        }
        if h != 0 && state().mine().focus == h {
            send::send(h, wm::SETFOCUS, old, 0);
        }
    }
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn SetFocus(h: Hwnd) -> Hwnd {
    if h == 0 {
        return input_focus(0);
    }
    let (root, disabled, active) = {
        let mut s = state();
        if !s.windows.contains_key(&h) {
            return fail(INVALID_WINDOW) as usize;
        }
        (s.root(h), s.is_disabled(h), s.mine().active)
    };
    if disabled {
        return 0;
    }
    if active != root {
        let unborn = state().windows.get(&root).is_some_and(|w| w.kernel == 0 && w.thread == thread());
        if unborn {
            // Ainda não apareceu: o foco já fica escolhido para quando aparecer.
            state().mine().next_focus = h;
            return 0;
        }
        SetForegroundWindow(root);
        // O kernel recusa se o teclado está com outro programa.
        if state().mine().active != root {
            return 0;
        }
    }
    input_focus(h)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFocus() -> Hwnd {
    state().mine().focus
}
#[unsafe(no_mangle)]
pub extern "system" fn GetActiveWindow() -> Hwnd {
    state().mine().active
}
#[unsafe(no_mangle)]
pub extern "system" fn SetActiveWindow(h: Hwnd) -> Hwnd {
    let old = GetActiveWindow();
    SetForegroundWindow(h);
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn GetForegroundWindow() -> Hwnd {
    let Some(d) = kernel::desk().filter(|d| d[6] != 0) else { return 0 };
    let s = state();
    s.windows.iter().find(|(_, w)| w.kernel == d[6] as u32).map_or(0, |(h, _)| *h)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetForegroundWindow(h: Hwnd) -> i32 {
    let Some(id) = ({
        let s = state();
        let root = s.root(h);
        s.windows.get(&root).filter(|w| w.style & ws::VISIBLE != 0).map(|w| w.kernel)
    }) else {
        return 0;
    };
    if id == 0 || !kernel::change(id, k::SET_ACTIVE, [0; 4]) {
        return 0;
    }
    queue::pump();
    (GetForegroundWindow() != 0).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThisWindow(h: Hwnd, _: i32) {
    SetForegroundWindow(h);
}
#[unsafe(no_mangle)]
pub extern "system" fn SetCapture(h: Hwnd) -> Hwnd {
    let old = core::mem::replace(&mut state().mine().capture, h);
    if old != 0 && old != h {
        send::send(old, wm::CAPTURECHANGED, 0, h as isize);
    }
    old
}
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseCapture() -> i32 {
    SetCapture(0);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetCapture() -> Hwnd {
    state().mine().capture
}

// ---- consultas ----

#[unsafe(no_mangle)]
pub extern "system" fn IsWindow(h: Hwnd) -> i32 {
    state().windows.contains_key(&h).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowUnicode(h: Hwnd) -> i32 {
    state().windows.get(&h).is_some_and(|w| !w.ansi).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowVisible(h: Hwnd) -> i32 {
    state().is_visible(h).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsIconic(h: Hwnd) -> i32 {
    state().windows.get(&h).is_some_and(|w| w.style & ws::MINIMIZE != 0).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsZoomed(h: Hwnd) -> i32 {
    state().windows.get(&h).is_some_and(|w| w.style & ws::MAXIMIZE != 0).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn IsChild(parent: Hwnd, h: Hwnd) -> i32 {
    state().is_inside(h, parent).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetClientRect(h: Hwnd, out: *mut Rect) -> i32 {
    let s = state();
    let r = match s.windows.get(&h) {
        Some(w) if w.style & ws::MINIMIZE != 0 && w.parent == 0 => Rect::EMPTY,
        Some(w) => Rect::sized(0, 0, w.inner.w(), w.inner.h()),
        None if h == misc::DESKTOP => screen::size(),
        None => return fail(INVALID_WINDOW),
    };
    // SAFETY: contrato da função.
    unsafe { out.write(r) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowRect(h: Hwnd, out: *mut Rect) -> i32 {
    let area = state().screen_area(h);
    let Some(r) = area.or_else(|| (h == misc::DESKTOP).then(screen::size)) else { return fail(INVALID_WINDOW) };
    // SAFETY: idem.
    unsafe { out.write(r) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AdjustWindowRectEx(r: *mut Rect, style: u32, menu: i32, ex: u32) -> i32 {
    let mut f = frame(style, ex);
    if menu != 0 && style & ws::CHILD == 0 {
        f.t += menu::BAR;
    }
    // SAFETY: idem.
    unsafe { r.write(around(&r.read().tame(), &f)) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AdjustWindowRect(r: *mut Rect, style: u32, menu: i32) -> i32 {
    // SAFETY: idem.
    unsafe { AdjustWindowRectEx(r, style, menu, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AdjustWindowRectExForDpi(r: *mut Rect, style: u32, menu: i32, ex: u32, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { AdjustWindowRectEx(r, style, menu, ex) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MapWindowPoints(from: Hwnd, to: Hwnd, p: *mut Point, n: u32) -> i32 {
    let (a, b) = {
        let s = state();
        (s.client_origin(from), s.client_origin(to))
    };
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    for i in 0..n as usize {
        // SAFETY: contrato da função.
        unsafe {
            let q = p.add(i).read();
            p.add(i).write(Point { x: sane(q.x) + dx, y: sane(q.y) + dy });
        }
    }
    pack(dx, dy) as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ClientToScreen(h: Hwnd, p: *mut Point) -> i32 {
    // SAFETY: idem.
    unsafe { MapWindowPoints(h, 0, p, 1) };
    IsWindow(h)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ScreenToClient(h: Hwnd, p: *mut Point) -> i32 {
    // SAFETY: idem.
    unsafe { MapWindowPoints(0, h, p, 1) };
    IsWindow(h)
}
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromPoint(p: Point) -> Hwnd {
    let s = state();
    let found =
        s.tops.iter().find(|&&t| s.is_visible(t) && s.windows.get(&t).is_some_and(|w| w.outer.contains(p.x, p.y)));
    let Some(&top) = found else { return 0 };
    let o = s.client_origin(top);
    s.under(top, p.x - o.x, p.y - o.y).first().copied().unwrap_or(top)
}
#[unsafe(no_mangle)]
pub extern "system" fn ChildWindowFromPointEx(h: Hwnd, p: Point, flags: u32) -> Hwnd {
    let s = state();
    let Some(w) = s.windows.get(&h) else { return 0 };
    let skip =
        |c: &Window| flags & 1 != 0 && c.style & ws::VISIBLE == 0 || flags & 2 != 0 && c.style & ws::DISABLED != 0;
    let hit = |c: &&Hwnd| s.windows.get(c).is_some_and(|x| x.outer.contains(p.x, p.y) && !skip(x));
    w.children.iter().find(hit).copied().unwrap_or(if p.x >= 0 && p.x < w.inner.w() && p.y >= 0 && p.y < w.inner.h() {
        h
    } else {
        0
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn ChildWindowFromPoint(h: Hwnd, p: Point) -> Hwnd {
    ChildWindowFromPointEx(h, p, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetParent(h: Hwnd) -> Hwnd {
    state().windows.get(&h).map_or(0, |w| if w.parent != 0 { w.parent } else { w.owner })
}
#[unsafe(no_mangle)]
pub extern "system" fn GetAncestor(h: Hwnd, which: u32) -> Hwnd {
    let s = state();
    match which {
        1 => s.windows.get(&h).map_or(0, |w| if w.parent != 0 { w.parent } else { misc::DESKTOP }),
        2 => s.root(h),
        _ => {
            let mut at = s.root(h);
            while let Some(w) = s.windows.get(&at).filter(|w| w.owner != 0) {
                at = w.owner;
            }
            at
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetParent(h: Hwnd, new: Hwnd) -> Hwnd {
    let mut s = state();
    let new = if new == misc::DESKTOP { 0 } else { new };
    if new != 0 && (!s.windows.contains_key(&new) || new == h || s.is_inside(new, h)) {
        return fail(INVALID_PARAMETER) as usize;
    }
    s.uncover(h);
    let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) as usize };
    let old = core::mem::replace(&mut w.parent, new);
    w.own_frame = false;
    if new != 0 && w.kernel != 0 {
        kernel::destroy(core::mem::take(&mut w.kernel));
        w.surface = None;
    }
    if old == 0 {
        s.tops.retain(|&t| t != h);
    } else if let Some(p) = s.windows.get_mut(&old) {
        p.children.retain(|&c| c != h);
    }
    if new == 0 {
        s.tops.insert(0, h);
    } else if let Some(p) = s.windows.get_mut(&new) {
        p.children.insert(0, h);
    }
    s.settle(h, true);
    s.invalidate(h, None, true, true);
    let visible = s.windows.get_mut(&h).is_some_and(|w| w.style & ws::VISIBLE != 0 && new == 0);
    if visible && let Some(w) = s.windows.get_mut(&h) {
        w.style &= !ws::VISIBLE;
    }
    drop(s);
    if visible {
        ShowWindow(h, 5);
    }
    if old == 0 { misc::DESKTOP } else { old }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindow(h: Hwnd, which: u32) -> Hwnd {
    let s = state();
    let Some(w) = s.windows.get(&h) else {
        // As principais são as filhas da área de trabalho.
        return if h == misc::DESKTOP && which == 5 { s.tops.first().copied().unwrap_or(0) } else { 0 };
    };
    let siblings = s.windows.get(&w.parent).map_or(&s.tops, |p| &p.children);
    let at = siblings.iter().position(|&c| c == h).unwrap_or(0);
    let found = match which {
        0 => siblings.first(),
        1 => siblings.last(),
        2 => siblings.get(at + 1),
        3 => at.checked_sub(1).and_then(|i| siblings.get(i)),
        4 => return w.owner,
        5 => w.children.first(),
        6 => return s.windows.iter().find(|(_, x)| x.owner == h && x.style & ws::VISIBLE != 0).map_or(0, |(o, _)| *o),
        _ => None,
    };
    found.copied().unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetTopWindow(h: Hwnd) -> Hwnd {
    GetWindow(if h == 0 { misc::DESKTOP } else { h }, 5)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetLastActivePopup(h: Hwnd) -> Hwnd {
    match GetWindow(h, 6) {
        0 => h,
        p => p,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowThreadProcessId(h: Hwnd, process: *mut u32) -> u32 {
    let Some(owner) = state().windows.get(&h).map(|w| w.thread) else { return fail(INVALID_WINDOW) as u32 };
    if !process.is_null() {
        // SAFETY: contrato da função.
        unsafe { process.write(GetCurrentProcessId()) };
    }
    owner
}

type EnumWindow = extern "system" fn(Hwnd, isize) -> i32;
fn enumerate(list: Vec<Hwnd>, f: EnumWindow, param: isize) -> i32 {
    // Uma janela pode acabar enquanto a lista é percorrida.
    list.into_iter().all(|h| IsWindow(h) == 0 || f(h, param) != 0).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumWindows(f: EnumWindow, param: isize) -> i32 {
    let list = state().tops.clone();
    enumerate(list, f, param)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumThreadWindows(owner: u32, f: EnumWindow, param: isize) -> i32 {
    let list = {
        let s = state();
        s.tops.iter().copied().filter(|h| s.windows.get(h).is_some_and(|w| w.thread == owner)).collect()
    };
    enumerate(list, f, param)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumChildWindows(h: Hwnd, f: EnumWindow, param: isize) -> i32 {
    fn all(s: &State, h: Hwnd, out: &mut Vec<Hwnd>) {
        for &c in s.windows.get(&h).map_or(&[][..], |w| &w.children) {
            out.push(c);
            all(s, c, out);
        }
    }
    let mut list = Vec::new();
    all(&state(), h, &mut list);
    enumerate(list, f, param)
}

fn find_window(parent: Hwnd, after: Hwnd, class: Option<Name>, title: Option<Vec<u16>>) -> Hwnd {
    let mut s = state();
    let atom = match class {
        Some(c) => match s.class(&c) {
            Some(c) => Some(c.atom),
            None => return 0,
        },
        None => None,
    };
    let list = s.windows.get(&parent).map_or(&s.tops, |p| &p.children);
    let start = list.iter().position(|&h| h == after).map_or(0, |i| i + 1);
    let matches = |h: &&Hwnd| {
        s.windows
            .get(h)
            .is_some_and(|w| atom.is_none_or(|a| w.class == a) && title.as_ref().is_none_or(|t| same_text(t, &w.title)))
    };
    list[start..].iter().find(matches).copied().unwrap_or(0)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd {
    // SAFETY: contrato da função.
    unsafe {
        let class = (!class.is_null()).then(|| Name::wide(class));
        find_window(parent, after, class, (!title.is_null()).then(|| apoio::wstr(title).to_vec()))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindWindowExA(parent: Hwnd, after: Hwnd, class: *const u8, title: *const u8) -> Hwnd {
    // SAFETY: idem.
    unsafe {
        let class = (!class.is_null()).then(|| Name::narrow(class));
        find_window(parent, after, class, (!title.is_null()).then(|| widen(title)))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd {
    // SAFETY: idem.
    unsafe { FindWindowExW(0, 0, class, title) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindWindowA(class: *const u8, title: *const u8) -> Hwnd {
    // SAFETY: idem.
    unsafe { FindWindowExA(0, 0, class, title) }
}

// ---- textos e valores ----

/// Troca o título guardado.
pub fn set_title(h: Hwnd, text: Vec<u16>) {
    let mut s = state();
    let Some(w) = s.windows.get_mut(&h) else { return };
    w.title = text;
    if w.kernel != 0 {
        kernel::set_title(w.kernel, &w.title);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextW(h: Hwnd, text: *const u16) -> i32 {
    send::SendMessageW(h, wm::SETTEXT, 0, text as isize);
    IsWindow(h)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextA(h: Hwnd, text: *const u8) -> i32 {
    send::SendMessageA(h, wm::SETTEXT, 0, text as isize);
    IsWindow(h)
}
/// O texto guardado, sem perguntar à janela.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InternalGetWindowText(h: Hwnd, out: *mut u16, cap: i32) -> i32 {
    let title = state().windows.get(&h).map(|w| w.title.clone()).unwrap_or_default();
    // SAFETY: contrato da função.
    unsafe { copy(&title, out, cap) }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextW(h: Hwnd, out: *mut u16, cap: i32) -> i32 {
    if cap <= 0 { 0 } else { send::SendMessageW(h, wm::GETTEXT, cap as usize, out as isize) as i32 }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextA(h: Hwnd, out: *mut u8, cap: i32) -> i32 {
    if cap <= 0 { 0 } else { send::SendMessageA(h, wm::GETTEXT, cap as usize, out as isize) as i32 }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthW(h: Hwnd) -> i32 {
    send::SendMessageW(h, wm::GETTEXTLENGTH, 0, 0) as i32
}
/// Em UTF-8 um texto ocupa até três bytes para cada unidade de UTF-16: o tamanho é o maior
/// possível, como a função promete.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthA(h: Hwnd) -> i32 {
    GetWindowTextLengthW(h).saturating_mul(3)
}

/// Lê um valor de uma área de bytes extras e, se `new` vier, o troca.
pub fn extra(area: &mut [u8], at: usize, new: Option<usize>, size: usize) -> usize {
    let Some(slot) = at.checked_add(size).and_then(|end| area.get_mut(at..end)) else {
        return fail(1413) as usize; // ERROR_INVALID_INDEX
    };
    let mut old = [0; 8];
    old[..size].copy_from_slice(slot);
    if let Some(n) = new {
        slot.copy_from_slice(&n.to_le_bytes()[..size]);
    }
    usize::from_le_bytes(old)
}

fn value(h: Hwnd, index: i32, new: Option<usize>, size: usize, ansi: bool) -> usize {
    const STYLE: i32 = -16;
    const EX_STYLE: i32 = -20;
    if matches!(index, STYLE | EX_STYLE) && new.is_some() {
        return restyle(h, index, new.unwrap_or(0) as u32) as usize;
    }
    let mut s = state();
    let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) as usize };
    let swap = |slot: &mut usize| new.map_or(*slot, |n| core::mem::replace(slot, n));
    match index {
        -4 => {
            if new.is_some() {
                // Os procedimentos daqui recebem sempre UTF-16.
                w.ansi = ansi && !controls::CLASSES.iter().any(|c| Some(c.1 as usize) == new);
            }
            swap(&mut w.proc)
        }
        -6 => swap(&mut w.instance),
        -8 if w.parent != 0 => w.parent,
        -8 => swap(&mut w.owner),
        -12 => swap(&mut w.id),
        STYLE => w.style as usize,
        EX_STYLE => w.ex as usize,
        -21 => swap(&mut w.user),
        0.. => extra(&mut w.extra, index as usize, new, size),
        _ => fail(1413) as usize,
    }
}
fn restyle(h: Hwnd, index: i32, new: u32) -> u32 {
    let Some((old, new)) = state().windows.get(&h).map(|w| {
        if index == -16 {
            // Só ShowWindow muda a visibilidade de uma janela principal.
            (w.style, if w.parent == 0 { new & !ws::VISIBLE | w.style & ws::VISIBLE } else { new })
        } else {
            (w.ex, new)
        }
    }) else {
        return fail(INVALID_WINDOW) as u32;
    };
    let mut both = [old, new];
    send::send(h, wm::STYLECHANGING, index as usize, both.as_mut_ptr() as isize);
    {
        let mut s = state();
        let Some(w) = s.windows.get_mut(&h) else { return old };
        *if index == -16 { &mut w.style } else { &mut w.ex } = both[1];
        if w.kernel != 0 && w.outer != w.canvas {
            // Botões e bordas de ajuste mudam já; a moldura, só com SWP_FRAMECHANGED.
            let f = w.flags();
            kernel::change(w.kernel, k::SET_STYLE, [f, 0, 0, 0]);
        }
    }
    send::send(h, wm::STYLECHANGED, index as usize, both.as_ptr() as isize);
    old
}

macro_rules! window_long {
    ($($get:ident, $set:ident: $t:ty, $size:expr, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $get(h: Hwnd, index: i32) -> $t {
            value(h, index, None, $size, $ansi) as $t
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $set(h: Hwnd, index: i32, v: $t) -> $t {
            // Zero também é uma resposta válida: o erro antigo não pode ficar.
            fail(0);
            value(h, index, Some(v as usize), $size, $ansi) as $t
        }
    )*};
}
window_long! {
    GetWindowLongPtrW, SetWindowLongPtrW: isize, 8, false;
    GetWindowLongPtrA, SetWindowLongPtrA: isize, 8, true;
    GetWindowLongW, SetWindowLongW: i32, 4, false;
    GetWindowLongA, SetWindowLongA: i32, 4, true;
}
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowWord(h: Hwnd, index: i32) -> u16 {
    value(h, index, None, 2, false) as u16
}
/// WINDOWINFO.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetWindowInfo(h: Hwnd, out: *mut [u32; 15]) -> i32 {
    let s = state();
    let (Some(outer), Some(w)) = (s.screen_area(h), s.windows.get(&h)) else { return fail(INVALID_WINDOW) };
    let o = s.client_origin(h);
    let inner = Rect::sized(o.x, o.y, w.inner.w(), w.inner.h());
    let mut v = [0u32; 15];
    v[0] = 60;
    for (i, r) in [outer, inner].iter().enumerate() {
        v[1 + i * 4..5 + i * 4].copy_from_slice(&[r.l as u32, r.t as u32, r.r as u32, r.b as u32]);
    }
    v[9..12].copy_from_slice(&[w.style, w.ex, 0]);
    v[12..15].copy_from_slice(&[EDGE as u32, EDGE as u32, u32::from(w.class) | 0x0a00 << 16]);
    // SAFETY: contrato da função.
    unsafe { out.write(v) };
    1
}

unsafe fn prop(h: Hwnd, name: Name, new: Option<Option<usize>>) -> usize {
    let key = match name {
        Name::Text(t) => t,
        Name::Number(n) => alloc::vec![0, n],
    };
    let mut s = state();
    let Some(w) = s.windows.get_mut(&h) else { return fail(INVALID_WINDOW) as usize };
    let at = w.props.iter().position(|p| same_text(&p.0, &key));
    let old = at.map_or(0, |i| w.props[i].1);
    match (new, at) {
        (Some(Some(v)), Some(i)) => w.props[i].1 = v,
        (Some(Some(v)), None) => w.props.push((key, v)),
        (Some(None), Some(i)) => _ = w.props.remove(i),
        _ => {}
    }
    old
}
macro_rules! props {
    ($($get:ident, $set:ident, $remove:ident: $t:ty, $read:path;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $get(h: Hwnd, name: *const $t) -> usize {
            // SAFETY: contrato da função.
            unsafe { prop(h, $read(name), None) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $set(h: Hwnd, name: *const $t, v: usize) -> i32 {
            // SAFETY: idem.
            unsafe { prop(h, $read(name), Some(Some(v))) };
            IsWindow(h)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $remove(h: Hwnd, name: *const $t) -> usize {
            // SAFETY: idem.
            unsafe { prop(h, $read(name), Some(None)) }
        }
    )*};
}
props! {
    GetPropW, SetPropW, RemovePropW: u16, Name::wide;
    GetPropA, SetPropA, RemovePropA: u8, Name::narrow;
}

constant! {
    AnimateWindow(Hwnd, u32, u32) -> i32 = fail(NOT_SUPPORTED);
    ArrangeIconicWindows(Hwnd) -> u32 = 0;
    CascadeWindows(Hwnd, u32, usize, u32, usize) -> u16 = 0;
    TileWindows(Hwnd, u32, usize, u32, usize) -> u16 = 0;
    SetWindowRgn(Hwnd, usize, i32) -> i32 = 0;
    GetWindowRgn(Hwnd, usize) -> i32 = 0;
    // As janelas são sempre opacas.
    SetLayeredWindowAttributes(Hwnd, u32, u8, u32) -> i32 = 1;
    GetLayeredWindowAttributes(Hwnd, usize, usize, usize) -> i32 = 0;
    UpdateLayeredWindow(Hwnd, usize, usize, usize, usize, usize, u32, usize, u32) -> i32 = fail(NOT_SUPPORTED);
    FlashWindow(Hwnd, i32) -> i32 = 0;
    FlashWindowEx(usize) -> i32 = 0;
    SetWindowDisplayAffinity(Hwnd, u32) -> i32 = 0;
    SetWindowContextHelpId(Hwnd, u32) -> i32 = 1;
    RegisterTouchWindow(Hwnd, u32) -> i32 = 0;
    RegisterShellHookWindow(Hwnd) -> i32 = 0;
    ChangeWindowMessageFilter(u32, u32) -> i32 = 1;
    ChangeWindowMessageFilterEx(Hwnd, u32, u32, usize) -> i32 = 1;
    IsHungAppWindow(Hwnd) -> i32 = 0;
    DisableProcessWindowsGhosting() -> () = ();
}
