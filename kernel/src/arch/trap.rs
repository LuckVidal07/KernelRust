//! Exceções e interrupções.

use super::gdt::{self, TablePointer};
use super::{cpu, input, pic, timer};
use crate::println;
use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, Ordering};

/// Estado salvo na pilha pelos stubs abaixo, na ordem da memória.
#[repr(C)]
pub struct Frame {
    r15: u64,
    r14: u64,
    r13: u64,
    r12: u64,
    r11: u64,
    r10: u64,
    r9: u64,
    r8: u64,
    rbp: u64,
    rdi: u64,
    rsi: u64,
    rdx: u64,
    rcx: u64,
    rbx: u64,
    rax: u64,
    vector: u64,
    error: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
    rsp: u64,
    ss: u64,
}

// Um stub de 16 bytes por vetor. O processador só empilha código de erro em
// alguns vetores; nos demais empilhamos zero para que o formato seja um só.
global_asm!(
    r#"
.section .text.trap, "ax", @progbits
.balign 16
trap_stubs:
.set v, 0
.rept 256
    .balign 16
    .if (v == 8) || (v >= 10 && v <= 14) || (v == 17) || (v == 21) || (v == 29) || (v == 30)
    .else
        pushq $0
    .endif
    pushq $v
    jmp trap_common
    .set v, v + 1
.endr

trap_common:
    pushq %rax
    pushq %rbx
    pushq %rcx
    pushq %rdx
    pushq %rsi
    pushq %rdi
    pushq %rbp
    pushq %r8
    pushq %r9
    pushq %r10
    pushq %r11
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15
    cld
    movq %rsp, %rdi
    call {handler}
    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %r11
    popq %r10
    popq %r9
    popq %r8
    popq %rbp
    popq %rdi
    popq %rsi
    popq %rdx
    popq %rcx
    popq %rbx
    popq %rax
    addq $16, %rsp
    iretq
"#,
    handler = sym handle,
    options(att_syntax)
);

unsafe extern "C" {
    static trap_stubs: [[u8; 16]; 256];
}

struct Idt(UnsafeCell<[[u64; 2]; 256]>);
// SAFETY: escrita uma única vez em `init`, com um só núcleo e sem interrupções.
unsafe impl Sync for Idt {}
static IDT: Idt = Idt(UnsafeCell::new([[0; 2]; 256]));

pub fn init() {
    // SAFETY: ver `Idt`; todos os vetores apontam para stubs válidos.
    unsafe {
        let idt = &mut *IDT.0.get();
        for (v, e) in idt.iter_mut().enumerate() {
            let h = &raw const trap_stubs[v] as u64;
            let ist = match v {
                2 => gdt::IST_NMI,
                8 => gdt::IST_DOUBLE_FAULT,
                18 => gdt::IST_MACHINE_CHECK,
                _ => 0,
            };
            // Porta de interrupção presente, acessível só pelo anel 0.
            e[0] = (h & 0xffff)
                | u64::from(gdt::KERNEL_CODE) << 16
                | u64::from(ist) << 32
                | 0x8e << 40
                | (h >> 16 & 0xffff) << 48;
            e[1] = h >> 32;
        }
        let ptr = TablePointer { limit: size_of_val(idt) as u16 - 1, base: idt.as_ptr() as u64 };
        asm!("lidt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));
    }
}

/// Onde retomar se um acesso feito de propósito falhar; zero = nenhum.
static FIXUP: AtomicU64 = AtomicU64::new(0);
static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);

pub fn breakpoints() -> u64 {
    BREAKPOINTS.load(Ordering::Relaxed)
}

extern "sysv64" fn handle(f: &mut Frame) {
    cpu::clear_ac();
    match f.vector {
        3 => {
            BREAKPOINTS.fetch_add(1, Ordering::Relaxed);
        }
        14 => match FIXUP.swap(0, Ordering::Relaxed) {
            0 => fatal(f),
            resume => {
                f.rip = resume;
                f.rax = 1;
            }
        },
        0..32 => fatal(f),
        v @ 32..48 => {
            let irq = (v - 32) as u8;
            if pic::is_spurious(irq) {
                return;
            }
            match irq {
                0 => timer::tick(),
                1 => input::keyboard_irq(),
                4 => input::serial_irq(),
                _ => {}
            }
            pic::acknowledge(irq);
        }
        // Vetor espúrio do APIC local (0xff): não pede confirmação.
        _ => {}
    }
}

fn fatal(f: &Frame) -> ! {
    let name = match f.vector {
        0 => "divisão por zero",
        2 => "interrupção não mascarável",
        6 => "instrução inválida",
        8 => "falha dupla (provável estouro de pilha)",
        12 => "falha de pilha",
        13 => "violação de proteção",
        14 => "falha de página",
        18 => "erro de hardware",
        _ => "exceção",
    };
    // SAFETY: o código interrompido não volta a rodar.
    unsafe { crate::console::force_unlock() };
    crate::console::set_color(crate::console::ERROR);
    println!("\nExceção {}: {name}, erro {:#x}", f.vector, f.error);
    if f.vector == 14 {
        println!("endereço {:#018x}", cpu::cr2());
    }
    println!("rip {:#018x}  rsp {:#018x}  rflags {:#x}", f.rip, f.rsp, f.rflags);
    println!("rax {:#018x}  rbx {:#018x}  rcx {:#018x}", f.rax, f.rbx, f.rcx);
    println!("rdx {:#018x}  rsi {:#018x}  rdi {:#018x}", f.rdx, f.rsi, f.rdi);
    panic!("exceção não tratada no kernel");
}

/// Tenta regravar o byte que já está em `addr`. Devolve `true` se o processador recusou.
pub fn write_faults(addr: u64) -> bool {
    let failed: u64;
    // SAFETY: regrava o mesmo valor; uma falha é desviada para "2:".
    unsafe {
        asm!(
            "lea {t}, [rip + 2f]",
            "mov [rip + {fixup}], {t}",
            "xor eax, eax",
            "mov {t:l}, [{a}]",
            "mov [{a}], {t:l}",
            "2:",
            t = out(reg) _,
            a = in(reg) addr,
            fixup = sym FIXUP,
            out("rax") failed,
        );
    }
    FIXUP.store(0, Ordering::Relaxed);
    failed != 0
}

/// Tenta executar em `addr`. Devolve `true` se o processador recusou.
///
/// # Safety
/// `addr` deve conter uma instrução `ret`, para o caso de a execução ser aceita.
pub unsafe fn exec_faults(addr: u64) -> bool {
    let failed: u64;
    // SAFETY: a falha é desviada para "2:", que restaura a pilha.
    unsafe {
        asm!(
            "mov r12, rsp",
            "lea {t}, [rip + 2f]",
            "mov [rip + {fixup}], {t}",
            "xor eax, eax",
            "call {a}",
            "2:",
            "mov rsp, r12",
            t = out(reg) _,
            a = in(reg) addr,
            fixup = sym FIXUP,
            out("rax") failed,
            out("r12") _,
        );
    }
    FIXUP.store(0, Ordering::Relaxed);
    failed != 0
}
