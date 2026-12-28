//! Processos, threads e escalonador.
//!
//! A tarefa 0 é o próprio kernel (autoteste e console). As demais são threads de
//! programas, cada uma com sua pilha de kernel; as de um mesmo processo dividem o
//! espaço de endereços e o estado da camada. O relógio interrompe programas a cada
//! tique; código do kernel nunca é interrompido por outra tarefa, só cede a vez
//! quando quer.
//!
//! Programas rodam em qualquer núcleo do processador, e a tarefa 0, só no primeiro. Cada um
//! dos outros tem a sua tarefa ociosa, para quando não há o que rodar. Este módulo, como todo
//! o kernel, só roda em um núcleo por vez: ver `arch::cores`.

use crate::arch::{cores, cpu, input, timer, trap};
use crate::mm::space::{self, AddressSpace, PageFault};
use crate::mm::stack::KernelStack;
use crate::sandbox::{self, Sandbox};
use crate::sync::{Lock, Mutex};
use crate::{area, console, disk, log, mm, net, pads, sound, tty, windows};
use ::sandbox::Rules;
use abi::io::{Kind, Locked, Open};
use abi::net::Network;
use abi::section::{self, Backing};
use abi::sound::{Control, Frame, Queue, Sound, SoundError};
use abi::window::{Change, Desk, Event, Info, Options, PADS, PadState, Rect, WindowError, Windows};
use abi::{
    Attempt, Common, ConsoleMode, Context, Fault, Fork, Host, Launch, LaunchError, Life, LoadError, Memory, Outcome,
    Personality, Process, Services, Shared as SharedVideo, Start, Subsystem, Video, VideoError,
};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::bootinfo::{BootInfo, Program};
use base::layout::{PAGE, USER_TOP};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use fs::Files;

pub static SUBSYSTEMS: [&dyn Subsystem; 2] = [&nt::Nt, &linux::Linux];
static PROGRAMS: Lock<&[Program]> = Lock::new(&[]);
static BOOT_TIME: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ready,
    /// `seen`: valor de `EVENTS` quando a condição foi conferida.
    Waiting {
        until: Option<u64>,
        input: bool,
        seen: Option<u64>,
    },
    Exited,
}

/// Conta as mudanças no que os processos dividem (canos, objetos, fim de processos).
static EVENTS: AtomicU64 = AtomicU64::new(0);

pub fn notify() {
    EVENTS.fetch_add(1, Ordering::Relaxed);
    NEWS.store(true, Ordering::Relaxed);
}

/// Alguma tarefa pode ter ficado pronta desde a última vez que se procurou um núcleo para
/// ela.
static NEWS: AtomicBool = AtomicBool::new(false);

/// Acorda núcleos que dormem para as tarefas prontas que ninguém está rodando. O tempo que
/// passa e a entrada do usuário não contam como novidade: cada núcleo confere no seu tique.
pub fn share_work() {
    if !NEWS.swap(false, Ordering::Relaxed) {
        return;
    }
    let mut idle = cores::idle();
    if idle == 0 {
        return;
    }
    let mut s = SCHEDULER.lock();
    for t in s.all_threads() {
        // O primeiro fica por último, porque é o que cuida do console e dos aparelhos.
        let able = idle & t.cores;
        if able != 0 && !t.running && t.runnable() {
            let core = able.ilog2() as usize;
            cores::wake(core);
            idle &= !(1 << core);
        }
    }
}

/// Parte de um processo que as chamadas de sistema usam, uma por vez.
struct User {
    /// De mais de um processo entre um `vfork` e o `exec` seguinte.
    space: Arc<Mutex<AddressSpace>>,
    process: Box<dyn Process>,
}

struct Shared {
    life: Arc<Life>,
    name: Lock<String>,
    /// `None` só para as ferramentas do console.
    sandbox: Option<Arc<Sandbox>>,
    user: Mutex<User>,
}

/// Processo que ainda tem threads.
struct Record {
    life: Arc<Life>,
    personality: Personality,
    threads: usize,
    /// Código com que vai terminar, já decidido.
    code: Option<i32>,
}

/// Threads por processo e total de processos, para conter o uso de memória do kernel.
const MAX_THREADS: usize = 512;
const MAX_PROCESSES: usize = 128;
/// Processos de uma mesma sandbox, para que sobrem para os outros programas.
const MAX_PER_SANDBOX: usize = 64;

/// Código de um programa de cada sistema encerrado por Ctrl+C ou de fora.
const INTERRUPTED: i32 = 130;
const CONTROL_C_EXIT: i32 = 0xc000_013a_u32 as i32;

struct Task {
    /// Número da thread. A primeira tem o número do processo.
    tid: u32,
    pid: u32,
    state: State,
    killed: bool,
    /// Outra thread vai trocar o programa: esta deve sair sem encerrar o processo.
    cancelled: bool,
    /// Alguém acordou a tarefa desde que ela começou a esperar.
    woken: bool,
    /// Está em algum núcleo agora.
    running: bool,
    /// Núcleos em que pode rodar, um bit para cada.
    cores: u64,
    /// RSP salvo enquanto a tarefa não está rodando.
    rsp: u64,
    root: u64,
    fs_base: u64,
    gs_base: u64,
    fpu: Box<cpu::FpuState>,
    /// `None` nas tarefas do próprio kernel.
    process: Option<Arc<Shared>>,
    /// `None` só na tarefa 0, que usa a pilha de boot.
    stack: Option<KernelStack>,
}

