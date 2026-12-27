//! Threads, objetos de sincronização e esperas.
//!
//! Quem sinaliza um objeto já entrega o resultado a quem esperava, na ordem de chegada.
//! Assim um evento pulsado ou um mutex solto nunca se perde entre o aviso e a volta da
//! thread.

use crate::syscall::{Args, NtProcess, Res, code, read_u64, system_time};
use abi::{Memory, Outcome, Prot, Services, Start};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use base::layout::{PAGE, align_up};
use ntabi::{CURRENT_PROCESS, CURRENT_THREAD, STILL_ACTIVE, status, teb};

const MAX_WAIT: usize = 64;
const MIN_STACK: u64 = 64 * 1024;
const MAX_STACK: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Object {
    Event { manual: bool, set: bool },
    Mutex { owner: u32, count: u32, abandoned: bool },
    Semaphore { count: u32, max: u32 },
    Thread { id: u32, teb: u64, code: Option<u32> },
}

struct Entry {
    object: Object,
    /// Ainda existe algum handle.
    open: bool,
}

enum Wait {
    Objects {
        ids: Vec<u32>,
        all: bool,
    },
    Address(u64),
    /// Só o prazo.
    Delay,
}

struct Waiter {
    thread: u32,
    wait: Wait,
    until: Option<u64>,
    /// Resposta já decidida por quem sinalizou.
    result: Option<u32>,
}

struct Thread {
    object: u32,
    stack: (u64, u64),
}

#[derive(Default)]
pub struct Threads {
    objects: BTreeMap<u32, Entry>,
    last: u32,
    waiters: Vec<Waiter>,
    list: BTreeMap<u32, Thread>,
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

impl Object {
    fn ready(&self, me: u32) -> bool {
        match *self {
            Self::Event { set, .. } => set,
            Self::Mutex { owner, .. } => owner == 0 || owner == me,
            Self::Semaphore { count, .. } => count > 0,
            Self::Thread { code, .. } => code.is_some(),
        }
    }

    /// Consome o sinal. `true` se era um mutex cujo dono terminou sem soltá-lo.
    fn take(&mut self, me: u32) -> bool {
        match self {
            Self::Event { manual, set } => *set = *manual,
            Self::Mutex { owner, count, abandoned } => {
                *owner = me;
                *count += 1;
                return core::mem::take(abandoned);
            }
            Self::Semaphore { count, .. } => *count -= 1,
            Self::Thread { .. } => {}
        }
        false
    }
}

impl Threads {
    fn add(&mut self, object: Object) -> u32 {
        self.last += 1;
        self.objects.insert(self.last, Entry { object, open: true });
        self.last
    }

    /// Registra a primeira thread, que o carregador criou.
    pub fn start(&mut self, teb: u64, sys: &dyn Services) {
        let id = sys.thread();
        let object = self.add(Object::Thread { id, teb, code: None });
        self.closed(object);
        self.list.insert(id, Thread { object, stack: (0, 0) });
    }

    /// Um objeto que estava sem handles ganhou um.
    pub fn opened(&mut self, id: u32) {
        if let Some(e) = self.objects.get_mut(&id) {
            e.open = true;
        }
    }

    /// O último handle do objeto foi fechado. Ele só some quando ninguém mais o usa.
    pub fn closed(&mut self, id: u32) {
        if let Some(e) = self.objects.get_mut(&id) {
            e.open = false;
        }
        self.collect(id);
    }

    fn collect(&mut self, id: u32) {
        let waited = |w: &Waiter| matches!(&w.wait, Wait::Objects { ids, .. } if ids.contains(&id));
        let alive = |e: &Entry| e.open || matches!(e.object, Object::Thread { code: None, .. });
        if self.objects.get(&id).is_some_and(|e| !alive(e)) && !self.waiters.iter().any(waited) {
            self.objects.remove(&id);
        }
    }

    fn get(&mut self, id: u32) -> Result<&mut Object, u32> {
        self.objects.get_mut(&id).map(|e| &mut e.object).ok_or(status::INVALID_HANDLE)
    }

