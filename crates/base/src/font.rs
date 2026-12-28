//! Fontes de pontos no formato PSF1, de 8 pontos de largura.
//!
//! A biblioteca `spleen-font` lê as PSF2, mas troca dois campos do cabeçalho das PSF1, que é
//! o formato da fonte de 8x16.

/// Uma fonte com tabela de caracteres.
pub struct Psf1<'a> {
    height: usize,
    glyphs: &'a [u8],
    /// Para cada desenho, os caracteres que ele atende: UCS-2, com 0xFFFF no fim.
    table: &'a [u8],
}

impl<'a> Psf1<'a> {
    pub const fn new(data: &'a [u8]) -> Option<Self> {
        let [0x36, 0x04, mode, height, rest @ ..] = data else { return None };
        let size = *height as usize * if *mode & 1 != 0 { 512 } else { 256 };
        if *mode & 2 == 0 || size == 0 || rest.len() < size {
            return None;
        }
        let (glyphs, table) = rest.split_at(size);
        Some(Self { height: *height as usize, glyphs, table })
    }

    /// Uma linha por byte, com o ponto da esquerda no bit mais alto.
    pub fn glyph(&self, c: char) -> Option<&'a [u8]> {
        let wanted = u16::try_from(u32::from(c)).ok().filter(|&c| c < 0xfffe)?;
        let mut index = 0;
        for unit in self.table.as_chunks::<2>().0.iter().map(|u| u16::from_le_bytes(*u)) {
            if unit == wanted {
                return self.glyphs.chunks_exact(self.height).nth(index);
            }
            index += usize::from(unit == 0xffff);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_glyphs() {
        let mut data = vec![0x36, 4, 2, 2];
        data.extend((0..512u32).map(|i| i as u8));
        for i in 0..256u16 {
            // O desenho 200 atende também o "é".
            let extra = if i == 200 { Some(0xe9) } else { None };
            [Some(i.wrapping_add(0x4000)), extra, Some(0xffff)]
                .iter()
                .flatten()
                .for_each(|u| data.extend(u.to_le_bytes()));
        }
        let f = Psf1::new(&data).unwrap();
        assert_eq!(f.glyph('\u{4001}'), Some(&[2, 3][..]));
        assert_eq!(f.glyph('é'), f.glyph('\u{40c8}'));
        assert_eq!((f.glyph('a'), f.glyph('😀'), f.glyph('\u{ffff}')), (None, None, None));
        assert!(Psf1::new(&data[..300]).is_none());
        assert!(Psf1::new(b"\x72\xb5\x4a\x86").is_none());
    }
}
