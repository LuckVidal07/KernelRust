//! O misturador: uma fila por som em andamento, somadas quando a placa precisa de mais.

use abi::sound::{Control, Frame, MAX_QUEUE, Queue, SoundError};
use alloc::collections::VecDeque;
use alloc::vec::Vec;

const MAX_QUEUES: usize = 64;
const MAX_PER_PROCESS: usize = 16;
pub const MAX_VOLUME: u8 = 100;

type Res<T> = Result<T, SoundError>;

struct Stream {
    id: u32,
    process: u32,
    waiting: VecDeque<Frame>,
    size: usize,
    /// Amostras que já saíram da fila para a placa.
    taken: u64,
    /// Onde a última delas ficou, na conta de amostras da placa.
    end: u64,
    playing: bool,
    volume: [u16; 2],
}

pub struct Mixer {
    streams: Vec<Stream>,
    last_id: u32,
    volume: u8,
    muted: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    pub const fn new() -> Self {
        Self { streams: Vec::new(), last_id: 0, volume: 70, muted: false }
    }

    fn own(&mut self, process: u32, id: u32) -> Res<&mut Stream> {
        self.streams.iter_mut().find(|s| s.id == id && s.process == process).ok_or(SoundError::Invalid)
    }

    pub fn open(&mut self, process: u32, size: usize) -> Res<u32> {
        if !(1..=MAX_QUEUE).contains(&size) {
            return Err(SoundError::Invalid);
        }
        let mine = self.streams.iter().filter(|s| s.process == process).count();
        if mine >= MAX_PER_PROCESS || self.streams.len() >= MAX_QUEUES {
            return Err(SoundError::Limit);
        }
        let mut waiting = VecDeque::new();
        // Toda a memória de uma vez: a mistura acontece em uma interrupção, que não aloca.
        waiting.try_reserve_exact(size).map_err(|_| SoundError::NoMemory)?;
        self.streams.try_reserve(1).map_err(|_| SoundError::NoMemory)?;
        self.last_id = self.last_id.checked_add(1).ok_or(SoundError::Limit)?;
        let id = self.last_id;
        self.streams.push(Stream { id, process, waiting, size, taken: 0, end: 0, playing: false, volume: [256; 2] });
        Ok(id)
    }

    pub fn close(&mut self, process: u32, id: u32) -> Res<()> {
        self.own(process, id)?;
        self.streams.retain(|s| s.id != id);
        Ok(())
    }

    pub fn end_process(&mut self, process: u32) {
        self.streams.retain(|s| s.process != process);
    }

    pub fn write(&mut self, process: u32, id: u32, frames: &[Frame]) -> Res<usize> {
        let s = self.own(process, id)?;
        let n = frames.len().min(s.size - s.waiting.len());
        s.waiting.extend(&frames[..n]);
        Ok(n)
    }

    /// `now`: quantas amostras a placa já tocou, na mesma conta de `mix`.
    pub fn state(&mut self, process: u32, id: u32, now: u64) -> Res<Queue> {
        let s = self.own(process, id)?;
        Ok(Queue { waiting: s.waiting.len() as u32, played: s.taken.saturating_sub(s.end.saturating_sub(now)) })
    }

    pub fn control(&mut self, process: u32, id: u32, control: Control) -> Res<()> {
        let s = self.own(process, id)?;
        match control {
            Control::Play => s.playing = true,
            Control::Pause => s.playing = false,
            Control::Clear => s.waiting.clear(),
            Control::Volume(left, right) if left.max(right) <= 256 => s.volume = [left, right],
            Control::Volume(..) => return Err(SoundError::Invalid),
        }
        Ok(())
    }

    /// Volume geral, de 0 a `MAX_VOLUME`, e se está mudo.
    pub fn volume(&self) -> (u8, bool) {
        (self.volume, self.muted)
    }
    pub fn set_volume(&mut self, volume: u8, muted: bool) {
        (self.volume, self.muted) = (volume.min(MAX_VOLUME), muted);
    }

    /// Algum programa está tocando?
    pub fn active(&self) -> bool {
        self.streams.iter().any(|s| s.playing && !s.waiting.is_empty())
    }

