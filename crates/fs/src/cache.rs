//! Acesso ao dispositivo por posição em bytes, com cache de leitura. As escritas vão ao
//! disco na ordem em que foram feitas; só alterações seguidas no mesmo setor da tabela
//! de blocos são juntadas (`write_table`), e `settle` as grava no fim da operação. Assim,
//! desligar a máquina de repente perde no máximo a operação em andamento.

use crate::{Device, FsError, SECTOR};
use alloc::boxed::Box;
use alloc::vec::Vec;

const BLOCK: usize = 4096;
const ENTRIES: usize = 64;

struct Entry {
    block: u64,
    used: u64,
    data: Box<[u8; BLOCK]>,
}

pub struct Cache<D> {
    pub device: D,
    entries: Vec<Entry>,
    clock: u64,
    /// Setor da tabela que ainda não foi ao disco, e onde vai cada cópia dele.
    pending: Option<(Vec<u64>, [u8; SECTOR])>,
}

impl<D: Device> Cache<D> {
    pub fn new(device: D) -> Self {
        Self { device, entries: Vec::new(), clock: 0, pending: None }
    }

    /// Quantos bytes do bloco existem no dispositivo.
    fn block_len(&self, block: u64) -> usize {
        let total = self.device.sectors().saturating_mul(SECTOR as u64);
        total.saturating_sub(block * BLOCK as u64).min(BLOCK as u64) as usize
    }

    fn load(&mut self, block: u64) -> Result<usize, FsError> {
        self.clock += 1;
        if let Some(i) = self.entries.iter().position(|e| e.block == block) {
            self.entries[i].used = self.clock;
            return Ok(i);
        }
        let len = self.block_len(block);
        if len == 0 {
            return Err(FsError::Corrupt);
        }
        // O disco precisa estar em dia antes de ser lido.
        self.settle()?;
        let i = if self.entries.len() < ENTRIES {
            self.entries.push(Entry { block: u64::MAX, used: 0, data: Box::new([0; BLOCK]) });
            self.entries.len() - 1
        } else {
            (0..ENTRIES).min_by_key(|&i| self.entries[i].used).unwrap()
        };
        let e = &mut self.entries[i];
        // Inválida até a leitura dar certo.
        e.block = u64::MAX;
        self.device.read(block * (BLOCK / SECTOR) as u64, &mut e.data[..len])?;
        e.block = block;
        e.used = self.clock;
        Ok(i)
    }

    pub fn read(&mut self, mut at: u64, mut buf: &mut [u8]) -> Result<(), FsError> {
        // Trechos grandes vão direto: o disco nunca está atrás do cache.
        if at.is_multiple_of(SECTOR as u64) && buf.len() >= BLOCK {
            self.settle()?;
            let whole = buf.len() / SECTOR * SECTOR;
            let (head, tail) = buf.split_at_mut(whole);
            self.device.read(at / SECTOR as u64, head)?;
            at += whole as u64;
            buf = tail;
        }
        while !buf.is_empty() {
            let (block, off) = (at / BLOCK as u64, (at % BLOCK as u64) as usize);
            let i = self.load(block)?;
            let n = buf.len().min(BLOCK - off);
            if off + n > self.block_len(block) {
                return Err(FsError::Corrupt);
            }
            let (head, tail) = buf.split_at_mut(n);
            head.copy_from_slice(&self.entries[i].data[off..off + n]);
            buf = tail;
            at += n as u64;
        }
        Ok(())
    }

    /// Altera uma palavra em todas as cópias da tabela, que ficam a `step` bytes uma da
    /// outra. O setor só vai ao disco quando outra coisa for escrita, ou em `settle`.
    pub fn write_table(&mut self, at: u64, v: [u8; 4], copies: u32, step: u64) -> Result<(), FsError> {
        let sector = at / SECTOR as u64;
        if self.pending.as_ref().is_some_and(|(to, _)| to[0] != sector) {
            self.settle()?;
        }
        let i = self.load(at / BLOCK as u64)?;
        let off = (at % BLOCK as u64) as usize;
        let data = &mut self.entries[i].data;
        data[off..off + 4].copy_from_slice(&v);
        let start = off / SECTOR * SECTOR;
        let now = *data[start..].first_chunk().unwrap();
        match &mut self.pending {
            Some((_, old)) => *old = now,
            None => {
                let to = (0..u64::from(copies)).map(|k| sector + k * step / SECTOR as u64).collect();
                self.pending = Some((to, now));
            }
        }
        Ok(())
    }

    /// Grava o que `write_table` deixou para depois.
    pub fn settle(&mut self) -> Result<(), FsError> {
        let Some((to, data)) = self.pending.take() else { return Ok(()) };
        for (k, &sector) in to.iter().enumerate() {
            let done = self.device.write(sector, &data);
            // Das outras cópias o cache não sabe; em caso de erro, nem da primeira.
            if k > 0 || done.is_err() {
                self.entries.retain(|e| e.block != sector * SECTOR as u64 / BLOCK as u64);
            }
            done?;
        }
        Ok(())
    }

    pub fn write(&mut self, mut at: u64, mut data: &[u8]) -> Result<(), FsError> {
        self.settle()?;
        if at.is_multiple_of(SECTOR as u64) && data.len() >= BLOCK {
            let whole = data.len() / SECTOR * SECTOR;
            let (first, last) = (at / BLOCK as u64, (at + whole as u64 - 1) / BLOCK as u64);
            self.entries.retain(|e| !(first..=last).contains(&e.block));
            self.device.write(at / SECTOR as u64, &data[..whole])?;
            at += whole as u64;
            data = &data[whole..];
        }
        while !data.is_empty() {
            let (block, off) = (at / BLOCK as u64, (at % BLOCK as u64) as usize);
            let i = self.load(block)?;
            let n = data.len().min(BLOCK - off);
            if off + n > self.block_len(block) {
                return Err(FsError::Corrupt);
            }
            self.entries[i].data[off..off + n].copy_from_slice(&data[..n]);
            let (a, b) = (off / SECTOR, (off + n).div_ceil(SECTOR));
            let sector = block * (BLOCK / SECTOR) as u64 + a as u64;
            if let Err(e) = self.device.write(sector, &self.entries[i].data[a * SECTOR..b * SECTOR]) {
                // Não se sabe o que ficou no disco.
                self.entries.remove(i);
                return Err(e);
            }
            data = &data[n..];
            at += n as u64;
        }
        Ok(())
    }
}
