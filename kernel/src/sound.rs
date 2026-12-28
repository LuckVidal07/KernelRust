//! O som do computador: junta o dos programas e entrega à placa.
//!
//! Anda no relógio do primeiro núcleo, a cada 10 ms. Os programas só tocam; não há como
//! gravar, nem como ouvir os outros.

use crate::hda::Card;
use crate::sync::Lock;
use abi::sound::{Control, Frame, Queue, SoundError};
use core::sync::atomic::{AtomicBool, Ordering};
use som::Mixer;

static MIXER: Lock<Mixer> = Lock::new(Mixer::new());
static CARD: Lock<Option<Card>> = Lock::new(None);
static PRESENT: AtomicBool = AtomicBool::new(false);

type Res<T> = Result<T, SoundError>;

/// Procura a placa. `false` se não houver som neste computador.
pub fn init() -> bool {
    let card = Card::find();
    let found = card.is_some();
    *CARD.lock() = card;
    PRESENT.store(found, Ordering::Release);
    found
}

pub fn present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

/// Chamado a cada tique.
pub fn refill() {
    if let Some(card) = CARD.lock().as_mut() {
        card.refill(|at, part| MIXER.lock().mix(at, part));
    }
}

/// Volume geral, até 100, e se está mudo.
pub fn volume() -> (u8, bool) {
    MIXER.lock().volume()
}

pub fn set_volume(volume: u8, muted: bool) {
    MIXER.lock().set_volume(volume, muted);
}

pub fn end_process(pid: u32) {
    MIXER.lock().end_process(pid);
}

/// Um processo, visto pelo som.
pub struct View(pub u32);

impl View {
    pub fn open(&self, size: usize) -> Res<u32> {
        if !present() {
            return Err(SoundError::Unsupported);
        }
        MIXER.lock().open(self.0, size)
    }
    pub fn close(&self, queue: u32) -> Res<()> {
        MIXER.lock().close(self.0, queue)
    }
    pub fn write(&self, queue: u32, frames: &[Frame]) -> Res<usize> {
        MIXER.lock().write(self.0, queue, frames)
    }
    pub fn state(&self, queue: u32) -> Res<Queue> {
        let now = CARD.lock().as_ref().map_or(0, Card::played);
        MIXER.lock().state(self.0, queue, now)
    }
    pub fn control(&self, queue: u32, control: Control) -> Res<()> {
        MIXER.lock().control(self.0, queue, control)
    }
}
