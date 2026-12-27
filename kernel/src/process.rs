//! Processos e escalonador.
//!
//! A tarefa 0 é o próprio kernel (autoteste e console). As demais são programas,
//! cada um com seu espaço de endereços e sua pilha de kernel. O relógio
//! interrompe programas a cada tique; código do kernel nunca é interrompido por
//! outra tarefa, só cede a vez quando quer.

use crate::arch::{cpu, input, timer, trap};
use crate::mm::space::AddressSpace;
use crate::mm::stack::KernelStack;
use crate::sync::Lock;
use crate::{console, disk, log, mm, tty};
use abi::{Fault, Host, LoadError, Memory, Outcome, Process, Services, Subsystem};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use base::bootinfo::{BootInfo, Program};
use base::layout::USER_TOP;
use core::sync::atomic::{AtomicU64, Ordering};
use fs::{Files, FsError};

pub static SUBSYSTEMS: [&dyn Subsystem; 2] = [&nt::Nt, &linux::Linux];
static PROGRAMS: Lock<&[Program]> = Lock::new(&[]);
static BOOT_TIME: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ready,
    WaitingInput,
    SleepingUntil(u64),
    Exited(i32),
}

/// Parte de um processo que as chamadas de sistema usam. Sai da tarefa durante
/// cada chamada, para que o escalonador não fique travado enquanto ela espera.
struct User {
    space: AddressSpace,
    process: Box<dyn Process>,
}

struct Task {
    pid: u32,
    name: String,
    state: State,
    killed: bool,
    /// RSP salvo enquanto a tarefa não está rodando.
    rsp: u64,
    root: u64,
    fs_base: u64,
    gs_base: u64,
    fpu: Box<cpu::FpuState>,
    user: Option<User>,
    /// `None` só na tarefa 0, que usa a pilha de boot.
    stack: Option<KernelStack>,
}

impl Task {
    fn runnable(&self) -> bool {
        match self.state {
            State::Exited(_) => false,
            _ if self.killed => true,
            State::Ready => true,
            State::WaitingInput => input::pending(),
            State::SleepingUntil(t) => timer::ticks() >= t,
        }
    }
}

struct Scheduler {
    // Em caixas, para que cada tarefa tenha endereço fixo durante uma troca.
    #[allow(clippy::vec_box)]
    tasks: Vec<Box<Task>>,
    current: usize,
    last_pid: u32,
}

static SCHEDULER: Lock<Scheduler> = Lock::new(Scheduler { tasks: Vec::new(), current: 0, last_pid: 0 });

pub fn init(info: &'static BootInfo) {
    *PROGRAMS.lock() = info.programs();
    BOOT_TIME.store(info.boot_time, Ordering::Relaxed);
    SCHEDULER.lock().tasks.push(Box::new(Task {
        pid: 0,
        name: String::from("kernel"),
        state: State::Ready,
        killed: false,
        rsp: 0,
        root: mm::kernel_root(),
        fs_base: 0,
        gs_base: 0,
        fpu: Box::new(cpu::FpuState::new()),
        user: None,
        stack: None,
    }));
}

/// Hora atual, em segundos desde 1970.
pub fn now() -> u64 {
    BOOT_TIME.load(Ordering::Relaxed) + timer::uptime_ns() / 1_000_000_000
}

pub fn programs() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    PROGRAMS.lock().iter().map(|p| {
        // SAFETY: o carregador deixou o arquivo em memória que nunca é reutilizada.
        let data = unsafe { core::slice::from_raw_parts(mm::phys_to_virt(p.phys), p.size as usize) };
        (p.name(), data)
    })
}

/// Programas que o usuário pode chamar: tudo, menos as bibliotecas.
pub fn commands() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    programs().filter(|p| !p.0.ends_with(".dll"))
}

/// Executa `f` com a tarefa atual. `f` não pode ceder a vez.
fn current<R>(f: impl FnOnce(&mut Task) -> R) -> R {
    let mut s = SCHEDULER.lock();
    let i = s.current;
    f(&mut s.tasks[i])
}

/// Passa a vez a outra tarefa pronta. Devolve `false`, sem efeito, se não houver.
pub fn yield_now() -> bool {
    let irq = cpu::disable_interrupts();
    let switch = {
        let mut s = SCHEDULER.lock();
        let (n, now) = (s.tasks.len(), s.current);
        (1..n).map(|i| (now + i) % n).find(|&i| s.tasks[i].runnable()).map(|next| {
            s.current = next;
            let old = &mut *s.tasks[now];
            old.fpu.save();
            let save = &raw mut old.rsp;
            let new = &mut *s.tasks[next];
            if !matches!(new.state, State::Exited(_)) {
                new.state = State::Ready;
            }
            new.fpu.restore();
            cpu::set_fs_base(new.fs_base);
            cpu::set_gs_base(new.gs_base);
            // SAFETY: toda tabela copia a metade alta do kernel.
            unsafe { cpu::set_page_table_root(new.root) };
            // A tarefa 0 nunca volta ao modo usuário, então não usa este valor.
            (save, new.rsp, new.stack.as_ref().map_or(0, KernelStack::top))
        })
    };
    let switched = switch.is_some();
    if let Some((save, rsp, top)) = switch {
        // SAFETY: interrupções desligadas; as tarefas ficam em caixas e só `reap`,
        // que roda na tarefa 0, as destrói, e nunca a que está rodando.
        unsafe { trap::switch(save, rsp, top) };
    }
    if irq {
        cpu::enable_interrupts();
    }
    switched
}