impl Task {
    /// Thread de um programa, pronta para começar. `rsp` vem de `trap::prepare_stack`.
    fn new(tid: u32, rsp: u64, root: u64, process: Arc<Shared>, stack: KernelStack) -> Box<Self> {
        Box::new(Self {
            tid,
            pid: process.life.pid,
            state: State::Ready,
            killed: false,
            cancelled: false,
            woken: false,
            running: false,
            cores: u64::MAX,
            rsp,
            root,
            fs_base: 0,
            gs_base: 0,
            fpu: Box::new(cpu::FpuState::new()),
            process: Some(process),
            stack: Some(stack),
        })
    }
    /// Tarefa do próprio kernel, já em andamento no núcleo `core`.
    fn kernel(core: usize, stack: Option<KernelStack>) -> Box<Self> {
        Box::new(Self {
            tid: 0,
            pid: 0,
            state: State::Ready,
            killed: false,
            cancelled: false,
            woken: false,
            running: true,
            cores: 1 << core,
            rsp: 0,
            root: mm::kernel_root(),
            fs_base: 0,
            gs_base: 0,
            fpu: Box::new(cpu::FpuState::new()),
            process: None,
            stack,
        })
    }
    fn allowed(&self, core: usize) -> bool {
        self.cores & 1 << core != 0
    }
    fn runnable(&self) -> bool {
        match self.state {
            State::Exited => false,
            _ if self.killed || self.cancelled || self.woken => true,
            State::Ready => true,
            State::Waiting { until, input, seen } => {
                until.is_some_and(|t| timer::uptime_ns() >= t)
                    || input && input::pending()
                    || seen.is_some_and(|s| EVENTS.load(Ordering::Relaxed) != s)
            }
        }
    }
}

struct Scheduler {
    // Em caixas, para que cada tarefa tenha endereço fixo durante uma troca.
    #[allow(clippy::vec_box)]
    // As primeiras são do kernel: a 0 e a ociosa de cada um dos outros núcleos.
    tasks: Vec<Box<Task>>,
    processes: Vec<Record>,
    /// Posição da tarefa de cada núcleo.
    current: [usize; cores::MAX],
    /// Quantas tarefas são do kernel.
    own: usize,
    last_id: u32,
}

impl Scheduler {
    /// Tarefa deste núcleo.
    fn current(&self) -> usize {
        self.current[cores::me()]
    }
    /// Threads de programas.
    fn all_threads(&mut self) -> impl Iterator<Item = &mut Box<Task>> {
        self.tasks.iter_mut().skip(self.own)
    }
    /// Próxima tarefa deste núcleo, depois da atual na lista. `None` se é melhor continuar
    /// nela.
    fn next(&self) -> Option<usize> {
        let (core, n) = (cores::me(), self.tasks.len());
        let now = self.current[core];
        let ready = |i: usize| {
            let t = &self.tasks[i];
            (i == 0 || i >= self.own) && !t.running && t.allowed(core) && t.runnable()
        };
        // As janelas esperam pela tarefa 0, que só roda no primeiro núcleo.
        let first = (core == 0 && ready(0) && now != 0 && windows::urgent()).then_some(0);
        first.or_else(|| (1..n).map(|i| (now + i) % n).find(|&i| ready(i))).or_else(|| {
            let t = &self.tasks[now];
            let stuck = t.state != State::Ready || !t.allowed(core);
            (stuck && now != core).then_some(core)
        })
    }
    /// Não cabe mais um processo, no total ou na sandbox `number`?
    fn full(&self, number: u32) -> bool {
        let same = self.processes.iter().filter(|r| r.life.sandbox == number).count();
        self.processes.len() >= MAX_PROCESSES || number != 0 && same >= MAX_PER_SANDBOX
    }
    fn record(&mut self, pid: u32) -> Option<&mut Record> {
        self.processes.iter_mut().find(|r| r.life.pid == pid)
    }
    fn threads(&mut self, pid: u32) -> impl Iterator<Item = &mut Box<Task>> {
        self.all_threads().filter(move |t| t.pid == pid)
    }
    /// Faz todas as threads de um processo conferirem de novo o que esperam.
    fn wake_all(&mut self, pid: u32) {
        NEWS.store(true, Ordering::Relaxed);
        self.threads(pid).for_each(|t| t.woken = true);
    }
    fn kill(&mut self, pid: u32, code: i32) {
        if let Some(r) = self.record(pid) {
            r.code.get_or_insert(code);
        }
        NEWS.store(true, Ordering::Relaxed);
        self.threads(pid).for_each(|t| t.killed = true);
    }
    fn signal(&mut self, pid: u32, signal: u32) {
        let Some(r) = self.record(pid) else { return };
        match r.personality {
            Personality::Linux => {
                r.life.raise(signal);
                self.wake_all(pid);
            }
            // Programas de Windows não têm sinais.
            Personality::Nt if abi::lethal(signal) => {
                if r.code.is_none() {
                    r.life.killed_by.store(signal, Ordering::Relaxed);
                }
                self.kill(pid, 128 + signal as i32);
            }
            Personality::Nt => {}
        }
    }
}

static SCHEDULER: Lock<Scheduler> =
    Lock::new(Scheduler { tasks: Vec::new(), processes: Vec::new(), current: [0; cores::MAX], own: 1, last_id: 0 });

pub fn init(info: &'static BootInfo) {
    *PROGRAMS.lock() = info.programs();
    BOOT_TIME.store(info.boot_time, Ordering::Relaxed);
    let console = Task::kernel(0, None);
    SCHEDULER.lock().tasks.push(console);
}

/// Prepara a tarefa ociosa do próximo núcleo, que vai começar na pilha `stack`.
pub fn add_core(stack: KernelStack) {
    let task = Task::kernel(SCHEDULER.lock().own, Some(stack));
    let mut s = SCHEDULER.lock();
    assert!(s.tasks.len() == s.own, "já há programas");
    let core = s.own;
    s.current[core] = core;
    s.tasks.push(task);
    s.own += 1;
}

/// Tarefa ociosa de cada núcleo, menos do primeiro.
pub fn run_core() -> ! {
    loop {
        if !yield_now() {
            cores::sleep();
        }
    }
}

/// Hora em que o kernel começou, em segundos desde 1970.
pub fn boot_time() -> u64 {
    BOOT_TIME.load(Ordering::Relaxed)
}

/// Hora atual, em segundos desde 1970.
pub fn now() -> u64 {
    boot_time() + timer::uptime_ns() / 1_000_000_000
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
    let i = s.current();
    f(&mut s.tasks[i])
}

