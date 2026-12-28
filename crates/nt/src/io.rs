//! Leitura e escrita, inclusive as que continuam depois de a chamada voltar.
//!
//! Uma operação em andamento é tentada de novo a cada vez que o kernel entra no processo;
//! enquanto houver alguma, quem espera também acorda quando um cano muda.

use crate::files::{position, status_of};
use crate::sockets::Job;
use crate::syscall::{Args, NtProcess, Res, code};
use crate::threads::{Apc, deadline};
use crate::world::{Object, Packet};
use abi::io::{CAPACITY, Kind, Open, Peek, close};
use abi::{Outcome, Services};
use alloc::sync::Arc;
use alloc::vec::Vec;
use ntabi::status;

pub const FILE_CHUNK: usize = 64 * 1024;
const CHUNK: usize = 1024;
/// Operações em andamento, por processo.
const MAX_PENDING: usize = 1024;

#[derive(Clone)]
pub enum Action {
    Read,
    Write,
    /// `ConnectNamedPipe`.
    Listen,
    Network(Arc<Job>),
}

/// Quem deve saber do fim de uma operação.
#[derive(Clone, Copy)]
struct Notice {
    event: Option<u32>,
    routine: u64,
    context: u64,
    block: u64,
}

pub struct Operation {
    pub thread: u32,
    pub open: Arc<Open>,
    action: Action,
    addr: u64,
    len: u32,
    done: u32,
    notice: Notice,
    until: Option<u64>,
}

impl Operation {
    pub fn has_port(&self) -> bool {
        self.open.at.with(|p| p.port.is_some())
    }
}

/// O que uma thread já fez de uma chamada que ainda não terminou.
#[derive(Default)]
pub struct Try {
    pub done: u32,
    /// Prazo, fixado na primeira tentativa.
    pub until: Option<Option<u64>>,
}

pub enum Step {
    /// NTSTATUS e bytes.
    Done(u32, u32),
    Blocked,
}

impl NtProcess {
    /// Quem avisar, conforme os argumentos comuns a leitura, escrita e controle: evento,
    /// rotina e contexto em RDX, R8 e R9, e o bloco no primeiro da pilha.
    fn notice(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Notice, u32> {
        let event = if a.0.rdx == 0 { None } else { Some(self.object(a.0.rdx, sys)?) };
        if let Some(id) = event {
            self.world.with(|w| match w.get(id)? {
                Object::Event { set, .. } => {
                    *set = false;
                    Ok(())
                }
                _ => Err(status::OBJECT_TYPE_MISMATCH),
            })?;
        }
        Ok(Notice { event, routine: a.0.r8, context: a.0.r9, block: a.stack(0, sys)? })
    }

    /// Anuncia o fim de uma operação.
    fn complete(
        &mut self,
        open: &Open,
        thread: u32,
        n: Notice,
        now: bool,
        (s, done): (u32, u32),
        sys: &mut dyn Services,
    ) -> Res {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&s.to_le_bytes());
        b[8..12].copy_from_slice(&done.to_le_bytes());
        let written = sys.memory().write(n.block, &b).map_err(code);
        let port = open.at.with(|p| p.port.filter(|_| !(now && p.quiet)));
        self.world.with(|w| {
            if let Some(id) = n.event
                && let Ok(Object::Event { set, .. }) = w.get(id)
            {
                *set = true;
                w.deliver(sys);
            }
            if let Some((port, key)) = port
                && n.context != 0
                && n.routine == 0
            {
                let packet: Packet = [key, n.context, s.into(), done.into()];
                let _ = w.post(port, packet, sys);
            }
        });
        if n.routine != 0 {
            self.interrupt(thread, Apc { routine: n.routine, context: n.context, block: n.block }, sys)?;
        }
        written
    }

