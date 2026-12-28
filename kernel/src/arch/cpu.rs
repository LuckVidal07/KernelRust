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
/// Ver `outb`.
pub unsafe fn outl(port: u16, v: u32) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("out dx, eax", in("dx") port, in("eax") v, options(nomem, nostack, preserves_flags)) }
}

/// # Safety
/// Ver `inb`.
pub unsafe fn inl(port: u16) -> u32 {
    let v;
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("in eax, dx", in("dx") port, out("eax") v, options(nomem, nostack, preserves_flags)) }
    v
}

/// # Safety
/// Ver `outb`.
pub unsafe fn outw(port: u16, v: u16) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("out dx, ax", in("dx") port, in("ax") v, options(nomem, nostack, preserves_flags)) }
}

/// # Safety
/// Ver `inb`.
pub unsafe fn inw(port: u16) -> u16 {
    let v;
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("in ax, dx", in("dx") port, out("ax") v, options(nomem, nostack, preserves_flags)) }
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

/// Liga interrupções e dorme, sem janela entre os dois passos em que uma
/// interrupção pudesse passar despercebida.
pub fn enable_and_wait() {
    // SAFETY: a IDT já está carregada.
    unsafe { asm!("sti", "hlt") }
}

pub fn halt_forever() -> ! {
    disable_interrupts();
    loop {
        wait();
    }
}

/// Falha sem tratador possível: o processador reinicia a máquina.
pub fn triple_fault() -> ! {
    // SAFETY: nada mais precisa funcionar depois disto.
    unsafe {
        asm!("cli", "push 0", "push 0", "lidt [rsp]", "int3", options(noreturn));
    }
}

/// Tipos de memória que os bits das tabelas de páginas escolhem. O segundo passa a ser
/// escrita combinada (`base::paging::COMBINED`); os outros ficam como já eram.
pub fn set_memory_types() {
    const PAT: u32 = 0x277;
    // SAFETY: todo processador x86_64 tem a PAT, e o único mapeamento com esse tipo é o
    // da memória de vídeo, em que a ordem das escritas não importa.
    unsafe { wrmsr(PAT, 0x0007_0406_0007_0106) };
    flush_all();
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

/// Sem ele, um erro de hardware desliga a máquina em vez de aparecer na tela.
const CR4_MCE: u64 = 1 << 6;
const CR4_OSFXSR: u64 = 1 << 9;
const CR4_OSXMMEXCPT: u64 = 1 << 10;
/// Recursos que exporiam estado que o kernel não salva por processo:
/// contadores (PCE), escrita direta de FS/GS (FSGSBASE), AVX (OSXSAVE) e pilhas de
/// retorno protegidas (CET).
const CR4_REFUSED: u64 = 1 << 8 | 1 << 16 | 1 << 18 | 1 << 23;

const EFER: u32 = 0xc000_0080;
const STAR: u32 = 0xc000_0081;
const LSTAR: u32 = 0xc000_0082;
const SFMASK: u32 = 0xc000_0084;
const FS_BASE: u32 = 0xc000_0100;
const GS_BASE: u32 = 0xc000_0101;
const KERNEL_GS_BASE: u32 = 0xc000_0102;

/// Liga a instrução `syscall`, com entrada em `entry`.
pub fn enable_syscall(entry: u64) {
    // SAFETY: todo processador x86_64 tem estes registradores. A máscara desliga,
    // na entrada, interrupções, passo a passo, direção, NT e AC.
    unsafe {
        wrmsr(STAR, u64::from(super::gdt::KERNEL_CODE) << 32 | u64::from(super::gdt::KERNEL_DATA) << 48);
        wrmsr(LSTAR, entry);
        wrmsr(SFMASK, 0x4_7700);
        wrmsr(EFER, rdmsr(EFER) | 1);
    }
}

/// `base` deve ser um endereço de usuário.
pub fn set_fs_base(base: u64) {
    assert!(base < base::layout::USER_TOP);
    // SAFETY: endereço canônico; o kernel não usa FS.
    unsafe { wrmsr(FS_BASE, base) }
}

/// Onde a entrada de `syscall` acha os dados do núcleo, com `swapgs`. Só ela troca as duas
/// bases, e as destroca em seguida: no resto do kernel vale sempre a do programa.
pub fn set_entry_base(at: u64) {
    // SAFETY: endereço do kernel, portanto canônico.
    unsafe { wrmsr(KERNEL_GS_BASE, at) }
}

/// Como `set_fs_base`, para GS.
pub fn set_gs_base(base: u64) {
    assert!(base < base::layout::USER_TOP);
    // SAFETY: endereço canônico; o kernel não usa GS.
    unsafe { wrmsr(GS_BASE, base) }
}

/// # Safety
/// `root` deve mapear o kernel de forma idêntica à tabela atual.
pub unsafe fn set_page_table_root(root: u64) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags)) }
}

