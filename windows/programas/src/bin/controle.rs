//! Mostra em uma janela o que cada controle de jogo está fazendo. Com `teste`, confere o
//! controle de mentira de `cargo xtask testar`, pelas duas formas que os jogos usam.
#![no_std]
#![no_main]

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::fmt::Write;
use programas_windows::{GetProcAddress, GetTickCount64, LoadLibraryA, Sleep, arguments, println};
use windows::Gaming::Input::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::ExitProcess;
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, w};

/// A crate `windows` a espera da biblioteca C, que estes programas não usam.
#[unsafe(no_mangle)]
unsafe extern "C" fn wcslen(p: *const u16) -> usize {
    // SAFETY: contrato de `wcslen`.
    (0..).take_while(|&i| unsafe { p.add(i).read() } != 0).count()
}

type Res<T = ()> = Result<T, windows::core::Error>;

fn check(what: &str, ok: bool) -> Res {
    if ok {
        return Ok(());
    }
    println!("FALHOU  {what}");
    Err(E_FAIL.into())
}

fn open() -> Res<HWND> {
    let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
    // SAFETY: contrato da `user32`.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Controles de jogo"),
            style,
            200,
            150,
            560,
            420,
            None,
            None,
            None,
            None,
        )
    }
}
/// Atende a janela. `false` depois que ela é fechada.
fn pump(window: HWND) -> bool {
    let mut m = MSG::default();
    // SAFETY: contrato da `user32`.
    unsafe {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        IsWindow(Some(window)).as_bool()
    }
}

fn state(i: u32) -> Option<XINPUT_STATE> {
    let mut s = XINPUT_STATE::default();
    // SAFETY: contrato da função.
    (unsafe { XInputGetState(i, &mut s) } == 0).then_some(s)
}

/// Espera até `f` dar certo, atendendo a janela.
fn wait(what: &str, window: HWND, mut f: impl FnMut() -> bool) -> Res {
    // SAFETY: não recebe nada.
    let end = unsafe { GetTickCount64() } + 10_000;
    loop {
        pump(window);
        if f() {
            return Ok(());
        }
        // SAFETY: idem.
        unsafe {
            if GetTickCount64() > end {
                return check(what, false);
            }
            Sleep(10);
        }
    }
}

/// O estado apertado do controle de mentira: ver `xtask/src/controle.rs`.
fn expected(p: &XINPUT_GAMEPAD) -> bool {
    p.wButtons == XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_DPAD_UP | XINPUT_GAMEPAD_START
        && (p.bLeftTrigger, p.bRightTrigger) == (64, 255)
        && (p.sThumbLX, p.sThumbLY, p.sThumbRX, p.sThumbRY) == (20_000, -20_000, -32_768, 32_767)
}

