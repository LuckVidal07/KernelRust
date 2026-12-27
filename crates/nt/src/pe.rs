//! Leitor de executáveis PE32+ (Windows de 64 bits). O arquivo não é confiável:
//! todo deslocamento é conferido antes do uso.

use abi::{LoadError, MemError, Memory, Prot};
use base::layout::{PAGE, USER_TOP, align_up};
use ntabi::mem::GRANULARITY;

use LoadError::Malformed;

pub struct Image<'a> {
    bytes: &'a [u8],
    preferred_base: u64,
    pub size: u64,
    headers: u64,
    entry: u32,
    pub graphical: bool,
    pub stack_reserve: u64,
    relocs: (u32, u32),
    movable: bool,
    sections: usize,
    section_count: u16,
}

fn get<const N: usize>(b: &[u8], off: usize) -> Result<[u8; N], LoadError> {
    b.get(off..).and_then(|s| s.first_chunk::<N>()).copied().ok_or(Malformed)
}
fn u16_at(b: &[u8], o: usize) -> Result<u16, LoadError> {
    get(b, o).map(u16::from_le_bytes)
}
fn u32_at(b: &[u8], o: usize) -> Result<u32, LoadError> {
    get(b, o).map(u32::from_le_bytes)
}
fn u64_at(b: &[u8], o: usize) -> Result<u64, LoadError> {
    get(b, o).map(u64::from_le_bytes)
}

struct Section<'a> {
    rva: u64,
    size: u64,
    data: &'a [u8],
    prot: Prot,
}

