//! Recursos dentro de um programa: ícones, versão, textos e dados próprios. O formato é
//! o da seção `.rsrc`, publicado pela Microsoft em "PE Format".
//!
//! Um módulo carregado é lido como está na memória. Um aberto só como dados
//! (`LOAD_LIBRARY_AS_DATAFILE`) está como no arquivo, e seu handle tem o bit 0 ligado.

use crate::*;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::ptr::null;
use ntabi::mem;

const INVALID: u64 = u64::MAX;
const DATA_NOT_FOUND: u32 = 1812;
const TYPE_NOT_FOUND: u32 = 1813;
const NAME_NOT_FOUND: u32 = 1814;
const LANGUAGE_NOT_FOUND: u32 = 1815;

/// Bytes de uma imagem que pode vir de um arquivo qualquer: nada é lido sem conferir.
struct Image {
    bytes: &'static [u8],
    /// Está como no arquivo, e não como na memória.
    raw: bool,
}

/// Tipo ou nome de um recurso: um número ou um texto.
enum Key {
    Id(u32),
    Name(Vec<u16>),
}

impl Key {
    /// `#123` também é um número.
    fn new(text: &[u16]) -> Self {
        let digits = text.strip_prefix(&[u16::from(b'#')]).filter(|d| !d.is_empty());
        let number = digits.and_then(|d| {
            d.iter().try_fold(0u32, |n, &c| {
                let digit = char::from_u32(c.into())?.to_digit(10)?;
                n.checked_mul(10)?.checked_add(digit)
            })
        });
        number.map_or_else(|| Self::Name(text.iter().map(|&c| locale::upper(c)).collect()), Self::Id)
    }
    unsafe fn wide(p: *const u16) -> Self {
        match u16::try_from(p.addr()) {
            Ok(id) => Self::Id(id.into()),
            // SAFETY: contrato das funções que chamam esta.
            Err(_) => Self::new(unsafe { wstr(p) }),
        }
    }
    unsafe fn narrow(p: *const u8) -> Self {
        match u16::try_from(p.addr()) {
            Ok(id) => Self::Id(id.into()),
            // SAFETY: idem.
            Err(_) => Self::new(&unsafe { cstr(p) }.iter().map(|&c| c.into()).collect::<Vec<u16>>()),
        }
    }
}

