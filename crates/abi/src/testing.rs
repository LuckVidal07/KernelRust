//! Kernel de mentira para testar as camadas no computador de desenvolvimento.

use crate::io::Locked;
use crate::section::{Backing, View};
use crate::sound::{Control, Frame as Sample, Queue, Sound, SoundError};
use crate::window::{Change, Desk, Event, Info, Options, PADS, Pad, PadState, Rect, WindowError, Windows};
use crate::{
    Common, ConsoleMode, Context, Fork, Host, Launch, LaunchError, Life, Mapping, MemError, Memory, Process, Prot,
    Services, Shared, Start, Video, VideoError,
};
use base::layout::{PAGE, USER_MIN, USER_TOP};
use fs::{FileId, Files, FsError, RamDisk, Volume};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// Os arquivos mapeados são de todo o processo: só um teste por vez pode mexer neles.
pub static FILES: Mutex<()> = Mutex::new(());

/// Quadros e arquivos de mentira para `Section`.
#[derive(Default)]
pub struct Frames(Mutex<State>);

#[derive(Default)]
struct State {
    used: usize,
    limit: Option<usize>,
    files: BTreeMap<u32, (Vec<u8>, usize)>,
}

#[repr(align(4096))]
struct Frame(#[allow(dead_code)] [u8; PAGE as usize]);

impl Frames {
    pub fn leak() -> &'static Self {
        Box::leak(Box::default())
    }
    pub fn used(&self) -> usize {
        self.0.lock().unwrap().used
    }
    pub fn limit(&self, frames: usize) {
        self.0.lock().unwrap().limit = Some(frames);
    }
    pub fn put(&self, file: FileId, data: Vec<u8>) {
        self.0.lock().unwrap().files.insert(file.0, (data, 0));
    }
    pub fn get(&self, file: FileId) -> Vec<u8> {
        self.0.lock().unwrap().files[&file.0].0.clone()
    }
    pub fn opens(&self, file: FileId) -> usize {
        self.0.lock().unwrap().files[&file.0].1
    }
}

