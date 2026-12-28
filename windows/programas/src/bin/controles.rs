//! O que os programas de escritório usam: menus, listas, texto em várias linhas, as janelas de
//! abrir arquivo, de fonte e de cor, e a `comctl32`. Sem argumentos, uma janela com tudo; com
//! `teste`, confere sozinho e termina; com `teste comctl32`, confere os controles do Wine.
#![no_std]
#![no_main]

extern crate alloc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};
use programas_windows::*;

type Proc = extern "system" fn(usize, u32, usize, isize) -> isize;

#[repr(C)]
struct Class {
    style: u32,
    proc: Proc,
    extra: [i32; 2],
    instance: usize,
    icon: usize,
    cursor: usize,
    background: usize,
    menu: usize,
    name: *const u16,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Msg {
    hwnd: usize,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    at: [i32; 2],
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterClassW(c: *const Class) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: usize,
        menu: usize,
        instance: usize,
        param: usize,
    ) -> usize;
    fn DestroyWindow(h: usize) -> i32;
    fn DefWindowProcW(h: usize, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: usize, min: u32, max: u32) -> i32;
    fn PeekMessageW(m: *mut Msg, h: usize, min: u32, max: u32, remove: u32) -> i32;
    fn IsDialogMessageW(h: usize, m: *const Msg) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(h: usize, m: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(h: usize, m: u32, w: usize, l: isize) -> isize;
    fn GetWindowTextW(h: usize, out: *mut u16, cap: i32) -> i32;
    fn SetWindowTextW(h: usize, text: *const u16) -> i32;
    fn LoadCursorW(module: usize, name: usize) -> usize;
    fn CreateMenu() -> usize;
    fn CreatePopupMenu() -> usize;
    fn AppendMenuW(menu: usize, flags: u32, id: usize, text: *const u16) -> i32;
    fn SetMenu(h: usize, menu: usize) -> i32;
    fn CheckMenuItem(menu: usize, id: u32, flags: u32) -> u32;
    fn GetMenuState(menu: usize, id: u32, flags: u32) -> u32;
    fn GetClientRect(h: usize, r: *mut [i32; 4]) -> i32;
    fn GetDC(h: usize) -> usize;
    fn ReleaseDC(h: usize, dc: usize) -> i32;
    fn GetWindowLongPtrW(h: usize, index: i32) -> isize;
}
#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32,
        w: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        name: *const u16,
    ) -> usize;
    fn SelectObject(dc: usize, h: usize) -> usize;
    fn DeleteObject(h: usize) -> i32;
    fn GetTextExtentPoint32W(dc: usize, text: *const u16, n: i32, out: *mut [i32; 2]) -> i32;
}
#[link(name = "comdlg32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetOpenFileNameW(c: *mut Open) -> i32;
    fn ChooseColorW(c: *mut Color) -> i32;
}

#[repr(C)]
struct Open {
    size: u32,
    owner: usize,
    instance: usize,
    filter: *const u16,
    custom: [usize; 2],
    index: u32,
    file: *mut u16,
    file_cap: u32,
    title_out: [usize; 2],
    folder: usize,
    title: usize,
    flags: u32,
    parts: [u16; 2],
    rest: [usize; 6],
}
#[repr(C)]
struct Color {
    size: u32,
    owner: usize,
    instance: usize,
    chosen: u32,
    custom: *mut u32,
    flags: u32,
    rest: [usize; 3],
}

const OVERLAPPED: u32 = 0x00cf_0000;
const VISIBLE: u32 = 0x1000_0000;
const CHILD: u32 = 0x5000_0000; // visível
const TABSTOP: u32 = 0x1_0000;
const SCROLL: u32 = 0x20_0000;
const SUNKEN: u32 = 0x200;
const POPUP: u32 = 0x10;
const CHECKED: u32 = 8;

const OPEN: usize = 1;
const COLOR: usize = 2;
const QUIT: usize = 3;