    /// Tenta satisfazer uma espera agora e devolve o NTSTATUS.
    fn satisfy(&mut self, me: u32, ids: &[u32], all: bool) -> Option<u32> {
        let ready = |t: &Self, id: &u32| t.objects.get(id).is_some_and(|e| e.object.ready(me));
        let (first, taken) = if all {
            if !ids.iter().all(|id| ready(self, id)) {
                return None;
            }
            (0, ids)
        } else {
            let i = ids.iter().position(|id| ready(self, id))?;
            (i, &ids[i..=i])
        };
        let mut abandoned = false;
        for id in taken {
            abandoned |= self.objects.get_mut(id).is_some_and(|e| e.object.take(me));
        }
        Some(first as u32 + if abandoned { status::ABANDONED_WAIT_0 } else { status::WAIT_0 })
    }

    /// Depois de uma mudança em algum objeto: acorda quem já pode seguir.
    fn deliver(&mut self, sys: &mut dyn Services) {
        for i in 0..self.waiters.len() {
            let w = &mut self.waiters[i];
            let (Wait::Objects { ids, all }, None) = (&mut w.wait, w.result) else { continue };
            let (thread, ids, all) = (w.thread, core::mem::take(ids), *all);
            let result = self.satisfy(thread, &ids, all);
            let w = &mut self.waiters[i];
            w.wait = Wait::Objects { ids, all };
            if result.is_some() {
                w.result = result;
                sys.wake(thread);
            }
        }
    }

    fn block(&mut self, wait: Wait, until: Option<u64>, sys: &mut dyn Services) -> Outcome {
        self.waiters.push(Waiter { thread: sys.thread(), wait, until, result: None });
        self.resume(sys).unwrap_or(Outcome::Return(0))
    }

    /// Reavalia a espera da thread atual. `None` se ela não estava em nenhuma daqui.
    pub fn resume(&mut self, sys: &mut dyn Services) -> Option<Outcome> {
        let me = sys.thread();
        let i = self.waiters.iter().position(|w| w.thread == me)?;
        let w = &self.waiters[i];
        let expired = w.until.is_some_and(|t| sys.uptime_ns() >= t);
        let result = match (w.result, &w.wait) {
            (Some(r), _) => r,
            (None, Wait::Delay) if expired => status::SUCCESS,
            (None, _) if expired => status::TIMEOUT,
            _ => return Some(Outcome::Wait { until: w.until, input: false }),
        };
        if let Wait::Objects { ids, .. } = self.waiters.remove(i).wait {
            ids.into_iter().for_each(|id| self.collect(id));
        }
        Some(Outcome::Return(result.into()))
    }

    pub fn delay(&mut self, until: Option<u64>, sys: &mut dyn Services) -> Outcome {
        self.block(Wait::Delay, until, sys)
    }

    fn wait(&mut self, ids: Vec<u32>, all: bool, until: Option<u64>, sys: &mut dyn Services) -> Result<Outcome, u32> {
        if let Some(r) = self.satisfy(sys.thread(), &ids, all) {
            return Ok(Outcome::Return(r.into()));
        }
        Ok(self.block(Wait::Objects { ids, all }, until, sys))
    }

    /// A thread atual terminou.
    fn finish(&mut self, code: u32, sys: &mut dyn Services) {
        let me = sys.thread();
        for e in self.objects.values_mut() {
            if let Object::Mutex { owner, count, abandoned } = &mut e.object
                && *owner == me
            {
                (*owner, *count, *abandoned) = (0, 0, true);
            }
        }
        let Some(t) = self.list.remove(&me) else { return };
        if let Ok(Object::Thread { teb, code: c, .. }) = self.get(t.object) {
            *c = Some(code);
            // A thread não volta mais ao programa: pilha e TEB já podem sumir.
            let teb = core::mem::take(teb);
            if t.stack.1 > 0 {
                let _ = sys.memory().unmap(t.stack.0, t.stack.1);
                let _ = sys.memory().unmap(teb, teb::SIZE as u64);
            }
        }
        self.deliver(sys);
        self.collect(t.object);
    }
}

/// Prazo no formato do Windows: ponteiro nulo é "sem prazo", negativo é duração e
/// positivo é um instante, em unidades de 100 ns.
fn deadline(at: u64, sys: &mut dyn Services) -> Result<Option<u64>, u32> {
    if at == 0 {
        return Ok(None);
    }
    Ok(match read_u64(sys.memory(), at)? as i64 {
        i64::MIN => None,
        t if t < 0 => Some(sys.after(t.unsigned_abs().saturating_mul(100))),
        t => Some(sys.uptime_ns().saturating_add((t as u64).saturating_sub(system_time(sys)).saturating_mul(100))),
    })
}

impl NtProcess {
    /// Guarda um objeto novo e entrega o handle em `out`.
    fn publish(&mut self, out: u64, object: Object, sys: &mut dyn Services) -> Res {
        sys.memory().write(out, &[0; 8]).map_err(code)?;
        let h = self.files.reserve_object()?;
        let id = self.threads.add(object);
        self.files.set_object(h, id);
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)
    }