impl Backing for Frames {
    fn alloc(&self) -> Option<u64> {
        let mut s = self.0.lock().unwrap();
        if s.limit.is_some_and(|l| s.used >= l) {
            return None;
        }
        s.used += 1;
        Some(Box::into_raw(Box::new(Frame([0; PAGE as usize]))) as u64)
    }
    fn free(&self, frame: u64) {
        self.0.lock().unwrap().used -= 1;
        // SAFETY: veio de `alloc`, e quem devolve não o usa mais.
        drop(unsafe { Box::from_raw(frame as *mut Frame) });
    }
    fn bytes(&self, frame: u64) -> *mut u8 {
        frame as *mut u8
    }
    fn load(&self, file: FileId, at: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let s = self.0.lock().unwrap();
        let data = s.files[&file.0].0.get(at as usize..).unwrap_or_default();
        let n = data.len().min(buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        Ok(n)
    }
    fn store(&self, file: FileId, at: u64, data: &[u8]) -> Result<(), FsError> {
        let mut s = self.0.lock().unwrap();
        let f = &mut s.files.get_mut(&file.0).unwrap().0;
        f.resize(f.len().max(at as usize + data.len()), 0);
        f[at as usize..][..data.len()].copy_from_slice(data);
        Ok(())
    }
    fn open(&self, file: FileId) -> Result<u64, FsError> {
        let mut s = self.0.lock().unwrap();
        let f = s.files.get_mut(&file.0).ok_or(FsError::NotFound)?;
        f.1 += 1;
        Ok(f.0.len() as u64)
    }
    fn close(&self, file: FileId) {
        self.0.lock().unwrap().files.get_mut(&file.0).unwrap().1 -= 1;
    }
}

enum Page {
    Own(Vec<u8>),
    /// Divide a página desta posição.
    Shown(Arc<View>, u64),
    /// Copiará a desta posição no primeiro uso.
    Copy(Arc<View>, u64),
}

pub struct Fake {
    pages: BTreeMap<u64, (Prot, Page)>,
    pub backing: &'static Frames,
    next: u64,
    pub files: Vec<(&'static str, &'static [u8])>,
    pub output: Vec<u8>,
    pub unknown: Vec<u64>,
    pub volume: Volume<RamDisk>,
    /// Thread que faz as próximas chamadas, e hora em que elas acontecem.
    pub thread: u32,
    pub now: u64,
    pub spawned: Vec<Start>,
    pub woken: Vec<u32>,
    pub context: Context,
    pub life: Arc<Life>,
    /// Processos criados por `launch` e `fork`, a partir do 200.
    pub children: Vec<Arc<Life>>,
    pub launched: Vec<(String, Vec<Vec<u8>>)>,
    pub forked: Vec<Box<dyn Process>>,
    pub notified: u32,
    /// Permissão de vídeo, e os comandos enviados desde que a placa foi aberta.
    pub may_use_video: bool,
    pub video: Option<Vec<Vec<u8>>>,
    /// O que foi pedido ao sistema de janelas, em texto, e o que `next` ainda vai entregar.
    pub windows: Vec<String>,
    pub events: VecDeque<(u32, Event)>,
    pub network: crate::net::Offline,
    pub affinity: u64,
    pub barriers: u32,
}

impl Default for Fake {
    fn default() -> Self {
        let mut disk = RamDisk(vec![0; 40 << 20]);
        fs::format(&mut disk, b"TESTE      ", 1, 0).unwrap();
        let volume = Volume::mount(disk).unwrap();
        Self {
            pages: BTreeMap::new(),
            backing: Frames::leak(),
            next: 0,
            files: vec![],
            output: vec![],
            unknown: vec![],
            volume,
            thread: 7,
            now: 0,
            spawned: vec![],
            woken: vec![],
            context: Context { general: [0; 16], rip: 0, flags: 0, float: [0; 512] },
            life: Life::new(7, 0, None),
            children: vec![],
            launched: vec![],
            forked: vec![],
            notified: 0,
            may_use_video: false,
            video: None,
            windows: vec![],
            events: VecDeque::new(),
            network: crate::net::Offline,
            affinity: 0xf,
            barriers: 0,
        }
    }
}

fn range(addr: u64, len: u64) -> Result<std::ops::Range<u64>, MemError> {
    let end = addr.checked_add(len).ok_or(MemError::BadAddress)?;
    let ok = addr >= USER_MIN && end <= USER_TOP && (addr | len).is_multiple_of(PAGE);
    if ok { Ok(addr / PAGE..end / PAGE) } else { Err(MemError::BadAddress) }
}

impl Fake {
    /// Bytes de uma página, com a permissão conferida por `allowed`.
    fn bytes(&mut self, addr: u64, allowed: impl FnOnce(Prot) -> bool) -> Result<*mut u8, MemError> {
        let (prot, page) = self.pages.get_mut(&(addr / PAGE)).ok_or(MemError::BadAddress)?;
        if !allowed(*prot) {
            return Err(MemError::BadAddress);
        }
        if let Page::Copy(view, offset) = page {
            let mut data = vec![0; PAGE as usize];
            if view.read(*offset, &mut data).map_err(|_| MemError::Disk)? == 0 {
                return Err(MemError::BadAddress);
            }
            *page = Page::Own(data);
        }
        let start = match page {
            Page::Own(data) => data.as_mut_ptr(),
            Page::Shown(view, offset) => {
                self.backing.bytes(view.page(*offset / PAGE).map_err(|_| MemError::BadAddress)?)
            }
            Page::Copy(..) => unreachable!(),
        };
        Ok(start.wrapping_add((addr % PAGE) as usize))
    }
}

impl Memory for Fake {
    fn show(&mut self, addr: u64, len: u64, prot: Prot, m: Mapping) -> Result<(), MemError> {
        let r = range(addr, len)?;
        if self.pages.range(r.clone()).next().is_some() {
            return Err(MemError::Overlap);
        }
        let view = Arc::new(m.view);
        self.pages.extend(r.clone().map(|p| {
            let at = m.offset + (p - r.start) * PAGE;
            (p, (prot, if m.private { Page::Copy(view.clone(), at) } else { Page::Shown(view.clone(), at) }))
        }));
        Ok(())
    }
    fn flush(&mut self, _: u64, _: u64) -> Result<(), FsError> {
        Ok(())
    }
    fn discard(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        for p in range(addr, len)? {
            if let Page::Own(data) = &mut self.pages.get_mut(&p).ok_or(MemError::BadAddress)?.1 {
                data.fill(0);
            }
        }
        Ok(())
    }
    fn shared(&mut self, addr: u64) -> Option<(u64, u64)> {
        match self.pages.get(&(addr / PAGE)) {
            Some((_, Page::Shown(view, offset))) => Some((view.id, offset + addr % PAGE)),
            _ => None,
        }
    }
    fn map(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let r = range(addr, len)?;
        if prot.write && prot.exec {
            return Err(MemError::WritableCode);
        }
        if self.pages.range(r.clone()).next().is_some() {
            return Err(MemError::Overlap);
        }
        self.pages.extend(r.map(|p| (p, (prot, Page::Own(vec![0; PAGE as usize])))));
        Ok(())
    }
    fn reserve(&mut self, len: u64) -> Result<u64, MemError> {
        if len > 1 << 30 {
            return Err(MemError::OutOfMemory);
        }
        let at = self.next.max(1 << 32);
        self.next = at + len + PAGE;
        Ok(at)
    }
    fn is_free(&mut self, addr: u64, len: u64) -> bool {
        self.pages.range(addr / PAGE..(addr + len).div_ceil(PAGE)).next().is_none()
    }
    fn query(&mut self, addr: u64) -> Option<Prot> {
        self.pages.get(&(addr / PAGE)).map(|p| p.0)
    }
    fn unmap(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        let r = range(addr, len)?;
        self.pages.retain(|p, _| !r.contains(p));
        Ok(())
    }
    fn protect(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        if prot.write && prot.exec {
            return Err(MemError::WritableCode);
        }
        for p in range(addr, len)? {
            self.pages.get_mut(&p).ok_or(MemError::BadAddress)?.0 = prot;
        }
        Ok(())
    }
    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        for (i, b) in buf.iter_mut().enumerate() {
            let a = addr.checked_add(i as u64).ok_or(MemError::BadAddress)?;
            // SAFETY: byte dentro da página.
            *b = unsafe { *self.bytes(a, |p| p.read)? };
        }
        Ok(())
    }
    fn write(&mut self, addr: u64, src: &[u8]) -> Result<(), MemError> {
        for (i, b) in src.iter().enumerate() {
            let a = addr.checked_add(i as u64).ok_or(MemError::BadAddress)?;
            // SAFETY: byte dentro da página.
            unsafe { *self.bytes(a, |p| p.write)? = *b };
        }
        Ok(())
    }
}

