//! O primeiro uso completo do Vulkan: escolher a placa, desenhar um triângulo e ler o
//! resultado. O kernel e os programas de teste usam o mesmo código, cada um com o seu
//! caminho até a placa.

use crate as venus;
use crate::{Command, Id, Malformed, Properties, Reader};
use alloc::vec::Vec;

pub const REPLY_SIZE: u64 = 64 << 10;
const PAGE: u64 = 4096;
const MAX_DEVICES: usize = 4;
const BACKGROUND: [f32; 3] = [0.0, 0.0, 0.0];
/// Quanto esperar por um desenho.
const PATIENCE_MS: u64 = 20_000;

const INSTANCE: Id = Id(1);
const DEVICE: Id = Id(2);
const QUEUE: Id = Id(3);
const FENCE: Id = Id(4);
const POOL: Id = Id(5);
const VERTEX: Id = Id(6);
const FRAGMENT: Id = Id(7);
const IMAGE_MEMORY: Id = Id(8);
pub const BUFFER_MEMORY: Id = Id(9);
const FIRST_PHYSICAL: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// O hospedeiro respondeu algo sem sentido, ou não respondeu.
    Malformed,
    /// Falta algo de que o desenho precisa.
    Unsupported,
    Timeout,
    /// Código de erro do Vulkan.
    Vulkan(i32),
}

impl From<Malformed> for Problem {
    fn from(_: Malformed) -> Self {
        Self::Malformed
    }
}

/// Caminho até o contexto na placa.
pub trait Transport {
    type Error: From<Problem>;
    /// Memória do hospedeiro visível a quem a pediu.
    type Area;
    /// Envia comandos e espera o hospedeiro lê-los.
    fn submit(&mut self, commands: Vec<u8>) -> Result<(), Self::Error>;
    /// Uma área nova, se `memory` for zero, ou a memória do Vulkan com esse identificador.
    fn share(&mut self, memory: u64, size: u64) -> Result<Self::Area, Self::Error>;
    fn resource(area: &Self::Area) -> u32;
    /// Copia o início da área.
    fn read(&self, area: &Self::Area, out: &mut [u32]);
    /// Troca o primeiro valor por `u32::MAX`, para reconhecer uma resposta que não chegou.
    fn clear_first(&self, area: &Self::Area);
    fn now_ms(&self) -> u64;
}

/// Uma conversa com o Vulkan do hospedeiro.
pub struct Session<T: Transport> {
    pub transport: T,
    reply: T::Area,
    physical: Id,
    pub properties: Properties,
}

impl<T: Transport> Session<T> {
    /// Usa um contexto recém-criado.
    pub fn new(mut transport: T) -> Result<Self, T::Error> {
        let reply = transport.share(0, REPLY_SIZE)?;
        let properties = Properties { api: 0, kind: venus::Kind::Other, name: Default::default() };
        let mut s = Self { transport, reply, physical: venus::NONE, properties };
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
        (s.physical, s.properties) = best.ok_or(Problem::Unsupported)?;
        Ok(s)
    }

    /// Envia comandos que não respondem.
    pub fn send(&mut self, commands: impl IntoIterator<Item = Command>) -> Result<(), T::Error> {
        let mut out = Vec::new();
        for c in commands {
            c.append(&mut out, false);
        }
        self.transport.submit(out)
    }

    /// Envia um comando e lê a resposta.
    pub fn ask<R>(
        &mut self,
        command: Command,
        read: impl FnOnce(Reader) -> Result<R, Malformed>,
    ) -> Result<R, T::Error> {
        let op = command.op();
        self.transport.clear_first(&self.reply);
        let mut out = Vec::new();
        venus::set_reply_stream(self.reply_resource(), REPLY_SIZE).append(&mut out, false);
        command.append(&mut out, true);
        self.transport.submit(out)?;
        let mut words = alloc::vec![0u32; 1024];
        self.transport.read(&self.reply, &mut words);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok(venus::reply(&bytes, op).and_then(read).map_err(Problem::from)?)
    }

    /// Envia um comando que só responde se deu certo.
    pub fn done(&mut self, command: Command) -> Result<(), T::Error> {
        check::<T>(self.ask(command, venus::result)?)
    }

    pub fn reply_resource(&self) -> u32 {
        T::resource(&self.reply)
    }

    /// Cria o dispositivo e devolve a família de filas e os tipos de memória dele.
    pub fn open_device(&mut self) -> Result<(u32, Vec<u32>), T::Error> {
        let p = self.physical;
        let family = self.ask(venus::queue_family_properties(p, 16), venus::graphics_family)?;
        let family = family.ok_or(Problem::Unsupported)?;
        let types = self.ask(venus::memory_properties(p), venus::memory_types)?;
        self.done(venus::create_device(p, DEVICE, family))?;
        Ok((family, types))
    }