    /// Objeto de um handle, aceitando o pseudo-handle da thread atual.
    pub fn object(&self, h: u64, sys: &dyn Services) -> Result<u32, u32> {
        if h == CURRENT_THREAD {
            return self.threads.list.get(&sys.thread()).map(|t| t.object).ok_or(status::INVALID_HANDLE);
        }
        self.files.object(h)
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
        self.publish(a.0.r10, Object::Event { manual: kind == 0, set }, sys)
    }

    pub fn change_event(&mut self, a: &Args, value: bool, sys: &mut dyn Services) -> Res {
        let id = self.files.object(a.0.r10)?;
        let Object::Event { set, .. } = self.threads.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
        let old = core::mem::replace(set, value);
        self.threads.deliver(sys);
        Self::write_u32(a.0.rdx, old.into(), sys)
    }

    pub fn create_mutex(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let owned = a.0.r9 as u8 != 0;
        let owner = if owned { sys.thread() } else { 0 };
        self.publish(a.0.r10, Object::Mutex { owner, count: owned.into(), abandoned: false }, sys)
    }

    pub fn release_mutex(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.files.object(a.0.r10)?;
        let Object::Mutex { owner, count, .. } = self.threads.get(id)? else {
            return Err(status::OBJECT_TYPE_MISMATCH);
        };
        if *owner != sys.thread() {
            return Err(status::MUTANT_NOT_OWNED);
        }
        let old = *count;
        *count -= 1;
        if *count == 0 {
            *owner = 0;
            self.threads.deliver(sys);
        }
        Self::write_u32(a.0.rdx, old, sys)
    }

    pub fn create_semaphore(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (count, max) = (a.0.r9 as u32, a.stack(0, sys)? as u32);
        if max == 0 || max > i32::MAX as u32 || count > max {
            return Err(status::INVALID_PARAMETER);
        }
        self.publish(a.0.r10, Object::Semaphore { count, max }, sys)
    }

    pub fn release_semaphore(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.files.object(a.0.r10)?;
        let n = a.0.rdx as u32;
        let Object::Semaphore { count, max } = self.threads.get(id)? else {
            return Err(status::OBJECT_TYPE_MISMATCH);
        };
        if n == 0 || n > *max - *count {
            return Err(status::SEMAPHORE_LIMIT_EXCEEDED);
        }
        let old = *count;
        *count += n;
        self.threads.deliver(sys);
        Self::write_u32(a.0.r8, old, sys)
    }