/// Número da thread atual; zero nas tarefas do kernel.
pub fn thread() -> u32 {
    let s = SCHEDULER.lock();
    s.tasks.get(s.current()).map_or(0, |t| t.tid)
}

/// Passa a vez a outra tarefa pronta. Devolve `false`, sem efeito, se não houver.
pub fn yield_now() -> bool {
    let irq = cpu::disable_interrupts();
    let switch = {
        let mut s = SCHEDULER.lock();
        s.next().map(|next| {
            let core = cores::me();
            let now = core::mem::replace(&mut s.current[core], next);
            let old = &mut *s.tasks[now];
            old.running = false;
            old.fpu.save();
            let save = &raw mut old.rsp;
            let new = &mut *s.tasks[next];
            new.state = State::Ready;
            new.woken = false;
            new.running = true;
            new.fpu.restore();
            cpu::set_fs_base(new.fs_base);
            cpu::set_gs_base(new.gs_base);
            // SAFETY: toda tabela copia a metade alta do kernel.
            unsafe { cores::load_root(new.root) };
            // As tarefas do kernel nunca voltam ao modo usuário, então não usam este valor.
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

/// Suspende a thread atual até a condição ou até ser acordada.
fn block(until: Option<u64>, input: bool, seen: Option<u64>) {
    current(|t| t.state = State::Waiting { until, input, seen });
    // Só volta quando escolhida de novo; a tarefa do próprio núcleo está sempre pronta.
    yield_now();
}

/// A tarefa atual foi encerrada e deve sair assim que puder?
pub fn stopping() -> bool {
    current(|t| t.killed)
}

/// Processo da thread atual.
fn process() -> Arc<Shared> {
    current(|t| t.process.clone()).expect("a tarefa 0 não é um programa")
}

/// O processo atual pode usar a placa de vídeo? Decidido quando ele nasceu; o que um
/// programa inicia tem as mesmas permissões que ele.
fn allows_video() -> bool {
    process().sandbox.as_ref().is_none_or(|s| {
        if !s.video {
            s.want_video();
        }
        s.video
    })
}

/// Encerra o processo atual, com todas as threads. As outras param assim que saírem do
/// kernel ou forem interrompidas.
fn exit(code: i32) -> ! {
    {
        let mut s = SCHEDULER.lock();
        let i = s.current();
        let pid = s.tasks[i].pid;
        s.kill(pid, code);
    }
    exit_thread(code)
}

fn exit_thread(code: i32) -> ! {
    windows::end_thread(current(|t| t.tid));
    let last = {
        let mut s = SCHEDULER.lock();
        let i = s.current();
        let pid = s.tasks[i].pid;
        let r = s.record(pid).expect("processo já encerrado");
        r.threads -= 1;
        let last = r.threads == 0;
        if last {
            r.code.get_or_insert(code);
        }
        last
    };
    // Quem espera para trocar o programa conta as threads.
    notify();
    if last {
        end_process();
    }
    // Daqui em diante nada pode ficar nesta pilha: ela é destruída sem ser desfeita.
    current(|t| t.state = State::Exited);
    // Quem recolhe a tarefa e avisa o console é o primeiro núcleo.
    cores::wake(0);
    loop {
        yield_now();
    }
}

/// Fecha o que o processo atual deixou aberto e só então anuncia o fim dele.
fn end_process() {
    let process = process();
    // Pode esperar o disco.
    {
        let mut user = process.user.lock();
        user.process
            .finish(&mut Ending(sandbox::view(process.sandbox.as_ref()), net::View::new(process.sandbox.as_ref())));
        // Um `vfork` pode estar usando a memória de quem o criou.
        if Arc::strong_count(&user.space) == 1 {
            user.space.lock().close_sections();
        }
    }
    section::settle();
    let pid = process.life.pid;
    sound::end_process(pid);
    let mut s = SCHEDULER.lock();
    let Some(i) = s.processes.iter().position(|r| r.life.pid == pid) else { return };
    let code = s.processes.remove(i).code.unwrap_or(-1);
    for r in s.processes.iter().filter(|r| r.life.parent.load(Ordering::Relaxed) == pid) {
        r.life.parent.store(0, Ordering::Relaxed);
    }
    process.life.end(code);
    notify();
    let parent = process.life.parent.load(Ordering::Relaxed);
    s.signal(parent, SIGCHLD);
    let number = process.life.sandbox;
    let last = number != 0 && s.processes.iter().all(|r| r.life.sandbox != number);
    drop(s);
    if last {
        SUBSYSTEMS.iter().for_each(|s| s.emptied(number));
    }
}

const SIGINT: u32 = 2;
const SIGALRM: u32 = 14;
const SIGCHLD: u32 = 17;

fn exit_if_stopped() {
    let (killed, cancelled) = current(|t| (t.killed, t.cancelled));
    if killed {
        exit(INTERRUPTED); // vale o código já decidido por quem encerrou
    }
    if cancelled {
        exit_thread(0);
    }
}

/// Última parada antes de a thread voltar ao programa: vê se ela deve parar e deixa a
/// camada entregar sinais.
pub fn settle(f: &mut trap::Frame) {
    exit_if_stopped();
    let process = process();
    if !process.life.attention.load(Ordering::Relaxed) {
        return;
    }
    let outcome = with_layer(&process, f, |p, sys| p.attend(sys)).0;
    drop(process);
    match outcome {
        Some(Outcome::Exit(code)) => exit(code),
        Some(Outcome::ExitThread(code)) => exit_thread(code),
        _ => {}
    }
}

/// Ctrl+C: avisa os programas Linux e encerra os de Windows. De novo em menos de um
/// segundo, encerra todos. Chamado por interrupção.
pub fn interrupt_all() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = timer::uptime_ns() + 1;
    let last = LAST.swap(now, Ordering::Relaxed);
    let again = last != 0 && now - last < 1_000_000_000;
    let mut s = SCHEDULER.lock();
    for i in 0..s.processes.len() {
        let r = &s.processes[i];
        match (r.life.pid, r.personality) {
            (pid, Personality::Nt) => s.kill(pid, CONTROL_C_EXIT),
            (pid, Personality::Linux) if again => s.kill(pid, INTERRUPTED),
            (pid, Personality::Linux) => s.signal(pid, SIGINT),
        }
    }
}

/// Dispara os alarmes vencidos.
fn alarms() {
    let mut s = SCHEDULER.lock();
    let now = timer::uptime_ns();
    for i in 0..s.processes.len() {
        let life = &s.processes[i].life;
        let next = life.alarm[0].load(Ordering::Relaxed);
        if next != 0 && now >= next {
            let every = life.alarm[1].load(Ordering::Relaxed);
            life.alarm[0].store(if every == 0 { 0 } else { now + every }, Ordering::Relaxed);
            let pid = life.pid;
            s.signal(pid, SIGALRM);
        }
    }
}

/// Falha de página de um programa. `true` se era só a primeira vez que ele usou uma
/// página sua, que agora tem um quadro.
pub fn page_in(addr: u64, error: u64) -> bool {
    let process = process();
    let space = process.user.lock().space.clone();
    let result = space.lock().page_in(addr, error & 2 != 0, error & 16 != 0);
    match result {
        Err(PageFault::NoMemory) => log!("falta memória para o processo {}", current(|t| t.pid)),
        Err(PageFault::Disk) => log!("o disco falhou ao trazer memória do processo {}", current(|t| t.pid)),
        Ok(()) | Err(PageFault::Denied) => {}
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
    let (code, _) =
        with_layer(&process, f, |p, sys| if p.fault(fault, sys) { None } else { Some(p.fault_code(fault)) });
    let Some(code) = code else {
        drop(process);
        return settle(f);
    };
    let addr = if vector == 14 { addr } else { 0 };
    log!(
        "processo {} ({}) encerrado: exceção {vector}, erro {error:#x}, rip {rip:#x}, endereço {addr:#x}",
        process.life.pid,
        process.name.lock().as_str()
    );
    drop(process);
    exit(code)
}

/// Maior programa aceito do disco de dados.
const MAX_IMAGE: u64 = 256 << 20;

/// Caminho digitado, em qualquer dos dois estilos, no formato interno.
pub fn resolve(cwd: &str, typed: &str) -> String {
    let typed = typed.strip_prefix("C:").or(typed.strip_prefix("c:")).unwrap_or(typed);
    fs::path::join(cwd, &typed.replace('\\', "/"))
}

/// Separa uma linha em palavras. Entre aspas, os espaços fazem parte da palavra.
pub fn words(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut quoted, mut inside) = (false, false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                inside = false;
                continue;
            }
            _ => {}
        }
        if !core::mem::replace(&mut inside, true) {
            out.push(String::new());
        }
        if let Some(word) = out.last_mut().filter(|_| c != '"') {
            word.push(c);
        }
    }
    out
}

/// Caminho de um programa pelo nome digitado: no disco de boot e depois, a partir de `cwd`,
/// no disco de dados. `.exe` pode ser omitido. Por último, em `/usr/bin`.
pub fn locate(name: &str, cwd: &str) -> String {
    let boot = |name: &str| {
        let p = programs().find(|p| p.0.eq_ignore_ascii_case(name))?;
        Some(disk::boot_path(p.0, p.1))
    };
    let on_disk = |path: String| Files::stat(&mut disk::Shared, &path).is_ok().then_some(path);
    let path = resolve(cwd, name);
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let exe = (!last.contains('.')).then_some(".exe");
    let simple = !name.contains(['/', '\\']);
    None.or_else(|| boot(name))
        .or_else(|| on_disk(path.clone()))
        .or_else(|| exe.and_then(|e| boot(&(String::from(name) + e)).or_else(|| on_disk(path.clone() + e))))
        .or_else(|| simple.then(|| on_disk(resolve("/usr/bin", name))).flatten())
        .unwrap_or(path)
}

/// Executa uma linha como `ola um dois`, a pedido do console.
pub fn spawn(line: &str, cwd: &str, rules: &Rules) -> Result<Arc<Life>, LaunchError> {
    let mut args = words(line);
    let name = args.first_mut().filter(|n| !n.is_empty()).ok_or(LaunchError::NotFound)?;
    let boot = programs().any(|p| p.0.eq_ignore_ascii_case(name));
    let program = locate(name, cwd);
    if !boot {
        name.clone_from(&program);
    }
    let console = Open::device(Kind::Console, true, true);
    let mut launch = Launch {
        program,
        args: args.into_iter().map(String::into_bytes).collect(),
        line: None,
        env: None,
        from: Personality::Linux,
        cwd: String::from(cwd),
        streams: core::array::from_fn(|_| Some(console.clone())),
        own: None,
        suspended: false,
    };
    // As cópias do console que sobrarem não têm o que fechar.
    start(&mut launch, None, None, rules)
}

/// Programa carregado e ainda fora de qualquer processo.
struct Prepared {
    name: String,
    personality: Personality,
    space: AddressSpace,
    program: abi::Program,
}

impl Prepared {
    /// Lê tudo como a sandbox do programa novo mostra.
    fn new(launch: &mut Launch, sandbox: Option<&Arc<Sandbox>>) -> Result<Self, LaunchError> {
        let mut files = sandbox::view(sandbox);
        let mut image = disk::image(&mut files, &launch.program, MAX_IMAGE)?;
        // Um roteiro: o interpretador recebe o caminho dele como argumento.
        for _ in 0..4 {
            if !image.starts_with(b"#!") {
                break;
            }
            let line = image[2..].split(|&c| c == b'\n').next().unwrap_or_default();
            let line = line[..line.len().min(255)].trim_ascii();
            let split = line.iter().position(|c| c.is_ascii_whitespace()).unwrap_or(line.len());
            let (interpreter, option) = (&line[..split], line[split..].trim_ascii());
            let interpreter = core::str::from_utf8(interpreter).ok().filter(|i| !i.is_empty());
            let interpreter = resolve(&launch.cwd, interpreter.ok_or(LaunchError::Format)?);
            let script = core::mem::replace(&mut launch.program, interpreter.clone());
            let option = (!option.is_empty()).then(|| option.to_vec());
            let front = [Some(interpreter.into_bytes()), option, Some(script.into_bytes())];
            launch.args.splice(..launch.args.len().min(1), front.into_iter().flatten());
            image = disk::image(&mut files, &launch.program, MAX_IMAGE)?;
        }
        let (personality, _) = abi::identify(&image).ok_or(LaunchError::Format)?;
        let subsystem = SUBSYSTEMS.iter().find(|s| s.personality() == personality).ok_or(LaunchError::Format)?;
        let interpreter = match subsystem.interpreter(&image).map_err(LaunchError::Load)? {
            Some(path) => match disk::image(&mut files, &resolve("/", &path), MAX_IMAGE) {
                Err(LaunchError::NotFound) => return Err(LaunchError::Load(LoadError::MissingLoader(path))),
                r => Some(r?),
            },
            None => None,
        };
        let mut space = AddressSpace::new().ok_or(LaunchError::NoMemory)?;
        let program =
            subsystem.load(&image, interpreter.as_deref(), launch, &mut space, &mut Boot).map_err(LaunchError::Load)?;
        assert!(program.entry < USER_TOP && program.stack < USER_TOP && program.gs_base < USER_TOP);
        let name = String::from(launch.program.rsplit('/').next().unwrap_or_default());
        Ok(Self { name, personality, space, program })
    }

    fn frame(&self) -> trap::Frame {
        trap::Frame::new(self.program.entry, self.program.stack, [0; 2])
    }

    /// Desiste dele. Seus arquivos já estavam abertos.
    fn discard(mut self, sandbox: Option<&Arc<Sandbox>>) {
        self.program.process.finish(&mut Ending(sandbox::view(sandbox), net::View::new(sandbox)));
    }
}

/// Registra um processo novo, com a primeira thread.
fn add_process(
    personality: Personality,
    parent: Option<&Life>,
    sandbox: u32,
    task: impl FnOnce(Arc<Life>) -> Box<Task>,
) -> Option<Arc<Life>> {
    let mut s = SCHEDULER.lock();
    if s.full(sandbox) {
        return None;
    }
    s.last_id += 1;
    let life = Life::new(s.last_id, sandbox, parent);
    s.processes.push(Record { life: life.clone(), personality, threads: 1, code: None });
    s.tasks.push(task(life.clone()));
    NEWS.store(true, Ordering::Relaxed);
    Some(life)
}

/// Número da sandbox; zero fora delas.
fn number(sandbox: Option<&Arc<Sandbox>>) -> u32 {
    sandbox.map_or(0, |s| s.number)
}

/// Inicia um programa. `inherited` é a sandbox de quem pede: se houver, o programa novo
/// fica nela. Sem ela, recebe a sua, com as permissões de `rules`.
fn start(
    launch: &mut Launch,
    parent: Option<&Life>,
    inherited: Option<Arc<Sandbox>>,
    rules: &Rules,
) -> Result<Arc<Life>, LaunchError> {
    let sandbox = match inherited {
        None if sandbox::is_tool(&launch.program) => None,
        None => Some(Sandbox::new(&launch.program, rules)),
        s => s,
    };
    let number = number(sandbox.as_ref());
    if SCHEDULER.lock().full(number) {
        return Err(LaunchError::Limit);
    }
    let stack = KernelStack::new().ok_or(LaunchError::NoMemory)?;
    let prepared = Prepared::new(launch, sandbox.as_ref())?;
    // Outros podem ter nascido durante a leitura do disco. Daqui em diante, ninguém cede
    // a vez.
    if SCHEDULER.lock().full(number) {
        prepared.discard(sandbox.as_ref());
        return Err(LaunchError::Limit);
    }
    // SAFETY: pilha recém-criada.
    let rsp = unsafe { trap::prepare_stack(stack.top(), prepared.frame()) };
    let Prepared { name, personality, space, program } = prepared;
    let root = space.root();
    let suspended = launch.suspended;
    let cores = parent.map_or(u64::MAX, |_| current(|t| t.cores));
    let life = add_process(personality, parent, number, |life| {
        life.independent.store(true, Ordering::Relaxed);
        let user = Mutex::new(User { space: Arc::new(Mutex::new(space)), process: program.process });
        let mut task =
            Task::new(life.pid, rsp, root, Arc::new(Shared { life, name: Lock::new(name), sandbox, user }), stack);
        (task.gs_base, task.cores) = (program.gs_base, cores);
        if suspended {
            task.state = State::Waiting { until: None, input: false, seen: None };
        }
        task
    });
    life.ok_or(LaunchError::Limit)
}

/// Cria um processo a partir do atual, que está em uma chamada de sistema.
fn fork(
    caller: &trap::Frame,
    shared: &Arc<Mutex<AddressSpace>>,
    space: &mut AddressSpace,
    process: Box<dyn Process>,
    how: &Fork,
) -> Option<Arc<Life>> {
    let (fs, gs_base, cores) = current(|t| (t.fs_base, t.gs_base, t.cores));
    let fs_base = how.tls.unwrap_or(fs);
    let stack = how.stack.unwrap_or(caller.syscall_regs().rsp);
    let me = self::process();
    let number = number(me.sandbox.as_ref());
    if SCHEDULER.lock().full(number) || fs_base >= USER_TOP || stack >= USER_TOP {
        return None;
    }
    let kernel_stack = KernelStack::new()?;
    if let Some(at) = how.number_at {
        // A escrita lá embaixo não pode ceder a vez.
        space.prepare(at, 4);
    }
    let mut copy = if how.share { None } else { Some(space.duplicate()?) };
    let name = Lock::new(me.name.lock().clone());
    // SAFETY: pilha recém-criada.
    let rsp = unsafe { trap::prepare_stack(kernel_stack.top(), caller.fork(stack)) };
    add_process(Personality::Linux, Some(&me.life), number, |life| {
        if let Some(at) = how.number_at {
            // Como no Linux, um endereço inválido é ignorado.
            let _ = copy.as_mut().unwrap_or(space).write(at, &life.pid.to_le_bytes());
        }
        let root = copy.as_ref().unwrap_or(space).root();
        let space = copy.map_or_else(|| shared.clone(), |c| Arc::new(Mutex::new(c)));
        let pid = life.pid;
        let shared =
            Arc::new(Shared { life, name, sandbox: me.sandbox.clone(), user: Mutex::new(User { space, process }) });
        let mut task = Task::new(pid, rsp, root, shared, kernel_stack);
        task.fpu.save();
        (task.fs_base, task.gs_base, task.cores) = (fs_base, gs_base, cores);
        task
    })
}

/// Troca o programa do processo atual, depois que só esta thread restar.
fn replace(f: &mut trap::Frame, prepared: Prepared) {
    let me = process();
    let pid = me.life.pid;
    loop {
        let seen = EVENTS.load(Ordering::Relaxed);
        let alone = {
            let mut s = SCHEDULER.lock();
            let i = s.current();
            let tid = s.tasks[i].tid;
            if s.tasks[i].killed || s.tasks[i].cancelled {
                None
            } else {
                s.threads(pid).filter(|t| t.tid != tid).for_each(|t| t.cancelled = true);
                Some(s.record(pid).is_some_and(|r| r.threads == 1))
            }
        };
        match alone {
            Some(true) => break,
            Some(false) => block(None, false, Some(seen)),
            // Encerrado, ou outra thread chegou primeiro.
            None => {
                prepared.discard(me.sandbox.as_ref());
                drop(me);
                exit_if_stopped();
                unreachable!("a thread deveria ter parado");
            }
        }
    }
    let frame = prepared.frame();
    let Prepared { name, personality, space, program } = prepared;
    let root = space.root();
    let old = {
        let mut user = me.user.lock();
        user.process.finish(&mut Ending(sandbox::view(me.sandbox.as_ref()), net::View::new(me.sandbox.as_ref())));
        core::mem::replace(&mut *user, User { space: Arc::new(Mutex::new(space)), process: program.process })
    };
    *me.name.lock() = name;
    let irq = cpu::disable_interrupts();
    {
        let mut s = SCHEDULER.lock();
        if let Some(r) = s.record(pid) {
            r.personality = personality;
        }
        let i = s.current();
        let t = &mut *s.tasks[i];
        // A thread que restou passa a ser a primeira.
        (t.tid, t.root, t.fs_base, t.gs_base) = (pid, root, 0, program.gs_base);
        *t.fpu = cpu::FpuState::new();
        t.fpu.restore();
        cpu::set_fs_base(0);
        cpu::set_gs_base(program.gs_base);
        // SAFETY: toda tabela copia a metade alta do kernel.
        unsafe { cores::load_root(root) };
    }
    if irq {
        cpu::enable_interrupts();
    }
    // Só agora o espaço antigo não está mais em uso.
    drop(old);
    section::settle();
    *f = frame;
    me.life.independent.store(true, Ordering::Relaxed);
    notify();
}

/// Cria uma thread no processo atual.
fn spawn_thread(caller: &trap::Frame, root: u64, start: Start) -> Option<u32> {
    let mut fpu = Box::new(cpu::FpuState::new());
    let (fs, gs, cores) = current(|t| (t.fs_base, t.gs_base, t.cores));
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
    let process = process();
    let mut s = SCHEDULER.lock();
    let i = s.current();
    // Depois do fim do processo, ou da troca do programa, não pode nascer mais nada nele.
    if s.tasks[i].cancelled {
        return None;
    }
    let record = s.record(process.life.pid)?;
    if record.threads >= MAX_THREADS || record.code.is_some() {
        return None;
    }
    record.threads += 1;
    s.last_id += 1;
    let tid = s.last_id;
    let mut task = Task::new(tid, rsp, root, process, kernel_stack);
    (task.fs_base, task.gs_base, task.fpu, task.cores) = (fs_base, gs_base, fpu, cores);
    if suspended {
        task.state = State::Waiting { until: None, input: false, seen: None };
    }
    s.tasks.push(task);
    NEWS.store(true, Ordering::Relaxed);
    Some(tid)
}

/// Destrói as threads encerradas e, com elas, os processos que já não têm nenhuma.
fn sweep() {
    loop {
        let task = {
            let mut s = SCHEDULER.lock();
            assert!(s.current() == 0, "só a tarefa 0 recolhe threads");
            let Some(i) = s.tasks.iter().position(|t| t.state == State::Exited) else { return };
            // As que vêm depois mudam de lugar.
            s.current.iter_mut().filter(|c| **c > i).for_each(|c| *c -= 1);
            s.tasks.remove(i)
        };
        drop(task); // devolve memória, fora da trava
    }
}

/// Roda os programas até `life` terminar e devolver sua memória, ou até `deadline` (em
/// tiques).
pub fn wait_until(life: &Life, deadline: u64) -> Option<i32> {
    loop {
        sweep();
        if let Some(code) = life.code()
            && SCHEDULER.lock().threads(life.pid).next().is_none()
        {
            return Some(code);
        }
        if timer::ticks() >= deadline {
            return None;
        }
        idle();
    }
}

pub fn wait(life: &Life) -> i32 {
    let code = wait_until(life, u64::MAX).unwrap_or(-1);
    tty::reset();
    code
}

pub fn kill(life: &Life) {
    SCHEDULER.lock().kill(life.pid, INTERRUPTED);
}

/// Programas em execução: número, threads e nome.
pub fn running() -> Vec<(u32, usize, String)> {
    let mut found: Vec<(u32, usize, Arc<Shared>)> = Vec::new();
    for t in &SCHEDULER.lock().tasks {
        let (Some(p), false) = (&t.process, matches!(t.state, State::Exited)) else { continue };
        match found.iter_mut().find(|f| f.0 == t.pid) {
            Some(f) => f.1 += 1,
            None => found.push((t.pid, 1, p.clone())),
        }
    }
    found.into_iter().map(|(pid, threads, p)| (pid, threads, p.name.lock().clone())).collect()
}

/// Encerra o programa de número `pid`. `false` se não houver.
pub fn stop(pid: u32) -> bool {
    let mut s = SCHEDULER.lock();
    let exists = s.record(pid).is_some();
    s.kill(pid, INTERRUPTED);
    exists
}

/// Dá a vez aos programas ou, se nenhum puder rodar, dorme até algo acontecer.
pub fn idle() {
    crate::usb::update();
    net::poll();
    net::update();
    sweep();
    alarms();
    windows::update();
    cpu::disable_interrupts();
    if !yield_now() {
        if net::hot() { cores::give_way() } else { cores::sleep() }
    }
    cpu::enable_interrupts();
}

/// Espera `done` na tarefa do console, com tudo o mais andando. `false` se `ticks` passarem.
pub fn pause(ticks: u64, mut done: impl FnMut() -> bool) -> bool {
    let limit = timer::ticks() + ticks;
    loop {
        if done() {
            return true;
        }
        if timer::ticks() >= limit {
            return false;
        }
        idle();
    }
}

/// Executa `f` com o estado da camada e os serviços do kernel, uma thread do processo por
/// vez.
fn with_layer<R>(
    process: &Shared,
    caller: &mut trap::Frame,
    f: impl FnOnce(&mut dyn Process, &mut Sys) -> R,
) -> (R, Leftover) {
    let files = sandbox::view(process.sandbox.as_ref());
    let net = net::View::new(process.sandbox.as_ref());
    let mut user = process.user.lock();
    let User { space, process } = &mut *user;
    let mut locked = space.lock();
    let mut sys = Sys { shared: space, space: &mut locked, files, net, caller, after: Leftover::default() };
    let result = (f(&mut **process, &mut sys), sys.after);
    drop(locked);
    drop(user);
    section::settle();
    result
}

/// O que uma chamada pediu para depois que ela liberar as travas.
#[derive(Default)]
struct Leftover {
    yielded: bool,
    prepared: Option<Box<Prepared>>,
}

/// Entrada de toda chamada de sistema, com interrupções desligadas.
pub extern "sysv64" fn syscall(f: &mut trap::Frame) {
    let regs = f.syscall_regs();
    let mut first = true;
    let (outcome, prepared) = loop {
        let seen = EVENTS.load(Ordering::Relaxed);
        let (outcome, after) =
            with_layer(&process(), f, |p, sys| if first { p.syscall(&regs, sys) } else { p.resume(&regs, sys) });
        first = false;
        match outcome {
            Outcome::Wait { until, input, shared } => {
                block(until, input, shared.then_some(seen));
                exit_if_stopped();
            }
            other => {
                if after.yielded {
                    yield_now();
                }
                break (other, after.prepared);
            }
        }
    };
    match outcome {
        Outcome::Return(v) => f.set_result(v),
        Outcome::Jump => {}
        Outcome::ExitThread(code) => exit_thread(code),
        Outcome::Exit(code) => exit(code),
        Outcome::Replace => replace(f, *prepared.expect("nenhum programa preparado")),
        Outcome::Wait { .. } => unreachable!(),
    }
    settle(f);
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
    fn cores(&self) -> u32 {
        cores::count() as u32
    }
}

impl Host for Sys<'_> {
    fn random(&mut self, buf: &mut [u8]) -> bool {
        Boot.random(buf)
    }
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        Boot.file(name)
    }
    fn cores(&self) -> u32 {
        Boot.cores()
    }
}

