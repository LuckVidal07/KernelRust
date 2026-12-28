//! Vulkan do hospedeiro, usado pelo próprio kernel para conferir o caminho completo até a
//! placa: comandos, sombreadores, desenho e leitura do resultado.
//!
//! Programas ainda não têm acesso. Quando tiverem, cada um terá seu contexto, e esta
//! sequência passará para a biblioteca `vulkan-1.dll`.

use crate::arch::timer;
use crate::gpu::{self, Blob, Error, Gpu};
use crate::sync::{MutexGuard, wait};
use alloc::vec::Vec;
use base::layout::PAGE;
use venus::{Command, Id, Properties, Reader};

const CONTEXT: u32 = 1;
const REPLY_SIZE: u64 = 64 << 10;
const MAX_DEVICES: usize = 4;
pub const BACKGROUND: [f32; 3] = [0.0, 0.0, 0.0];

const INSTANCE: Id = Id(1);
const DEVICE: Id = Id(2);
const QUEUE: Id = Id(3);
const FENCE: Id = Id(4);
const POOL: Id = Id(5);
const VERTEX: Id = Id(6);
const FRAGMENT: Id = Id(7);
const IMAGE_MEMORY: Id = Id(8);
const BUFFER_MEMORY: Id = Id(9);
const FIRST_PHYSICAL: u64 = 100;

/// Uma conversa com o Vulkan do hospedeiro. Ao terminar, devolve tudo.
pub struct Session {
    gpu: MutexGuard<'static, Option<Gpu>>,
    reply: Option<Blob>,
    image: Option<Blob>,
    physical: Id,
    pub properties: Properties,
}

fn check(result: i32) -> Result<(), Error> {
    if result == venus::SUCCESS { Ok(()) } else { Err(Error::Vulkan(result)) }
}

impl Session {
    pub fn open() -> Result<Self, Error> {
        if !gpu::has_vulkan() {
            return Err(Error::Unsupported);
        }
        let mut device = gpu::device();
        device.as_mut().ok_or(Error::Unsupported)?.create_context(CONTEXT)?;
        let properties = Properties { api: 0, kind: venus::Kind::Other, name: Default::default() };
        // A partir daqui, `drop` desfaz o que já tiver sido feito.
        let mut s = Self { gpu: device, reply: None, image: None, physical: venus::NONE, properties };
        s.reply = Some(s.gpu()?.share(CONTEXT, 0, 0, REPLY_SIZE)?);
        s.done(venus::create_instance(INSTANCE, venus::version(1, 3)))?;

        let ids: Vec<Id> = (0..MAX_DEVICES as u64).map(|i| Id(FIRST_PHYSICAL + i)).collect();
        let (_, count) = s.ask(venus::enumerate_physical_devices(INSTANCE, &ids), venus::physical_devices)?;
        let mut best: Option<(Id, Properties)> = None;
        for &id in ids.iter().take(count as usize) {
            let p = s.ask(venus::physical_device_properties(id), venus::properties)?;
            // Uma placa de verdade vale mais que o cálculo pelo processador.
            let better = best.as_ref().is_none_or(|(_, b)| b.kind == venus::Kind::Cpu && p.kind != venus::Kind::Cpu);
            if p.api >= venus::version(1, 3) && better {
                best = Some((id, p));
            }
        }
        (s.physical, s.properties) = best.ok_or(Error::Unsupported)?;
        Ok(s)
    }

    fn gpu(&mut self) -> Result<&mut Gpu, Error> {
        self.gpu.as_mut().ok_or(Error::Unsupported)
    }

    pub fn screen(&self) -> (u32, u32) {
        self.gpu.as_ref().map_or((0, 0), Gpu::size)
    }

    /// Envia comandos que não respondem.
    fn send(&mut self, commands: impl IntoIterator<Item = Command>) -> Result<(), Error> {
        let mut out = Vec::new();
        for c in commands {
            c.append(&mut out, false);
        }
        self.gpu()?.submit(CONTEXT, out)
    }

    /// Envia um comando e lê a resposta.
    fn ask<T>(
        &mut self,
        command: Command,
        read: impl FnOnce(Reader) -> Result<T, venus::Malformed>,
    ) -> Result<T, Error> {
        let op = command.op();
        let blob = self.reply.as_mut().ok_or(Error::Unsupported)?;
        blob.clear_first();
        let mut out = Vec::new();
        venus::set_reply_stream(blob.resource(), REPLY_SIZE).append(&mut out, false);
        command.append(&mut out, true);
        self.gpu()?.submit(CONTEXT, out)?;
        let mut words = alloc::vec![0u32; 1024];
        self.reply.as_ref().ok_or(Error::Unsupported)?.read(&mut words);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok(read(venus::reply(&bytes, op)?)?)
    }

    /// Envia um comando que só responde se deu certo.
    fn done(&mut self, command: Command) -> Result<(), Error> {
        check(self.ask(command, venus::result)?)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        for blob in [self.image.take(), self.reply.take()].into_iter().flatten() {
            gpu.unshare(blob);
        }
        // Destruir o contexto destrói no hospedeiro todos os objetos dele.
        gpu.destroy_context(CONTEXT);
    }
}

/// Um triângulo colorido em uma imagem.
pub struct Scene {
    session: Session,
    frame: venus::Frame,
}

