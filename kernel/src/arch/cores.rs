//! Os núcleos do processador, e a vez de cada um no kernel.
//!
//! Programas rodam em todos ao mesmo tempo. O código do kernel, em um só: quem chega de um
//! programa espera a vez em `enter`, e ela acaba quando o núcleo volta a um programa,
//! dorme, ou a cede de propósito enquanto espera um aparelho. É por isso que o resto do
//! kernel pode ignorar que há outros núcleos.
//!
//! O número de um núcleo é a posição dele nas tabelas daqui, e o primeiro é o que iniciou a
//! máquina. Vem do registrador de tarefa, que só o kernel lê, e assim nada depende de qual
//! base de GS está em uso.

use super::{apic, cpu, gdt};
use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

/// Um bit para cada em `IDLE` e nas máscaras de afinidade.
pub const MAX: usize = 64;

/// O que cada núcleo tem de só seu. A entrada de `syscall` usa os dois primeiros campos
/// pela posição.
#[repr(C, align(64))]
pub struct Core {
    /// Pilha do programa, só durante a entrada.
    user_rsp: AtomicU64,
    /// Topo da pilha de kernel da tarefa atual.
    kernel_rsp: AtomicU64,
    /// Tabela de páginas em uso.
    root: AtomicU64,
    /// Número no APIC.
    apic: AtomicU32,
    /// Pediram que esqueça as traduções de endereços guardadas.
    flush: AtomicBool,
}
pub const USER_RSP: usize = core::mem::offset_of!(Core, user_rsp);
pub const KERNEL_RSP: usize = core::mem::offset_of!(Core, kernel_rsp);

static CORES: [Core; MAX] = [const {
    Core {
        user_rsp: AtomicU64::new(0),
        kernel_rsp: AtomicU64::new(0),
        root: AtomicU64::new(0),
        apic: AtomicU32::new(0),
        flush: AtomicBool::new(false),
    }
}; MAX];

/// Quantos funcionam. Os números deles são os primeiros.
static COUNT: AtomicU32 = AtomicU32::new(1);
/// Número do núcleo que está no kernel, mais um. Zero = ninguém. O primeiro já começa nele.
static OWNER: AtomicU32 = AtomicU32::new(1);
/// Os que dormem à espera de trabalho, um bit para cada.
static IDLE: AtomicU64 = AtomicU64::new(0);
/// A próxima interrupção não mascarável é um pedido para parar de vez.
static STOPPING: AtomicBool = AtomicBool::new(false);

pub fn stopping() -> bool {
    STOPPING.load(Ordering::SeqCst)
}

pub fn count() -> usize {
    COUNT.load(Ordering::Relaxed) as usize
}

/// Número deste núcleo. Só muda, para quem pergunta, em uma troca de tarefas.
pub fn me() -> usize {
    let selector: u16;
    // SAFETY: apenas leitura.
    unsafe { asm!("str {:x}", out(reg) selector, options(nomem, nostack, preserves_flags)) };
    gdt::core_of(selector)
}

fn this() -> &'static Core {
    &CORES[me()]
}

/// Chamado por cada núcleo com a sua GDT já carregada.
pub fn init() {
    let core = this();
    core.root.store(cpu::page_table_root(), Ordering::Relaxed);
    cpu::set_entry_base(core as *const Core as u64);
}

/// Guarda os números no APIC, do primeiro núcleo e dos que ainda vão ser acordados.
pub fn set_apic(core: usize, id: u32) {
    CORES[core].apic.store(id, Ordering::Relaxed);
}

/// O núcleo `core` está pronto. Chamado por ele mesmo.
pub fn ready(core: usize) {
    COUNT.store(core as u32 + 1, Ordering::Release);
}

/// Para todos os outros, onde estiverem. O que eles faziam não continua.
pub fn stop_others() {
    if me() == 0 {
        apic::rest_others();
    } else {
        // O pedido de repouso faria o primeiro núcleo reiniciar a máquina.
        STOPPING.store(true, Ordering::SeqCst);
        apic::interrupt_others();
    }
    COUNT.store(1, Ordering::Relaxed);
    IDLE.store(0, Ordering::Relaxed);
}

// ---- a vez no kernel ----

