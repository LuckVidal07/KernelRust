//! Tudo que é específico de x86_64 e do PC.

mod apic;
pub mod cores;
pub mod cpu;
mod gdt;
pub mod input;
mod mouse;
pub mod pci;
pub mod power;
pub mod serial;
mod start;
pub mod timer;
pub mod trap;

pub fn init_cpu() {
    gdt::prepare(0);
    gdt::load(0);
    trap::init();
    cores::init();
    cpu::enable_protections();
    cpu::set_memory_types();
}

/// Devolve o relógio usado para acertar o do sistema.
pub fn start_interrupts(rsdp: u64) -> &'static str {
    power::init(rsdp);
    apic::init();
    let reference = timer::init();
    input::init();
    if !mouse::init() {
        crate::log!("mouse PS/2: não encontrado");
    }
    cpu::enable_interrupts();
    reference
}

pub use start::others as start_others;

/// Encerra o QEMU pelo dispositivo `isa-debug-exit`, usado só nos testes.
pub fn qemu_exit(ok: bool) -> ! {
    // SAFETY: porta usada apenas quando o disco de teste pede.
    unsafe { cpu::outb(0xf4, if ok { 0x10 } else { 0x11 }) };
    cpu::halt_forever()
}
