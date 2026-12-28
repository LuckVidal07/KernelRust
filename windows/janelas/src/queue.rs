//! Fila de mensagens de cada thread.

use crate::input::Input;
use crate::send::Sent;
use crate::types::*;
use crate::*;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use ntabi::window as k;

pub struct Timer {
    pub hwnd: Hwnd,
    pub id: usize,
    period: u32,
    due: u32,
    proc: usize,
    /// De `SetSystemTimer`, que os controles usam: chega como WM_SYSTIMER.
    system: bool,
}

/// Chamado antes de cada mensagem de teclado: a tecla e o caractere que ela escreve.
type Typed = (usize, isize, char);

pub struct Queue {
    pub posted: VecDeque<Msg>,
    pub input: VecDeque<Input>,
    /// Eventos do kernel ainda não traduzidos.
    pub raw: VecDeque<[i32; k::EVENT]>,
    pub incoming: VecDeque<Arc<Sent>>,
    pub quit: Option<usize>,
    pub timers: Vec<Timer>,
    /// Teclas: bit 7 apertada, bit 0 ligada. `keys` acompanha as mensagens lidas, e `live`, o
    /// teclado.
    pub keys: [u8; 256],
    pub live: [u8; 256],
    /// Apertadas desde a última consulta de `GetAsyncKeyState`.
    pub since: [bool; 256],
    pub focus: Hwnd,
    /// Controle escolhido em uma janela que ainda não apareceu.
    pub next_focus: Hwnd,
    pub active: Hwnd,
    pub capture: Hwnd,
    /// Janela que pediu para saber quando o mouse sair.
    pub track: Hwnd,
    pub buttons: u8,
    pub last_click: (Hwnd, u32, u32, i32, i32),
    pub typed: Option<Typed>,
    pub time: u32,
    pub at: Point,
    pub raw_input: VecDeque<(usize, [u32; 12])>,
    /// Já há um aviso a caminho pela fila do kernel.
    signaled: bool,
}

impl Queue {
    fn new() -> Self {
        let mut keys = [0; 256];
        keys[usize::from(vk::NUMLOCK)] = 1;
        Self {
            posted: VecDeque::new(),
            input: VecDeque::new(),
            raw: VecDeque::new(),
            incoming: VecDeque::new(),
            quit: None,
            timers: Vec::new(),
            keys,
            live: keys,
            since: [false; 256],
            focus: 0,
            next_focus: 0,
            active: 0,
            capture: 0,
            track: 0,
            buttons: 0,
            last_click: (0, 0, 0, 0, 0),
            typed: None,
            time: 0,
            at: Point::default(),
            raw_input: VecDeque::new(),
            signaled: false,
        }
    }
}

const MAX_POSTED: usize = 10_000;

impl State {
    pub fn queue(&mut self, thread: u32) -> &mut Queue {
        self.queues.entry(thread).or_insert_with(Queue::new)
    }
    /// A fila da thread atual.
    pub fn mine(&mut self) -> &mut Queue {
        self.queue(thread())
    }
    /// Acorda outra thread, se ela ainda não tem um aviso à espera.
    pub fn signal(&mut self, to: u32) {
        if to != thread() && !core::mem::replace(&mut self.queue(to).signaled, true) {
            kernel::wake(to);
        }
    }
    pub fn post(&mut self, to: u32, m: Msg) -> bool {
        let time = now();
        let q = self.queue(to);
        if q.posted.len() >= MAX_POSTED {
            return false;
        }
        q.posted.push_back(Msg { time, ..m });
        self.signal(to);
        true
    }
    /// `h` é a janela do filtro ou está dentro dela?
    fn passes(&self, filter: &Filter, m: &Msg) -> bool {
        let window = match filter.hwnd {
            0 => true,
            // Só as que não são de janela alguma.
            NO_WINDOW | 0xffff_ffff => m.hwnd == 0,
            f => m.hwnd == f || self.is_inside(m.hwnd, f),
        };
        window && (filter.min == 0 && filter.max == 0 || (filter.min..=filter.max).contains(&m.message))
    }
}

const NO_WINDOW: Hwnd = usize::MAX;

#[derive(Clone, Copy)]
struct Filter {
    hwnd: Hwnd,
    min: u32,
    max: u32,
}

/// Traz os eventos do kernel para a fila daqui.
fn collect() {
    let mut s = state();
    while let Some(e) = kernel::next() {
        let q = s.mine();
        if e[1] == k::POSTED {
            q.signaled = false;
        } else {
            q.raw.push_back(e);
        }
    }
}

/// Atende as mensagens enviadas por outras threads.
pub fn answer() {
    collect();
    loop {
        let Some(sent) = state().mine().incoming.pop_front() else { return };
        sent.answer();
    }
}

