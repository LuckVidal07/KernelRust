//! Placa de vídeo virtual (virtio-gpu), conforme a especificação virtio.
//!
//! A tela é uma área da memória do kernel. O relógio manda ao hospedeiro só as linhas que
//! mudaram, sem esperar pela resposta. Os outros comandos são feitos um por vez.
//!
//! Quem usa o Vulkan tem um `Client`, com contexto e lugar na fila só dele: se um deixar o
//! hospedeiro esperando, os outros e a tela continuam.

use crate::arch::timer;
use crate::sync::{Lock, Mutex, MutexGuard, wait};
use crate::virtio::{CLIENT_PIECES, CLIENTS, Device, Queue, Shared};
use crate::{console, mm, process};
use abi::MAX_SUBMIT;
use alloc::vec::Vec;
use base::bootinfo::{Framebuffer, PixelOrder};
use base::layout::PAGE;

/// Número da placa de vídeo na lista de dispositivos virtio.
const GPU: u16 = 16;

// Capacidades do dispositivo.
const F_3D: u64 = 1;
const F_BLOB: u64 = 1 << 3;
const F_CONTEXT_INIT: u64 = 1 << 4;
const F_VULKAN: u64 = F_3D | F_BLOB | F_CONTEXT_INIT;

const GET_DISPLAY_INFO: u32 = 0x100;
const RESOURCE_CREATE_2D: u32 = 0x101;
const RESOURCE_UNREF: u32 = 0x102;
const SET_SCANOUT: u32 = 0x103;
const RESOURCE_FLUSH: u32 = 0x104;
const TRANSFER_TO_HOST: u32 = 0x105;
const ATTACH_BACKING: u32 = 0x106;
const GET_CAPSET_INFO: u32 = 0x108;
const CREATE_BLOB: u32 = 0x10c;
const CONTEXT_CREATE: u32 = 0x200;
const CONTEXT_DESTROY: u32 = 0x201;
const CONTEXT_ATTACH: u32 = 0x202;
const SUBMIT: u32 = 0x207;
const MAP_BLOB: u32 = 0x208;
const UNMAP_BLOB: u32 = 0x209;

const OK_NO_DATA: u32 = 0x1100;
const OK_DISPLAY_INFO: u32 = 0x1101;
const OK_CAPSET_INFO: u32 = 0x1102;
const OK_MAP_INFO: u32 = 0x1106;

/// Protocolo Venus, que leva comandos do Vulkan.
const VENUS: u32 = 4;
const CACHED: u32 = 1;
/// Responder só depois de o hospedeiro processar o que foi enviado neste contexto.
const FENCED: u32 = 1 | 1 << 1;
/// Azul, verde, vermelho e um byte sem uso.
const FORMAT: u32 = 2;

const HEADER: usize = 24;
const SCREEN: u32 = 1;

// Lugares da fila.
const SLOT_TRANSFER: usize = 0;
const SLOT_FLUSH: usize = 1;
const SLOT_COMMAND: usize = 2;
const FIRST_CLIENT: usize = 3;
// Um envio que não começa no início de uma página ocupa uma a mais.
const _: () = assert!(MAX_SUBMIT / PAGE as usize + 1 <= CLIENT_PIECES);

/// Parte da memória do hospedeiro que o kernel usa.
const MAX_WINDOW: u64 = 1 << 30;
/// Áreas de cada cliente. Juntas, podem ocupar até metade da janela.
const MAX_BLOBS: usize = 128;
/// Prazo de um comando, em tiques.
const PATIENCE: u64 = 20 * timer::HZ;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Não há placa, ou ela não oferece o que foi pedido.
    Unsupported,
    /// O hospedeiro não respondeu; a placa deixa de ser usada.
    Timeout,
    /// Código de erro do hospedeiro.
    Refused(u32),
    NoMemory,
    /// O hospedeiro respondeu algo sem sentido.
    Malformed,
    /// Código de erro do Vulkan.
    Vulkan(i32),
    /// Clientes, áreas ou bytes demais.
    Limit,
    /// O contexto deste cliente parou de responder.
    Lost,
}

/// O que a interrupção do relógio também usa.
struct Screen {
    queue: Queue,
    /// Largura e altura, depois que a tela estiver pronta.
    size: Option<(u32, u32)>,
    last_fence: u64,
    /// Comandos de cada cliente que o hospedeiro ainda pode estar lendo.
    sent: [Vec<u8>; CLIENTS],
}

