//! Mantém um valor próprio nos registradores XMM por cerca de 300 ms e confere que
//! nenhum outro programa o alterou.
use std::arch::asm;
use std::time::{Duration, Instant};

fn main() {
    let meu: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1) * 0x0101_0101;
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_millis(300) {
        let (a, b): (u64, u64);
        // SAFETY: só usa os registradores declarados.
        unsafe {
            asm!(
                "movq xmm3, {v}",
                "movq xmm15, {v}",
                "2:",
                "dec {n}",
                "jnz 2b",
                "movq {a}, xmm3",
                "movq {b}, xmm15",
                v = in(reg) meu,
                n = inout(reg) 3_000_000u64 => _,
                a = out(reg) a,
                b = out(reg) b,
                out("xmm3") _,
                out("xmm15") _,
            );
        }
        if (a, b) != (meu, meu) {
            println!("sse: esperava {meu:#x}, veio {a:#x} e {b:#x}");
            std::process::exit(1);
        }
    }
}
