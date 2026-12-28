//! A placa de vídeo como o DirectX a vê, pelas funções `D3DKMT*` da `gdi32`. No Windows elas
//! falam com o driver; aqui só dizem que existe uma placa, porque o desenho passa pelo Vulkan.

const INVALID_PARAMETER: u32 = 0xc000_000d;
const NOT_SUPPORTED: u32 = 0xc000_00bb;

/// Número da única placa, e o identificador que o DirectX compara entre as bibliotecas.
const ADAPTER: u32 = 0x4000_0040;
const DEVICE: u32 = 0x4000_0080;
const LUID: [u32; 2] = [0x4655_5341, 0];

/// `D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME`.
#[repr(C)]
pub struct ByName {
    name: [u16; 32],
    adapter: u32,
    luid: [u32; 2],
    source: u32,
}
#[repr(C)]
pub struct ByLuid {
    luid: [u32; 2],
    adapter: u32,
}
/// Começo de `D3DKMT_CREATEDEVICE`.
#[repr(C)]
pub struct CreateDevice {
    adapter: u64,
    flags: u32,
    device: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn D3DKMTOpenAdapterFromGdiDisplayName(p: *mut ByName) -> u32 {
    // SAFETY: contrato da função, aqui e nas outras.
    let Some(p) = (unsafe { p.as_mut() }) else { return INVALID_PARAMETER };
    (p.adapter, p.luid, p.source) = (ADAPTER, LUID, 0);
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn D3DKMTOpenAdapterFromLuid(p: *mut ByLuid) -> u32 {
    // SAFETY: idem.
    match unsafe { p.as_mut() } {
        Some(p) if p.luid == LUID => p.adapter = ADAPTER,
        _ => return INVALID_PARAMETER,
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn D3DKMTCreateDevice(p: *mut CreateDevice) -> u32 {
    // SAFETY: idem.
    match unsafe { p.as_mut() } {
        Some(p) if p.adapter as u32 == ADAPTER => p.device = DEVICE,
        _ => return INVALID_PARAMETER,
    }
    0
}

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
constant! {
    D3DKMTCloseAdapter(usize) -> u32 = 0;
    D3DKMTDestroyDevice(usize) -> u32 = 0;
    // A tela é sempre dividida com as outras janelas.
    D3DKMTSetVidPnSourceOwner(usize) -> u32 = 0;
    D3DKMTCheckVidPnExclusiveOwnership(usize) -> u32 = 0;
    // Não se sabe quanta memória da placa está em uso.
    D3DKMTQueryVideoMemoryInfo(usize) -> u32 = NOT_SUPPORTED;
    D3DKMTQueryAdapterInfo(usize) -> u32 = NOT_SUPPORTED;
    D3DKMTCreateDCFromMemory(usize) -> u32 = NOT_SUPPORTED;
    D3DKMTDestroyDCFromMemory(usize) -> u32 = NOT_SUPPORTED;
}
