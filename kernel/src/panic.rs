use crate::{arch, console, gpu, println};
use core::sync::atomic::{AtomicBool, Ordering};

static PANICKING: AtomicBool = AtomicBool::new(false);

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    arch::cpu::disable_interrupts();
    // Um pânico dentro do pânico apenas para a máquina.
    if !PANICKING.swap(true, Ordering::SeqCst) {
        // Os outros núcleos param onde estiverem.
        arch::cores::stop_others();
        // SAFETY: nem o código interrompido nem os outros núcleos voltam a rodar.
        unsafe { console::force_unlock() };
        console::hide(false);
        console::set_color(console::ERROR);
        println!("\nO kernel parou: {}", info.message());
        if let Some(l) = info.location() {
            println!("em {}:{}", l.file(), l.line());
        }
        // SAFETY: idem.
        unsafe { gpu::refresh_and_stop() };
    }
    arch::cpu::halt_forever()
}
