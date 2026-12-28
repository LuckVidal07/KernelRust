//! Tudo que é específico de x86_64 e do PC.

pub mod cpu;
mod gdt;
pub mod input;
mod mouse;
pub mod pci;
mod pic;
pub mod serial;
pub mod timer;
pub mod trap;

pub fn init_cpu() {
    gdt::init();
    trap::init();
    cpu::enable_protections();
}

pub fn start_interrupts() {
    pic::init();
    timer::init();
    input::init();
    if !mouse::init() {
        crate::log!("mouse PS/2: não encontrado");
    }
    cpu::enable_interrupts();
}

/// Encerra o QEMU pelo dispositivo `isa-debug-exit`, usado só nos testes.
pub fn qemu_exit(ok: bool) -> ! {
    // SAFETY: porta usada apenas quando o disco de teste pede.
    unsafe { cpu::outb(0xf4, if ok { 0x10 } else { 0x11 }) };
    cpu::halt_forever()
}
