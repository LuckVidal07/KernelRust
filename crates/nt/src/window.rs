//! Janelas, usadas pela nossa `user32.dll`.

use crate::syscall::{Args, Res, code};
use abi::window::{Change, Event, Options, PadState, Pointer, Rect, Show, WindowError};
use abi::{Memory, Services};
use alloc::string::String;
use ntabi::{status, window as w};

fn refusal(e: WindowError) -> u32 {
    match e {
        WindowError::Unsupported => status::NO_SUCH_DEVICE,
        WindowError::Invalid => status::INVALID_PARAMETER,
        WindowError::Limit => status::QUOTA_EXCEEDED,
        WindowError::NoMemory => status::NO_MEMORY,
        WindowError::BadAddress => status::ACCESS_VIOLATION,
        WindowError::Denied => status::ACCESS_DENIED,
    }
}

fn words<const N: usize>(at: u64, mem: &mut dyn Memory) -> Result<[i32; N], u32> {
    let mut raw = [[0; 4]; N];
    mem.read(at, raw.as_flattened_mut()).map_err(code)?;
    Ok(raw.map(i32::from_le_bytes))
}
fn put(at: u64, values: &[i32], mem: &mut dyn Memory) -> Res {
    let bytes: alloc::vec::Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    mem.write(at, &bytes).map_err(code)
}
fn wide(low: i32, high: i32) -> u64 {
    u64::from(low as u32) | u64::from(high as u32) << 32
}
fn halves(v: u64) -> [i32; 2] {
    [v as i32, (v >> 32) as i32]
}
fn rect([x, y, w, h]: [i32; 4]) -> Rect {
    Rect { x, y, w, h }
}

fn title(at: u64, len: i32, mem: &mut dyn Memory) -> Result<String, u32> {
    text(at, usize::try_from(len).map_err(|_| status::INVALID_PARAMETER)?.min(w::MAX_TITLE), mem)
}
fn text(at: u64, len: usize, mem: &mut dyn Memory) -> Result<String, u32> {
    let mut raw = alloc::vec![0; len * 2];
    mem.read(at, &mut raw).map_err(code)?;
    let units = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    Ok(char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect())
}

fn show(n: i32) -> Result<Show, u32> {
    Ok(match n {
        w::HIDDEN => Show::Hidden,
        w::NORMAL => Show::Normal,
        w::MINIMIZED => Show::Minimized,
        w::MAXIMIZED => Show::Maximized,
        _ => return Err(status::INVALID_PARAMETER),
    })
}
fn show_number(s: Show) -> i32 {
    match s {
        Show::Hidden => w::HIDDEN,
        Show::Normal => w::NORMAL,
        Show::Minimized => w::MINIMIZED,
        Show::Maximized => w::MAXIMIZED,
    }
}

/// Um evento nos números de `ntabi::window`.
fn encode(window: u32, event: Event) -> [i32; w::EVENT] {
    let mut out = [0; w::EVENT];
    out[0] = window as i32;
    let (kind, values): (i32, &[i32]) = match event {
        Event::Close => (w::CLOSE, &[]),
        Event::Area(r) => (w::AREA, &[r.x, r.y, r.w, r.h]),
        Event::Show(s) => (w::SHOW, &[show_number(s)]),
        Event::Focus(f) => (w::FOCUS, &[f.into()]),
        Event::Key { code, down, repeat, ch, modifiers } => {
            (w::KEY, &[code.into(), down.into(), repeat.into(), ch.map_or(0, u32::from) as i32, modifiers.into()])
        }
        Event::Mouse { x, y, dx, dy, wheel, buttons, modifiers } => {
            (w::MOUSE, &[x, y, dx, dy, wheel, buttons.into(), modifiers.into()])
        }
        Event::Leave => (w::LEAVE, &[]),
        Event::Posted { message, a, b } => {
            let ([a0, a1], [b0, b1]) = (halves(a), halves(b));
            (w::POSTED, &[message as i32, a0, a1, b0, b1])
        }
    };
    out[1] = kind;
    out[2..2 + values.len()].copy_from_slice(values);
    out
}