    /// Preenche `out` com a soma de tudo que está tocando; silêncio, se nada estiver. `at` é
    /// a posição da primeira amostra na conta da placa.
    pub fn mix(&mut self, mut at: u64, out: &mut [Frame]) {
        // O ouvido percebe proporções: o quadrado dá passos parecidos em toda a escala.
        let level = if self.muted { 0 } else { u32::from(self.volume).pow(2) * 256 / u32::from(MAX_VOLUME).pow(2) };
        const PART: usize = 256;
        for out in out.chunks_mut(PART) {
            let mut sum = [[0i32; 2]; PART];
            for s in self.streams.iter_mut().filter(|s| s.playing) {
                let n = s.waiting.len().min(out.len());
                for (sum, frame) in sum.iter_mut().zip(s.waiting.drain(..n)) {
                    for c in 0..2 {
                        sum[c] += i32::from(frame[c]) * i32::from(s.volume[c]) / 256;
                    }
                }
                s.taken += n as u64;
                if n > 0 {
                    s.end = at + n as u64;
                }
            }
            at += out.len() as u64;
            for (out, sum) in out.iter_mut().zip(&sum) {
                // Alto demais, corta: dar a volta viraria um estalo.
                *out = sum.map(|v| (i64::from(v) * i64::from(level) / 256).clamp(-32768, 32767) as i16);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Mixer {
        let mut m = Mixer::new();
        m.set_volume(100, false);
        m
    }

    #[test]
    fn adds_programs_and_clips() {
        let mut m = full();
        let (a, b) = (m.open(1, 1000).unwrap(), m.open(2, 1000).unwrap());
        m.write(1, a, &[[100, -100]; 600]).unwrap();
        m.write(2, b, &[[20, 32760]; 300]).unwrap();
        let mut out = [[9; 2]; 700];
        m.mix(0, &mut out);
        assert_eq!(out, [[0; 2]; 700], "parados, não tocam");
        m.control(1, a, Control::Play).unwrap();
        m.control(2, b, Control::Play).unwrap();
        m.control(2, b, Control::Volume(256, 128)).unwrap();
        m.mix(700, &mut out);
        assert_eq!(
            (out[0], out[299], out[300], out[599], out[600]),
            ([120, 16280], [120, 16280], [100, -100], [100, -100], [0; 2])
        );
        // Tocou 600 a partir da posição 700, e depois só silêncio.
        for (now, played) in [(700, 0), (1200, 500), (1300, 600), (1400, 600)] {
            assert_eq!(m.state(1, a, now), Ok(Queue { waiting: 0, played }));
        }
        for (p, q) in [(1, a), (2, b)] {
            m.control(p, q, Control::Volume(256, 256)).unwrap();
            m.write(p, q, &[[30000, -30000]]).unwrap();
        }
        m.mix(1400, &mut out[..1]);
        assert_eq!(out[0], [32767, -32768]);
    }

    #[test]
    fn keeps_programs_apart_and_within_limits() {
        let mut m = full();
        let a = m.open(1, 10).unwrap();
        assert_eq!(m.write(2, a, &[[0; 2]]), Err(SoundError::Invalid));
        assert_eq!(m.close(2, a), Err(SoundError::Invalid));
        assert_eq!(m.write(1, a, &[[0; 2]; 15]), Ok(10));
        assert_eq!(m.write(1, a, &[[0; 2]; 15]), Ok(0));
        m.control(1, a, Control::Clear).unwrap();
        assert_eq!(m.state(1, a, 0).unwrap().waiting, 0);
        assert_eq!((m.open(1, 0), m.open(1, MAX_QUEUE + 1)), (Err(SoundError::Invalid), Err(SoundError::Invalid)));
        while m.open(1, 1).is_ok() {}
        assert_eq!(m.streams.len(), MAX_PER_PROCESS);
        assert!(m.open(2, 1).is_ok());
        m.end_process(1);
        assert_eq!(m.streams.len(), 1);
    }

    #[test]
    fn general_volume() {
        let mut m = Mixer::new();
        let a = m.open(1, 10).unwrap();
        m.control(1, a, Control::Play).unwrap();
        let mut tone = |volume, muted| {
            m.set_volume(volume, muted);
            m.write(1, a, &[[10000; 2]]).unwrap();
            let mut out = [[0; 2]];
            m.mix(0, &mut out);
            out[0][0]
        };
        assert_eq!((tone(100, false), tone(50, false), tone(0, false), tone(100, true)), (10000, 2500, 0, 0));
    }
}