/// Traduz o que o kernel mandou, avisando as janelas do que mudou nelas.
pub fn pump() {
    collect();
    loop {
        let Some(e) = state().mine().raw.pop_front() else { return };
        input::translate(&e);
    }
}

/// Dorme até chegar algo, por no máximo `ms`.
pub fn sleep(ms: u32) {
    let events = [k::EVENTS as usize];
    // SAFETY: lista local.
    unsafe { WaitForMultipleObjectsEx(1, events.as_ptr(), 0, ms, 0) };
}

impl State {
    /// Há algo para `next` ou para as janelas desta thread?
    fn ready(&mut self) -> bool {
        let time = now();
        let me = thread();
        let q = self.mine();
        !q.posted.is_empty()
            || !q.input.is_empty()
            || !q.raw.is_empty()
            || !q.incoming.is_empty()
            || q.quit.is_some()
            || q.timers.iter().any(|t| due(t, time))
            || self.next_paint(me).is_some()
    }
    /// Quanto falta para o próximo relógio.
    fn until_timer(&mut self) -> u32 {
        let time = now();
        let left = |t: &Timer| if due(t, time) { 0 } else { t.due.wrapping_sub(time) };
        self.mine().timers.iter().map(left).min().unwrap_or(u32::MAX)
    }
}
fn due(t: &Timer, now: u32) -> bool {
    now.wrapping_sub(t.due) < 1 << 31
}

fn next(filter: Filter, remove: bool) -> Option<Msg> {
    answer();
    pump();
    let mut s = state();
    let me = thread();
    let find = |s: &State| s.queues.get(&me)?.posted.iter().position(|m| s.passes(&filter, m));
    if let Some(i) = find(&s) {
        let q = s.mine();
        let m = q.posted[i];
        if remove {
            q.posted.remove(i);
        }
        q.time = m.time;
        return Some(m);
    }
    if let Some(code) = s.mine().quit {
        if remove {
            s.mine().quit = None;
        }
        return Some(Msg { message: wm::QUIT, w: code, time: now(), ..Msg::default() });
    }
    let find = |s: &State| s.queues.get(&me)?.input.iter().position(|i| s.passes(&filter, &i.msg));
    if let Some(i) = find(&s) {
        let q = s.mine();
        let m = q.input[i].msg;
        (q.time, q.at) = (m.time, m.at);
        if remove && let Some(taken) = q.input.remove(i) {
            drop(s);
            input::taken(&taken);
        }
        return Some(m);
    }
    if let Some(hwnd) = s.next_paint(me) {
        let m = Msg { hwnd, message: wm::PAINT, time: now(), ..Msg::default() };
        if s.passes(&filter, &m) {
            return Some(m);
        }
    }
    let time = now();
    for i in 0..s.mine().timers.len() {
        let t = &s.mine().timers[i];
        let m = Msg {
            hwnd: t.hwnd,
            message: if t.system { wm::SYSTIMER } else { wm::TIMER },
            w: t.id,
            l: t.proc as isize,
            time,
            at: Point::default(),
        };
        if due(t, time) && s.passes(&filter, &m) {
            if remove {
                let t = &mut s.mine().timers[i];
                t.due = time.wrapping_add(t.period);
            }
            return Some(m);
        }
    }
    None
}

const FAILED_WAIT: u32 = u32::MAX;

/// Espera por mensagens ou por objetos. Devolve como `WaitForMultipleObjects`, com as
/// mensagens no lugar depois do último objeto.
fn wait(handles: &[usize], ms: u32, alertable: bool) -> u32 {
    let mut list: Vec<usize> = handles.to_vec();
    list.push(k::EVENTS as usize);
    let messages = handles.len() as u32;
    let start = now();
    loop {
        paint::flush();
        collect();
        let mut limit = {
            let mut s = state();
            if s.ready() {
                return messages;
            }
            s.until_timer()
        };
        let mut last = false;
        if ms != u32::MAX {
            let left = ms.saturating_sub(now().wrapping_sub(start));
            last = left <= limit;
            limit = limit.min(left);
        }
        // SAFETY: lista local.
        let r = unsafe { WaitForMultipleObjectsEx(list.len() as u32, list.as_ptr(), 0, limit, alertable.into()) };
        match r {
            r if r == messages => {}
            0x102 if !last => {}
            r => return r,
        }
    }
}

