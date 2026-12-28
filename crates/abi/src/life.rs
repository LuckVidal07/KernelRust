//! Processos vistos de fora: quem os criou, como terminaram e o que lhes foi enviado.

use crate::Personality;
use crate::io::Open;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};

const RUNNING: i64 = i64::MIN;

/// Existe enquanto alguém se interessar pelo processo, mesmo depois do fim dele.
pub struct Life {
    pub pid: u32,
    code: AtomicI64,
    /// Processo que o criou; zero se foi o console ou se ele já terminou.
    pub parent: AtomicU32,
    /// Grupo e sessão, usados pelos interpretadores de comandos do Linux.
    pub group: AtomicU32,
    pub session: AtomicU32,
    /// Sinal que o encerrou; zero se saiu sozinho.
    pub killed_by: AtomicU32,
    /// Sinais enviados e ainda não vistos: o sinal N é o bit N-1.
    pub signals: AtomicU64,
    /// A camada precisa olhar os sinais antes da próxima volta ao programa.
    pub attention: AtomicBool,
    /// Já não usa a memória de quem o criou (`vfork`).
    pub independent: AtomicBool,
    /// Pode usar a placa de vídeo. Negado ao nascer e nunca herdado.
    pub video: AtomicBool,
    /// Instante do próximo SIGALRM e intervalo entre os seguintes, em `uptime_ns`; zero
    /// se não houver.
    pub alarm: [AtomicU64; 2],
}

/// O sinal encerra um processo que não o trata?
pub const fn lethal(signal: u32) -> bool {
    // CHLD, CONT, URG e WINCH são ignorados. STOP, TSTP, TTIN e TTOU deveriam parar o
    // processo, o que ainda não existe.
    !matches!(signal, 17..=23 | 28)
}

impl Life {
    pub fn new(pid: u32, parent: Option<&Self>) -> Arc<Self> {
        let from = |f: fn(&Self) -> &AtomicU32| parent.map_or(pid, |p| f(p).load(Relaxed));
        Arc::new(Self {
            pid,
            code: AtomicI64::new(RUNNING),
            parent: AtomicU32::new(parent.map_or(0, |p| p.pid)),
            group: AtomicU32::new(from(|p| &p.group)),
            session: AtomicU32::new(from(|p| &p.session)),
            killed_by: AtomicU32::new(0),
            signals: AtomicU64::new(0),
            attention: AtomicBool::new(false),
            independent: AtomicBool::new(false),
            video: AtomicBool::new(false),
            alarm: [const { AtomicU64::new(0) }; 2],
        })
    }
    /// Código de saída, se já terminou.
    pub fn code(&self) -> Option<i32> {
        let code = self.code.load(Relaxed);
        (code != RUNNING).then_some(code as i32)
    }
    pub fn end(&self, code: i32) {
        self.code.store(code.into(), Relaxed);
        self.independent.store(true, Relaxed);
    }
    /// Deixa um sinal para a camada Linux entregar.
    pub fn raise(&self, signal: u32) {
        self.signals.fetch_or(1 << (signal - 1), Relaxed);
        self.attention.store(true, Relaxed);
    }
}

/// Pedido para executar um programa. A camada que o recebe retira o que usar; o que
/// sobrar continua sendo de quem pediu, que deve fechá-lo.
pub struct Launch {
    /// Caminho interno do executável.
    pub program: String,
    pub args: Vec<Vec<u8>>,
    /// Linha de comando exata, quando quem pede é um programa Windows.
    pub line: Option<Vec<u16>>,
    /// Variáveis no formato `NOME=valor`; `None` para as padrão.
    pub env: Option<Vec<Vec<u8>>>,
    /// Quem pediu.
    pub from: Personality,
    pub cwd: String,
    /// Entrada, saída e saída de erros.
    pub streams: [Option<Arc<Open>>; 3],
    /// Estado que a camada de quem pede quer passar a um programa da mesma camada.
    pub own: Option<Box<dyn Any + Send>>,
    /// Começa parado, até alguém acordar a primeira thread.
    pub suspended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchError {
    NotFound,
    /// Não é um programa conhecido.
    Format,
    NoMemory,
    /// Processos demais.
    Limit,
    Disk,
    Load(crate::LoadError),
}
