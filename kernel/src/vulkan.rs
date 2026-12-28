//! Vulkan do hospedeiro, usado pelo próprio kernel para conferir o caminho completo até a
//! placa. A sequência de comandos está em `venus::Scene`, que os programas também usam.

use crate::arch::timer;
use crate::gpu::{self, Blob, Client, Error};
use alloc::vec::Vec;
use venus::{Problem, Transport};

pub type Session = venus::Session<Client>;
pub type Scene = venus::Scene<Client>;

impl From<Problem> for Error {
    fn from(p: Problem) -> Self {
        match p {
            Problem::Malformed => Self::Malformed,
            Problem::Unsupported => Self::Unsupported,
            Problem::Timeout => Self::Timeout,
            Problem::Vulkan(code) => Self::Vulkan(code),
        }
    }
}

impl Transport for Client {
    type Error = Error;
    type Area = Blob;
    fn submit(&mut self, commands: Vec<u8>) -> Result<(), Error> {
        self.submit(commands)
    }
    fn share(&mut self, memory: u64, size: u64) -> Result<Blob, Error> {
        self.share(memory, size)
    }
    fn resource(area: &Blob) -> u32 {
        area.resource
    }
    fn read(&self, area: &Blob, out: &mut [u32]) {
        area.read(out);
    }
    fn clear_first(&self, area: &Blob) {
        area.clear_first();
    }
    fn now_ms(&self) -> u64 {
        timer::uptime_ns() / 1_000_000
    }
}

pub fn open() -> Result<Session, Error> {
    Session::new(Client::open()?)
}

/// Mostra na tela o último desenho, que deve ser do tamanho dela.
pub fn present(scene: &Scene) {
    if let Some(gpu) = gpu::device().as_mut() {
        gpu.present(&scene.image);
    }
}

/// Para o autoteste: o triângulo sai no lugar e com as cores certas.
pub fn check_triangle() -> Result<bool, Error> {
    let mut scene = Scene::new(open()?, 256, 256)?;
    scene.draw(0.0)?;
    Ok(scene.is_right())
}
