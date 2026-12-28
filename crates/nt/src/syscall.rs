//! Chamadas de sistema feitas pela nossa `ntdll`.

use crate::exceptions;
use crate::files::read_library;
use crate::handles::{Item, Table, clear, drop_item};
use crate::io::{Operation, Try};
use crate::pe::Image;
use crate::sockets::Watched;
use crate::threads::Apc;
use crate::world::{Object, World};
use abi::io::Locked;
use abi::{Common, ConsoleMode, Fault, LoadError, MemError, Memory, Outcome, Process, Prot, Services, SyscallRegs};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::{PAGE, USER_MIN, USER_TOP, align_down, align_up};
use ntabi::{CURRENT_PROCESS, Call, mem, status, teb};

pub type Res = Result<(), u32>;

/// Limite de reservas por processo, para conter o uso de memória do kernel.
const MAX_REGIONS: usize = 4096;
/// Intervalos de 100 ns entre 1601 e 1970.
pub const EPOCH_1601: u64 = 116_444_736_000_000_000;

pub fn code(e: MemError) -> u32 {
    match e {
        MemError::BadAddress => status::ACCESS_VIOLATION,
        MemError::Overlap => status::CONFLICTING_ADDRESSES,
        MemError::OutOfMemory => status::NO_MEMORY,
        MemError::WritableCode | MemError::ReadOnly => status::ACCESS_DENIED,
        MemError::Disk => status::IO_DEVICE_ERROR,
    }
}

pub struct NtProcess {
    pub teb: u64,
    /// Entrada da `ntdll`, por onde toda thread começa, e pilha pedida pelo programa.
    pub entry: u64,
    pub stack: u64,
    started: bool,
    /// Função da `ntdll` que recebe as exceções; zero até ela se registrar.
    pub dispatcher: u64,
    /// Reservas de `NtAllocateVirtualMemory`: base e tamanho.
    regions: BTreeMap<u64, u64>,
    /// Vistas de seções: base e tamanho.
    pub views: BTreeMap<u64, u64>,
    pub world: &'static World,
    pub table: Arc<Locked<Table>>,
    /// Pilha de cada thread, vazia na primeira, que dura até o fim.
    pub threads: BTreeMap<u32, (u64, u64)>,
    /// Operações que continuam enquanto o programa segue.
    pub pending: Vec<Operation>,
    pub watched: Vec<Watched>,
    pub tries: BTreeMap<u32, Try>,
    pub apcs: BTreeMap<u32, VecDeque<Apc>>,
    /// Falta entregar o `\n` de um fim de linha já iniciado.
    pub pending_lf: bool,
}

impl NtProcess {
    pub fn new(teb: u64, entry: u64, stack: u64, table: Arc<Locked<Table>>, world: &'static World) -> Self {
        Self {
            teb,
            entry,
            stack,
            started: false,
            dispatcher: 0,
            regions: BTreeMap::new(),
            views: BTreeMap::new(),
            world,
            table,
            threads: BTreeMap::new(),
            pending: Vec::new(),
            watched: Vec::new(),
            tries: BTreeMap::new(),
            apcs: BTreeMap::new(),
            pending_lf: false,
        }
    }

    /// Reserva que contém `addr`.
    fn region(&self, addr: u64) -> Option<(u64, u64)> {
        self.regions.range(..=addr).next_back().map(|(&b, &l)| (b, l)).filter(|&(b, l)| addr < b + l)
    }

    /// Confere se `len` bytes cabem em `want`, ou escolhe um lugar se ele for zero.
    pub fn choose(&self, want: u64, len: u64, m: &mut dyn Memory) -> Result<u64, u32> {
        let base = if want == 0 {
            let at = m.reserve(len.checked_add(mem::GRANULARITY).ok_or(status::NO_MEMORY)?).map_err(code)?;
            align_up(at, mem::GRANULARITY)
        } else {
            want
        };
        let end = base.checked_add(len).filter(|&e| base >= USER_MIN && e <= USER_TOP);
        let end = end.ok_or(status::INVALID_PARAMETER)?;
        let taken =
            self.region(end - 1).is_some_and(|(b, l)| b + l > base) || self.regions.range(base..end).next().is_some();
        // A faixa pode ter algo que não veio daqui: imagens, pilha, TEB, vistas.
        if taken || !m.is_free(base, len) {
            return Err(status::CONFLICTING_ADDRESSES);
        }
        if self.regions.len() + self.views.len() >= MAX_REGIONS {
            return Err(status::NO_MEMORY);
        }
        Ok(base)
    }

