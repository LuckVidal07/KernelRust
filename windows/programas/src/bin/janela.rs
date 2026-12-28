//! Janelas pela `user32` e desenho pela `gdi32`. Sem argumentos, uma janela com controles e
//! uma área em que o mouse desenha; com `teste`, confere tudo sozinho e termina.
#![no_std]
#![no_main]

extern crate alloc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use programas_windows::*;

type Proc = extern "system" fn(usize, u32, usize, isize) -> isize;

#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    proc: Proc,
    extra: [i32; 2],
    instance: usize,
    icon: usize,
    cursor: usize,
    background: usize,
    menu: usize,
    name: *const u16,
    small_icon: usize,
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
#[repr(C)]
#[derive(Default)]
struct Paint {
    dc: usize,
    erase: i32,
    area: [i32; 4],
    rest: [i32; 10],
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterClassExW(c: *const Class) -> u16;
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
    fn SendMessageA(h: usize, m: u32, w: usize, l: isize) -> isize;
    fn BeginPaint(h: usize, p: *mut Paint) -> usize;
    fn EndPaint(h: usize, p: *const Paint) -> i32;
    fn GetDC(h: usize) -> usize;
    fn ReleaseDC(h: usize, dc: usize) -> i32;
    fn UpdateWindow(h: usize) -> i32;
    fn InvalidateRect(h: usize, r: *const [i32; 4], erase: i32) -> i32;
    fn GetClientRect(h: usize, r: *mut [i32; 4]) -> i32;
    fn GetWindowRect(h: usize, r: *mut [i32; 4]) -> i32;
    fn AdjustWindowRect(r: *mut [i32; 4], style: u32, menu: i32) -> i32;
    fn SetWindowPos(h: usize, after: usize, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32;
    fn ShowWindow(h: usize, how: i32) -> i32;
    fn SetWindowLongW(h: usize, index: i32, value: u32) -> i32;
    fn IsZoomed(h: usize) -> i32;
    fn GetFocus() -> usize;
    fn SetFocus(h: usize) -> usize;
    fn SetTimer(h: usize, id: usize, ms: u32, f: usize) -> usize;
    fn KillTimer(h: usize, id: usize) -> i32;
    fn SetWindowTextW(h: usize, text: *const u16) -> i32;
    fn GetWindowTextW(h: usize, out: *mut u16, cap: i32) -> i32;
    fn FillRect(dc: usize, r: *const [i32; 4], brush: usize) -> i32;
    fn DrawTextW(dc: usize, text: *const u16, n: i32, r: *mut [i32; 4], flags: u32) -> i32;
    fn MessageBoxW(h: usize, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn LoadCursorW(module: usize, name: usize) -> usize;
    fn wsprintfW(out: *mut u16, f: *const u16, ...) -> i32;
}
#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateSolidBrush(c: u32) -> usize;
    fn CreatePen(style: i32, w: i32, c: u32) -> usize;
    fn SelectObject(dc: usize, h: usize) -> usize;
    fn DeleteObject(h: usize) -> i32;
    fn Rectangle(dc: usize, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn Ellipse(dc: usize, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn MoveToEx(dc: usize, x: i32, y: i32, old: usize) -> i32;
    fn LineTo(dc: usize, x: i32, y: i32) -> i32;
    fn GetPixel(dc: usize, x: i32, y: i32) -> u32;
    fn SetBkMode(dc: usize, mode: i32) -> i32;
    fn CreateCompatibleDC(dc: usize) -> usize;
    fn DeleteDC(dc: usize) -> i32;
    fn CreateDIBSection(dc: usize, info: *const [i32; 11], usage: u32, bits: *mut *mut u32, h: usize, o: u32) -> usize;
    fn BitBlt(dc: usize, x: i32, y: i32, w: i32, h: i32, from: usize, sx: i32, sy: i32, op: u32) -> i32;
    fn StretchDIBits(
        dc: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        bits: *const u8,
        info: *const [i32; 11],
        usage: u32,
        op: u32,
    ) -> i32;
}

const OVERLAPPED: u32 = 0x00cf_0000;
const STYLE: i32 = -16;
const POPUP: u32 = 0x9000_0000; // visível
const VISIBLE: u32 = 0x1000_0000;
const CHILD: u32 = 0x5000_0000; // visível
const TABSTOP: u32 = 0x1_0000;
const RED: u32 = 0x00_00ff;
const BLUE: u32 = 0xff_0000;
const NAME_BOX: usize = 10;
const GREET: usize = 11;
const CLEAN: usize = 12;
const THICK: usize = 13;

fn text(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Último ponto do traço em andamento, ou -1.
static LAST: AtomicIsize = AtomicIsize::new(-1);
/// Controle que tinha o foco quando a janela deixou de ser a ativa.
static FOCUSED: AtomicUsize = AtomicUsize::new(0);

extern "system" fn demo(h: usize, m: u32, w: usize, l: isize) -> isize {
    const CREATE: u32 = 1;
    const DESTROY: u32 = 2;
    const PAINT: u32 = 0xf;
    const COMMAND: u32 = 0x111;
    const MOVE: u32 = 0x200;
    let (x, y) = (l as i16, (l >> 16) as i16);
    // SAFETY: chamadas comuns da API, com variáveis locais.
    unsafe {
        match m {
            CREATE => {
                let child = |class: &str, title: &str, style: u32, area: [i32; 4], id: usize| {
                    let [x, y, w, height] = area;
                    CreateWindowExW(
                        if class == "Edit" { 0x200 } else { 0 },
                        text(class).as_ptr(),
                        text(title).as_ptr(),
                        CHILD | style,
                        x,
                        y,
                        w,
                        height,
                        h,
                        id,
                        0,
                        0,
                    )
                };
                child("Static", "Seu nome:", 0x200, [16, 16, 80, 26], 0);
                let name = child("Edit", "", TABSTOP | 0x80, [100, 16, 220, 26], NAME_BOX);
                child("Button", "&Cumprimentar", TABSTOP | 1, [332, 14, 130, 30], GREET);
                child("Button", "&Limpar", TABSTOP, [472, 14, 90, 30], CLEAN);
                child("Button", "Traço &grosso", TABSTOP | 3, [16, 52, 160, 24], THICK);
                SetFocus(name);
                0
            }
            PAINT => {
                let mut p = Paint::default();
                let dc = BeginPaint(h, &mut p);
                let mut r = [0; 4];
                GetClientRect(h, &mut r);
                let (blue, pen) = (CreateSolidBrush(0xe6_c08a), CreatePen(0, 2, 0x80_4000));
                let old = (SelectObject(dc, blue), SelectObject(dc, pen));
                Ellipse(dc, 200, 52, 224, 76);
                Rectangle(dc, 236, 52, 276, 76);
                SelectObject(dc, old.0);
                SelectObject(dc, old.1);
                DeleteObject(blue);
                DeleteObject(pen);
                SetBkMode(dc, 1);
                let mut at = [16, r[3] - 28, r[2] - 16, r[3] - 8];
                DrawTextW(dc, text("Desenhe com o botão esquerdo do mouse.").as_ptr(), -1, &mut at, 0x20);
                EndPaint(h, &p);
                0
            }
            COMMAND => {
                match w & 0xffff {
                    GREET => {
                        let mut name = [0u16; 64];
                        GetWindowTextW(GetDlgItem(h, NAME_BOX as i32), name.as_mut_ptr(), 64);
                        let mut out = [0u16; 1024];
                        let f = if name[0] == 0 { "Olá!" } else { "Olá, %s!" };
                        wsprintfW(out.as_mut_ptr(), text(f).as_ptr(), name.as_ptr());
                        MessageBoxW(h, out.as_ptr(), text("Fusao").as_ptr(), 0x40);
                    }
                    CLEAN => _ = InvalidateRect(h, core::ptr::null(), 1),
                    2 => _ = DestroyWindow(h),
                    _ => {}
                }
                0
            }
            // Como no Windows, cabe ao programa devolver o foco ao controle que o tinha.
            0x06 => {
                if w & 0xffff == 0 {
                    FOCUSED.store(GetFocus(), Ordering::Relaxed);
                } else {
                    let last = FOCUSED.load(Ordering::Relaxed);
                    SetFocus(if last == 0 { GetDlgItem(h, NAME_BOX as i32) } else { last });
                }
                0
            }
            0x201 => {
                LAST.store(l, Ordering::Relaxed);
                SetCapture(h);
                0
            }
            MOVE if LAST.load(Ordering::Relaxed) != -1 => {
                let from = LAST.swap(l, Ordering::Relaxed);
                let dc = GetDC(h);
                let thick = SendMessageW(GetDlgItem(h, THICK as i32), 0xf0, 0, 0) != 0;
                let pen = CreatePen(0, if thick { 6 } else { 2 }, 0x30_30d0);
                let old = SelectObject(dc, pen);
                MoveToEx(dc, i32::from(from as i16), i32::from((from >> 16) as i16), 0);
                LineTo(dc, x.into(), y.into());
                SelectObject(dc, old);
                DeleteObject(pen);
                ReleaseDC(h, dc);
                0
            }
            0x202 => {
                LAST.store(-1, Ordering::Relaxed);
                ReleaseCapture();
                0
            }
            DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetDlgItem(h: usize, id: i32) -> usize;
    fn SetCapture(h: usize) -> usize;
    fn ReleaseCapture() -> i32;
}

fn register(name: &[u16], proc: Proc, background: usize) {
    // SAFETY: estrutura local, com o nome válido durante a chamada.
    unsafe {
        let c = Class {
            size: 80,
            style: 3,
            proc,
            extra: [0; 2],
            instance: GetModuleHandleW(core::ptr::null()),
            icon: 0,
            cursor: LoadCursorW(0, 32512),
            background,
            menu: 0,
            name: name.as_ptr(),
            small_icon: 0,
        };
        assert!(RegisterClassExW(&c) != 0);
    }
}
fn create(class: &[u16], title: &str, style: u32, x: i32, y: i32, w: i32, h: i32) -> usize {
    // SAFETY: textos locais.
    unsafe { CreateWindowExW(0, class.as_ptr(), text(title).as_ptr(), style, x, y, w, h, 0, 0, 0, 0) }
}

/// Mensagens recebidas pela janela de teste, um bit para cada uma que interessa.
static SEEN: AtomicU32 = AtomicU32::new(0);
static SIZE: AtomicIsize = AtomicIsize::new(0);
const LOOKED: [u32; 8] = [0x81, 0x01, 0x05, 0x06, 0x07, 0x18, 0x0f, 0x113];

extern "system" fn tested(h: usize, m: u32, w: usize, l: isize) -> isize {
    if let Some(i) = LOOKED.iter().position(|&s| s == m) {
        SEEN.fetch_or(1 << i, Ordering::Relaxed);
    }
    // SAFETY: como em `demo`.
    unsafe {
        match m {
            0x05 => SIZE.store(l, Ordering::Relaxed),
            0x0f => {
                let mut p = Paint::default();
                let dc = BeginPaint(h, &mut p);
                let red = CreateSolidBrush(RED);
                FillRect(dc, &[10, 10, 60, 60], red);
                DeleteObject(red);
                EndPaint(h, &p);
                return 0;
            }
            0x400 => return w as isize + l,
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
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
extern "system" fn sender(h: usize) -> u32 {
    // SAFETY: a janela é de outra thread, que lê a fila.
    unsafe {
        let r = SendMessageW(h, 0x400, 40, 2);
        PostMessageW(h, 0x401, r as usize, 0);
    }
    0
}

fn test() {
    let class = text("Teste");
    register(&class, tested, 6); // COLOR_WINDOW + 1
    let mut r = [0, 0, 300, 200];
    // SAFETY: como em `demo`.
    unsafe {
        AdjustWindowRect(&mut r, OVERLAPPED, 0);
        let h = create(&class, "Teste", OVERLAPPED, 50, 60, r[2] - r[0], r[3] - r[1]);
        assert!(h != 0);
        ShowWindow(h, 1);
        UpdateWindow(h);
        SetTimer(h, 1, 10, 0);
        Sleep(30);
        drain();
        KillTimer(h, 1);
        assert_eq!(SEEN.load(Ordering::Relaxed), 0xff, "mensagens");
        assert_eq!(SIZE.load(Ordering::Relaxed), 200 << 16 | 300);
        assert_eq!(GetFocus(), h);
        let mut client = [0; 4];
        GetClientRect(h, &mut client);
        assert_eq!(client, [0, 0, 300, 200]);

        // Desenho da janela, fundo e formas.
        let dc = GetDC(h);
        assert_eq!((GetPixel(dc, 30, 30), GetPixel(dc, 100, 100)), (RED, 0xff_ffff));
        let (pen, brush) = (CreatePen(0, 1, BLUE), CreateSolidBrush(0x00_ff00));
        SelectObject(dc, pen);
        SelectObject(dc, brush);
        Rectangle(dc, 100, 100, 120, 120);
        assert_eq!((GetPixel(dc, 100, 110), GetPixel(dc, 110, 110), GetPixel(dc, 120, 110)), (BLUE, 0xff00, 0xff_ffff));
        Ellipse(dc, 130, 100, 170, 140);
        assert_eq!((GetPixel(dc, 131, 101), GetPixel(dc, 150, 120)), (0xff_ffff, 0xff00));

        // Imagens: uma do programa, com acesso direto, e uma de 24 bits de baixo para cima.
        let memory = CreateCompatibleDC(dc);
        let mut bits = core::ptr::null_mut();
        let header = |w: i32, h: i32, bpp: i32| [40, w, h, 1 | bpp << 16, 0, 0, 0, 0, 0, 0, 0];
        let bitmap = CreateDIBSection(memory, &header(8, -8, 32), 0, &mut bits, 0, 0);
        assert!(bitmap != 0 && !bits.is_null());
        SelectObject(memory, bitmap);
        (0..64).for_each(|i| bits.add(i).write(if i < 8 { 0xff_0000 } else { 0x00_00ff }));
        BitBlt(dc, 200, 10, 8, 8, memory, 0, 0, 0xcc_0020);
        assert_eq!((GetPixel(dc, 203, 10), GetPixel(dc, 203, 15)), (RED, BLUE));
        let lines = [[0u8, 0, 255, 0, 0, 255, 0, 0], [255, 0, 0, 255, 0, 0, 0, 0]];
        let info = header(2, 2, 24);
        StretchDIBits(dc, 220, 10, 20, 20, 0, 0, 2, 2, lines.as_ptr().cast(), &info, 0, 0xcc_0020);
        assert_eq!((GetPixel(dc, 225, 12), GetPixel(dc, 225, 27)), (BLUE, RED));
        DeleteDC(memory);
        DeleteObject(bitmap);
        ReleaseDC(h, dc);

        // Tamanho, posição e estado.
        SetWindowPos(h, 0, 80, 90, 402, 329, 4);
        drain();
        GetClientRect(h, &mut client);
        assert_eq!((client, SIZE.load(Ordering::Relaxed)), ([0, 0, 400, 300], 300 << 16 | 400));
        GetWindowRect(h, &mut r);
        assert_eq!(r, [80, 90, 482, 419]);
        ShowWindow(h, 3);
        assert!(IsZoomed(h) != 0);
        ShowWindow(h, 9);
        GetWindowRect(h, &mut r);
        assert_eq!((IsZoomed(h), r), (0, [80, 90, 482, 419]));

        // Tela cheia e de volta, como fazem os jogos: a moldura segue o estilo e o tamanho.
        SetWindowLongW(h, STYLE, POPUP);
        SetWindowPos(h, 0, 0, 0, 640, 480, 4);
        GetClientRect(h, &mut client);
        assert_eq!(client, [0, 0, 640, 480]);
        SetWindowLongW(h, STYLE, VISIBLE | OVERLAPPED);
        SetWindowPos(h, 0, 80, 90, 402, 329, 4);
        GetClientRect(h, &mut client);
        assert_eq!(client, [0, 0, 400, 300]);

        // Controles e textos nas duas codificações.
        let edit = CreateWindowExW(0, text("EDIT").as_ptr(), text("abc").as_ptr(), CHILD, 10, 100, 100, 24, h, 7, 0, 0);
        assert_eq!(GetDlgItem(h, 7), edit);
        SetFocus(edit);
        "ção".encode_utf16().for_each(|c| _ = PostMessageW(edit, 0x102, c.into(), 0));
        drain();
        let mut out = [0u16; 16];
        let n = GetWindowTextW(edit, out.as_mut_ptr(), 16) as usize;
        assert_eq!(out[..n], text("çãoabc")[..6]);
        let mut narrow = [0u8; 16];
        assert_eq!(SendMessageA(edit, 0x0d, 16, narrow.as_mut_ptr() as isize), 8);
        assert_eq!(&narrow[..8], "çãoabc".as_bytes());
        SendMessageA(h, 0x0c, 0, c"Título".as_ptr() as isize);
        let n = GetWindowTextW(h, out.as_mut_ptr(), 16) as usize;
        assert_eq!(out[..n], text("Título")[..6]);
        SetWindowTextW(h, text("Outro").as_ptr());
        let check =
            CreateWindowExW(0, text("BUTTON").as_ptr(), text("x").as_ptr(), CHILD | 3, 10, 140, 90, 20, h, 8, 0, 0);
        SendMessageW(check, 0xf5, 0, 0);
        assert_eq!(SendMessageW(check, 0xf0, 0, 0), 1);

        // Outra thread manda uma mensagem e espera a resposta.
        let other = CreateThread(0, 0, sender, h, 0, core::ptr::null_mut());
        let mut m = Msg::default();
        while GetMessageW(&mut m, h, 0x401, 0x401) > 0 && m.message != 0x401 {}
        assert_eq!(m.w, 42);
        WaitForSingleObject(other, 1000);
        CloseHandle(other);

        DestroyWindow(h);
        PostQuitMessage(3);
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            DispatchMessageW(&m);
        }
        assert_eq!(m.w, 3);
    }
    present_file();
}

/// Leva à tela pontos de um arquivo mapeado que ainda está só no disco: o kernel precisa
/// lê-lo antes de tomar conta das janelas.
fn present_file() {
    use ntabi::{Call, window as w};
    fn call(op: u32, a: u64, b: u64) -> u64 {
        let r;
        // SAFETY: o kernel confere os endereços, e só grava em variáveis de quem chama.
        unsafe {
            core::arch::asm!("syscall", inout("rax") Call::Window as u64 => r, in("r10") u64::from(op),
                in("rdx") a, in("r8") b, in("r9") 0, out("rcx") _, out("r11") _);
        }
        r
    }
    // Um programa que ninguém abriu ainda.
    let name = text("C:\\windows\\system32\\fuga.exe");
    // SAFETY: os tamanhos são os das variáveis locais, e a vista só é lida pelo kernel.
    unsafe {
        let file = CreateFileW(name.as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
        let section = CreateFileMappingW(file, 0, 2, 0, 0, core::ptr::null());
        let view = MapViewOfFile(section, 4, 0, 0, 0);
        assert!(file != usize::MAX && !view.is_null());
        let mut id = 0u32;
        let request = [100, 100, 100, 20, w::FRAME, w::NORMAL, 0, 0, 0];
        assert_eq!(call(w::CREATE, request.as_ptr() as u64, &raw mut id as u64), 0);
        let show = |area: [i32; 4], from: u64| {
            let [x, y, width, height] = area;
            let request = [x, y, width, height, from as i32, (from >> 32) as i32, 100];
            call(w::PRESENT, id.into(), request.as_ptr() as u64)
        };
        assert_eq!(show([0, 0, 100, 20], view as u64), 0);
        // Só as linhas dentro da janela contam.
        assert_eq!(show([-5, -5, 100, i32::MAX], view as u64), 0);
        assert_ne!(show([0, 0, 100, 20], 0x1000), 0);
        assert_eq!(call(w::DESTROY, id.into(), 0), 0);
        UnmapViewOfFile(view);
        CloseHandle(section);
        CloseHandle(file);
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    if arguments() == &text("teste")[..5] {
        test();
        return 0;
    }
    let class = text("Demo");
    register(&class, demo, 16); // COLOR_BTNFACE + 1
    let h = create(&class, "Janela de teste do Fusao", OVERLAPPED | VISIBLE, 120, 100, 620, 440);
    if h == 0 {
        println!("janela: não foi possível abrir a janela");
        return 1;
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
    m.w as u32
}
