//! Aparelhos que o Fusao não tem: som (`winmm`), entrada de texto por composição (`imm32`) e
//! a lista de dispositivos (`setupapi`). Os programas perguntam por eles e seguem sem.

use super::fail;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}

const NO_DRIVER: u32 = 6; // MMSYSERR_NODRIVER
const BAD_DEVICE: u32 = 2; // MMSYSERR_BADDEVICEID
const INVALID_HANDLE: u32 = 6;

#[unsafe(no_mangle)]
pub extern "system" fn timeGetTime() -> u32 {
    // SAFETY: chamada simples.
    unsafe { GetTickCount() }
}
/// O relógio do sistema anda de 10 em 10 ms, e pedir mais não muda isso.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn timeGetDevCaps(out: *mut [u32; 2], size: u32) -> u32 {
    if out.is_null() || size < 8 {
        return 97; // TIMERR_NOCANDO
    }
    // SAFETY: contrato da função.
    unsafe { out.write([1, 1_000_000]) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetErrorTextW(_: u32, out: *mut u16, cap: u32) -> u32 {
    let text = "Não há placa de som.";
    // SAFETY: contrato da função: há lugar para `cap` caracteres.
    unsafe {
        if cap > 0 {
            let mut n = 0;
            for c in text.encode_utf16().take(cap as usize - 1) {
                out.add(n).write(c);
                n += 1;
            }
            out.add(n).write(0);
        }
    }
    0
}

constant! {
    timeBeginPeriod(u32) -> u32 = 0;
    timeEndPeriod(u32) -> u32 = 0;
    PlaySoundW(usize, usize, u32) -> i32 = 0;
    PlaySoundA(usize, usize, u32) -> i32 = 0;

    waveOutGetNumDevs() -> u32 = 0;
    waveOutGetDevCapsW(usize, usize, u32) -> u32 = BAD_DEVICE;
    waveOutOpen(usize, u32, usize, usize, usize, u32) -> u32 = NO_DRIVER;
    waveOutClose(usize) -> u32 = INVALID_HANDLE;
    waveOutReset(usize) -> u32 = INVALID_HANDLE;
    waveOutPrepareHeader(usize, usize, u32) -> u32 = INVALID_HANDLE;
    waveOutUnprepareHeader(usize, usize, u32) -> u32 = INVALID_HANDLE;
    waveOutWrite(usize, usize, u32) -> u32 = INVALID_HANDLE;
    waveInGetNumDevs() -> u32 = 0;
    waveInGetDevCapsW(usize, usize, u32) -> u32 = BAD_DEVICE;
    waveInOpen(usize, u32, usize, usize, usize, u32) -> u32 = NO_DRIVER;
    waveInClose(usize) -> u32 = INVALID_HANDLE;
    waveInReset(usize) -> u32 = INVALID_HANDLE;
    waveInStart(usize) -> u32 = INVALID_HANDLE;
    waveInPrepareHeader(usize, usize, u32) -> u32 = INVALID_HANDLE;
    waveInUnprepareHeader(usize, usize, u32) -> u32 = INVALID_HANDLE;
    waveInAddBuffer(usize, usize, u32) -> u32 = INVALID_HANDLE;
    joyGetNumDevs() -> u32 = 0;
}

// Os acentos vêm prontos do kernel, e nenhuma janela tem um contexto de composição.
constant! {
    ImmGetContext(usize) -> usize = 0;
    ImmReleaseContext(usize, usize) -> i32 = 1;
    ImmCreateContext() -> usize = 0;
    ImmDestroyContext(usize) -> i32 = 0;
    ImmAssociateContext(usize, usize) -> usize = 0;
    ImmAssociateContextEx(usize, usize, u32) -> i32 = 0;
    ImmDisableIME(u32) -> i32 = 1;
    ImmIsIME(usize) -> i32 = 0;
    ImmGetOpenStatus(usize) -> i32 = 0;
    ImmSetOpenStatus(usize, i32) -> i32 = 0;
    ImmGetConversionStatus(usize, usize, usize) -> i32 = 0;
    ImmGetCandidateListW(usize, u32, usize, u32) -> u32 = 0;
    ImmGetCompositionFontW(usize, usize) -> i32 = 0;
    ImmGetCompositionStringW(usize, u32, usize, u32) -> i32 = 0;
    ImmGetIMEFileNameA(usize, usize, u32) -> u32 = 0;
    ImmGetVirtualKey(usize) -> u32 = 0xe5;
    ImmNotifyIME(usize, u32, u32, u32) -> i32 = 0;
    ImmSetCandidateWindow(usize, usize) -> i32 = 0;
    ImmSetCompositionWindow(usize, usize) -> i32 = 0;
    ImmSetCompositionFontW(usize, usize) -> i32 = 0;
    ImmSetCompositionStringW(usize, u32, usize, u32, usize, u32) -> i32 = 0;
}

const NO_SUCH_DEVNODE: u32 = 13;
const NO_MORE_ITEMS: u32 = 259;
constant! {
    SetupDiGetClassDevsA(usize, usize, usize, u32) -> usize = no_devices();
    SetupDiGetClassDevsW(usize, usize, usize, u32) -> usize = no_devices();
    SetupDiEnumDeviceInfo(usize, u32, usize) -> i32 = fail(NO_MORE_ITEMS);
    SetupDiEnumDeviceInterfaces(usize, usize, usize, u32, usize) -> i32 = fail(NO_MORE_ITEMS);
    SetupDiGetDeviceInterfaceDetailA(usize, usize, usize, u32, usize, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiGetDeviceInterfaceDetailW(usize, usize, usize, u32, usize, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiGetDeviceRegistryPropertyA(usize, usize, u32, usize, usize, u32, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiGetDeviceRegistryPropertyW(usize, usize, u32, usize, usize, u32, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiGetDeviceInstanceIdA(usize, usize, usize, u32, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiGetDeviceInstanceIdW(usize, usize, usize, u32, usize) -> i32 = fail(INVALID_HANDLE);
    SetupDiDestroyDeviceInfoList(usize) -> i32 = fail(INVALID_HANDLE);
    CM_Get_Device_IDA(u32, usize, u32, u32) -> u32 = NO_SUCH_DEVNODE;
    CM_Get_Parent(usize, u32, u32) -> u32 = NO_SUCH_DEVNODE;
    CM_Locate_DevNodeA(usize, usize, u32) -> u32 = NO_SUCH_DEVNODE;
}

/// INVALID_HANDLE_VALUE.
fn no_devices() -> usize {
    fail(NO_MORE_ITEMS);
    usize::MAX
}