    fn allocate(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let kind = a.stack(0, sys)? as u32;
        let prot = protection(a.stack(1, sys)? as u32)?;
        let m = sys.memory();
        let (want, len) = (read_u64(m, a.0.rdx)?, read_u64(m, a.0.r9)?);
        if len == 0 || len > USER_TOP || kind & !(mem::COMMIT | mem::RESERVE | 0x10_0000) != 0 {
            return Err(status::INVALID_PARAMETER);
        }
        if prot.write && prot.exec {
            return Err(status::ACCESS_DENIED);
        }
        // Compromisso sem endereço reserva também.
        let reserve = kind & mem::RESERVE != 0 || want == 0;
        if !reserve && kind & mem::COMMIT == 0 {
            return Err(status::INVALID_PARAMETER);
        }
        let start = align_down(want, if reserve { mem::GRANULARITY } else { PAGE });
        let len = align_up(want - start + len, PAGE);
        let base = if reserve {
            self.choose(start, len, m)?
        } else if let Some((b, l)) = self.section_view(start) {
            // As páginas de uma vista já estão comprometidas.
            if start + len > b + l {
                return Err(status::CONFLICTING_ADDRESSES);
            }
            start
        } else {
            let (b, l) = self.region(start).ok_or(status::CONFLICTING_ADDRESSES)?;
            if start + len > b + l {
                return Err(status::CONFLICTING_ADDRESSES);
            }
            start
        };
        if kind & mem::COMMIT != 0 {
            commit(m, base, len, prot, reserve)?;
        }
        if reserve {
            self.regions.insert(base, len);
        }
        m.write(a.0.rdx, &base.to_le_bytes()).map_err(code)?;
        m.write(a.0.r9, &len.to_le_bytes()).map_err(code)
    }

    fn free(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let m = sys.memory();
        let (addr, len) = (read_u64(m, a.0.rdx)?, read_u64(m, a.0.r8)?);
        let (base, size) = self.region(addr).ok_or(status::INVALID_PARAMETER)?;
        let (start, len) = match a.0.r9 as u32 {
            mem::RELEASE if addr == base && (len == 0 || align_up(len.min(USER_TOP), PAGE) == size) => {
                self.regions.remove(&base);
                (base, size)
            }
            mem::DECOMMIT if len == 0 && addr == base => (base, size),
            mem::DECOMMIT if len != 0 && len <= base + size - addr => {
                let start = align_down(addr, PAGE);
                (start, align_up(addr + len, PAGE) - start)
            }
            _ => return Err(status::INVALID_PARAMETER),
        };
        m.unmap(start, len).map_err(code)?;
        m.write(a.0.rdx, &start.to_le_bytes()).map_err(code)?;
        m.write(a.0.r8, &len.to_le_bytes()).map_err(code)
    }

    fn query(&self, a: &Args, sys: &mut dyn Services) -> Res {
        const MAX_PAGES: u64 = 0x1_0000;
        let len = a.stack(0, sys)?;
        if a.0.r8 as u32 != 0 || len < 48 {
            return Err(status::INVALID_PARAMETER);
        }
        let m = sys.memory();
        let start = align_down(a.0.rdx, PAGE);
        if start >= USER_TOP {
            return Err(status::INVALID_PARAMETER);
        }
        let prot = m.query(start);
        let view = self.section_view(start);
        let find = |at| self.region(at).or(self.section_view(at));
        let region = find(start);
        let end = region.map_or(USER_TOP, |(b, l)| b + l);
        let mut stop = start + PAGE;
        while stop < end && stop - start < MAX_PAGES * PAGE && m.query(stop) == prot && find(stop) == region {
            stop += PAGE;
        }
        let state = match (prot, region) {
            (Some(_), _) => mem::COMMIT,
            (None, Some(_)) => mem::RESERVE,
            _ => mem::FREE,
        };
        let page = prot.map_or(0, page_flags);
        let kind = match state {
            mem::FREE => 0,
            _ if view.is_some() => mem::MAPPED,
            _ => mem::PRIVATE,
        };
        let mut out = [0u8; 48];
        out[..8].copy_from_slice(&start.to_le_bytes());
        out[8..16].copy_from_slice(&region.map_or(start, |r| r.0).to_le_bytes());
        out[16..20].copy_from_slice(&page.to_le_bytes());
        out[24..32].copy_from_slice(&(stop - start).to_le_bytes());
        out[32..36].copy_from_slice(&state.to_le_bytes());
        out[36..40].copy_from_slice(&page.to_le_bytes());
        out[40..44].copy_from_slice(&kind.to_le_bytes());
        m.write(a.0.r9, &out).map_err(code)
    }

