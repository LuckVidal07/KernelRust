//! Tenta violar o isolamento. O esperado é ser encerrado pelo sistema.
#![no_std]
#![no_main]
use programas_windows::*;

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = arguments();
    let e = |s: &str| s.encode_utf16().eq(a.iter().copied());
    // SAFETY: nenhuma; provocar as falhas é o objetivo.
    unsafe {
        if e("nulo") {
            core::ptr::null_mut::<u8>().write_volatile(1);
        } else if e("kernel") {
            (0xffff_ffff_8000_0000usize as *const u8).read_volatile();
        } else if e("codigo") {
            (mainCRTStartup as *const () as *mut u8).write_volatile(0xc3);
        } else if e("chamada") {
            // Chamada ao kernel com ponteiros inválidos: precisa ser recusada.
            let r: u64;
            asm!("syscall", inout("rax") 1u64 => r, in("r10") 8u64, in("rdx") 0u64, in("r8") 0u64,
                 in("r9") 0u64, out("rcx") _, out("r11") _);
            return if r == 0 { 0 } else { 5 };
        } else if e("divisao") {
            asm!("div {z}", z = in(reg) 0u64, inout("rax") 1u64 => _, inout("rdx") 0u64 => _);
        } else {
            println!("uso: violar.exe <nulo|kernel|codigo|chamada|divisao>");
            return 2;
        }
    }
    println!("a violação deu certo: o isolamento falhou");
    0
}
