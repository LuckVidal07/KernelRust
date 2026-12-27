//! Tabelas de páginas x86_64 de quatro níveis.

use crate::layout::{PAGE, PAGE_2M};

pub const PRESENT: u64 = 1;
pub const WRITE: u64 = 1 << 1;
pub const USER: u64 = 1 << 2;
/// Sem cache, para registradores de dispositivos.
pub const UNCACHED: u64 = 1 << 3 | 1 << 4;
const HUGE: u64 = 1 << 7;
pub const NO_EXEC: u64 = 1 << 63;
const ADDR: u64 = 0x000f_ffff_ffff_f000;

pub type Table = [u64; 512];

/// Como quem usa as tabelas obtém e enxerga memória física.
pub trait Phys {
    /// Quadro novo e zerado.
    fn alloc_table(&mut self) -> Option<u64>;
    /// Endereço virtual pelo qual a tabela física pode ser acessada.
    fn table(&self, phys: u64) -> *mut Table;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapError {
    OutOfMemory,
    AlreadyMapped,
    Misaligned,
}

pub struct Mapper<P> {
    pub root: u64,
    pub phys: P,
}

fn index(virt: u64, level: u32) -> usize {
    (virt >> (12 + 9 * level)) as usize & 511
}

impl<P: Phys> Mapper<P> {
    /// # Safety
    /// `root` deve ser uma tabela de nível 4 válida, de uso exclusivo enquanto
    /// este objeto existir, e `phys` deve devolver ponteiros válidos.
    pub unsafe fn new(root: u64, phys: P) -> Self {
        Self { root, phys }
    }

    fn entry(&mut self, table: u64, i: usize) -> &mut u64 {
        // SAFETY: contrato de `new`; `i < 512`.
        unsafe { &mut (*self.phys.table(table))[i] }
    }

    /// Mapeia `len` bytes. Usa páginas de 2 MiB onde o alinhamento permite se
    /// `huge` for verdadeiro. Nunca substitui um mapeamento existente.
    pub fn map(&mut self, virt: u64, phys: u64, len: u64, flags: u64, huge: bool) -> Result<(), MapError> {
        if (virt | phys | len) & (PAGE - 1) != 0 {
            return Err(MapError::Misaligned);
        }
        let mut off = 0;
        while off < len {
            let (v, p) = (virt + off, phys + off);
            let big = huge && (v | p) & (PAGE_2M - 1) == 0 && len - off >= PAGE_2M;
            let leaf = u32::from(big);
            let mut table = self.root;
            for level in (leaf + 1..4).rev() {
                table = self.descend(table, index(v, level), flags & USER)?;
            }
            let e = self.entry(table, index(v, leaf));
            if *e != 0 {
                return Err(MapError::AlreadyMapped);
            }
            *e = p | flags | PRESENT | if big { HUGE } else { 0 };
            off += if big { PAGE_2M } else { PAGE };
        }
        Ok(())
    }

    fn descend(&mut self, table: u64, i: usize, user: u64) -> Result<u64, MapError> {
        let e = *self.entry(table, i);
        if e & HUGE != 0 {
            return Err(MapError::AlreadyMapped);
        }
        if e & PRESENT != 0 {
            *self.entry(table, i) |= user;
            return Ok(e & ADDR);
        }
        let new = self.phys.alloc_table().ok_or(MapError::OutOfMemory)?;
        *self.entry(table, i) = new | PRESENT | WRITE | user;
        Ok(new)
    }

    /// Remove uma página de 4 KiB e devolve seu quadro. Quem chama deve
    /// invalidar a TLB.
    pub fn unmap(&mut self, virt: u64) -> Option<u64> {
        let mut table = self.root;
        for level in (1..4).rev() {
            let e = *self.entry(table, index(virt, level));
            if e & PRESENT == 0 || e & HUGE != 0 {
                return None;
            }
            table = e & ADDR;
        }
        let e = core::mem::take(self.entry(table, index(virt, 0)));
        (e & PRESENT != 0).then_some(e & ADDR)
    }

    /// Troca os bits de permissão de uma página de 4 KiB já mapeada.
    pub fn protect(&mut self, virt: u64, flags: u64) -> bool {
        let mut table = self.root;
        for level in (1..4).rev() {
            let e = *self.entry(table, index(virt, level));
            if e & PRESENT == 0 || e & HUGE != 0 {
                return false;
            }
            table = e & ADDR;
        }
        let e = self.entry(table, index(virt, 0));
        if *e & PRESENT == 0 {
            return false;
        }
        *e = *e & ADDR | flags | PRESENT;
        true
    }

    /// Primeira página mapeada em `from..end`, pulando de uma vez as regiões vazias.
    pub fn next_mapped(&mut self, from: u64, end: u64) -> Option<u64> {
        let mut virt = from & !(PAGE - 1);
        'search: while virt < end {
            let mut table = self.root;
            for level in (0..4).rev() {
                let e = *self.entry(table, index(virt, level));
                if e & PRESENT == 0 {
                    let size = PAGE << (9 * level);
                    virt = (virt & !(size - 1)).checked_add(size)?;
                    continue 'search;
                }
                if level == 0 || e & HUGE != 0 {
                    return Some(virt);
                }
                table = e & ADDR;
            }
        }
        None
    }

