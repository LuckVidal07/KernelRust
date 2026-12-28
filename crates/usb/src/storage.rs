//! Pendrives: comandos SCSI embrulhados no formato "Bulk-Only".

use alloc::string::String;

/// Tamanho do pedido e da resposta que envolvem cada comando.
pub const REQUEST: usize = 31;
pub const STATUS: usize = 13;

/// Comando SCSI e quantos bytes de dados o acompanham.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    block: [u8; 16],
    len: u8,
    pub data: u32,
    /// Os dados vêm do dispositivo?
    pub input: bool,
}

impl Command {
    fn new(bytes: &[u8], data: u32, input: bool) -> Self {
        let mut block = [0; 16];
        block[..bytes.len()].copy_from_slice(bytes);
        Self { block, len: bytes.len() as u8, data, input }
    }
    pub fn test_ready() -> Self {
        Self::new(&[0; 6], 0, false)
    }
    pub fn request_sense() -> Self {
        Self::new(&[3, 0, 0, 0, 18, 0], 18, true)
    }
    pub fn inquiry() -> Self {
        Self::new(&[0x12, 0, 0, 0, 36, 0], 36, true)
    }
    pub fn capacity() -> Self {
        Self::new(&[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8, true)
    }
    pub fn capacity_long() -> Self {
        Self::new(&[0x9e, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0], 32, true)
    }
    pub fn flush() -> Self {
        Self::new(&[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, false)
    }
    /// Lê ou grava `count` setores de 512 bytes.
    pub fn transfer(sector: u64, count: u16, write: bool) -> Self {
        let data = u32::from(count) * 512;
        let code = if write { 0x2a } else { 0x28 };
        let n = count.to_be_bytes();
        if let Ok(s) = u32::try_from(sector) {
            let s = s.to_be_bytes();
            return Self::new(&[code, 0, s[0], s[1], s[2], s[3], 0, n[0], n[1], 0], data, !write);
        }
        let mut b = [0; 16];
        b[0] = code | 0x80;
        b[2..10].copy_from_slice(&sector.to_be_bytes());
        b[12..14].copy_from_slice(&n);
        Self::new(&b, data, !write)
    }

    /// Pedido completo. `tag` volta na resposta.
    pub fn request(&self, tag: u32, unit: u8) -> [u8; REQUEST] {
        let mut b = [0; REQUEST];
        b[..4].copy_from_slice(b"USBC");
        b[4..8].copy_from_slice(&tag.to_le_bytes());
        b[8..12].copy_from_slice(&self.data.to_le_bytes());
        b[12] = if self.input { 0x80 } else { 0 };
        b[13] = unit;
        b[14] = self.len;
        b[15..].copy_from_slice(&self.block);
        b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// O comando foi recusado; `request_sense` diz por quê.
    Failed,
    /// A conversa perdeu o passo: é preciso reiniciar o dispositivo.
    Broken,
}

/// Lê a resposta. Dados que faltaram em um comando aceito contam como falha.
pub fn reply(b: &[u8], tag: u32) -> Reply {
    if b.len() != STATUS || &b[..4] != b"USBS" || b[4..8] != tag.to_le_bytes() {
        return Reply::Broken;
    }
    match b[12] {
        0 if b[8..12] == [0; 4] => Reply::Done,
        0 | 1 => Reply::Failed,
        _ => Reply::Broken,
    }
}

/// Modelo, se a unidade for um disco (e não um leitor de CD, por exemplo).
pub fn model(inquiry: &[u8]) -> Option<String> {
    if inquiry.len() < 32 || inquiry[0] & 0x1f != 0 {
        return None;
    }
    let text = |r| String::from_utf8_lossy(&inquiry[r]).trim().replace(|c: char| c.is_control() || !c.is_ascii(), "");
    let (vendor, product): (String, String) = (text(8..16), text(16..32));
    Some(String::from(alloc::format!("{vendor} {product}").trim()))
}

/// Número de setores e o tamanho deles. `None` para o primeiro se não couber na resposta
/// curta, e aí é preciso pedir a longa.
pub fn capacity(b: &[u8]) -> Option<(Option<u64>, u32)> {
    let word = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let (last, size) = (word(0)?, word(4)?);
    Some(((last != u32::MAX).then(|| u64::from(last) + 1), size))
}

pub fn capacity_long(b: &[u8]) -> Option<(u64, u32)> {
    let last = u64::from_be_bytes(b.get(..8)?.try_into().ok()?);
    Some((last.checked_add(1)?, u32::from_be_bytes(b.get(8..12)?.try_into().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        let c = Command::transfer(0x0102_0304, 128, false);
        let b = c.request(7, 1);
        assert_eq!(&b[..15], b"USBC\x07\0\0\0\0\0\x01\0\x80\x01\x0a");
        assert_eq!(b[15..25], [0x28, 0, 1, 2, 3, 4, 0, 0, 128, 0]);
        let b = Command::transfer(1 << 32, 1, true).request(8, 0);
        assert_eq!((b[12], b[14]), (0, 16));
        assert_eq!(b[15..], [0xaa, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn replies() {
        let ok = *b"USBS\x07\0\0\0\0\0\0\0\0";
        assert_eq!(reply(&ok, 7), Reply::Done);
        assert_eq!(reply(&ok, 8), Reply::Broken);
        assert_eq!(reply(&ok[..12], 7), Reply::Broken);
        for (at, v, expected) in [(12, 1, Reply::Failed), (12, 2, Reply::Broken), (8, 1, Reply::Failed)] {
            let mut b = ok;
            b[at] = v;
            assert_eq!(reply(&b, 7), expected);
        }
    }

    #[test]
    fn answers() {
        assert_eq!(capacity(&[0, 0, 0, 9, 0, 0, 2, 0]), Some((Some(10), 512)));
        assert_eq!(capacity(&[255, 255, 255, 255, 0, 0, 2, 0]), Some((None, 512)));
        assert_eq!(capacity(&[0; 7]), None);
        assert_eq!(capacity_long(&[0xff; 32]), None);
        let mut b = [b' '; 36];
        b[0] = 0;
        b[8..15].copy_from_slice(b"SanDisk");
        b[16..21].copy_from_slice(b"Ultra");
        assert_eq!(model(&b).unwrap(), "SanDisk Ultra");
        b[0] = 5;
        assert_eq!(model(&b), None);
    }
}
