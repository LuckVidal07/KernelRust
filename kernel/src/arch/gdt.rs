//! Segmentos e pilhas de emergência.
//!
//! A tabela é uma só para todos os núcleos. O que cada um tem de seu é o TSS, e o seletor
//! dele serve também para um núcleo saber qual é.
//!
//! A ordem dos segmentos de usuário (dados antes de código) é a exigida pela
//! instrução `sysret`, que as duas camadas de compatibilidade usarão.

use super::cores;
use alloc::boxed::Box;
use core::arch::asm;
use core::cell::UnsafeCell;

pub const KERNEL_CODE: u16 = 0x08;
pub const KERNEL_DATA: u16 = 0x10;
pub const USER_DATA: u16 = 0x18 | 3;
pub const USER_CODE: u16 = 0x20 | 3;
/// Do primeiro núcleo. Cada descritor ocupa duas entradas.
const TSS: u16 = 0x28;
const ENTRIES: usize = 5 + 2 * cores::MAX;

/// Pilhas separadas (IST) para falhas em que a pilha atual pode estar ruim.
pub const IST_DOUBLE_FAULT: u8 = 1;
pub const IST_NMI: u8 = 2;
pub const IST_MACHINE_CHECK: u8 = 3;
const EMERGENCY_STACK: usize = 16 * 1024;

#[repr(C, packed(4))]
struct Tss {
    _r0: u32,
    rsp: [u64; 3],
    _r1: u64,
    ist: [u64; 7],
    _r2: u64,
    _r3: u16,
    iomap: u16,
}
const _: () = assert!(size_of::<Tss>() == 104);

#[repr(C, align(16))]
struct Stack(UnsafeCell<[u8; EMERGENCY_STACK]>);

struct Global<T>(UnsafeCell<T>);
// SAFETY: cada parte é escrita pelo primeiro núcleo antes de o dono dela começar; depois,
// só o dono a usa.
unsafe impl<T> Sync for Global<T> {}
unsafe impl Sync for Stack {}

static STACKS: [Stack; 3] = [const { Stack(UnsafeCell::new([0; EMERGENCY_STACK])) }; 3];
static TASKS: [Global<Tss>; cores::MAX] = [const {
    Global(UnsafeCell::new(Tss {
        _r0: 0,
        rsp: [0; 3],
        _r1: 0,
        ist: [0; 7],
        _r2: 0,
        _r3: 0,
        iomap: size_of::<Tss>() as u16,
    }))
}; cores::MAX];
static GDT: Global<[u64; ENTRIES]> = Global(UnsafeCell::new({
    let mut t = [0; ENTRIES];
    t[1] = 0x00af_9b00_0000_ffff; // código do kernel
    t[2] = 0x00cf_9300_0000_ffff; // dados do kernel
    t[3] = 0x00cf_f300_0000_ffff; // dados do usuário
    t[4] = 0x00af_fb00_0000_ffff; // código do usuário
    t
}));

#[repr(C, packed)]
pub struct TablePointer {
    pub limit: u16,
    pub base: u64,
}

/// Pilha que o núcleo `core` usa ao entrar no kernel vindo de um programa.
pub fn set_kernel_stack(core: usize, top: u64) {
    // SAFETY: chamado pelo próprio núcleo, com interrupções desligadas; o processador só lê
    // este campo na próxima entrada.
    unsafe { (&raw mut (*TASKS[core].0.get()).rsp[0]).write_unaligned(top) }
}

/// Núcleo a quem pertence um seletor de TSS.
pub fn core_of(selector: u16) -> usize {
    usize::from(selector.saturating_sub(TSS) / 16)
}

/// Monta o TSS e as pilhas de emergência de um núcleo que ainda não começou.
pub fn prepare(core: usize) {
    let stacks = match core {
        // O primeiro núcleo começa antes de haver memória dinâmica.
        0 => &STACKS,
        _ => &*Box::leak(Box::new([const { Stack(UnsafeCell::new([0; EMERGENCY_STACK])) }; 3])),
    };
    // SAFETY: ver `Global`.
    unsafe {
        let mut ist = [0; 7];
        for (slot, s) in ist.iter_mut().zip(stacks) {
            *slot = s.0.get() as u64 + EMERGENCY_STACK as u64;
        }
        let tss = TASKS[core].0.get();
        (*tss).ist = ist;

        let base = tss as u64;
        let limit = size_of::<Tss>() as u64 - 1;
        let gdt = GDT.0.get().cast::<u64>().add(5 + 2 * core);
        gdt.write(limit | (base & 0xff_ffff) << 16 | 0x89 << 40 | (base >> 24 & 0xff) << 56);
        gdt.add(1).write(base >> 32);
    }
}

/// Passa este núcleo, que é o `core`, a usar a tabela.
pub fn load(core: usize) {
    // SAFETY: os seletores carregados existem na tabela, e `prepare` já fez os deste núcleo.
    unsafe {
        let ptr = TablePointer { limit: size_of::<[u64; ENTRIES]>() as u16 - 1, base: GDT.0.get() as u64 };
        asm!(
            "lgdt [{ptr}]",
            "push {code}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ds, {data:e}",
            "mov es, {data:e}",
            "mov ss, {data:e}",
            "mov fs, {zero:e}",
            "mov gs, {zero:e}",
            "ltr {tss:x}",
            ptr = in(reg) &ptr,
            code = in(reg) u64::from(KERNEL_CODE),
            data = in(reg) u32::from(KERNEL_DATA),
            zero = in(reg) 0u32,
            tss = in(reg) TSS + 16 * core as u16,
            tmp = out(reg) _,
        );
    }
}