impl<'a> Image<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, LoadError> {
        if !bytes.starts_with(b"MZ") {
            return Err(Malformed);
        }
        let pe = u32_at(bytes, 0x3c)? as usize;
        if get::<4>(bytes, pe)? != *b"PE\0\0" {
            return Err(Malformed);
        }
        if u16_at(bytes, pe + 4)? != 0x8664 {
            return Err(LoadError::Unsupported);
        }
        let opt = pe + 24;
        let opt_size = usize::from(u16_at(bytes, pe + 20)?);
        // 0x20b: PE32+. A parte fixa tem 112 bytes.
        if opt_size < 112 || u16_at(bytes, opt)? != 0x20b || u32_at(bytes, opt + 32)? < PAGE as u32 {
            return Err(Malformed);
        }
        let dirs = (u32_at(bytes, opt + 108)? as usize).min((opt_size - 112) / 8);
        let relocs = if dirs > 5 { (u32_at(bytes, opt + 152)?, u32_at(bytes, opt + 156)?) } else { (0, 0) };
        let relocs_stripped = u16_at(bytes, pe + 22)? & 1 != 0;
        let image = Self {
            bytes,
            preferred_base: u64_at(bytes, opt + 24)?,
            size: align_up(u32_at(bytes, opt + 56)?.into(), PAGE),
            headers: u32_at(bytes, opt + 60)?.into(),
            entry: u32_at(bytes, opt + 16)?,
            graphical: u16_at(bytes, opt + 68)? == 2,
            stack_reserve: u64_at(bytes, opt + 72)?,
            relocs,
            movable: !relocs_stripped && relocs.1 != 0,
            sections: opt + opt_size,
            section_count: u16_at(bytes, pe + 6)?,
        };
        if image.size == 0 || image.headers > image.size || image.headers > bytes.len() as u64 {
            return Err(Malformed);
        }
        Ok(image)
    }

    fn section(&self, i: u16) -> Result<Section<'a>, LoadError> {
        let b = self.bytes;
        let h = self.sections + usize::from(i) * 40;
        let virt_size = u32_at(b, h + 8)?;
        let rva = u64::from(u32_at(b, h + 12)?);
        let raw_size = u32_at(b, h + 16)?;
        let raw = u32_at(b, h + 20)? as usize;
        let flags = u32_at(b, h + 36)?;
        // Tamanho virtual zero significa "igual ao do arquivo".
        let size = if virt_size == 0 { raw_size } else { virt_size };
        let len = raw_size.min(size) as usize;
        let data = if len == 0 { &[][..] } else { b.get(raw..).and_then(|s| s.get(..len)).ok_or(Malformed)? };
        let size = align_up(size.into(), PAGE);
        if !rva.is_multiple_of(PAGE) || rva + size > self.size {
            return Err(Malformed);
        }
        let prot = Prot { read: true, write: flags & 0x8000_0000 != 0, exec: flags & 0x2000_0000 != 0 };
        Ok(Section { rva, size, data, prot })
    }

    /// Copia a imagem para `mem`, ajusta endereços e aplica as permissões. Devolve
    /// a base. As importações ficam para a `ntdll`, já dentro do processo.
    pub fn map(&self, mem: &mut dyn Memory) -> Result<u64, LoadError> {
        let base = if self.movable {
            align_up(mem.reserve(self.size + GRANULARITY)?, GRANULARITY)
        } else {
            self.preferred_base
        };
        if !base.is_multiple_of(GRANULARITY) || base.checked_add(self.size).is_none_or(|e| e > USER_TOP) {
            return Err(Malformed);
        }
        let result = self.map_at(base, mem);
        if result.is_err() {
            // Uma DLL pode falhar num processo que continua: não deixa sobras. Sem
            // base própria, porém, a faixa pode conter memória que já existia.
            if self.movable {
                mem.unmap(base, self.size)?;
            }
        }
        result.map(|()| base)
    }

    fn map_at(&self, base: u64, mem: &mut dyn Memory) -> Result<(), LoadError> {
        mem.map(base, align_up(self.headers, PAGE), Prot::RW)?;
        mem.write(base, &self.bytes[..self.headers as usize])?;
        for i in 0..self.section_count {
            let s = self.section(i)?;
            if s.size > 0 {
                mem.map(base + s.rva, s.size, Prot::RW)?;
                mem.write(base + s.rva, s.data)?;
            }
        }
        if base != self.preferred_base {
            self.relocate(base, mem)?;
        }
        mem.protect(base, align_up(self.headers, PAGE), Prot { read: true, write: false, exec: false })?;
        for i in 0..self.section_count {
            let s = self.section(i)?;
            if s.size > 0 {
                mem.protect(base + s.rva, s.size, s.prot)?;
            }
        }
        Ok(())
    }

    fn relocate(&self, base: u64, mem: &mut dyn Memory) -> Result<(), LoadError> {
        let delta = base.wrapping_sub(self.preferred_base);
        let inside = |rva: u64, len: u64| if rva + len <= self.size { Ok(base + rva) } else { Err(Malformed) };
        let (mut at, end) = (u64::from(self.relocs.0), u64::from(self.relocs.0) + u64::from(self.relocs.1));
        while at + 8 <= end {
            let mut head = [0; 8];
            mem.read(inside(at, 8)?, &mut head)?;
            let page = u64::from(u32_at(&head, 0)?);
            let len = u64::from(u32_at(&head, 4)?);
            if len < 8 || at + len > end {
                return Err(Malformed);
            }
            for entry in (at + 8..at + len - 1).step_by(2) {
                let mut e = [0; 2];
                mem.read(inside(entry, 2)?, &mut e)?;
                let e = u16::from_le_bytes(e);
                match e >> 12 {
                    0 => {} // preenchimento
                    10 => {
                        let target = inside(page + u64::from(e & 0xfff), 8)?;
                        let mut v = [0; 8];
                        mem.read(target, &mut v)?;
                        mem.write(target, &u64::from_le_bytes(v).wrapping_add(delta).to_le_bytes())?;
                    }
                    _ => return Err(Malformed),
                }
            }
            at += len;
        }
        Ok(())
    }

    /// Endereço de entrada com a imagem em `base`; exige que caia em código.
    pub fn entry(&self, base: u64, mem: &mut dyn Memory) -> Result<u64, LoadError> {
        let at = base + u64::from(self.entry);
        let ok = self.entry != 0 && u64::from(self.entry) < self.size && mem.query(at).is_some_and(|p| p.exec);
        if ok { Ok(at) } else { Err(LoadError::Memory(MemError::BadAddress)) }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use abi::testing::Fake;

    /// Executável mínimo: código em 0x1000, dados em 0x2000 com um ponteiro para
    /// 0x140001000, ajustes em 0x3000.
    pub fn sample() -> Vec<u8> {
        let mut v = vec![0u8; 0x800];
        let mut put = |o: usize, d: &[u8]| v[o..o + d.len()].copy_from_slice(d);
        put(0, b"MZ");
        put(0x3c, &[0x40]);
        put(0x40, b"PE\0\0\x64\x86\x03\0");
        put(0x54, &240u16.to_le_bytes());
        let opt = 0x58;
        put(opt, &0x20bu16.to_le_bytes());
        put(opt + 16, &0x1000u32.to_le_bytes());
        put(opt + 24, &0x1_4000_0000u64.to_le_bytes());
        put(opt + 32, &0x1000u32.to_le_bytes());
        put(opt + 56, &0x4000u32.to_le_bytes());
        put(opt + 60, &0x400u32.to_le_bytes());
        put(opt + 68, &3u16.to_le_bytes());
        put(opt + 72, &0x10_0000u64.to_le_bytes());
        put(opt + 108, &16u32.to_le_bytes());
        put(opt + 152, &0x3000u32.to_le_bytes());
        put(opt + 156, &12u32.to_le_bytes());
        for (i, (rva, raw, flags)) in
            [(0x1000u32, 0x400u32, 0x6000_0020u32), (0x2000, 0x500, 0xc000_0040), (0x3000, 0x600, 0x4200_0040)]
                .into_iter()
                .enumerate()
        {
            let h = opt + 240 + i * 40;
            put(h + 8, &0x100u32.to_le_bytes());
            put(h + 12, &rva.to_le_bytes());
            put(h + 16, &0x100u32.to_le_bytes());
            put(h + 20, &raw.to_le_bytes());
            put(h + 36, &flags.to_le_bytes());
        }
        put(0x400, &[0xc3]);
        put(0x500, &0x1_4000_1000u64.to_le_bytes());
        put(0x600, &0x2000u32.to_le_bytes());
        put(0x604, &12u32.to_le_bytes());
        put(0x608, &0xa000u16.to_le_bytes());
        v
    }

    #[test]
    fn maps_and_relocates() {
        let bytes = sample();
        let img = Image::parse(&bytes).unwrap();
        let mut m = Fake::default();
        let base = img.map(&mut m).unwrap();
        assert_ne!(base, 0x1_4000_0000);
        assert_eq!(base % GRANULARITY, 0);
        let mut p = [0; 8];
        m.read(base + 0x2000, &mut p).unwrap();
        assert_eq!(u64::from_le_bytes(p), base + 0x1000);
        assert_eq!(img.entry(base, &mut m), Ok(base + 0x1000));
        assert!(m.write(base, &[0]).is_err() && m.write(base + 0x1000, &[0]).is_err());
        assert!(m.write(base + 0x2000, &[0]).is_ok());
    }

    #[test]
    fn corrupted_files_never_panic() {
        let good = sample();
        for n in 0..good.len() {
            if let Ok(i) = Image::parse(&good[..n]) {
                assert!(i.map(&mut Fake::default()).is_err() || n >= 0x700);
            }
        }
        // Cada byte dos cabeçalhos e dos ajustes, com valores extremos.
        for at in (0..0x1d0).chain(0x600..0x610) {
            for v in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] = v;
                if let Ok(i) = Image::parse(&bad)
                    && i.size < 1 << 24
                {
                    let mut m = Fake::default();
                    if let Ok(base) = i.map(&mut m) {
                        let _ = i.entry(base, &mut m);
                    }
                }
            }
        }
    }

    #[test]
    fn refuses_writable_code_and_32_bits() {
        let mut v = sample();
        v[0x58 + 240 + 39] = 0xe0;
        let r = Image::parse(&v).unwrap().map(&mut Fake::default());
        assert_eq!(r, Err(LoadError::Memory(MemError::WritableCode)));
        let mut v = sample();
        v[0x44..0x46].copy_from_slice(&[0x4c, 0x01]);
        assert_eq!(Image::parse(&v).err(), Some(LoadError::Unsupported));
    }
}
