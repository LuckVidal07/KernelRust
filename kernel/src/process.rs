//! Processos, threads e escalonador.
//!
//! A tarefa 0 é o próprio kernel (autoteste e console). As demais são threads de
//! programas, cada uma com sua pilha de kernel; as de um mesmo processo dividem o
//! espaço de endereços e o estado da camada. O relógio interrompe programas a cada
//! tique; código do kernel nunca é interrompido por outra tarefa, só cede a vez
//! quando quer.

use crate::arch::{cpu, input, timer, trap};
use crate::mm::space::{AddressSpace, PageFault};
use crate::mm::stack::KernelStack;
use crate::sync::{Lock, Mutex};
use crate::{console, disk, log, mm, tty};
use abi::{Attempt, Context, Fault, Host, LoadError, Memory, Outcome, Process, Services, Start, Subsystem};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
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
    Waiting { until: Option<u64>, input: bool },
    Exited,
}

/// Parte de um processo que as chamadas de sistema usam, uma por vez.
struct User {
    space: AddressSpace,
    process: Box<dyn Process>,
}

struct Shared {
    pid: u32,
    name: String,
    user: Mutex<User>,
}

/// Processo que ainda não foi recolhido.
struct Record {
    pid: u32,
    threads: usize,
    code: Option<i32>,
}

/// Threads por processo, para conter o uso de memória do kernel.
const MAX_THREADS: usize = 512;

struct Task {
    /// Número da thread. A primeira tem o número do processo.
    tid: u32,
    pid: u32,
    state: State,
    killed: bool,
    /// Alguém acordou a tarefa desde que ela começou a esperar.
    woken: bool,
    /// RSP salvo enquanto a tarefa não está rodando.
    rsp: u64,
    root: u64,
    fs_base: u64,
    gs_base: u64,
    fpu: Box<cpu::FpuState>,
    /// `None` só na tarefa 0.
    process: Option<Arc<Shared>>,
    /// `None` só na tarefa 0, que usa a pilha de boot.
    stack: Option<KernelStack>,
}

impl Task {
    fn runnable(&self) -> bool {
        match self.state {
            State::Exited => false,
            _ if self.killed || self.woken => true,
            State::Ready => true,
            State::Waiting { until, input } => {
                until.is_some_and(|t| timer::uptime_ns() >= t) || input && input::pending()
            }
        }
    }
}

struct Scheduler {
    // Em caixas, para que cada tarefa tenha endereço fixo durante uma troca.
    #[allow(clippy::vec_box)]
    tasks: Vec<Box<Task>>,
    processes: Vec<Record>,
    current: usize,
    last_id: u32,
}

impl Scheduler {
    fn record(&mut self, pid: u32) -> Option<&mut Record> {
        self.processes.iter_mut().find(|r| r.pid == pid)
    }
    fn threads(&mut self, pid: u32) -> impl Iterator<Item = &mut Box<Task>> {
        self.tasks.iter_mut().skip(1).filter(move |t| t.pid == pid)
    }
}

static SCHEDULER: Lock<Scheduler> =
    Lock::new(Scheduler { tasks: Vec::new(), processes: Vec::new(), current: 0, last_id: 0 });

