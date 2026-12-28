//! Threads, objetos de sincronização e esperas.

use crate::handles::Item;
use crate::syscall::{Args, NtProcess, Res, code, read_u64, system_time};
use crate::world::{ALWAYS, EVENTS, KEYBOARD, Object, Wait, Waiter};
use abi::{Memory, Outcome, Prot, Services, Start};
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::{PAGE, align_up};
use ntabi::{CURRENT_PROCESS, CURRENT_THREAD, STILL_ACTIVE, status, teb};

const MAX_WAIT: usize = 64;
const MIN_STACK: u64 = 64 * 1024;
const MAX_STACK: u64 = 64 * 1024 * 1024;
/// Rotinas assíncronas à espera, por thread.
const MAX_APCS: usize = 4096;

/// Rotina a executar em uma thread que aceite ser interrompida.
#[derive(Clone, Copy)]
pub struct Apc {
    pub routine: u64,
    pub context: u64,
    /// IO_STATUS_BLOCK, se é o fim de uma operação de arquivo.
    pub block: u64,
}

pub fn stack_size(wanted: u64) -> u64 {
    align_up(wanted.clamp(MIN_STACK, MAX_STACK), PAGE)
}

/// Cria a pilha e o TEB de uma thread. Devolve a pilha (início e tamanho) e o TEB.
pub fn create_teb(mem: &mut dyn Memory, stack: u64, peb: u64) -> Result<((u64, u64), u64), abi::MemError> {
    let size = stack_size(stack);
    let base = mem.map_anywhere(size, Prot::RW)?;
    let at = mem.map_anywhere(teb::SIZE as u64, Prot::RW).inspect_err(|_| {
        let _ = mem.unmap(base, size);
    })?;
    for (offset, v) in
        [(teb::STACK_BASE, base + size), (teb::STACK_LIMIT, base), (teb::SELF, at), (teb::PEB, peb), (teb::SEED, 1)]
    {
        mem.write(at + offset as u64, &v.to_le_bytes())?;
    }
    Ok(((base, size), at))
}

/// Prazo no formato do Windows: ponteiro nulo é "sem prazo", negativo é duração e
/// positivo é um instante, em unidades de 100 ns.
pub fn deadline(at: u64, sys: &mut dyn Services) -> Result<Option<u64>, u32> {
    if at == 0 {
        return Ok(None);
    }
    Ok(match read_u64(sys.memory(), at)? as i64 {
        i64::MIN => None,
        t if t < 0 => Some(sys.after(t.unsigned_abs().saturating_mul(100))),
        t => Some(sys.uptime_ns().saturating_add((t as u64).saturating_sub(system_time(sys)).saturating_mul(100))),
    })
}

/// Há algo no teclado do console e na fila de eventos, para quem espera por eles?
fn given(ids: &[u32], sys: &mut dyn Services) -> (bool, bool) {
    (ids.contains(&KEYBOARD) && sys.console_ready(), ids.contains(&EVENTS) && sys.windows().pending())
}

/// Um bit para cada núcleo do processador.
fn all_cores(sys: &dyn Services) -> u64 {
    u64::MAX >> (64 - sys.cores().clamp(1, 64))
}

