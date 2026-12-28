//! Acesso de um programa ao Vulkan da placa de vídeo.

use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// O programa não tem a permissão de vídeo.
    Denied,
    /// Não há placa, ou ela não oferece Vulkan.
    Unsupported,
    /// O programa não abriu a placa, já a abriu, ou pediu algo sem sentido.
    Invalid,
    /// Programas, áreas ou bytes demais.
    Limit,
    NoMemory,
    /// O hospedeiro recusou o pedido.
    Refused,
    /// O contexto parou de responder e não pode mais ser usado, só fechado.
    Lost,
}

/// Memória do hospedeiro que aparece no espaço do programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shared {
    pub addr: u64,
    /// Número com que os comandos do Vulkan se referem a ela.
    pub resource: u32,
}

/// Cada processo tem no máximo um contexto, invisível aos outros. O kernel não interpreta
/// os comandos: quem os confere é o hospedeiro, dentro do contexto do programa.
pub trait Video {
    fn open(&mut self) -> Result<(), VideoError>;
    /// Desfaz o contexto e retira do programa todas as áreas dele.
    fn close(&mut self) -> Result<(), VideoError>;
    /// Envia comandos do protocolo Venus e espera o hospedeiro lê-los.
    fn submit(&mut self, commands: Vec<u8>) -> Result<(), VideoError>;
    /// Mapeia uma área nova e zerada, se `memory` for zero, ou a memória do Vulkan com esse
    /// identificador no contexto do programa.
    fn share(&mut self, memory: u64, size: u64) -> Result<Shared, VideoError>;
    fn unshare(&mut self, addr: u64) -> Result<(), VideoError>;
}

/// Maior envio de comandos.
pub const MAX_SUBMIT: usize = 64 << 10;
