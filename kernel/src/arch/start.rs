//! Acorda os outros núcleos do processador.
//!
//! Um núcleo que recebe a chamada começa como o primeiro PC: em 16 bits e em um endereço
//! abaixo de 1 MiB. O carregador reservou lá algumas páginas, onde ficam o código que o leva
//! a 64 bits e uma tabela de páginas provisória, a única que mostra esse código no endereço
//! em que ele começa.

use super::{apic, cores, cpu, gdt, power, timer, trap};
use crate::mm::{self, stack::KernelStack};
use crate::process;
use crate::sync::wait;
use alloc::vec::Vec;
use base::layout::PAGE;
use base::paging::{PRESENT, WRITE};
use core::arch::global_asm;

/// Páginas que o carregador reserva: o código e quatro níveis de tabelas.
const PAGES: u64 = base::bootinfo::LOW_PAGES;
/// Tiques até desistir de um núcleo.
const PATIENCE: u64 = 3 * timer::HZ;

// O que muda a cada boot e a cada núcleo fica no fim e é preenchido antes da chamada. Os
// endereços são relativos ao começo, que é também o começo do segmento de código.
global_asm!(
    r#"
.section .rodata.start, "a", @progbits
.balign 16
.code16
start_code:
    cli
    cld
    movw %cs, %ax
    movw %ax, %ds
    lgdtl start_gdt_pointer - start_code
    movl $0x20, %eax                    // PAE
    movl %eax, %cr4
    movl start_tables - start_code, %eax
    movl %eax, %cr3
    movl $0xc0000080, %ecx              // EFER: modo longo e páginas sem execução
    rdmsr
    orl $0x900, %eax
    wrmsr
    movl $0x80010033, %eax              // páginas e modo protegido; caches ligadas
    movl %eax, %cr0
    ljmpl *(start_jump - start_code)
.code64
start_long:
    movl ${data}, %eax
    movl %eax, %ds
    movl %eax, %es
    movl %eax, %ss
    movq start_stack(%rip), %rsp
    movq start_core(%rip), %rdi
    xorl %ebp, %ebp
    call *start_entry(%rip)
    ud2
.balign 8
start_gdt:
    .quad 0
    .quad 0x00af9b000000ffff
    .quad 0x00cf93000000ffff
start_gdt_pointer:
    .word 23
    .long 0
.balign 8
start_jump:
    .long 0
    .word {code}
.balign 8
start_tables:
    .long 0
.balign 8
start_stack:
    .quad 0
start_core:
    .quad 0
start_entry:
    .quad 0
start_end:
"#,
    code = const gdt::KERNEL_CODE,
    data = const gdt::KERNEL_DATA,
    options(att_syntax)
);

unsafe extern "C" {
    static start_code: u8;
    static start_long: u8;
    static start_gdt: u8;
    static start_gdt_pointer: u8;
    static start_jump: u8;
    static start_tables: u8;
    static start_stack: u8;
    static start_core: u8;
    static start_entry: u8;
    static start_end: u8;
}

/// As páginas reservadas, no endereço físico `.0`.
struct Low(u64);

impl Low {
    fn write<T>(&self, label: *const u8, skip: u64, v: T) {
        let at = self.0 + (label as u64 - &raw const start_code as u64) + skip;
        // SAFETY: rótulo dentro do código copiado para as páginas reservadas, que nenhum
        // núcleo está usando.
        unsafe { mm::phys_to_virt(at).cast::<T>().write_unaligned(v) }
    }

    fn prepare(&self) {
        let len = &raw const start_end as usize - &raw const start_code as usize;
        assert!(len <= PAGE as usize);
        // SAFETY: páginas reservadas pelo carregador só para isto, vistas pela janela de RAM.
        unsafe {
            mm::phys_to_virt(self.0).write_bytes(0, (PAGES * PAGE) as usize);
            mm::phys_to_virt(self.0).copy_from_nonoverlapping(&raw const start_code, len);
        }
        let low = self.0 as u32;
        let label = |l: *const u8| low + (l as u64 - &raw const start_code as u64) as u32;
        self.write(&raw const start_gdt_pointer, 2, label(&raw const start_gdt));
        self.write(&raw const start_jump, 0, label(&raw const start_long));
        self.write(&raw const start_tables, 0, low + PAGE as u32);
        self.write(&raw const start_entry, 0, core_entry as *const () as u64);
        // Na metade de cima, o kernel. Embaixo, só a página do código, sem escrita.
        let table = |n: u64| mm::phys_to_virt(self.0 + n * PAGE).cast::<[u64; 512]>();
        let next = |n: u64| (self.0 + n * PAGE) | PRESENT | WRITE;
        // SAFETY: idem; a tabela do kernel é só lida.
        unsafe {
            (&mut *table(1))[256..]
                .copy_from_slice(&(&*mm::phys_to_virt(mm::kernel_root()).cast::<[u64; 512]>())[256..]);
            (*table(1))[0] = next(2);
            (*table(2))[0] = next(3);
            (*table(3))[0] = next(4);
            (*table(4))[(self.0 / PAGE) as usize] = self.0 | PRESENT;
        }
    }
}

/// Acorda todos os que a máquina anuncia. Depois do relógio e antes de qualquer programa.
/// `low` é o endereço das páginas reservadas, ou zero se não houve onde.
pub fn others(low: u64) {
    cores::set_apic(0, apic::id());
    let mut ids: Vec<u32> = Vec::new();
    for &id in &power::acpi().cpus {
        if id != apic::id() && apic::reaches(id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return;
    }
    if low == 0 {
        return crate::log!("sem memória baixa para acordar os outros núcleos");
    }
    ids.truncate(cores::MAX - 1);
    let low = Low(low);
    low.prepare();
    for (i, id) in ids.into_iter().enumerate() {
        let core = i + 1;
        let Some(stack) = KernelStack::new() else { return crate::log!("sem memória para o núcleo {core}") };
        cores::set_apic(core, id);
        low.write(&raw const start_stack, 0, stack.top());
        low.write(&raw const start_core, 0, core as u64);
        gdt::prepare(core);
        process::add_core(stack);
        let up = || cores::count() > core;
        apic::start(id, low.0);
        // Alguns núcleos só atendem à segunda chamada. Quem já saiu a ignora.
        if !wait(2, up) {
            apic::start(id, low.0);
        }
        if !wait(PATIENCE, up) {
            // Sem saber em que ponto ele parou, os dados do próximo não podem tomar o lugar.
            apic::rest(id);
            return crate::log!("o núcleo {core} (APIC {id}) não respondeu; fico com {core}");
        }
    }
}

/// Onde cada núcleo chega, já em 64 bits e na pilha dele, com interrupções desligadas.
extern "sysv64" fn core_entry(core: usize) -> ! {
    // SAFETY: a tabela provisória é cópia desta, mais a página baixa, que não usamos mais.
    unsafe { cpu::set_page_table_root(mm::kernel_root()) };
    gdt::load(core);
    trap::load();
    cpu::enable_protections();
    cpu::set_memory_types();
    cores::init();
    apic::init_core();
    timer::start();
    cores::ready(core);
    cores::enter();
    process::run_core()
}