    fn call(&mut self, call: Call, a: &Args, sys: &mut dyn Services) -> Res {
        let r = a.0;
        // O primeiro argumento destas é o processo; só existe o próprio.
        let own = matches!(
            call,
            Call::AllocateVirtualMemory
                | Call::FreeVirtualMemory
                | Call::ProtectVirtualMemory
                | Call::QueryVirtualMemory
        );
        if own && r.r10 != CURRENT_PROCESS {
            return Err(status::INVALID_HANDLE);
        }
        match call {
            Call::Close => self.close(r.r10, sys),
            Call::CreateFile => self.create(a, false, sys),
            Call::OpenFile => self.create(a, true, sys),
            Call::QueryInformationFile => self.query_file(a, sys),
            Call::SetInformationFile => self.set(a, sys),
            Call::QueryDirectoryFile => self.list(a, sys),
            Call::QueryFullAttributesFile => self.attributes(a, sys),
            Call::QueryVolumeInformationFile => self.volume(a, sys),
            Call::DuplicateObject => self.duplicate(a, sys),
            Call::AllocateVirtualMemory => self.allocate(a, sys),
            Call::FreeVirtualMemory => self.free(a, sys),
            Call::ProtectVirtualMemory => {
                let old_at = a.stack(0, sys)?;
                let prot = protection(r.r9 as u32)?;
                let m = sys.memory();
                let (addr, len) = (read_u64(m, r.rdx)?, read_u64(m, r.r8)?);
                let end = addr.checked_add(len).filter(|&e| e <= USER_TOP).ok_or(status::INVALID_PARAMETER)?;
                let start = align_down(addr, PAGE);
                let len = align_up(end, PAGE) - start;
                let old = page_flags(m.query(start).ok_or(status::CONFLICTING_ADDRESSES)?);
                // Grava antes de mudar: a própria página pode deixar de aceitar escrita.
                m.write(old_at, &old.to_le_bytes()).map_err(code)?;
                m.write(r.rdx, &start.to_le_bytes()).map_err(code)?;
                m.write(r.r8, &len.to_le_bytes()).map_err(code)?;
                m.protect(start, len, prot).map_err(code)
            }
            Call::QueryVirtualMemory => self.query(a, sys),
            Call::CreateThread => self.create_thread(a, sys),
            Call::ResumeThread => self.resume_thread(a, sys),
            Call::QueryInformationThread => self.query_thread(a, sys),
            Call::CreateEvent => self.create_event(a, sys),
            Call::SetEvent => self.change_event(a, true, sys),
            Call::CreateSection => self.create_section(a, sys),
            Call::MapView => self.map_view(a, sys),
            Call::UnmapView => self.unmap_view(a, sys),
            Call::FlushView => self.flush_view(a, sys),
            Call::CreateTimer => self.create_timer(a, sys),
            Call::SetTimer => self.set_timer(a, sys),
            Call::Video => crate::video::call(a, sys),
            Call::Window => crate::window::call(a, sys),
            Call::Sound => crate::sound::call(a, sys),
            Call::ResetEvent => self.change_event(a, false, sys),
            Call::CreateMutant => self.create_mutex(a, sys),
            Call::ReleaseMutant => self.release_mutex(a, sys),
            Call::CreateSemaphore => self.create_semaphore(a, sys),
            Call::ReleaseSemaphore => self.release_semaphore(a, sys),
            Call::WakeByAddress => self.wake_address(a, sys),
            Call::SetDispatcher => {
                self.dispatcher = r.r10;
                Ok(())
            }
            Call::OpenProcess => self.open_process(a, sys),
            Call::QueryProcess => self.query_process(a, sys),
            Call::OpenNamed => self.open_named(a, sys),
            Call::HandleFlags => self.handle_flags(a, sys),
            Call::CreatePipe => self.create_pipe(a, sys),
            Call::CreateNamedPipe => self.create_named_pipe(a, sys),
            Call::CancelIo => self.cancel_io(a, sys),
            Call::Affinity => self.affinity(a, sys),
            Call::Barrier => {
                sys.barrier();
                Ok(())
            }
            Call::CreatePort => self.publish(r.r10, 0, Object::Port(VecDeque::new()), sys),
            Call::PostPort => self.post(a, sys),
            Call::OpenSocket => self.open_socket(a, sys),
            Call::CreateJob => self.publish(r.r10, r.rdx, Object::Job { members: Vec::new(), limits: 0 }, sys),
            Call::AssignJob => self.assign_job(a, sys),
            Call::SetJob => self.set_job(a, sys),
            Call::QueryJob => self.query_job(a, sys),
            Call::TerminateJob => self.terminate_job(a, sys),
            Call::QueueApc => self.queue_apc(a, sys),
            Call::NextApc => self.next_apc(a, sys),
            Call::ConsoleMode => {
                sys.console_mode().with(|m| *m = ConsoleMode { lines: r.r10 & 1 != 0, echo: r.r10 & 2 != 0 });
                Ok(())
            }
            // As que podem suspender ou encerrar a thread são tratadas antes.
            Call::TerminateProcess
            | Call::WriteFile
            | Call::ReadFile
            | Call::FlushBuffersFile
            | Call::CreateProcess
            | Call::PipeControl
            | Call::Network
            | Call::WaitPipe
            | Call::WaitIo
            | Call::RemovePort
            | Call::DelayExecution
            | Call::WaitForSingleObject
            | Call::WaitForMultipleObjects
            | Call::WaitOnAddress
            | Call::Continue
            | Call::RaiseException
            | Call::TerminateThread => Err(status::NOT_IMPLEMENTED),
            Call::YieldExecution => {
                sys.yield_now();
                Ok(())
            }
            Call::QuerySystemTime => {
                let t = system_time(sys);
                sys.memory().write(r.r10, &t.to_le_bytes()).map_err(code)
            }
            Call::Ram => {
                let (total, free) = sys.ram();
                sys.memory().write(r.r10, &total.to_le_bytes()).map_err(code)?;
                sys.memory().write(r.r10 + 8, &free.to_le_bytes()).map_err(code)
            }
            Call::QueryPerformanceCounter => {
                let t = sys.uptime_ns() / 100;
                sys.memory().write(r.r10, &t.to_le_bytes()).map_err(code)?;
                if r.rdx != 0 {
                    sys.memory().write(r.rdx, &10_000_000u64.to_le_bytes()).map_err(code)?;
                }
                Ok(())
            }
            Call::MapImage => {
                let mut name = [0; 260];
                let name = name.get_mut(..r.rdx as usize).ok_or(status::OBJECT_NAME_NOT_FOUND)?;
                sys.memory().read(r.r10, name).map_err(code)?;
                let name = String::from_utf8_lossy(name);
                let from_disk;
                let bytes = match sys.file(&name) {
                    Some(b) => b,
                    None => {
                        from_disk = read_library(&name, sys)?;
                        &from_disk
                    }
                };
                let base = Image::parse(bytes).and_then(|i| i.map(sys.memory())).map_err(|e| match e {
                    LoadError::Memory(e) => code(e),
                    _ => status::INVALID_IMAGE_FORMAT,
                })?;
                sys.memory().write(r.r8, &base.to_le_bytes()).map_err(code)
            }
            Call::Random => {
                let mut buf = [0; 256];
                let part = buf.get_mut(..r.rdx as usize).ok_or(status::INVALID_PARAMETER)?;
                if !sys.random(part) {
                    return Err(status::NOT_SUPPORTED);
                }
                sys.memory().write(r.r10, part).map_err(code)
            }
            Call::ConsoleSize => {
                let (rows, cols) = sys.console_size();
                let v = u32::from(rows) << 16 | u32::from(cols);
                sys.memory().write(r.r10, &v.to_le_bytes()).map_err(code)
            }
        }
    }
}

