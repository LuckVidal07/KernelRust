//! O volume de dados, compartilhado por todos os programas e pelo console.
//!
//! O kernel só monta uma partição criada pela própria ferramenta de imagem, no disco de
//! onde ele mesmo iniciou, e só enxerga o disco por uma janela limitada a ela. Nunca formata nada.

use crate::arch::timer;
use crate::sync::{Mutex, wait};
use crate::{ahci, mm, nvme, println, process, usb};
use abi::LaunchError;
use abi::section::{self, Backing};
use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use base::bootinfo::BootInfo;
use fs::gpt::{self, Slice};
use fs::{Device, DirEntry, FileId, Files, FsError, Info, OpenOptions, Volume};

type Res<T> = Result<T, FsError>;

type Disk = Box<dyn Device + Send>;

static VOLUME: Mutex<Option<Volume<Slice<Disk>>>> = Mutex::new(None);

/// Monta a partição de dados do disco de onde o sistema iniciou, e só dele. Devolve o
/// modelo do disco.
///
/// Quem inicia por um dispositivo USB não quer que os discos internos sejam usados: nesse
/// caso, os controladores deles nem são ligados.
pub fn init(info: &BootInfo) -> Option<String> {
    let mut found = Vec::new();
    if !info.boot_usb {
        found.extend(ahci::disks().into_iter().filter_map(|d| system_disk(d.model.clone(), Box::new(d), info)));
        found.extend(nvme::disks().into_iter().filter_map(|d| system_disk(d.model.clone(), Box::new(d), info)));
        return mount(found);
    }
    // O pendrive pode levar alguns segundos para voltar depois que o controlador reinicia.
    let limit = timer::ticks() + 10 * timer::HZ;
    loop {
        let new = usb::take_disks().into_iter();
        found.extend(new.filter_map(|d| system_disk(d.model.clone(), Box::new(d), info)));
        if !found.is_empty() || timer::ticks() > limit {
            return mount(found);
        }
        wait(timer::HZ / 10, || false);
        usb::update();
    }
}

type Found = (String, Slice<Disk>);

/// A partição de dados, se este for o disco do sistema.
fn system_disk(model: String, mut disk: Disk, info: &BootInfo) -> Option<Found> {
    let parts = gpt::partitions(&mut disk).unwrap_or_default();
    if info.boot_partition == [0; 16] || !parts.iter().any(|p| p.id == info.boot_partition) {
        return None;
    }
    let p = parts.iter().find(|p| p.kind == gpt::BASIC_DATA && p.name == fs::PARTITION)?;
    Some((model, Slice::new(disk, p)))
}

fn mount(mut found: Vec<Found>) -> Option<String> {
    if found.len() > 1 {
        println!("Disco      há {} cópias idênticas do sistema ligadas; retire as outras", found.len());
        return None;
    }
    let (model, part) = found.pop()?;
    match Volume::mount(part) {
        Ok(v) => {
            *VOLUME.lock() = Some(v);
            Some(model)
        }
        Err(e) => {
            crate::log!("disco: partição de dados recusada: {e:?}");
            None
        }
    }
}

/// Grava o que falta e larga o disco, antes de desligar a máquina. Depois disso, não há volume.
pub fn close() {
    let mut v = VOLUME.lock();
    if let Some(v) = v.as_mut() {
        let _ = v.sync();
    }
    *v = None;
}

/// Acesso ao volume, com uma operação de cada vez. Os programas do disco de boot aparecem
/// como arquivos só de leitura onde o volume não tem nada com o mesmo nome.
pub struct Shared;

/// Marca os `FileId` e números dos programas do disco de boot.
const BOOT: u32 = 1 << 31;

/// Onde os programas veem um arquivo do disco de boot.
pub fn boot_path(name: &str, image: &[u8]) -> String {
    let folder = if image.starts_with(b"\x7fELF") { "/bin/" } else { "/windows/system32/" };
    String::from(folder) + name
}