    pub fn device() -> Id {
        DEVICE
    }
}

fn check<T: Transport>(result: i32) -> Result<(), T::Error> {
    if result == venus::SUCCESS { Ok(()) } else { Err(Problem::Vulkan(result).into()) }
}

/// Um triângulo colorido em uma imagem.
pub struct Scene<T: Transport> {
    pub session: Session<T>,
    pub image: T::Area,
    frame: venus::Frame,
}

impl<T: Transport> Scene<T> {
    pub fn new(mut s: Session<T>, width: u32, height: u32) -> Result<Self, T::Error> {
        let (family, types) = s.open_device()?;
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
        let kind = need.choose(&types, 0).ok_or(Problem::Unsupported)?;
        s.done(venus::allocate_memory(DEVICE, IMAGE_MEMORY, need.size, kind))?;
        s.done(venus::bind_image(DEVICE, f.image, IMAGE_MEMORY))?;
        s.done(venus::create_image_view(DEVICE, f.view, f.image))?;

        let bytes = u64::from(width) * u64::from(height) * 4;
        s.done(venus::create_buffer(DEVICE, f.buffer, bytes))?;
        let need = s.ask(venus::buffer_requirements(DEVICE, f.buffer), venus::requirements)?;
        let readable = venus::HOST_VISIBLE | venus::HOST_COHERENT | venus::HOST_CACHED;
        let kind = need.choose(&types, readable).ok_or(Problem::Unsupported)?;
        let size = need.size.max(bytes).checked_next_multiple_of(PAGE).ok_or(Problem::Malformed)?;
        s.done(venus::allocate_memory(DEVICE, BUFFER_MEMORY, size, kind))?;
        s.done(venus::bind_buffer(DEVICE, f.buffer, BUFFER_MEMORY))?;
        let image = s.transport.share(BUFFER_MEMORY.0, size)?;

        s.done(venus::create_shader(DEVICE, VERTEX, venus::VERTEX_SHADER))?;
        s.done(venus::create_shader(DEVICE, FRAGMENT, venus::FRAGMENT_SHADER))?;
        s.done(venus::create_pipeline_layout(DEVICE, f.layout))?;
        s.done(venus::create_pipeline(DEVICE, f.pipeline, f.layout, VERTEX, FRAGMENT, (width, height)))?;
        s.done(venus::create_command_pool(DEVICE, POOL, family))?;
        s.done(venus::allocate_command_buffer(DEVICE, f.commands, POOL))?;
        s.done(venus::create_fence(DEVICE, FENCE))?;
        Ok(Self { session: s, image, frame: f })
    }

    /// Desenha com o triângulo girado e espera terminar.
    pub fn draw(&mut self, angle: f32) -> Result<(), T::Error> {
        let mut commands = venus::record(&self.frame, BACKGROUND, angle);
        commands.push(venus::reset_fence(DEVICE, FENCE));
        let s = &mut self.session;
        s.send(commands)?;
        s.done(venus::submit(QUEUE, self.frame.commands, FENCE))?;
        let start = s.transport.now_ms();
        loop {
            match s.ask(venus::fence_status(DEVICE, FENCE), venus::result)? {
                venus::NOT_READY if s.transport.now_ms() - start > PATIENCE_MS => {
                    return Err(Problem::Timeout.into());
                }
                venus::NOT_READY => {}
                r => return check::<T>(r),
            }
        }
    }

    /// Copia o último desenho, uma cor por ponto.
    pub fn read(&self, out: &mut [u32]) {
        self.session.transport.read(&self.image, out);
    }

    /// O desenho sem giro, em uma imagem quadrada, saiu no lugar e com as cores certas?
    pub fn is_right(&self) -> bool {
        let mut image = alloc::vec![0; (self.frame.width * self.frame.height) as usize];
        self.read(&mut image);
        is_triangle(&image, self.frame.width)
    }
}

/// A imagem quadrada, com este lado, tem o triângulo sem giro?
pub fn is_triangle(image: &[u32], size: u32) -> bool {
    // Posições em uma imagem de 256 pontos.
    let at = |x: u32, y: u32| image[(y * size / 256 * size + x * size / 256) as usize].to_le_bytes().map(u32::from);
    // Bem dentro do triângulo, junto do canto de cada cor, e fora dele.
    let ([b0, g0, r0, _], [b1, g1, r1, _], [b2, g2, r2, _]) = (at(128, 34), at(208, 176), at(48, 176));
    let [b, g, r, _] = at(128, 128);
    r0 > 200
        && g0.max(b0) < 40
        && g1 > 200
        && r1.max(b1) < 40
        && b2 > 200
        && r2.max(g2) < 40
        && (250..=260).contains(&(r + g + b))
        && r.min(g).min(b) > 60
        && [at(2, 2), at(253, 2), at(128, 200)].iter().all(|p| p[..3] == [0; 3])
}