pub fn call(a: &Args, sys: &mut dyn Services) -> Res {
    let (op, id, x, y) = (a.0.r10 as u32, a.0.rdx, a.0.r8, a.0.r9);
    let window = id as u32;
    let done = match op {
        w::DESK => {
            let d = sys.windows().desk().map_err(refusal)?;
            let values = [d.width, d.height, d.x, d.y, d.buttons.into(), d.modifiers.into(), d.focus as i32, d.work];
            return put(id, &values, sys.memory());
        }
        w::CREATE => {
            // Confere o destino antes de criar algo que o programa não saberia fechar.
            put(x, &[0], sys.memory())?;
            let [ax, ay, aw, ah, flags, state, t0, t1, len] = words(id, sys.memory())?;
            let options = Options {
                area: rect([ax, ay, aw, ah]),
                anywhere: flags & w::ANYWHERE != 0,
                frame: flags & w::FRAME != 0,
                resizable: flags & w::RESIZABLE != 0,
                above: flags & w::ABOVE != 0,
                passive: flags & w::PASSIVE != 0,
                activate: flags & w::ACTIVATE != 0,
                show: show(state)?,
                title: title(wide(t0, t1), len, sys.memory())?,
            };
            let new = sys.windows().create(options).map_err(refusal)?;
            return put(x, &[new as i32], sys.memory());
        }
        w::DESTROY => sys.windows().destroy(window),
        w::CHANGE => {
            let v: [i32; 4] = words(y, sys.memory())?;
            let change = match x as i32 {
                w::SET_AREA => Change::Area(rect(v)),
                w::SET_TITLE => Change::Title(title(wide(v[0], v[1]), v[2], sys.memory())?),
                w::SET_SHOW => Change::Show(show(v[0])?, v[1] != 0),
                w::SET_ACTIVE => Change::Activate,
                w::SET_STYLE => Change::Style(v[0] & w::FRAME != 0, v[0] & w::RESIZABLE != 0, v[0] & w::ABOVE != 0),
                w::SET_POINTER => Change::Pointer(Pointer::from_number(v[0] as u32)),
                w::SET_PLACE => Change::Warp(v[0], v[1]),
                _ => return Err(status::INVALID_PARAMETER),
            };
            sys.windows().change(window, change)
        }
        w::INFO => {
            let i = sys.windows().info(window).map_err(refusal)?;
            let (r, o) = (i.area, i.outer);
            let values = [r.x, r.y, r.w, r.h, o.x, o.y, o.w, o.h, show_number(i.show), i.focused.into()];
            return put(x, &values, sys.memory());
        }
        w::PRESENT => {
            let [ax, ay, aw, ah, p0, p1, stride] = words(x, sys.memory())?;
            let stride = u32::try_from(stride).map_err(|_| status::INVALID_PARAMETER)?;
            sys.windows().present(window, rect([ax, ay, aw, ah]), wide(p0, p1), stride)
        }
        w::NEXT => {
            put(id, &[0; w::EVENT], sys.memory())?;
            let (window, event) = sys.windows().next().ok_or(status::NO_MORE_FILES)?;
            return put(id, &encode(window, event), sys.memory());
        }
        w::POST => {
            let [window, message, a0, a1, b0, b1] = words(x, sys.memory())?;
            let event = Event::Posted { message: message as u32, a: wide(a0, a1), b: wide(b0, b1) };
            sys.windows().post(id as u32, window as u32, event)
        }
        w::OPEN => {
            let [l0, l1, line, f0, f1, folder] = words(id, sys.memory())?;
            let mut read = |at, len| {
                let len = usize::try_from(len).ok().filter(|&n| n <= w::MAX_LINE).ok_or(status::INVALID_PARAMETER)?;
                text(at, len, sys.memory())
            };
            let (line, folder) = (read(wide(l0, l1), line)?, read(wide(f0, f1), folder)?);
            sys.windows().open(line, folder)
        }
        w::PADS => {
            let pads = sys.windows().pads().map(|p| p.map_or([0; w::PAD], |p| encode_pad(&p)));
            return put(id, pads.as_flattened(), sys.memory());
        }
        _ => return Err(status::INVALID_PARAMETER),
    };
    done.map_err(refusal)
}

