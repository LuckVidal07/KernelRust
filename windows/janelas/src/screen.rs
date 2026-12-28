//! Tela, monitores e medidas do sistema. Há sempre um só monitor, na resolução atual.

use crate::types::*;
use crate::*;
use core::sync::atomic::{AtomicU64, Ordering};

/// Tamanho da tela, que não muda depois do início.
pub fn size() -> Rect {
    static SIZE: AtomicU64 = AtomicU64::new(0);
    let mut v = SIZE.load(Ordering::Relaxed);
    if v == 0 {
        // Sem tela, um tamanho comum: há programas que dividem por ele.
        let [w, h] = kernel::desk().map_or([1024, 768], |d| [d[0], d[1]]);
        v = (w as u64) << 32 | h as u64;
        SIZE.store(v, Ordering::Relaxed);
    }
    Rect::sized(0, 0, (v >> 32) as i32, v as i32)
}

/// A tela sem a barra de tarefas.
pub fn work() -> Rect {
    let s = size();
    let h = kernel::desk().map_or(s.h(), |d| d[7]);
    Rect::sized(0, 0, s.w(), h)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMetrics(i: i32) -> i32 {
    let s = size();
    match i {
        0 | 61 | 78 => s.w(),
        1 | 62 | 79 => s.h(),
        16 => s.w() - 2,
        17 => work().h() - 29,
        2 | 3 | 9 | 10 | 20 | 21 => 17,
        4 | 51 => 27,
        5 | 6 | 32 | 33 | 7 | 8 => 1,
        11 | 12 | 13 | 14 => 32,
        15 | 55 => 20,
        19 | 75 => 1, // mouse com roda
        28 | 34 => 122,
        29 | 35 => 29,
        30 | 31 | 52 | 53 | 54 => 18,
        36 | 37 | 68 | 69 => 4,
        43 => 3,
        45 | 46 => 2,
        49 | 50 | 71 | 72 => 16,
        59 | 60 => 2 * s.w(),
        80 => 1,
        81 => 1,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMetricsForDpi(i: i32, _: u32) -> i32 {
    GetSystemMetrics(i)
}

const MONITOR: usize = 0x1_0001;
const DEVICE: &str = "\\\\.\\DISPLAY1";

constant! {
    MonitorFromWindow(Hwnd, u32) -> usize = MONITOR;
    MonitorFromPoint(Point, u32) -> usize = MONITOR;
    MonitorFromRect(usize, u32) -> usize = MONITOR;
    // Um ponto do programa é sempre um ponto da tela.
    SetProcessDPIAware() -> i32 = 1;
    IsProcessDPIAware() -> i32 = 1;
    SetProcessDpiAwarenessContext(usize) -> i32 = 1;
    SetThreadDpiAwarenessContext(usize) -> usize = usize::MAX - 3;
    GetThreadDpiAwarenessContext() -> usize = usize::MAX - 3;
    GetWindowDpiAwarenessContext(Hwnd) -> usize = usize::MAX - 3;
    AreDpiAwarenessContextsEqual(usize, usize) -> i32 = 1;
    GetAwarenessFromDpiAwarenessContext(usize) -> i32 = 2;
    IsValidDpiAwarenessContext(usize) -> i32 = 1;
    GetDpiFromDpiAwarenessContext(usize) -> u32 = 96;
    EnableNonClientDpiScaling(Hwnd) -> i32 = 1;
    GetDpiForWindow(Hwnd) -> u32 = 96;
    GetDpiForSystem() -> u32 = 96;
    GetSystemDpiForProcess(usize) -> u32 = 96;
    LogicalToPhysicalPoint(Hwnd, usize) -> i32 = 1;
    PhysicalToLogicalPoint(Hwnd, usize) -> i32 = 1;
    LogicalToPhysicalPointForPerMonitorDPI(Hwnd, usize) -> i32 = 1;
    PhysicalToLogicalPointForPerMonitorDPI(Hwnd, usize) -> i32 = 1;
    GetDisplayConfigBufferSizes(u32, usize, usize) -> i32 = 50;
    QueryDisplayConfig(u32, usize, usize, usize, usize, usize) -> i32 = 50;
    DisplayConfigGetDeviceInfo(usize) -> i32 = 50;
}

/// MONITORINFO, com o nome do aparelho se houver lugar.
unsafe fn monitor(out: *mut u8, wide: bool) -> i32 {
    let s = size();
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let room = out.cast::<u32>().read();
        out.add(4).cast::<[Rect; 2]>().write([s, work()]);
        out.add(36).cast::<u32>().write(1); // MONITORINFOF_PRIMARY
        if wide && room >= 104 {
            let name: Vec<u16> = DEVICE.encode_utf16().collect();
            copy(&name, out.add(40).cast(), 32);
        } else if !wide && room >= 72 {
            copy(DEVICE.as_bytes(), out.add(40), 32);
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMonitorInfoW(_: usize, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe { monitor(out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMonitorInfoA(_: usize, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { monitor(out, false) }
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplayMonitors(
    dc: usize,
    _: usize,
    f: extern "system" fn(usize, usize, *mut Rect, isize) -> i32,
    param: isize,
) -> i32 {
    let mut r = size();
    f(MONITOR, dc, &mut r, param)
}

/// DISPLAY_DEVICE: um adaptador com um monitor.
unsafe fn device(parent: bool, i: u32, out: *mut u8, wide: bool) -> i32 {
    if i > 0 {
        return 0;
    }
    let (name, text) = if parent { ("\\\\.\\DISPLAY1\\Monitor0", "Monitor") } else { (DEVICE, "Tela do Fusao") };
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let mut at = out.add(4);
        for (text, cap) in [(Some(name), 32usize), (Some(text), 128), (None, 0), (Some(""), 128), (Some(""), 128)] {
            let Some(text) = text else {
                // Ativo e principal.
                at.cast::<u32>().write(if parent { 3 } else { 5 });
                at = at.add(4);
                continue;
            };
            if wide {
                let units: Vec<u16> = text.encode_utf16().collect();
                copy(&units, at.cast(), cap as i32);
                at = at.add(cap * 2);
            } else {
                copy(text.as_bytes(), at, cap as i32);
                at = at.add(cap);
            }
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplayDevicesW(name: *const u16, i: u32, out: *mut u8, _: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { device(!name.is_null(), i, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplayDevicesA(name: *const u8, i: u32, out: *mut u8, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { device(!name.is_null(), i, out, false) }
}

/// DEVMODE: onde começam os campos depois do nome do aparelho e depois do formulário.
const fn places(wide: bool) -> (usize, usize) {
    if wide { (64, 166) } else { (32, 102) }
}
unsafe fn mode(i: u32, out: *mut u8, wide: bool) -> i32 {
    // Só há o modo atual: 0, ENUM_CURRENT_SETTINGS e ENUM_REGISTRY_SETTINGS.
    if !matches!(i, 0 | 0xffff_fffe..) {
        return 0;
    }
    let s = size();
    let (head, tail) = places(wide);
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let total = if wide { 220 } else { 156 };
        out.write_bytes(0, total);
        out.add(head).cast::<[u16; 4]>().write_unaligned([0x401, 0x401, total as u16, 0]);
        // Posição, bits por ponto, largura, altura, opções e frequência.
        out.add(head + 8).cast::<u32>().write_unaligned(0x007c_0020);
        out.add(tail).cast::<u16>().write_unaligned(96);
        let values = [32, s.w() as u32, s.h() as u32, 0, 60];
        out.add(tail + 2).cast::<[u32; 5]>().write_unaligned(values);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplaySettingsExW(_: usize, i: u32, out: *mut u8, _: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { mode(i, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplaySettingsW(_: usize, i: u32, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { mode(i, out, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplaySettingsExA(_: usize, i: u32, out: *mut u8, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { mode(i, out, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumDisplaySettingsA(_: usize, i: u32, out: *mut u8) -> i32 {
    // SAFETY: idem.
    unsafe { mode(i, out, false) }
}
/// Só a resolução atual é aceita.
unsafe fn change(wanted: *const u8, wide: bool) -> i32 {
    const BAD_MODE: i32 = -2;
    if wanted.is_null() {
        return 0;
    }
    let (head, tail) = places(wide);
    let s = size();
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let fields = wanted.add(head + 8).cast::<u32>().read_unaligned();
        let [_, w, h] = wanted.add(tail + 2).cast::<[u32; 3]>().read_unaligned();
        let wrong = |bit: u32, v: u32, now: i32| fields & bit != 0 && v != now as u32;
        if wrong(0x8_0000, w, s.w()) || wrong(0x10_0000, h, s.h()) { BAD_MODE } else { 0 }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChangeDisplaySettingsExW(_: usize, m: *const u8, _: Hwnd, _: u32, _: usize) -> i32 {
    // SAFETY: contrato da função.
    unsafe { change(m, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChangeDisplaySettingsW(m: *const u8, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { change(m, true) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChangeDisplaySettingsExA(_: usize, m: *const u8, _: Hwnd, _: u32, _: usize) -> i32 {
    // SAFETY: idem.
    unsafe { change(m, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ChangeDisplaySettingsA(m: *const u8, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { change(m, false) }
}

const NONCLIENT_METRICS: u32 = 0x29;
const ICON_FONT: u32 = 0x1f;

/// NONCLIENTMETRICS: medidas e cinco fontes. O tamanho vem no primeiro campo, e o de quem foi
/// feito para versões antigas não tem o último.
unsafe fn non_client(out: *mut u8, wide: bool) {
    let font = state().interface_font().describe(wide);
    let mut m = Vec::new();
    let mut put = |numbers: &[i32], fonts: usize| {
        m.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        (0..fonts).for_each(|_| m.extend(&font));
    };
    // Borda, barras de rolagem, título, título pequeno e menu.
    put(&[1, 17, 17, 27, 27], 1);
    put(&[20, 20], 1);
    put(&[20, 20], 3);
    put(&[0], 0);
    // SAFETY: garantido por quem chama: uma estrutura com o tamanho que ela diz ter.
    unsafe {
        let room = (out.cast::<u32>().read() as usize).saturating_sub(4);
        out.add(4).copy_from_nonoverlapping(m.as_ptr(), room.min(m.len()));
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemParametersInfoW(what: u32, _: u32, out: *mut u8, _: u32) -> i32 {
    // SAFETY: contrato da função: a área serve ao valor pedido.
    unsafe {
        match what {
            0x30 => out.cast::<Rect>().write(work()), // SPI_GETWORKAREA
            NONCLIENT_METRICS => non_client(out, true),
            ICON_FONT => {
                let font = state().interface_font().describe(true);
                out.copy_from_nonoverlapping(font.as_ptr(), font.len());
            }
            0x68 | 0x6c => out.cast::<u32>().write(3), // linhas por passo da roda
            0x70 => out.cast::<u32>().write(10),
            0x16 => out.cast::<u32>().write(1),
            0x0a => out.cast::<u32>().write(31),
            0x04 => out.cast::<[u32; 3]>().write([0; 3]),
            0x62 | 0x64 => out.cast::<u32>().write(4),
            0x66 => out.cast::<u32>().write(400),
            // Opções ligadas ou desligadas: todas desligadas.
            0x26 | 0x4a | 0x53 | 0x10 | 0x1012 | 0x1000..=0x1042 if !out.is_null() => out.cast::<u32>().write(0),
            _ => {}
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemParametersInfoA(what: u32, n: u32, out: *mut u8, flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe {
        match what {
            // As fontes têm outro formato na versão ANSI.
            NONCLIENT_METRICS => non_client(out, false),
            ICON_FONT => {
                let font = state().interface_font().describe(false);
                out.copy_from_nonoverlapping(font.as_ptr(), font.len());
            }
            _ => return SystemParametersInfoW(what, n, out, flags),
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SystemParametersInfoForDpi(what: u32, n: u32, out: *mut u8, flags: u32, _: u32) -> i32 {
    // SAFETY: idem.
    unsafe { SystemParametersInfoW(what, n, out, flags) }
}

// ---- shcore e dwmapi ----

const E_INVALIDARG: u32 = 0x8007_0057;

/// A tela não informa o tamanho físico: vale a densidade padrão.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDpiForMonitor(_: usize, _: i32, x: *mut u32, y: *mut u32) -> u32 {
    if x.is_null() || y.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: contrato da função.
    unsafe {
        x.write(96);
        y.write(96);
    }
    0
}
unsafe fn give(out: *mut u32, value: u32) -> u32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: garantido por quem chama.
    unsafe { out.write(value) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcessDpiAwareness(_: usize, out: *mut u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { give(out, 2) }
}
/// Quem monta a tela é sempre o kernel.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DwmIsCompositionEnabled(out: *mut u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { give(out, 1) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DwmGetColorizationColor(color: *mut u32, blend: *mut u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { give(color, 0xff29_3042) | give(blend, 1) }
}
constant! {
    SetProcessDpiAwareness(u32) -> u32 = 0;
    // Os controles só têm um visual.
    SetWindowTheme(usize, usize, usize) -> u32 = 0;
    IsThemeActive() -> i32 = 0;
    IsAppThemed() -> i32 = 0;
    OpenThemeData(usize, usize) -> usize = 0;
    CloseThemeData(usize) -> u32 = 0x8007_0006;
    // Não há OpenGL: quem o procura encontra a DLL, mas nenhum contexto.
    wglCreateContext(usize) -> usize = 0;
    wglDeleteContext(usize) -> i32 = 0;
    wglGetCurrentContext() -> usize = 0;
    wglGetCurrentDC() -> usize = 0;
    wglGetProcAddress(usize) -> usize = 0;
    wglMakeCurrent(usize, usize) -> i32 = 0;
    wglShareLists(usize, usize) -> i32 = 0;
    DwmFlush() -> u32 = 0;
    DwmSetWindowAttribute(usize, u32, usize, u32) -> u32 = 0;
    DwmGetWindowAttribute(usize, u32, usize, u32) -> u32 = E_INVALIDARG;
    DwmEnableBlurBehindWindow(usize, usize) -> u32 = 0;
    DwmExtendFrameIntoClientArea(usize, usize) -> u32 = 0;
}