pub fn init(info: &'static BootInfo) {
    *PROGRAMS.lock() = info.programs();
    BOOT_TIME.store(info.boot_time, Ordering::Relaxed);
    SCHEDULER.lock().tasks.push(Box::new(Task {
        tid: 0,
        pid: 0,
        state: State::Ready,
        killed: false,
        woken: false,
        rsp: 0,
        root: mm::kernel_root(),
        fs_base: 0,
        gs_base: 0,
        fpu: Box::new(cpu::FpuState::new()),
        process: None,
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
            new.state = State::Ready;
            new.woken = false;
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
        // SAFETY: interrupções desligadas; as tarefas ficam em caixas e só `sweep`,
        // que roda na tarefa 0, as destrói, e nunca a que está rodando.
        unsafe { trap::switch(save, rsp, top) };
    }
    if irq {
        cpu::enable_interrupts();
    }
    switched
}

/// Suspende a thread atual até a condição ou até ser acordada. `false` se o processo
/// deve terminar.
fn block(until: Option<u64>, input: bool) -> bool {
    current(|t| t.state = State::Waiting { until, input });
    // Só volta quando escolhida de novo; a tarefa 0 está sempre pronta.
    yield_now();
    !current(|t| t.killed)
}

/// Processo da thread atual.
fn process() -> Arc<Shared> {
    current(|t| t.process.clone()).expect("a tarefa 0 não é um programa")
}

/// Encerra o processo atual, com todas as threads. As outras param assim que saírem do
/// kernel ou forem interrompidas.
fn exit(code: i32) -> ! {
    {
        let mut s = SCHEDULER.lock();
        let pid = {
            let i = s.current;
            s.tasks[i].pid
        };
        if let Some(r) = s.record(pid) {
            r.code.get_or_insert(code);
        }
        s.threads(pid).for_each(|t| t.killed = true);
    }
    exit_thread(code)
}

fn exit_thread(code: i32) -> ! {
    let last = {
        let mut s = SCHEDULER.lock();
        let i = s.current;
        let pid = s.tasks[i].pid;
        let r = s.record(pid).expect("processo já recolhido");
        r.threads -= 1;
        let last = r.threads == 0;
        if last {
            r.code.get_or_insert(code);
        }
        last
    };
    if last {
        // Pode esperar o disco, então precisa vir antes de marcar o fim.
        process().user.lock().process.finish(&mut disk::Shared);
    }
    // Daqui em diante nada pode ficar nesta pilha: ela é destruída sem ser desfeita.
    current(|t| t.state = State::Exited);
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

/// Falha de página de um programa. `true` se era só a primeira vez que ele usou uma
/// página sua, que agora tem um quadro.
pub fn page_in(addr: u64, error: u64) -> bool {
    let result = process().user.lock().space.page_in(addr, error & 2 != 0, error & 16 != 0);
    if let Err(PageFault::NoMemory) = result {
        log!("falta memória para o processo {}", current(|t| t.pid));
    }
    result.is_ok()
}

/// Exceção causada por um programa. A camada pode desviá-lo para um tratador dele; senão
/// o programa é encerrado com o código que o sistema de origem usaria.
pub fn fault(f: &mut trap::Frame, addr: u64) {
    let (vector, error, rip) = (f.vector, f.error, f.rip);
    let fault = match (vector, error) {
        (0, _) => Fault::Divide,
        (1, _) => Fault::Step,
        (3, _) => Fault::Breakpoint,
        (6, _) => Fault::IllegalInstruction,
        (16 | 19, _) => Fault::Float,
        (17, _) => Fault::Alignment,
        // `int 0x29` sem permissão: o erro traz o número do vetor.
        (13, 0x14a) => Fault::FailFast,
        (14, _) => {
            let attempt = match error {
                e if e & 16 != 0 => Attempt::Execute,
                e if e & 2 != 0 => Attempt::Write,
                _ => Attempt::Read,
            };
            // Um endereço impossível é outra exceção no processador, sem o endereço, mas nem
            // todo emulador faz a diferença.
            let canonical = addr < USER_TOP || addr >= !(USER_TOP | 0xfff);
            Fault::Access { attempt, addr: if canonical { addr } else { u64::MAX } }
        }
        _ => Fault::Access { attempt: Attempt::Read, addr: u64::MAX },
    };
    let process = process();
    let code = {
        let mut user = process.user.lock();
        let User { space, process } = &mut *user;
        let mut sys = Sys { space, files: disk::Shared, caller: f, yielded: false };
        if process.fault(fault, &mut sys) { None } else { Some(process.fault_code(fault)) }
    };
    let Some(code) = code else {
        drop(process);
        return exit_if_killed();
    };
    let addr = if vector == 14 { addr } else { 0 };
    log!(
        "processo {} ({}) encerrado: exceção {vector}, erro {error:#x}, rip {rip:#x}, endereço {addr:#x}",
        process.pid,
        process.name
    );
    drop(process);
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
    let rsp = unsafe { trap::prepare_stack(stack.top(), trap::Frame::new(program.entry, program.stack, [0; 2])) };

    let mut s = SCHEDULER.lock();
    s.last_id += 1;
    let pid = s.last_id;
    s.processes.push(Record { pid, threads: 1, code: None });
    s.tasks.push(Box::new(Task {
        tid: pid,
        pid,
        state: State::Ready,
        killed: false,
        woken: false,
        rsp,
        root: space.root(),
        fs_base: 0,
        gs_base: program.gs_base,
        fpu: Box::new(cpu::FpuState::new()),
        process: Some(Arc::new(Shared {
            pid,
            name: String::from(name),
            user: Mutex::new(User { space, process: program.process }),
        })),
        stack: Some(stack),
    }));
    Ok(pid)
}

/// Cria uma thread no processo atual.
fn spawn_thread(caller: &trap::Frame, root: u64, start: Start) -> Option<u32> {
    let mut fpu = Box::new(cpu::FpuState::new());
    let (fs, gs) = current(|t| (t.fs_base, t.gs_base));
    let (frame, stack, fs_base, gs_base, suspended) = match start {
        Start::Copy { stack, tls } => {
            fpu.save();
            (caller.fork(stack), stack, tls.unwrap_or(fs), gs, false)
        }
        Start::At { entry, stack, args, gs_base, suspended } => {
            // Um endereço não canônico faria a própria volta ao programa falhar.
            (trap::Frame::new((entry < USER_TOP).then_some(entry)?, stack, args), stack, 0, gs_base, suspended)
        }
    };
    if [stack, fs_base, gs_base].into_iter().any(|a| a >= USER_TOP) {
        return None;
    }
    let kernel_stack = KernelStack::new()?;
    // SAFETY: pilha recém-criada.
    let rsp = unsafe { trap::prepare_stack(kernel_stack.top(), frame) };
    let process = Some(process());
    let mut s = SCHEDULER.lock();
    let i = s.current;
    let pid = s.tasks[i].pid;
    let record = s.record(pid)?;
    // Depois do fim do processo não pode nascer mais nada nele.
    if record.threads >= MAX_THREADS || record.code.is_some() {
        return None;
    }
    record.threads += 1;
    s.last_id += 1;
    let tid = s.last_id;
    s.tasks.push(Box::new(Task {
        tid,
        pid,
        state: if suspended { State::Waiting { until: None, input: false } } else { State::Ready },
        killed: false,
        woken: false,
        rsp,
        root,
        fs_base,
        gs_base,
        fpu,
        process,
        stack: Some(kernel_stack),
    }));
    Some(tid)
}

/// Destrói as threads encerradas e, com elas, os processos que já não têm nenhuma.
fn sweep() {
    loop {
        let task = {
            let mut s = SCHEDULER.lock();
            assert!(s.current == 0, "só a tarefa 0 recolhe threads");
            let Some(i) = s.tasks.iter().position(|t| t.state == State::Exited) else { return };
            s.tasks.remove(i)
        };
        drop(task); // devolve memória, fora da trava
    }
}

/// Retira um processo já encerrado e devolve seu código de saída.
fn reap(pid: u32) -> Option<i32> {
    sweep();
    let mut s = SCHEDULER.lock();
    if s.threads(pid).next().is_some() {
        return None;
    }
    let i = s.processes.iter().position(|r| r.pid == pid)?;
    s.processes.remove(i).code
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
    SCHEDULER.lock().threads(pid).for_each(|t| t.killed = true);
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
    let regs = f.syscall_regs();
    let mut first = true;
    let outcome = loop {
        let (outcome, yielded) = {
            let process = process();
            let mut user = process.user.lock();
            let User { space, process } = &mut *user;
            let mut sys = Sys { space, files: disk::Shared, caller: f, yielded: false };
            let outcome = if first { process.syscall(&regs, &mut sys) } else { process.resume(&regs, &mut sys) };
            (outcome, sys.yielded)
        };
        first = false;
        match outcome {
            Outcome::Wait { until, input } => {
                if !block(until, input) {
                    exit(130);
                }
            }
            other => {
                if yielded {
                    yield_now();
                }
                break other;
            }
        }
    };
    match outcome {
        Outcome::Return(v) => f.set_result(v),
        Outcome::Jump => {}
        Outcome::ExitThread(code) => exit_thread(code),
        Outcome::Exit(code) => exit(code),
        Outcome::Wait { .. } => unreachable!(),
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
    caller: &'a mut trap::Frame,
    yielded: bool,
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
    fn console_read(&mut self, buf: &mut [u8]) -> Option<usize> {
        tty::read_bytes(buf)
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
    fn yield_now(&mut self) {
        self.yielded = true;
    }
    fn thread(&self) -> u32 {
        current(|t| t.tid)
    }
    fn spawn(&mut self, start: Start) -> Option<u32> {
        spawn_thread(self.caller, self.space.root(), start)
    }
    fn wake(&mut self, thread: u32) {
        let pid = self.pid();
        SCHEDULER.lock().threads(pid).filter(|t| t.tid == thread).for_each(|t| t.woken = true);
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
        // Só a primeira vez de uma sequência igual, para um laço não encher o console.
        static LAST: AtomicU64 = AtomicU64::new(0);
        let this = u64::from(self.pid()) << 32 | number & 0xffff_ffff;
        if LAST.swap(this, Ordering::Relaxed) != this {
            log!("processo {} usou a chamada {number}, que ainda não existe", self.pid());
        }
    }
    fn log_exception(&mut self, code: u32, addr: u64) {
        log!("processo {} encerrado: exceção {code:#x} não tratada, em {addr:#x}", self.pid());
    }
    fn context(&mut self) -> Context {
        self.caller.context()
    }
    fn set_context(&mut self, context: &Context) -> bool {
        self.caller.set_context(context)
    }
}