/// Programa do disco de boot com este caminho, e a posição dele na lista.
fn boot(path: &str) -> Option<(u32, &'static [u8])> {
    let (folder, name) = path.rsplit_once('/')?;
    let i = process::programs().position(|p| p.0.eq_ignore_ascii_case(name))?;
    let (_, image) = process::programs().nth(i)?;
    let home = boot_path("", image);
    home.trim_end_matches('/').eq_ignore_ascii_case(folder).then_some((i as u32, image))
}

fn boot_image(id: FileId) -> Option<&'static [u8]> {
    if id.0 & BOOT == 0 { None } else { process::programs().nth((id.0 & !BOOT) as usize).map(|p| p.1) }
}

fn boot_info(i: u32, image: &[u8]) -> Info {
    Info { size: image.len() as u64, directory: false, modified: process::boot_time(), id: u64::from(BOOT | i) << 32 }
}

/// O volume não tem este arquivo?
fn missing(e: FsError) -> bool {
    matches!(e, FsError::NotFound | FsError::NotDirectory | FsError::NoVolume)
}

fn with<R>(f: impl FnOnce(&mut Volume<Slice<Disk>>) -> Res<R>) -> Res<R> {
    let mut v = VOLUME.lock();
    let v = v.as_mut().ok_or(FsError::NoVolume)?;
    v.set_time(process::now());
    f(v)
}

/// No Linux, `/bin` é um atalho para `/usr/bin`. Aqui ela tem os programas do disco de
/// boot, e o que não estiver neles nem no volume é procurado lá.
fn merged(path: &str) -> Cow<'_, str> {
    let Some(rest) = path.strip_prefix("/bin/") else { return Cow::Borrowed(path) };
    let full = String::from("/usr/bin/") + rest;
    let elsewhere = boot(path).is_none() && with(|v| v.stat(path)).is_err_and(missing);
    if elsewhere && with(|v| v.stat(&full)).is_ok() { Cow::Owned(full) } else { Cow::Borrowed(path) }
}

/// A memória e o disco por trás dos arquivos mapeados.
pub struct Pages;

impl Backing for Pages {
    fn alloc(&self) -> Option<u64> {
        mm::spare_frame()
    }
    fn free(&self, frame: u64) {
        mm::free_frame(frame);
    }
    fn bytes(&self, frame: u64) -> *mut u8 {
        mm::phys_to_virt(frame)
    }
    fn load(&self, id: FileId, offset: u64, buf: &mut [u8]) -> Res<usize> {
        if let Some(image) = boot_image(id) {
            let rest = usize::try_from(offset).ok().and_then(|o| image.get(o..)).unwrap_or_default();
            let n = rest.len().min(buf.len());
            buf[..n].copy_from_slice(&rest[..n]);
            return Ok(n);
        }
        with(|v| v.read_at(id, offset, buf))
    }
    fn store(&self, id: FileId, offset: u64, data: &[u8]) -> Res<()> {
        with(|v| {
            // O arquivo pode ter encolhido enquanto se esperava a vez.
            let left = v.info(id)?.size.saturating_sub(offset);
            v.write_at(id, offset, &data[..left.min(data.len() as u64) as usize])
        })
    }
    fn open(&self, id: FileId) -> Res<u64> {
        if let Some(image) = boot_image(id) { Ok(image.len() as u64) } else { with(|v| v.reopen(id)) }
    }
    fn close(&self, id: FileId) {
        Shared.close(id);
    }
}

