//! Leitor mínimo de ELF64 x86_64. Trata o arquivo como não confiável: todo
//! deslocamento é conferido antes do uso.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfError {
    Truncated,
    NotElf64X86,
    BadSegment,
    /// Segmento gravável e executável ao mesmo tempo.
    WritableCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub vaddr: u64,
    pub mem_size: u64,
    pub data: &'a [u8],
    pub write: bool,
    pub exec: bool,
}

#[derive(Debug)]
pub struct Elf<'a> {
    bytes: &'a [u8],
    pub entry: u64,
    ph_off: u64,
    ph_count: u16,
}

const PH_SIZE: u64 = 56;
const PT_LOAD: u32 = 1;

fn get<const N: usize>(b: &[u8], off: u64) -> Result<[u8; N], ElfError> {
    let off = usize::try_from(off).map_err(|_| ElfError::Truncated)?;
    b.get(off..).and_then(|s| s.first_chunk::<N>()).copied().ok_or(ElfError::Truncated)
}
fn u16_at(b: &[u8], o: u64) -> Result<u16, ElfError> {
    get(b, o).map(u16::from_le_bytes)
}
fn u32_at(b: &[u8], o: u64) -> Result<u32, ElfError> {
    get(b, o).map(u32::from_le_bytes)
}
fn u64_at(b: &[u8], o: u64) -> Result<u64, ElfError> {
    get(b, o).map(u64::from_le_bytes)
}

impl<'a> Elf<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ElfError> {
        let ident: [u8; 6] = get(bytes, 0)?;
        // 64 bits, little-endian, EM_X86_64.
        if ident != *b"\x7fELF\x02\x01" || u16_at(bytes, 18)? != 62 {
            return Err(ElfError::NotElf64X86);
        }
        if u64::from(u16_at(bytes, 54)?) != PH_SIZE {
            return Err(ElfError::BadSegment);
        }
        Ok(Self { bytes, entry: u64_at(bytes, 24)?, ph_off: u64_at(bytes, 32)?, ph_count: u16_at(bytes, 56)? })
    }

    /// Segmentos carregáveis e não vazios.
    pub fn segments(&self) -> impl Iterator<Item = Result<Segment<'a>, ElfError>> + '_ {
        (0..u64::from(self.ph_count)).filter_map(|i| self.segment(i).transpose())
    }

    fn segment(&self, i: u64) -> Result<Option<Segment<'a>>, ElfError> {
        let b = self.bytes;
        let p = self.ph_off.checked_add(i * PH_SIZE).ok_or(ElfError::Truncated)?;
        p.checked_add(PH_SIZE).ok_or(ElfError::Truncated)?;
        let mem_size = u64_at(b, p + 40)?;
        if u32_at(b, p)? != PT_LOAD || mem_size == 0 {
            return Ok(None);
        }
        let flags = u32_at(b, p + 4)?;
        let off = u64_at(b, p + 8)?;
        let vaddr = u64_at(b, p + 16)?;
        let file_size = u64_at(b, p + 32)?;
        let end = off.checked_add(file_size).ok_or(ElfError::Truncated)?;
        if end > b.len() as u64 {
            return Err(ElfError::Truncated);
        }
        if file_size > mem_size || vaddr.checked_add(mem_size).is_none() {
            return Err(ElfError::BadSegment);
        }
        let (exec, write) = (flags & 1 != 0, flags & 2 != 0);
        if exec && write {
            return Err(ElfError::WritableCode);
        }
        Ok(Some(Segment { vaddr, mem_size, data: &b[off as usize..end as usize], write, exec }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(flags: u32, off: u64, file: u64, mem: u64) -> Vec<u8> {
        let mut v = vec![0u8; 64 + 56 + 16];
        v[..6].copy_from_slice(b"\x7fELF\x02\x01");
        v[18] = 62;
        v[24..32].copy_from_slice(&0x1234u64.to_le_bytes());
        v[32..40].copy_from_slice(&64u64.to_le_bytes());
        v[54] = 56;
        v[56] = 1;
        v[64] = 1;
        v[68..72].copy_from_slice(&flags.to_le_bytes());
        v[72..80].copy_from_slice(&off.to_le_bytes());
        v[80..88].copy_from_slice(&0x1000u64.to_le_bytes());
        v[96..104].copy_from_slice(&file.to_le_bytes());
        v[104..112].copy_from_slice(&mem.to_le_bytes());
        v
    }
    fn first(v: &[u8]) -> Result<Segment<'_>, ElfError> {
        Elf::parse(v)?.segment(0).map(Option::unwrap)
    }

    #[test]
    fn valid() {
        let v = sample(5, 120, 16, 32);
        assert_eq!(Elf::parse(&v).unwrap().entry, 0x1234);
        let s = first(&v).unwrap();
        assert_eq!((s.vaddr, s.mem_size, s.data.len(), s.write, s.exec), (0x1000, 32, 16, false, true));
    }

    #[test]
    fn hostile() {
        assert_eq!(first(&sample(7, 120, 16, 32)), Err(ElfError::WritableCode));
        assert_eq!(first(&sample(5, 121, 16, 32)), Err(ElfError::Truncated));
        assert_eq!(first(&sample(5, u64::MAX, 16, 32)), Err(ElfError::Truncated));
        assert_eq!(first(&sample(5, 120, 16, 8)), Err(ElfError::BadSegment));
        assert_eq!(first(&sample(5, 120, 16, u64::MAX)), Err(ElfError::BadSegment));
        let v = sample(5, 120, 16, 32);
        for n in 0..v.len() {
            assert!(first(&v[..n]).is_err(), "prefixo de {n} bytes foi aceito");
        }
        let mut far = v.clone();
        far[32..40].copy_from_slice(&(u64::MAX - 8).to_le_bytes());
        assert_eq!(first(&far), Err(ElfError::Truncated));
    }
}
