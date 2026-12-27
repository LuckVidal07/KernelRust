//! Programa Windows comum: roda igual no Fusao e no Windows de 64 bits.
#![no_std]
#![no_main]
use programas_windows::*;

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let quem = arguments();
    if quem.is_empty() {
        println!("Olá, mundo!");
    } else {
        println!("Olá, {}!", Wide(quem));
    }
    // SAFETY: sem argumentos.
    println!("Sou um programa Windows x86_64, processo {}.", unsafe { GetCurrentProcessId() });
    0
}