impl Host for Fake {
    fn random(&mut self, _: &mut [u8]) -> bool {
        false
    }
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        self.files.iter().find(|f| f.0.eq_ignore_ascii_case(name)).map(|f| f.1)
    }
    fn cores(&self) -> u32 {
        4
    }
}

impl Fake {
    fn child(&mut self) -> Arc<Life> {
        let life = Life::new(200 + self.children.len() as u32, self.life.sandbox, Some(&self.life));
        self.children.push(life.clone());
        life
    }
}

impl Common for Fake {
    fn files(&mut self) -> &mut dyn Files {
        &mut self.volume
    }
    fn net(&mut self) -> &mut dyn crate::net::Network {
        &mut self.network
    }
    fn wake(&mut self, thread: u32) {
        self.woken.push(thread);
    }
    fn notify(&mut self) {
        self.notified += 1;
    }
    fn kill(&mut self, life: &Life, code: i32) {
        life.end(code);
    }
}

impl Video for Fake {
    fn open(&mut self) -> Result<(), VideoError> {
        match (self.may_use_video, &self.video) {
            (false, _) => Err(VideoError::Denied),
            (_, Some(_)) => Err(VideoError::Invalid),
            _ => {
                self.video = Some(vec![]);
                Ok(())
            }
        }
    }
    fn close(&mut self) -> Result<(), VideoError> {
        self.video.take().map(drop).ok_or(VideoError::Invalid)
    }
    fn submit(&mut self, commands: Vec<u8>) -> Result<(), VideoError> {
        self.video.as_mut().ok_or(VideoError::Invalid)?.push(commands);
        Ok(())
    }
    fn share(&mut self, _: u64, size: u64) -> Result<Shared, VideoError> {
        self.video.as_ref().ok_or(VideoError::Invalid)?;
        let addr = self.map_anywhere(size.next_multiple_of(PAGE), Prot::RW).map_err(|_| VideoError::NoMemory)?;
        Ok(Shared { addr, resource: 5 })
    }
    fn unshare(&mut self, addr: u64) -> Result<(), VideoError> {
        self.unmap(addr, PAGE).map_err(|_| VideoError::Invalid)
    }
}