impl Files for Shared {
    fn open(&mut self, path: &str, options: OpenOptions) -> Res<FileId> {
        let path = &*merged(path);
        if let Some((i, _)) = boot(path)
            && with(|v| v.stat(path)).is_err_and(missing)
        {
            return match options {
                OpenOptions { create: true, exclusive: true, .. } => Err(FsError::Exists),
                OpenOptions { truncate: true, .. } => Err(FsError::Busy),
                _ => Ok(FileId(BOOT | i)),
            };
        }
        let id = with(|v| v.open(path, options))?;
        if options.truncate {
            section::resized(id, 0);
        }
        Ok(id)
    }
    fn close(&mut self, id: FileId) {
        if boot_image(id).is_some() {
            return;
        }
        let _ = with(|v| {
            v.close(id);
            Ok(())
        });
    }
    fn read_at(&mut self, id: FileId, offset: u64, buf: &mut [u8]) -> Res<usize> {
        let n = Pages.load(id, offset, buf)?;
        // Entre a leitura e isto, ninguém cede a vez.
        section::overlay(id, offset, &mut buf[..n]);
        Ok(n)
    }
    fn write_at(&mut self, id: FileId, offset: u64, data: &[u8]) -> Res<()> {
        if boot_image(id).is_some() {
            return Err(FsError::Busy);
        }
        with(|v| v.write_at(id, offset, data))?;
        section::written(id, offset, data);
        Ok(())
    }
    fn info(&mut self, id: FileId) -> Res<Info> {
        if let Some(image) = boot_image(id) {
            return Ok(boot_info(id.0 & !BOOT, image));
        }
        with(|v| v.info(id))
    }
    fn stat(&mut self, path: &str) -> Res<Info> {
        let path = &*merged(path);
        with(|v| v.stat(path)).or_else(|e| {
            if !missing(e) {
                return Err(e);
            }
            if let Some((i, image)) = boot(path) {
                return Ok(boot_info(i, image));
            }
            let folder =
                ["/", "/bin", "/windows", "/windows/system32"].iter().position(|p| p.eq_ignore_ascii_case(path));
            let i = folder.ok_or(e)? as u64;
            Ok(Info {
                size: 0,
                directory: true,
                modified: process::boot_time(),
                id: u64::from(BOOT) << 32 | 1 << 31 | i,
            })
        })
    }
    fn set_modified(&mut self, path: &str, unix: u64) -> Res<()> {
        with(|v| v.set_modified(path, unix))
    }
    fn set_len(&mut self, id: FileId, len: u64) -> Res<()> {
        if boot_image(id).is_some() {
            return Err(FsError::Busy);
        }
        with(|v| v.set_len(id, len))?;
        section::resized(id, len);
        Ok(())
    }
    fn next_entry(&mut self, id: FileId, position: &mut u64) -> Res<Option<DirEntry>> {
        if boot_image(id).is_some() {
            return Err(FsError::NotDirectory);
        }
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

/// Este caminho leva a um programa do disco de boot, e não a um arquivo do volume?
pub fn from_boot(path: &str) -> bool {
    boot(path).is_some() && with(|v| v.stat(path)).is_err_and(missing)
}

/// Conteúdo de um programa, sem copiá-lo se for do disco de boot.
pub fn image(files: &mut impl Files, path: &str, max: u64) -> Result<Cow<'static, [u8]>, LaunchError> {
    if let Ok(id) = files.open(path, OpenOptions::default()) {
        let found = boot_image(id);
        files.close(id);
        if let Some(image) = found {
            return Ok(Cow::Borrowed(image));
        }
    }
    read_file(files, path, max).map(Cow::Owned).map_err(|e| match e {
        FsError::TooLarge => LaunchError::NoMemory,
        FsError::Io | FsError::Corrupt => LaunchError::Disk,
        FsError::IsDirectory => LaunchError::Format,
        _ => LaunchError::NotFound,
    })
}

/// Lê um arquivo inteiro, de até `max` bytes.
pub fn read_file(files: &mut impl Files, path: &str, max: u64) -> Res<Vec<u8>> {
    let id = files.open(path, OpenOptions::default())?;
    let result = (|| {
        let info = files.info(id)?;
        if info.directory {
            return Err(FsError::IsDirectory);
        }
        let mut data = Vec::new();
        if info.size > max || data.try_reserve_exact(info.size as usize).is_err() {
            return Err(FsError::TooLarge);
        }
        data.resize(info.size as usize, 0);
        let n = files.read_at(id, 0, &mut data)?;
        data.truncate(n);
        Ok(data)
    })();
    files.close(id);
    result
}

pub fn write_file(path: &str, data: &[u8]) -> Res<()> {
    let id = Shared.open(path, OpenOptions { create: true, exclusive: false, truncate: true, write: true })?;
    let result = Shared.write_at(id, 0, data);
    Shared.close(id);
    result
}
