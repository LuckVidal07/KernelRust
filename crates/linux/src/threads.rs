//! Threads, futex e esperas com prazo.
//!
//! A chave de um futex é o endereço virtual, ou o lugar na `Section` se a memória é dividida
//! com outros processos. As listas de mutex robustos são aceitas e ignoradas: nenhuma thread
//! pode ser encerrada sozinha por outra, mas um processo que termina com um mutex dividido
//! preso não o solta.

use crate::signals::Masks;
use crate::syscall::{Errno, LinuxProcess, NS, Res, clock, read_words, realtime};
use Errno::*;
use abi::io::Locked;
use abi::{Life, Memory, Outcome, Services, Start, SyscallRegs};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;

enum Wait {
    /// Até o instante dado, em `uptime_ns`.
    Sleep(u64),
    Futex(Option<u64>),
    /// Até um sinal.
    Pause,
    /// Até o processo criado por `vfork` deixar a memória deste.
    Borrowed(Arc<Life>),
}

#[derive(Default)]
pub struct Thread {
    /// Zerado e acordado quando a thread termina (CLONE_CHILD_CLEARTID).
    pub clear: u64,
    wait: Option<Wait>,
    pub signals: Masks,
    /// Quanto a escrita em andamento já entregou, se ela precisou esperar.
    pub progress: u64,
    /// Prazo da espera em andamento, decidido quando ela começou.
    pub deadline: Option<Option<u64>>,
}

/// Onde está um futex.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Own(u64),
    Shared(u64, u64),
}

impl Place {
    /// `op` é a operação pedida, que pode dizer que só este processo o usa.
    fn new(addr: u64, op: u32, mem: &mut dyn Memory) -> Self {
        const PRIVATE: u32 = 0x80;
        let shared = if op & PRIVATE == 0 { mem.shared(addr) } else { None };
        shared.map_or(Self::Own(addr), |(section, at)| Self::Shared(section, at))
    }
}

struct Waiter {
    thread: u32,
    place: Place,
    bits: u32,
}

/// Quem espera em memória dividida, de todos os processos.
static SHARED: Locked<Vec<Waiter>> = Locked::new(Vec::new());

#[derive(Default)]
pub struct Threads {
    /// Estado da primeira thread, que ainda não tinha número ao ser preparada.
    first: Option<Thread>,
    list: BTreeMap<u32, Thread>,
    /// Quem espera em um futex só deste processo, na ordem de chegada.
    waiters: Vec<Waiter>,
}

fn read_u32(mem: &mut dyn Memory, addr: u64) -> Result<u32, Errno> {
    let mut b = [0; 4];
    mem.read(addr, &mut b)?;
    Ok(u32::from_le_bytes(b))
}

/// Lê um `timespec` válido, em nanossegundos.
fn timespec(mem: &mut dyn Memory, at: u64) -> Res {
    let [secs, nanos] = read_words(mem, at)?;
    if secs > i64::MAX as u64 || nanos >= NS {
        return Err(Inval);
    }
    Ok(secs.saturating_mul(NS).saturating_add(nanos))
}

/// Converte um instante do relógio `now` para `uptime_ns`.
fn absolute(at: u64, now: u64, sys: &dyn Services) -> u64 {
    sys.uptime_ns().saturating_add(at.saturating_sub(now))
}

impl Thread {
    pub fn new(clear: u64, signals: Masks) -> Self {
        Self { clear, signals, ..Self::default() }
    }
}

impl Threads {
    pub fn starting(first: Thread) -> Self {
        Self { first: Some(first), ..Self::default() }
    }
    pub fn of(&mut self, sys: &dyn Services) -> &mut Thread {
        self.at(sys.thread())
    }
    pub fn at(&mut self, thread: u32) -> &mut Thread {
        self.list.entry(thread).or_insert_with(|| self.first.take().unwrap_or_default())
    }
    pub fn each(&self) -> impl Iterator<Item = &Masks> {
        self.list.values().map(|t| &t.signals)
    }

    /// Desiste da espera da thread atual, por causa de um sinal. `false` se ela não pode
    /// ser interrompida.
    pub fn interrupt(&mut self, sys: &dyn Services) -> bool {
        let me = sys.thread();
        if let Some(Wait::Borrowed(_)) = self.of(sys).wait {
            return false;
        }
        self.of(sys).wait = None;
        self.leave(me);
        true
    }

    pub fn pause(&mut self, sys: &mut dyn Services) -> Outcome {
        self.wait(Wait::Pause, sys)
    }
    pub fn borrowed(&mut self, by: Arc<Life>, sys: &mut dyn Services) -> Outcome {
        self.wait(Wait::Borrowed(by), sys)
    }

