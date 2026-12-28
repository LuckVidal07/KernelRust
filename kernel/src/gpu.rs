//! Placa de vídeo virtual (virtio-gpu), conforme a especificação virtio.
//!
//! A tela é uma área da memória do kernel. O relógio manda ao hospedeiro só as linhas que
//! mudaram, sem esperar pela resposta. Os outros comandos são feitos um por vez.

use crate::arch::timer;
use crate::sync::{Lock, Mutex, MutexGuard, wait};
use crate::virtio::{Device, Queue, SLOTS, Shared};
use crate::{console, mm};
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
const SLOT_COMMAND: usize = SLOTS - 1;

/// Parte da memória do hospedeiro que o kernel mapeia.
const WINDOW: u64 = 64 << 20;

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
}

impl From<venus::Malformed> for Error {
    fn from(_: venus::Malformed) -> Self {
        Self::Malformed
    }
}

/// O que a interrupção do relógio também usa.
struct Screen {
    queue: Queue,
    /// Largura e altura, depois que a tela estiver pronta.
    size: Option<(u32, u32)>,
}

static LINK: Lock<Option<Screen>> = Lock::new(None);
static DEVICE: Mutex<Option<Gpu>> = Mutex::new(None);

pub struct Gpu {
    dead: bool,
    next_resource: u32,
    next_fence: u64,
    /// Janela para a memória do hospedeiro, quando ele oferece Vulkan.
    window: Option<(u64, u64)>,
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
        if !wait(20 * timer::HZ, || queue(&mut |q| q.is_done(SLOT_COMMAND))) {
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

    fn new_resource(&mut self) -> u32 {
        self.next_resource += 1;
        self.next_resource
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

    pub fn create_context(&mut self, id: u32) -> Result<(), Error> {
        let mut words = [0u32; 18];
        words[0] = 5;
        words[1] = VENUS;
        words[2] = u32::from_le_bytes(*b"Fusa");
        words[3] = u32::from(b'o');
        self.simple(CONTEXT_CREATE, id, &words)
    }

    pub fn destroy_context(&mut self, id: u32) {
        let _ = self.simple(CONTEXT_DESTROY, id, &[]);
    }

    /// Envia comandos e espera o hospedeiro terminar de lê-los.
    pub fn submit(&mut self, context: u32, commands: Vec<u8>) -> Result<(), Error> {
        self.next_fence += 1;
        let fence = self.next_fence;
        let words = [SUBMIT, FENCED, fence as u32, (fence >> 32) as u32, context, 0, commands.len() as u32, 0];
        let request: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.command(&request, commands, OK_NO_DATA, 0).map(drop)
    }

    /// Mostra ao kernel memória do hospedeiro: uma área nova, se `memory` for zero, ou a
    /// memória do Vulkan com esse identificador.
    pub fn share(&mut self, context: u32, memory: u64, offset: u64, size: u64) -> Result<Blob, Error> {
        let (base, len) = self.window.ok_or(Error::Unsupported)?;
        let size = size.next_multiple_of(PAGE);
        if !offset.is_multiple_of(PAGE) || offset.checked_add(size).is_none_or(|end| end > len) {
            return Err(Error::NoMemory);
        }
        let resource = self.new_resource();
        let (m, s) = (memory, size);
        // Memória do hospedeiro, que se pode mapear.
        let words = [resource, 2, 1, 0, m as u32, (m >> 32) as u32, s as u32, (s >> 32) as u32];
        self.simple(CREATE_BLOB, context, &words)?;
        let blob = Blob { resource, virt: base + offset, len: size };
        let map = request(MAP_BLOB, 0, &[resource, 0, offset as u32, (offset >> 32) as u32]);
        let mapped = self
            .simple(CONTEXT_ATTACH, context, &[resource, 0])
            .and_then(|()| self.command(&map, Vec::new(), OK_MAP_INFO, HEADER + 4));
        match mapped {
            // A janela usa cache: outro tipo de memória daria leituras antigas.
            Ok(r) if word(&r, HEADER) & 0xf == CACHED => Ok(blob),
            Ok(_) => {
                self.unshare(blob);
                Err(Error::Unsupported)
            }
            Err(e) => {
                let _ = self.simple(RESOURCE_UNREF, 0, &[resource, 0]);
                Err(e)
            }
        }
    }

    pub fn unshare(&mut self, blob: Blob) {
        let _ = self.simple(UNMAP_BLOB, 0, &[blob.resource, 0]);
        let _ = self.simple(RESOURCE_UNREF, 0, &[blob.resource, 0]);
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

/// Memória do hospedeiro visível ao kernel.
pub struct Blob {
    resource: u32,
    virt: u64,
    len: u64,
}

impl Blob {
    pub fn resource(&self) -> u32 {
        self.resource
    }

    /// Copia o início da área. O hospedeiro pode mudá-la a qualquer momento, então o
    /// kernel só confia na cópia.
    pub fn read(&self, out: &mut [u32]) {
        let n = out.len().min(self.len as usize / 4);
        // SAFETY: área mapeada enquanto o `Blob` existir, e `n` cabe nela. Todo valor é
        // um `u32` válido.
        unsafe { out.as_mut_ptr().copy_from((self.virt) as *const u32, n) };
    }

    /// Apaga o primeiro valor, para reconhecer uma resposta que não chegou.
    pub fn clear_first(&mut self) {
        // SAFETY: idem.
        unsafe { (self.virt as *mut u32).write_volatile(u32::MAX) };
    }
}

/// Procura a placa e passa o console para ela.
pub fn init() -> Option<(u32, u32)> {
    let device = Device::find(GPU, F_VULKAN)?;
    let Some(queue) = device.start() else {
        device.reset();
        return None;
    };
    *LINK.lock() = Some(Screen { queue, size: None });
    let mut gpu =
        Gpu { dead: false, next_resource: SCREEN, next_fence: 0, window: None, pixels: Vec::new(), size: (0, 0) };
    if let Err(e) = gpu.start_screen() {
        crate::log!("virtio-gpu: tela recusada: {e:?}");
        // Parado, o dispositivo não lê mais a memória, que pode ser devolvida.
        if !device.reset() {
            core::mem::forget(gpu);
        }
        *LINK.lock() = None;
        return None;
    }
    if gpu.find_vulkan(&device)
        && let Some(Shared { phys, len }) = device.shared
    {
        let len = len.min(WINDOW);
        gpu.window = mm::map_shared(phys, len).map(|virt| (virt, len));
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
    device().as_ref().is_some_and(|g| g.window.is_some())
}

/// Manda à tela o que mudou, se a vez anterior já terminou. Chamado a cada tique, com
/// interrupções desligadas; não espera nem aloca.
pub fn refresh() {
    let mut link = LINK.lock();
    let Some(Screen { queue, size: Some((width, _)) }) = link.as_mut() else { return };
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
    let id = gpu.new_resource();
    let create = |gpu: &mut Gpu| gpu.simple(RESOURCE_CREATE_2D, 0, &[id, FORMAT, 16, 16]);
    updated
        && create(gpu).is_ok()
        && matches!(create(gpu), Err(Error::Refused(_)))
        && gpu.simple(RESOURCE_UNREF, 0, &[id, 0]).is_ok()
        && gpu.display().is_ok()
}
