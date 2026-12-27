use super::cpu::outb;
use core::sync::atomic::{AtomicU64, Ordering};

pub const HZ: u64 = 100;
static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn init() {
    let divisor = (1_193_182 / HZ) as u16;
    let [lo, hi] = divisor.to_le_bytes();
    // SAFETY: canal 0 do 8254 em modo periódico.
    unsafe {
        outb(0x43, 0x34);
        outb(0x40, lo);
        outb(0x40, hi);
    }
}

pub fn tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn uptime_ns() -> u64 {
    ticks() * (1_000_000_000 / HZ)
}