    pub fn exists(&self, thread: u32, sys: &dyn Services) -> bool {
        thread == sys.thread() || self.list.contains_key(&thread)
    }

    pub fn set_clear(&mut self, addr: u64, sys: &dyn Services) -> Res {
        self.of(sys).clear = addr;
        Ok(sys.thread().into())
    }

    /// Tira uma thread da lista em que ela espera. `false` se não estava em nenhuma.
    fn leave(&mut self, thread: u32) -> bool {
        let remove = |list: &mut Vec<Waiter>| {
            let i = list.iter().position(|w| w.thread == thread);
            i.map(|i| list.remove(i)).is_some()
        };
        remove(&mut self.waiters) || SHARED.with(remove)
    }

    fn waits(&self, thread: u32) -> bool {
        let here = |list: &Vec<Waiter>| list.iter().any(|w| w.thread == thread);
        here(&self.waiters) || SHARED.with(|list| here(list))
    }

    /// O processo terminou: nenhuma thread dele espera mais nada.
    pub fn forget(&mut self) {
        SHARED.with(|list| list.retain(|w| !self.list.contains_key(&w.thread)));
    }

    /// Lista de quem espera em `place`.
    fn queue<R>(&mut self, place: Place, f: impl FnOnce(&mut Vec<Waiter>) -> R) -> R {
        if let Place::Own(_) = place { f(&mut self.waiters) } else { SHARED.with(f) }
    }

    /// Acorda até `count` threads que esperam em `place` com algum dos `bits`.
    fn wake(&mut self, place: Place, count: u32, bits: u32, sys: &mut dyn Services) -> u64 {
        let mut woken = 0;
        self.queue(place, |list| {
            list.retain(|w| {
                let hit = woken < u64::from(count) && w.place == place && w.bits & bits != 0;
                if hit {
                    sys.wake(w.thread);
                    woken += 1;
                }
                !hit
            });
        });
        woken
    }