/// Só a janela 5 existe.
impl Windows for Fake {
    fn desk(&mut self) -> Result<Desk, WindowError> {
        Ok(Desk { width: 800, height: 600, x: -1, focus: 5, ..Desk::default() })
    }
    fn create(&mut self, options: Options) -> Result<u32, WindowError> {
        self.windows.push(format!("{options:?}"));
        Ok(5)
    }
    fn destroy(&mut self, window: u32) -> Result<(), WindowError> {
        self.info(window).map(|_| self.windows.push("fim".into()))
    }
    fn change(&mut self, window: u32, change: Change) -> Result<(), WindowError> {
        self.info(window).map(|_| self.windows.push(format!("{change:?}")))
    }
    fn info(&mut self, window: u32) -> Result<Info, WindowError> {
        let area = Rect::new(1, 2, 3, 4);
        if window == 5 { Ok(Info { area, ..Info::default() }) } else { Err(WindowError::Invalid) }
    }
    fn present(&mut self, window: u32, area: Rect, from: u64, stride: u32) -> Result<(), WindowError> {
        self.info(window).map(|_| self.windows.push(format!("{area:?} {from:#x} {stride}")))
    }
    fn next(&mut self) -> Option<(u32, Event)> {
        self.events.pop_front()
    }
    fn pending(&self) -> bool {
        !self.events.is_empty()
    }
    fn post(&mut self, _: u32, window: u32, event: Event) -> Result<(), WindowError> {
        self.events.push_back((window, event));
        Ok(())
    }
    fn open(&mut self, line: String, folder: String) -> Result<(), WindowError> {
        self.windows.push(format!("{line} em {folder}"));
        Ok(())
    }
    /// Um controle, no segundo lugar.
    fn pads(&mut self) -> [Option<PadState>; PADS] {
        let pad = Pad { buttons: 0x1001, triggers: [1, 255], sticks: [-1, 2, -32768, 32767] };
        [None, Some(PadState { vendor: 0x45e, product: 0x28e, pad, changes: 7, time: 1 << 32 | 5 }), None, None]
    }
}

