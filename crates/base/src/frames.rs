//! Alocador de quadros físicos de 4 KiB por mapa de bits (1 = ocupado).

use crate::layout::PAGE;

pub struct Frames<'a> {
    bits: &'a mut [u64],
    free: usize,
    usable: usize,
    hint: usize,
}

impl<'a> Frames<'a> {
    pub const fn words_for(top: u64) -> usize {
        top.div_ceil(PAGE).div_ceil(64) as usize
    }

    /// Começa com tudo ocupado; use `release` para liberar a RAM disponível.
    pub fn new(bits: &'a mut [u64]) -> Self {
        bits.fill(u64::MAX);
        Self { bits, free: 0, usable: 0, hint: 0 }
    }

    /// Entrega ao alocador os quadros inteiros dentro de `start..end`.
    pub fn release(&mut self, start: u64, end: u64) {
        let limit = self.bits.len() as u64 * 64;
        for f in start.div_ceil(PAGE)..(end / PAGE).min(limit) {
            let (w, m) = (f as usize / 64, 1u64 << (f % 64));
            if self.bits[w] & m != 0 {
                self.bits[w] &= !m;
                self.free += 1;
                self.usable += 1;
            }
        }
    }

    pub fn alloc(&mut self) -> Option<u64> {
        let n = self.bits.len();
        let w = (0..n).map(|i| (self.hint + i) % n).find(|&w| self.bits[w] != u64::MAX)?;
        let bit = self.bits[w].trailing_ones();
        self.bits[w] |= 1 << bit;
        self.hint = w;
        self.free -= 1;
        Some((w as u64 * 64 + u64::from(bit)) * PAGE)
    }

    /// Devolve um quadro. Entra em pânico em liberação dupla ou endereço
    /// inválido: seguir adiante corromperia memória em silêncio.
    pub fn free(&mut self, addr: u64) {
        assert!(addr.is_multiple_of(PAGE), "quadro desalinhado: {addr:#x}");
        let f = (addr / PAGE) as usize;
        let m = 1u64 << (f % 64);
        assert!(self.bits[f / 64] & m != 0, "liberação dupla do quadro {addr:#x}");
        self.bits[f / 64] &= !m;
        self.free += 1;
    }

    pub fn free_count(&self) -> usize {
        self.free
    }
    pub fn usable_count(&self) -> usize {
        self.usable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausts_and_recovers() {
        let mut bits = [0; 4];
        let mut f = Frames::new(&mut bits);
        f.release(0x1001, 0x82fff); // só os quadros inteiros: 0x2000..0x82000
        assert_eq!(f.free_count(), 0x80);
        let mut got: Vec<u64> = std::iter::from_fn(|| f.alloc()).collect();
        got.sort();
        assert_eq!(got, (2..0x82).map(|n| n * PAGE).collect::<Vec<_>>());
        assert_eq!(f.free_count(), 0);
        f.free(0x5000);
        assert_eq!(f.alloc(), Some(0x5000));
    }

    #[test]
    fn overlapping_release_counts_once() {
        let mut bits = [0; 1];
        let mut f = Frames::new(&mut bits);
        f.release(0, 0x4000);
        f.release(0x2000, 0x6000);
        assert_eq!(f.free_count(), 6);
        f.release(0, u64::MAX);
        assert_eq!(f.usable_count(), 64);
    }

    #[test]
    #[should_panic(expected = "liberação dupla")]
    fn double_free() {
        let mut bits = [0; 1];
        let mut f = Frames::new(&mut bits);
        f.release(0, 0x4000);
        let a = f.alloc().unwrap();
        f.free(a);
        f.free(a);
    }
}
