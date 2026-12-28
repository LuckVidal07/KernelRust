//! Leitor mínimo de ELF64 x86_64. Trata o arquivo como não confiável: todo
//! deslocamento é conferido antes do uso.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfError {
    Truncated,
    NotElf64X86,
    /// Nem programa fixo nem de posição independente (ex.: arquivo objeto).
    NotExecutable,
    BadSegment,
    /// Segmento gravável e executável ao mesmo tempo.
    WritableCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub vaddr: u64,
    pub mem_size: u64,
    pub offset: u64,
    pub data: &'a [u8],
    pub write: bool,
    pub exec: bool,
}

#[derive(Debug)]
pub struct Elf<'a> {
    bytes: &'a [u8],
    pub entry: u64,
    /// Posição independente (`ET_DYN`): pode ser carregado em qualquer base.
    pub relocatable: bool,
    ph_off: u64,
    pub ph_count: u16,
}

pub const PH_SIZE: u64 = 56;
const PT_LOAD: u32 = 1;
const PT_INTERP: u32 = 3;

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
        let relocatable = match u16_at(bytes, 16)? {
            2 => false,
            3 => true,
            _ => return Err(ElfError::NotExecutable),
        };
        Ok(Self {
            bytes,
            relocatable,
            entry: u64_at(bytes, 24)?,
            ph_off: u64_at(bytes, 32)?,
            ph_count: u16_at(bytes, 56)?,
        })
    }

    /// Segmentos carregáveis e não vazios.
    pub fn segments(&self) -> impl Iterator<Item = Result<Segment<'a>, ElfError>> + '_ {
        (0..u64::from(self.ph_count)).filter_map(|i| self.segment(i).transpose())
    }

    /// Caminho do carregador dinâmico (`ld.so`) que o programa pede, se pedir um.
    pub fn interpreter(&self) -> Result<Option<&'a str>, ElfError> {
        for i in 0..u64::from(self.ph_count) {
            let p = self.header(i)?;
            if u32_at(self.bytes, p)? == PT_INTERP {
                let (off, len) = (u64_at(self.bytes, p + 8)?, u64_at(self.bytes, p + 32)?);
                let end = off.checked_add(len).filter(|&e| e <= self.bytes.len() as u64).ok_or(ElfError::Truncated)?;
                let text = core::ffi::CStr::from_bytes_until_nul(&self.bytes[off as usize..end as usize]);
                let text = text.ok().and_then(|t| t.to_str().ok()).filter(|t| t.starts_with('/'));
                return text.map(Some).ok_or(ElfError::BadSegment);
            }
        }
        Ok(None)
    }

    /// Endereço virtual em que a tabela de segmentos fica depois de carregada.
    pub fn headers_vaddr(&self) -> Option<u64> {
        let end = self.ph_off.checked_add(u64::from(self.ph_count) * PH_SIZE)?;
        self.segments().flatten().find_map(|s| {
            let file_end = s.offset + s.data.len() as u64;
            (s.offset <= self.ph_off && end <= file_end).then(|| s.vaddr + (self.ph_off - s.offset))
        })
    }

    /// Posição de uma entrada da tabela de segmentos, que pode não caber no arquivo.
    fn header(&self, i: u64) -> Result<u64, ElfError> {
        let p = self.ph_off.checked_add(i * PH_SIZE).ok_or(ElfError::Truncated)?;
        p.checked_add(PH_SIZE).ok_or(ElfError::Truncated)?;
        Ok(p)
    }

    fn segment(&self, i: u64) -> Result<Option<Segment<'a>>, ElfError> {
        let b = self.bytes;
        let p = self.header(i)?;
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
        Ok(Some(Segment { vaddr, mem_size, offset: off, data: &b[off as usize..end as usize], write, exec }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(flags: u32, off: u64, file: u64, mem: u64) -> Vec<u8> {
        let mut v = vec![0u8; 64 + 56 + 16];
        v[..6].copy_from_slice(b"\x7fELF\x02\x01");
        v[16] = 2;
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
    fn interpreter() {
        let with = |text: &[u8], len: u64| {
            let mut v = sample(4, 120, len, len);
            v[64] = 3;
            v[120..][..text.len()].copy_from_slice(text);
            v
        };
        let ask = |v: &[u8]| Elf::parse(v).unwrap().interpreter().map(|i| i.map(String::from));
        assert_eq!(ask(&sample(5, 120, 16, 16)), Ok(None));
        assert_eq!(ask(&with(b"/lib/ld.so\0", 11)), Ok(Some("/lib/ld.so".into())));
        assert_eq!(ask(&with(b"/lib/ld.so\0", 10)), Err(ElfError::BadSegment));
        assert_eq!(ask(&with(b"ld.so\0", 6)), Err(ElfError::BadSegment));
        assert_eq!(ask(&with(b"/\xff\0", 3)), Err(ElfError::BadSegment));
        assert_eq!(ask(&with(b"/", 17)), Err(ElfError::Truncated));
        assert_eq!(ask(&with(b"/", u64::MAX)), Err(ElfError::Truncated));
        assert_eq!(ask(&with(b"/", 1)[..100]), Err(ElfError::Truncated));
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
