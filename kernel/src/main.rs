//! Kernel do Fusao.
#![no_main]
#![no_std]

extern crate alloc;

mod ahci;
mod arch;
mod console;
mod device;
mod disk;
mod dma;
mod gpu;
mod mm;
mod net;
mod nvme;
mod panic;
mod process;
mod realtek;
mod sandbox;
mod selftest;
mod shell;
mod sync;
mod tty;
mod usb;
mod virtio;
mod vulkan;
mod windows;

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

    process::init(info);
    println!("Programas  {} no disco", process::commands().count());

    let reference = arch::start_interrupts(info.rsdp);
    println!("Relógio    {} Hz, acertado por: {reference}", arch::timer::HZ);
    arch::start_others(info.low);
    if arch::cores::count() > 1 {
        println!("Núcleos    {} em uso", arch::cores::count());
    }
    usb::init();
    for name in usb::describe() {
        println!("USB        {name}");
    }
    if let Some(card) = net::init() {
        println!("Rede       {card}");
    }
    match (disk::init(info), fs::Files::space(&mut disk::Shared)) {
        (Some(model), Ok((total, free))) => {
            println!("Disco      {model}: {} MiB livres de {} MiB", free >> 20, total >> 20)
        }
        _ => println!("Disco      partição de dados não encontrada; arquivos indisponíveis"),
    }
    if let Some((w, h)) = gpu::init() {
        let vulkan = if gpu::has_vulkan() { "com Vulkan" } else { "sem Vulkan" };
        println!("Placa      virtio-gpu, {w}x{h}, {vulkan}");
    }
    windows::init();
    device::load_layout();
    // Antes dos testes, para restar alguma pista se um deles parar a máquina.
    device::log_hardware();
    device::save_log();
    println!();

    let option = |name| info.cmdline().split_whitespace().any(|w| w == name);
    let exit = option("selftest-exit");
    // Sem isto, um teste que devia usar a placa passaria mesmo sem encontrá-la.
    let expected = (!option("exigir-placa") || gpu::present()) && (!option("exigir-vulkan") || gpu::has_vulkan());
    let ok = selftest::run(exit) && expected;
    if exit {
        // Conferido depois, de fora da máquina, por `cargo xtask testar`.
        let ok = ok
            && disk::write_file("/autoteste.txt", selftest::PROOF).is_ok()
            && fs::Files::sync(&mut disk::Shared).is_ok();
        arch::qemu_exit(ok);
    }
    device::save_log();
    println!();
    shell::run()
}