/// Um bit para cada núcleo em uso.
fn existing() -> u64 {
    u64::MAX >> (cores::MAX - cores::count())
}

struct Sys<'a> {
    shared: &'a Arc<Mutex<AddressSpace>>,
    space: &'a mut AddressSpace,
    files: sandbox::Disk,
    net: net::View,
    caller: &'a mut trap::Frame,
    after: Leftover,
}

pub fn wake(thread: u32) {
    NEWS.store(true, Ordering::Relaxed);
    SCHEDULER.lock().all_threads().filter(|t| t.tid == thread).for_each(|t| t.woken = true);
}

impl Common for Sys<'_> {
    fn files(&mut self) -> &mut dyn Files {
        &mut self.files
    }
    fn net(&mut self) -> &mut dyn Network {
        &mut self.net
    }
    fn wake(&mut self, thread: u32) {
        wake(thread);
    }
    fn notify(&mut self) {
        notify();
    }
    fn kill(&mut self, life: &Life, code: i32) {
        SCHEDULER.lock().kill(life.pid, code);
    }
}

/// O que resta a um processo que está terminando.
struct Ending(sandbox::Disk, net::View);

impl Common for Ending {
    fn files(&mut self) -> &mut dyn Files {
        &mut self.0
    }
    fn net(&mut self) -> &mut dyn Network {
        &mut self.1
    }
    fn wake(&mut self, thread: u32) {
        wake(thread);
    }
    fn notify(&mut self) {
        notify();
    }
    fn kill(&mut self, life: &Life, code: i32) {
        SCHEDULER.lock().kill(life.pid, code);
    }
}