/// Onde o hospedeiro mostra a sua memória.
#[derive(Clone, Copy)]
struct Window {
    phys: u64,
    virt: u64,
    len: u64,
}

static LINK: Lock<Option<Screen>> = Lock::new(None);
static WINDOW: Lock<Option<Window>> = Lock::new(None);
static DEVICE: Mutex<Option<Gpu>> = Mutex::new(None);

pub struct Gpu {
    dead: bool,
    next_resource: u32,
    /// Contextos em uso.
    clients: [bool; CLIENTS],
    /// Partes da janela em uso, em ordem.
    taken: Vec<Blob>,
    /// Área mostrada na tela.
    pixels: Vec<u32>,
    size: (u32, u32),
}

fn request(kind: u32, context: u32, words: &[u32]) -> Vec<u8> {
    [kind, 0, 0, 0, context, 0].iter().chain(words).flat_map(|w| w.to_le_bytes()).collect()
}

fn word(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Trechos físicos de uma área do kernel, juntando os vizinhos.
fn pieces(virt: u64, len: usize) -> Option<Vec<(u64, u32)>> {
    let mut out: Vec<(u64, u32)> = Vec::new();
    let mut at = virt;
    let end = virt + len as u64;
    while at < end {
        let n = (PAGE - at % PAGE).min(end - at);
        let phys = mm::lookup(at & !(PAGE - 1))?.0 + at % PAGE;
        match out.last_mut() {
            Some((start, size)) if *start + u64::from(*size) == phys => *size += n as u32,
            _ => out.push((phys, n as u32)),
        }
        at += n;
    }
    Some(out)
}

impl Gpu {
    /// Envia um comando e devolve os primeiros `want` bytes da resposta, que deve ser do
    /// tipo `kind`.
    fn command(&mut self, request: &[u8], extra: Vec<u8>, kind: u32, want: usize) -> Result<Vec<u8>, Error> {
        if self.dead {
            return Err(Error::Timeout);
        }
        let list = pieces(extra.as_ptr() as u64, extra.len()).ok_or(Error::NoMemory)?;
        let queue = |f: &mut dyn FnMut(&mut Queue) -> bool| LINK.lock().as_mut().is_some_and(|s| f(&mut s.queue));
        if !queue(&mut |q| q.send(SLOT_COMMAND, request, &list).is_ok()) {
            return Err(Error::NoMemory);
        }
        if !wait(PATIENCE, || queue(&mut |q| q.is_done(SLOT_COMMAND))) {
            self.dead = true;
            // O hospedeiro ainda pode ler esta memória a qualquer momento.
            core::mem::forget(extra);
            return Err(Error::Timeout);
        }
        let link = LINK.lock();
        let answer = link.as_ref().ok_or(Error::Unsupported)?.queue.response(SLOT_COMMAND);
        match word(answer, 0) {
            k if k == kind => Ok(answer[..want.min(answer.len())].to_vec()),
            k => Err(Error::Refused(k)),
        }
    }

    fn simple(&mut self, kind: u32, context: u32, words: &[u32]) -> Result<(), Error> {
        self.command(&request(kind, context, words), Vec::new(), OK_NO_DATA, 0).map(drop)
    }

    /// Número nunca usado antes, para que um antigo não alcance a área de outro cliente.
    fn new_resource(&mut self) -> Result<u32, Error> {
        self.next_resource = self.next_resource.checked_add(1).ok_or(Error::Limit)?;
        Ok(self.next_resource)
    }

    /// Tamanho pedido pela janela da máquina virtual.
    fn display(&mut self) -> Result<(u32, u32), Error> {
        let r = self.command(&request(GET_DISPLAY_INFO, 0, &[]), Vec::new(), OK_DISPLAY_INFO, HEADER + 24)?;
        let (w, h, enabled) = (word(&r, HEADER + 8), word(&r, HEADER + 12), word(&r, HEADER + 16));
        let ok = enabled != 0 && (320..=7680).contains(&w) && (200..=4320).contains(&h);
        if ok { Ok((w, h)) } else { Err(Error::Unsupported) }
    }

    fn start_screen(&mut self) -> Result<(), Error> {
        let (w, h) = self.display()?;
        let count = w as usize * h as usize;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(|_| Error::NoMemory)?;
        pixels.resize(count, 0u32);
        let list = pieces(pixels.as_ptr() as u64, count * 4).ok_or(Error::NoMemory)?;
        let entries: Vec<u8> =
            list.iter().flat_map(|&(at, len)| [at.to_le_bytes(), u64::from(len).to_le_bytes()]).flatten().collect();
        self.pixels = pixels;
        self.size = (w, h);
        self.simple(RESOURCE_CREATE_2D, 0, &[SCREEN, FORMAT, w, h])?;
        let attach = request(ATTACH_BACKING, 0, &[SCREEN, list.len() as u32]);
        self.command(&attach, entries, OK_NO_DATA, 0)?;
        self.simple(SET_SCANOUT, 0, &[0, 0, w, h, 0, SCREEN])
    }

    /// O hospedeiro aceita comandos do Vulkan?
    fn find_vulkan(&mut self, device: &Device) -> bool {
        let count = device.config.get32(12).min(16);
        device.features & F_VULKAN == F_VULKAN
            && (0..count).any(|i| {
                self.command(&request(GET_CAPSET_INFO, 0, &[i, 0]), Vec::new(), OK_CAPSET_INFO, HEADER + 4)
                    .is_ok_and(|r| word(&r, HEADER) == VENUS)
            })
    }

    fn create_context(&mut self, id: u32) -> Result<(), Error> {
        let mut words = [0u32; 18];
        words[0] = 5;
        words[1] = VENUS;
        words[2] = u32::from_le_bytes(*b"Fusa");
        words[3] = u32::from(b'o');
        self.simple(CONTEXT_CREATE, id, &words)
    }

    /// Primeiro espaço livre da janela.
    fn room(&self, size: u64) -> Option<u64> {
        let mut at = 0;
        for b in &self.taken {
            if b.offset - at >= size {
                break;
            }
            at = b.offset + b.len;
        }
        let window = (*WINDOW.lock())?;
        (window.len - at >= size).then_some(at)
    }

    fn share(&mut self, context: u32, memory: u64, len: u64) -> Result<Blob, Error> {
        self.taken.try_reserve(1).map_err(|_| Error::NoMemory)?;
        let offset = self.room(len).ok_or(Error::Limit)?;
        let resource = self.new_resource()?;
        let split = |v: u64| [v as u32, (v >> 32) as u32];
        let ([m0, m1], [s0, s1], [o0, o1]) = (split(memory), split(len), split(offset));
        // Memória do hospedeiro, que se pode mapear.
        self.simple(CREATE_BLOB, context, &[resource, 2, 1, 0, m0, m1, s0, s1])?;
        let map = request(MAP_BLOB, 0, &[resource, 0, o0, o1]);
        let mapped = self
            .simple(CONTEXT_ATTACH, context, &[resource, 0])
            .and_then(|()| self.command(&map, Vec::new(), OK_MAP_INFO, HEADER + 4));
        let blob = Blob { resource, offset, len };
        match mapped {
            Ok(r) => {
                let at = self.taken.partition_point(|b| b.offset < offset);
                self.taken.insert(at, blob);
                // A janela usa cache: outro tipo de memória daria leituras antigas.
                if word(&r, HEADER) & 0xf == CACHED {
                    return Ok(blob);
                }
                self.unshare(blob);
                Err(Error::Unsupported)
            }
            Err(e) => {
                let _ = self.simple(RESOURCE_UNREF, 0, &[resource, 0]);
                Err(e)
            }
        }
    }

    fn unshare(&mut self, blob: Blob) {
        // Se o hospedeiro não a retirou, esta parte da janela não pode ser de mais ninguém.
        if self.simple(UNMAP_BLOB, 0, &[blob.resource, 0]).is_ok() {
            self.taken.retain(|b| b.resource != blob.resource);
        }
        let _ = self.simple(RESOURCE_UNREF, 0, &[blob.resource, 0]);
    }

    /// Libera o lugar de um cliente cujo último envio nunca terminou. No hospedeiro, um
    /// aviso posterior em um contexto de mesmo número conclui os anteriores.
    fn recover(&mut self, index: usize) -> bool {
        let id = context(index);
        if self.create_context(id).is_ok() {
            let fence = LINK.lock().as_mut().map_or(0, Screen::new_fence);
            let _ = self.command(&submission(id, fence, 0), Vec::new(), OK_NO_DATA, 0);
            let _ = self.simple(CONTEXT_DESTROY, id, &[]);
        }
        wait(timer::HZ, || finished(index))
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Mostra uma imagem do tamanho da tela. O console deve estar escondido.
    pub fn present(&mut self, image: &Blob) {
        let len = self.pixels.len();
        image.read(&mut self.pixels);
        console::mark_dirty(0, len as u32 / self.size.0);
    }
}

impl Screen {
    fn new_fence(&mut self) -> u64 {
        self.last_fence += 1;
        self.last_fence
    }
}

/// Contexto do cliente, no hospedeiro.
fn context(index: usize) -> u32 {
    index as u32 + 1
}

fn submission(context: u32, fence: u64, len: usize) -> Vec<u8> {
    let words = [SUBMIT, FENCED, fence as u32, (fence >> 32) as u32, context, 0, len as u32, 0];
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// O último envio do cliente terminou? Se sim, devolve a memória dele.
fn finished(index: usize) -> bool {
    let commands = {
        let mut link = LINK.lock();
        let Some(s) = link.as_mut() else { return true };
        if !s.queue.is_done(FIRST_CLIENT + index) {
            return false;
        }
        core::mem::take(&mut s.sent[index])
    };
    drop(commands); // fora da trava
    true
}

/// Quem usa o Vulkan do hospedeiro: um contexto e as áreas dele. Ao ser descartado, devolve
/// tudo; nada pode mais apontar para as áreas.
pub struct Client {
    index: usize,
    lost: bool,
    blobs: Vec<Blob>,
}

impl Client {
    pub fn open() -> Result<Self, Error> {
        if !has_vulkan() {
            return Err(Error::Unsupported);
        }
        let mut device = device();
        let gpu = device.as_mut().ok_or(Error::Unsupported)?;
        let index = (0..CLIENTS).find(|&i| !gpu.clients[i] && finished(i)).ok_or(Error::Limit)?;
        gpu.create_context(context(index))?;
        gpu.clients[index] = true;
        Ok(Self { index, lost: false, blobs: Vec::new() })
    }

    /// Envia comandos e espera o hospedeiro terminar de lê-los. Os outros clientes não
    /// esperam por este.
    pub fn submit(&mut self, commands: Vec<u8>) -> Result<(), Error> {
        if self.lost {
            return Err(Error::Lost);
        }
        if commands.is_empty() || commands.len() > MAX_SUBMIT {
            return Err(Error::Limit);
        }
        let list = pieces(commands.as_ptr() as u64, commands.len()).ok_or(Error::NoMemory)?;
        {
            let mut link = LINK.lock();
            let s = link.as_mut().ok_or(Error::Unsupported)?;
            let request = submission(context(self.index), s.new_fence(), commands.len());
            s.queue.send(FIRST_CLIENT + self.index, &request, &list).map_err(|_| Error::Limit)?;
            // Já vazio: o envio anterior terminou.
            s.sent[self.index] = commands;
        }
        // Quem foi encerrado não espera até o fim do prazo.
        let mut done = false;
        wait(PATIENCE, || {
            done = finished(self.index);
            done || process::stopping()
        });
        if !done {
            self.lost = true;
            return Err(Error::Lost);
        }
        let link = LINK.lock();
        match word(link.as_ref().ok_or(Error::Unsupported)?.queue.response(FIRST_CLIENT + self.index), 0) {
            OK_NO_DATA => Ok(()),
            k => Err(Error::Refused(k)),
        }
    }

    /// Mostra ao kernel memória do hospedeiro: uma área nova, se `memory` for zero, ou a
    /// memória do Vulkan com esse identificador neste contexto.
    pub fn share(&mut self, memory: u64, size: u64) -> Result<Blob, Error> {
        // O hospedeiro inteiro pararia à espera de um contexto que não responde.
        if self.lost {
            return Err(Error::Lost);
        }
        let limit = WINDOW.lock().ok_or(Error::Unsupported)?.len / 2;
        let used: u64 = self.blobs.iter().map(|b| b.len).sum();
        let size = size.checked_next_multiple_of(PAGE).filter(|&s| s <= limit - used).ok_or(Error::Limit)?;
        if size == 0 || self.blobs.len() >= MAX_BLOBS {
            return Err(Error::Limit);
        }
        self.blobs.try_reserve(1).map_err(|_| Error::NoMemory)?;
        let blob = device().as_mut().ok_or(Error::Unsupported)?.share(context(self.index), memory, size)?;
        self.blobs.push(blob);
        Ok(blob)
    }

    /// Devolve uma área. Nada pode mais apontar para ela.
    pub fn unshare(&mut self, blob: Blob) {
        let Some(i) = self.blobs.iter().position(|b| b.resource == blob.resource) else { return };
        self.blobs.swap_remove(i);
        if let Some(gpu) = device().as_mut() {
            gpu.unshare(blob);
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let mut device = device();
        let Some(gpu) = device.as_mut() else { return };
        for blob in core::mem::take(&mut self.blobs) {
            gpu.unshare(blob);
        }
        // Destruir o contexto destrói no hospedeiro todos os objetos dele.
        let destroyed = gpu.simple(CONTEXT_DESTROY, context(self.index), &[]).is_ok();
        if !finished(self.index) && !gpu.recover(self.index) {
            crate::log!("virtio-gpu: um contexto parou de responder e fica fora de uso");
        }
        // Se o último envio não terminou, `open` não escolhe este lugar.
        gpu.clients[self.index] = !destroyed;
    }
}

/// Memória do hospedeiro em uma parte da janela, válida enquanto o cliente a mantiver.
#[derive(Clone, Copy)]
pub struct Blob {
    pub resource: u32,
    offset: u64,
    pub len: u64,
}

impl Blob {
    pub fn phys(&self) -> u64 {
        WINDOW.lock().map_or(0, |w| w.phys + self.offset)
    }

    /// Copia o início da área. O hospedeiro pode mudá-la a qualquer momento, então o
    /// kernel só confia na cópia.
    pub fn read(&self, out: &mut [u32]) {
        let n = out.len().min(self.len as usize / 4);
        let from = window_ptr(self.phys());
        // SAFETY: a janela fica mapeada para sempre, e `n` cabe na área. Todo valor é um
        // `u32` válido.
        unsafe { out.as_mut_ptr().copy_from(from.cast(), n) };
    }

    /// Apaga o primeiro valor, para reconhecer uma resposta que não chegou.
    pub fn clear_first(&self) {
        // SAFETY: idem.
        unsafe { window_ptr(self.phys()).cast::<u32>().write_volatile(u32::MAX) };
    }
}

/// Por onde o kernel vê um endereço físico da janela.
pub fn window_ptr(phys: u64) -> *mut u8 {
    let w = WINDOW.lock().expect("endereço fora da RAM sem placa de vídeo");
    assert!(phys >= w.phys && phys - w.phys < w.len, "endereço fora da janela da placa");
    (w.virt + (phys - w.phys)) as *mut u8
}

/// Clientes e áreas em uso, para o autoteste.
pub fn usage() -> (usize, usize) {
    device().as_ref().map_or((0, 0), |g| (g.clients.iter().filter(|c| **c).count(), g.taken.len()))
}

/// Procura a placa e passa o console para ela.
pub fn init() -> Option<(u32, u32)> {
    let device = Device::find(GPU, F_VULKAN)?;
    let Some(queue) = device.start() else {
        device.reset();
        return None;
    };
    let clients = queue.has_clients();
    *LINK.lock() = Some(Screen { queue, size: None, last_fence: 0, sent: [const { Vec::new() }; CLIENTS] });
    let mut gpu = Gpu {
        dead: false,
        next_resource: SCREEN,
        clients: [false; CLIENTS],
        taken: Vec::new(),
        pixels: Vec::new(),
        size: (0, 0),
    };
    if let Err(e) = gpu.start_screen() {
        crate::log!("virtio-gpu: tela recusada: {e:?}");
        // Parado, o dispositivo não lê mais a memória, que pode ser devolvida.
        if !device.reset() {
            core::mem::forget(gpu);
        }
        *LINK.lock() = None;
        return None;
    }
    if clients
        && gpu.find_vulkan(&device)
        && let Some(Shared { phys, len }) = device.shared.filter(|s| s.phys.is_multiple_of(PAGE))
    {
        let len = len.min(MAX_WINDOW) & !(PAGE - 1);
        *WINDOW.lock() = mm::map_shared(phys, len).map(|virt| Window { phys, virt, len });
    }
    let (width, height) = gpu.size;
    let size = gpu.pixels.len() as u64 * 4;
    let virt = gpu.pixels.as_mut_ptr() as u64;
    console::attach(&Framebuffer { virt, size, width, height, stride: width, order: PixelOrder::Bgr });
    if let Some(s) = LINK.lock().as_mut() {
        s.size = Some((width, height));
    }
    *DEVICE.lock() = Some(gpu);
    Some((width, height))
}

/// A placa, para uma sequência de comandos.
pub fn device() -> MutexGuard<'static, Option<Gpu>> {
    DEVICE.lock()
}

pub fn present() -> bool {
    device().is_some()
}

pub fn has_vulkan() -> bool {
    WINDOW.lock().is_some()
}

/// Manda à tela o que mudou, se a vez anterior já terminou. Chamado a cada tique, com
/// interrupções desligadas; não espera nem aloca.
pub fn refresh() {
    let mut link = LINK.lock();
    let Some(Screen { queue, size: Some((width, _)), .. }) = link.as_mut() else { return };
    if !queue.is_done(SLOT_TRANSFER) || !queue.is_done(SLOT_FLUSH) {
        return;
    }
    let Some((first, end)) = console::take_dirty() else { return };
    let w = *width;
    let rows = end - first;
    let offset = u64::from(first) * u64::from(w) * 4;
    let transfer =
        [TRANSFER_TO_HOST, 0, 0, 0, 0, 0, 0, first, w, rows, offset as u32, (offset >> 32) as u32, SCREEN, 0];
    let flush = [RESOURCE_FLUSH, 0, 0, 0, 0, 0, 0, first, w, rows, SCREEN, 0];
    let _ = queue.send(SLOT_TRANSFER, &bytes::<56>(&transfer), &[]);
    let _ = queue.send(SLOT_FLUSH, &bytes::<48>(&flush), &[]);
}

/// Os mesmos valores em bytes, sem alocar.
fn bytes<const N: usize>(words: &[u32]) -> [u8; N] {
    let mut out = [0; N];
    for (o, w) in out.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *o = w.to_le_bytes();
    }
    out
}

/// Última atualização antes de o kernel parar. Espera pouco, sem depender do relógio.
///
/// # Safety
/// Ver `Lock::force_unlock`.
pub unsafe fn refresh_and_stop() {
    // SAFETY: repassado a quem chama.
    unsafe { LINK.force_unlock() };
    // A primeira vez pode encontrar uma atualização anterior em andamento.
    for _ in 0..2 {
        refresh();
        for _ in 0..50_000_000 {
            let done =
                LINK.lock().as_mut().is_none_or(|s| s.queue.is_done(SLOT_TRANSFER) && s.queue.is_done(SLOT_FLUSH));
            if done {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

/// Para o autoteste: a tela aceita atualizações, e um pedido inválido é recusado sem
/// atrapalhar os seguintes.
pub fn check() -> bool {
    console::mark_dirty(0, 1);
    let updated = wait(2 * timer::HZ, || !console::is_dirty())
        && wait(2 * timer::HZ, || LINK.lock().as_mut().is_some_and(|s| s.queue.is_done(SLOT_FLUSH)))
        && LINK.lock().as_ref().is_some_and(|s| {
            [SLOT_TRANSFER, SLOT_FLUSH].into_iter().all(|slot| word(s.queue.response(slot), 0) == OK_NO_DATA)
        });
    let mut device = device();
    let Some(gpu) = device.as_mut() else { return false };
    let Ok(id) = gpu.new_resource() else { return false };
    let create = |gpu: &mut Gpu| gpu.simple(RESOURCE_CREATE_2D, 0, &[id, FORMAT, 16, 16]);
    updated
        && create(gpu).is_ok()
        && matches!(create(gpu), Err(Error::Refused(_)))
        && gpu.simple(RESOURCE_UNREF, 0, &[id, 0]).is_ok()
        && gpu.display().is_ok()
}