/// Estado de ponto flutuante e SSE de um processo. O kernel não usa esses
/// registradores, então basta trocá-los junto com o processo.
#[repr(C, align(16))]
pub struct FpuState([u8; 512]);

impl FpuState {
    pub fn new() -> Self {
        let mut s = [0; 512];
        s[..2].copy_from_slice(&0x037fu16.to_le_bytes()); // controle x87 padrão
        s[24..28].copy_from_slice(&0x1f80u32.to_le_bytes()); // MXCSR padrão
        Self(s)
    }
    /// Estado escolhido por um programa. Bits reservados do MXCSR ligados fariam o
    /// `fxrstor` falhar no kernel, e por isso são desligados.
    pub fn from_program(mut s: [u8; 512]) -> Self {
        s[26..28].fill(0);
        Self(s)
    }
    pub fn bytes(&self) -> &[u8; 512] {
        &self.0
    }
    pub fn save(&mut self) {
        // SAFETY: área alinhada de 512 bytes.
        unsafe { asm!("fxsave64 [{}]", in(reg) &mut self.0, options(nostack, preserves_flags)) }
    }
    pub fn restore(&self) {
        // SAFETY: conteúdo de `new`, `save` ou `from_program`, portanto aceito.
        unsafe { asm!("fxrstor64 [{}]", in(reg) &self.0, options(nostack, preserves_flags)) }
    }
}

/// Contador de ciclos do processador.
pub fn cycles() -> u64 {
    // SAFETY: todo processador x86_64 tem o contador; lê-lo não tem efeitos.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Preenche `buf` com RDRAND; `false` se não existir ou falhar.
pub fn random(buf: &mut [u8]) -> bool {
    if __cpuid(1).ecx & 1 << 30 == 0 {
        return false;
    }
    buf.chunks_mut(8).all(|chunk| {
        (0..10).any(|_| {
            let (v, ok): (u64, u8);
            // SAFETY: RDRAND existe, conforme CPUID.
            unsafe { asm!("rdrand {}", "setc {}", out(reg) v, out(reg_byte) ok, options(nomem, nostack)) };
            if ok != 0 {
                chunk.copy_from_slice(&v.to_le_bytes()[..chunk.len()]);
            }
            ok != 0
        })
    })
}

static HAS_SMAP: AtomicBool = AtomicBool::new(false);

pub fn enable_protections() {
    let bits: u64 = cr4_features().map(|(b, _)| b).sum();
    // SAFETY: só liga bits anunciados por CPUID; nenhum mapeamento de usuário
    // existe, então SMEP e SMAP não afetam o código atual.
    unsafe {
        // MP e NE ligados, EM e TS desligados: habilita SSE e erros de x87.
        asm!("mov cr0, {}", in(reg) (cr0() | CR0_WP | 0x22) & !0xc, options(nostack, preserves_flags));
        asm!("mov cr4, {}", in(reg) (cr4() | bits | CR4_MCE | CR4_OSFXSR | CR4_OSXMMEXCPT) & !CR4_REFUSED, options(nostack, preserves_flags));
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
