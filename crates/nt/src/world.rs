//! O que os programas de Windows dividem entre si: objetos de sincronização, processos,
//! portas, grupos, nomes, canos com nome e as tabelas de handles.
//!
//! Quem sinaliza um objeto já entrega o resultado a quem esperava, na ordem de chegada.
//! Assim um evento pulsado ou um mutex solto nunca se perde entre o aviso e a volta da
//! thread. O fim de um processo é a exceção: o kernel só avisa que algo mudou, e quem
//! espera confere de novo.

use crate::handles::{Item, Table};
use crate::pipes::Named;
use crate::sections::Rights;
use abi::io::Locked;
use abi::section::View;
use abi::{Common, Life};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use ntabi::{kind, status};

/// Em uma lista de espera: um handle que está sempre pronto, a fila de eventos das janelas e o
/// teclado do console.
pub const ALWAYS: u32 = 0;
pub const EVENTS: u32 = u32::MAX - 1;
pub const KEYBOARD: u32 = u32::MAX;

/// Um aviso de porta de conclusão: chave, contexto, resultado e bytes.
pub type Packet = [u64; 4];

pub enum Object {
    Event {
        manual: bool,
        set: bool,
    },
    Mutex {
        owner: u32,
        count: u32,
        abandoned: bool,
    },
    Semaphore {
        count: u32,
        max: u32,
    },
    Timer {
        manual: bool,
        set: bool,
        /// Próximo sinal, em tempo ligado, e de quanto em quanto se repete (0 = uma vez).
        due: Option<u64>,
        period: u64,
    },
    Thread {
        id: u32,
        teb: u64,
        code: Option<u32>,
        life: Arc<Life>,
    },
    Process(Arc<Life>),
    Port(VecDeque<Packet>),
    Job {
        members: Vec<Arc<Life>>,
        /// JOBOBJECT_BASIC_LIMIT_INFORMATION.LimitFlags aceitos.
        limits: u32,
    },
    /// Memória que vários processos podem mostrar.
    Section {
        view: View,
        size: u64,
        rights: Rights,
    },
}

struct Entry {
    object: Object,
    /// Handles em todos os processos.
    handles: usize,
    name: Option<String>,
}

pub enum Wait {
    Objects {
        ids: Vec<u32>,
        all: bool,
    },
    /// Endereço em um processo.
    Address(u32, u64),
    /// Só o prazo.
    Delay,
}

pub struct Waiter {
    pub thread: u32,
    pub wait: Wait,
    pub until: Option<u64>,
    /// Aceita ser interrompida por rotinas assíncronas.
    pub alertable: bool,
    /// Resposta já decidida por quem sinalizou.
    pub result: Option<u32>,
}

pub struct State {
    objects: BTreeMap<u32, Entry>,
    last: u32,
    pub waiters: Vec<Waiter>,
    pub tables: BTreeMap<u32, Arc<Locked<Table>>>,
    pub pipes: BTreeMap<String, Named>,
    /// Quantos canos sem nome já foram criados.
    pub unnamed: u64,
}

pub type World = Locked<State>;

impl Object {
    fn ready(&self, me: u32) -> bool {
        match self {
            Self::Event { set, .. } | Self::Timer { set, .. } => *set,
            Self::Mutex { owner, .. } => *owner == 0 || *owner == me,
            Self::Semaphore { count, .. } => *count > 0,
            Self::Thread { code, life, .. } => code.is_some() || life.code().is_some(),
            Self::Process(life) => life.code().is_some(),
            Self::Port(queue) => !queue.is_empty(),
            Self::Job { .. } | Self::Section { .. } => false,
        }
    }

    /// Consome o sinal. `true` se era um mutex cujo dono terminou sem soltá-lo.
    fn take(&mut self, me: u32) -> bool {
        match self {
            Self::Event { manual, set } | Self::Timer { manual, set, .. } => *set = *manual,
            Self::Mutex { owner, count, abandoned } => {
                *owner = me;
                *count += 1;
                return core::mem::take(abandoned);
            }
            Self::Semaphore { count, .. } => *count -= 1,
            _ => {}
        }
        false
    }