impl Image {
    fn of(module: usize) -> Option<Self> {
        let raw = module & 1 != 0;
        let base = module & !3;
        let base = if base == 0 { module::program_base() } else { base };
        let len = if raw {
            mapping::length(base)?
        } else {
            // SAFETY: cabeçalho de um módulo carregado, que o carregador já conferiu.
            unsafe {
                let pe = ((base + 0x3c) as *const u32).read() as usize;
                ((base + pe + 0x50) as *const u32).read() as usize
            }
        };
        // SAFETY: a vista ou o módulo tem este tamanho, e continua lá enquanto o handle valer.
        Some(Self { bytes: unsafe { core::slice::from_raw_parts(base as *const u8, len) }, raw })
    }
    fn u16(&self, at: usize) -> Option<usize> {
        let b = self.bytes.get(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes([b[0], b[1]]).into())
    }
    fn u32(&self, at: usize) -> Option<usize> {
        let b = self.bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
    /// Onde fica, nestes bytes, um endereço da imagem.
    fn offset(&self, rva: usize) -> Option<usize> {
        if !self.raw {
            return Some(rva);
        }
        let pe = self.u32(0x3c)?;
        let first = pe + 24 + self.u16(pe + 20)?;
        (0..self.u16(pe + 6)?).find_map(|i| {
            let s = first + i * 40;
            let (start, size, file) = (self.u32(s + 12)?, self.u32(s + 16)?, self.u32(s + 20)?);
            (start..start + size).contains(&rva).then(|| rva - start + file)
        })
    }
    /// Início dos recursos.
    fn root(&self) -> Option<usize> {
        let optional = self.u32(0x3c)? + 24;
        // Um programa de 32 bits tem o cabeçalho menor.
        let folders = optional + if self.u16(optional)? == 0x20b { 112 } else { 96 };
        let rva = self.u32(folders + 2 * 8)?;
        if rva == 0 { None } else { self.offset(rva) }
    }
    fn entries(&self, folder: usize) -> Option<impl Iterator<Item = (usize, usize)>> {
        let count = self.u16(folder + 12)? + self.u16(folder + 14)?;
        Some((0..count).map_while(move |i| Some((self.u32(folder + 16 + i * 8)?, self.u32(folder + 20 + i * 8)?))))
    }
    /// Item de uma pasta.
    fn child(&self, root: usize, folder: usize, key: &Key) -> Option<usize> {
        const NAMED: usize = 0x8000_0000;
        let matches = |id: usize| match key {
            Key::Id(n) => id == *n as usize,
            Key::Name(name) if id & NAMED != 0 => {
                let at = root + (id & !NAMED);
                self.u16(at) == Some(name.len())
                    && (name.iter().enumerate())
                        .all(|(i, &c)| self.u16(at + 2 + i * 2).is_some_and(|u| locale::upper(u as u16) == c))
            }
            Key::Name(_) => false,
        };
        self.entries(folder)?.find(|e| matches(e.0)).map(|e| root + (e.1 & !NAMED))
    }
    /// Descrição de um recurso: endereço e tamanho.
    fn find(&self, kind: &Key, name: &Key, language: u16) -> Result<usize, u32> {
        let root = self.root().ok_or(DATA_NOT_FOUND)?;
        let names = self.child(root, root, kind).ok_or(TYPE_NOT_FOUND)?;
        let languages = self.child(root, names, name).ok_or(NAME_NOT_FOUND)?;
        // Sem o idioma pedido: português, inglês, o que não tem idioma e, por fim, o primeiro.
        let rank = |id: usize| match (id as u16, id & 0x3ff) {
            (l, _) if l == language && l != 0 => 0,
            (regional::PORTUGUESE, _) => 1,
            (_, 0x16) => 2,
            (0x409, _) => 3,
            (_, 9) => 4,
            (_, 0) => 5,
            _ => 6,
        };
        let entries = self.entries(languages).ok_or(LANGUAGE_NOT_FOUND)?;
        let best = entries.min_by_key(|e| rank(e.0)).ok_or(LANGUAGE_NOT_FOUND)?;
        let entry = root + (best.1 & 0x7fff_ffff);
        if entry + 16 > self.bytes.len() { Err(DATA_NOT_FOUND) } else { Ok(entry) }
    }
}

fn find(module: usize, kind: &Key, name: &Key, language: u16) -> usize {
    let found =
        Image::of(module).ok_or(DATA_NOT_FOUND).and_then(|i| Ok(i.bytes[i.find(kind, name, language)?..].as_ptr()));
    found.map_or_else(|e| fail(e) as usize, |p| p.addr())
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindResourceExW(module: usize, kind: *const u16, name: *const u16, lang: u16) -> usize {
    // SAFETY: contrato da função.
    unsafe { find(module, &Key::wide(kind), &Key::wide(name), lang) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindResourceExA(module: usize, kind: *const u8, name: *const u8, lang: u16) -> usize {
    // SAFETY: idem.
    unsafe { find(module, &Key::narrow(kind), &Key::narrow(name), lang) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindResourceW(module: usize, name: *const u16, kind: *const u16) -> usize {
    // SAFETY: idem.
    unsafe { FindResourceExW(module, kind, name, 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FindResourceA(module: usize, name: *const u8, kind: *const u8) -> usize {
    // SAFETY: idem.
    unsafe { FindResourceExA(module, kind, name, 0) }
}

/// Endereço dos dados de um recurso achado em `module`.
#[unsafe(no_mangle)]
pub extern "system" fn LoadResource(module: usize, entry: usize) -> usize {
    let data = || {
        let image = Image::of(module)?;
        let at = entry.checked_sub(image.bytes.as_ptr().addr())?;
        let (rva, len) = (image.u32(at)?, image.u32(at + 4)?);
        let from = image.offset(rva)?;
        Some(image.bytes.get(from..from.checked_add(len)?)?.as_ptr().addr())
    };
    data().unwrap_or_else(|| fail(DATA_NOT_FOUND) as usize)
}
#[unsafe(no_mangle)]
pub extern "system" fn SizeofResource(module: usize, entry: usize) -> u32 {
    let size = || {
        let image = Image::of(module)?;
        image.u32(entry.checked_sub(image.bytes.as_ptr().addr())? + 4)
    };
    size().map_or_else(|| fail(DATA_NOT_FOUND) as u32, |n| n as u32)
}
/// Os dados já estão na memória.
#[unsafe(no_mangle)]
pub extern "system" fn LockResource(data: usize) -> usize {
    data
}
#[unsafe(no_mangle)]
pub extern "system" fn FreeResource(_data: usize) -> i32 {
    0
}

/// Abre um programa ou uma DLL só para ler: nada dele é executado.
pub fn open(name: &[u16]) -> usize {
    let file = name.rsplit(|&c| matches!(u8::try_from(c), Ok(b'\\' | b'/' | b':'))).next().unwrap_or_default();
    let mut path = name.to_vec();
    if !file.contains(&b'.'.into()) {
        path.extend(".dll".encode_utf16());
    }
    // Sem pasta, a do programa e depois a do sistema.
    if file.len() == name.len() {
        match process::locate(&path) {
            Some(p) => path = p,
            None => return fail(error::FILE_NOT_FOUND) as usize,
        }
    }
    path.push(0);
    const READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    // SAFETY: texto local, terminado em zero.
    let h = unsafe { file::CreateFileW(path.as_ptr(), READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0) };
    if h == INVALID {
        return 0;
    }
    // SAFETY: sem nome.
    let mapping = unsafe { mapping::CreateFileMappingW(h, 0, mem::READONLY, 0, 0, null()) };
    file::CloseHandle(h);
    if mapping == 0 {
        return 0;
    }
    let base = mapping::MapViewOfFile(mapping, 4, 0, 0, 0);
    file::CloseHandle(mapping);
    if base == 0 {
        return 0;
    }
    let image = Image::of(base | 1);
    let is_program =
        image.is_some_and(|i| i.u16(0) == Some(0x5a4d) && i.u32(0x3c).and_then(|pe| i.u32(pe)) == Some(0x4550));
    if !is_program {
        mapping::UnmapViewOfFile(base);
        return fail(193) as usize; // ERROR_BAD_EXE_FORMAT
    }
    base | 1
}