fn test() -> Res {
    // Sem janela, o programa sabe que o controle existe, mas não o que ele faz.
    for _ in 0..50 {
        let s = state(0);
        check("o controle existe", s.is_some())?;
        check("nada chega sem uma janela em uso", s.is_some_and(|s| s.Gamepad == XINPUT_GAMEPAD::default()))?;
        // SAFETY: não recebe nada.
        unsafe { Sleep(10) };
    }
    check("só há um", state(1).is_none() && state(3).is_none())?;
    let window = open()?;
    let mut packet = 0;
    wait("XInput: apertado", window, || {
        state(0).filter(|s| expected(&s.Gamepad)).inspect(|s| packet = s.dwPacketNumber).is_some()
    })?;
    wait("XInput: solto", window, || {
        state(0).is_some_and(|s| s.Gamepad == XINPUT_GAMEPAD::default() && s.dwPacketNumber != packet)
    })?;
    // Muitos jogos pedem as funções pelo número.
    type Get = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
    for (dll, numbers) in [(c"xinput1_3.dll", &[2usize, 100][..]), (c"XINPUT9_1_0.dll", &[2])] {
        // SAFETY: contrato das funções; a assinatura é a de `XInputGetState`.
        unsafe {
            let m = LoadLibraryA(dll.as_ptr().cast());
            check("versões antigas da DLL", m != 0)?;
            for &n in numbers {
                let f = GetProcAddress(m, n as *const u8);
                check("função pelo número", f != 0)?;
                let f = core::mem::transmute::<usize, Get>(f);
                wait("XInput pelo número", window, || {
                    let mut s = XINPUT_STATE::default();
                    f(0, &mut s) == 0 && expected(&s.Gamepad)
                })?;
            }
            check("número que não existe", GetProcAddress(m, 50 as *const u8) == 0)?;
        }
    }

    let all = RawGameController::RawGameControllers()?;
    check("Windows.Gaming.Input: um controle", all.Size()? == 1 && Gamepad::Gamepads()?.Size()? == 1)?;
    check("fora da lista", all.GetAt(1).is_err())?;
    let raw = all.GetAt(0)?;
    check("modelo", (raw.HardwareVendorId()?, raw.HardwareProductId()?) == (0x45e, 0x28e))?;
    check("nome", raw.DisplayName()? == "Xbox Controller" && raw.NonRoamableId()? == "USB\\0")?;
    let common: IGameController = raw.cast()?;
    check("sem fio", !common.IsWireless()?)?;
    let pad = Gamepad::FromGameController(&common)?;
    wait("leitura do Gamepad", window, || {
        let Ok(r) = pad.GetCurrentReading() else { return false };
        r.Buttons == GamepadButtons::A | GamepadButtons::DPadUp | GamepadButtons::Menu
            && r.RightTrigger == 1.0
            && (0.24..0.26).contains(&r.LeftTrigger)
            && (0.6..0.62).contains(&r.LeftThumbstickX)
            && (-0.62..-0.6).contains(&r.LeftThumbstickY)
            && (r.RightThumbstickX, r.RightThumbstickY) == (-1.0, 1.0)
    })?;
    let mut buttons = vec![false; raw.ButtonCount()? as usize];
    let mut switches = vec![GameControllerSwitchPosition::Center; raw.SwitchCount()? as usize];
    let mut axes = vec![0.0; raw.AxisCount()? as usize];
    wait("leitura do RawGameController", window, || {
        let read = raw.GetCurrentReading(&mut buttons, &mut switches, &mut axes);
        let down =
            |label| (0..buttons.len()).any(|i| buttons[i] && raw.GetButtonLabel(i as i32).is_ok_and(|l| l == label));
        read.is_ok()
            && buttons.iter().filter(|b| **b).count() == 2
            && down(GameControllerButtonLabel::XboxA)
            && down(GameControllerButtonLabel::XboxMenu)
            && switches[..] == [GameControllerSwitchPosition::Up]
            && axes[2..] == [0.0, 1.0, axes[4], 1.0]
    })?;
    // SAFETY: a janela é nossa.
    unsafe { DestroyWindow(window) }
}

fn show() -> Res {
    const NAMES: [(XINPUT_GAMEPAD_BUTTON_FLAGS, &str); 14] = [
        (XINPUT_GAMEPAD_A, "A"),
        (XINPUT_GAMEPAD_B, "B"),
        (XINPUT_GAMEPAD_X, "X"),
        (XINPUT_GAMEPAD_Y, "Y"),
        (XINPUT_GAMEPAD_DPAD_UP, "cima"),
        (XINPUT_GAMEPAD_DPAD_DOWN, "baixo"),
        (XINPUT_GAMEPAD_DPAD_LEFT, "esquerda"),
        (XINPUT_GAMEPAD_DPAD_RIGHT, "direita"),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, "LB"),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, "RB"),
        (XINPUT_GAMEPAD_LEFT_THUMB, "LS"),
        (XINPUT_GAMEPAD_RIGHT_THUMB, "RS"),
        (XINPUT_GAMEPAD_START, "Start"),
        (XINPUT_GAMEPAD_BACK, "Back"),
    ];
    let window = open()?;
    let mut last = String::new();
    while pump(window) {
        let mut text = String::new();
        for (i, s) in (0..4).filter_map(|i| Some((i + 1, state(i)?))) {
            let p = s.Gamepad;
            let down: Vec<&str> = NAMES.iter().filter(|n| p.wButtons.contains(n.0)).map(|n| n.1).collect();
            let _ = write!(
                text,
                "Controle {i}\n  Botões: {}\n  Gatilhos: {} e {}\n  Alavancas: ({}, {}) e ({}, {})\n\n",
                down.join(" "),
                p.bLeftTrigger,
                p.bRightTrigger,
                p.sThumbLX,
                p.sThumbLY,
                p.sThumbRX,
                p.sThumbRY
            );
        }
        if text.is_empty() {
            text = String::from("Ligue um controle de Xbox ou PlayStation por cabo USB.");
        }
        if text != last {
            let units: Vec<u16> = format!("{text}\0").encode_utf16().collect();
            // SAFETY: a janela é nossa, e o texto termina em zero.
            unsafe { SetWindowTextW(window, PCWSTR(units.as_ptr()))? };
            last = text;
        }
        // SAFETY: não recebe nada.
        unsafe { Sleep(15) };
    }
    Ok(())
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> ! {
    let result = if arguments().iter().copied().eq("teste".encode_utf16()) { test() } else { show() };
    if let Err(e) = &result {
        println!("controle: erro {:#x}", e.code().0);
    }
    // SAFETY: encerra o programa.
    unsafe { ExitProcess(result.is_err().into()) }
}