impl NtProcess {
    fn dispatch(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        let Some(&call) = Call::ALL.get(r.rax as u32 as usize) else {
            sys.log_unknown(r.rax);
            return Outcome::Return(status::NOT_IMPLEMENTED.into());
        };
        let a = Args(r);
        let done = |()| Outcome::Return(status::SUCCESS.into());
        let result = match call {
            Call::TerminateProcess => self.terminate_process(&a, sys),
            Call::WriteFile => self.write(&a, sys),
            Call::ReadFile => self.read(&a, sys),
            Call::FlushBuffersFile => self.flush(&a, sys),
            Call::CreateProcess => self.create_process(&a, sys).map(done),
            Call::PipeControl => self.pipe_control(&a, sys),
            Call::Network => self.network(&a, sys),
            Call::WaitPipe => self.wait_pipe(&a, sys),
            Call::WaitIo => self.until_done(Some(r.r10), r.rdx, 0, sys),
            Call::RemovePort => self.remove(&a, sys),
            Call::DelayExecution => self.delay(&a, sys),
            Call::WaitForSingleObject => self.wait_one(&a, sys),
            Call::WaitForMultipleObjects => self.wait_many(&a, sys),
            Call::WaitOnAddress => self.wait_address(&a, sys),
            Call::TerminateThread => self.terminate_thread(&a, sys),
            Call::Continue => self.continue_at(&a, sys),
            Call::RaiseException => self.raise(&a, sys),
            _ => self.call(call, &a, sys).map(done),
        };
        result.unwrap_or_else(|e| Outcome::Return(e.into()))
    }
}

impl Process for NtProcess {
    fn finish(&mut self, sys: &mut dyn Common) {
        for o in core::mem::take(&mut self.pending) {
            drop_item(Item::File(o.open), self.world, sys);
        }
        clear(&self.table, self.world, sys);
        let threads: Vec<u32> = core::mem::take(&mut self.threads).into_keys().collect();
        self.world.with(|w| w.forget(&threads, &self.table, sys));
    }

    fn syscall(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        if !core::mem::replace(&mut self.started, true) {
            // O número do processo só existe depois do carregamento.
            let pid = sys.pid();
            self.first_thread(sys);
            self.world.with(|w| {
                w.tables.entry(pid).or_insert_with(|| self.table.clone());
            });
            for at in [teb::PROCESS_ID, teb::THREAD_ID] {
                let _ = sys.memory().write(self.teb + at as u64, &u64::from(pid).to_le_bytes());
            }
        }
        self.pump(sys);
        if !self.tries.is_empty() {
            self.tries.remove(&sys.thread());
        }
        self.dispatch(r, sys)
    }