    /// Tenta as operações em andamento.
    pub fn pump(&mut self, sys: &mut dyn Services) {
        if !self.watched.is_empty() {
            self.look(sys);
        }
        let mut i = 0;
        while i < self.pending.len() {
            let o = &mut self.pending[i];
            let (open, action, addr, len, mut done) = (o.open.clone(), o.action.clone(), o.addr, o.len, o.done);
            let late = o.until.is_some_and(|t| sys.uptime_ns() >= t);
            let step = match (self.step(&open, &action, addr, len, &mut done, sys), &action) {
                (Step::Blocked, Action::Network(job)) if late => {
                    let (s, n) = self.late(job, sys);
                    Step::Done(s, n)
                }
                (step, _) => step,
            };
            match step {
                Step::Blocked => {
                    self.pending[i].done = done;
                    i += 1;
                }
                Step::Done(s, n) => {
                    let o = self.pending.remove(i);
                    // Se o programa desfez o bloco, não há a quem avisar.
                    let _ = self.complete(&open, o.thread, o.notice, false, (s, n), sys);
                    close(o.open, sys);
                }
            }
            close(open, sys);
        }
    }

    /// Desiste das operações escolhidas. Devolve quantas eram.
    pub fn cancel(&mut self, chosen: impl Fn(&Operation) -> bool, sys: &mut dyn Services) -> usize {
        let (gone, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut self.pending).into_iter().partition(chosen);
        self.pending = rest;
        let count = gone.len();
        for o in gone {
            let _ = self.complete(&o.open, o.thread, o.notice, false, (status::CANCELLED, o.done), sys);
            close(o.open, sys);
        }
        count
    }

    /// `CancelIoEx(handle, bloco)`; com o terceiro argumento, só as desta thread.
    pub fn cancel_io(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let open = self.file(a.0.r10)?;
        let (block, me, own) = (a.0.rdx, sys.thread(), a.0.r8 != 0);
        let chosen = |o: &Operation| {
            Arc::ptr_eq(&o.open, &open) && (block == 0 || o.notice.block == block) && (!own || o.thread == me)
        };
        match self.cancel(chosen, sys) {
            0 if !own => Err(status::OBJECT_NAME_NOT_FOUND),
            _ => Ok(()),
        }
    }

