//! Exceções e interrupções.

use super::gdt::{self, TablePointer};
use super::{apic, cores, cpu, input, timer};
use crate::{println, process, usb};
use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, Ordering};

/// Estado salvo na pilha pelos stubs abaixo, na ordem da memória.
#[repr(C)]
#[derive(Clone, Default)]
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
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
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
.global trap_return
trap_return:
    movq %rsp, %rdi
    call {leaving}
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

// Entrada de `syscall`: o processador não troca a pilha nem empilha nada. Montamos
// o mesmo quadro de uma interrupção e saímos por `iretq`. É mais lento que `sysretq`,
// que tem uma falha conhecida com endereços de retorno não canônicos.
// A base de GS do núcleo só vale entre os dois `swapgs`, com interrupções desligadas.
.balign 16
.global syscall_entry
syscall_entry:
    swapgs
    movq %rsp, %gs:{user_rsp}
    movq %gs:{kernel_rsp}, %rsp
    pushq ${user_data}
    pushq %gs:{user_rsp}
    swapgs
    pushq %r11
    pushq ${user_code}
    pushq %rcx
    pushq $0
    pushq $256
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
    movq %rsp, %rdi
    call {syscall}
    jmp trap_return

// switch_stacks(salvar_em: *mut u64, nova: u64)
.balign 16
.global switch_stacks
switch_stacks:
    pushq %rbx
    pushq %rbp
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15
    movq %rsp, (%rdi)
    movq %rsi, %rsp
    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %rbp
    popq %rbx
    ret
"#,
    handler = sym handle,
    syscall = sym syscall,
    leaving = sym leaving,
    user_rsp = const cores::USER_RSP,
    kernel_rsp = const cores::KERNEL_RSP,
    user_data = const gdt::USER_DATA,
    user_code = const gdt::USER_CODE,
    options(att_syntax)
);

unsafe extern "C" {
    static trap_stubs: [[u8; 16]; 256];
    fn trap_return();
    fn syscall_entry();
    fn switch_stacks(save: *mut u64, next: u64);
}

impl Frame {
    pub fn user_mode(&self) -> bool {
        self.cs & 3 == 3
    }
    pub fn syscall_regs(&self) -> abi::SyscallRegs {
        abi::SyscallRegs {
            rax: self.rax,
            rdi: self.rdi,
            rsi: self.rsi,
            rdx: self.rdx,
            r10: self.r10,
            r8: self.r8,
            r9: self.r9,
            rsp: self.rsp,
        }
    }
    pub fn set_result(&mut self, v: u64) {
        self.rax = v;
    }
    /// Na ordem de `abi::Context::general`.
    fn general(&mut self) -> [&mut u64; 16] {
        let Self { r15, r14, r13, r12, r11, r10, r9, r8, rbp, rdi, rsi, rdx, rcx, rbx, rax, rsp, .. } = self;
        [rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8, r9, r10, r11, r12, r13, r14, r15]
    }
    /// Registradores do programa. Os de ponto flutuante são os atuais do processador.
    pub fn context(&mut self) -> abi::Context {
        let mut fpu = cpu::FpuState::new();
        fpu.save();
        abi::Context { general: self.general().map(|r| *r), rip: self.rip, flags: self.rflags, float: *fpu.bytes() }
    }
    /// Recusa um endereço de volta que faria o próprio `iretq` falhar no kernel, e só
    /// aceita os bits de estado que um programa já pode mudar sozinho.
    pub fn set_context(&mut self, c: &abi::Context) -> bool {
        const ARITHMETIC_STEP_AND_DIRECTION: u64 = 0xdd5;
        if c.rip >= base::layout::USER_TOP {
            return false;
        }
        self.general().into_iter().zip(c.general).for_each(|(r, v)| *r = v);
        self.rip = c.rip;
        self.rflags = 0x202 | c.flags & ARITHMETIC_STEP_AND_DIRECTION;
        cpu::FpuState::from_program(c.float).restore();
        true
    }
    /// Quadro de um programa que vai começar em `entry`.
    pub fn new(entry: u64, stack: u64, [rcx, rdx]: [u64; 2]) -> Self {
        Self {
            rip: entry,
            rcx,
            rdx,
            cs: gdt::USER_CODE.into(),
            rflags: 0x202, // só interrupções ligadas
            rsp: stack,
            ss: gdt::USER_DATA.into(),
            ..Self::default()
        }
    }
    /// Cópia para uma thread nova, que sai da mesma chamada com zero, em outra pilha.
    pub fn fork(&self, stack: u64) -> Self {
        Self { rax: 0, rsp: stack, ..self.clone() }
    }
}

