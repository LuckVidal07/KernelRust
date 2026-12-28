//! Tabelas de páginas x86_64 de quatro níveis.

use crate::layout::{PAGE, PAGE_2M};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const PRESENT: u64 = 1;
pub const WRITE: u64 = 1 << 1;
pub const USER: u64 = 1 << 2;
/// Sem cache, para registradores de dispositivos.
pub const UNCACHED: u64 = 1 << 3 | 1 << 4;
/// Escrita combinada, para a memória de vídeo: muito mais rápida que sem cache. Vale
/// depois que o kernel ajusta a PAT; antes disso, é só um cache comum.
pub const COMBINED: u64 = 1 << 3;
/// O próprio processador liga este bit quando alguém escreve na página.
pub const DIRTY: u64 = 1 << 6;
const HUGE: u64 = 1 << 7;
/// Página prometida, mas ainda sem quadro. É um dos bits que o processador ignora.
const LAZY: u64 = 1 << 9;
/// O endereço não é de um quadro de RAM: é memória de um dispositivo, que nunca volta ao
/// alocador. Outro bit que o processador ignora.
pub const FOREIGN: u64 = 1 << 10;
/// O quadro é de RAM, mas o dono dele não são estas tabelas, que nunca o devolvem. Outro bit
/// que o processador ignora.
pub const SHARED: u64 = 1 << 11;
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

/// Uma página que deixou de ter quadro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cleared {
    pub frame: u64,
    /// O quadro tem outro dono.
    pub shared: bool,
    pub dirty: bool,
}

