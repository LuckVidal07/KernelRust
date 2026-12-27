//! O volume de dados, compartilhado por todos os programas e pelo console.
//!
//! O kernel só monta uma partição criada pela própria ferramenta de imagem, e só
//! enxerga o disco por uma janela limitada a ela. Nunca formata nada.

use crate::ahci::{self, Disk};
use crate::process;
use crate::sync::Mutex;
use alloc::string::String;
use alloc::vec::Vec;
use fs::gpt::{self, Slice};
use fs::{DirEntry, FileId, Files, FsError, Info, OpenOptions, Volume};

type Res<T> = Result<T, FsError>;

static VOLUME: Mutex<Option<Volume<Slice<Disk>>>> = Mutex::new(None);

/// Procura os discos e monta a partição do Fusao. Devolve o modelo do disco.
pub fn init() -> Option<String> {
    for mut disk in ahci::disks() {
        let parts = gpt::partitions(&mut disk).unwrap_or_default();
        let Some(p) = parts.iter().find(|p| p.kind == gpt::BASIC_DATA && p.name == fs::PARTITION) else { continue };
        let model = disk.model.clone();
        match Volume::mount(Slice::new(disk, p)) {
            Ok(v) => {
                *VOLUME.lock() = Some(v);
                return Some(model);
            }
            Err(e) => crate::log!("disco: partição de dados recusada: {e:?}"),
        }
    }
    None
}

/// Acesso ao volume, com uma operação de cada vez.
pub struct Shared;

fn with<R>(f: impl FnOnce(&mut Volume<Slice<Disk>>) -> Res<R>) -> Res<R> {
    let mut v = VOLUME.lock();
    let v = v.as_mut().ok_or(FsError::NoVolume)?;
    v.set_time(process::now());
    f(v)
}

impl Files for Shared {
    fn open(&mut self, path: &str, options: OpenOptions) -> Res<FileId> {
        with(|v| v.open(path, options))
    }
    fn close(&mut self, id: FileId) {
        let _ = with(|v| {
            v.close(id);
            Ok(())
        });
    }
    fn read_at(&mut self, id: FileId, offset: u64, buf: &mut [u8]) -> Res<usize> {
        with(|v| v.read_at(id, offset, buf))
    }
    fn write_at(&mut self, id: FileId, offset: u64, data: &[u8]) -> Res<()> {
        with(|v| v.write_at(id, offset, data))
    }
    fn info(&mut self, id: FileId) -> Res<Info> {
        with(|v| v.info(id))
    }
    fn stat(&mut self, path: &str) -> Res<Info> {
        with(|v| v.stat(path))
    }
    fn set_modified(&mut self, path: &str, unix: u64) -> Res<()> {
        with(|v| v.set_modified(path, unix))
    }
    fn set_len(&mut self, id: FileId, len: u64) -> Res<()> {
        with(|v| v.set_len(id, len))
    }
    fn next_entry(&mut self, id: FileId, position: &mut u64) -> Res<Option<DirEntry>> {
        with(|v| v.next_entry(id, position))
    }
    fn create_dir(&mut self, path: &str) -> Res<()> {
        with(|v| v.create_dir(path))
    }
    fn remove_dir(&mut self, path: &str) -> Res<()> {
        with(|v| v.remove_dir(path))
    }
    fn remove_file(&mut self, path: &str, only_closed: bool) -> Res<()> {
        with(|v| v.remove_file(path, only_closed))
    }
    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Res<()> {
        with(|v| v.rename(from, to, replace))
    }
    fn sync(&mut self) -> Res<()> {
        with(|v| v.sync())
    }
    fn space(&mut self) -> Res<(u64, u64)> {
        with(|v| v.space())
    }
}

/// Lê um arquivo inteiro, de até `max` bytes.
pub fn read_file(path: &str, max: u64) -> Res<Vec<u8>> {
    let id = Shared.open(path, OpenOptions::default())?;
    let result = (|| {
        let info = Shared.info(id)?;
        if info.directory {
            return Err(FsError::IsDirectory);
        }
        let mut data = Vec::new();
        if info.size > max || data.try_reserve_exact(info.size as usize).is_err() {
            return Err(FsError::TooLarge);
        }
        data.resize(info.size as usize, 0);
        let n = Shared.read_at(id, 0, &mut data)?;
        data.truncate(n);
        Ok(data)
    })();
    Shared.close(id);
    result
}

pub fn write_file(path: &str, data: &[u8]) -> Res<()> {
    let id = Shared.open(path, OpenOptions { create: true, exclusive: false, truncate: true })?;
    let result = Shared.write_at(id, 0, data);
    Shared.close(id);
    result
}