    /// Desfaz a metade baixa inteira, entregando a `free` cada quadro de dados e
    /// de tabela. Só vale para espaços de processo, que não usam páginas de 2 MiB.
    pub fn clear_low_half(&mut self, free: &mut impl FnMut(u64)) {
        for i in 0..256 {
            let e = core::mem::take(self.entry(self.root, i));
            if e & PRESENT != 0 {
                self.clear_table(e & ADDR, 2, free);
            }
        }
    }

    fn clear_table(&mut self, table: u64, level: u32, free: &mut impl FnMut(u64)) {
        for i in 0..512 {
            let e = *self.entry(table, i);
            if e & PRESENT == 0 {
                continue;
            }
            if level == 0 {
                free(e & ADDR);
            } else {
                self.clear_table(e & ADDR, level - 1, free);
            }
        }
        free(table);
    }

    /// Endereço físico e bits da entrada final que cobre `virt`.
    pub fn lookup(&mut self, virt: u64) -> Option<(u64, u64)> {
        let mut table = self.root;
        for level in (0..4).rev() {
            let e = *self.entry(table, index(virt, level));
            if e & PRESENT == 0 {
                return None;
            }
            if level == 0 || e & HUGE != 0 {
                let mask = (PAGE << (9 * level)) - 1;
                return Some(((e & ADDR & !mask) | (virt & mask), e & !ADDR));
            }
            table = e & ADDR;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(align(4096))]
    struct T(#[allow(dead_code)] Table);
    struct Host(usize);
    impl Phys for Host {
        fn alloc_table(&mut self) -> Option<u64> {
            self.0 = self.0.checked_sub(1)?;
            Some(Box::leak(Box::new(T([0; 512]))) as *mut T as u64)
        }
        fn table(&self, p: u64) -> *mut Table {
            p as *mut Table
        }
    }
    fn mapper(tables: usize) -> Mapper<Host> {
        let mut h = Host(tables + 1);
        let root = h.alloc_table().unwrap();
        unsafe { Mapper::new(root, h) }
    }

    #[test]
    fn mixes_page_sizes() {
        let mut m = mapper(10);
        let v = 0xffff_8000_0000_0000 + PAGE_2M - PAGE;
        m.map(v, PAGE_2M - PAGE, PAGE_2M + 2 * PAGE, WRITE | NO_EXEC, true).unwrap();
        assert_eq!(m.lookup(v + 5).unwrap().0, PAGE_2M - PAGE + 5);
        let (p, f) = m.lookup(v + PAGE + 0x12345).unwrap();
        assert_eq!((p, f & HUGE, f & NO_EXEC), (PAGE_2M + 0x12345, HUGE, NO_EXEC));
        assert_eq!(m.lookup(v + PAGE_2M + PAGE).unwrap().1 & HUGE, 0);
        assert_eq!(m.lookup(v + PAGE_2M + 2 * PAGE), None);
        assert_eq!(m.lookup(v - 1), None);
    }

    #[test]
    fn refuses_overwrite_and_unmaps() {
        let mut m = mapper(10);
        m.map(0x1000, 0x5000, PAGE, USER, false).unwrap();
        assert_eq!(m.map(0x1000, 0x6000, PAGE, 0, false), Err(MapError::AlreadyMapped));
        assert_eq!(m.map(0x1001, 0x6000, PAGE, 0, false), Err(MapError::Misaligned));
        assert_eq!(m.unmap(0x1000), Some(0x5000));
        assert_eq!((m.unmap(0x1000), m.lookup(0x1000)), (None, None));
    }

    #[test]
    fn walks_protects_and_clears() {
        let mut m = mapper(20);
        let pages = [0x1000, 0x20_0000, 0x7fff_ffff_e000];
        for (i, v) in pages.into_iter().enumerate() {
            m.map(v, (i as u64 + 1) << 12, PAGE, USER | WRITE, false).unwrap();
        }
        let (mut found, mut at) = (vec![], 0);
        while let Some(v) = m.next_mapped(at, 0x7fff_ffff_f000) {
            found.push(v);
            at = v + PAGE;
        }
        assert_eq!(found, pages);
        assert_eq!(m.next_mapped(0x2000, 0x20_0000), None);
        assert!(m.protect(0x1000, USER) && !m.protect(0x3000, USER));
        assert_eq!(m.lookup(0x1000), Some((0x1000, USER | PRESENT)));
        let mut freed = vec![];
        m.clear_low_half(&mut |f| freed.push(f));
        // 3 de dados; tabelas: nível 1 (3), nível 2 (2), nível 3 (2).
        assert_eq!(freed.len(), 10);
        assert_eq!(m.next_mapped(0, 0x7fff_ffff_f000), None);
    }

    #[test]
    fn out_of_memory() {
        assert_eq!(mapper(2).map(0, 0, PAGE, 0, false), Err(MapError::OutOfMemory));
    }
}