fn atomic(e: &mut u64) -> &AtomicU64 {
    // SAFETY: mesmo tamanho e alinhamento, e o empréstimo é exclusivo.
    unsafe { AtomicU64::from_ptr(e) }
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

    /// Promete uma página de 4 KiB: `lazy` passa a devolver `flags`, e o quadro só é
    /// entregue depois, com `fill`.
    pub fn map_lazy(&mut self, virt: u64, flags: u64) -> Result<(), MapError> {
        let mut table = self.root;
        for level in (1..4).rev() {
            table = self.descend(table, index(virt, level), flags & USER)?;
        }
        let e = self.entry(table, index(virt, 0));
        if *e != 0 {
            return Err(MapError::AlreadyMapped);
        }
        *e = flags | LAZY;
        Ok(())
    }

    /// Entrada final de uma página de 4 KiB, se as tabelas até ela existirem.
    fn leaf(&mut self, virt: u64) -> Option<&mut u64> {
        let mut table = self.root;
        for level in (1..4).rev() {
            let e = *self.entry(table, index(virt, level));
            if e & PRESENT == 0 || e & HUGE != 0 {
                return None;
            }
            table = e & ADDR;
        }
        Some(self.entry(table, index(virt, 0)))
    }

    /// Permissões de uma página prometida e ainda sem quadro.
    pub fn lazy(&mut self, virt: u64) -> Option<u64> {
        self.leaf(virt).filter(|e| **e & (PRESENT | LAZY) == LAZY).map(|e| *e & !LAZY)
    }

    /// Entrega o quadro de uma página prometida. `extra` é zero ou `SHARED`.
    pub fn fill(&mut self, virt: u64, phys: u64, extra: u64) {
        if let Some(e) = self.leaf(virt).filter(|e| **e & (PRESENT | LAZY) == LAZY) {
            *e = *e & !LAZY | phys | PRESENT | extra;
        }
    }

    /// Marca uma página presente como escrita, para quem escreve por outro endereço.
    pub fn touch(&mut self, virt: u64) {
        if let Some(e) = self.leaf(virt).filter(|e| **e & PRESENT != 0) {
            atomic(e).fetch_or(DIRTY, Relaxed);
        }
    }

    /// A página foi escrita? Volta a contar do zero depois que quem chama invalidar a TLB.
    pub fn take_dirty(&mut self, virt: u64) -> bool {
        self.leaf(virt).is_some_and(|e| *e & PRESENT != 0 && atomic(e).fetch_and(!DIRTY, Relaxed) & DIRTY != 0)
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

    /// Remove uma página de 4 KiB e devolve seu quadro, se já tinha um e ele é de RAM. Quem
    /// chama deve invalidar a TLB.
    pub fn unmap(&mut self, virt: u64) -> Option<u64> {
        self.clear(virt, false).map(|c| c.frame)
    }

    /// Como `unmap`, com mais detalhes. Com `keep`, a página volta a ser só prometida, com as
    /// mesmas permissões.
    pub fn clear(&mut self, virt: u64, keep: bool) -> Option<Cleared> {
        let e = self.leaf(virt)?;
        let promise = if keep && *e != 0 { *e & (USER | WRITE | NO_EXEC) | LAZY } else { 0 };
        // Um programa em outro núcleo pode estar escrevendo na página neste instante.
        let old = atomic(e).swap(promise, Relaxed);
        let (shared, dirty) = (old & (SHARED | FOREIGN) != 0, old & DIRTY != 0);
        (old & PRESENT != 0).then_some(Cleared { frame: old & ADDR, shared, dirty })
    }

    /// Troca os bits de permissão de uma página de 4 KiB já mapeada.
    pub fn protect(&mut self, virt: u64, flags: u64) -> bool {
        let Some(e) = self.leaf(virt).filter(|e| **e != 0) else { return false };
        // Só o processador mexe nela ao mesmo tempo, e só para ligar bits.
        let new = |e| Some(e & (ADDR | PRESENT | LAZY | SHARED | FOREIGN | DIRTY) | flags);
        let _ = atomic(e).try_update(Relaxed, Relaxed, new);
        if flags & USER != 0 {
            // Uma área criada sem acesso tem tabelas que também o negam.
            let mut table = self.root;
            for level in (1..4).rev() {
                let e = self.entry(table, index(virt, level));
                *e |= USER;
                table = *e & ADDR;
            }
        }
        true
    }

    /// Primeira página mapeada ou prometida em `from..end`, pulando de uma vez as regiões vazias.
    pub fn next_mapped(&mut self, from: u64, end: u64) -> Option<u64> {
        let mut virt = from & !(PAGE - 1);
        'search: while virt < end {
            let mut table = self.root;
            for level in (0..4).rev() {
                let e = *self.entry(table, index(virt, level));
                if level == 0 && e != 0 {
                    return Some(virt);
                }
                if e & PRESENT == 0 {
                    let size = PAGE << (9 * level);
                    virt = (virt & !(size - 1)).checked_add(size)?;
                    continue 'search;
                }
                if e & HUGE != 0 {
                    return Some(virt);
                }
                table = e & ADDR;
            }
        }
        None
    }

    /// Desfaz a metade baixa inteira, entregando a `free` cada quadro de dados que é destas
    /// tabelas e os delas mesmas. Só vale para espaços de processo, que não usam páginas de 2 MiB.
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
                if e & (SHARED | FOREIGN) == 0 {
                    free(e & ADDR);
                }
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
    fn lazy_pages() {
        let mut m = mapper(10);
        m.map_lazy(0x5000, USER | WRITE).unwrap();
        assert_eq!(m.map(0x5000, 0x1000, PAGE, USER, false), Err(MapError::AlreadyMapped));
        assert_eq!(m.map_lazy(0x5000, USER), Err(MapError::AlreadyMapped));
        assert_eq!((m.lookup(0x5000), m.next_mapped(0, PAGE_2M)), (None, Some(0x5000)));
        assert!(m.protect(0x5000, USER | NO_EXEC));
        assert_eq!((m.lazy(0x5000), m.lazy(0x6000)), (Some(USER | NO_EXEC), None));
        // Criada sem acesso e liberada depois: todos os níveis precisam permitir.
        m.map_lazy(0x4000_0000, NO_EXEC).unwrap();
        assert!(m.protect(0x4000_0000, USER));
        let mut table = m.root;
        for level in (1..4).rev() {
            let e = *m.entry(table, index(0x4000_0000, level));
            assert!(e & USER != 0);
            table = e & ADDR;
        }
        m.unmap(0x4000_0000);
        m.fill(0x5000, 0x9000, 0);
        assert_eq!(m.lookup(0x5001), Some((0x9001, USER | NO_EXEC | PRESENT)));
        assert_eq!((m.lazy(0x5000), m.unmap(0x5000)), (None, Some(0x9000)));
        m.map_lazy(0x7000, USER).unwrap();
        assert_eq!((m.unmap(0x7000), m.next_mapped(0, PAGE_2M)), (None, None));
        m.map_lazy(0x7000, USER).unwrap();
        let mut freed = 0;
        m.clear_low_half(&mut |_| freed += 1);
        assert_eq!(freed, 5); // só as tabelas
    }

    #[test]
    fn foreign_pages_are_never_freed() {
        let mut m = mapper(10);
        for v in [0x1000, 0x2000] {
            m.map(v, 0x9000_0000 + v, PAGE, USER | WRITE | NO_EXEC | FOREIGN, false).unwrap();
        }
        assert!(m.protect(0x1000, USER | NO_EXEC));
        assert_eq!(m.lookup(0x1000), Some((0x9000_1000, USER | NO_EXEC | PRESENT | FOREIGN)));
        let gone = Cleared { frame: 0x9000_1000, shared: true, dirty: false };
        assert_eq!((m.clear(0x1000, false), m.lookup(0x1000)), (Some(gone), None));
        let mut freed = 0;
        m.clear_low_half(&mut |_| freed += 1);
        assert_eq!(freed, 3); // só as tabelas
    }

    #[test]
    fn shared_pages_are_not_owned() {
        let mut m = mapper(10);
        for v in [0x1000, 0x2000, 0x3000] {
            m.map_lazy(v, USER | WRITE | NO_EXEC).unwrap();
            m.fill(v, v + 0x9000, SHARED);
        }
        assert!(!m.take_dirty(0x1000));
        m.touch(0x1000);
        assert!(m.protect(0x1000, USER | NO_EXEC));
        assert_eq!(m.lookup(0x1000), Some((0xa000, USER | NO_EXEC | PRESENT | SHARED | DIRTY)));
        assert!(m.take_dirty(0x1000) && !m.take_dirty(0x1000));
        m.touch(0x2000);
        let gone = Cleared { frame: 0xb000, shared: true, dirty: true };
        assert_eq!(m.clear(0x2000, true), Some(gone));
        assert_eq!((m.lazy(0x2000), m.clear(0x2000, true)), (Some(USER | WRITE | NO_EXEC), None));
        assert!(m.lazy(0x2000).is_some() && m.clear(0x2000, false).is_none() && m.lazy(0x2000).is_none());
        let mut freed = 0;
        m.clear_low_half(&mut |_| freed += 1);
        assert_eq!(freed, 3); // só as tabelas
    }

    #[test]
    fn out_of_memory() {
        assert_eq!(mapper(2).map(0, 0, PAGE, 0, false), Err(MapError::OutOfMemory));
    }
}
