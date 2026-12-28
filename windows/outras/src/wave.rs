//! Som como nos Windows antigos (`winmm`): `waveOut*`, `PlaySound` e os relógios.

use crate::crypt32::read;
use crate::sound::{self, Locked, Player, Queue, Sleep, follow};
use crate::{GetProcAddress, LoadLibraryA};
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use ondas::{Converter, Frame};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
    fn SetEvent(h: u64) -> i32;
    fn FindResourceW(module: usize, name: *const u16, kind: *const u16) -> usize;
    fn LoadResource(module: usize, entry: usize) -> usize;
    fn SizeofResource(module: usize, entry: usize) -> u32;
}

const OK: u32 = 0;
const BAD_DEVICE: u32 = 2;
const BAD_HANDLE: u32 = 5;
const NO_DRIVER: u32 = 6;
const NOT_SUPPORTED: u32 = 8;
const BAD_ARGUMENT: u32 = 11;
const BAD_FORMAT: u32 = 32;
const STILL_PLAYING: u32 = 33;
const NOT_PREPARED: u32 = 34;

/// Fica à frente no kernel: 100 ms. O resto espera aqui.
const AHEAD: usize = 4800;

#[repr(C)]
pub struct Header {
    data: *const u8,
    len: u32,
    recorded: u32,
    user: usize,
    flags: AtomicU32,
    loops: u32,
    next: usize,
    reserved: usize,
}
const DONE: u32 = 1;
const PREPARED: u32 = 2;
const LOOP: u32 = 4 | 8;
const IN_QUEUE: u32 = 16;

/// Como o programa quer ser avisado.
#[derive(Clone, Copy)]
struct Notice {
    kind: u32,
    target: usize,
    instance: usize,
}
const OPENED: u32 = 0x3bb;
const CLOSED: u32 = 0x3bc;
const FINISHED: u32 = 0x3bd;

impl Notice {
    /// Chama o programa: nenhuma trava pode estar presa.
    fn send(self, wave: usize, message: u32, header: usize) {
        type Post = unsafe extern "system" fn(usize, u32, usize, usize) -> i32;
        let post = |name: &[u8]| {
            // SAFETY: textos terminados em zero; as duas funções têm esta assinatura.
            unsafe {
                let f = GetProcAddress(LoadLibraryA(c"user32.dll".as_ptr().cast()), name.as_ptr());
                if f != 0 {
                    core::mem::transmute::<usize, Post>(f)(self.target, message, wave, header);
                }
            }
        };
        match self.kind {
            1 => post(b"PostMessageW\0"),
            2 => post(b"PostThreadMessageW\0"),
            3 if self.target != 0 => {
                type Callback = unsafe extern "system" fn(usize, u32, usize, usize, usize);
                // SAFETY: contrato de `waveOutOpen`: é uma função do programa com esta assinatura.
                unsafe {
                    core::mem::transmute::<usize, Callback>(self.target)(wave, message, self.instance, header, 0)
                };
            }
            // SAFETY: chamada simples.
            5 => _ = unsafe { SetEvent(self.target as u64) },
            _ => {}
        }
    }
}

struct State {
    converter: Converter,
    /// Já convertidas, mas ainda não entregues ao kernel.
    ready: VecDeque<Frame>,
    /// Cabeçalhos na fila e quando cada um acaba, em amostras tocadas.
    headers: VecDeque<(usize, u64)>,
    total: u64,
    /// Amostras recebidas do programa desde `start`.
    received: u64,
    /// O que já tinha tocado no último `waveOutReset`.
    start: u64,
    paused: bool,
    closed: bool,
    volume: u32,
}

struct Wave {
    handle: usize,
    queue: Queue,
    notice: Notice,
    state: Locked<State>,
}

static WAVES: Locked<Vec<Arc<Wave>>> = Locked::new(Vec::new());

fn find(handle: usize) -> Option<Arc<Wave>> {
    WAVES.with(|w| w.iter().find(|w| w.handle == handle).cloned())
}

