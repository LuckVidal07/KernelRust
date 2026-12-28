//! Tradução do que o kernel conta (teclas, cliques, foco, tamanho) em mensagens.

use crate::types::*;
use crate::window::Window;
use crate::*;
use ntabi::window as k;

/// Uma mensagem de teclado ou mouse à espera de leitura.
pub struct Input {
    pub msg: Msg,
    pub ch: Option<char>,
    /// Parte da janela sob o ponteiro.
    pub hit: i32,
}

const CLIENT: i32 = 1;
const NOWHERE: i32 = 0;

/// Código de tecla virtual de um código do conjunto 1.
pub fn virtual_key(code: u16, numbers: bool) -> u8 {
    const TABLE: [u8; 0x59] = [
        0, 0x1b, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', 0xbd, 0xbb, 0x08, 0x09, b'Q', b'W', b'E',
        b'R', b'T', b'Y', b'U', b'I', b'O', b'P', 0xdb, 0xdd, 0x0d, 0x11, b'A', b'S', b'D', b'F', b'G', b'H', b'J',
        b'K', b'L', 0xba, 0xde, 0xc0, 0x10, 0xdc, b'Z', b'X', b'C', b'V', b'B', b'N', b'M', 0xbc, 0xbe, 0xbf, 0x10,
        0x6a, 0x12, 0x20, 0x14, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x90, 0x91, 0x24, 0x26,
        0x21, 0x6d, 0x25, 0x0c, 0x27, 0x6b, 0x23, 0x28, 0x22, 0x2d, 0x2e, 0x2c, 0, 0xe2, 0x7a, 0x7b,
    ];
    if code >= 0xe000 {
        return match code & 0xff {
            0x1c => 0x0d,
            0x1d => 0x11,
            0x35 => 0x6f,
            0x37 => 0x2c,
            0x38 => 0x12,
            0x46 => 0x03,
            c @ 0x47..=0x53 => TABLE[usize::from(c)],
            0x5b => 0x5b,
            0x5c => 0x5c,
            0x5d => 0x5d,
            _ => 0,
        };
    }
    match code {
        0x47..=0x53 if numbers => match code {
            0x47..=0x49 => 0x67 + (code - 0x47) as u8,
            0x4b..=0x4d => 0x64 + (code - 0x4b) as u8,
            0x4f..=0x51 => 0x61 + (code - 0x4f) as u8,
            0x52 => 0x60,
            0x53 => 0x6e,
            _ => TABLE[usize::from(code)],
        },
        // As teclas a mais do teclado brasileiro.
        0x73 => 0xc1,
        0x7e => 0xc2,
        _ => TABLE.get(usize::from(code)).copied().unwrap_or(0),
    }
}

impl State {
    fn by_kernel(&self, id: u32) -> Option<Hwnd> {
        self.windows.iter().find(|(_, w)| w.kernel == id && id != 0).map(|(h, _)| *h)
    }
    fn push(&mut self, msg: Msg, ch: Option<char>, hit: i32) {
        let q = self.mine();
        // Vários movimentos sem leitura valem pelo último.
        if msg.message == wm::MOUSEMOVE
            && let Some(last) = q.input.back_mut()
            && (last.msg.message, last.msg.hwnd) == (msg.message, msg.hwnd)
        {
            last.msg = msg;
            return;
        }
        q.input.push_back(Input { msg, ch, hit });
    }
}

/// Um evento do kernel para uma janela desta thread.
pub fn translate(e: &[i32; k::EVENT]) {
    let Some(h) = state().by_kernel(e[0] as u32) else { return };
    match e[1] {
        k::CLOSE => {
            const CLOSE: usize = 0xf060;
            let enabled = state().windows.get(&h).is_some_and(|w| w.style & ws::DISABLED == 0);
            if enabled {
                queue::PostMessageW(h, wm::SYSCOMMAND, CLOSE, 0);
            }
        }
        k::AREA | k::SHOW => window::sync(h),
        k::FOCUS => focus(h, e[2] != 0),
        k::KEY => {
            let ch = char::from_u32(e[5] as u32).filter(|&c| c != '\0');
            key(e[2] as u16, e[3] != 0, e[4] != 0, ch, e[6] as u8);
        }
        k::MOUSE => mouse(h, e),
        k::LEAVE => {
            let mut s = state();
            let over = core::mem::take(&mut s.mine().track);
            if over != 0 {
                s.post(thread(), Msg { hwnd: over, message: wm::MOUSELEAVE, ..Msg::default() });
            }
        }
        _ => {}
    }
}