    /// Algo de fora pode terminar uma operação deste processo?
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.watched.is_empty()
    }

    /// Prazo mais próximo das operações em andamento.
    pub fn soonest(&self) -> Option<u64> {
        self.pending.iter().filter_map(|o| o.until).min()
    }

    /// Há operações em andamento neste handle?
    pub fn moving(&self, h: u64) -> bool {
        self.file(h).is_ok_and(|f| self.pending.iter().any(|o| Arc::ptr_eq(&o.open, &f)))
    }

    /// Espera o fim da operação de um bloco, ou de todas de um handle.
    pub fn until_done(
        &mut self,
        block: Option<u64>,
        time: u64,
        h: u64,
        sys: &mut dyn Services,
    ) -> Result<Outcome, u32> {
        let busy = match block {
            Some(b) => self.pending.iter().any(|o| o.notice.block == b),
            None => self.moving(h),
        };
        let until = self.until(time, sys)?;
        if busy && until.is_none_or(|t| sys.uptime_ns() < t) {
            let until = [until, self.soonest()].into_iter().flatten().min();
            return Ok(Outcome::Wait { until, input: false, shared: true });
        }
        self.tries.remove(&sys.thread());
        Ok(Outcome::Return(if busy { status::TIMEOUT } else { status::SUCCESS }.into()))
    }

    /// Prazo desta chamada, que não recomeça a cada tentativa.
    pub fn until(&mut self, time: u64, sys: &mut dyn Services) -> Result<Option<u64>, u32> {
        let me = sys.thread();
        if let Some(until) = self.tries.get(&me).and_then(|t| t.until) {
            return Ok(until);
        }
        let until = deadline(time, sys)?;
        self.tries.entry(me).or_default().until = Some(until);
        Ok(until)
    }

    /// Começa, ou tenta de novo, uma operação em um arquivo sem posição própria.
    pub fn operate(
        &mut self,
        open: &Arc<Open>,
        action: Action,
        (addr, len): (u64, u32),
        a: &Args,
        sys: &mut dyn Services,
    ) -> Result<Outcome, u32> {
        let me = sys.thread();
        let mut done = self.tries.get(&me).map_or(0, |t| t.done);
        let notice = self.notice(a, sys)?;
        let later = match &action {
            Action::Network(job) => job.later(),
            _ => open.at.with(|p| p.overlapped),
        };
        let step = self.step(open, &action, addr, len, &mut done, sys);
        let mut until = None;
        if let (Step::Blocked, Action::Network(job)) = (&step, &action) {
            until = self.limit(open, job, a, sys)?;
            if until.is_some_and(|t| sys.uptime_ns() >= t) {
                self.tries.remove(&me);
                let (s, n) = self.late(job, sys);
                self.complete(open, me, notice, true, (s, n), sys)?;
                return Ok(Outcome::Return(s.into()));
            }
        }
        match step {
            // Erros na hora não passam pelo bloco nem pela porta.
            Step::Done(s, n) => {
                self.tries.remove(&me);
                if s >> 30 != 3 {
                    self.complete(open, me, notice, true, (s, n), sys)?;
                }
                Ok(Outcome::Return(s.into()))
            }
            Step::Blocked if later => {
                if self.pending.len() >= MAX_PENDING {
                    return Err(status::NO_MEMORY);
                }
                let b: [u8; 16] = core::array::from_fn(|i| status::PENDING.to_le_bytes().get(i).copied().unwrap_or(0));
                sys.memory().write(notice.block, &b).map_err(code)?;
                self.pending.push(Operation { thread: me, open: open.clone(), action, addr, len, done, notice, until });
                Ok(Outcome::Return(status::PENDING.into()))
            }
            Step::Blocked => {
                self.tries.entry(me).or_default().done = done;
                Ok(Outcome::Wait { until, input: open.is_console(), shared: !open.is_console() })
            }
        }
    }

    fn step(
        &mut self,
        open: &Arc<Open>,
        action: &Action,
        addr: u64,
        len: u32,
        done: &mut u32,
        sys: &mut dyn Services,
    ) -> Step {
        let result = match action {
            Action::Read if open.is_console() => self.read_console(addr, len, sys),
            Action::Read => self.read_pipe(open, addr, len, done, sys),
            Action::Write => self.write_pipe(open, addr, len, done, sys),
            Action::Network(job) => return self.step_network(open, job, done, sys),
            Action::Listen => return self.connected(open).map_or(Step::Blocked, |s| Step::Done(s, 0)),
        };
        match result {
            Ok(Some((s, n))) => Step::Done(s, n),
            Ok(None) => Step::Blocked,
            Err(e) => Step::Done(e, 0),
        }
    }

    fn read_pipe(
        &mut self,
        open: &Arc<Open>,
        addr: u64,
        len: u32,
        done: &mut u32,
        sys: &mut dyn Services,
    ) -> Result<Option<(u32, u32)>, u32> {
        let (messages, nonblocking) = open.at.with(|p| (p.messages, p.nonblocking));
        let Some(input) = open.ends().and_then(|e| e.input) else { return Err(self.unconnected(open)) };
        loop {
            // Entre olhar e retirar, ninguém mais pode ler do cano.
            let at = addr.wrapping_add((*done).into());
            sys.memory().prepare(at, u64::from(len - *done).min(CAPACITY as u64));
            let mut buf = alloc::vec![0; ((len - *done) as usize).min(input.available().0)];
            match input.peek(&mut buf) {
                Peek::Data { len: n, more } => {
                    sys.memory().write(at, &buf[..n]).map_err(code)?;
                    input.consume(n).into_iter().for_each(|f| close(f, sys));
                    sys.notify();
                    *done += n as u32;
                    if !messages || !more {
                        return Ok(Some((status::SUCCESS, *done)));
                    }
                    if *done == len {
                        return Ok(Some((status::BUFFER_OVERFLOW, *done)));
                    }
                }
                Peek::Empty if nonblocking => return Err(status::PIPE_EMPTY),
                Peek::Empty => return Ok(None),
                Peek::Closed if *done > 0 => return Ok(Some((status::SUCCESS, *done))),
                Peek::Closed => return Err(status::PIPE_BROKEN),
            }
        }
    }

    fn write_pipe(
        &mut self,
        open: &Arc<Open>,
        addr: u64,
        len: u32,
        done: &mut u32,
        sys: &mut dyn Services,
    ) -> Result<Option<(u32, u32)>, u32> {
        let nonblocking = open.at.with(|p| p.nonblocking);
        let Some(output) = open.ends().and_then(|e| e.output) else { return Err(self.unconnected(open)) };
        loop {
            let at = addr.wrapping_add((*done).into());
            sys.memory().prepare(at, u64::from(len - *done).min(CAPACITY as u64));
            if !output.has_reader() {
                return Err(status::PIPE_CLOSING);
            }
            let (left, room) = ((len - *done) as usize, output.room());
            if room == 0 && left > 0 || output.is_crowded() {
                return Ok(nonblocking.then_some((status::SUCCESS, *done)));
            }
            let mut part = alloc::vec![0; left.min(room)];
            sys.memory().read(at, &mut part).map_err(code)?;
            output.write(&part, *done == 0, part.len() == left);
            sys.notify();
            *done += part.len() as u32;
            if *done == len {
                return Ok(Some((status::SUCCESS, len)));
            }
        }
    }

    /// Lê do console trocando o fim de linha por `\r\n`, como no Windows.
    fn read_console(&mut self, addr: u64, len: u32, sys: &mut dyn Services) -> Result<Option<(u32, u32)>, u32> {
        let mut buf = [0; CHUNK];
        let buf = &mut buf[..(len as usize).min(CHUNK)];
        let n = if buf.is_empty() {
            0
        } else if core::mem::take(&mut self.pending_lf) {
            buf[0] = b'\n';
            1
        } else {
            let room = (buf.len() - 1).max(1);
            let Some(mut n) = sys.console_read(&mut buf[..room]) else { return Ok(None) };
            if n > 0 && buf[n - 1] == b'\n' {
                buf[n - 1] = b'\r';
                if n < buf.len() {
                    buf[n] = b'\n';
                    n += 1;
                } else {
                    self.pending_lf = true;
                }
            }
            n
        };
        sys.memory().write(addr, &buf[..n]).map_err(code)?;
        Ok(Some((status::SUCCESS, n as u32)))
    }

    pub fn write(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (addr, len) = (a.stack(1, sys)?, a.stack(2, sys)? as u32);
        let open = self.file(a.0.r10)?;
        if !open.write || matches!(open.kind, Kind::Directory(_)) {
            return Err(status::ACCESS_DENIED);
        }
        match open.kind {
            Kind::Pipe(_) | Kind::Local(_) => return self.operate(&open, Action::Write, (addr, len), a, sys),
            Kind::Socket(_) => {
                let job = Job::transfer(addr, len, true, open.at.with(|p| p.overlapped));
                return self.operate(&open, Action::Network(Arc::new(job)), (0, 0), a, sys);
            }
            Kind::File(id) => {
                let wanted = position(a, sys)?;
                // Sem WRITE, só APPEND: tudo vai para o fim. -1 pede o mesmo.
                let (append, offset) = open.at.with(|p| (p.append, p.offset));
                let mut at = match wanted {
                    Some(p @ 0..) if !append => p as u64,
                    None if !append => offset,
                    _ => sys.files().info(id).map_err(status_of)?.size,
                };
                each(addr, len, FILE_CHUNK, sys, |part, sys| {
                    sys.files().write_at(id, at, part).map_err(status_of)?;
                    at += part.len() as u64;
                    Ok(())
                })?;
                open.at.with(|p| p.offset = at);
            }
            Kind::Console => each(addr, len, CHUNK, sys, |part, sys| {
                sys.console_write(part);
                Ok(())
            })?,
            Kind::Memory(_) => return Err(status::NOT_SUPPORTED), // só de programas Linux
            _ => {}
        }
        self.immediate(&open, len, a, sys)
    }

    /// Fim de uma operação que nunca espera.
    fn immediate(&mut self, open: &Open, done: u32, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let notice = self.notice(a, sys)?;
        self.complete(open, sys.thread(), notice, true, (status::SUCCESS, done), sys)?;
        Ok(Outcome::Return(status::SUCCESS.into()))
    }

    pub fn read(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (addr, len) = (a.stack(1, sys)?, a.stack(2, sys)? as u32);
        let open = self.file(a.0.r10)?;
        if let Kind::Directory(_) = open.kind {
            return Err(status::INVALID_DEVICE_REQUEST);
        }
        if !open.read {
            return Err(status::ACCESS_DENIED);
        }
        let id = match open.kind {
            Kind::Pipe(_) | Kind::Local(_) | Kind::Console => {
                return self.operate(&open, Action::Read, (addr, len), a, sys);
            }
            Kind::Socket(_) => {
                let job = Job::transfer(addr, len, false, open.at.with(|p| p.overlapped));
                return self.operate(&open, Action::Network(Arc::new(job)), (0, 0), a, sys);
            }
            Kind::File(id) => id,
            _ => return Err(status::END_OF_FILE),
        };
        let start = match position(a, sys)? {
            None => open.at.with(|p| p.offset),
            Some(p @ 0..) => p as u64,
            Some(_) => return Err(status::INVALID_PARAMETER),
        };
        let len = len as usize;
        let mut buf = alloc::vec![0; len.min(FILE_CHUNK)];
        let mut done = 0;
        while done < len {
            let want = (len - done).min(FILE_CHUNK);
            let n = sys.files().read_at(id, start + done as u64, &mut buf[..want]).map_err(status_of)?;
            sys.memory().write(addr.wrapping_add(done as u64), &buf[..n]).map_err(code)?;
            done += n;
            if n < want {
                break;
            }
        }
        open.at.with(|p| p.offset = start + done as u64);
        if done == 0 && len > 0 {
            return Err(status::END_OF_FILE);
        }
        self.immediate(&open, done as u32, a, sys)
    }

    // ---- portas de conclusão ----

    pub fn post(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let packet = [a.0.rdx, a.0.r8, a.0.r9, a.stack(0, sys)?];
        self.world.with(|w| w.post(id, packet, sys))
    }

    /// `NtRemoveIoCompletionEx(porta, avisos, capacidade, quantos, prazo, alertável)`.
    pub fn remove(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (out, cap, count) = (a.0.rdx, a.0.r8 as u32 as usize, a.0.r9);
        let (time, alertable) = (a.stack(0, sys)?, a.stack(1, sys)? as u8 != 0);
        if cap == 0 {
            return Err(status::INVALID_PARAMETER);
        }
        let id = self.object(a.0.r10, sys)?;
        // Confere antes: um aviso retirado não pode ser devolvido.
        sys.memory().write(count, &[0; 4]).map_err(code)?;
        let until = self.until(time, sys)?;
        let taken: Vec<Packet> = self.world.with(|w| match w.get(id)? {
            Object::Port(q) => Ok(q.drain(..q.len().min(cap)).collect()),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })?;
        let me = sys.thread();
        let interrupted = alertable && self.apcs.get(&me).is_some_and(|q| !q.is_empty());
        if taken.is_empty() && !interrupted && until.is_none_or(|t| sys.uptime_ns() < t) {
            let until = [until, self.soonest()].into_iter().flatten().min();
            return Ok(Outcome::Wait { until, input: false, shared: true });
        }
        self.tries.remove(&me);
        if taken.is_empty() {
            return Ok(Outcome::Return(if interrupted { status::USER_APC } else { status::TIMEOUT }.into()));
        }
        let bytes: Vec<u8> = taken.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        sys.memory().write(out, &bytes).map_err(code)?;
        sys.memory().write(count, &(taken.len() as u32).to_le_bytes()).map_err(code)?;
        Ok(Outcome::Return(status::SUCCESS.into()))
    }
}

/// Entrega a `f` a área do programa, em pedaços.
fn each(
    addr: u64,
    len: u32,
    chunk: usize,
    sys: &mut dyn Services,
    mut f: impl FnMut(&[u8], &mut dyn Services) -> Res,
) -> Res {
    let len = len as usize;
    let mut buf = alloc::vec![0; len.min(chunk)];
    let mut done = 0;
    while done < len {
        let part = &mut buf[..(len - done).min(chunk)];
        sys.memory().read(addr.wrapping_add(done as u64), part).map_err(code)?;
        f(part, sys)?;
        done += part.len();
    }
    Ok(())
}
