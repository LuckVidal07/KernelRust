//! Os controles de jogo ligados, na ordem em que chegaram. Quem os lê é o driver USB, dentro
//! da interrupção do relógio.

use crate::arch::timer;
use crate::sync::Lock;
use abi::window::PadState;
use base::pad::{PADS, Pad};

static ALL: Lock<[Option<PadState>; PADS]> = Lock::new([None; PADS]);

/// Guarda um lugar para um controle novo. `None` se já há controles demais.
pub fn open(vendor: u16, product: u16) -> Option<usize> {
    let mut all = ALL.lock();
    let i = all.iter().position(Option::is_none)?;
    all[i] = Some(PadState { vendor, product, ..PadState::default() });
    Some(i)
}

pub fn close(i: usize) {
    ALL.lock()[i] = None;
}

/// Troca o estado de um controle pelo que `f` fizer dele, se ela entender o relatório.
pub fn update(i: usize, f: impl FnOnce(&Pad) -> Option<Pad>) {
    if let Some(s) = &mut ALL.lock()[i]
        && let Some(new) = f(&s.pad)
        && new != s.pad
    {
        s.pad = new;
        s.changes = s.changes.wrapping_add(1);
        s.time = timer::uptime_ns() / 1000;
    }
}

/// Os controles, para um programa. Sem o teclado, ele só sabe quais existem: ninguém joga em
/// uma janela que não está usando.
pub fn view(focused: bool) -> [Option<PadState>; PADS] {
    ALL.lock().map(|s| s.map(|s| if focused { s } else { PadState { pad: Pad::default(), ..s } }))
}
