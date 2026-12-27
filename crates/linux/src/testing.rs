//! Kernel de mentira para testar a camada no computador de desenvolvimento.

use abi::{MemError, Memory, Prot, Services};
use base::layout::{PAGE, USER_MIN, USER_TOP};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Fake {
    pages: BTreeMap<u64, (Prot, Vec<u8>)>,
    pub output: Vec<u8>,
    pub unknown: Vec<u64>,
}

fn range(addr: u64, len: u64) -> Result<std::ops::Range<u64>, MemError> {
    let end = addr.checked_add(len).ok_or(MemError::BadAddress)?;
    let ok = addr >= USER_MIN && end <= USER_TOP && (addr | len).is_multiple_of(PAGE);
    if ok { Ok(addr / PAGE..end / PAGE) } else { Err(MemError::BadAddress) }
}

impl Memory for Fake {
    fn map(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let r = range(addr, len)?;
        if prot.write && prot.exec {
            return Err(MemError::WritableCode);
        }
        if self.pages.range(r.clone()).next().is_some() {
            return Err(MemError::Overlap);
        }
        self.pages.extend(r.map(|p| (p, (prot, vec![0; PAGE as usize]))));
        Ok(())
    }
    fn map_anywhere(&mut self, len: u64, prot: Prot) -> Result<u64, MemError> {
        if len > 1 << 30 {
            return Err(MemError::OutOfMemory);
        }
        let at = self.pages.keys().last().map_or(USER_MIN, |p| (p + 2) * PAGE);
        self.map(at, len, prot).map(|()| at)
    }
    fn unmap(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        let r = range(addr, len)?;
        self.pages.retain(|p, _| !r.contains(p));
        Ok(())
    }
    fn protect(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        for p in range(addr, len)? {
            self.pages.get_mut(&p).ok_or(MemError::BadAddress)?.0 = prot;
        }
        Ok(())
    }
    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        for (i, b) in buf.iter_mut().enumerate() {
            let a = addr.checked_add(i as u64).ok_or(MemError::BadAddress)?;
            let (prot, data) = self.pages.get(&(a / PAGE)).ok_or(MemError::BadAddress)?;
            if !prot.read {
                return Err(MemError::BadAddress);
            }
            *b = data[(a % PAGE) as usize];
        }
        Ok(())
    }
    fn write(&mut self, addr: u64, src: &[u8]) -> Result<(), MemError> {
        for (i, b) in src.iter().enumerate() {
            let a = addr.checked_add(i as u64).ok_or(MemError::BadAddress)?;
            let (prot, data) = self.pages.get_mut(&(a / PAGE)).ok_or(MemError::BadAddress)?;
            if !prot.write {
                return Err(MemError::BadAddress);
            }
            data[(a % PAGE) as usize] = *b;
        }
        Ok(())
    }
}

impl Services for Fake {
    fn memory(&mut self) -> &mut dyn Memory {
        self
    }
    fn pid(&self) -> u32 {
        7
    }
    fn console_write(&mut self, data: &[u8]) {
        self.output.extend(data);
    }
    fn console_read(&mut self, _: &mut [u8]) -> usize {
        0
    }
    fn console_size(&self) -> (u16, u16) {
        (25, 80)
    }
    fn uptime_ns(&self) -> u64 {
        0
    }
    fn boot_time(&self) -> u64 {
        0
    }
    fn sleep_ns(&mut self, _: u64) {}
    fn yield_now(&mut self) {}
    fn random(&mut self, _: &mut [u8]) -> bool {
        false
    }
    fn set_tls(&mut self, _: u64) -> bool {
        true
    }
    fn log_unknown(&mut self, number: u64) {
        self.unknown.push(number);
    }
}