/// O teclado chegou a uma janela ou saiu dela.
fn focus(h: Hwnd, on: bool) {
    if !on {
        let (old, was) = {
            let mut s = state();
            let q = s.mine();
            if q.active != h {
                return;
            }
            q.active = 0;
            // Nada fica apertado do ponto de vista de quem perdeu o teclado.
            for keys in [&mut q.keys, &mut q.live] {
                keys.iter_mut().for_each(|k| *k &= 1);
            }
            (core::mem::take(&mut q.focus), core::mem::take(&mut q.capture))
        };
        send::send(h, wm::NCACTIVATE, 0, 0);
        send::send(h, wm::ACTIVATE, 0, 0);
        // O teclado pode ter ido para outra janela daqui.
        let still = kernel::desk().is_some_and(|d| d[6] != 0);
        if !still {
            send::send(h, wm::ACTIVATEAPP, 0, 0);
        }
        if was != 0 {
            send::send(was, wm::CAPTURECHANGED, 0, 0);
        }
        if old != 0 {
            send::send(old, wm::KILLFOCUS, 0, 0);
        }
        return;
    }
    // Uma janela bloqueada por um diálogo passa o teclado a ele.
    let dialog = {
        let mut s = state();
        let disabled = s.windows.get(&h).is_some_and(|w| w.style & ws::DISABLED != 0);
        let usable = |w: &Window| w.owner == h && w.style & (ws::VISIBLE | ws::DISABLED) == ws::VISIBLE;
        let popup = s.windows.iter().find(|(_, w)| usable(w)).map(|(h, _)| *h);
        if !disabled || popup.is_none() {
            s.mine().active = h;
        }
        popup.filter(|_| disabled)
    };
    if let Some(p) = dialog {
        window::SetForegroundWindow(p);
        return;
    }
    send::send(h, wm::ACTIVATEAPP, 1, 0);
    send::send(h, wm::NCACTIVATE, 1, 0);
    send::send(h, wm::ACTIVATE, 1, 0);
}

/// WM_INPUT, para quem pediu os dados do mouse ou do teclado sem tratamento. `usage` é 2 para
/// o mouse e 6 para o teclado. Devolve se as mensagens comuns devem deixar de ser geradas.
fn raw(usage: u16, words: &[u32]) -> bool {
    const NO_LEGACY: u32 = 0x30;
    let mut s = state();
    let Some(&(_, flags, target)) = s.misc.raw_devices.iter().find(|d| d.0 == usage) else { return false };
    let id = s.handle();
    let q = s.mine();
    let hwnd = if target != 0 { target } else { q.focus };
    let mut data = [0; 12];
    let size = 24 + words.len() as u32 * 4;
    // Tipo, tamanho, aparelho (dois inteiros) e WPARAM (dois).
    data[..4].copy_from_slice(&[u32::from(usage == 6), size, usage.into(), 0]);
    data[6..6 + words.len()].copy_from_slice(words);
    if q.raw_input.len() >= 512 {
        q.raw_input.pop_front();
    }
    q.raw_input.push_back((id, data));
    let msg = Msg { hwnd, message: wm::INPUT, w: 0, l: id as isize, time: now(), at: q.at };
    s.push(msg, None, CLIENT);
    flags & NO_LEGACY == NO_LEGACY
}

