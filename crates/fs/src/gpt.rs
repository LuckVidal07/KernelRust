//! Tabela de partições GPT, só leitura.

use crate::{Device, FsError, SECTOR};
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    pub kind: [u8; 16],
    /// Identificador único desta partição.
    pub id: [u8; 16],
    pub first: u64,
    pub sectors: u64,
    pub name: String,
}

/// "Dados básicos da Microsoft", o tipo que Windows e Linux abrem normalmente.
pub const BASIC_DATA: [u8; 16] =
    [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7];

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut c, &b| {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = c >> 1 ^ if c & 1 != 0 { 0xedb8_8320 } else { 0 };
        }
        c
    })
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Lê a tabela principal, conferindo as somas de verificação.
pub fn partitions(dev: &mut impl Device) -> Result<Vec<Partition>, FsError> {
    let mut h = [0u8; SECTOR];
    dev.read(1, &mut h)?;
    let size = u32_at(&h, 12) as usize;
    if &h[..8] != b"EFI PART" || !(92..=SECTOR).contains(&size) {
        return Err(FsError::NotFound);
    }
    let sum = u32_at(&h, 16);
    let mut copy = h;
    copy[16..20].fill(0);
    if crc32(&copy[..size]) != sum {
        return Err(FsError::Corrupt);
    }
    let (count, entry) = (u32_at(&h, 80) as usize, u32_at(&h, 84) as usize);
    if entry != 128 || count > 1024 {
        return Err(FsError::Corrupt);
    }
    let mut table = alloc::vec![0; (count * entry).next_multiple_of(SECTOR)];
    dev.read(u64_at(&h, 72), &mut table)?;
    if crc32(&table[..count * entry]) != u32_at(&h, 88) {
        return Err(FsError::Corrupt);
    }
    let mut out = Vec::new();
    for e in table[..count * entry].as_chunks::<128>().0.iter().filter(|e| e[..16] != [0; 16]) {
        let (first, last) = (u64_at(e, 32), u64_at(e, 40));
        if first < 2 || last < first || last >= dev.sectors() {
            return Err(FsError::Corrupt);
        }
        let units = e[56..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0);
        let name = char::decode_utf16(units).map(|c| c.unwrap_or('?')).collect();
        out.push(Partition {
            kind: *e.first_chunk().unwrap(),
            id: e[16..32].try_into().unwrap(),
            first,
            sectors: last - first + 1,
            name,
        });
    }
    Ok(out)
}

/// Janela sobre uma partição. Nada fora dela pode ser lido nem escrito.
pub struct Slice<D> {
    disk: D,
    first: u64,
    sectors: u64,
}

impl<D: Device> Slice<D> {
    pub fn new(disk: D, p: &Partition) -> Self {
        Self { disk, first: p.first, sectors: p.sectors }
    }

    fn map(&self, sector: u64, len: usize) -> Result<u64, FsError> {
        let end = sector.checked_add((len / SECTOR) as u64);
        if !len.is_multiple_of(SECTOR) || end.is_none_or(|e| e > self.sectors) {
            return Err(FsError::Io);
        }
        Ok(self.first + sector)
    }
}

impl<D: Device> Device for Slice<D> {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        self.disk.read(self.map(sector, buf.len())?, buf)
    }
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        self.disk.write(self.map(sector, data.len())?, data)
    }
    fn flush(&mut self) -> Result<(), FsError> {
        self.disk.flush()
    }
}
