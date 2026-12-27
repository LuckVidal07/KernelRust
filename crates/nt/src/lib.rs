//! Camada NT/Win32. Ainda não carrega programas.
#![no_std]

use abi::{LoadError, Memory, Personality, Program, Random, Subsystem};

pub struct Nt;

impl Subsystem for Nt {
    fn personality(&self) -> Personality {
        Personality::Nt
    }
    fn name(&self) -> &'static str {
        "NT/Win32"
    }
    fn ready(&self) -> bool {
        false
    }
    fn load(&self, _: &[u8], _: &[&str], _: &mut dyn Memory, _: Random) -> Result<Program, LoadError> {
        Err(LoadError::Unsupported)
    }
}