/// Espera a vez deste núcleo. `false` se ela já era dele. Interrupções desligadas.
pub fn enter() -> bool {
    let me = me() as u32 + 1;
    if OWNER.load(Ordering::Relaxed) == me {
        return false;
    }
    while OWNER.compare_exchange_weak(0, me, Ordering::Acquire, Ordering::Relaxed).is_err() {
        while OWNER.load(Ordering::Relaxed) != 0 {
            // Quem está no kernel pode estar esperando justamente por isto.
            serve_flush();
            core::hint::spin_loop();
        }
    }
    true
}

/// A vez é deste núcleo?
pub fn inside() -> bool {
    OWNER.load(Ordering::Relaxed) == me() as u32 + 1
}

/// Entrega a vez. Antes, chama outros núcleos se há trabalho para eles.
pub fn leave() {
    crate::process::share_work();
    OWNER.store(0, Ordering::Release);
}

/// Deixa os outros passarem à frente e volta. Quem chama está esperando algo e não pode
/// contar que nada mudou.
pub fn give_way() {
    let irq = cpu::disable_interrupts();
    leave();
    if irq {
        cpu::enable_interrupts();
    }
    for _ in 0..8 {
        core::hint::spin_loop();
    }
    cpu::disable_interrupts();
    enter();
    if irq {
        cpu::enable_interrupts();
    }
}

/// Dorme até uma interrupção. Chamado, e volta, com as interrupções desligadas.
pub fn sleep() {
    let bit = 1 << me();
    IDLE.fetch_or(bit, Ordering::Relaxed);
    leave();
    cpu::enable_and_wait();
    cpu::disable_interrupts();
    enter();
    IDLE.fetch_and(!bit, Ordering::Relaxed);
}

/// Núcleos que dormem.
pub fn idle() -> u64 {
    IDLE.load(Ordering::Relaxed)
}

/// Acorda um núcleo que dorme. `false` se ele já não dormia.
pub fn wake(core: usize) -> bool {
    let asleep = IDLE.fetch_and(!(1 << core), Ordering::Relaxed) & 1 << core != 0;
    if asleep {
        apic::send(CORES[core].apic.load(Ordering::Relaxed), apic::WAKE_VECTOR.into());
    }
    asleep
}

// ---- tarefas e tabelas de páginas ----

/// Pilha em que este núcleo entra no kernel vindo do programa.
pub fn set_kernel_stack(top: u64) {
    this().kernel_rsp.store(top, Ordering::Relaxed);
    gdt::set_kernel_stack(me(), top);
}

/// Troca a tabela de páginas deste núcleo.
///
/// # Safety
/// `root` deve mapear o kernel de forma idêntica à tabela atual.
pub unsafe fn load_root(root: u64) {
    // SAFETY: responsabilidade de quem chama.
    unsafe { cpu::set_page_table_root(root) };
    // Só agora: até aqui este núcleo ainda podia usar a anterior.
    this().root.store(root, Ordering::Relaxed);
}

/// Algum núcleo está com esta tabela?
pub fn uses(root: u64) -> bool {
    CORES[..count()].iter().any(|c| c.root.load(Ordering::Relaxed) == root)
}

/// Faz os outros núcleos que rodam o espaço `root` esquecerem as traduções dele. Ao voltar,
/// nenhum alcança mais uma página que tenha saído das tabelas.
///
/// Só espaços de programas precisam disto. Dos endereços do kernel, os únicos que saem das
/// tabelas são os das pilhas de tarefas, e um núcleo só usa uma depois de recarregar a tabela
/// inteira, na troca de tarefas, ou de a criar, com `mm::map_page`.
pub fn flush_others(root: u64) {
    let me = me();
    let others =
        || CORES[..count()].iter().enumerate().filter(|&(i, c)| i != me && c.root.load(Ordering::Relaxed) == root);
    // As tabelas já alteradas ficam visíveis antes dos pedidos.
    fence(Ordering::SeqCst);
    for (_, c) in others() {
        c.flush.store(true, Ordering::SeqCst);
        apic::send(c.apic.load(Ordering::Relaxed), apic::FLUSH_VECTOR.into());
    }
    for (_, c) in others() {
        while c.flush.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }
}

/// Atende um pedido de `flush_others`. Não precisa da vez no kernel.
pub fn serve_flush() {
    let flush = &this().flush;
    if flush.load(Ordering::Acquire) {
        cpu::flush_all();
        flush.store(false, Ordering::Release);
    }
}