    /// `NtWaitForSingleObject(handle, alertável, prazo)`.
    pub fn wait_one(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let id = self.object(a.0.r10, sys)?;
        let until = deadline(a.0.r8, sys)?;
        self.threads.wait(alloc::vec![id], true, until, sys)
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
            ids.push(self.object(h, sys)?);
        }
        if all && (1..n).any(|i| ids[..i].contains(&ids[i])) {
            return Err(status::INVALID_PARAMETER); // o mesmo objeto duas vezes
        }
        let until = a.stack(0, sys)?;
        let until = deadline(until, sys)?;
        self.threads.wait(ids, all, until, sys)
    }

    pub fn delay(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        if a.0.rdx == 0 {
            return Err(status::ACCESS_VIOLATION);
        }
        let until = deadline(a.0.rdx, sys)?;
        Ok(self.threads.delay(until, sys))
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
        Ok(self.threads.block(Wait::Address(a.0.r10), until, sys))
    }

    pub fn wake_address(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let limit = if a.0.rdx as u32 == 0 { 1 } else { usize::MAX };
        let waiting = |w: &&mut Waiter| w.result.is_none() && matches!(w.wait, Wait::Address(at) if at == a.0.r10);
        for w in self.threads.waiters.iter_mut().filter(waiting).take(limit) {
            w.result = Some(status::SUCCESS);
            sys.wake(w.thread);
        }
        Ok(())
    }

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
        let size = if commit.max(reserve) == 0 { self.stack } else { commit.max(reserve) };
        let peb = read_u64(sys.memory(), self.teb + teb::PEB as u64)?;
        let h = self.files.reserve_object()?;
        let mut create = || {
            let (stack, teb) = create_teb(sys.memory(), size, peb).map_err(code)?;
            let id = sys.spawn(Start::At {
                entry: self.entry,
                stack: stack.0 + stack.1 - 0x28,
                args: [start, argument],
                gs_base: teb,
                suspended: flags & 1 != 0,
            });
            if id.is_none() {
                let _ = sys.memory().unmap(stack.0, stack.1);
                let _ = sys.memory().unmap(teb, teb::SIZE as u64);
            }
            Ok((id.ok_or(status::NO_MEMORY)?, stack, teb))
        };
        let (id, stack, teb) = create().inspect_err(|_: &u32| self.files.cancel_object(h))?;
        for (at, v) in [(teb::PROCESS_ID, sys.pid()), (teb::THREAD_ID, id)] {
            let _ = sys.memory().write(teb + at as u64, &u64::from(v).to_le_bytes());
        }
        let object = self.threads.add(Object::Thread { id, teb, code: None });
        self.threads.list.insert(id, Thread { object, stack });
        self.files.set_object(h, object);
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)
    }

    /// `NtTerminateThread`. Só a própria: parar outra no meio de algo deixaria travas
    /// presas para sempre.
    pub fn terminate_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let own = a.0.r10 == 0 || self.object(a.0.r10, sys)? == self.object(CURRENT_THREAD, sys)?;
        if !own {
            return Err(status::NOT_SUPPORTED);
        }
        self.threads.finish(a.0.rdx as u32, sys);
        Ok(Outcome::ExitThread(a.0.rdx as i32))
    }

    pub fn resume_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let Object::Thread { id, .. } = *self.threads.get(id)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
        // Uma thread que já começou só volta a olhar a própria espera.
        sys.wake(id);
        Self::write_u32(a.0.rdx, 1, sys)
    }

    /// `NtQueryInformationThread`, só THREAD_BASIC_INFORMATION.
    pub fn query_thread(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let id = self.object(a.0.r10, sys)?;
        let Object::Thread { id, teb, code: exit } = *self.threads.get(id)? else {
            return Err(status::OBJECT_TYPE_MISMATCH);
        };
        if a.0.rdx as u32 != 0 {
            return Err(status::INVALID_INFO_CLASS);
        }
        if a.0.r9 as u32 != 48 {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        let mut b = [0; 48];
        b[..4].copy_from_slice(&exit.unwrap_or(STILL_ACTIVE).to_le_bytes());
        for (at, v) in [(8, teb), (16, sys.pid().into()), (24, id.into()), (32, 1)] {
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(a.0.r8, &b).map_err(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;
    use abi::{Process, SyscallRegs};
    use alloc::string::String;
    use ntabi::Call;

    const AREA: u64 = 0x10_0000;
    const STACK: u64 = AREA + PAGE;
    const WAIT: Outcome = Outcome::Wait { until: None, input: false };

    fn setup() -> (NtProcess, Fake) {
        let mut f = Fake::default();
        f.map(AREA, 4 * PAGE, Prot::RW).unwrap();
        (NtProcess::new(AREA + 2 * PAGE, 0x7000, 0, String::from("/")), f)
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
        assert_eq!(wait(&mut p, &mut s, 4, 8), ret(status::OBJECT_TYPE_MISMATCH));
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
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[e, 0, t]), Outcome::Wait { until, input: false });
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
        assert_eq!(go(&mut p, &mut s, 7, Call::WaitForSingleObject, &[h, 0, 0]), WAIT);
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
        assert_eq!(p.threads.objects.len(), 1); // só a thread 7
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
}