impl Wave {
    fn feed(&self, s: &mut State) {
        while !s.ready.is_empty() {
            let (first, _) = s.ready.as_slices();
            // SAFETY: a trava do estado está presa.
            let n = unsafe { self.queue.write(first) };
            s.ready.drain(..n);
            if n == 0 {
                break;
            }
        }
    }
    /// Devolve ao programa um cabeçalho que saiu da fila.
    fn finish(&self, header: usize) {
        // SAFETY: contrato de `waveOutWrite`: o cabeçalho continua existindo até este aviso.
        let flags = unsafe { &(*(header as *const Header)).flags };
        flags.fetch_and(!IN_QUEUE, Ordering::Relaxed);
        flags.fetch_or(DONE, Ordering::Release);
        self.notice.send(self.handle, FINISHED, header);
    }
}

impl Player for Wave {
    fn pulse(&self) -> bool {
        let [_, played] = self.queue.state();
        let (done, more) = self.state.with(|s| {
            self.feed(s);
            let n = s.headers.iter().take_while(|h| h.1 <= played).count();
            let done: Vec<usize> = s.headers.drain(..n).map(|h| h.0).collect();
            (done, !s.closed && !s.headers.is_empty())
        });
        done.into_iter().for_each(|h| self.finish(h));
        more
    }
}