impl Video for Sys<'_> {
    fn open(&mut self) -> Result<(), VideoError> {
        if !allows_video() {
            return Err(VideoError::Denied);
        }
        self.space.open_video()
    }
    fn close(&mut self) -> Result<(), VideoError> {
        self.space.close_video()
    }
    fn submit(&mut self, commands: Vec<u8>) -> Result<(), VideoError> {
        self.space.video()?.submit(commands).map_err(space::refusal)
    }
    fn share(&mut self, memory: u64, size: u64) -> Result<SharedVideo, VideoError> {
        self.space.share_video(memory, size)
    }
    fn unshare(&mut self, addr: u64) -> Result<(), VideoError> {
        self.space.unshare_video(addr)
    }
}

impl Windows for Sys<'_> {
    fn desk(&mut self) -> Result<Desk, WindowError> {
        windows::with(|d| Ok(d.desk(self.pid())))
    }
    fn create(&mut self, options: Options) -> Result<u32, WindowError> {
        let (process, thread) = current(|t| (t.pid, t.tid));
        windows::with(|d| d.create(desktop::Owner { process, thread }, options))
    }
    fn destroy(&mut self, window: u32) -> Result<(), WindowError> {
        windows::with(|d| d.destroy(self.pid(), window))
    }
    fn change(&mut self, window: u32, change: Change) -> Result<(), WindowError> {
        windows::with(|d| d.change(self.pid(), window, change))
    }
    fn info(&mut self, window: u32) -> Result<Info, WindowError> {
        windows::with(|d| d.info(self.pid(), window))
    }
    fn present(&mut self, window: u32, area: Rect, from: u64, stride: u32) -> Result<(), WindowError> {
        let pid = self.pid();
        windows::present(self.space, pid, window, area, from, stride)
    }
    fn next(&mut self) -> Option<(u32, Event)> {
        windows::with(|d| Ok(d.next(current(|t| t.tid)))).ok()?
    }
    fn pending(&self) -> bool {
        windows::with(|d| Ok(d.pending(current(|t| t.tid)))).unwrap_or(false)
    }
    fn post(&mut self, thread: u32, window: u32, event: Event) -> Result<(), WindowError> {
        let pid = self.pid();
        let alive = |t: &Box<Task>| t.tid == thread && t.state != State::Exited && !t.killed;
        if !SCHEDULER.lock().threads(pid).any(|t| alive(t)) {
            return Err(WindowError::Invalid);
        }
        windows::with(|d| d.post(thread, window, event))
    }
    fn open(&mut self, line: String, folder: String) -> Result<(), WindowError> {
        // Fora de uma sandbox só estão as ferramentas do sistema.
        if process().sandbox.is_some() {
            return Err(WindowError::Denied);
        }
        area::order(line, folder)
    }
    fn pads(&mut self) -> [Option<PadState>; PADS] {
        pads::view(self.desk().is_ok_and(|d| d.focus != 0))
    }
}

