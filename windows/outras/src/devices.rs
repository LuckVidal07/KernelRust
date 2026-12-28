//! Aparelhos que o Fusao não tem: entrada de texto por composição (`imm32`) e a lista de
//! dispositivos (`setupapi`). Os programas perguntam por eles e seguem sem.

use super::fail;

const INVALID_HANDLE: u32 = 6;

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
