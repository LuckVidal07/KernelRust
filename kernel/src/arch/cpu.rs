use alloc::string::String;
use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::sync::atomic::{AtomicBool, Ordering};

/// # Safety
/// Escrever em portas pode ter qualquer efeito no hardware.
pub unsafe fn outb(port: u16, v: u8) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags)) }
}

/// # Safety
/// Ler portas pode ter efeitos no hardware.
pub unsafe fn inb(port: u16) -> u8 {
    let v;
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags)) }
    v
}

/// # Safety
/// O registrador deve existir neste processador.
pub unsafe fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack)) }
    u64::from(hi) << 32 | u64::from(lo)
}

/// # Safety
/// O registrador deve existir, e o valor deve ser válido.
pub unsafe fn wrmsr(msr: u32, v: u64) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("wrmsr", in("ecx") msr, in("eax") v as u32, in("edx") (v >> 32) as u32, options(nostack)) }
}

/// Desliga interrupções e diz se estavam ligadas.
pub fn disable_interrupts() -> bool {
    let flags: u64;
    // SAFETY: só lê RFLAGS e desliga interrupções.
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
    flags & 0x200 != 0
}

pub fn enable_interrupts() {
    // SAFETY: a IDT já está carregada quando isto é chamado.
    unsafe { asm!("sti") }
}

/// Dorme até a próxima interrupção.
pub fn wait() {
    // SAFETY: sem efeitos na memória.
    unsafe { asm!("hlt") }
}

pub fn halt_forever() -> ! {
    disable_interrupts();
    loop {
        wait();
    }
}

pub fn page_table_root() -> u64 {
    let v: u64;
    // SAFETY: apenas leitura.
    unsafe { asm!("mov {}, cr3", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v & 0x000f_ffff_ffff_f000
}

pub fn flush_page(virt: u64) {
    // SAFETY: descartar tradução em cache é sempre seguro.
    unsafe { asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags)) }
}

pub fn flush_all() {
    // SAFETY: recarrega o mesmo valor.
    unsafe { asm!("mov {t}, cr3", "mov cr3, {t}", t = out(reg) _, options(nostack, preserves_flags)) }
}

pub fn cr2() -> u64 {
    let v;
    // SAFETY: apenas leitura.
    unsafe { asm!("mov {}, cr2", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}

pub fn cr0() -> u64 {
    let v;
    // SAFETY: apenas leitura.
    unsafe { asm!("mov {}, cr0", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}

pub fn cr4() -> u64 {
    let v;
    // SAFETY: apenas leitura.
    unsafe { asm!("mov {}, cr4", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}

pub const CR0_WP: u64 = 1 << 16;
const CR4_UMIP: u64 = 1 << 11;
const CR4_SMEP: u64 = 1 << 20;
const CR4_SMAP: u64 = 1 << 21;

/// Bits de CR4 que este processador oferece, com seus nomes.
fn cr4_features() -> impl Iterator<Item = (u64, &'static str)> {
    let (ebx, ecx) = if __cpuid(0).eax >= 7 {
        let l = __cpuid(7);
        (l.ebx, l.ecx)
    } else {
        (0, 0)
    };
    [
        (ebx & 1 << 7 != 0, CR4_SMEP, "SMEP"),
        (ebx & 1 << 20 != 0, CR4_SMAP, "SMAP"),
        (ecx & 1 << 2 != 0, CR4_UMIP, "UMIP"),
    ]
    .into_iter()
    .filter_map(|(has, bit, name)| has.then_some((bit, name)))
}

/// Todas as proteções que o processador oferece estão ligadas?
pub fn protections_active() -> bool {
    cr0() & CR0_WP != 0 && cr4_features().all(|(bit, _)| cr4() & bit != 0)
}

static HAS_SMAP: AtomicBool = AtomicBool::new(false);

pub fn enable_protections() {
    let bits: u64 = cr4_features().map(|(b, _)| b).sum();
    // SAFETY: só liga bits anunciados por CPUID; nenhum mapeamento de usuário
    // existe, então SMEP e SMAP não afetam o código atual.
    unsafe {
        asm!("mov cr0, {}", in(reg) cr0() | CR0_WP, options(nostack, preserves_flags));
        asm!("mov cr4, {}", in(reg) cr4() | bits, options(nostack, preserves_flags));
    }
    if bits & CR4_SMAP != 0 {
        HAS_SMAP.store(true, Ordering::Relaxed);
        clear_ac();
    }
}

/// Com SMAP, o bit AC libera acesso à memória de usuário; mantém desligado.
pub fn clear_ac() {
    if HAS_SMAP.load(Ordering::Relaxed) {
        // SAFETY: `clac` existe quando há SMAP.
        unsafe { asm!("clac", options(nomem, nostack)) }
    }
}

pub fn protections() -> String {
    let mut s = String::from("NX WP");
    for (_, name) in cr4_features() {
        s.push(' ');
        s.push_str(name);
    }
    s
}

pub fn brand() -> String {
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return String::from("x86_64");
    }
    let mut raw = [0u8; 48];
    let regs = (0x8000_0002u32..=0x8000_0004).flat_map(|l| {
        let r = __cpuid(l);
        [r.eax, r.ebx, r.ecx, r.edx]
    });
    for (chunk, r) in raw.as_chunks_mut::<4>().0.iter_mut().zip(regs) {
        *chunk = r.to_le_bytes();
    }
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from(String::from_utf8_lossy(&raw[..end]).trim())
}
