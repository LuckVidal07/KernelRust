//! Som, do ponto de vista de um programa: filas de amostras que o kernel mistura e toca.
//! Gravar não existe: nenhum programa ouve o microfone nem os outros programas.

/// Uma amostra de cada canal: esquerdo e direito.
pub type Frame = [i16; 2];
/// Amostras por segundo. Quem tem outra frequência converte antes.
pub const RATE: u32 = 48_000;
/// Maior fila: dois segundos.
pub const MAX_QUEUE: usize = 2 * RATE as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundError {
    /// Não há placa de som com saída.
    Unsupported,
    /// Fila inexistente ou de outro programa, ou pedido sem sentido.
    Invalid,
    /// Filas demais.
    Limit,
    NoMemory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    /// Amostras que ainda esperam na fila.
    pub waiting: u32,
    /// Quantas a placa já tocou, desde a criação da fila.
    pub played: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Play,
    Pause,
    /// Esquece o que ainda não tocou.
    Clear,
    /// De 0 a 256 em cada canal.
    Volume(u16, u16),
}

/// As filas pertencem ao processo, e terminam com ele.
pub trait Sound {
    /// Cria uma fila parada, com lugar para `size` amostras.
    fn open(&mut self, size: usize) -> Result<u32, SoundError>;
    fn close(&mut self, queue: u32) -> Result<(), SoundError>;
    /// Acrescenta o que couber e devolve quanto foi.
    fn write(&mut self, queue: u32, frames: &[Frame]) -> Result<usize, SoundError>;
    fn state(&mut self, queue: u32) -> Result<Queue, SoundError>;
    fn control(&mut self, queue: u32, control: Control) -> Result<(), SoundError>;
}
