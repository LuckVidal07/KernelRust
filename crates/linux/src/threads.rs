//! Threads, futex e esperas com prazo.
//!
//! Os futex são sempre privados do processo: a chave é o endereço virtual. As listas de
//! mutex robustos são aceitas e ignoradas, porque nenhuma thread pode ser encerrada
//! sozinha por outra.

use crate::syscall::{Errno, LinuxProcess, NS, Res, clock, read_words, realtime};
use Errno::*;
use abi::{Memory, Outcome, Services, Start, SyscallRegs};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

#[derive(Clone, Copy)]
enum Wait {
    /// Até o instante dado, em `uptime_ns`.
    Sleep(u64),
    Futex(Option<u64>),
}

#[derive(Default)]
struct Thread {
    /// Zerado e acordado quando a thread termina (CLONE_CHILD_CLEARTID).
    clear: u64,
    wait: Option<Wait>,
}

struct Waiter {
    thread: u32,
    addr: u64,
    bits: u32,
}

#[derive(Default)]
pub struct Threads {
    list: BTreeMap<u32, Thread>,
    /// Quem espera em um futex, na ordem de chegada.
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

impl Threads {
    fn of(&mut self, sys: &dyn Services) -> &mut Thread {
        self.list.entry(sys.thread()).or_default()
    }

    pub fn exists(&self, thread: u32, sys: &dyn Services) -> bool {
        thread == sys.thread() || self.list.contains_key(&thread)
    }

    pub fn set_clear(&mut self, addr: u64, sys: &dyn Services) -> Res {
        self.of(sys).clear = addr;
        Ok(sys.thread().into())
    }

    /// Acorda até `count` threads que esperam em `addr` com algum dos `bits`.
    fn wake(&mut self, addr: u64, count: u32, bits: u32, sys: &mut dyn Services) -> u64 {
        let mut woken = 0;
        self.waiters.retain(|w| {
            let hit = woken < u64::from(count) && w.addr == addr && w.bits & bits != 0;
            if hit {
                sys.wake(w.thread);
                woken += 1;
            }
            !hit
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
                self.waiters.push(Waiter { thread: sys.thread(), addr, bits });
                Ok(self.wait(Wait::Futex(until), sys))
            }
            1 => done(self.wake(addr, value, u32::MAX, sys)),
            10 if r.r9 as u32 == 0 => Err(Inval),
            10 => done(self.wake(addr, value, r.r9 as u32, sys)),
            // REQUEUE e CMP_REQUEUE: acorda alguns e passa os demais a outro endereço.
            kind @ (3 | 4) => {
                let (limit, to) = (r.r10 as u32, r.r8);
                if !to.is_multiple_of(4) || value as i32 <= -1 || limit as i32 <= -1 {
                    return Err(Inval);
                }
                if kind == 4 && read_u32(sys.memory(), addr)? != r.r9 as u32 {
                    return Err(Again);
                }
                let woken = self.wake(addr, value, u32::MAX, sys);
                let mut moved = 0;
                for w in self.waiters.iter_mut().filter(|w| w.addr == addr).take(limit as usize) {
                    w.addr = to;
                    moved += 1;
                }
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
        let wait = self.of(sys).wait?;
        let now = sys.uptime_ns();
        let result = match wait {
            Wait::Sleep(until) if now < until => return Some(Outcome::Wait { until: Some(until), input: false }),
            Wait::Sleep(_) => 0,
            // Quem acorda tira da lista.
            Wait::Futex(until) => match self.waiters.iter().position(|w| w.thread == me) {
                None => 0,
                Some(i) if until.is_some_and(|t| now >= t) => {
                    self.waiters.remove(i);
                    -(Timedout as i64) as u64
                }
                Some(_) => return Some(Outcome::Wait { until, input: false }),
            },
        };
        self.of(sys).wait = None;
        Some(Outcome::Return(result))
    }

    /// `clone`, só para criar threads.
    pub fn clone(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const THREAD: u64 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1_0000; // VM FS FILES SIGHAND THREAD
        const SETTLS: u64 = 0x8_0000;
        const PARENT_SETTID: u64 = 0x10_0000;
        const CHILD_CLEARTID: u64 = 0x20_0000;
        const CHILD_SETTID: u64 = 0x100_0000;
        // SYSVSEM e DETACHED não mudam nada aqui.
        const KNOWN: u64 = THREAD | SETTLS | PARENT_SETTID | CHILD_CLEARTID | CHILD_SETTID | 0x4_0000 | 0x40_0000;
        let (flags, stack, parent, child, tls) = (r.rdi, r.rsi, r.rdx, r.r10, r.r8);
        if flags & THREAD != THREAD {
            // Criar processos ainda não existe.
            sys.log_unknown(r.rax);
            return Err(Nosys);
        }
        if flags & !KNOWN != 0 || stack == 0 {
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
        self.list.insert(id, Thread { clear, wait: None });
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
            self.wake(clear, 1, u32::MAX, sys);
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
            _ => return None,
        })
    }
}
