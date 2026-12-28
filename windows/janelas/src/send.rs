//! Entrega de mensagens aos procedimentos das janelas, na mesma thread ou em outra.

use crate::types::*;
use crate::*;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

type Proc = extern "system" fn(Hwnd, u32, usize, isize) -> isize;

/// Chama um procedimento do programa. O estado não pode estar preso.
pub fn call(proc: usize, h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    if proc == 0 {
        return 0;
    }
    // SAFETY: endereço que o programa registrou como procedimento de janela.
    let f = unsafe { core::mem::transmute::<usize, Proc>(proc) };
    f(h, m, w, l)
}

/// Mensagens que levam um texto em LPARAM.
fn carries_text(m: u32) -> bool {
    const REPLACE_SELECTION: u32 = 0xc2;
    m == wm::SETTEXT || m == REPLACE_SELECTION
}

/// Chama um procedimento convertendo os textos, se ele e quem chama usam codificações
/// diferentes.
pub fn convert(proc: usize, to_ansi: bool, from_ansi: bool, h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    if to_ansi == from_ansi || l == 0 && !matches!(m, wm::CHAR | 0x149 | 0x18a) {
        return call(proc, h, m, w, l);
    }
    if (0x140..=0x1a2).contains(&m) {
        let style = controls::style(h);
        // SAFETY: nestas mensagens de lista, `l` aponta para um texto ou para onde gravá-lo.
        unsafe {
            if lists::takes_text(style, m) {
                return if to_ansi {
                    call(proc, h, m, w, narrow_ended(apoio::wstr(l as *const u16)).as_ptr() as isize)
                } else {
                    call(proc, h, m, w, ended(&widen(l as *const u8)).as_ptr() as isize)
                };
            }
            if let Some(length) = lists::gives_text(style, m) {
                let n = call(proc, h, length, w, 0).clamp(0, 1 << 20) as usize;
                return if to_ansi {
                    let mut text = alloc::vec![0u8; n + 1];
                    let r = call(proc, h, m, w, text.as_mut_ptr() as isize);
                    let out = widen(text.as_ptr());
                    if r < 0 { r } else { copy(&out, l as *mut u16, i32::MAX) as isize }
                } else {
                    let mut text = alloc::vec![0u16; n + 1];
                    let r = call(proc, h, m, w, text.as_mut_ptr() as isize);
                    let out = narrow(apoio::wstr(text.as_ptr()));
                    if r < 0 { r } else { copy(&out, l as *mut u8, i32::MAX) as isize }
                };
            }
        }
        // Quem mede em ANSI precisa de uma área onde o texto caiba em UTF-8.
        let r = call(proc, h, m, w, l);
        return if matches!(m, 0x149 | 0x18a) && !to_ansi && r > 0 { r * 3 } else { r };
    }
    // SAFETY: nestas mensagens, `l` aponta para um texto na codificação de quem chama, ou para
    // uma área com `w` caracteres.
    unsafe {
        match (m, to_ansi) {
            (_, true) if carries_text(m) => {
                let text = narrow_ended(apoio::wstr(l as *const u16));
                call(proc, h, m, w, text.as_ptr() as isize)
            }
            (_, false) if carries_text(m) => {
                let text = ended(&widen(l as *const u8));
                call(proc, h, m, w, text.as_ptr() as isize)
            }
            (wm::GETTEXT, true) => {
                let mut text = alloc::vec![0u8; w.min(1 << 20) * 3 + 1];
                call(proc, h, m, text.len(), text.as_mut_ptr() as isize);
                copy(&widen(text.as_ptr()), l as *mut u16, w as i32) as isize
            }
            (wm::GETTEXT, false) => {
                let mut text = alloc::vec![0u16; w.min(1 << 20) + 1];
                call(proc, h, m, text.len(), text.as_mut_ptr() as isize);
                copy(&narrow(apoio::wstr(text.as_ptr())), l as *mut u8, w as i32) as isize
            }
            // Um caractere fora do ASCII chega em pedaços, um por mensagem.
            (wm::CHAR, true) if w > 0x7f => {
                let c = char::from_u32(w as u32).unwrap_or('?');
                c.encode_utf8(&mut [0; 4]).bytes().map(|b| call(proc, h, m, b.into(), l)).last().unwrap_or(0)
            }
            _ => call(proc, h, m, w, l),
        }
    }
}

/// Uma mensagem de outra thread, à espera de resposta.
pub struct Sent {
    h: Hwnd,
    m: u32,
    w: usize,
    l: isize,
    ansi: bool,
    from: u32,
    done: AtomicBool,
    result: AtomicIsize,
}

