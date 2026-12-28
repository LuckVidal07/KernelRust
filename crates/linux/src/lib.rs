//! Camada Linux x86_64: carrega programas ELF estáticos e atende às chamadas de
//! sistema. Escrita a partir da documentação pública (páginas man, ABI System V).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod events;
mod files;
mod load;
mod local;
mod locks;
mod memory;
mod processes;
mod signals;
mod sockets;
mod syscall;
mod threads;

use abi::{Common, Host, Launch, LoadError, Memory, Personality, Program, Subsystem};
use alloc::string::String;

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
    fn emptied(&self, sandbox: u32, sys: &mut dyn Common) {
        memory::forget(sandbox);
        local::forget(sandbox, sys);
    }
    fn interpreter(&self, image: &[u8]) -> Result<Option<String>, LoadError> {
        load::interpreter(image)
    }
    fn load(
        &self,
        image: &[u8],
        interpreter: Option<&[u8]>,
        launch: &mut Launch,
        memory: &mut dyn Memory,
        host: &mut dyn Host,
    ) -> Result<Program, LoadError> {
        load::load(image, interpreter, launch, memory, host)
    }
}