fn encode_pad(p: &PadState) -> [i32; w::PAD] {
    let two = |a: u16, b: u16| (u32::from(a) | u32::from(b) << 16) as i32;
    let ([a, b], [lx, ly, rx, ry]) = (p.pad.triggers, p.pad.sticks.map(|s| s as u16));
    [
        1,
        two(p.vendor, p.product),
        two(p.pad.buttons, u16::from_le_bytes([a, b])),
        two(lx, ly),
        two(rx, ry),
        p.changes as i32,
        p.time as i32,
        (p.time >> 32) as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syscall::tests::{AREA, again, go, put as put64, run, setup};
    use abi::Outcome;
    use ntabi::Call;

    #[test]
    fn creates_changes_and_reads_events() {
        let (mut p, mut s) = setup();
        let text: alloc::vec::Vec<u8> = "Olá".encode_utf16().flat_map(u16::to_le_bytes).collect();
        s.write(AREA + 512, &text).unwrap();
        let flags = w::FRAME | w::ACTIVATE;
        put(AREA, &[1, 2, 30, 40, flags, w::NORMAL, (AREA + 512) as i32, 0, 3], &mut s).unwrap();
        let mut call = |s: &mut _, op: u32, a: [u64; 3]| go(&mut p, s, Call::Window, &[op.into(), a[0], a[1], a[2]]);
        assert_eq!(call(&mut s, w::CREATE, [AREA, 8, 0]), status::ACCESS_VIOLATION);
        assert!(s.windows.is_empty());
        assert_eq!(call(&mut s, w::CREATE, [AREA, AREA + 100, 0]), 0);
        assert!(s.windows[0].contains("w: 30, h: 40") && s.windows[0].contains("Olá"), "{:?}", s.windows);
        assert_eq!(words::<1>(AREA + 100, &mut s).unwrap(), [5]);
        put(AREA + 200, &[4, 0, 0, 0, 0x1234, 1, 9], &mut s).unwrap();
        assert_eq!(call(&mut s, w::CHANGE, [5, w::SET_POINTER as u64, AREA + 200]), 0);
        assert_eq!(call(&mut s, w::CHANGE, [6, w::SET_POINTER as u64, AREA + 200]), status::INVALID_PARAMETER);
        assert_eq!(call(&mut s, w::CHANGE, [5, 99, AREA + 200]), status::INVALID_PARAMETER);
        assert_eq!(call(&mut s, w::PRESENT, [5, AREA + 200, 0]), 0);
        assert_eq!(s.windows[1], "Pointer(Horizontal)");
        assert!(s.windows[2].ends_with("0x100001234 9"), "{}", s.windows[2]);
        // Recado de ida e volta, com valores de 64 bits.
        put(AREA + 200, &[5, 0x400, 1, 2, 3, -1], &mut s).unwrap();
        assert_eq!(call(&mut s, w::POST, [7, AREA + 200, 0]), 0);
        assert_eq!(call(&mut s, w::NEXT, [AREA + 300, 0, 0]), 0);
        assert_eq!(words(AREA + 300, &mut s).unwrap(), [5, w::POSTED, 0x400, 1, 2, 3, -1, 0, 0]);
        assert_eq!(call(&mut s, w::NEXT, [AREA + 300, 0, 0]), status::NO_MORE_FILES);
        assert_eq!(call(&mut s, 99, [0; 3]), status::INVALID_PARAMETER);
    }

    #[test]
    fn waiting_for_events() {
        let (mut p, mut s) = setup();
        let wait = [w::EVENTS, 0, 0];
        let blocked = Outcome::wait(None);
        assert_eq!(run(&mut p, &mut s, Call::WaitForSingleObject, &wait), blocked);
        assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &wait), blocked);
        s.events.push_back((5, Event::Close));
        assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &wait), Outcome::Return(0));
        // Junto com um objeto comum.
        assert_eq!(go(&mut p, &mut s, Call::CreateEvent, &[AREA, 0, 0, 0, 0]), 0);
        let mut b = [0; 8];
        s.read(AREA, &mut b).unwrap();
        put64(&mut s, 64, u64::from_le_bytes(b));
        put64(&mut s, 72, w::EVENTS);
        assert_eq!(go(&mut p, &mut s, Call::WaitForMultipleObjects, &[2, AREA + 64, 1, 0, 0]), 1);
    }

    #[test]
    fn pads() {
        let (mut p, mut s) = setup();
        let mut call = |s: &mut _, at: u64| go(&mut p, s, Call::Window, &[w::PADS.into(), at, 0, 0]);
        assert_eq!((call(&mut s, 8), call(&mut s, AREA)), (status::ACCESS_VIOLATION, 0));
        let got: [i32; 4 * w::PAD] = words(AREA, &mut s).unwrap();
        let pad = [1, 0x028e_045e, 0xff01_1001_u32 as i32, 0x0002_ffff, 0x7fff_8000, 7, 5, 1];
        assert_eq!((&got[..8], &got[8..16], &got[16..]), (&[0; 8][..], &pad[..], &[0; 16][..]));
    }
}