/// Suspende o programa atual até `state` ser satisfeito. `false` se foi interrompido.
fn block(state: State) -> bool {
    current(|t| t.state = state);
    // Só volta quando escolhida de novo; a tarefa 0 está sempre pronta.
    yield_now();
    !current(|t| t.killed)
}

fn exit(code: i32) -> ! {
    // Pode esperar o disco, então precisa vir antes de marcar o fim.
    if let Some(mut user) = current(|t| t.user.take()) {
        user.process.finish(&mut disk::Shared);
        current(|t| t.user = Some(user));
    }
    current(|t| t.state = State::Exited(code));
    loop {
        yield_now();
    }
}

pub fn exit_if_killed() {
    if current(|t| t.killed) {
        exit(130);
    }
}

/// Ctrl+C: encerra todos os programas. Chamado por interrupção.
pub fn interrupt_all() {
    for t in SCHEDULER.lock().tasks.iter_mut().skip(1) {
        t.killed = true;
    }
}

/// Exceção causada por um programa: encerra-o com o código que o Linux usaria.
pub fn fault(vector: u64, error: u64, rip: u64, addr: u64) -> ! {
    let (pid, name) = current(|t| (t.pid, t.name.clone()));
    let fault = match (vector, error) {
        (0, _) => Fault::Divide,
        (1 | 3, _) => Fault::Breakpoint,
        (6, _) => Fault::IllegalInstruction,
        (16 | 19, _) => Fault::Float,
        (17, _) => Fault::Alignment,
        // `int 0x29` sem permissão: o erro traz o número do vetor.
        (13, 0x14a) => Fault::FailFast,
        _ => Fault::Access,
    };
    let code = current(|t| t.user.as_ref().map_or(-1, |u| u.process.fault_code(fault)));
    let addr = if vector == 14 { addr } else { 0 };
    log!("processo {pid} ({name}) encerrado: exceção {vector}, erro {error:#x}, rip {rip:#x}, endereço {addr:#x}");
    drop(name);
    exit(code)
}

#[derive(Debug, PartialEq)]
pub enum SpawnError {
    NotFound,
    UnknownFormat,
    NoMemory,
    Disk,
    Load(LoadError),
}

/// Maior programa aceito do disco de dados.
const MAX_IMAGE: u64 = 64 << 20;

/// Caminho digitado, em qualquer dos dois estilos, no formato interno.
pub fn resolve(cwd: &str, typed: &str) -> String {
    let typed = typed.strip_prefix("C:").or(typed.strip_prefix("c:")).unwrap_or(typed);
    fs::path::join(cwd, &typed.replace('\\', "/"))
}

/// Cria um processo a partir de uma linha como `ola um dois`. O programa é procurado
/// no disco de boot e depois, a partir de `cwd`, no disco de dados.
pub fn spawn(line: &str, cwd: &str) -> Result<u32, SpawnError> {
    let mut args: Vec<&str> = line.split_whitespace().collect();
    let name = *args.first().ok_or(SpawnError::NotFound)?;
    let from_disk;
    let mut path = String::from(name);
    let image = match programs().find(|p| p.0.eq_ignore_ascii_case(name)) {
        Some(p) => p.1,
        None => {
            path = resolve(cwd, name);
            from_disk = disk::read_file(&path, MAX_IMAGE).map_err(|e| match e {
                FsError::TooLarge => SpawnError::NoMemory,
                FsError::Io | FsError::Corrupt => SpawnError::Disk,
                _ => SpawnError::NotFound,
            })?;
            &from_disk
        }
    };
    let (personality, _) = abi::identify(image).ok_or(SpawnError::UnknownFormat)?;
    let subsystem = SUBSYSTEMS.iter().find(|s| s.personality() == personality).ok_or(SpawnError::UnknownFormat)?;

    args[0] = &path;
    let mut space = AddressSpace::new().ok_or(SpawnError::NoMemory)?;
    let program = subsystem.load(image, &args, cwd, &mut space, &mut Boot).map_err(SpawnError::Load)?;
    assert!(program.entry < USER_TOP && program.stack < USER_TOP && program.gs_base < USER_TOP);
    let stack = KernelStack::new().ok_or(SpawnError::NoMemory)?;
    // SAFETY: pilha recém-criada.
    let rsp = unsafe { trap::prepare_stack(stack.top(), program.entry, program.stack) };

    let mut s = SCHEDULER.lock();
    s.last_pid += 1;
    let pid = s.last_pid;
    s.tasks.push(Box::new(Task {
        pid,
        name: String::from(name),
        state: State::Ready,
        killed: false,
        rsp,
        root: space.root(),
        fs_base: 0,
        gs_base: program.gs_base,
        fpu: Box::new(cpu::FpuState::new()),
        user: Some(User { space, process: program.process }),
        stack: Some(stack),
    }));
    Ok(pid)
}

