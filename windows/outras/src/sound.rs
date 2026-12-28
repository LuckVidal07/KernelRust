//! O que `winmm` e WASAPI têm em comum: as filas do kernel e a thread que as acompanha.

use alloc::sync::Arc;
use alloc::vec::Vec;
use apoio::lock::Section;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};
use ntabi::sound as op;
use ondas::Frame;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn FusaoSound(op: u32, a: u64, b: u64, c: u64) -> u32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateThread(
        sec: usize,
        stack: usize,
        f: unsafe extern "system" fn(usize) -> u32,
        arg: usize,
        flags: u32,
        id: *mut u32,
    ) -> usize;
    pub fn Sleep(ms: u32);
}

/// Um valor que só uma thread usa por vez.
pub struct Locked<T>(Section, UnsafeCell<T>);
// SAFETY: o valor só é alcançado com a trava.
unsafe impl<T: Send> Sync for Locked<T> {}
// SAFETY: idem.
unsafe impl<T: Send> Send for Locked<T> {}
impl<T> Locked<T> {
    pub const fn new(v: T) -> Self {
        Self(Section::new(), UnsafeCell::new(v))
    }
    /// `f` não pode chamar o programa nem voltar a esta trava.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let _guard = self.0.lock();
        // SAFETY: a trava é nossa, e `f` não volta aqui.
        f(unsafe { &mut *self.1.get() })
    }
}

/// Uma fila de som do kernel, fechada com ela.
pub struct Queue {
    id: u32,
    /// Quanto já foi entregue.
    given: UnsafeCell<u64>,
}
// SAFETY: `given` só é usado por quem segura a trava do dono da fila; ver `write`.
unsafe impl Sync for Queue {}

impl Queue {
    /// `None` sem placa de som, ou com filas demais.
    pub fn open(size: usize) -> Option<Self> {
        let mut id = 0u32;
        // SAFETY: a variável recebe o número da fila.
        let ok = unsafe { FusaoSound(op::OPEN, size as u64, (&raw mut id).addr() as u64, 0) } == 0;
        ok.then_some(Self { id, given: UnsafeCell::new(0) })
    }

    /// Entrega o que couber e devolve quanto foi.
    ///
    /// # Safety
    /// Uma thread por vez, também em relação a `clear`.
    pub unsafe fn write(&self, frames: &[Frame]) -> usize {
        let mut total = 0;
        for part in frames.chunks(op::MAX_WRITE as usize) {
            let mut done = 0u32;
            let which = u64::from(self.id) | (part.len() as u64) << 32;
            // SAFETY: o kernel só lê `part` e só escreve em `done`.
            unsafe { FusaoSound(op::WRITE, which, part.as_ptr().addr() as u64, (&raw mut done).addr() as u64) };
            total += done as usize;
            if (done as usize) < part.len() {
                break;
            }
        }
        // SAFETY: garantido por quem chama.
        unsafe { *self.given.get() += total as u64 };
        total
    }

    /// Já tocou tudo que recebeu?
    ///
    /// # Safety
    /// Como em `write`.
    pub unsafe fn finished(&self, played: u64) -> bool {
        // SAFETY: garantido por quem chama.
        played >= unsafe { *self.given.get() }
    }

    /// Amostras à espera e já tocadas.
    pub fn state(&self) -> [u64; 2] {
        let mut out = [0; 2];
        // SAFETY: o kernel escreve nas duas posições.
        unsafe { FusaoSound(op::STATE, self.id.into(), (&raw mut out).addr() as u64, 0) };
        out
    }

    fn control(&self, what: u64, value: u64) {
        // SAFETY: não usa a memória do programa.
        unsafe { FusaoSound(op::CONTROL, self.id.into(), what, value) };
    }
    pub fn play(&self) {
        self.control(op::PLAY, 0);
    }
    pub fn pause(&self) {
        self.control(op::PAUSE, 0);
    }
    /// De 0 a 1 em cada canal.
    pub fn volume(&self, v: [f32; 2]) {
        // A conversão limita os valores fora do lugar.
        let [l, r] = v.map(|v| u64::from((v.min(1.0) * 256.0) as u16));
        self.control(op::VOLUME, l | r << 32);
    }

