//! Som, sem tocar o hardware: por onde ele passa dentro de um codec HD Audio e como o de
//! vários programas vira um só.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod codec;
mod mixer;

pub use codec::{Codec, ask, power_on, prepare, widgets};
pub use mixer::{MAX_VOLUME, Mixer};

/// Amostras por segundo, em cada um dos dois canais. É o que todo codec aceita.
pub use abi::sound::{Frame, RATE};
