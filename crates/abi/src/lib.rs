//! Ponto de encaixe das duas camadas de compatibilidade.
//!
//! Nada aqui executa programas ainda. Este crate fixa apenas o contrato: o
//! kernel oferece serviços neutros, e cada camada traduz a sua interface para
//! eles. Nenhuma das duas é construída sobre a outra.
#![cfg_attr(not(test), no_std)]

/// A quem um processo pertence. Definida ao carregar o executável e imutável.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Personality {
    Nt,
    Linux,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    X86,
    X86_64,
    Other(u16),
}

/// Registradores no momento da instrução `syscall`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyscallRegs {
    pub rax: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub r10: u64,
    pub r8: u64,
    pub r9: u64,
    pub rsp: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyscallResult {
    /// Valor a devolver em RAX, já no formato da camada (NTSTATUS ou -errno).
    Return(u64),
    NotImplemented,
}

/// Implementado por cada camada.
pub trait Subsystem: Sync {
    fn personality(&self) -> Personality;
    fn name(&self) -> &'static str;
    fn syscall(&self, regs: &mut SyscallRegs) -> SyscallResult;
}

struct NtStub;
struct LinuxStub;

impl Subsystem for NtStub {
    fn personality(&self) -> Personality {
        Personality::Nt
    }
    fn name(&self) -> &'static str {
        "NT/Win32"
    }
    fn syscall(&self, _: &mut SyscallRegs) -> SyscallResult {
        SyscallResult::NotImplemented
    }
}

impl Subsystem for LinuxStub {
    fn personality(&self) -> Personality {
        Personality::Linux
    }
    fn name(&self) -> &'static str {
        "Linux"
    }
    fn syscall(&self, _: &mut SyscallRegs) -> SyscallResult {
        SyscallResult::NotImplemented
    }
}

pub static SUBSYSTEMS: [&dyn Subsystem; 2] = [&NtStub, &LinuxStub];

/// Descobre, pelo cabeçalho, qual camada deve receber um executável.
pub fn identify(image: &[u8]) -> Option<(Personality, Machine)> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(*image.get(o..)?.first_chunk()?));
    if image.starts_with(b"\x7fELF") {
        return Some((
            Personality::Linux,
            match u16_at(18)? {
                3 => Machine::X86,
                62 => Machine::X86_64,
                m => Machine::Other(m),
            },
        ));
    }
    if image.starts_with(b"MZ") {
        let pe = u32::from_le_bytes(*image.get(0x3c..)?.first_chunk()?) as usize;
        let header = image.get(pe..)?;
        if !header.starts_with(b"PE\0\0") {
            return None; // programa DOS puro
        }
        return Some((
            Personality::Nt,
            match u16::from_le_bytes(*header.get(4..)?.first_chunk()?) {
                0x014c => Machine::X86,
                0x8664 => Machine::X86_64,
                m => Machine::Other(m),
            },
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies() {
        let mut elf = [0u8; 64];
        elf[..4].copy_from_slice(b"\x7fELF");
        elf[18] = 62;
        assert_eq!(identify(&elf), Some((Personality::Linux, Machine::X86_64)));
        let mut pe = [0u8; 0x50];
        pe[..2].copy_from_slice(b"MZ");
        assert_eq!(identify(&pe), None);
        pe[0x3c] = 0x40;
        pe[0x40..0x46].copy_from_slice(b"PE\0\0\x4c\x01");
        assert_eq!(identify(&pe), Some((Personality::Nt, Machine::X86)));
        pe[0x3c..0x40].fill(0xff);
        assert_eq!(identify(&pe), None);
        assert_eq!(identify(b"MZ"), None);
        assert_eq!(identify(b""), None);
    }
}
