//! `bcryptprimitives.dll` do Fusao: só a fonte de bytes aleatórios.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

apoio::no_cxx!();

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn FusaoRandom(buffer: *mut u8, len: usize) -> u32;
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ProcessPrng(buffer: *mut u8, len: usize) -> i32 {
    for at in (0..len).step_by(256) {
        // SAFETY: contrato da função.
        if unsafe { FusaoRandom(buffer.add(at), (len - at).min(256)) } != 0 {
            // O contrato diz que nunca falha: melhor parar do que devolver bytes previsíveis.
            apoio::fail_fast();
        }
    }
    1
}