/// Próxima mensagem, para os laços daqui: menus, barras de rolagem. Espera até `ms`. O fim do
/// programa volta para a fila e aparece como `Some` com WM_QUIT.
pub fn next_within(ms: u32) -> Option<Msg> {
    let start = now();
    loop {
        if let Some(m) = next(Filter { hwnd: 0, min: 0, max: 0 }, true) {
            if m.message == wm::QUIT {
                PostQuitMessage(m.w as i32);
            }
            return Some(m);
        }
        let left = ms.saturating_sub(now().wrapping_sub(start));
        if left == 0 {
            return None;
        }
        wait(&[], left, false);
    }
}
/// Trata uma mensagem como o laço principal de um programa trataria.
pub fn handle(m: &Msg) {
    // SAFETY: variável local.
    unsafe {
        TranslateMessage(m);
        dispatch(m);
    }
}

unsafe fn take(out: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: bool) -> bool {
    let filter = Filter { hwnd, min, max };
    let Some(m) = next(filter, remove) else { return false };
    // SAFETY: contrato das funções que chamam esta.
    unsafe { out.write(m) };
    true
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMessageW(out: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32 {
    // SAFETY: contrato da função.
    while unsafe { !take(out, hwnd, min, max, true) } {
        // Há mensagens fora do filtro: sem isto, a espera voltaria na hora.
        let blocked = hwnd != 0 || min != 0 || max != 0;
        if blocked && state().ready() {
            paint::flush();
            sleep(10);
        } else if wait(&[], u32::MAX, false) == FAILED_WAIT {
            return -1;
        }
    }
    // SAFETY: preenchida acima.
    unsafe { ((*out).message != wm::QUIT).into() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetMessageA(out: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { GetMessageW(out, hwnd, min, max) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PeekMessageW(out: *mut Msg, hwnd: Hwnd, min: u32, max: u32, flags: u32) -> i32 {
    // SAFETY: contrato da função.
    let found = unsafe { take(out, hwnd, min, max, flags & 1 != 0) };
    if !found {
        paint::flush();
    }
    found.into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PeekMessageA(out: *mut Msg, hwnd: Hwnd, min: u32, max: u32, flags: u32) -> i32 {
    // SAFETY: idem.
    unsafe { PeekMessageW(out, hwnd, min, max, flags) }
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitMessage() -> i32 {
    (wait(&[], u32::MAX, false) != FAILED_WAIT).into()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MsgWaitForMultipleObjectsEx(
    n: u32,
    handles: *const usize,
    ms: u32,
    _mask: u32,
    flags: u32,
) -> u32 {
    if n >= 64 {
        fail(INVALID_PARAMETER);
        return FAILED_WAIT;
    }
    // SAFETY: contrato da função.
    let list = if n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(handles, n as usize) } };
    // O que já está pronto vale antes das mensagens.
    if n > 0 {
        // SAFETY: idem.
        let r = unsafe { WaitForMultipleObjectsEx(n, handles, (flags & 1) as i32, 0, 0) };
        if r != 0x102 {
            return r;
        }
    }
    wait(list, ms, flags & 2 != 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn MsgWaitForMultipleObjects(
    n: u32,
    handles: *const usize,
    all: i32,
    ms: u32,
    mask: u32,
) -> u32 {
    // SAFETY: idem.
    unsafe { MsgWaitForMultipleObjectsEx(n, handles, ms, mask, (all != 0).into()) }
}
#[unsafe(no_mangle)]
pub extern "system" fn WaitForInputIdle(_: usize, _: u32) -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn GetQueueStatus(_: u32) -> u32 {
    collect();
    let ready = state().ready();
    if ready { 0x4ff << 16 | 0x4ff } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "system" fn GetInputState() -> i32 {
    pump();
    (!state().mine().input.is_empty()).into()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn TranslateMessage(m: *const Msg) -> i32 {
    // SAFETY: contrato da função.
    let m = unsafe { m.read() };
    if !matches!(m.message, wm::KEYDOWN | wm::SYSKEYDOWN) {
        return 0;
    }
    let mut s = state();
    let q = s.mine();
    let Some((_, _, c)) = q.typed.take_if(|t| (t.0, t.1) == (m.w, m.l)) else { return 1 };
    let message = if m.message == wm::KEYDOWN { wm::CHAR } else { wm::SYSCHAR };
    for unit in c.encode_utf16(&mut [0; 2]).iter().rev() {
        q.posted.push_front(Msg { message, w: (*unit).into(), ..m });
    }
    1
}
unsafe fn dispatch(m: *const Msg) -> isize {
    // SAFETY: contrato das funções que chamam esta.
    let m = unsafe { m.read() };
    if matches!(m.message, wm::TIMER | wm::SYSTIMER) && m.l != 0 {
        // O relógio traz a função a chamar.
        // SAFETY: endereço que o programa deu a `SetTimer`.
        let f = unsafe { core::mem::transmute::<isize, extern "system" fn(Hwnd, u32, usize, u32)>(m.l) };
        f(m.hwnd, m.message, m.w, now());
        return 0;
    }
    let Some((proc, ansi)) = state().windows.get(&m.hwnd).map(|w| (w.proc, w.ansi)) else { return 0 };
    send::convert(proc, ansi, false, m.hwnd, m.message, m.w, m.l)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DispatchMessageW(m: *const Msg) -> isize {
    // SAFETY: contrato da função.
    unsafe { dispatch(m) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DispatchMessageA(m: *const Msg) -> isize {
    // SAFETY: idem.
    unsafe { dispatch(m) }
}

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageW(h: Hwnd, message: u32, w: usize, l: isize) -> i32 {
    let mut s = state();
    if h == 0xffff {
        return 1;
    }
    let to = match s.windows.get(&h) {
        Some(x) => x.thread,
        None if h == 0 => thread(),
        None => return fail(INVALID_WINDOW),
    };
    let sent = s.post(to, Msg { hwnd: h, message, w, l, ..Msg::default() });
    if sent { 1 } else { fail(1816) } // ERROR_NOT_ENOUGH_QUOTA
}
#[unsafe(no_mangle)]
pub extern "system" fn PostMessageA(h: Hwnd, m: u32, w: usize, l: isize) -> i32 {
    PostMessageW(h, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageW(to: u32, message: u32, w: usize, l: isize) -> i32 {
    let mut s = state();
    if !s.queues.contains_key(&to) && to != thread() {
        return fail(1444); // ERROR_INVALID_THREAD_ID
    }
    s.post(to, Msg { message, w, l, ..Msg::default() }).into()
}
#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageA(to: u32, m: u32, w: usize, l: isize) -> i32 {
    PostThreadMessageW(to, m, w, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn PostQuitMessage(code: i32) {
    state().mine().quit = Some(code as usize);
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMessageTime() -> i32 {
    state().mine().time as i32
}
#[unsafe(no_mangle)]
pub extern "system" fn GetMessagePos() -> u32 {
    let at = state().mine().at;
    pack(at.x, at.y) as u32
}
constant! {
    GetMessageExtraInfo() -> isize = 0;
    SetMessageExtraInfo(isize) -> isize = 0;
    SetMessageQueue(i32) -> i32 = 1;
    AttachThreadInput(u32, u32, i32) -> i32 = 1;
    IsGUIThread(i32) -> i32 = 1;
}

// ---- relógios ----

#[unsafe(no_mangle)]
pub extern "system" fn SetTimer(hwnd: Hwnd, id: usize, ms: u32, proc: usize) -> usize {
    start_timer(hwnd, id, ms, proc, false)
}
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemTimer(hwnd: Hwnd, id: usize, ms: u32, proc: usize) -> usize {
    start_timer(hwnd, id, ms, proc, true)
}
fn start_timer(hwnd: Hwnd, id: usize, ms: u32, proc: usize, system: bool) -> usize {
    let mut s = state();
    let owner = match s.windows.get(&hwnd) {
        Some(w) => w.thread,
        None if hwnd == 0 => thread(),
        None => return fail(INVALID_WINDOW) as usize,
    };
    let period = ms.clamp(10, i32::MAX as u32);
    let due = now().wrapping_add(period);
    let mut id = id;
    if hwnd == 0 {
        // Sem janela, o número é escolhido aqui, a não ser que já exista.
        if !s.queue(owner).timers.iter().any(|t| t.hwnd == 0 && t.id == id) {
            id = s.handle();
        }
    }
    let q = s.queue(owner);
    q.timers.retain(|t| (t.hwnd, t.id, t.system) != (hwnd, id, system));
    q.timers.push(Timer { hwnd, id, period, due, proc, system });
    s.signal(owner);
    if hwnd == 0 { id } else { id.max(1) }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetCoalescableTimer(hwnd: Hwnd, id: usize, ms: u32, proc: usize, _: u32) -> usize {
    SetTimer(hwnd, id, ms, proc)
}
#[unsafe(no_mangle)]
pub extern "system" fn KillTimer(hwnd: Hwnd, id: usize) -> i32 {
    stop_timer(hwnd, id, false)
}
#[unsafe(no_mangle)]
pub extern "system" fn KillSystemTimer(hwnd: Hwnd, id: usize) -> i32 {
    stop_timer(hwnd, id, true)
}
fn stop_timer(hwnd: Hwnd, id: usize, system: bool) -> i32 {
    let mut s = state();
    let owner = s.windows.get(&hwnd).map_or_else(thread, |w| w.thread);
    let q = s.queue(owner);
    let before = q.timers.len();
    q.timers.retain(|t| (t.hwnd, t.id, t.system) != (hwnd, id, system));
    (q.timers.len() != before).into()
}
