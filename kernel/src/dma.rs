//! Área de memória por onde passam os dados dos discos. Assim, um disco nunca recebe
//! endereços de memória de programas nem do heap.

use crate::mm;
use alloc::vec::Vec;
use base::layout::PAGE;

/// Quadros da área: 64 KiB por comando.
pub const FRAMES: usize = 16;

pub struct Area(pub [u64; FRAMES]);

impl Area {
    /// `None` sem memória, ou se algum quadro estiver acima do que o controlador alcança.
    pub fn new(wide: bool) -> Option<Self> {
        frames(wide).map(Self)
    }

    /// Trechos da área, na ordem.
    fn pieces(&self, len: usize) -> impl Iterator<Item = (*mut u8, core::ops::Range<usize>)> {
        let page = PAGE as usize;
        assert!(len <= FRAMES * page);
        self.0.into_iter().zip((0..len).step_by(page)).map(move |(f, at)| (mm::phys_to_virt(f), at..len.min(at + page)))
    }

    /// Copia o começo da área. Nenhum comando pode estar em andamento.
    pub fn take(&self, buf: &mut [u8]) {
        for (p, r) in self.pieces(buf.len()) {
            let part = &mut buf[r];
            // SAFETY: quadro exclusivo desta área, com espaço para o trecho.
            unsafe { p.copy_to_nonoverlapping(part.as_mut_ptr(), part.len()) };
        }
    }

    /// Preenche o começo da área, nas mesmas condições.
    pub fn give(&self, data: &[u8]) {
        for (p, r) in self.pieces(data.len()) {
            let part = &data[r];
            // SAFETY: idem.
            unsafe { p.copy_from_nonoverlapping(part.as_ptr(), part.len()) };
        }
    }

    /// Devolve a memória. O dispositivo não pode mais usá-la.
    pub fn free(self) {
        self.0.into_iter().for_each(mm::free_frame);
    }
}

/// Quadros zerados, abaixo de 4 GiB se o dispositivo não alcançar mais que isso.
pub fn frames<const N: usize>(wide: bool) -> Option<[u64; N]> {
    let got: Vec<u64> = (0..N).map_while(|_| mm::alloc_frame()).collect();
    if got.len() < N || got.iter().any(|&f| !wide && f >= 1 << 32) {
        got.into_iter().for_each(mm::free_frame);
        return None;
    }
    got.try_into().ok()
}