fn key(code: u16, down: bool, repeat: bool, ch: Option<char>, modifiers: u8) {
    const ALT: u8 = 4;
    const CONTROL: u8 = 2;
    const F10: u8 = 0x79;
    const RIGHT_ALT: u8 = 0xa5;
    let extended = code >= 0xe000;
    let (vk, side) = {
        let mut s = state();
        let live = &mut s.mine().live;
        let vk = virtual_key(code, live[usize::from(vk::NUMLOCK)] & 1 != 0);
        // Shift, Ctrl e Alt também têm um código para cada lado.
        let side = match vk {
            vk::SHIFT => 0xa0 + u8::from(code == 0x36),
            vk::CONTROL => 0xa2 + u8::from(extended),
            vk::MENU => 0xa4 + u8::from(extended),
            _ => vk,
        };
        set_key(live, vk, side, down, repeat);
        if down {
            s.mine().since[usize::from(vk)] = true;
            s.mine().since[usize::from(side)] = true;
        }
        (vk, side)
    };
    if code == 0 {
        // Só uma letra: a que veio depois de um acento que não combinou com ela.
        let mut s = state();
        let q = s.mine();
        let hwnd = if q.focus != 0 { q.focus } else { q.active };
        if let Some(c) = ch.filter(|_| hwnd != 0) {
            let at = q.at;
            s.push(Msg { hwnd, message: wm::CHAR, w: c as usize, l: 1, time: now(), at }, None, 0);
        }
        return;
    }
    if vk == 0 {
        return;
    }
    // Com Alt e sem Ctrl, ou com F10, a tecla é do sistema. O Alt da direita também serve
    // para escrever.
    let writes = ch.is_some() && state().mine().live[usize::from(RIGHT_ALT)] & 0x80 != 0;
    let system = modifiers & (ALT | CONTROL) == ALT && !writes || vk == F10 || vk == vk::MENU && down;
    let message = match (system, down) {
        (false, true) => wm::KEYDOWN,
        (false, false) => wm::KEYUP,
        (true, true) => wm::SYSKEYDOWN,
        (true, false) => wm::SYSKEYUP,
    };
    let flags = u32::from(!down) | if extended { 2 } else { 0 };
    if raw(6, &[u32::from(code & 0xff) | flags << 16, u32::from(vk) << 16, message, 0]) {
        return;
    }
    let l = 1
        | u32::from(code & 0xff) << 16
        | u32::from(extended) << 24
        | u32::from(modifiers & ALT != 0) << 29
        | u32::from(repeat || !down) << 30
        | u32::from(!down) << 31;
    let ch = ch.or(match vk {
        0x60..=0x69 => Some(char::from(b'0' + vk - 0x60)),
        0x6a => Some('*'),
        0x6b => Some('+'),
        0x6d => Some('-'),
        0x6e => Some('.'),
        0x6f => Some('/'),
        _ => None,
    });
    // A tecla Enter escreve CR, e não LF.
    let ch = ch.filter(|_| down).map(|c| if c == '\n' { '\r' } else { c });
    let mut s = state();
    let q = s.mine();
    let hwnd = if q.focus != 0 { q.focus } else { q.active };
    let msg = Msg { hwnd, message, w: vk.into(), l: l as i32 as isize, time: now(), at: q.at };
    if hwnd != 0 {
        s.push(msg, ch, side.into());
    }
}

fn set_key(keys: &mut [u8; 256], vk: u8, side: u8, down: bool, repeat: bool) {
    for k in [vk, side] {
        let toggle = u8::from(down && !repeat && k == vk);
        let old = keys[usize::from(k)];
        keys[usize::from(k)] = (old ^ toggle) & 1 | u8::from(down) << 7;
    }
    if vk != side && !down {
        // Solta a tecla comum só quando os dois lados estiverem soltos.
        let other = keys[usize::from(side ^ 1)] & 0x80;
        keys[usize::from(vk)] |= other;
    }
}

/// Procura a janela sob o ponteiro, perguntando a cada uma. Devolve também a parte dela.
fn hit(root: Hwnd, x: i32, y: i32, at: Point) -> (Hwnd, i32) {
    const TRANSPARENT: i32 = -1;
    let candidates = {
        let s = state();
        let inset = s.windows.get(&root).map_or((0, 0), |w| (w.inner.l - w.canvas.l, w.inner.t - w.canvas.t));
        s.under(root, x - inset.0, y - inset.1)
    };
    for h in candidates {
        let r = send::send(h, wm::NCHITTEST, 0, pack(at.x, at.y)) as i32;
        if r != TRANSPARENT {
            return (h, r);
        }
    }
    (root, CLIENT)
}

