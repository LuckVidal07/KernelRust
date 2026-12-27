//! Camada Linux x86_64: carrega programas ELF estáticos e atende às chamadas de
//! sistema. Escrita a partir da documentação pública (páginas man, ABI System V).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod files;
mod load;
mod processes;
mod signals;
mod syscall;
mod threads;

use abi::{Host, Launch, LoadError, Memory, Personality, Program, Subsystem};

pub struct Linux;

impl Subsystem for Linux {
    fn personality(&self) -> Personality {
        Personality::Linux
    }
    fn name(&self) -> &'static str {
        "Linux"
    }
    fn ready(&self) -> bool {
        true
    }
    fn load(
        &self,
        image: &[u8],
        launch: &mut Launch,
        memory: &mut dyn Memory,
        host: &mut dyn Host,
    ) -> Result<Program, LoadError> {
        load::load(image, launch, memory, host)
    }
}