/// Retira um processo já encerrado e devolve seu código de saída.
fn reap(pid: u32) -> Option<i32> {
    let (task, code) = {
        let mut s = SCHEDULER.lock();
        assert!(s.current == 0, "só a tarefa 0 recolhe processos");
        let i = s.tasks.iter().position(|t| t.pid == pid)?;
        let State::Exited(code) = s.tasks[i].state else { return None };
        (s.tasks.remove(i), code)
    };
    drop(task); // devolve memória, fora da trava
    Some(code)
}

/// Roda os programas até `pid` terminar, ou até `deadline` (em tiques).
pub fn wait_until(pid: u32, deadline: u64) -> Option<i32> {
    loop {
        if let Some(code) = reap(pid) {
            return Some(code);
        }
        if timer::ticks() >= deadline {
            return None;
        }
        idle();
    }
}

pub fn wait(pid: u32) -> i32 {
    let code = wait_until(pid, u64::MAX).unwrap_or(-1);
    tty::discard();
    code
}

pub fn kill(pid: u32) {
    if let Some(t) = SCHEDULER.lock().tasks.iter_mut().find(|t| t.pid == pid && pid != 0) {
        t.killed = true;
    }
}

/// Dá a vez aos programas ou, se nenhum puder rodar, dorme até algo acontecer.
fn idle() {
    cpu::disable_interrupts();
    if yield_now() {
        cpu::enable_interrupts();
    } else {
        cpu::enable_and_wait();
    }
}

/// Entrada de toda chamada de sistema, com interrupções desligadas.
pub extern "sysv64" fn syscall(f: &mut trap::Frame) {
    let mut user = current(|t| t.user.take()).expect("chamada de sistema sem processo");
    let outcome = user.process.syscall(&f.syscall_regs(), &mut Sys { space: &mut user.space, files: disk::Shared });
    current(|t| t.user = Some(user));
    match outcome {
        Outcome::Return(v) => f.set_result(v),
        Outcome::Exit(code) => exit(code),
    }
    exit_if_killed();
}

/// Serviços disponíveis também antes de o processo existir.
struct Boot;

impl Host for Boot {
    fn random(&mut self, buf: &mut [u8]) -> bool {
        cpu::random(buf)
    }
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        programs().find(|p| p.0.eq_ignore_ascii_case(name)).map(|p| p.1)
    }
}

impl Host for Sys<'_> {
    fn random(&mut self, buf: &mut [u8]) -> bool {
        Boot.random(buf)
    }
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        Boot.file(name)
    }
}

struct Sys<'a> {
    space: &'a mut AddressSpace,
    files: disk::Shared,
}

impl Services for Sys<'_> {
    fn memory(&mut self) -> &mut dyn Memory {
        self.space
    }
    fn files(&mut self) -> &mut dyn Files {
        &mut self.files
    }
    fn pid(&self) -> u32 {
        current(|t| t.pid)
    }
    fn console_write(&mut self, data: &[u8]) {
        console::write_bytes(data);
    }
    fn console_read(&mut self, buf: &mut [u8]) -> usize {
        tty::read_bytes(buf, || block(State::WaitingInput))
    }
    fn console_size(&self) -> (u16, u16) {
        console::size()
    }
    fn uptime_ns(&self) -> u64 {
        timer::uptime_ns()
    }
    fn boot_time(&self) -> u64 {
        BOOT_TIME.load(Ordering::Relaxed)
    }
    fn sleep_ns(&mut self, ns: u64) {
        let ticks = ns.div_ceil(1_000_000_000 / timer::HZ);
        // Um tique a mais: o atual já começou, e nunca se dorme menos que o pedido.
        let extra = u64::from(ticks > 0);
        block(State::SleepingUntil(timer::ticks().saturating_add(ticks + extra)));
    }
    fn yield_now(&mut self) {
        yield_now();
    }
    fn set_tls(&mut self, addr: u64) -> bool {
        let ok = addr < USER_TOP;
        if ok {
            current(|t| t.fs_base = addr);
            cpu::set_fs_base(addr);
        }
        ok
    }
    fn log_unknown(&mut self, number: u64) {
        log!("processo {} usou a chamada {number}, que ainda não existe", self.pid());
    }
}