/// Só a fila 3 existe, com lugar para 100 amostras.
impl Sound for Fake {
    fn open(&mut self, size: usize) -> Result<u32, SoundError> {
        self.windows.push(format!("som {size}"));
        if size == 100 { Ok(3) } else { Err(SoundError::Invalid) }
    }
    fn close(&mut self, queue: u32) -> Result<(), SoundError> {
        self.state(queue).map(drop)
    }
    fn write(&mut self, queue: u32, frames: &[Sample]) -> Result<usize, SoundError> {
        self.state(queue)?;
        let n = frames.len().min(100);
        self.windows.push(format!("{:?}", &frames[..n.min(2)]));
        Ok(n)
    }
    fn state(&mut self, queue: u32) -> Result<Queue, SoundError> {
        if queue == 3 { Ok(Queue { waiting: 7, played: 1 << 40 }) } else { Err(SoundError::Invalid) }
    }
    fn control(&mut self, queue: u32, control: Control) -> Result<(), SoundError> {
        self.state(queue)?;
        self.windows.push(format!("{control:?}"));
        Ok(())
    }
}

impl Services for Fake {
    fn sound(&mut self) -> &mut dyn Sound {
        self
    }
    fn video(&mut self) -> &mut dyn Video {
        self
    }
    fn windows(&mut self) -> &mut dyn Windows {
        self
    }
    fn memory(&mut self) -> &mut dyn Memory {
        self
    }
    fn backing(&self) -> &'static dyn Backing {
        self.backing
    }
    fn life(&self) -> Arc<Life> {
        self.life.clone()
    }
    fn lives(&self) -> Vec<Arc<Life>> {
        self.children.iter().filter(|c| c.code().is_none()).chain([&self.life]).cloned().collect()
    }
    fn signal(&mut self, life: &Life, signal: u32) {
        life.raise(signal);
    }
    fn launch(&mut self, launch: &mut Launch) -> Result<Arc<Life>, LaunchError> {
        self.replace(launch)?;
        Ok(self.child())
    }
    fn replace(&mut self, launch: &mut Launch) -> Result<(), LaunchError> {
        self.volume.stat(&launch.program).map_err(|_| LaunchError::NotFound)?;
        self.launched.push((launch.program.clone(), launch.args.clone()));
        Ok(())
    }
    fn fork(&mut self, process: Box<dyn Process>, _: &Fork) -> Option<Arc<Life>> {
        self.forked.push(process);
        Some(self.child())
    }
    fn console_ready(&mut self) -> bool {
        false
    }
    fn console_mode(&mut self) -> &'static Locked<ConsoleMode> {
        Box::leak(Box::new(Locked::new(ConsoleMode::NORMAL)))
    }
    fn pid(&self) -> u32 {
        7
    }
    fn console_write(&mut self, data: &[u8]) {
        self.output.extend(data);
    }
    fn console_read(&mut self, _: &mut [u8]) -> Option<usize> {
        None
    }
    fn console_size(&self) -> (u16, u16) {
        (25, 80)
    }
    fn ram(&self) -> (u64, u64) {
        (1 << 30, 1 << 29)
    }
    fn uptime_ns(&self) -> u64 {
        self.now
    }
    fn boot_time(&self) -> u64 {
        0
    }
    fn yield_now(&mut self) {}
    fn thread(&self) -> u32 {
        self.thread
    }
    fn core(&self) -> u32 {
        1
    }
    fn affinity(&self, thread: u32) -> Option<u64> {
        (thread == self.thread).then_some(self.affinity)
    }
    fn set_affinity(&mut self, thread: u32, mask: u64) -> bool {
        let ok = thread == self.thread && mask & 0xf != 0;
        if ok {
            self.affinity = mask & 0xf;
        }
        ok
    }
    fn barrier(&mut self) {
        self.barriers += 1;
    }
    /// A primeira thread criada é a 100.
    fn spawn(&mut self, start: Start) -> Option<u32> {
        self.spawned.push(start);
        Some(99 + self.spawned.len() as u32)
    }
    fn set_tls(&mut self, _: u64) -> bool {
        true
    }
    fn log_unknown(&mut self, number: u64) {
        self.unknown.push(number);
    }
    fn log_exception(&mut self, _: u32, _: u64) {}
    fn context(&mut self) -> Context {
        self.context.clone()
    }
    fn set_context(&mut self, context: &Context) -> bool {
        self.context = context.clone();
        context.rip < USER_TOP
    }
}