fn mouse(root: Hwnd, e: &[i32; k::EVENT]) {
    let [x, y, dx, dy, wheel, buttons] = [e[2], e[3], e[4], e[5], e[6], e[7]];
    let (now_down, modifiers) = (buttons as u8, e[8] as u8);
    let (before, at, capture) = {
        let mut s = state();
        let Some(w) = s.windows.get(&root) else { return };
        let at = Point { x: w.canvas.l + x, y: w.canvas.t + y };
        let q = s.mine();
        q.at = at;
        let capture = q.capture;
        (core::mem::replace(&mut q.buttons, now_down), at, capture)
    };
    let changed = before ^ now_down;
    {
        // Esquerdo, direito e meio, em mensagens e em RAWMOUSE.
        let mut s = state();
        let q = s.mine();
        for (bit, vk) in [(1u8, 1u8), (2, 2), (4, 4)] {
            if changed & bit != 0 {
                let down = now_down & bit != 0;
                set_key(&mut q.live, vk, vk, down, false);
                q.since[usize::from(vk)] |= down;
            }
        }
    }
    let raw_buttons = (0..3).fold(0u32, |f, i| {
        let bit = 1u8 << i;
        f | match (changed & bit != 0, now_down & bit != 0) {
            (true, true) => 1 << (2 * i),
            (true, false) => 2 << (2 * i),
            _ => 0,
        }
    });
    let wheel_flags = if wheel != 0 { 0x400 | (wheel.saturating_mul(120) as u16 as u32) << 16 } else { 0 };
    if raw(2, &[0, raw_buttons | wheel_flags, 0, dx as u32, dy as u32, 0]) {
        return;
    }
    let (h, part) = if capture != 0 { (capture, CLIENT) } else { hit(root, x, y, at) };
    let keys = u32::from(now_down & 1 != 0)
        | u32::from(now_down & 2 != 0) << 1
        | u32::from(now_down & 4 != 0) << 4
        | u32::from(modifiers & 1 != 0) << 2
        | u32::from(modifiers & 2 != 0) << 3;
    let mut s = state();
    let Some(w) = s.windows.get(&h) else { return };
    let disabled = s.is_disabled(h);
    let doubles = w.class_style & class::DOUBLE_CLICKS != 0;
    let origin = s.client_origin(h);
    let client = pack(at.x - origin.x, at.y - origin.y);
    let time = now();
    // Quem pediu para saber da saída do mouse e já não está sob ele.
    let track = s.mine().track;
    if track != 0 && track != h {
        s.mine().track = 0;
        s.push(Msg { hwnd: track, message: wm::MOUSELEAVE, time, at, ..Msg::default() }, None, CLIENT);
    }
    if disabled || part == NOWHERE {
        return;
    }
    let post = |s: &mut State, message: u32, w: u32| {
        let msg = if part == CLIENT {
            Msg { hwnd: h, message, w: w as usize, l: client, time, at }
        } else {
            // Fora do conteúdo: as mensagens NC, com a posição na tela.
            Msg { hwnd: h, message: message - wm::MOUSEMOVE + 0xa0, w: part as usize, l: pack(at.x, at.y), time, at }
        };
        s.push(msg, None, part);
    };
    if (dx, dy) != (0, 0) || changed == 0 && wheel == 0 {
        post(&mut s, wm::MOUSEMOVE, keys);
    }
    for (i, bit) in [1u8, 2, 4].into_iter().enumerate() {
        if changed & bit == 0 {
            continue;
        }
        let base = wm::LBUTTONDOWN + 3 * i as u32;
        if now_down & bit == 0 {
            post(&mut s, base + 1, keys);
            continue;
        }
        let q = s.mine();
        let (last, button, when, lx, ly) = q.last_click;
        let near = (at.x - lx).abs() <= 4 && (at.y - ly).abs() <= 4;
        let double = doubles && (last, button) == (h, base) && time.wrapping_sub(when) <= 500 && near;
        // Um terceiro clique começa de novo.
        q.last_click = if double { (0, 0, 0, 0, 0) } else { (h, base, time, at.x, at.y) };
        post(&mut s, if double { base + 2 } else { base }, keys);
    }
    if wheel != 0 {
        // A roda vai para quem tem o teclado, com a posição na tela.
        let q = s.mine();
        let hwnd = if q.focus != 0 { q.focus } else { h };
        let w = keys | (wheel.saturating_mul(120) as u16 as u32) << 16;
        let msg = Msg { hwnd, message: wm::MOUSEWHEEL, w: w as usize, l: pack(at.x, at.y), time, at };
        s.push(msg, None, CLIENT);
    }
}

/// O programa retirou uma mensagem de teclado ou mouse da fila.
pub fn taken(i: &Input) {
    let m = &i.msg;
    match m.message {
        wm::KEYDOWN | wm::KEYUP | wm::SYSKEYDOWN | wm::SYSKEYUP => {
            let mut s = state();
            let q = s.mine();
            let down = matches!(m.message, wm::KEYDOWN | wm::SYSKEYDOWN);
            set_key(&mut q.keys, m.w as u8, i.hit as u8, down, m.l >> 30 & 1 != 0);
            q.typed = i.ch.map(|c| (m.w, m.l, c));
        }
        wm::MOUSEMOVE..=wm::MOUSELAST | 0xa0..=0xad => {
            {
                let mut s = state();
                let q = s.mine();
                if (wm::LBUTTONDOWN..wm::MOUSEWHEEL).contains(&m.message) {
                    let n = m.message - wm::LBUTTONDOWN;
                    let vk = [1, 2, 4][n as usize / 3];
                    set_key(&mut q.keys, vk, vk, n % 3 != 1, false);
                }
                if q.capture != 0 {
                    return;
                }
            }
            if m.message != wm::MOUSEWHEEL {
                let message = if m.message < 0x200 { m.message + 0x160 } else { m.message };
                send::send(m.hwnd, wm::SETCURSOR, m.hwnd, pack(i.hit, message as i32));
            }
        }
        _ => {}
    }
}