    pub fn kind(&self) -> Option<u32> {
        match self {
            Self::Event { .. } => Some(kind::EVENT),
            Self::Mutex { .. } => Some(kind::MUTEX),
            Self::Semaphore { .. } => Some(kind::SEMAPHORE),
            Self::Job { .. } => Some(kind::JOB),
            Self::Timer { .. } => Some(kind::TIMER),
            Self::Section { .. } => Some(kind::SECTION),
            _ => None,
        }
    }
}

impl State {
    pub const fn new() -> Self {
        Self {
            objects: BTreeMap::new(),
            last: 0,
            waiters: Vec::new(),
            tables: BTreeMap::new(),
            pipes: BTreeMap::new(),
            unnamed: 0,
        }
    }

    /// Guarda um objeto, ainda sem handles.
    pub fn add(&mut self, object: Object, name: Option<String>) -> u32 {
        self.last += 1;
        self.objects.insert(self.last, Entry { object, handles: 0, name });
        self.last
    }

    pub fn get(&mut self, id: u32) -> Result<&mut Object, u32> {
        match id {
            ALWAYS | EVENTS | KEYBOARD => Err(status::OBJECT_TYPE_MISMATCH),
            _ => self.objects.get_mut(&id).map(|e| &mut e.object).ok_or(status::INVALID_HANDLE),
        }
    }

    /// Objeto com este nome, e o tipo dele. Nomes diferenciam maiúsculas, como no Windows.
    pub fn named(&self, name: &str) -> Option<(u32, Option<u32>)> {
        let found = |e: &&Entry| e.name.as_deref() == Some(name);
        self.objects.iter().find(|(_, e)| found(e)).map(|(id, e)| (*id, e.object.kind()))
    }

    /// Objeto que representa um processo, criado se ainda não houver.
    pub fn process(&mut self, life: &Arc<Life>) -> u32 {
        let same = |e: &Entry| matches!(&e.object, Object::Process(l) if l.pid == life.pid);
        match self.objects.iter().find(|(_, e)| same(e)) {
            Some((id, _)) => *id,
            None => self.add(Object::Process(life.clone()), None),
        }
    }

    pub fn thread(&self, thread: u32) -> Option<u32> {
        let same = |e: &Entry| matches!(&e.object, Object::Thread { id, .. } if *id == thread);
        self.objects.iter().find(|(_, e)| same(e)).map(|(id, _)| *id)
    }

    pub fn objects(&mut self) -> impl Iterator<Item = &mut Object> {
        self.objects.values_mut().map(|e| &mut e.object)
    }

    /// Ganhou um handle.
    pub fn opened(&mut self, id: u32) {
        if let Some(e) = self.objects.get_mut(&id) {
            e.handles += 1;
        }
    }

    /// Perdeu um handle.
    pub fn closed(&mut self, id: u32, sys: &mut dyn Common) {
        if let Some(e) = self.objects.get_mut(&id) {
            e.handles -= 1;
        }
        self.collect(id, sys);
    }

    /// Retira um objeto que ninguém mais usa.
    pub fn collect(&mut self, id: u32, sys: &mut dyn Common) {
        const KILL_ON_CLOSE: u32 = 0x2000;
        let Some(e) = self.objects.get(&id) else { return };
        // Uma thread viva fica enquanto o processo dela a usa. Sem TEB, ninguém a registrou
        // ainda: `first_thread` cria outro objeto se for preciso.
        let alive = |life: &Life| life.code().is_none();
        if e.handles > 0 || matches!(&e.object, Object::Thread { code: None, teb: 1.., life, .. } if alive(life)) {
            return;
        }
        let port = matches!(e.object, Object::Port(_));
        let waited = |w: &&mut Waiter| matches!(&w.wait, Wait::Objects { ids, .. } if ids.contains(&id));
        if port {
            // Quem esperava pela porta desiste.
            for w in self.waiters.iter_mut().filter(waited).filter(|w| w.result.is_none()) {
                w.result = Some(status::ABANDONED);
                sys.wake(w.thread);
            }
        } else if self.waiters.iter_mut().any(|w| waited(&w)) {
            return;
        }
        if let Some(Entry { object: Object::Job { members, limits }, .. }) = self.objects.remove(&id)
            && limits & KILL_ON_CLOSE != 0
        {
            members.iter().filter(|m| m.code().is_none()).for_each(|m| sys.kill(m, 0));
        }
    }

