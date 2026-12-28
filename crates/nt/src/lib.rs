//! Camada NT/Win32 x86_64, do lado do kernel: carrega executáveis PE e atende às
//! chamadas da nossa `ntdll.dll`. O resto do Windows (`kernel32`, `msvcrt`, ligação
//! de importações) roda como programa comum, na pasta `windows`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod exceptions;
mod files;
mod handles;
mod io;
mod load;
pub mod pe;
mod pipes;
mod processes;
mod sections;
mod sockets;
mod sound;
mod syscall;
#[cfg(test)]
mod tests;
mod threads;
mod video;
mod window;
mod world;

use abi::io::Locked;
use abi::{Host, Launch, LoadError, Memory, Personality, Program, Subsystem};

pub struct Nt;

static WORLD: world::World = Locked::new(world::State::new());

impl Subsystem for Nt {
    fn personality(&self) -> Personality {
        Personality::Nt
    }
    fn name(&self) -> &'static str {
        "NT/Win32"
    }
    fn ready(&self) -> bool {
        true
    }
    fn load(
        &self,
        image: &[u8],
        _: Option<&[u8]>,
        launch: &mut Launch,
        memory: &mut dyn Memory,
        host: &mut dyn Host,
    ) -> Result<Program, LoadError> {
        load::load(image, launch, memory, host, &WORLD)
    }
}
