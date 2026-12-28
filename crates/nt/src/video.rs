//! Acesso à placa de vídeo, usado pela `vulkan-1.dll`.

use crate::syscall::{Args, Res, code};
use abi::{MAX_SUBMIT, Services, VideoError};
use ntabi::{status, video};

fn refusal(e: VideoError) -> u32 {
    match e {
        VideoError::Denied => status::ACCESS_DENIED,
        VideoError::Unsupported => status::NO_SUCH_DEVICE,
        VideoError::Invalid => status::INVALID_PARAMETER,
        VideoError::Limit => status::QUOTA_EXCEEDED,
        VideoError::NoMemory => status::NO_MEMORY,
        VideoError::Refused => status::IO_DEVICE_ERROR,
        VideoError::Lost => status::DEVICE_REMOVED,
    }
}

pub fn call(a: &Args, sys: &mut dyn Services) -> Res {
    let r = a.0;
    match r.r10 as u32 {
        video::OPEN => sys.video().open(),
        video::CLOSE => sys.video().close(),
        video::SUBMIT => {
            let len = usize::try_from(r.r8).ok().filter(|l| (1..=MAX_SUBMIT).contains(l));
            let mut commands = alloc::vec![0; len.ok_or(status::INVALID_PARAMETER)?];
            sys.memory().read(r.rdx, &mut commands).map_err(code)?;
            sys.video().submit(commands)
        }
        video::SHARE => {
            // Confere o destino antes de criar algo que o programa não saberia fechar.
            sys.memory().write(r.r9, &[0; 16]).map_err(code)?;
            let shared = sys.video().share(r.rdx, r.r8).map_err(refusal)?;
            let words = [shared.addr, shared.resource.into()].map(u64::to_le_bytes);
            return sys.memory().write(r.r9, words.as_flattened()).map_err(code);
        }
        video::UNSHARE => sys.video().unshare(r.rdx),
        _ => Err(VideoError::Invalid),
    }
    .map_err(refusal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syscall::tests::{AREA, go, setup, val};
    use abi::Memory;
    use base::layout::PAGE;
    use ntabi::Call;

    #[test]
    fn checks_permission_and_arguments() {
        let (mut p, mut s) = setup();
        let mut video = |s: &mut _, op: u32, a: [u64; 3]| go(&mut p, s, Call::Video, &[op.into(), a[0], a[1], a[2]]);
        assert_eq!(video(&mut s, video::OPEN, [0; 3]), status::ACCESS_DENIED);
        assert_eq!(video(&mut s, video::SUBMIT, [AREA, 8, 0]), status::INVALID_PARAMETER);
        s.may_use_video = true;
        assert_eq!(video(&mut s, video::OPEN, [0; 3]), 0);
        assert_eq!(video(&mut s, video::OPEN, [0; 3]), status::INVALID_PARAMETER);
        s.write(AREA, b"comandos").unwrap();
        assert_eq!(video(&mut s, video::SUBMIT, [AREA, 8, 0]), 0);
        for len in [0, MAX_SUBMIT as u64 + 1, u64::MAX] {
            assert_eq!(video(&mut s, video::SUBMIT, [AREA, len, 0]), status::INVALID_PARAMETER);
        }
        assert_eq!(video(&mut s, video::SUBMIT, [0xffff_8000_0000_0000, 8, 0]), status::ACCESS_VIOLATION);
        assert_eq!(s.video, Some(vec![b"comandos".to_vec()]));
        assert_eq!(video(&mut s, video::SHARE, [0, 10, 0]), status::ACCESS_VIOLATION);
        assert_eq!(video(&mut s, video::SHARE, [0, 10, AREA + 64]), 0);
        let addr = val(&mut s, 64);
        assert_eq!(val(&mut s, 72), 5);
        assert!(s.write(addr + PAGE - 1, &[1]).is_ok());
        assert_eq!(video(&mut s, video::UNSHARE, [addr, 0, 0]), 0);
        assert_eq!(video(&mut s, 99, [0; 3]), status::INVALID_PARAMETER);
        assert_eq!((video(&mut s, video::CLOSE, [0; 3]), s.video), (0, None));
    }
}