impl Scene {
    pub fn new(mut s: Session, width: u32, height: u32) -> Result<Self, Error> {
        let p = s.physical;
        let family = s.ask(venus::queue_family_properties(p, 16), venus::graphics_family)?.ok_or(Error::Unsupported)?;
        let types = s.ask(venus::memory_properties(p), venus::memory_types)?;
        s.done(venus::create_device(p, DEVICE, family))?;
        s.send([venus::device_queue(DEVICE, QUEUE, family, 1)])?;

        let id = |n: u64| Id(20 + n);
        let f = venus::Frame {
            commands: id(0),
            image: id(1),
            view: id(2),
            pipeline: id(3),
            layout: id(4),
            buffer: id(5),
            width,
            height,
        };
        s.done(venus::create_image(DEVICE, f.image, width, height))?;
        let need = s.ask(venus::image_requirements(DEVICE, f.image), venus::requirements)?;
        let kind = need.choose(&types, 0).ok_or(Error::Unsupported)?;
        s.done(venus::allocate_memory(DEVICE, IMAGE_MEMORY, need.size, kind))?;
        s.done(venus::bind_image(DEVICE, f.image, IMAGE_MEMORY))?;
        s.done(venus::create_image_view(DEVICE, f.view, f.image))?;

        let bytes = u64::from(width) * u64::from(height) * 4;
        s.done(venus::create_buffer(DEVICE, f.buffer, bytes))?;
        let need = s.ask(venus::buffer_requirements(DEVICE, f.buffer), venus::requirements)?;
        let readable = venus::HOST_VISIBLE | venus::HOST_COHERENT | venus::HOST_CACHED;
        let kind = need.choose(&types, readable).ok_or(Error::Unsupported)?;
        let size = need.size.max(bytes).checked_next_multiple_of(PAGE).ok_or(Error::Malformed)?;
        s.done(venus::allocate_memory(DEVICE, BUFFER_MEMORY, size, kind))?;
        s.done(venus::bind_buffer(DEVICE, f.buffer, BUFFER_MEMORY))?;
        s.image = Some(s.gpu()?.share(CONTEXT, BUFFER_MEMORY.0, REPLY_SIZE, size)?);

        s.done(venus::create_shader(DEVICE, VERTEX, venus::VERTEX_SHADER))?;
        s.done(venus::create_shader(DEVICE, FRAGMENT, venus::FRAGMENT_SHADER))?;
        s.done(venus::create_pipeline_layout(DEVICE, f.layout))?;
        s.done(venus::create_pipeline(DEVICE, f.pipeline, f.layout, VERTEX, FRAGMENT, (width, height)))?;
        s.done(venus::create_command_pool(DEVICE, POOL, family))?;
        s.done(venus::allocate_command_buffer(DEVICE, f.commands, POOL))?;
        s.done(venus::create_fence(DEVICE, FENCE))?;
        Ok(Self { session: s, frame: f })
    }

    /// Desenha com o triângulo girado e espera terminar.
    pub fn draw(&mut self, angle: f32) -> Result<(), Error> {
        let mut commands = venus::record(&self.frame, BACKGROUND, angle);
        commands.push(venus::reset_fence(DEVICE, FENCE));
        self.session.send(commands)?;
        self.session.done(venus::submit(QUEUE, self.frame.commands, FENCE))?;
        let mut state = Ok(venus::NOT_READY);
        wait(20 * timer::HZ, || {
            state = self.session.ask(venus::fence_status(DEVICE, FENCE), venus::result);
            state != Ok(venus::NOT_READY)
        });
        match state? {
            venus::NOT_READY => Err(Error::Timeout),
            r => check(r),
        }
    }

    /// Copia o último desenho, uma cor por ponto.
    pub fn read(&self, out: &mut [u32]) {
        if let Some(b) = &self.session.image {
            b.read(out);
        }
    }

    /// Mostra o último desenho na tela.
    pub fn present(&mut self) {
        let Session { gpu, image, .. } = &mut self.session;
        if let (Some(gpu), Some(image)) = (gpu.as_mut(), image.as_ref()) {
            gpu.present(image);
        }
    }
}

/// Para o autoteste: o triângulo sai no lugar e com as cores certas.
pub fn check_triangle() -> Result<bool, Error> {
    const SIZE: u32 = 256;
    let mut scene = Scene::new(Session::open()?, SIZE, SIZE)?;
    scene.draw(0.0)?;
    let mut image = alloc::vec![0; (SIZE * SIZE) as usize];
    scene.read(&mut image);
    let at = |x: u32, y: u32| image[(y * SIZE + x) as usize].to_le_bytes().map(u32::from);
    // Bem dentro do triângulo, junto do canto de cada cor, e fora dele.
    let ([b0, g0, r0, _], [b1, g1, r1, _], [b2, g2, r2, _]) = (at(128, 34), at(208, 176), at(48, 176));
    let [b, g, r, _] = at(128, 128);
    Ok(r0 > 200
        && g0.max(b0) < 40
        && g1 > 200
        && r1.max(b1) < 40
        && b2 > 200
        && r2.max(g2) < 40
        && (250..=260).contains(&(r + g + b))
        && r.min(g).min(b) > 60
        && [at(2, 2), at(253, 2), at(128, 200)].iter().all(|p| p[..3] == [0; 3]))
}
