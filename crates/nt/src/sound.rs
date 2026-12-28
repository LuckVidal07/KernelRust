//! Som, usado pela nossa `winmm` e pela lista de aparelhos de som.

use crate::syscall::{Args, Res, code};
use abi::Services;
use abi::sound::{Control, Frame, SoundError};
use ntabi::{sound as s, status};

fn refusal(e: SoundError) -> u32 {
    match e {
        SoundError::Unsupported => status::NO_SUCH_DEVICE,
        SoundError::Invalid => status::INVALID_PARAMETER,
        SoundError::Limit => status::QUOTA_EXCEEDED,
        SoundError::NoMemory => status::NO_MEMORY,
    }
}

pub fn call(a: &Args, sys: &mut dyn Services) -> Res {
    let (op, x, y, z) = (a.0.r10 as u32, a.0.rdx, a.0.r8, a.0.r9);
    let queue = x as u32;
    match op {
        s::OPEN => {
            // Confere o destino antes de criar algo que o programa não saberia fechar.
            sys.memory().write(y, &[0; 4]).map_err(code)?;
            let size = usize::try_from(x).map_err(|_| status::INVALID_PARAMETER)?;
            let id = sys.sound().open(size).map_err(refusal)?;
            sys.memory().write(y, &id.to_le_bytes()).map_err(code)
        }
        s::CLOSE => sys.sound().close(queue).map_err(refusal),
        s::WRITE => {
            let count = (x >> 32) as u32;
            if count > s::MAX_WRITE {
                return Err(status::INVALID_PARAMETER);
            }
            sys.memory().write(z, &[0; 4]).map_err(code)?;
            let mut raw = alloc::vec![[0; 4]; count as usize];
            sys.memory().read(y, raw.as_flattened_mut()).map_err(code)?;
            let sample = |[a, b, c, d]: [u8; 4]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])];
            let frames: alloc::vec::Vec<Frame> = raw.into_iter().map(sample).collect();
            let done = sys.sound().write(queue, &frames).map_err(refusal)? as u32;
            sys.memory().write(z, &done.to_le_bytes()).map_err(code)
        }
        s::STATE => {
            let q = sys.sound().state(queue).map_err(refusal)?;
            let words = [q.waiting.into(), q.played].map(u64::to_le_bytes);
            sys.memory().write(y, words.as_flattened()).map_err(code)
        }
        s::CONTROL => {
            let control = match y {
                s::PLAY => Control::Play,
                s::PAUSE => Control::Pause,
                s::CLEAR => Control::Clear,
                s::VOLUME => {
                    let half = |v: u64| u16::try_from(v & 0xffff_ffff).map_err(|_| status::INVALID_PARAMETER);
                    Control::Volume(half(z)?, half(z >> 32)?)
                }
                _ => return Err(status::INVALID_PARAMETER),
            };
            sys.sound().control(queue, control).map_err(refusal)
        }
        _ => Err(status::INVALID_PARAMETER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syscall::tests::{AREA, go, setup, val};
    use abi::Memory;
    use ntabi::Call;

    #[test]
    fn checks_every_argument() {
        let (mut p, mut sys) = setup();
        let mut call = |sys: &mut _, op: u32, a: [u64; 3]| go(&mut p, sys, Call::Sound, &[op.into(), a[0], a[1], a[2]]);
        assert_eq!(call(&mut sys, s::OPEN, [100, 0, 0]), status::ACCESS_VIOLATION);
        assert_eq!(call(&mut sys, s::OPEN, [5, AREA, 0]), status::INVALID_PARAMETER);
        assert_eq!((call(&mut sys, s::OPEN, [100, AREA, 0]), val(&mut sys, 0) as u32), (0, 3));
        sys.write(AREA + 16, &[1, 0, 0xff, 0xff, 2, 0, 3, 0]).unwrap();
        assert_eq!((call(&mut sys, s::WRITE, [2 << 32 | 3, AREA + 16, AREA]), val(&mut sys, 0) as u32), (0, 2));
        assert_eq!(sys.windows.last().unwrap(), "[[1, -1], [2, 3]]");
        assert_eq!(call(&mut sys, s::WRITE, [2 << 32 | 4, AREA + 16, AREA]), status::INVALID_PARAMETER);
        assert_eq!(call(&mut sys, s::WRITE, [2 << 32 | 3, 0, AREA]), status::ACCESS_VIOLATION);
        assert_eq!(call(&mut sys, s::WRITE, [u64::MAX, AREA, AREA]), status::INVALID_PARAMETER);
        assert_eq!(call(&mut sys, s::STATE, [3, AREA, 0]), 0);
        assert_eq!((val(&mut sys, 0), val(&mut sys, 8)), (7, 1 << 40));
        assert_eq!(call(&mut sys, s::CONTROL, [3, s::VOLUME, 256 << 32 | 10]), 0);
        assert_eq!(sys.windows.last().unwrap(), "Volume(10, 256)");
        assert_eq!(call(&mut sys, s::CONTROL, [3, s::VOLUME, 1 << 20]), status::INVALID_PARAMETER);
        assert_eq!(call(&mut sys, s::CONTROL, [3, 9, 0]), status::INVALID_PARAMETER);
        assert_eq!((call(&mut sys, s::CLOSE, [3, 0, 0]), call(&mut sys, 9, [0; 3])), (0, status::INVALID_PARAMETER));
    }
}