    pub fn futex(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Result<Outcome, Errno> {
        const REALTIME: u32 = 0x100;
        let (addr, op, value) = (r.rdi, r.rsi as u32, r.rdx as u32);
        if !addr.is_multiple_of(4) {
            return Err(Inval);
        }
        let done = |n: u64| Ok(Outcome::Return(n));
        let place = Place::new(addr, op, sys.memory());
        match op & 0x7f {
            // WAIT e WAIT_BITSET. O prazo do segundo é um instante, não uma duração.
            kind @ (0 | 9) => {
                let bits = if kind == 9 { r.r9 as u32 } else { u32::MAX };
                if bits == 0 {
                    return Err(Inval);
                }
                let until = match r.r10 {
                    0 => None,
                    at => {
                        let t = timespec(sys.memory(), at)?;
                        Some(match (kind, op & REALTIME != 0) {
                            (0, _) => sys.after(t),
                            (_, false) => t,
                            (_, true) => absolute(t, realtime(sys), sys),
                        })
                    }
                };
                if read_u32(sys.memory(), addr)? != value {
                    return Err(Again);
                }
                let me = Waiter { thread: sys.thread(), place, bits };
                self.queue(place, |list| list.push(me));
                Ok(self.wait(Wait::Futex(until), sys))
            }
            1 => done(self.wake(place, value, u32::MAX, sys)),
            10 if r.r9 as u32 == 0 => Err(Inval),
            10 => done(self.wake(place, value, r.r9 as u32, sys)),
            // REQUEUE e CMP_REQUEUE: acorda alguns e passa os demais a outro endereço.
            kind @ (3 | 4) => {
                let (limit, to) = (r.r10 as u32, r.r8);
                if !to.is_multiple_of(4) || value as i32 <= -1 || limit as i32 <= -1 {
                    return Err(Inval);
                }
                if kind == 4 && read_u32(sys.memory(), addr)? != r.r9 as u32 {
                    return Err(Again);
                }
                let woken = self.wake(place, value, u32::MAX, sys);
                let to = Place::new(to, op, sys.memory());
                let mut left = limit;
                let mut chosen = self.queue(place, |list| {
                    let mut chosen = Vec::new();
                    while left > 0
                        && let Some(i) = list.iter().position(|w| w.place == place)
                    {
                        chosen.push(Waiter { place: to, ..list.remove(i) });
                        left -= 1;
                    }
                    chosen
                });
                let moved = chosen.len() as u64;
                self.queue(to, |list| list.append(&mut chosen));
                done(woken + if kind == 4 { moved } else { 0 })
            }
            _ => Err(Nosys),
        }
    }

    /// `nanosleep` e `clock_nanosleep`.
    pub fn sleep(&mut self, id: u64, absolute_time: bool, at: u64, sys: &mut dyn Services) -> Result<Outcome, Errno> {
        let now = clock(id, sys)?;
        let t = timespec(sys.memory(), at)?;
        let until = if absolute_time { absolute(t, now, sys) } else { sys.after(t) };
        Ok(self.wait(Wait::Sleep(until), sys))
    }

    fn wait(&mut self, wait: Wait, sys: &mut dyn Services) -> Outcome {
        self.of(sys).wait = Some(wait);
        self.resume(sys).unwrap_or(Outcome::Return(0))
    }

    /// Reavalia a espera da thread atual. `None` se ela não estava em nenhuma daqui.
    pub fn resume(&mut self, sys: &mut dyn Services) -> Option<Outcome> {
        let me = sys.thread();
        let now = sys.uptime_ns();
        let result = match self.of(sys).wait.as_ref()? {
            Wait::Sleep(until) if now < *until => return Some(Outcome::wait(Some(*until))),
            Wait::Sleep(_) => 0,
            Wait::Pause => return Some(Outcome::wait(None)),
            Wait::Borrowed(life) => {
                if !life.independent.load(Relaxed) {
                    return Some(Outcome::Wait { until: None, input: false, shared: true });
                }
                life.pid.into()
            }
            // Quem acorda tira da lista.
            &Wait::Futex(until) => {
                if !self.waits(me) {
                    0
                } else if until.is_some_and(|t| now >= t) {
                    self.leave(me);
                    -(Timedout as i64) as u64
                } else {
                    return Some(Outcome::wait(until));
                }
            }
        };
        self.of(sys).wait = None;
        Some(Outcome::Return(result))
    }

    /// `clone` para criar uma thread.
    pub fn clone(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const THREAD: u64 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1_0000; // VM FS FILES SIGHAND THREAD
        const SETTLS: u64 = 0x8_0000;
        const PARENT_SETTID: u64 = 0x10_0000;
        const CHILD_CLEARTID: u64 = 0x20_0000;
        const CHILD_SETTID: u64 = 0x100_0000;
        // SYSVSEM e DETACHED não mudam nada aqui.
        const KNOWN: u64 = THREAD | SETTLS | PARENT_SETTID | CHILD_CLEARTID | CHILD_SETTID | 0x4_0000 | 0x40_0000;
        let (flags, stack, parent, child, tls) = (r.rdi, r.rsi, r.rdx, r.r10, r.r8);
        if flags & THREAD != THREAD || flags & !KNOWN != 0 || stack == 0 {
            return Err(Inval);
        }
        for (flag, at) in [(PARENT_SETTID, parent), (CHILD_SETTID, child)] {
            // Confere antes: depois de criada, a thread não pode ser desfeita.
            if flags & flag != 0 {
                read_u32(sys.memory(), at)?;
            }
        }
        let tls = (flags & SETTLS != 0).then_some(tls);
        let id = sys.spawn(Start::Copy { stack, tls }).ok_or(Again)?;
        let clear = if flags & CHILD_CLEARTID != 0 { child } else { 0 };
        // A máscara de sinais é herdada; os pendentes e a pilha alternativa, não.
        let signals = Masks::blocking(self.of(sys).signals.blocked);
        self.list.insert(id, Thread::new(clear, signals));
        for (flag, at) in [(PARENT_SETTID, parent), (CHILD_SETTID, child)] {
            if flags & flag != 0 {
                let _ = sys.memory().write(at, &id.to_le_bytes());
            }
        }
        Ok(id.into())
    }

    /// A thread atual terminou: avisa quem a espera (`pthread_join`).
    pub fn exit(&mut self, sys: &mut dyn Services) {
        let clear = self.list.remove(&sys.thread()).map_or(0, |t| t.clear);
        if clear != 0 && sys.memory().write(clear, &[0; 4]).is_ok() {
            let place = Place::new(clear, 0, sys.memory());
            self.wake(place, 1, u32::MAX, sys);
        }
    }
}

impl LinuxProcess {
    /// Chamadas que podem suspender a thread.
    pub fn waiting_call(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Option<Result<Outcome, Errno>> {
        Some(match r.rax {
            35 => self.threads.sleep(1, false, r.rdi, sys),
            230 => self.threads.sleep(r.rdi, r.rsi & 1 != 0, r.rdx, sys),
            202 => self.threads.futex(r, sys),
            34 => self.suspend(None, sys),
            130 => self.suspend(Some(r.rdi), sys),
            56..=58 => self.clone(r, sys),
            _ => return None,
        })
    }
}
