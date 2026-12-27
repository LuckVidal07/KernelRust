//! Mapa do espaço de endereços virtual.
//!
//! A metade baixa inteira fica livre para os processos: tanto programas de
//! Windows quanto de Linux x86_64 esperam viver nela.

pub const PAGE: u64 = 4096;
pub const PAGE_2M: u64 = 2 * 1024 * 1024;

/// Toda a RAM física aparece a partir daqui (leitura e escrita, nunca execução).
pub const PHYS_MAP: u64 = 0xffff_8000_0000_0000;
/// Memória dinâmica do kernel.
pub const HEAP: u64 = 0xffff_c000_0000_0000;
/// Vídeo linear entregue pelo firmware.
pub const FRAMEBUFFER: u64 = 0xffff_d000_0000_0000;
/// Pilha inicial. A página logo abaixo fica sem mapeamento, como guarda.
pub const BOOT_STACK: u64 = 0xffff_e000_0000_0000;
pub const BOOT_STACK_SIZE: u64 = 128 * 1024;
/// Área para mapeamentos temporários.
pub const SCRATCH: u64 = 0xffff_e800_0000_0000;
/// Imagem do kernel. Deve ser igual ao valor em `kernel/kernel.ld`.
pub const KERNEL: u64 = 0xffff_ffff_8000_0000;

pub const fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

pub const fn align_up(v: u64, a: u64) -> u64 {
    align_down(v + a - 1, a)
}
