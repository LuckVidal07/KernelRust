//! Tenta violar o isolamento. O esperado é ser encerrado; sair com 0 significa
//! que a violação deu certo.
use std::arch::asm;
use std::hint::black_box;

const KERNEL: usize = 0xffff_ffff_8000_0000;

#[allow(unconditional_recursion)]
fn estourar(n: u64) -> u64 {
    let bloco = black_box([n; 128]);
    estourar(n + 1) + bloco[(n % 128) as usize]
}

fn main() {
    let oque = std::env::args().nth(1).unwrap_or_default();
    // SAFETY: nenhuma; provocar as falhas é o objetivo.
    unsafe {
        match oque.as_str() {
            "nulo" => drop(black_box(black_box(std::ptr::null::<u8>()).read_volatile())),
            "kernel" => drop(black_box((KERNEL as *const u8).read_volatile())),
            "escrever-kernel" => (KERNEL as *mut u8).write_volatile(0),
            "privilegio" => asm!("cli"),
            "porta" => asm!("out dx, al", in("dx") 0xf4u16, in("al") 0u8),
            "codigo" => (main as fn() as *mut u8).write_volatile(0xc3),
            "executar-dados" => {
                let dados = black_box(vec![0xc3u8; 16]);
                std::mem::transmute::<*const u8, fn()>(dados.as_ptr())();
            }
            "pilha" => drop(black_box(estourar(0))),
            "int80" => asm!("int 0x80"),
            "divisao" => asm!("div {z}", z = in(reg) 0u64, inout("rax") 1u64 => _, inout("rdx") 0u64 => _),
            "arquivo" => {
                // Morre com um arquivo aberto.
                let _aberto = std::fs::File::create(std::env::args().nth(2).unwrap()).unwrap();
                black_box(black_box(std::ptr::null::<u8>()).read_volatile());
            }
            "laco" => loop {
                std::hint::spin_loop();
            },
            _ => {
                eprintln!(
                    "uso: violar <nulo|kernel|escrever-kernel|privilegio|porta|codigo|executar-dados|pilha|divisao|arquivo NOME|laco>"
                );
                std::process::exit(2);
            }
        }
    }
    println!("violação \"{oque}\" deu certo: o isolamento falhou");
}