    fn resume(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        self.pump(sys);
        match self.waiting(sys) {
            Some(outcome) => outcome,
            None => self.dispatch(r, sys),
        }
    }

    fn fault(&mut self, fault: Fault, sys: &mut dyn Services) -> bool {
        self.deliver_fault(fault, sys)
    }

    fn fault_code(&self, fault: Fault) -> i32 {
        exceptions::fault_status(fault) as i32
    }
}

pub struct Args<'a>(pub &'a SyscallRegs);

impl Args<'_> {
    /// Argumentos a partir do quinto, que ficam na pilha.
    pub fn stack(&self, i: u64, sys: &mut dyn Services) -> Result<u64, u32> {
        read_u64(sys.memory(), self.0.rsp.wrapping_add(0x28 + i * 8))
    }
}

pub fn read_u64(m: &mut dyn Memory, addr: u64) -> Result<u64, u32> {
    let mut b = [0; 8];
    m.read(addr, &mut b).map_err(code)?;
    Ok(u64::from_le_bytes(b))
}

/// Preenche `IO_STATUS_BLOCK`.
pub fn finish_io(iosb: u64, done: u32, sys: &mut dyn Services) -> Res {
    let mut b = [0; 16];
    b[8..12].copy_from_slice(&done.to_le_bytes());
    sys.memory().write(iosb, &b).map_err(code)
}

pub fn system_time(sys: &dyn Services) -> u64 {
    EPOCH_1601 + sys.boot_time() * 10_000_000 + sys.uptime_ns() / 100
}

pub fn protection(p: u32) -> Result<Prot, u32> {
    let (read, write, exec) = match p {
        mem::NOACCESS => (false, false, false),
        mem::READONLY => (true, false, false),
        mem::READWRITE | mem::WRITECOPY => (true, true, false),
        mem::EXECUTE | mem::EXECUTE_READ => (true, false, true),
        mem::EXECUTE_READWRITE | mem::EXECUTE_WRITECOPY => (true, true, true),
        _ => return Err(status::INVALID_PARAMETER),
    };
    Ok(Prot { read, write, exec })
}

fn page_flags(p: Prot) -> u32 {
    match (p.read, p.write, p.exec) {
        (false, ..) => mem::NOACCESS,
        (true, false, false) => mem::READONLY,
        (true, true, false) => mem::READWRITE,
        (true, false, true) => mem::EXECUTE_READ,
        (true, true, true) => mem::EXECUTE_READWRITE,
    }
}