/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutOpen(
    out: *mut usize,
    device: u32,
    format: *const u8,
    target: usize,
    instance: usize,
    flags: u32,
) -> u32 {
    const QUERY: u32 = 1;
    static NEXT: AtomicUsize = AtomicUsize::new(0x5000);
    if !sound::present() {
        return NO_DRIVER;
    }
    // WAVE_MAPPER escolhe o único que há.
    if device != 0 && device != u32::MAX {
        return BAD_DEVICE;
    }
    // SAFETY: contrato da função.
    let Some(format) = (unsafe { sound::format(format) }) else { return BAD_FORMAT };
    if flags & QUERY != 0 {
        return OK;
    }
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    let Some(queue) = Queue::open(AHEAD) else { return NO_DRIVER };
    queue.play();
    let state = State {
        converter: Converter::new(format),
        ready: VecDeque::new(),
        headers: VecDeque::new(),
        total: 0,
        received: 0,
        start: 0,
        paused: false,
        closed: false,
        volume: u32::MAX,
    };
    let handle = NEXT.fetch_add(4, Ordering::Relaxed);
    let notice = Notice { kind: flags >> 16 & 7, target, instance };
    WAVES.with(|w| w.push(Arc::new(Wave { handle, queue, notice, state: Locked::new(state) })));
    // SAFETY: contrato da função.
    unsafe { out.write(handle) };
    notice.send(handle, OPENED, 0);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn waveOutClose(handle: usize) -> u32 {
    let Some(w) = find(handle) else { return BAD_HANDLE };
    if !w.state.with(|s| core::mem::replace(&mut s.closed, s.headers.is_empty()) || s.closed) {
        return STILL_PLAYING;
    }
    WAVES.with(|all| all.retain(|w| w.handle != handle));
    w.notice.send(handle, CLOSED, 0);
    OK
}

fn size_is_wrong(size: u32) -> bool {
    size < size_of::<Header>() as u32
}

/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutPrepareHeader(handle: usize, header: *const Header, size: u32) -> u32 {
    if find(handle).is_none() {
        return BAD_HANDLE;
    }
    if header.is_null() || size_is_wrong(size) {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função.
    let flags = unsafe { &(*header).flags };
    flags.fetch_or(PREPARED, Ordering::Relaxed);
    flags.fetch_and(!(DONE | IN_QUEUE), Ordering::Relaxed);
    OK
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutUnprepareHeader(handle: usize, header: *const Header, size: u32) -> u32 {
    if find(handle).is_none() {
        return BAD_HANDLE;
    }
    if header.is_null() || size_is_wrong(size) {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função.
    let flags = unsafe { &(*header).flags };
    if flags.load(Ordering::Acquire) & IN_QUEUE != 0 {
        return STILL_PLAYING;
    }
    flags.fetch_and(!PREPARED, Ordering::Relaxed);
    flags.fetch_or(DONE, Ordering::Relaxed);
    OK
}

/// # Safety
/// Contrato da função do Windows: cabeçalho e dados ficam no lugar até o aviso de fim.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutWrite(handle: usize, header: *const Header, size: u32) -> u32 {
    /// Repetições de um mesmo trecho: até um minuto de uma vez.
    const LONGEST: usize = 60 * ondas::RATE as usize;
    let Some(w) = find(handle) else { return BAD_HANDLE };
    if header.is_null() || size_is_wrong(size) {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função.
    let h = unsafe { &*header };
    let flags = h.flags.load(Ordering::Acquire);
    if flags & PREPARED == 0 {
        return NOT_PREPARED;
    }
    if flags & IN_QUEUE != 0 {
        return STILL_PLAYING;
    }
    let data = if h.len == 0 {
        &[]
    } else if h.data.is_null() {
        return BAD_ARGUMENT;
    } else {
        // SAFETY: contrato da função.
        unsafe { core::slice::from_raw_parts(h.data, h.len as usize) }
    };
    h.flags.fetch_and(!DONE, Ordering::Relaxed);
    h.flags.fetch_or(IN_QUEUE, Ordering::Relaxed);
    w.state.with(|s| {
        let mut frames = Vec::new();
        let times = if flags & LOOP == LOOP { h.loops.max(1) } else { 1 };
        for _ in 0..times {
            s.converter.convert(data, &mut frames);
            s.received += (data.len() / s.converter.format().frame()) as u64;
            if frames.is_empty() || frames.len() > LONGEST {
                break;
            }
        }
        s.total += frames.len() as u64;
        s.ready.extend(frames);
        s.headers.push_back((header.addr(), s.total));
        w.feed(s);
    });
    follow(w);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn waveOutReset(handle: usize) -> u32 {
    let Some(w) = find(handle) else { return BAD_HANDLE };
    w.queue.pause();
    let headers = w.state.with(|s| {
        s.ready.clear();
        s.converter.reset();
        // SAFETY: a trava do estado está presa.
        s.start = unsafe { w.queue.clear() };
        s.total = s.start;
        s.received = 0;
        s.paused = false;
        core::mem::take(&mut s.headers)
    });
    w.queue.play();
    headers.into_iter().for_each(|h| w.finish(h.0));
    OK
}
#[unsafe(no_mangle)]
pub extern "system" fn waveOutPause(handle: usize) -> u32 {
    let Some(w) = find(handle) else { return BAD_HANDLE };
    w.state.with(|s| s.paused = true);
    w.queue.pause();
    OK
}
#[unsafe(no_mangle)]
pub extern "system" fn waveOutRestart(handle: usize) -> u32 {
    let Some(w) = find(handle) else { return BAD_HANDLE };
    w.state.with(|s| s.paused = false);
    w.queue.play();
    OK
}
#[unsafe(no_mangle)]
pub extern "system" fn waveOutBreakLoop(handle: usize) -> u32 {
    if find(handle).is_some() { OK } else { BAD_HANDLE }
}

/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetPosition(handle: usize, out: *mut [u32; 3], size: u32) -> u32 {
    const MILLISECONDS: u32 = 1;
    const SAMPLES: u32 = 2;
    const BYTES: u32 = 4;
    let Some(w) = find(handle) else { return BAD_HANDLE };
    if out.is_null() || size < 12 {
        return BAD_ARGUMENT;
    }
    let [_, played] = w.queue.state();
    w.state.with(|s| {
        // As últimas amostras ficam no conversor, à espera das próximas.
        let count = if played >= s.total { s.received } else { s.converter.back(played.saturating_sub(s.start)) };
        let f = s.converter.format();
        // SAFETY: contrato da função; `MMTIME` é um tipo seguido do valor.
        let time = unsafe { &mut *out };
        time[1] = match time[0] {
            MILLISECONDS => (count * 1000 / u64::from(f.rate)) as u32,
            SAMPLES => count as u32,
            _ => {
                time[0] = BYTES;
                (count * f.frame() as u64) as u32
            }
        };
    });
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn waveOutSetVolume(handle: usize, volume: u32) -> u32 {
    // Sem um som aberto, o programa quer mudar o volume do computador, que é do usuário.
    let Some(w) = find(handle) else { return if handle == 0 { OK } else { BAD_HANDLE } };
    w.state.with(|s| s.volume = volume);
    w.queue.volume([volume & 0xffff, volume >> 16].map(|v| v as f32 / 65535.0));
    OK
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetVolume(handle: usize, out: *mut u32) -> u32 {
    let volume = match find(handle) {
        Some(w) => w.state.with(|s| s.volume),
        None if handle == 0 => u32::MAX,
        None => return BAD_HANDLE,
    };
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função.
    unsafe { out.write(volume) };
    OK
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetID(handle: usize, out: *mut u32) -> u32 {
    if find(handle).is_none() || out.is_null() {
        return BAD_HANDLE;
    }
    // SAFETY: contrato da função.
    unsafe { out.write(0) };
    OK
}
#[unsafe(no_mangle)]
pub extern "system" fn waveOutGetNumDevs() -> u32 {
    sound::present().into()
}

/// `WAVEOUTCAPS`, com o nome em caracteres de `W` bytes.
///
/// # Safety
/// `out` tem lugar para `size` bytes.
unsafe fn capabilities<const W: usize>(device: usize, out: *mut u8, size: u32) -> u32 {
    /// Até 44,1 kHz, um ou dois canais, 8 ou 16 bits.
    const FORMATS: u32 = 0xfff;
    const VOLUME: u32 = 0x4 | 0x8;
    if !sound::present() || device != 0 && device as u32 != u32::MAX {
        return BAD_DEVICE;
    }
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    let mut b = [0u8; 84];
    // Versão do driver.
    b[4..8].copy_from_slice(&0x0a00u32.to_le_bytes());
    crate::wasapi::NAME.bytes().take(31).enumerate().for_each(|(i, c)| b[8 + i * W] = c);
    let rest = 8 + 32 * W;
    b[rest..rest + 4].copy_from_slice(&FORMATS.to_le_bytes());
    b[rest + 4..rest + 6].copy_from_slice(&2u16.to_le_bytes());
    b[rest + 8..rest + 12].copy_from_slice(&VOLUME.to_le_bytes());
    // SAFETY: garantido por quem chama.
    unsafe { out.copy_from_nonoverlapping(b.as_ptr(), (rest + 12).min(size as usize)) };
    OK
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetDevCapsW(device: usize, out: *mut u8, size: u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { capabilities::<2>(device, out, size) }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetDevCapsA(device: usize, out: *mut u8, size: u32) -> u32 {
    // SAFETY: contrato da função.
    unsafe { capabilities::<1>(device, out, size) }
}

fn explain(error: u32) -> &'static str {
    match error {
        OK => "Sem erros.",
        BAD_DEVICE => "Este aparelho de som não existe.",
        BAD_HANDLE => "Este som não está aberto.",
        NO_DRIVER => "Não há placa de som.",
        NOT_SUPPORTED => "O Fusao não oferece isto.",
        BAD_FORMAT => "Este formato de som não é aceito.",
        STILL_PLAYING => "O som ainda está tocando.",
        NOT_PREPARED => "Os dados não foram preparados.",
        _ => "Pedido inválido.",
    }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetErrorTextW(error: u32, out: *mut u16, cap: u32) -> u32 {
    if out.is_null() || cap == 0 {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função: há lugar para `cap` caracteres.
    let out = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    out.fill(0);
    out[..cap as usize - 1].iter_mut().zip(explain(error).encode_utf16()).for_each(|(o, c)| *o = c);
    OK
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn waveOutGetErrorTextA(error: u32, out: *mut u8, cap: u32) -> u32 {
    if out.is_null() || cap == 0 {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função: há lugar para `cap` caracteres.
    let out = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    out.fill(0);
    // Todos os acentos usados existem na página 1252, com o mesmo número do Unicode.
    out[..cap as usize - 1].iter_mut().zip(explain(error).chars()).for_each(|(o, c)| *o = c as u8);
    OK
}

// ---- PlaySound ----

struct Clip {
    queue: Queue,
    frames: Vec<Frame>,
    again: bool,
    at: Locked<usize>,
    stopped: AtomicBool,
}
impl Player for Clip {
    fn pulse(&self) -> bool {
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        let total = self.at.with(|at| {
            loop {
                if *at == self.frames.len() && self.again {
                    *at = 0;
                }
                // SAFETY: a trava de `at` está presa.
                let n = unsafe { self.queue.write(&self.frames[*at..]) };
                *at += n;
                if n == 0 || *at < self.frames.len() || !self.again {
                    break *at;
                }
            }
        });
        let playing = self.again || total < self.frames.len() || self.queue.state()[1] < total as u64;
        if !playing {
            self.stopped.store(true, Ordering::Release);
        }
        playing
    }
}
/// O último som pedido: só um toca por vez.
static CLIP: Locked<Option<Arc<Clip>>> = Locked::new(None);

fn play(new: Option<Clip>, wait: bool) -> bool {
    let old = CLIP.with(|c| c.take());
    if let Some(old) = old {
        old.queue.pause();
        old.stopped.store(true, Ordering::Release);
    }
    let Some(new) = new else { return true };
    let clip = Arc::new(new);
    CLIP.with(|c| *c = Some(clip.clone()));
    clip.pulse();
    clip.queue.play();
    follow(clip.clone());
    while wait && !clip.stopped.load(Ordering::Acquire) {
        // SAFETY: chamada simples.
        unsafe { Sleep(10) };
    }
    true
}

/// `find` procura um arquivo de som.
///
/// # Safety
/// `name` segue o contrato de `PlaySound`.
unsafe fn play_sound(name: *const u16, module: usize, flags: u32, find: impl FnOnce() -> Option<Vec<u8>>) -> i32 {
    const ASYNC: u32 = 1;
    const MEMORY: u32 = 4;
    const LOOP: u32 = 8;
    const NO_STOP: u32 = 0x10;
    const PURGE: u32 = 0x40;
    const ALIAS: u32 = 0x1_0000;
    const RESOURCE: u32 = 0x4_0000;
    if name.is_null() || flags & PURGE != 0 {
        return play(None, false).into();
    }
    if flags & NO_STOP != 0 && CLIP.with(|c| c.as_ref().is_some_and(|c| !c.stopped.load(Ordering::Acquire))) {
        return 0;
    }
    let file;
    let data = if flags & RESOURCE != 0 {
        let kind = [u16::from(b'W'), u16::from(b'A'), u16::from(b'V'), u16::from(b'E'), 0];
        // SAFETY: contrato de quem chama; o recurso fica na memória com o programa.
        unsafe {
            let entry = FindResourceW(module, name, kind.as_ptr());
            if entry == 0 {
                return 0;
            }
            core::slice::from_raw_parts(
                LoadResource(module, entry) as *const u8,
                SizeofResource(module, entry) as usize,
            )
        }
    } else if flags & MEMORY != 0 {
        // SAFETY: contrato de quem chama: um arquivo WAV inteiro, que diz o próprio tamanho.
        unsafe {
            let size = name.cast::<u32>().add(1).read_unaligned() as usize;
            core::slice::from_raw_parts(name.cast::<u8>(), size.saturating_add(8))
        }
    } else if flags & ALIAS != 0 {
        // Os sons do sistema: não há nenhum.
        return 0;
    } else {
        file = find().unwrap_or_default();
        &file
    };
    let Some((format, data)) = ondas::wav(data) else { return 0 };
    let Some(queue) = Queue::open(2 * AHEAD) else { return 0 };
    let mut frames = Vec::new();
    let mut converter = Converter::new(format);
    converter.convert(data, &mut frames);
    converter.finish(&mut frames);
    let background = flags & ASYNC != 0;
    let again = flags & LOOP != 0 && background && !frames.is_empty();
    let clip = Clip { queue, frames, again, at: Locked::new(0), stopped: AtomicBool::new(false) };
    play(Some(clip), !background).into()
}
/// Com a extensão, se ela faltar.
fn open_sound(name: &[u16]) -> Option<Vec<u8>> {
    const LARGEST: i64 = 256 << 20;
    let with = |end: &str| {
        let name: Vec<u16> = name.iter().copied().chain(end.encode_utf16()).chain([0]).collect();
        read(&name, LARGEST)
    };
    with("").or_else(|| with(".wav"))
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PlaySoundW(name: *const u16, module: usize, flags: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { play_sound(name, module, flags, || open_sound(wstr(name))) }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn PlaySoundA(name: *const u8, module: usize, flags: u32) -> i32 {
    const MEMORY: u32 = 4;
    // SAFETY: contrato da função. Números de recurso e dados na memória não são texto.
    unsafe {
        if name.addr() < 0x1_0000 || flags & MEMORY != 0 && flags & 0x4_0000 == 0 {
            return play_sound(name.cast(), module, flags, || None);
        }
        // UTF-8, a página de código dos programas no Fusao; o Latim-1 passa quase inteiro.
        let text = alloc::string::String::from_utf8_lossy(cstr(name));
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        play_sound(wide.as_ptr(), module, flags, || open_sound(&wide[..wide.len() - 1]))
    }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn sndPlaySoundW(name: *const u16, flags: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { PlaySoundW(name, 0, flags & 0x1f) }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn sndPlaySoundA(name: *const u8, flags: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { PlaySoundA(name, 0, flags & 0x1f) }
}

// ---- relógios ----

#[unsafe(no_mangle)]
pub extern "system" fn timeGetTime() -> u32 {
    // SAFETY: chamada simples.
    unsafe { GetTickCount() }
}
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn timeGetSystemTime(out: *mut [u32; 3], size: u32) -> u32 {
    if out.is_null() || size < 12 {
        return BAD_ARGUMENT;
    }
    // SAFETY: contrato da função. 1: em milissegundos.
    unsafe { out.write([1, timeGetTime(), 0]) };
    OK
}
/// O relógio do sistema anda de 10 em 10 ms, e pedir mais não muda isso.
///
/// # Safety
/// Contrato da função do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn timeGetDevCaps(out: *mut [u32; 2], size: u32) -> u32 {
    if out.is_null() || size < 8 {
        return 97; // TIMERR_NOCANDO
    }
    // SAFETY: contrato da função.
    unsafe { out.write([1, 1_000_000]) };
    0
}

struct Alarm {
    id: u32,
    period: u32,
    kind: u32,
    target: usize,
    user: usize,
    next: AtomicU32,
    ended: AtomicBool,
}
static ALARMS: Locked<Vec<Arc<Alarm>>> = Locked::new(Vec::new());

impl Player for Alarm {
    fn pulse(&self) -> bool {
        const PERIODIC: u32 = 1;
        const EVENT: u32 = 0x10 | 0x20;
        type Callback = unsafe extern "system" fn(u32, u32, usize, usize, usize);
        while !self.ended.load(Ordering::Acquire) {
            let next = self.next.load(Ordering::Relaxed);
            if (timeGetTime().wrapping_sub(next) as i32) < 0 {
                return true;
            }
            if self.kind & PERIODIC == 0 {
                self.ended.store(true, Ordering::Release);
                ALARMS.with(|a| a.retain(|a| a.id != self.id));
            }
            self.next.store(next.wrapping_add(self.period), Ordering::Relaxed);
            // SAFETY: contrato de `timeSetEvent`: um evento ou uma função com esta assinatura.
            unsafe {
                if self.kind & EVENT != 0 {
                    SetEvent(self.target as u64);
                } else {
                    core::mem::transmute::<usize, Callback>(self.target)(self.id, 0, self.user, 0, 0);
                }
            }
        }
        false
    }
}
/// Chama `target` depois de `delay` ms, uma vez ou sempre.
#[unsafe(no_mangle)]
pub extern "system" fn timeSetEvent(delay: u32, _resolution: u32, target: usize, user: usize, kind: u32) -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    if target == 0 || delay == 0 || delay > 1_000_000 {
        return 0;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let next = AtomicU32::new(timeGetTime().wrapping_add(delay));
    let alarm = Arc::new(Alarm { id, period: delay, kind, target, user, next, ended: AtomicBool::new(false) });
    ALARMS.with(|a| a.push(alarm.clone()));
    follow(alarm);
    id
}
#[unsafe(no_mangle)]
pub extern "system" fn timeKillEvent(id: u32) -> u32 {
    let alarm = ALARMS.with(|a| a.iter().position(|a| a.id == id).map(|i| a.remove(i)));
    let Some(alarm) = alarm else { return 97 };
    alarm.ended.store(true, Ordering::Release);
    0
}

// ---- o que não existe ----

const MCI_NO_DRIVER: u32 = 266; // MCIERR_CANNOT_LOAD_DRIVER
constant! {
    timeBeginPeriod(u32) -> u32 = 0;
    timeEndPeriod(u32) -> u32 = 0;
    waveOutMessage(usize, u32, usize, usize) -> u32 = NOT_SUPPORTED;
    waveOutGetPitch(usize, usize) -> u32 = NOT_SUPPORTED;
    waveOutSetPitch(usize, u32) -> u32 = NOT_SUPPORTED;
    waveOutGetPlaybackRate(usize, usize) -> u32 = NOT_SUPPORTED;
    waveOutSetPlaybackRate(usize, u32) -> u32 = NOT_SUPPORTED;
    // Os programas não ouvem o microfone.
    waveInGetNumDevs() -> u32 = 0;
    waveInGetDevCapsW(usize, usize, u32) -> u32 = BAD_DEVICE;
    waveInGetDevCapsA(usize, usize, u32) -> u32 = BAD_DEVICE;
    waveInGetErrorTextW(u32, usize, u32) -> u32 = NO_DRIVER;
    waveInOpen(usize, u32, usize, usize, usize, u32) -> u32 = NO_DRIVER;
    waveInClose(usize) -> u32 = BAD_HANDLE;
    waveInReset(usize) -> u32 = BAD_HANDLE;
    waveInStart(usize) -> u32 = BAD_HANDLE;
    waveInStop(usize) -> u32 = BAD_HANDLE;
    waveInPrepareHeader(usize, usize, u32) -> u32 = BAD_HANDLE;
    waveInUnprepareHeader(usize, usize, u32) -> u32 = BAD_HANDLE;
    waveInAddBuffer(usize, usize, u32) -> u32 = BAD_HANDLE;
    waveInMessage(usize, u32, usize, usize) -> u32 = NOT_SUPPORTED;
    midiOutGetNumDevs() -> u32 = 0;
    midiOutGetDevCapsW(usize, usize, u32) -> u32 = BAD_DEVICE;
    midiOutGetDevCapsA(usize, usize, u32) -> u32 = BAD_DEVICE;
    midiOutOpen(usize, u32, usize, usize, u32) -> u32 = NO_DRIVER;
    midiOutClose(usize) -> u32 = BAD_HANDLE;
    midiOutReset(usize) -> u32 = BAD_HANDLE;
    midiOutShortMsg(usize, u32) -> u32 = BAD_HANDLE;
    midiInGetNumDevs() -> u32 = 0;
    mixerGetNumDevs() -> u32 = 0;
    mixerOpen(usize, u32, usize, usize, u32) -> u32 = NO_DRIVER;
    mixerClose(usize) -> u32 = BAD_HANDLE;
    auxGetNumDevs() -> u32 = 0;
    mciSendCommandW(u32, u32, usize, usize) -> u32 = MCI_NO_DRIVER;
    mciSendCommandA(u32, u32, usize, usize) -> u32 = MCI_NO_DRIVER;
    mciSendStringW(usize, usize, u32, usize) -> u32 = MCI_NO_DRIVER;
    mciSendStringA(usize, usize, u32, usize) -> u32 = MCI_NO_DRIVER;
    mciGetErrorStringW(u32, usize, u32) -> i32 = 0;
    mciGetErrorStringA(u32, usize, u32) -> i32 = 0;
    mciGetDeviceIDW(usize) -> u32 = 0;
    mciGetDeviceIDA(usize) -> u32 = 0;
    joyGetNumDevs() -> u32 = 0;
    joyGetPos(u32, usize) -> u32 = NO_DRIVER;
    joyGetPosEx(u32, usize) -> u32 = NO_DRIVER;
    joyGetDevCapsW(usize, usize, u32) -> u32 = NO_DRIVER;
    joyGetDevCapsA(usize, usize, u32) -> u32 = NO_DRIVER;
    // As threads de som já recebem a vez a cada 10 ms (`avrt`).
    AvSetMmThreadCharacteristicsW(usize, usize) -> usize = 1;
    AvSetMmThreadCharacteristicsA(usize, usize) -> usize = 1;
    AvRevertMmThreadCharacteristics(usize) -> i32 = 1;
    AvSetMmThreadPriority(usize, i32) -> i32 = 1;
}
