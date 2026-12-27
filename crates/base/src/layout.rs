//! Mapa do espaço de endereços virtual.
//!
//! A metade baixa inteira fica livre para os processos: tanto programas de
//! Windows quanto de Linux x86_64 esperam viver nela.

pub const PAGE: u64 = 4096;
pub const PAGE_2M: u64 = 2 * 1024 * 1024;

/// Toda a RAM física aparece a partir daqui (leitura e escrita, nunca execução).
pub const PHYS_MAP: u64 = 0xffff_8000_0000_0000;
/// Memória dinâmica do kernel, que cresce até este limite de endereços.
pub const HEAP: u64 = 0xffff_c000_0000_0000;
pub const HEAP_MAX: u64 = 1 << 40;
/// Vídeo linear entregue pelo firmware.
pub const FRAMEBUFFER: u64 = 0xffff_d000_0000_0000;
/// Pilha inicial. A página logo abaixo fica sem mapeamento, como guarda.
pub const BOOT_STACK: u64 = 0xffff_e000_0000_0000;
pub const BOOT_STACK_SIZE: u64 = 128 * 1024;
/// Pilhas de kernel dos processos, cada uma com um vão sem mapeamento abaixo.
pub const TASK_STACKS: u64 = 0xffff_e400_0000_0000;
pub const TASK_STACK_SIZE: u64 = 32 * 1024;
pub const TASK_STACK_STRIDE: u64 = 64 * 1024;
/// Área para mapeamentos temporários.
pub const SCRATCH: u64 = 0xffff_e800_0000_0000;
/// Registradores de dispositivos, mapeados sem cache.
pub const DEVICES: u64 = 0xffff_ec00_0000_0000;
/// Imagem do kernel. Deve ser igual ao valor em `kernel/kernel.ld`.
pub const KERNEL: u64 = 0xffff_ffff_8000_0000;

/// Limites dos processos. A primeira faixa nunca é mapeada, para que ponteiro
/// nulo sempre falhe. A última página fica de fora para que nenhum endereço de
/// retorno possa cair fora da metade baixa.
pub const USER_MIN: u64 = 0x1_0000;
pub const USER_TOP: u64 = 0x7fff_ffff_f000;

pub const fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

pub const fn align_up(v: u64, a: u64) -> u64 {
    align_down(v + a - 1, a)
}
