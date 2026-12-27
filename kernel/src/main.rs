//! Kernel do Fusao.
#![no_main]
#![no_std]

extern crate alloc;

mod arch;
mod console;
mod mm;
mod panic;
mod process;
mod selftest;
mod shell;
mod sync;
mod tty;

use base::bootinfo::{BootInfo, MAGIC};

/// Chamado pelo carregador já com as tabelas de páginas definitivas.
#[unsafe(no_mangle)]
extern "sysv64" fn kernel_entry(info: *const BootInfo) -> ! {
    // SAFETY: o carregador entrega um BootInfo válido, que ninguém mais altera.
    let info = unsafe { &*info };
    arch::serial::init();
    assert!(info.magic == MAGIC, "carregador e kernel incompatíveis");

    arch::init_cpu();
    mm::init(info);
    console::init(&info.framebuffer);

    console::set_color(console::ACCENT);
    println!("Fusao {} - kernel x86_64 em Rust", env!("CARGO_PKG_VERSION"));
    console::set_color(console::TEXT);
    println!();
    let mem = mm::stats();
    println!("CPU        {}", arch::cpu::brand());
    println!("Proteções  {}", arch::cpu::protections());
    println!("Memória    {} MiB livres de {} MiB", mem.free_frames / 256, mem.usable_frames / 256);
    match info.framebuffer.size {
        0 => println!("Vídeo      indisponível, usando só a porta serial"),
        _ => println!("Vídeo      {}x{} (firmware UEFI)", info.framebuffer.width, info.framebuffer.height),
    }
    println!("ACPI       {}", if info.rsdp != 0 { "tabela encontrada" } else { "ausente" });

    process::init(info);
    println!("Programas  {} no disco", process::programs().count());

    arch::start_interrupts();
    println!("Relógio    {} Hz, interrupções ligadas", arch::timer::HZ);
    println!();

    let ok = selftest::run();
    if info.cmdline().split_whitespace().any(|w| w == "selftest-exit") {
        arch::qemu_exit(ok);
    }
    println!();
    shell::run()
}
