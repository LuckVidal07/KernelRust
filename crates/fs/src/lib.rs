//! Discos e arquivos: partições GPT e sistema de arquivos FAT32.
//!
//! Não depende de hardware: funciona sobre qualquer `Device`, inclusive um vetor em
//! memória nos testes. O conteúdo do disco não é confiável; estruturas inválidas
//! viram `FsError::Corrupt`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod cache;
mod fat;
mod format;
pub mod gpt;
pub mod path;
#[cfg(test)]
mod tests;

pub use fat::{Volume, same_name};
pub use format::format;

use alloc::string::String;
use alloc::vec::Vec;

pub const SECTOR: usize = 512;
/// Nome GPT da única partição que o kernel monta.
pub const PARTITION: &str = "Fusao dados";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    NotFound,
    Exists,
    NotDirectory,
    IsDirectory,
    NotEmpty,
    NoSpace,
    InvalidName,
    /// Aberto por alguém, ou operação impossível sobre si mesmo.
    Busy,
    TooLarge,
    /// O programa não tem permissão.
    Denied,
    Io,
    Corrupt,
    /// Nenhum disco montado.
    NoVolume,
}

/// Disco ou parte dele, em setores de 512 bytes. Os vetores têm sempre um número
/// inteiro de setores.
pub trait Device {
    fn sectors(&self) -> u64;
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError>;
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError>;
    /// Garante que o que foi escrito está gravado de fato.
    fn flush(&mut self) -> Result<(), FsError>;
}

impl<D: Device + ?Sized> Device for alloc::boxed::Box<D> {
    fn sectors(&self) -> u64 {
        (**self).sectors()
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        (**self).read(sector, buf)
    }
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        (**self).write(sector, data)
    }
    fn flush(&mut self) -> Result<(), FsError> {
        (**self).flush()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenOptions {
    pub create: bool,
    /// Com `create`: falha se já existir.
    pub exclusive: bool,
    pub truncate: bool,
    /// Vai gravar no arquivo. Só a sandbox olha isto.
    pub write: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub size: u64,
    pub directory: bool,
    /// Segundos desde 1970.
    pub modified: u64,
    /// Número que distingue este arquivo dos demais.
    pub id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub info: Info,
}

/// Operações oferecidas aos programas. Caminhos são absolutos, separados por `/` e já
/// sem `.` e `..` (ver `path::join`).
pub trait Files {
    fn open(&mut self, path: &str, options: OpenOptions) -> Result<FileId, FsError>;
    fn close(&mut self, id: FileId);
    fn read_at(&mut self, id: FileId, offset: u64, buf: &mut [u8]) -> Result<usize, FsError>;
    fn write_at(&mut self, id: FileId, offset: u64, data: &[u8]) -> Result<(), FsError>;
    fn info(&mut self, id: FileId) -> Result<Info, FsError>;
    fn stat(&mut self, path: &str) -> Result<Info, FsError>;
    /// Muda a data de modificação, em segundos desde 1970.
    fn set_modified(&mut self, path: &str, unix: u64) -> Result<(), FsError>;
    fn set_len(&mut self, id: FileId, len: u64) -> Result<(), FsError>;
    /// Próximo item de uma pasta. `position` começa em zero e avança a cada chamada.
    fn next_entry(&mut self, id: FileId, position: &mut u64) -> Result<Option<DirEntry>, FsError>;
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;
    fn remove_dir(&mut self, path: &str) -> Result<(), FsError>;
    /// Apaga um arquivo. Se estiver aberto, some da pasta e o espaço é liberado no
    /// último fechamento; com `only_closed`, falha com `Busy`.
    fn remove_file(&mut self, path: &str, only_closed: bool) -> Result<(), FsError>;
    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Result<(), FsError>;
    fn sync(&mut self) -> Result<(), FsError>;
    /// O programa pode apagar o que está em `path` ou mudar seu nome?
    fn can_change(&mut self, _path: &str) -> Result<(), FsError> {
        Ok(())
    }
    /// (total, livre) em bytes.
    fn space(&mut self) -> Result<(u64, u64), FsError>;
}

/// Disco em memória.
pub struct RamDisk(pub Vec<u8>);

impl RamDisk {
    fn range(&self, sector: u64, len: usize) -> Result<core::ops::Range<usize>, FsError> {
        let start = usize::try_from(sector).ok().and_then(|s| s.checked_mul(SECTOR)).ok_or(FsError::Io)?;
        let end = start.checked_add(len).filter(|&e| e <= self.0.len()).ok_or(FsError::Io)?;
        Ok(start..end)
    }
}

impl Device for RamDisk {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        buf.copy_from_slice(&self.0[self.range(sector, buf.len())?]);
        Ok(())
    }
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        let r = self.range(sector, data.len())?;
        self.0[r].copy_from_slice(data);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}
