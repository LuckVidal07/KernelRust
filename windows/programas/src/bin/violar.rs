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
            // QuerySystemTime com destino dentro do kernel: precisa ser recusada.
            let r: u64;
            asm!("syscall", inout("rax") 9u64 => r, in("r10") 0xffff_ffff_8000_0000u64,
                 out("rcx") _, out("r11") _);
            return if r == 0 { 0 } else { 5 };
        } else if let Some(nome) = a.strip_prefix(
            &"arquivo "
                .encode_utf16()
                .fold(([0; 8], 0), |(mut v, i), c| {
                    v[i] = c;
                    (v, i + 1)
                })
                .0,
        ) {
            // Morre com um arquivo aberto. O texto dos argumentos termina em zero.
            if CreateFileW(nome.as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0) == usize::MAX {
                return 1;
            }
            core::ptr::null_mut::<u8>().write_volatile(1);
        } else if e("divisao") {
            asm!("div {z}", z = in(reg) 0u64, inout("rax") 1u64 => _, inout("rdx") 0u64 => _);
        } else {
            println!("uso: violar.exe <nulo|kernel|codigo|chamada|divisao|arquivo NOME>");
            return 2;
        }
    }
    println!("a violação deu certo: o isolamento falhou");
    0
}