const TIMED_OUT: u32 = 1460;

/// `ms`: quanto esperar pela outra thread. `None` nem espera a resposta.
fn send_as(ansi: bool, h: Hwnd, m: u32, w: usize, l: isize, ms: Option<u32>) -> Option<isize> {
    let me = thread();
    let sent = {
        let mut s = state();
        let Some(x) = s.windows.get(&h) else {
            fail(INVALID_WINDOW);
            return None;
        };
        let (proc, to_ansi, owner) = (x.proc, x.ansi, x.thread);
        if owner == me {
            drop(s);
            return Some(convert(proc, to_ansi, ansi, h, m, w, l));
        }
        let sent =
            Arc::new(Sent { h, m, w, l, ansi, from: me, done: AtomicBool::new(false), result: AtomicIsize::new(0) });
        s.queue(owner).incoming.push_back(sent.clone());
        s.signal(owner);
        sent
    };
    let ms = ms?;
    let start = now();
    while !sent.done.load(Ordering::Acquire) {
        // A outra thread pode, por sua vez, enviar algo a esta.
        queue::answer();
        if sent.done.load(Ordering::Acquire) {
            break;
        }
        let passed = now().wrapping_sub(start);
        if ms != u32::MAX && passed >= ms {
            fail(TIMED_OUT);
            return None;
        }
        // Uma thread que termina não responde; daí a volta periódica.
        if !state().windows.contains_key(&h) && !sent.done.load(Ordering::Acquire) {
            return None;
        }
        queue::sleep(if ms == u32::MAX { 500 } else { (ms - passed).min(500) });
    }
    Some(sent.result.load(Ordering::Relaxed))
}

impl Sent {
    /// Atende um pedido de outra thread.
    pub fn answer(&self) {
        let Some((proc, ansi)) = state().windows.get(&self.h).map(|x| (x.proc, x.ansi)) else {
            self.finish(0);
            return;
        };
        self.finish(convert(proc, ansi, self.ansi, self.h, self.m, self.w, self.l));
    }
    pub fn finish(&self, result: isize) {
        self.result.store(result, Ordering::Relaxed);
        self.done.store(true, Ordering::Release);
        state().signal(self.from);
    }
}

/// Envia daqui, com textos em UTF-16.
pub fn send(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    send_as(false, h, m, w, l, Some(u32::MAX)).unwrap_or(0)
}

const BROADCAST: Hwnd = 0xffff;

macro_rules! senders {
    ($($send:ident, $timeout:ident, $notify:ident, $callback:ident, $ansi:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $send(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
            if h == BROADCAST {
                return 1;
            }
            send_as($ansi, h, m, w, l, Some(u32::MAX)).unwrap_or(0)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $timeout(
            h: Hwnd,
            m: u32,
            w: usize,
            l: isize,
            _: u32,
            ms: u32,
            out: *mut isize,
        ) -> isize {
            if h == BROADCAST {
                return 1;
            }
            let Some(r) = send_as($ansi, h, m, w, l, Some(ms)) else { return 0 };
            if !out.is_null() {
                // SAFETY: contrato da função.
                unsafe { out.write(r) };
            }
            1
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $notify(h: Hwnd, m: u32, w: usize, l: isize) -> i32 {
            let known = state().windows.contains_key(&h);
            send_as($ansi, h, m, w, l, None);
            known.into()
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $callback(
            h: Hwnd,
            m: u32,
            w: usize,
            l: isize,
            f: extern "system" fn(Hwnd, u32, usize, isize),
            data: usize,
        ) -> i32 {
            let Some(r) = send_as($ansi, h, m, w, l, Some(u32::MAX)) else { return 0 };
            f(h, m, data, r);
            1
        }
    )*};
}
senders! {
    SendMessageW, SendMessageTimeoutW, SendNotifyMessageW, SendMessageCallbackW, false;
    SendMessageA, SendMessageTimeoutA, SendNotifyMessageA, SendMessageCallbackA, true;
}

/// Um procedimento daqui sempre recebe UTF-16, seja qual for a janela.
#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcA(proc: usize, h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    let ours = controls::CLASSES.iter().any(|c| c.1 as usize == proc);
    convert(proc, !ours, true, h, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcW(proc: usize, h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    call(proc, h, m, w, l)
}

constant! {
    InSendMessage() -> i32 = 0;
    InSendMessageEx(usize) -> u32 = 0;
    ReplyMessage(isize) -> i32 = 0;
}