impl NtProcess {
    /// Guarda um objeto novo e entrega o handle em `out`. Se já houver um com o nome pedido
    /// em `attributes`, entrega o existente e avisa pelo código.
    pub fn publish(&mut self, out: u64, attributes: u64, object: Object, sys: &mut dyn Services) -> Res {
        sys.memory().write(out, &[0; 8]).map_err(code)?;
        self.table.with(|t| t.room())?;
        let (name, inherit) = self.object_name(attributes, sys)?;
        let (id, existed) = self.world.with(|w| match name.as_deref().and_then(|n| w.named(n)) {
            Some((_, kind)) if kind != object.kind() => Err(status::OBJECT_TYPE_MISMATCH),
            Some((id, _)) => Ok((id, true)),
            None => Ok((w.add(object, name), false)),
        })?;
        let h = self.give(id, inherit);
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)?;
        if existed { Err(status::OBJECT_NAME_EXISTS) } else { Ok(()) }
    }

    /// Handle novo para um objeto.
    pub fn give(&mut self, id: u32, inherit: bool) -> u64 {
        self.world.with(|w| w.opened(id));
        self.table.with(|t| t.insert(Item::Object(id), inherit))
    }

    /// `OpenEvent` e semelhantes: (saída, atributos, tipo).
    pub fn open_named(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        self.table.with(|t| t.room())?;
        let (name, inherit) = self.object_name(a.0.rdx, sys)?;
        let name = name.ok_or(status::OBJECT_NAME_INVALID)?;
        let id = match self.world.with(|w| w.named(&name)) {
            None => return Err(status::OBJECT_NAME_NOT_FOUND),
            Some((_, kind)) if kind != Some(a.0.r8 as u32) => return Err(status::OBJECT_TYPE_MISMATCH),
            Some((id, _)) => id,
        };
        let h = self.give(id, inherit);
        sys.memory().write(a.0.r10, &h.to_le_bytes()).map_err(code)
    }

    /// Objeto de um handle, aceitando os pseudo-handles.
    pub fn object(&self, h: u64, sys: &dyn Services) -> Result<u32, u32> {
        match h {
            CURRENT_THREAD => self.world.with(|w| w.thread(sys.thread())).ok_or(status::INVALID_HANDLE),
            CURRENT_PROCESS => Ok(self.world.with(|w| w.process(&sys.life()))),
            _ => self.table.with(|t| match t.get(h)?.item {
                Item::Object(id) => Ok(id),
                Item::File(_) => Err(status::OBJECT_TYPE_MISMATCH),
            }),
        }
    }

    fn write_u32(at: u64, v: u32, sys: &mut dyn Services) -> Res {
        if at != 0 { sys.memory().write(at, &v.to_le_bytes()).map_err(code) } else { Ok(()) }
    }

    pub fn create_event(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        // Tipo 0 = NotificationEvent, que continua sinalizado até ser desfeito.
        let (kind, set) = (a.0.r9 as u32, a.stack(0, sys)? as u8 != 0);
        if kind > 1 {
            return Err(status::INVALID_PARAMETER);
        }
        self.publish(a.0.r10, a.0.r8, Object::Event { manual: kind == 0, set }, sys)
    }

    /// (saída, tipo, atributos), com os tipos de `create_event`.
    pub fn create_timer(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let timer = Object::Timer { manual: a.0.rdx as u32 == 0, set: false, due: None, period: 0 };
        self.publish(a.0.r10, a.0.r8, timer, sys)
    }

    /// (relógio, hora, repetição em ms, estado anterior). Sem hora, desliga.
    pub fn set_timer(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let at = if a.0.rdx == 0 { None } else { Some(deadline(a.0.rdx, sys)?.unwrap_or(u64::MAX)) };
        let old = self.world.with(|w| {
            let Object::Timer { set, due, period, .. } = w.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
            let old = *set;
            if at.is_some() {
                *set = false;
            }
            (*due, *period) = (at, u64::from(a.0.r8 as u32) * 1_000_000);
            // Quem já espera precisa saber da nova hora.
            let waits = |w: &&Waiter| matches!(&w.wait, Wait::Objects { ids, .. } if ids.contains(&id));
            w.waiters.iter().filter(waits).for_each(|w| sys.wake(w.thread));
            Ok(old)
        })?;
        Self::write_u32(a.0.r9, old.into(), sys)
    }

    pub fn change_event(&mut self, a: &Args, value: bool, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let old = self.world.with(|w| {
            let Object::Event { set, .. } = w.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
            let old = core::mem::replace(set, value);
            w.deliver(sys);
            Ok(old)
        })?;
        Self::write_u32(a.0.rdx, old.into(), sys)
    }

    pub fn create_mutex(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let owned = a.0.r9 as u8 != 0;
        let owner = if owned { sys.thread() } else { 0 };
        self.publish(a.0.r10, a.0.r8, Object::Mutex { owner, count: owned.into(), abandoned: false }, sys)
    }

    pub fn release_mutex(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let old = self.world.with(|w| {
            let Object::Mutex { owner, count, .. } = w.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
            if *owner != sys.thread() {
                return Err(status::MUTANT_NOT_OWNED);
            }
            let old = *count;
            *count -= 1;
            if *count == 0 {
                *owner = 0;
                w.deliver(sys);
            }
            Ok(old)
        })?;
        Self::write_u32(a.0.rdx, old, sys)
    }

    pub fn create_semaphore(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (count, max) = (a.0.r9 as u32, a.stack(0, sys)? as u32);
        if max == 0 || max > i32::MAX as u32 || count > max {
            return Err(status::INVALID_PARAMETER);
        }
        self.publish(a.0.r10, a.0.r8, Object::Semaphore { count, max }, sys)
    }

    pub fn release_semaphore(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let n = a.0.rdx as u32;
        let old = self.world.with(|w| {
            let Object::Semaphore { count, max } = w.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
            if n == 0 || n > *max - *count {
                return Err(status::SEMAPHORE_LIMIT_EXCEEDED);
            }
            let old = *count;
            *count += n;
            w.deliver(sys);
            Ok(old)
        })?;
        Self::write_u32(a.0.r8, old, sys)
    }

    // ---- esperas ----

    pub fn block(&mut self, wait: Wait, until: Option<u64>, alertable: bool, sys: &mut dyn Services) -> Outcome {
        let w = Waiter { thread: sys.thread(), wait, until, alertable, result: None };
        self.world.with(|s| s.waiters.push(w));
        self.waiting(sys).unwrap_or(Outcome::Return(0))
    }

    /// Reavalia a espera da thread atual. `None` se ela não estava em nenhuma daqui.
    pub fn waiting(&mut self, sys: &mut dyn Services) -> Option<Outcome> {
        let me = sys.thread();
        let interrupted = self.apcs.get(&me).is_some_and(|q| !q.is_empty());
        let keyboard = |w: &Waiter| matches!(&w.wait, Wait::Objects { ids, .. } if ids.contains(&KEYBOARD));
        let (now, moving) = (sys.uptime_ns(), self.busy());
        let soon = self.soonest();
        self.world.with(|s| {
            let i = s.waiters.iter().position(|w| w.thread == me)?;
            let (input, mut outside, mut due) = (keyboard(&s.waiters[i]), false, None);
            if s.waiters[i].result.is_none()
                && let Wait::Objects { ids, all } = &mut s.waiters[i].wait
            {
                // Um processo que terminou, um relógio ou o teclado não entregam nada a quem
                // espera.
                let (ids, all) = (core::mem::take(ids), *all);
                outside = s.outside(&ids);
                due = s.tick(&ids, now);
                s.waiters[i].result = s.satisfy(me, &ids, all, given(&ids, sys));
                s.waiters[i].wait = Wait::Objects { ids, all };
            }
            let w = &s.waiters[i];
            let expired = w.until.is_some_and(|t| now >= t);
            let result = match (w.result, &w.wait) {
                (Some(r), _) => r,
                _ if w.alertable && interrupted => status::USER_APC,
                (None, Wait::Delay) if expired => status::SUCCESS,
                (None, _) if expired => status::TIMEOUT,
                // Uma operação deste processo que termine pode ser o que se espera.
                _ => {
                    let until = [w.until, due, soon].into_iter().flatten().min();
                    return Some(Outcome::Wait { until, input, shared: outside || moving });
                }
            };
            if let Wait::Objects { ids, .. } = s.waiters.remove(i).wait {
                ids.into_iter().for_each(|id| s.collect(id, sys));
            }
            Some(Outcome::Return(result.into()))
        })
    }

    fn wait(
        &mut self,
        ids: Vec<u32>,
        all: bool,
        until: Option<u64>,
        alertable: bool,
        sys: &mut dyn Services,
    ) -> Result<Outcome, u32> {
        let given = given(&ids, sys);
        let ready = self.world.with(|w| {
            w.tick(&ids, sys.uptime_ns());
            w.satisfy(sys.thread(), &ids, all, given)
        });
        if let Some(r) = ready {
            return Ok(Outcome::Return(r.into()));
        }
        Ok(self.block(Wait::Objects { ids, all }, until, alertable, sys))
    }

    /// O que esperar por um handle qualquer. Um arquivo está pronto, a não ser que tenha uma
    /// operação em andamento; o console, quando há uma linha.
    fn awaited(&self, h: u64, sys: &dyn Services) -> Result<u32, u32> {
        if h == ntabi::window::EVENTS {
            return Ok(EVENTS);
        }
        let file = self.table.with(|t| match t.get(h).map(|s| &s.item) {
            Ok(Item::File(o)) => Some(o.is_console() && o.read),
            _ => None,
        });
        match file {
            Some(true) => Ok(KEYBOARD),
            Some(false) => Ok(ALWAYS),
            None => self.object(h, sys),
        }
    }

    /// `NtWaitForSingleObject(handle, alertável, prazo)`.
    pub fn wait_one(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let id = self.awaited(a.0.r10, sys)?;
        if id == ALWAYS && self.moving(a.0.r10) {
            if a.0.rdx as u8 != 0 && self.apcs.get(&sys.thread()).is_some_and(|q| !q.is_empty()) {
                self.tries.remove(&sys.thread());
                return Ok(Outcome::Return(status::USER_APC.into()));
            }
            return self.until_done(None, a.0.r8, a.0.r10, sys);
        }
        let until = deadline(a.0.r8, sys)?;
        self.wait(alloc::vec![id], true, until, a.0.rdx as u8 != 0, sys)
    }

    /// `NtWaitForMultipleObjects(quantos, handles, tipo, alertável, prazo)`. Tipo 0 = todos.
    pub fn wait_many(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (n, all) = (a.0.r10 as u32 as usize, a.0.r8 as u32 == 0);
        if n == 0 || n > MAX_WAIT {
            return Err(status::INVALID_PARAMETER);
        }
        let mut ids = Vec::with_capacity(n);
        for i in 0..n as u64 {
            let h = read_u64(sys.memory(), a.0.rdx.wrapping_add(i * 8))?;
            ids.push(self.awaited(h, sys)?);
        }
        if all && (1..n).any(|i| ids[i] != ALWAYS && ids[..i].contains(&ids[i])) {
            return Err(status::INVALID_PARAMETER); // o mesmo objeto duas vezes
        }
        let until = a.stack(0, sys)?;
        let until = deadline(until, sys)?;
        self.wait(ids, all, until, a.0.r9 as u8 != 0, sys)
    }

    pub fn delay(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        if a.0.rdx == 0 {
            return Err(status::ACCESS_VIOLATION);
        }
        let until = deadline(a.0.rdx, sys)?;
        Ok(self.block(Wait::Delay, until, a.0.r10 as u8 != 0, sys))
    }

    /// Espera enquanto os `tamanho` bytes em um endereço forem iguais aos esperados.
    pub fn wait_address(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let size = a.0.r8 as usize;
        if !matches!(size, 1 | 2 | 4 | 8) || !a.0.r10.is_multiple_of(size as u64) {
            return Err(status::INVALID_PARAMETER);
        }
        let until = deadline(a.0.r9, sys)?;
        let (mut now, mut expected) = ([0; 8], [0; 8]);
        sys.memory().read(a.0.r10, &mut now[..size]).map_err(code)?;
        sys.memory().read(a.0.rdx, &mut expected[..size]).map_err(code)?;
        if now != expected {
            return Ok(Outcome::Return(0));
        }
        Ok(self.block(Wait::Address(sys.pid(), a.0.r10), until, false, sys))
    }

    pub fn wake_address(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let limit = if a.0.rdx as u32 == 0 { 1 } else { usize::MAX };
        let place = (sys.pid(), a.0.r10);
        let waiting =
            |w: &&mut Waiter| w.result.is_none() && matches!(w.wait, Wait::Address(pid, at) if (pid, at) == place);
        self.world.with(|s| {
            for w in s.waiters.iter_mut().filter(waiting).take(limit) {
                w.result = Some(status::SUCCESS);
                sys.wake(w.thread);
            }
        });
        Ok(())
    }

    // ---- rotinas assíncronas ----

    pub fn interrupt(&mut self, thread: u32, apc: Apc, sys: &mut dyn Services) -> Res {
        let q: &mut VecDeque<Apc> = self.apcs.entry(thread).or_default();
        if q.len() >= MAX_APCS {
            return Err(status::NO_MEMORY);
        }
        q.push_back(apc);
        sys.wake(thread);
        Ok(())
    }

    /// `QueueUserAPC`, só para threads do próprio processo: (thread, rotina, contexto).
    pub fn queue_apc(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let (thread, ended) = self.world.with(|w| match w.get(id)? {
            Object::Thread { id, code, .. } => Ok((*id, code.is_some())),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })?;
        if ended || !self.threads.contains_key(&thread) {
            return Err(status::NOT_SUPPORTED);
        }
        self.interrupt(thread, Apc { routine: a.0.rdx, context: a.0.r8, block: 0 }, sys)
    }

    /// Próxima rotina da thread atual: [rotina, contexto, bloco], ou NO_MORE_FILES.
    pub fn next_apc(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let q = self.apcs.get_mut(&sys.thread()).ok_or(status::NO_MORE_FILES)?;
        let apc = q.pop_front().ok_or(status::NO_MORE_FILES)?;
        let mut b = [0; 24];
        for (i, v) in [apc.routine, apc.context, apc.block].into_iter().enumerate() {
            b[i * 8..][..8].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(a.0.r10, &b).map_err(code)
    }

    // ---- threads ----

    /// `NtCreateThreadEx`. A thread começa na `ntdll`, que prepara os dados locais e
    /// chama a função pedida.
    pub fn create_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (out, process) = (a.0.r10, a.0.r9);
        let (start, argument) = (a.stack(0, sys)?, a.stack(1, sys)?);
        let (flags, commit, reserve) = (a.stack(2, sys)? as u32, a.stack(4, sys)?, a.stack(5, sys)?);
        if process != CURRENT_PROCESS || flags & !1 != 0 || start == 0 {
            return Err(status::INVALID_PARAMETER);
        }
        sys.memory().write(out, &[0; 8]).map_err(code)?;
        self.table.with(|t| t.room())?;
        let (_, inherit) = self.object_name(a.0.r8, sys)?;
        let size = if commit.max(reserve) == 0 { self.stack } else { commit.max(reserve) };
        let peb = read_u64(sys.memory(), self.teb + teb::PEB as u64)?;
        let (stack, teb) = create_teb(sys.memory(), size, peb).map_err(code)?;
        let id = sys.spawn(Start::At {
            entry: self.entry,
            stack: stack.0 + stack.1 - 0x28,
            args: [start, argument],
            gs_base: teb,
            suspended: flags & 1 != 0,
        });
        let Some(id) = id else {
            let _ = sys.memory().unmap(stack.0, stack.1);
            let _ = sys.memory().unmap(teb, teb::SIZE as u64);
            return Err(status::NO_MEMORY);
        };
        for (at, v) in [(teb::PROCESS_ID, sys.pid()), (teb::THREAD_ID, id)] {
            let _ = sys.memory().write(teb + at as u64, &u64::from(v).to_le_bytes());
        }
        self.threads.insert(id, stack);
        let life = sys.life();
        let object = self.world.with(|w| w.add(Object::Thread { id, teb, code: None, life }, None));
        let h = self.give(object, inherit);
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)
    }

    /// Registra a primeira thread, que o carregador criou. Quem criou o processo pode já ter
    /// um handle dela.
    pub fn first_thread(&mut self, sys: &mut dyn Services) {
        let (id, life) = (sys.thread(), sys.life());
        self.threads.insert(id, (0, 0));
        self.world.with(|w| match w.thread(id) {
            Some(o) => {
                if let Ok(Object::Thread { teb, .. }) = w.get(o) {
                    *teb = self.teb;
                }
            }
            None => _ = w.add(Object::Thread { id, teb: self.teb, code: None, life }, None),
        });
    }

    /// `NtTerminateThread`. Só a própria: parar outra no meio de algo deixaria travas
    /// presas para sempre.
    pub fn terminate_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let own = a.0.r10 == 0 || self.object(a.0.r10, sys)? == self.object(CURRENT_THREAD, sys)?;
        if !own {
            return Err(status::NOT_SUPPORTED);
        }
        self.end_thread(a.0.rdx as u32, sys);
        Ok(Outcome::ExitThread(a.0.rdx as i32))
    }

    fn end_thread(&mut self, exit: u32, sys: &mut dyn Services) {
        let me = sys.thread();
        self.cancel(|o| o.thread == me && !o.has_port(), sys);
        self.apcs.remove(&me);
        self.tries.remove(&me);
        let Some(stack) = self.threads.remove(&me) else { return };
        let teb = self.world.with(|w| {
            w.abandon(me);
            let id = w.thread(me);
            let mut old = 0;
            if let Some(id) = id
                && let Ok(Object::Thread { teb, code, .. }) = w.get(id)
            {
                *code = Some(exit);
                old = core::mem::take(teb);
            }
            w.deliver(sys);
            if let Some(id) = id {
                w.collect(id, sys);
            }
            old
        });
        // A thread não volta mais ao programa: pilha e TEB já podem sumir.
        if stack.1 > 0 {
            let _ = sys.memory().unmap(stack.0, stack.1);
            let _ = sys.memory().unmap(teb, teb::SIZE as u64);
        }
    }

    pub fn resume_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let id = self.world.with(|w| match w.get(id)? {
            Object::Thread { id, .. } => Ok(*id),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })?;
        // Uma thread que já começou só volta a olhar a própria espera.
        sys.wake(id);
        Self::write_u32(a.0.rdx, 1, sys)
    }

    /// `NtQueryInformationThread`, só THREAD_BASIC_INFORMATION.
    pub fn query_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let (id, teb, exit, pid) = self.world.with(|w| match w.get(id)? {
            Object::Thread { id, teb, code, life } => Ok((*id, *teb, code.or(life.code().map(|c| c as u32)), life.pid)),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })?;
        if a.0.rdx as u32 != 0 {
            return Err(status::INVALID_INFO_CLASS);
        }
        if a.0.r9 as u32 != 48 {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        let mut b = [0; 48];
        b[..4].copy_from_slice(&exit.unwrap_or(STILL_ACTIVE).to_le_bytes());
        let cores = if pid == sys.pid() { sys.affinity(id) } else { None }.unwrap_or(all_cores(sys));
        for (at, v) in [(8, teb), (16, pid.into()), (24, id.into()), (32, cores)] {
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(a.0.r8, &b).map_err(code)
    }

    /// Em que núcleos as threads rodam: (thread ou zero para todas as deste processo, máscara
    /// nova ou zero para só consultar, saída com [a anterior, a de todos os núcleos, número do núcleo atual]).
    pub fn affinity(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let pid = sys.pid();
        let threads: Vec<u32> = if a.0.r10 == 0 {
            self.world.with(|w| {
                w.objects()
                    .filter_map(|o| match o {
                        Object::Thread { id, life, .. } if life.pid == pid => Some(*id),
                        _ => None,
                    })
                    .collect()
            })
        } else {
            let id = self.object(a.0.r10, sys)?;
            self.world.with(|w| match w.get(id)? {
                Object::Thread { id, life, .. } if life.pid == pid => Ok(alloc::vec![*id]),
                Object::Thread { .. } => Err(status::NOT_SUPPORTED),
                _ => Err(status::OBJECT_TYPE_MISMATCH),
            })?
        };
        let all = all_cores(sys);
        // As que já terminaram não contam.
        let before = threads.iter().filter_map(|&t| sys.affinity(t)).fold(0, |m, t| m | t);
        let mut out = [0; 24];
        out[..8].copy_from_slice(&before.to_le_bytes());
        out[8..16].copy_from_slice(&all.to_le_bytes());
        out[16..].copy_from_slice(&u64::from(sys.core()).to_le_bytes());
        sys.memory().write(a.0.r8, &out).map_err(code)?;
        if a.0.rdx & !all != 0 {
            return Err(status::INVALID_PARAMETER);
        }
        if a.0.rdx != 0 {
            threads.into_iter().for_each(|t| _ = sys.set_affinity(t, a.0.rdx));
        }
        Ok(())
    }

    /// `DuplicateHandle`, entre quaisquer dois processos de Windows.
    pub fn duplicate(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        const CLOSE_SOURCE: u32 = 1;
        const SAME_ATTRIBUTES: u32 = 4;
        let (attributes, options) = (a.stack(1, sys)? as u32, a.stack(2, sys)? as u32);
        let (source, target) = (self.table_of(a.0.r10, sys)?, self.table_of(a.0.r8, sys)?);
        let mut inherit = attributes & ntabi::OBJ_INHERIT != 0;
        if !matches!(a.0.rdx, CURRENT_PROCESS | CURRENT_THREAD) {
            source.with(|t| t.get(a.0.rdx).map(|s| inherit |= options & SAME_ATTRIBUTES != 0 && s.inherit))?;
        }
        if a.0.r9 != 0 {
            sys.memory().write(a.0.r9, &[0; 8]).map_err(code)?;
            target.with(|t| t.room())?;
            let item = match a.0.rdx {
                CURRENT_PROCESS | CURRENT_THREAD if a.0.r10 == CURRENT_PROCESS => {
                    let id = self.object(a.0.rdx, sys)?;
                    self.world.with(|w| w.opened(id));
                    Item::Object(id)
                }
                h => self.world.with(|w| source.with(|t| t.get(h).map(|s| w.copy(&s.item))))?,
            };
            let h = target.with(|t| t.insert(item, inherit));
            sys.memory().write(a.0.r9, &h.to_le_bytes()).map_err(code)?;
        }
        if options & CLOSE_SOURCE != 0 && a.0.rdx < CURRENT_THREAD {
            if Arc::ptr_eq(&source, &self.table) {
                return self.close(a.0.rdx, sys);
            }
            let item = source.with(|t| t.take(a.0.rdx))?;
            crate::handles::drop_item(item, self.world, sys);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;
    use abi::{Process, SyscallRegs};
    use ntabi::Call;

    const AREA: u64 = 0x10_0000;
    const STACK: u64 = AREA + PAGE;
    const WAIT: Outcome = Outcome::wait(None);
    const WATCH: Outcome = Outcome::Wait { until: None, input: false, shared: true };

    fn setup() -> (NtProcess, Fake) {
        let mut f = Fake::default();
        f.map(AREA, 4 * PAGE, Prot::RW).unwrap();
        (crate::syscall::tests::process(AREA + 2 * PAGE, 0x7000), f)
    }
    fn go(p: &mut NtProcess, s: &mut Fake, thread: u32, call: Call, a: &[u64]) -> Outcome {
        s.thread = thread;
        for i in 4..a.len() {
            s.write(STACK + 8 + i as u64 * 8, &a[i].to_le_bytes()).unwrap();
        }
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let r = SyscallRegs {
            rax: call as u64,
            r10: at(0),
            rdx: at(1),
            r8: at(2),
            r9: at(3),
            rsp: STACK,
            ..Default::default()
        };
        p.syscall(&r, s)
    }
    fn again(p: &mut NtProcess, s: &mut Fake, thread: u32) -> Outcome {
        s.thread = thread;
        p.resume(&SyscallRegs::default(), s)
    }
    fn ret(v: u32) -> Outcome {
        Outcome::Return(v.into())
    }
    fn put(s: &mut Fake, v: i64) -> u64 {
        s.write(AREA + 64, &v.to_le_bytes()).unwrap();
        AREA + 64
    }
    fn new(p: &mut NtProcess, s: &mut Fake, call: Call, a: u64, b: u64) -> u64 {
        assert_eq!(go(p, s, 7, call, &[AREA, 0, 0, a, b]), ret(0));
        read_u64(s, AREA).unwrap()
    }

    #[test]
    fn events_go_to_waiters_in_order() {
        let (mut p, mut s) = setup();
        let auto = new(&mut p, &mut s, Call::CreateEvent, 1, 0);
        let manual = new(&mut p, &mut s, Call::CreateEvent, 0, 0);
        let wait = |p: &mut _, s: &mut _, t, h| go(p, s, t, Call::WaitForSingleObject, &[h, 0, 0]);
        assert_eq!(wait(&mut p, &mut s, 1, auto), WAIT);
        assert_eq!(wait(&mut p, &mut s, 2, auto), WAIT);
        // Dois avisos seguidos chegam a duas threads, mesmo antes de elas rodarem.
        go(&mut p, &mut s, 7, Call::SetEvent, &[auto]);
        assert_eq!(s.woken, [1]);
        go(&mut p, &mut s, 7, Call::SetEvent, &[auto]);
        assert_eq!(s.woken, [1, 2]);
        assert_eq!((again(&mut p, &mut s, 2), again(&mut p, &mut s, 1)), (ret(0), ret(0)));
        assert_eq!(wait(&mut p, &mut s, 1, auto), WAIT);
        go(&mut p, &mut s, 7, Call::SetEvent, &[manual]);
        assert_eq!((wait(&mut p, &mut s, 3, manual), wait(&mut p, &mut s, 3, manual)), (ret(0), ret(0)));
        go(&mut p, &mut s, 7, Call::ResetEvent, &[manual]);
        assert_eq!(wait(&mut p, &mut s, 3, manual), WAIT);
        assert_eq!(wait(&mut p, &mut s, 4, 8), ret(0)); // um arquivo está sempre pronto
        assert_eq!(go(&mut p, &mut s, 4, Call::SetEvent, &[8]), ret(status::OBJECT_TYPE_MISMATCH));
        assert_eq!(wait(&mut p, &mut s, 4, 400), ret(status::INVALID_HANDLE));
        // Fechar o evento não derruba quem ainda espera por ele.
        go(&mut p, &mut s, 7, Call::Close, &[auto]);
        assert_eq!(again(&mut p, &mut s, 1), WAIT);
        assert_eq!(go(&mut p, &mut s, 7, Call::SetEvent, &[auto]), ret(status::INVALID_HANDLE));
    }

    #[test]
    fn wait_for_many_and_timeouts() {
        let (mut p, mut s) = setup();
        let e = new(&mut p, &mut s, Call::CreateEvent, 1, 0);
        let sem = new(&mut p, &mut s, Call::CreateSemaphore, 1, 2);
        s.write(AREA + 0x100, &e.to_le_bytes()).unwrap();
        s.write(AREA + 0x108, &sem.to_le_bytes()).unwrap();
        let list = AREA + 0x100;
        let zero = put(&mut s, 0);
        let many = |p: &mut _, s: &mut _, any, t| go(p, s, 7, Call::WaitForMultipleObjects, &[2, list, any, 0, t]);
        // Todos: não consome o semáforo enquanto falta o evento.
        assert_eq!(many(&mut p, &mut s, 0, zero), ret(status::TIMEOUT));
        assert_eq!(many(&mut p, &mut s, 1, zero), ret(1));
        assert_eq!(many(&mut p, &mut s, 1, zero), ret(status::TIMEOUT));
        assert_eq!(many(&mut p, &mut s, 0, 0), WAIT);
        go(&mut p, &mut s, 1, Call::SetEvent, &[e]);
        assert!(s.woken.is_empty());
        assert_eq!(go(&mut p, &mut s, 1, Call::ReleaseSemaphore, &[sem, 3, 0]), ret(status::SEMAPHORE_LIMIT_EXCEEDED));
        assert_eq!(go(&mut p, &mut s, 1, Call::ReleaseSemaphore, &[sem, 1, 0]), ret(0));
        assert_eq!(s.woken, [7]);
        assert_eq!(again(&mut p, &mut s, 7), ret(0));
        // Duração de 5 ms.
        let t = put(&mut s, -50_000);
        let until = Some(5_000_000 + abi::TICK_NS);
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[e, 0, t]), Outcome::wait(until));
        s.now = until.unwrap();
        assert_eq!(again(&mut p, &mut s, 7), ret(status::TIMEOUT));
        assert_eq!(
            go(&mut p, &mut s, 7, Call::WaitForMultipleObjects, &[65, list, 1, 0, 0]),
            ret(status::INVALID_PARAMETER)
        );
    }

    #[test]
    fn mutex_is_recursive_and_abandoned() {
        let (mut p, mut s) = setup();
        let m = new(&mut p, &mut s, Call::CreateMutant, 1, 0); // já é da thread 7
        let wait = |p: &mut _, s: &mut _, t| go(p, s, t, Call::WaitForSingleObject, &[m, 0, 0]);
        let release = |p: &mut _, s: &mut _, t| go(p, s, t, Call::ReleaseMutant, &[m, 0]);
        assert_eq!(wait(&mut p, &mut s, 7), ret(0));
        assert_eq!(release(&mut p, &mut s, 1), ret(status::MUTANT_NOT_OWNED));
        assert_eq!(wait(&mut p, &mut s, 1), WAIT);
        assert_eq!(release(&mut p, &mut s, 7), ret(0));
        assert!(s.woken.is_empty());
        assert_eq!(release(&mut p, &mut s, 7), ret(0));
        assert_eq!(again(&mut p, &mut s, 1), ret(0));
        assert_eq!(wait(&mut p, &mut s, 7), WAIT);
        assert_eq!(go(&mut p, &mut s, 1, Call::TerminateThread, &[CURRENT_THREAD, 5]), ret(status::INVALID_HANDLE));
        // A thread 1 não foi criada por aqui; a 100 sim.
        assert_eq!(release(&mut p, &mut s, 1), ret(0));
        assert_eq!(again(&mut p, &mut s, 7), ret(0));
    }

    #[test]
    fn thread_life() {
        let (mut p, mut s) = setup();
        let create = [AREA, 0, 0, CURRENT_PROCESS, 0x1234, 0x99, 1, 0, 0, 0x2_0000];
        assert_eq!(go(&mut p, &mut s, 7, Call::CreateThread, &create), ret(0));
        let h = read_u64(&mut s, AREA).unwrap();
        let Some(&Start::At { entry, stack, args, gs_base, suspended }) = s.spawned.first() else { panic!() };
        assert_eq!((entry, args, suspended, stack % 16), (0x7000, [0x1234, 0x99], true, 8));
        assert_eq!(read_u64(&mut s, gs_base + teb::THREAD_ID as u64).unwrap(), 100);
        assert_eq!(read_u64(&mut s, gs_base + teb::PROCESS_ID as u64).unwrap(), 7);
        assert_eq!(go(&mut p, &mut s, 7, Call::ResumeThread, &[h, 0]), ret(0));
        assert_eq!(std::mem::take(&mut s.woken), [100]);
        let m = new(&mut p, &mut s, Call::CreateMutant, 0, 0);
        assert_eq!(go(&mut p, &mut s, 100, Call::WaitForSingleObject, &[m, 0, 0]), ret(0));
        assert_eq!(go(&mut p, &mut s, 7, Call::TerminateThread, &[h, 1]), ret(status::NOT_SUPPORTED));
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[h, 0, 0]), WATCH);
        let end = go(&mut p, &mut s, 100, Call::TerminateThread, &[CURRENT_THREAD, 5]);
        assert_eq!(end, Outcome::ExitThread(5));
        assert!(s.query(gs_base).is_none() && s.query(stack).is_none());
        assert_eq!(again(&mut p, &mut s, 7), ret(0));
        assert_eq!(go(&mut p, &mut s, 7, Call::QueryInformationThread, &[h, 0, AREA, 48, 0]), ret(0));
        assert_eq!(read_u64(&mut s, AREA).unwrap() as u32, 5);
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[m, 0, 0]), ret(status::ABANDONED_WAIT_0));
        // Handle verdadeiro da própria thread.
        let copy = [CURRENT_PROCESS, CURRENT_THREAD, CURRENT_PROCESS, AREA, 0, 0, 2];
        assert_eq!(go(&mut p, &mut s, 7, Call::DuplicateObject, &copy), ret(0));
        let me = read_u64(&mut s, AREA).unwrap();
        let zero = put(&mut s, 0);
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[me, 0, zero]), ret(status::TIMEOUT));
        for h in [h, m, me] {
            assert_eq!(go(&mut p, &mut s, 7, Call::Close, &[h]), ret(0));
        }
        assert_eq!(p.world.with(|w| w.objects().count()), 1); // só a thread 7
        p.finish(&mut s);
        assert_eq!(p.world.with(|w| w.objects().count()), 0);
    }

    #[test]
    fn addresses() {
        let (mut p, mut s) = setup();
        let (at, same) = (AREA, AREA + 8);
        let wait = |p: &mut _, s: &mut _, t| go(p, s, t, Call::WaitOnAddress, &[at, same, 4, 0]);
        for t in 1..=3 {
            assert_eq!(wait(&mut p, &mut s, t), WAIT);
        }
        go(&mut p, &mut s, 7, Call::WakeByAddress, &[at, 0]);
        assert_eq!(s.woken, [1]);
        go(&mut p, &mut s, 7, Call::WakeByAddress, &[at, 1]);
        assert_eq!(s.woken, [1, 2, 3]);
        assert_eq!(again(&mut p, &mut s, 3), ret(0));
        s.write(at, &[1]).unwrap();
        assert_eq!(wait(&mut p, &mut s, 4), ret(0));
        assert_eq!(go(&mut p, &mut s, 4, Call::WaitOnAddress, &[at + 1, same, 4, 0]), ret(status::INVALID_PARAMETER));
    }

    #[test]
    fn affinity() {
        let (mut p, mut s) = setup();
        let mut ask = |h, mask| {
            let r = go(&mut p, &mut s, 7, Call::Affinity, &[h, mask, AREA]);
            (r, read_u64(&mut s, AREA).unwrap(), read_u64(&mut s, AREA + 8).unwrap())
        };
        assert_eq!(ask(CURRENT_THREAD, 0), (ret(0), 0xf, 0xf));
        assert_eq!(ask(CURRENT_THREAD, 2), (ret(0), 0xf, 0xf));
        assert_eq!(ask(0, 0x12), (ret(status::INVALID_PARAMETER), 2, 0xf)); // só há quatro núcleos
        assert_eq!(ask(0, 4), (ret(0), 2, 0xf));
        assert_eq!(ask(0, 0), (ret(0), 4, 0xf));
        assert_eq!(ask(0x9999, 0).0, ret(status::INVALID_HANDLE));
    }
}
