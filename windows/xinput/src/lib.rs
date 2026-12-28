//! XInput do Fusao, para todas as versões: os controles de jogo que o kernel conhece.
//!
//! Fica em uma DLL só dele porque muitos jogos importam as funções pelo número. Vibrar ainda
//! não é possível: o pedido é aceito e não faz nada.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

use apoio::pad::{self, GUIDE, Pad};
use core::sync::atomic::{AtomicBool, Ordering};

apoio::no_cxx!();

const BAD_ARGUMENTS: u32 = 160;
const NOT_CONNECTED: u32 = 1167;
const EMPTY: u32 = 4306;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Gamepad {
    buttons: u16,
    triggers: [u8; 2],
    sticks: [i16; 4],
}
#[repr(C)]
pub struct State {
    packet: u32,
    pad: Gamepad,
}
#[repr(C)]
pub struct Capabilities {
    kind: u8,
    subtype: u8,
    flags: u16,
    pad: Gamepad,
    motors: [u16; 2],
}

/// O programa pediu para não receber nada, em geral por ter ido para o segundo plano.
static OFF: AtomicBool = AtomicBool::new(false);

fn find(i: u32) -> Result<Pad, u32> {
    let pads = pad::all();
    pads.get(i as usize).ok_or(BAD_ARGUMENTS)?.ok_or(NOT_CONNECTED)
}

unsafe fn state(i: u32, out: *mut State, hidden: u16) -> u32 {
    let p = match find(i) {
        Ok(p) if !out.is_null() => p,
        Ok(_) => return BAD_ARGUMENTS,
        Err(code) => return code,
    };
    let pad = Gamepad { buttons: p.buttons & !hidden, triggers: p.triggers, sticks: p.sticks };
    let off = OFF.load(Ordering::Relaxed);
    // SAFETY: contrato de quem chama: `out` é o lugar de um `State`.
    unsafe { out.write_unaligned(State { packet: p.changes, pad: if off { Gamepad::default() } else { pad } }) };
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetState(i: u32, out: *mut State) -> u32 {
    // SAFETY: contrato da função.
    unsafe { state(i, out, GUIDE) }
}
/// Não é documentada, mas muitos programas a usam para ver o botão do meio.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetStateEx(i: u32, out: *mut State) -> u32 {
    // SAFETY: idem.
    unsafe { state(i, out, 0) }
}
#[unsafe(no_mangle)]
pub extern "system" fn XInputSetState(i: u32, _speeds: *const u16) -> u32 {
    find(i).err().unwrap_or(0)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetCapabilities(i: u32, flags: u32, out: *mut Capabilities) -> u32 {
    // O único filtro que existe é "só controles comuns", e todos os daqui são.
    if out.is_null() || flags > 1 {
        return BAD_ARGUMENTS;
    }
    if let Err(code) = find(i) {
        return code;
    }
    let every = Gamepad { buttons: 0xf3ff, triggers: [255; 2], sticks: [-1; 4] };
    // SAFETY: contrato da função.
    unsafe { out.write_unaligned(Capabilities { kind: 1, subtype: 1, flags: 0, pad: every, motors: [0; 2] }) };
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn XInputEnable(on: i32) {
    OFF.store(on == 0, Ordering::Relaxed);
}
/// Todos estão ligados por cabo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetBatteryInformation(i: u32, kind: u8, out: *mut [u8; 2]) -> u32 {
    if out.is_null() || kind > 1 {
        return BAD_ARGUMENTS;
    }
    if let Err(code) = find(i) {
        return code;
    }
    const WIRED: [u8; 2] = [1, 3];
    const NONE: [u8; 2] = [0, 0];
    // SAFETY: contrato da função. O tipo 1 é o fone, que não há.
    unsafe { out.write(if kind == 0 { WIRED } else { NONE }) };
    0
}
/// Teclas simuladas pelo controle, que quase ninguém usa: nunca há uma nova.
#[unsafe(no_mangle)]
pub extern "system" fn XInputGetKeystroke(i: u32, _reserved: u32, _out: usize) -> u32 {
    const ANY: u32 = 0xff;
    if i == ANY {
        return if pad::all().iter().any(Option::is_some) { EMPTY } else { NOT_CONNECTED };
    }
    find(i).err().unwrap_or(EMPTY)
}
/// Os controles não têm som.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetDSoundAudioDeviceGuids(i: u32, out: *mut [u8; 16], input: *mut [u8; 16]) -> u32 {
    if let Err(code) = find(i) {
        return code;
    }
    for p in [out, input] {
        if !p.is_null() {
            // SAFETY: contrato da função.
            unsafe { p.write_unaligned([0; 16]) };
        }
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetAudioDeviceIds(
    i: u32,
    _out: *mut u16,
    out_len: *mut u32,
    _input: *mut u16,
    input_len: *mut u32,
) -> u32 {
    if let Err(code) = find(i) {
        return code;
    }
    for p in [out_len, input_len] {
        if !p.is_null() {
            // SAFETY: contrato da função.
            unsafe { p.write_unaligned(0) };
        }
    }
    0
}