    /// Tenta satisfazer uma espera agora e devolve o NTSTATUS. `given` diz se há algo no teclado
    /// e na fila de eventos.
    pub fn satisfy(&mut self, me: u32, ids: &[u32], all: bool, given: (bool, bool)) -> Option<u32> {
        let ready = |s: &Self, id: &u32| match *id {
            ALWAYS => true,
            KEYBOARD => given.0,
            EVENTS => given.1,
            id => s.objects.get(&id).is_some_and(|e| e.object.ready(me)),
        };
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

    /// Sinaliza os relógios que chegaram à hora. Devolve a próxima hora de algum destes.
    pub fn tick(&mut self, ids: &[u32], now: u64) -> Option<u64> {
        let mut next: Option<u64> = None;
        for id in ids {
            let Some(Entry { object: Object::Timer { set, due, period, .. }, .. }) = self.objects.get_mut(id) else {
                continue;
            };
            if let Some(d) = *due
                && d <= now
            {
                *set = true;
                *due = (*period > 0).then(|| now + *period - (now - d) % *period);
            }
            next = [next, *due].into_iter().flatten().min();
        }
        next
    }

    /// Alguma destas condições muda sem passar por aqui?
    pub fn outside(&self, ids: &[u32]) -> bool {
        let life = |id: &u32| {
            matches!(self.objects.get(id), Some(Entry { object: Object::Process(_) | Object::Thread { .. }, .. }))
        };
        ids.iter().any(life)
    }

    /// Depois de uma mudança em algum objeto: acorda quem já pode seguir.
    pub fn deliver(&mut self, sys: &mut dyn Common) {
        for i in 0..self.waiters.len() {
            let w = &mut self.waiters[i];
            let (Wait::Objects { ids, all }, None) = (&mut w.wait, w.result) else { continue };
            let (thread, ids, all) = (w.thread, core::mem::take(ids), *all);
            let result = self.satisfy(thread, &ids, all, (false, false));
            let w = &mut self.waiters[i];
            w.wait = Wait::Objects { ids, all };
            if result.is_some() {
                w.result = result;
                sys.wake(thread);
            }
        }
    }

    /// Põe um aviso em uma porta. Se ela já não existe, ninguém o quer.
    pub fn post(&mut self, port: u32, packet: Packet, sys: &mut dyn Common) -> Result<(), u32> {
        let Object::Port(queue) = self.get(port)? else { return Err(status::OBJECT_TYPE_MISMATCH) };
        queue.push_back(packet);
        self.deliver(sys);
        sys.notify();
        Ok(())
    }

    /// Solta os mutexes de uma thread que terminou.
    pub fn abandon(&mut self, thread: u32) {
        for o in self.objects() {
            if let Object::Mutex { owner, count, abandoned } = o
                && *owner == thread
            {
                (*owner, *count, *abandoned) = (0, 0, true);
            }
        }
    }

    /// Um processo terminou: retira o que só ele usava.
    pub fn forget(&mut self, threads: &[u32], table: &Arc<Locked<Table>>, sys: &mut dyn Common) {
        let mut ids = Vec::new();
        self.waiters.retain_mut(|w| {
            let mine = threads.contains(&w.thread);
            if mine && let Wait::Objects { ids: waited, .. } = &mut w.wait {
                ids.append(waited);
            }
            !mine
        });
        threads.iter().for_each(|t| self.abandon(*t));
        self.deliver(sys);
        ids.into_iter().for_each(|id| self.collect(id, sys));
        let pid = self.tables.iter().find(|(_, t)| Arc::ptr_eq(t, table)).map(|(pid, _)| *pid);
        if let Some(pid) = pid {
            self.tables.remove(&pid);
        }
        self.objects.retain(|_, e| match &e.object {
            Object::Thread { id, .. } if threads.contains(id) => e.handles > 0,
            Object::Process(life) if Some(life.pid) == pid => e.handles > 0,
            _ => true,
        });
    }

    /// Grupos a que um processo pertence.
    pub fn jobs(&mut self, pid: u32) -> impl Iterator<Item = (&mut Vec<Arc<Life>>, u32)> {
        self.objects().filter_map(move |o| match o {
            Object::Job { members, limits } if members.iter().any(|m| m.pid == pid) => Some((members, *limits)),
            _ => None,
        })
    }

    /// Cópia do que um handle descreve, com a contagem certa.
    pub fn copy(&mut self, item: &Item) -> Item {
        if let Item::Object(id) = item {
            self.opened(*id);
        }
        item.clone()
    }
}
