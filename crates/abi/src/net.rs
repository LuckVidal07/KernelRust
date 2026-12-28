//! Rede, como as duas camadas a veem. Nada aqui espera: o que ainda não pode ser feito
//! devolve `Again` ou `InProgress`, e a camada tenta de novo depois de `Common::notify`.

use alloc::vec::Vec;
pub use core::net::{IpAddr, SocketAddr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SocketId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    /// Nada para ler, ou sem espaço para escrever, por enquanto.
    Again,
    /// A conexão começou agora.
    InProgress,
    /// A conexão já estava em andamento.
    Already,
    Connected,
    NotConnected,
    Refused,
    Reset,
    TimedOut,
    /// Não há caminho até o endereço.
    Unreachable,
    /// O programa não tem permissão para usar a rede.
    Denied,
    /// Porta em uso.
    InUse,
    /// O endereço não é deste computador.
    NotLocal,
    /// Família de endereço diferente da do soquete.
    WrongFamily,
    Invalid,
    /// Não vale para este tipo de soquete.
    Unsupported,
    /// Quem recebe foi embora, ou este lado já encerrou o envio.
    Closed,
    TooLong,
    NoDestination,
    NoMemory,
    /// O nome não existe.
    NoName,
}

/// Situação de um soquete para quem espera por ele.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Uma leitura, ou um `accept`, terminaria na hora, mesmo que com erro.
    pub read: bool,
    pub write: bool,
    /// O outro lado não vai mais enviar.
    pub ended: bool,
    /// Nenhum dos dois lados vai mais enviar, ou nunca houve conexão.
    pub closed: bool,
    /// Erro ainda não contado ao programa.
    pub error: Option<NetError>,
    pub connected: bool,
    pub listening: bool,
    /// Bytes que podem ser lidos agora.
    pub waiting: usize,
    /// Muda a cada acontecimento.
    pub changes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub len: usize,
    /// Tamanho da mensagem inteira, que pode não ter cabido.
    pub full: usize,
    pub from: Option<SocketAddr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Envia sem esperar para juntar escritas pequenas.
    NoDelay,
    KeepAlive,
    Broadcast,
    /// Aceita uma porta de que outro soquete acabou de sair.
    Reuse,
    /// Um soquete IPv6 não atende IPv4.
    OnlyV6,
}

/// Para onde não há rede nenhuma.
pub struct Offline;

impl Network for Offline {
    fn open(&mut self, _: bool, _: bool) -> Result<SocketId, NetError> {
        Err(NetError::Denied)
    }
    fn close(&mut self, _: SocketId) {}
    fn bind(&mut self, _: SocketId, _: SocketAddr) -> Result<(), NetError> {
        Err(NetError::Denied)
    }
    fn listen(&mut self, _: SocketId, _: usize) -> Result<(), NetError> {
        Err(NetError::Denied)
    }
    fn accept(&mut self, _: SocketId) -> Result<(SocketId, SocketAddr), NetError> {
        Err(NetError::Denied)
    }
    fn connect(&mut self, _: SocketId, _: Option<SocketAddr>) -> Result<(), NetError> {
        Err(NetError::Denied)
    }
    fn send(&mut self, _: SocketId, _: &[u8], _: Option<SocketAddr>) -> Result<usize, NetError> {
        Err(NetError::Denied)
    }
    fn receive(&mut self, _: SocketId, _: &mut [u8], _: bool) -> Result<Received, NetError> {
        Err(NetError::Denied)
    }
    fn shutdown(&mut self, _: SocketId, _: bool, _: bool) -> Result<(), NetError> {
        Err(NetError::Denied)
    }
    fn replace(&mut self, _: SocketId, _: SocketId) {}
    fn status(&mut self, _: SocketId) -> Status {
        Status::default()
    }
    fn local(&mut self, _: SocketId) -> Option<SocketAddr> {
        None
    }
    fn peer(&mut self, _: SocketId) -> Option<SocketAddr> {
        None
    }
    fn take_error(&mut self, _: SocketId) -> Option<NetError> {
        None
    }
    fn setting(&mut self, _: SocketId, _: Setting) -> bool {
        false
    }
    fn set(&mut self, _: SocketId, _: Setting, _: bool) {}
    fn resolve(&mut self, _: &str, _: bool) -> Result<Vec<IpAddr>, NetError> {
        Err(NetError::Denied)
    }
}

pub trait Network {
    /// Soquete novo: de fluxo (TCP) ou de mensagens (UDP).
    fn open(&mut self, stream: bool, v6: bool) -> Result<SocketId, NetError>;
    fn close(&mut self, id: SocketId);
    /// Porta zero: o sistema escolhe.
    fn bind(&mut self, id: SocketId, at: SocketAddr) -> Result<(), NetError>;
    fn listen(&mut self, id: SocketId, backlog: usize) -> Result<(), NetError>;
    fn accept(&mut self, id: SocketId) -> Result<(SocketId, SocketAddr), NetError>;
    /// Chamada de novo, diz como está a conexão que começou antes. `None`, só para
    /// mensagens, esquece o destino.
    fn connect(&mut self, id: SocketId, to: Option<SocketAddr>) -> Result<(), NetError>;
    fn send(&mut self, id: SocketId, data: &[u8], to: Option<SocketAddr>) -> Result<usize, NetError>;
    /// `keep`: deixa os dados para a próxima leitura.
    fn receive(&mut self, id: SocketId, buf: &mut [u8], keep: bool) -> Result<Received, NetError>;
    /// `id` passa a ser a conexão que `new` era.
    fn replace(&mut self, id: SocketId, new: SocketId);
    fn shutdown(&mut self, id: SocketId, read: bool, write: bool) -> Result<(), NetError>;
    fn status(&mut self, id: SocketId) -> Status;
    fn local(&mut self, id: SocketId) -> Option<SocketAddr>;
    fn peer(&mut self, id: SocketId) -> Option<SocketAddr>;
    /// Erro que ainda não foi contado a ninguém, que passa a ter sido.
    fn take_error(&mut self, id: SocketId) -> Option<NetError>;
    fn setting(&mut self, id: SocketId, what: Setting) -> bool;
    fn set(&mut self, id: SocketId, what: Setting, on: bool);
    /// Endereços de um nome. `Again` enquanto a resposta não chega.
    fn resolve(&mut self, name: &str, v6: bool) -> Result<Vec<IpAddr>, NetError>;
}
