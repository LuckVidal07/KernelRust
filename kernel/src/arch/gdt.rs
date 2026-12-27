//! Segmentos e pilhas de emergência.
//!
//! A ordem dos segmentos de usuário (dados antes de código) é a exigida pela
//! instrução `sysret`, que as duas camadas de compatibilidade usarão.

use core::arch::asm;
use core::cell::UnsafeCell;

pub const KERNEL_CODE: u16 = 0x08;
pub const KERNEL_DATA: u16 = 0x10;
pub const USER_DATA: u16 = 0x18 | 3;
pub const USER_CODE: u16 = 0x20 | 3;
const TSS: u16 = 0x28;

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
// SAFETY: escritos uma única vez em `init`, com um só núcleo e sem interrupções;
// depois, só o processador os usa.
unsafe impl<T> Sync for Global<T> {}
unsafe impl Sync for Stack {}

static STACKS: [Stack; 3] = [const { Stack(UnsafeCell::new([0; EMERGENCY_STACK])) }; 3];
static TSS_DATA: Global<Tss> = Global(UnsafeCell::new(Tss {
    _r0: 0,
    rsp: [0; 3],
    _r1: 0,
    ist: [0; 7],
    _r2: 0,
    _r3: 0,
    iomap: size_of::<Tss>() as u16,
}));
static GDT: Global<[u64; 7]> = Global(UnsafeCell::new([
    0,
    0x00af_9b00_0000_ffff, // código do kernel
    0x00cf_9300_0000_ffff, // dados do kernel
    0x00cf_f300_0000_ffff, // dados do usuário
    0x00af_fb00_0000_ffff, // código do usuário
    0,
    0, // TSS (duas entradas)
]));

#[repr(C, packed)]
pub struct TablePointer {
    pub limit: u16,
    pub base: u64,
}

/// Pilha que o processador usa ao entrar no kernel vindo de um programa.
pub fn set_kernel_stack(top: u64) {
    // SAFETY: chamado com interrupções desligadas; o processador só lê este campo
    // na próxima entrada.
    unsafe { (&raw mut (*TSS_DATA.0.get()).rsp[0]).write_unaligned(top) }
}

pub fn init() {
    // SAFETY: ver `Global`. Os seletores carregados existem na nova tabela.
    unsafe {
        let mut ist = [0; 7];
        for (slot, s) in ist.iter_mut().zip(&STACKS) {
            *slot = s.0.get() as u64 + EMERGENCY_STACK as u64;
        }
        (*TSS_DATA.0.get()).ist = ist;

        let base = TSS_DATA.0.get() as u64;
        let limit = size_of::<Tss>() as u64 - 1;
        let gdt = &mut *GDT.0.get();
        gdt[5] = limit | (base & 0xff_ffff) << 16 | 0x89 << 40 | (base >> 24 & 0xff) << 56;
        gdt[6] = base >> 32;

        let ptr = TablePointer { limit: size_of_val(gdt) as u16 - 1, base: gdt.as_ptr() as u64 };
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
            tss = in(reg) TSS,
            tmp = out(reg) _,
        );
    }
}