    /// Esquece o que não tocou, com a fila parada. Devolve quanto dela já saiu para a placa.
    ///
    /// # Safety
    /// Como em `write`.
    pub unsafe fn clear(&self) -> u64 {
        let [waiting, _] = self.state();
        self.control(op::CLEAR, 0);
        // SAFETY: garantido por quem chama.
        unsafe {
            *self.given.get() -= waiting;
            *self.given.get()
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: não usa a memória do programa.
        unsafe { FusaoSound(op::CLOSE, self.id.into(), 0, 0) };
    }
}

/// Há placa de som?
pub fn present() -> bool {
    static FOUND: AtomicBool = AtomicBool::new(false);
    if !FOUND.load(Ordering::Relaxed) && Queue::open(1).is_some() {
        FOUND.store(true, Ordering::Relaxed);
    }
    FOUND.load(Ordering::Relaxed)
}

/// Algo a fazer a cada 10 ms, fora das threads do programa.
pub trait Player: Send + Sync {
    /// `false` quando acabar.
    fn pulse(&self) -> bool;
}

struct Pump {
    players: Vec<Arc<dyn Player>>,
    running: bool,
}
static PUMP: Locked<Pump> = Locked::new(Pump { players: Vec::new(), running: false });

/// Passa a acompanhar `player`, se já não acompanhar.
pub fn follow(player: Arc<dyn Player>) {
    let start = PUMP.with(|p| {
        if !p.players.iter().any(|o| Arc::ptr_eq(o, &player)) {
            p.players.push(player);
        }
        !core::mem::replace(&mut p.running, true)
    });
    if start {
        // SAFETY: a função existe enquanto o processo viver: esta DLL nunca é retirada.
        let h = unsafe { CreateThread(0, 0, pump, 0, 0, core::ptr::null_mut()) };
        if h == 0 {
            PUMP.with(|p| p.running = false);
        } else {
            // SAFETY: a thread segue sem ele.
            unsafe { crate::crypt32::CloseHandle(h) };
        }
    }
}

unsafe extern "system" fn pump(_: usize) -> u32 {
    loop {
        // Uma cópia: quem é avisado pode pedir para acompanhar outros.
        let now = PUMP.with(|p| {
            p.running = !p.players.is_empty();
            p.running.then(|| p.players.clone())
        });
        let Some(now) = now else { return 0 };
        for player in now {
            if !player.pulse() {
                PUMP.with(|p| p.players.retain(|o| !Arc::ptr_eq(o, &player)));
                // Pode ter recomeçado entre o aviso e a retirada.
                if player.pulse() {
                    PUMP.with(|p| p.players.push(player));
                }
            }
        }
        // Metade do período: acorda no próximo tique do relógio, que anda de 10 em 10 ms. Com
        // o período inteiro perderia um a cada dois, e quem entrega um pedaço por aviso (o
        // SDL, por exemplo) tocaria pela metade.
        // SAFETY: chamada simples.
        unsafe { Sleep(5) };
    }
}

/// Lê o formato que um programa entrega, sem passar do tamanho que ele diz ter.
///
/// # Safety
/// `p` é nulo ou aponta para um `WAVEFORMATEX`, ou para um `PCMWAVEFORMAT` se for PCM.
pub unsafe fn format(p: *const u8) -> Option<ondas::Format> {
    if p.is_null() {
        return None;
    }
    // SAFETY: contrato de quem chama: só o formato extensível tem mais de 18 bytes.
    unsafe {
        let extended = p.cast::<u16>().read_unaligned() == 0xfffe && p.add(16).cast::<u16>().read_unaligned() >= 22;
        let len = if extended { ondas::Format::LARGEST } else { 16 };
        ondas::Format::parse(core::slice::from_raw_parts(p, len))
    }
}