fn text(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn child(parent: usize, class: &str, title: &str, style: u32, [x, y, w, h]: [i32; 4], id: usize) -> usize {
    let (ex, class, title) = (if class == "Button" { 0 } else { SUNKEN }, text(class), text(title));
    // SAFETY: textos locais.
    unsafe {
        CreateWindowExW(ex, class.as_ptr(), title.as_ptr(), CHILD | TABSTOP | style, x, y, w, h, parent, id, 0, 0)
    }
}
fn content(h: usize) -> Vec<u16> {
    let mut out = [0u16; 128];
    // SAFETY: área local.
    let n = unsafe { GetWindowTextW(h, out.as_mut_ptr(), 128) } as usize;
    out[..n].to_vec()
}
fn send(h: usize, m: u32, w: usize, s: &str) -> isize {
    // SAFETY: texto local, copiado por quem recebe.
    unsafe { SendMessageW(h, m, w, text(s).as_ptr() as isize) }
}

/// O último WM_COMMAND.
static COMMAND: AtomicUsize = AtomicUsize::new(0);

extern "system" fn window(h: usize, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: chamadas comuns da API.
    unsafe {
        match m {
            0x111 if l == 0 => {
                COMMAND.store(w, Ordering::Relaxed);
                match w & 0xffff {
                    OPEN => open(h),
                    COLOR => color(h),
                    QUIT => _ = DestroyWindow(h),
                    _ => {}
                }
                0
            }
            0x02 => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn open(h: usize) {
    let filter = text("Todos os arquivos\0*.*\0");
    let mut path = [0u16; 260];
    let mut c = Open {
        size: size_of::<Open>() as u32,
        owner: h,
        instance: 0,
        filter: filter.as_ptr(),
        custom: [0; 2],
        index: 1,
        file: path.as_mut_ptr(),
        file_cap: 260,
        title_out: [0; 2],
        folder: 0,
        title: 0,
        flags: 0x1000,
        parts: [0; 2],
        rest: [0; 6],
    };
    // SAFETY: a estrutura e o que ela aponta são locais.
    unsafe {
        if GetOpenFileNameW(&mut c) != 0 {
            SetWindowTextW(h, path.as_ptr());
        }
    }
}
fn color(h: usize) {
    let mut custom = [0xff_ffff; 16];
    let mut c = Color {
        size: size_of::<Color>() as u32,
        owner: h,
        instance: 0,
        chosen: 0xd7_7800,
        custom: custom.as_mut_ptr(),
        flags: 1,
        rest: [0; 3],
    };
    // SAFETY: idem.
    unsafe { ChooseColorW(&mut c) };
}

fn main_window() -> usize {
    let class = text("Controles");
    // SAFETY: textos locais; a classe os copia.
    unsafe {
        let c = Class {
            style: 0,
            proc: window,
            extra: [0; 2],
            instance: 0,
            icon: 0,
            cursor: LoadCursorW(0, 32512),
            background: 16,
            menu: 0,
            name: class.as_ptr(),
        };
        RegisterClassW(&c);
        let title = text("Controles do Fusao");
        let style = OVERLAPPED | VISIBLE;
        let h = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), style, 60, 60, 560, 380, 0, 0, 0, 0);
        assert!(h != 0, "não foi possível abrir a janela");
        let (bar, file) = (CreateMenu(), CreatePopupMenu());
        AppendMenuW(file, 0, OPEN, text("&Abrir...").as_ptr());
        AppendMenuW(file, 0, COLOR, text("&Cor...").as_ptr());
        AppendMenuW(file, 0x800, 0, core::ptr::null());
        AppendMenuW(file, 0, QUIT, text("&Sair").as_ptr());
        AppendMenuW(bar, POPUP, file, text("&Arquivo").as_ptr());
        SetMenu(h, bar);
        CheckMenuItem(file, COLOR as u32, CHECKED);
        assert_eq!(GetMenuState(file, COLOR as u32, 0), CHECKED);
        h
    }
}

/// Lê a fila até ela esvaziar.
fn drain() {
    let mut m = Msg::default();
    // SAFETY: variável local.
    unsafe {
        while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn check(h: usize) {
    const MULTILINE: u32 = 4;
    // SAFETY: chamadas comuns da API, com variáveis locais.
    unsafe {
        // Letras de larguras diferentes, do tamanho pedido.
        let dc = GetDC(h);
        let size = |height: i32, name: &str, s: &str| {
            let font = CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, text(name).as_ptr());
            let old = SelectObject(dc, font);
            let mut out = [0; 2];
            GetTextExtentPoint32W(dc, text(s).as_ptr(), s.len() as i32, &mut out);
            SelectObject(dc, old);
            DeleteObject(font);
            out
        };
        assert!(size(20, "Arial", "iiii")[0] * 2 < size(20, "Arial", "WWWW")[0]);
        assert_eq!(size(20, "Courier New", "iiii"), size(20, "Courier New", "WWWW"));
        assert_eq!(size(40, "Arial", "a")[1], 40);
        ReleaseDC(h, dc);

        // A barra de menus ocupa lugar, e o teclado a percorre: Alt+A, baixo e Enter.
        let mut client = [0; 4];
        GetClientRect(h, &mut client);
        assert!(client[3] < 380 - 28);
        let last = child(h, "Button", "x", 0, [500, 0, 20, 20], 90);
        for key in [0x28, 0x28, 0x1b, 0x1b] {
            PostMessageW(h, 0x100, key, 0);
        }
        SendMessageW(h, 0x112, 0xf100, 'a' as isize);
        assert_eq!(COMMAND.load(Ordering::Relaxed), 0, "o menu foi abandonado");
        drain();

        // Texto em várias linhas, com quebra na largura, e desfazer.
        let edit = child(h, "Edit", "", MULTILINE | SCROLL, [10, 10, 120, 80], 20);
        send(edit, 0xc2, 1, "uma frase bem maior do que a caixa em que ela foi escrita");
        assert!(SendMessageW(edit, 0xba, 0, 0) > 2, "quebra de linha");
        assert_eq!(content(edit).len(), 57);
        SendMessageW(edit, 0xc7, 0, 0);
        assert_eq!(content(edit).len(), 0, "desfazer");

        // Lista em ordem alfabética, e caixa de escolha.
        let list = child(h, "ListBox", "", 2 | SCROLL, [140, 10, 120, 80], 21);
        for s in ["pera", "abacaxi", "manga"] {
            send(list, 0x180, 0, s);
        }
        assert_eq!((SendMessageW(list, 0x18b, 0, 0), send(list, 0x18f, usize::MAX, "MAN")), (3, 1));
        let mut out = [0u16; 16];
        let n = SendMessageW(list, 0x189, 2, out.as_mut_ptr() as isize) as usize;
        assert_eq!(out[..n], text("pera")[..4]);
        let combo = child(h, "ComboBox", "", 3 | SCROLL, [270, 10, 120, 120], 22);
        send(combo, 0x143, 0, "um");
        send(combo, 0x143, 0, "dois");
        SendMessageW(combo, 0x14e, 1, 0);
        assert_eq!(content(combo), text("dois")[..4]);
        assert!(GetWindowLongPtrW(combo, -21) == 0);
        drain();
        for c in [last, edit, list, combo] {
            DestroyWindow(c);
        }
    }
}

/// Controles da `comctl32`. Devolve `false` se ela não estiver no disco.
fn common(h: usize) -> bool {
    // SAFETY: funções com estas assinaturas; estruturas locais.
    unsafe {
        let module = LoadLibraryA(c"comctl32.dll".as_ptr().cast());
        let init = GetProcAddress(module, c"InitCommonControlsEx".as_ptr().cast());
        if module == 0 || init == 0 {
            return false;
        }
        let init: extern "system" fn(*const [u32; 2]) -> i32 = core::mem::transmute(init);
        assert!(init(&[8, 0xff]) != 0);
        let list = child(h, "SysListView32", "", 1, [180, 10, 350, 200], 31);
        // LVCOLUMNW: largura e texto. LVITEMW: texto e número da linha.
        let mut name = text("Nome");
        let mut column = [0usize; 7];
        column[0] = 6;
        column.as_mut_ptr().cast::<u32>().add(2).write(200);
        column[2] = name.as_mut_ptr().addr();
        SendMessageW(list, 0x1061, 0, column.as_ptr() as isize);
        for i in 0..100 {
            let mut item = [0usize; 11];
            item[0] = 1 | i << 32;
            item[3] = name.as_mut_ptr().addr();
            assert_eq!(SendMessageW(list, 0x104d, 0, item.as_ptr() as isize), i as isize);
        }
        assert_eq!(SendMessageW(list, 0x1004, 0, 0), 100);
        // TVINSERTSTRUCTW: raiz, no fim, com texto.
        let tree = child(h, "SysTreeView32", "", 7, [10, 10, 160, 200], 32);
        let mut item = [0usize; 12];
        (item[1], item[2], item[5]) = (0xffff_ffff_ffff_0002, 1, name.as_mut_ptr().addr());
        let root = SendMessageW(tree, 0x1132, 0, item.as_ptr() as isize);
        item[0] = root as usize;
        assert!(root != 0 && SendMessageW(tree, 0x1132, 0, item.as_ptr() as isize) != 0);
        SendMessageW(tree, 0x1102, 2, root);
        assert_eq!(SendMessageW(tree, 0x1105, 0, 0), 2);
        let date = child(h, "SysDateTimePick32", "", 0, [10, 220, 160, 24], 33);
        assert!(date != 0);
        let progress = child(h, "msctls_progress32", "", 0, [180, 220, 350, 20], 34);
        SendMessageW(progress, 0x402, 60, 0);
        assert_eq!(SendMessageW(progress, 0x408, 0, 0), 60);
        drain();
    }
    true
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let h = main_window();
    let arguments = arguments();
    if arguments == &text("teste")[..5] {
        check(h);
        return 0;
    }
    let there = common(h);
    if arguments == &text("teste comctl32")[..14] {
        return u32::from(!there);
    }
    let mut m = Msg::default();
    // SAFETY: variável local.
    unsafe {
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            if IsDialogMessageW(h, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    0
}