/// Compromete páginas. Em reservas antigas, as já comprometidas são mantidas e só
/// trocam de permissão, como no Windows.
fn commit(m: &mut dyn Memory, base: u64, len: u64, prot: Prot, fresh: bool) -> Res {
    if fresh {
        return m.map(base, len, prot).map_err(code);
    }
    for at in (base..base + len).step_by(PAGE as usize) {
        match m.query(at) {
            Some(_) => m.protect(at, PAGE, prot),
            None => m.map(at, PAGE, prot),
        }
        .map_err(code)?;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use abi::fs::Files as _;
    use abi::testing::Fake;
    use ntabi::{STDIN, STDOUT, info};

    pub const AREA: u64 = 0x10_0000;
    /// Processo ligado ao console, em um mundo só dele.
    pub fn process(teb: u64, entry: u64) -> NtProcess {
        let world = Box::leak(Box::new(Locked::new(crate::world::State::new())));
        let console = abi::io::Open::device(abi::io::Kind::Console, true, true);
        let (table, _) = crate::processes::standard(core::array::from_fn(|_| Some(console.clone())));
        NtProcess::new(teb, entry, 0, Arc::new(Locked::new(table)), world)
    }
    pub fn setup() -> (NtProcess, Fake) {
        let mut f = Fake::default();
        f.map(AREA, 4 * PAGE, Prot::RW).unwrap();
        (process(AREA + 2 * PAGE, 0x7000), f)
    }
    pub fn go(p: &mut NtProcess, s: &mut Fake, call: Call, a: &[u64]) -> u32 {
        match run(p, s, call, a) {
            Outcome::Return(v) => v as u32,
            o => panic!("{o:?}"),
        }
    }
    /// Quatro argumentos em registradores e os demais na pilha.
    pub fn run(p: &mut NtProcess, s: &mut Fake, call: Call, a: &[u64]) -> Outcome {
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let rsp = AREA + PAGE;
        for i in 4..a.len() {
            s.write(rsp + 8 + i as u64 * 8, &a[i].to_le_bytes()).unwrap();
        }
        let r =
            SyscallRegs { rax: call as u64, r10: at(0), rdx: at(1), r8: at(2), r9: at(3), rsp, ..Default::default() };
        p.syscall(&r, s)
    }
    /// Continua a última chamada, com os argumentos que ainda estão na pilha.
    pub fn again(p: &mut NtProcess, s: &mut Fake, call: Call, a: &[u64]) -> Outcome {
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let rsp = AREA + PAGE;
        let r =
            SyscallRegs { rax: call as u64, r10: at(0), rdx: at(1), r8: at(2), r9: at(3), rsp, ..Default::default() };
        p.resume(&r, s)
    }
    pub fn put(s: &mut Fake, at: u64, v: u64) -> u64 {
        s.write(AREA + at, &v.to_le_bytes()).unwrap();
        AREA + at
    }
    pub fn val(s: &mut Fake, at: u64) -> u64 {
        read_u64(s, AREA + at).unwrap()
    }
    const ME: u64 = CURRENT_PROCESS;

    #[test]
    fn numbers_match_table() {
        for (i, c) in Call::ALL.into_iter().enumerate() {
            assert_eq!(c as usize, i);
        }
    }

    #[test]
    fn reserve_commit_release() {
        let (mut p, mut s) = setup();
        let (b, n) = (put(&mut s, 0, 0), put(&mut s, 8, 100_000));
        let alloc = |p: &mut _, s: &mut _, kind: u32, prot: u32| {
            go(p, s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), prot.into()])
        };
        assert_eq!(alloc(&mut p, &mut s, mem::RESERVE, mem::READWRITE), 0);
        let base = val(&mut s, 0);
        assert_eq!((base % mem::GRANULARITY, val(&mut s, 8)), (0, align_up(100_000, PAGE)));
        assert!(s.write(base, &[1]).is_err());
        // Compromete só a segunda página.
        put(&mut s, 0, base + PAGE);
        put(&mut s, 8, 1);
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), 0);
        assert!(s.write(base + PAGE, &[7]).is_ok() && s.write(base, &[1]).is_err());
        // Comprometer de novo não apaga.
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), 0);
        let mut x = [0];
        s.read(base + PAGE, &mut x).unwrap();
        assert_eq!(x, [7]);
        // Fora da reserva, sobreposta, e gravável com execução.
        put(&mut s, 0, base + (100 << 12));
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), status::CONFLICTING_ADDRESSES);
        put(&mut s, 0, base);
        assert_eq!(alloc(&mut p, &mut s, mem::RESERVE, mem::READWRITE), status::CONFLICTING_ADDRESSES);
        put(&mut s, 0, 0);
        assert_eq!(alloc(&mut p, &mut s, 0x3000, mem::EXECUTE_READWRITE), status::ACCESS_DENIED);
        // Liberação exige a base; depois dela a memória some.
        let free = |p: &mut _, s: &mut _| go(p, s, Call::FreeVirtualMemory, &[ME, b, n, mem::RELEASE.into()]);
        put(&mut s, 0, base + PAGE);
        put(&mut s, 8, 0);
        assert_eq!(free(&mut p, &mut s), status::INVALID_PARAMETER);
        put(&mut s, 0, base);
        assert_eq!(free(&mut p, &mut s), 0);
        assert!(s.read(base + PAGE, &mut x).is_err());
        assert_eq!(free(&mut p, &mut s), status::INVALID_PARAMETER);
    }

    #[test]
    fn cannot_reserve_over_existing_memory() {
        let (mut p, mut s) = setup();
        let (b, n) = (put(&mut s, 0, AREA), put(&mut s, 8, 1));
        for kind in [mem::RESERVE, mem::RESERVE | mem::COMMIT] {
            let r = go(&mut p, &mut s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), 2]);
            assert_eq!(r, status::CONFLICTING_ADDRESSES);
        }
    }

    #[test]
    fn hostile_sizes_do_not_overflow() {
        let (mut p, mut s) = setup();
        for want in [0, 1, PAGE, 0xffff, USER_TOP - 1, USER_TOP, u64::MAX] {
            for len in [0, 1, USER_TOP, USER_TOP + 1, u64::MAX] {
                for kind in [0, mem::COMMIT, mem::RESERVE, 0x3000, u32::MAX] {
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    if len == 1 && want == 0 {
                        continue;
                    }
                    let r = go(&mut p, &mut s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), 4]);
                    if len != 1 {
                        assert_ne!(r, 0, "{want:#x} {len:#x} {kind:#x}");
                    }
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    go(&mut p, &mut s, Call::FreeVirtualMemory, &[ME, b, n, kind.into()]);
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    go(&mut p, &mut s, Call::ProtectVirtualMemory, &[ME, b, n, 4, AREA + 16]);
                }
            }
        }
    }

    #[test]
    fn write_and_protect() {
        let (mut p, mut s) = setup();
        s.write(AREA + 100, b"oi").unwrap();
        let w = |h, a, n| [h, 0, 0, 0, AREA + 32, a, n, 0, 0];
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDOUT, AREA + 100, 2)), 0);
        assert_eq!(s.output, b"oi");
        assert_eq!(val(&mut s, 40), 2);
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDIN, AREA + 100, 2)), status::ACCESS_DENIED);
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDOUT, 0xffff_8000_0000_0000, 2)), status::ACCESS_VIOLATION);
        let (b, n) = (put(&mut s, 0, AREA + 3 * PAGE + 5), put(&mut s, 8, 1));
        assert_eq!(go(&mut p, &mut s, Call::ProtectVirtualMemory, &[ME, b, n, 2, AREA + 16]), 0);
        assert_eq!(val(&mut s, 16) as u32, mem::READWRITE);
        assert!(s.write(AREA + 3 * PAGE, &[0]).is_err());
        assert_eq!(go(&mut p, &mut s, Call::QueryVirtualMemory, &[ME, AREA + 3 * PAGE, 0, AREA + 200, 48]), 0);
        assert_eq!(val(&mut s, 200 + 24), PAGE);
        assert_eq!(val(&mut s, 200 + 36) as u32, mem::READONLY);
    }

    /// Escreve um texto e o UNICODE_STRING dele; devolve o endereço da estrutura.
    pub fn text(s: &mut Fake, at: u64, t: &str) -> u64 {
        let b: Vec<u8> = t.encode_utf16().flat_map(u16::to_le_bytes).collect();
        put(s, at, b.len() as u64);
        put(s, at + 8, AREA + at + 16);
        s.write(AREA + at + 16, &b).unwrap();
        AREA + at
    }
    pub fn object(s: &mut Fake, root: u64, name: &str) -> u64 {
        let t = text(s, 0x3000, name);
        put(s, 0x2f08, root);
        put(s, 0x2f10, t);
        AREA + 0x2f00
    }
    /// Abre com leitura, escrita e exclusão. Devolve o código e o handle.
    fn create(p: &mut NtProcess, s: &mut Fake, root: u64, name: &str, disposition: u64, options: u64) -> (u32, u64) {
        let o = object(s, root, name);
        let access = 0xc001_0000;
        let r = go(p, s, Call::CreateFile, &[AREA, access, o, AREA + 32, 0, 0x80, 7, disposition, options, 0, 0]);
        (r, val(s, 0))
    }
    const OPEN: u64 = 1;
    const CREATE: u64 = 2;

    #[test]
    fn files() {
        let (mut p, mut s) = setup();
        let (r, dir) = create(&mut p, &mut s, 0, r"\??\C:\pasta", CREATE, 1);
        assert_eq!((r, dir % 4, val(&mut s, 40)), (0, 0, 2));
        let (r, f) = create(&mut p, &mut s, dir, "Ação.txt", CREATE, 0x40);
        assert_eq!(r, 0);
        for (name, disposition, options, want) in [
            (r"\??\c:\PASTA\AÇÃO.TXT", CREATE, 0, status::OBJECT_NAME_COLLISION),
            (r"\??\C:\nada", OPEN, 0, status::OBJECT_NAME_NOT_FOUND),
            (r"\??\C:\nada\x", OPEN, 0, status::OBJECT_PATH_NOT_FOUND),
            (r"\??\C:\nada\x", CREATE, 0, status::OBJECT_PATH_NOT_FOUND),
            (r"\??\D:\x", OPEN, 0, status::OBJECT_PATH_NOT_FOUND),
            (r"C:\x", OPEN, 0, status::OBJECT_PATH_NOT_FOUND),
            (r"\??\C:\a:b", CREATE, 0, status::OBJECT_NAME_INVALID),
            (r"\??\C:\pasta", OPEN, 0x40, status::FILE_IS_A_DIRECTORY),
            (r"\??\C:\pasta\ação.txt", OPEN, 1, status::NOT_A_DIRECTORY),
            (r"\??\C:\pasta\ação.txt\", OPEN, 0, status::NOT_A_DIRECTORY),
        ] {
            assert_eq!(create(&mut p, &mut s, 0, name, disposition, options), (want, 0), "{name}");
        }
        s.write(AREA + 100, b"0123456789").unwrap();
        let io = |h, at: u64, n, offset: u64| [h, 0, 0, 0, AREA + 32, AREA + at, n, offset, 0];
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(f, 100, 10, 0)), 0);
        assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(f, 200, 10, 0)), status::END_OF_FILE);
        let four = put(&mut s, 64, 4);
        assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(f, 200, 100, four)), 0);
        let mut b = [0; 6];
        s.read(AREA + 200, &mut b).unwrap();
        assert_eq!((&b, val(&mut s, 40)), (b"456789", 6));
        // -1 acrescenta ao fim.
        let end = put(&mut s, 64, u64::MAX);
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(f, 100, 2, end)), 0);
        let class = |h, c: u32, n: u64| [h, AREA + 32, AREA + 300, n, c.into()];
        assert_eq!(go(&mut p, &mut s, Call::QueryInformationFile, &class(f, info::STANDARD, 24)), 0);
        assert_eq!(val(&mut s, 308), 12);
        assert_eq!(
            go(&mut p, &mut s, Call::QueryInformationFile, &class(f, info::STANDARD, 23)),
            status::INFO_LENGTH_MISMATCH
        );
        put(&mut s, 300, 5);
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &class(f, info::END_OF_FILE, 8)), 0);
        assert_eq!(s.volume.stat("/pasta/ação.txt").unwrap().size, 5);

        // Pasta ocupada não pode ser apagada; vazia, some ao fechar.
        put(&mut s, 300, 1);
        let delete = class(dir, info::DISPOSITION, 1);
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &delete), status::DIRECTORY_NOT_EMPTY);
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &class(f, info::DISPOSITION, 1)), 0);
        assert_eq!(go(&mut p, &mut s, Call::Close, &[f]), 0);
        assert_eq!(go(&mut p, &mut s, Call::Close, &[f]), status::INVALID_HANDLE);
        assert!(s.volume.stat("/pasta/ação.txt").is_err());
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &delete), 0);
        p.finish(&mut s);
        assert!(s.volume.stat("/pasta").is_err());
    }

    #[test]
    fn delete_never_hits_a_replacement() {
        let (mut p, mut s) = setup();
        let (_, f) = create(&mut p, &mut s, 0, r"\??\C:\a", CREATE, 0x1000);
        // Outro programa tira o arquivo dali e põe outro no lugar.
        s.volume.rename("/a", "/b", false).unwrap();
        s.volume.create_dir("/a").unwrap();
        assert_eq!(go(&mut p, &mut s, Call::Close, &[f]), 0);
        assert!(s.volume.stat("/a").unwrap().directory && s.volume.stat("/b").is_ok());
    }

    #[test]
    fn lists_and_renames() {
        let (mut p, mut s) = setup();
        let (_, dir) = create(&mut p, &mut s, 0, r"\??\C:\d", CREATE, 1);
        for n in ["um.txt", "dois.txt", "três.log"] {
            let (r, h) = create(&mut p, &mut s, dir, n, CREATE, 0);
            assert_eq!((r, go(&mut p, &mut s, Call::Close, &[h])), (0, 0));
        }
        let filter = text(&mut s, 0x3000, "*.TXT");
        let list =
            |single, filter, restart, len| [dir, 0, 0, 0, AREA + 32, AREA + 0x400, len, 1, single, filter, restart];
        let names = |s: &mut Fake| {
            let (mut at, mut out) = (0x400, vec![]);
            loop {
                let mut b = vec![0; (val(s, at + 56) >> 32) as usize];
                s.read(AREA + at + 64, &mut b).unwrap();
                let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                out.push(String::from_utf16(&u).unwrap());
                match val(s, at) as u32 {
                    0 => return out,
                    n => at += u64::from(n),
                }
            }
        };
        assert_eq!(go(&mut p, &mut s, Call::QueryDirectoryFile, &list(1, filter, 0, 600)), 0);
        assert_eq!(names(&mut s), ["um.txt"]);
        // O filtro da primeira chamada continua valendo.
        assert_eq!(go(&mut p, &mut s, Call::QueryDirectoryFile, &list(0, 0, 0, 600)), 0);
        assert_eq!(names(&mut s), ["dois.txt"]);
        assert_eq!(go(&mut p, &mut s, Call::QueryDirectoryFile, &list(0, 0, 0, 600)), status::NO_MORE_FILES);
        let all = text(&mut s, 0x3000, "*");
        assert_eq!(go(&mut p, &mut s, Call::QueryDirectoryFile, &list(0, all, 1, 600)), 0);
        assert_eq!(names(&mut s), [".", "..", "um.txt", "dois.txt", "três.log"]);

        let (_, f) = create(&mut p, &mut s, dir, "um.txt", OPEN, 0);
        let rename = |s: &mut Fake, replace: u64, name: &str| {
            let b: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            put(s, 0x800, replace);
            put(s, 0x808, 0);
            put(s, 0x810, b.len() as u64);
            s.write(AREA + 0x814, &b).unwrap();
            [f, AREA + 32, AREA + 0x800, 20 + b.len() as u64, info::RENAME.into()]
        };
        let r = rename(&mut s, 0, r"\??\C:\d\dois.txt");
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &r), status::OBJECT_NAME_COLLISION);
        let r = rename(&mut s, 1, r"\??\C:\d\dois.txt");
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &r), 0);
        let r = rename(&mut s, 0, "novo");
        assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &r), 0);
        assert!(s.volume.stat("/d/novo").is_ok() && s.volume.stat("/d/um.txt").is_err());
        let duplicate = [ME, f, ME, AREA, 0, 0, 1];
        assert_eq!(go(&mut p, &mut s, Call::DuplicateObject, &duplicate), 0);
        assert_eq!(go(&mut p, &mut s, Call::Close, &[f]), status::INVALID_HANDLE);
        let copy = val(&mut s, 0);
        assert_eq!(go(&mut p, &mut s, Call::Close, &[copy]), 0);
    }
}