impl Sound for Sys<'_> {
    fn open(&mut self, size: usize) -> Result<u32, SoundError> {
        sound::View(process().life.pid).open(size)
    }
    fn close(&mut self, queue: u32) -> Result<(), SoundError> {
        sound::View(process().life.pid).close(queue)
    }
    fn write(&mut self, queue: u32, frames: &[Frame]) -> Result<usize, SoundError> {
        sound::View(process().life.pid).write(queue, frames)
    }
    fn state(&mut self, queue: u32) -> Result<Queue, SoundError> {
        sound::View(process().life.pid).state(queue)
    }
    fn control(&mut self, queue: u32, control: Control) -> Result<(), SoundError> {
        sound::View(process().life.pid).control(queue, control)
    }
}

impl Services for Sys<'_> {
    fn sound(&mut self) -> &mut dyn Sound {
        self
    }
    fn windows(&mut self) -> &mut dyn Windows {
        self
    }
    fn video(&mut self) -> &mut dyn Video {
        self
    }
    fn memory(&mut self) -> &mut dyn Memory {
        self.space
    }
    fn backing(&self) -> &'static dyn Backing {
        &disk::Pages
    }
    fn life(&self) -> Arc<Life> {
        process().life.clone()
    }
    fn lives(&self) -> Vec<Arc<Life>> {
        // Uma sandbox não vê os processos das outras nem os do console.
        let me = process();
        let own = |r: &&Record| me.sandbox.as_ref().is_none_or(|s| s.number == r.life.sandbox);
        SCHEDULER.lock().processes.iter().filter(own).map(|r| r.life.clone()).collect()
    }
    fn signal(&mut self, life: &Life, signal: u32) {
        SCHEDULER.lock().signal(life.pid, signal);
    }
    fn launch(&mut self, launch: &mut Launch) -> Result<Arc<Life>, LaunchError> {
        let me = process();
        let rules = if me.sandbox.is_none() { sandbox::rules() } else { Rules::default() };
        start(launch, Some(&me.life), me.sandbox.clone(), &rules)
    }
    fn replace(&mut self, launch: &mut Launch) -> Result<(), LaunchError> {
        self.after.prepared = Some(Box::new(Prepared::new(launch, process().sandbox.as_ref())?));
        Ok(())
    }
    fn fork(&mut self, process: Box<dyn Process>, how: &Fork) -> Option<Arc<Life>> {
        fork(self.caller, self.shared, self.space, process, how)
    }
    fn console_ready(&mut self) -> bool {
        tty::ready()
    }
    fn console_mode(&mut self) -> &'static Locked<ConsoleMode> {
        &tty::MODE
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
    fn ram(&self) -> (u64, u64) {
        let s = mm::stats();
        (s.usable_frames as u64 * PAGE, s.free_frames as u64 * PAGE)
    }
    fn uptime_ns(&self) -> u64 {
        timer::uptime_ns()
    }
    fn after(&self, ns: u64) -> u64 {
        timer::after(ns)
    }
    fn boot_time(&self) -> u64 {
        boot_time()
    }
    fn yield_now(&mut self) {
        self.after.yielded = true;
    }
    fn thread(&self) -> u32 {
        current(|t| t.tid)
    }
    fn core(&self) -> u32 {
        cores::me() as u32
    }
    fn affinity(&self, thread: u32) -> Option<u64> {
        let pid = self.pid();
        SCHEDULER.lock().threads(pid).find(|t| t.tid == thread).map(|t| t.cores & existing())
    }
    fn barrier(&mut self) {
        // A interrupção que limpa as traduções de endereços serve de barreira. Quem não está
        // rodando passa por uma ao entrar no kernel e ao sair.
        cores::flush_others(self.space.root());
    }
    fn set_affinity(&mut self, thread: u32, mask: u64) -> bool {
        let pid = self.pid();
        let mut s = SCHEDULER.lock();
        let Some(t) = s.threads(pid).find(|t| t.tid == thread).filter(|_| mask & existing() != 0) else {
            return false;
        };
        t.cores = mask;
        NEWS.store(true, Ordering::Relaxed);
        // Pode ser esta mesma, e em um núcleo que já não é dela.
        self.after.yielded = true;
        true
    }
    fn spawn(&mut self, start: Start) -> Option<u32> {
        spawn_thread(self.caller, self.space.root(), start)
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
