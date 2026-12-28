//! Envio de comandos e leitura das respostas.

use crate::instance::Object;
use crate::kernel::{self, Area};
use crate::memory::Memory;
use crate::result;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use apoio::Global;
use apoio::lock::Section;
use core::sync::atomic::{AtomicU64, Ordering};
use venus::codec::{self, Command, Names};

/// Limite do kernel para um envio. O que passa dele vai por memória compartilhada.
const MAX_SUBMIT: usize = 64 << 10;
/// Comandos sem resposta se acumulam até este tamanho, à espera de um que a peça.
const ENOUGH: usize = 48 << 10;
/// Espaço para respostas de tamanho fixo.
const REPLY_SIZE: usize = 256 << 10;

/// A conversa deste processo com o Vulkan do hospedeiro.
pub struct Connection {
    /// O protocolo aceita uma instância por conversa: as do programa dividem a mesma.
    pub instances: u32,
    pub instance: Box<Object>,
    /// Cada uma em um lugar fixo, que o programa guarda.
    #[allow(clippy::vec_box)]
    pub physical: Vec<Box<Object>>,
    pub memories: BTreeMap<u64, Memory>,
    /// Comandos reservados em cada grupo.
    pub pools: BTreeMap<u64, Vec<*mut crate::record::CommandBuffer>>,
    /// Um bit para cada linha do tempo em uso. A de número zero é do protocolo.
    pub timelines: u64,
    pending: Vec<u8>,
    reply: Area,
    stream: Option<Area>,
    /// O hospedeiro parou de responder.
    lost: bool,
}

/// O hospedeiro não respondeu, ou respondeu algo sem sentido.
#[derive(Debug)]
pub struct Lost;

static LOCK: Section = Section::new();
static CONNECTION: Global<Option<Connection>> = Global::new(None);

/// Usa a conexão, se houver uma. `f` não pode chamar outra função que a use.
pub fn with<R>(f: impl FnOnce(&mut Option<Connection>) -> R) -> R {
    let _guard = LOCK.lock();
    // SAFETY: a trava está presa e `f` não volta aqui.
    f(unsafe { CONNECTION.get() })
}

/// Identificadores escolhidos por este processo.
pub struct Ids;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static KNOWN_LOCK: Section = Section::new();
static KNOWN: Global<BTreeSet<u64>> = Global::new(BTreeSet::new());

impl Names for Ids {
    fn fresh(&self) -> u64 {
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    }
    fn known(&self, id: u64) -> bool {
        known(|k| k.contains(&id))
    }
}

/// Amostradores e vistas de imagens que existem.
pub fn known<R>(f: impl FnOnce(&mut BTreeSet<u64>) -> R) -> R {
    let _guard = KNOWN_LOCK.lock();
    // SAFETY: a trava está presa e nenhum `f` volta aqui.
    f(unsafe { KNOWN.get() })
}

impl Connection {
    pub fn open(instance: Box<Object>) -> Result<Self, u32> {
        kernel::open()?;
        let reply = Area::new(0, REPLY_SIZE).inspect_err(|_| kernel::close())?;
        Ok(Self {
            instances: 0,
            instance,
            physical: Vec::new(),
            memories: BTreeMap::new(),
            pools: BTreeMap::new(),
            timelines: 1,
            pending: Vec::new(),
            reply,
            stream: None,
            lost: false,
        })
    }

    pub fn flush(&mut self) -> Result<(), Lost> {
        if self.lost {
            return Err(Lost);
        }
        if self.pending.is_empty() {
            return Ok(());
        }
        let sent = if self.pending.len() <= MAX_SUBMIT { kernel::submit(&self.pending) } else { self.stream() };
        self.pending.clear();
        self.lost = sent.is_err();
        sent.map_err(|_| Lost)
    }

    /// Deixa os comandos em uma área compartilhada e pede ao hospedeiro que os execute.
    fn stream(&mut self) -> Result<(), u32> {
        let len = self.pending.len();
        let area = match self.stream.take().filter(|a| a.len >= len) {
            Some(a) => a,
            None => Area::new(0, len.next_power_of_two())?,
        };
        // SAFETY: a área tem ao menos `len` bytes, e o hospedeiro só a lê durante um envio.
        unsafe { area.ptr().copy_from_nonoverlapping(self.pending.as_ptr(), len) };
        let mut out = Vec::new();
        venus::execute_stream(area.resource, len as u64).append(&mut out, false);
        self.stream = Some(area);
        kernel::submit(&out)
    }

    /// Acrescenta comandos já convertidos, que não respondem.
    pub fn append(&mut self, commands: &[u8]) {
        self.pending.extend_from_slice(commands);
        if self.pending.len() > ENOUGH {
            // Se falhar, quem pedir uma resposta fica sabendo.
            let _ = self.flush();
        }
    }

    /// Prepara a área de resposta. O próximo comando precisa pedir uma.
    pub fn expect_reply(&mut self, extra: usize) -> Result<(), Lost> {
        let size = extra.saturating_mul(2).saturating_add(REPLY_SIZE);
        if size > self.reply.len && !self.lost {
            // O hospedeiro encerraria a conversa se a área em uso sumisse: troca antes de
            // devolver a antiga.
            let new = Area::new(0, size.checked_next_power_of_two().ok_or(Lost)?).map_err(|_| Lost)?;
            self.push(venus::set_reply_stream(new.resource, new.len as u64), false);
            self.flush()?;
            self.reply = new;
        }
        // SAFETY: a área é nossa. Um número que não é de comando mostra que nada chegou.
        unsafe { self.reply.ptr().cast::<u32>().write_volatile(u32::MAX) };
        venus::set_reply_stream(self.reply.resource, self.reply.len as u64).append(&mut self.pending, false);
        Ok(())
    }

    /// Envia tudo e devolve a resposta.
    pub fn receive(&mut self) -> Result<&[u8], Lost> {
        self.flush()?;
        // SAFETY: o hospedeiro só escreve na área durante um envio, e ele terminou.
        Ok(unsafe { core::slice::from_raw_parts(self.reply.ptr(), self.reply.len) })
    }

    /// Acrescenta um comando escrito à mão.
    pub fn push(&mut self, c: venus::Command, reply: bool) {
        c.append(&mut self.pending, reply);
    }

    pub unsafe fn ask(&mut self, c: &Command, args: &[u64]) -> Result<u64, Lost> {
        // SAFETY: garantido por quem chama.
        unsafe {
            self.expect_reply(codec::reply_bytes(c, args))?;
            codec::request(c, args, true, &Ids, &mut self.pending);
            codec::answer(c, args, self.receive()?).map_err(|_| {
                self.lost = true;
                Lost
            })
        }
    }
}

/// Executa um comando e espera o resultado.
pub unsafe fn ask(c: &Command, args: &[u64]) -> u64 {
    // SAFETY: garantido por quem chama.
    unsafe {
        let r = with(|s| s.as_mut().map_or(Err(Lost), |s| s.ask(c, args)));
        if c.returns != 4 {
            return r.unwrap_or(0);
        }
        let r = r.unwrap_or(result::DEVICE_LOST as u64);
        if r as i32 != result::SUCCESS {
            codec::forget(c, args);
        }
        r
    }
}

/// Executa um comando que não responde, talvez só junto com o próximo que responda.
pub unsafe fn send(c: &Command, args: &[u64]) {
    let mut out = Vec::new();
    // SAFETY: garantido por quem chama.
    unsafe { codec::request(c, args, false, &Ids, &mut out) };
    with(|s| s.iter_mut().for_each(|s| s.append(&out)));
}