/// Prepara uma pilha de kernel nova para que a primeira troca para ela entre no
/// programa com o estado de `frame`. Devolve o valor inicial de RSP.
///
/// # Safety
/// `top` deve ser o topo de uma pilha gravável e sem uso.
pub unsafe fn prepare_stack(top: u64, frame: Frame) -> u64 {
    let at = top - size_of::<Frame>() as u64;
    // Seis registradores zerados e o endereço de retorno de `switch_stacks`.
    let rsp = at - 7 * 8;
    // SAFETY: garantido por quem chama.
    unsafe {
        (at as *mut Frame).write(frame);
        (rsp as *mut [u64; 7]).write([0, 0, 0, 0, 0, 0, trap_return as *const () as u64]);
    }
    rsp
}

/// Troca de pilha de kernel. Volta quando alguém trocar de novo para esta.
///
/// # Safety
/// Interrupções desligadas; `next` salvo por esta função ou por `prepare_stack`;
/// `top` é o topo da pilha de `next`.
pub unsafe fn switch(save: *mut u64, next: u64, top: u64) {
    cores::set_kernel_stack(top);
    // SAFETY: garantido por quem chama.
    unsafe { switch_stacks(save, next) }
}

struct Idt(UnsafeCell<[[u64; 2]; 256]>);
// SAFETY: escrita uma única vez em `init`, antes de os outros núcleos começarem e sem
// interrupções; depois, só o processador a lê.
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
            // Porta de interrupção presente. Só `int3` pode ser usada por programas.
            let gate = if v == 3 { 0xee } else { 0x8e };
            e[0] = (h & 0xffff)
                | u64::from(gdt::KERNEL_CODE) << 16
                | u64::from(ist) << 32
                | gate << 40
                | (h >> 16 & 0xffff) << 48;
            e[1] = h >> 32;
        }
    }
    load();
}

/// Passa este núcleo a usar a tabela, que é a mesma para todos.
pub fn load() {
    // SAFETY: ver `Idt`.
    unsafe {
        let ptr = TablePointer { limit: size_of::<[[u64; 2]; 256]>() as u16 - 1, base: IDT.0.get() as u64 };
        asm!("lidt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));
    }
    cpu::enable_syscall(syscall_entry as *const () as u64);
}

/// Onde retomar se um acesso feito de propósito falhar; zero = nenhum.
static FIXUP: AtomicU64 = AtomicU64::new(0);
static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);

pub fn breakpoints() -> u64 {
    BREAKPOINTS.load(Ordering::Relaxed)
}

extern "sysv64" fn syscall(f: &mut Frame) {
    cores::enter();
    process::syscall(f);
}

/// Última coisa antes de voltar a um programa. Quem interrompeu o próprio kernel já fez a
/// sua parte em `handle`.
extern "sysv64" fn leaving(f: &Frame) {
    // `FLUSH_VECTOR` é atendido sem a vez.
    if f.user_mode() && cores::inside() {
        cores::leave();
    }
}

extern "sysv64" fn handle(f: &mut Frame) {
    cpu::clear_ac();
    match f.vector {
        // Podem ter chegado em qualquer ponto, até com outro núcleo no kernel.
        2 if cores::stopping() => cpu::halt_forever(),
        2 | 8 | 18 => fatal(f),
        v if v == apic::FLUSH_VECTOR.into() => {
            cores::serve_flush();
            return apic::end();
        }
        _ => {}
    }
    let entered = cores::enter();
    handle_inside(f);
    // Interrompido enquanto o kernel esperava sem a vez.
    if entered && !f.user_mode() {
        cores::leave();
    }
}

fn handle_inside(f: &mut Frame) {
    // Falhas de um programa encerram só o programa. NMI, falha dupla e erro de
    // hardware nunca são culpa dele.
    if f.user_mode() && f.vector < 32 {
        // Lido já: outra tarefa pode causar outra falha antes do fim desta.
        let addr = cpu::cr2();
        if f.vector != 14 || !process::page_in(addr, f.error) {
            process::fault(f, addr);
        }
        return;
    }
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
            let irq = v as u8 - apic::FIRST;
            match irq {
                0 if cores::me() == 0 => {
                    timer::tick();
                    // Também aqui, para o caso de as interrupções deles não chegarem.
                    input::poll_ps2();
                    input::poll_serial();
                    usb::poll();
                    crate::sound::refill();
                    crate::gpu::refresh();
                }
                1 | 12 => input::poll_ps2(),
                4 => input::poll_serial(),
                _ => {}
            }
            apic::end();
            if f.user_mode() {
                if irq == 0 {
                    // O kernel não estava no meio de nada.
                    if cores::me() == 0 {
                        crate::net::poll();
                    }
                    process::yield_now();
                }
                process::settle(f);
            }
        }
        // De ninguém: algo que o firmware deixou ligado. Sem confirmação, o APIC deixaria
        // de entregar o relógio. O vetor espúrio é a exceção.
        v => {
            if v != u64::from(apic::SPURIOUS_VECTOR) {
                apic::end();
            }
        }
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
