//! Camada Linux x86_64: carrega programas ELF estáticos e atende às chamadas de
//! sistema. Escrita a partir da documentação pública (páginas man, ABI System V).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod load;
mod syscall;
#[cfg(test)]
mod testing;

use abi::{LoadError, Memory, Personality, Program, Random, Subsystem};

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
    fn load(&self, image: &[u8], args: &[&str], memory: &mut dyn Memory, random: Random) -> Result<Program, LoadError> {
        load::load(image, args, memory, random)
    }
}
