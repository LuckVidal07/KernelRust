//! Formato dos dados: tudo em múltiplos de quatro bytes, com o número menor primeiro.

use alloc::vec::Vec;

/// Número que identifica um objeto do Vulkan. Quem escolhe é o cliente; zero é "nenhum".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id(pub u64);

pub const NONE: Id = Id(0);

#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }
    pub fn all(&mut self, values: &[u32]) -> &mut Self {
        for &v in values {
            self.u32(v);
        }
        self
    }
    pub fn id(&mut self, id: Id) -> &mut Self {
        self.u64(id.0)
    }
    /// Ponteiro para algo que vem logo em seguida.
    pub fn some(&mut self) -> &mut Self {
        self.u64(1)
    }
    /// Ponteiro nulo ou lista vazia.
    pub fn none(&mut self) -> &mut Self {
        self.u64(0)
    }
    /// Tamanho de uma lista cujos itens vêm em seguida.
    pub fn list(&mut self, len: usize) -> &mut Self {
        self.u64(len as u64)
    }
    /// Bytes com o tamanho antes e zeros até completar quatro.
    pub fn bytes(&mut self, data: &[u8]) -> &mut Self {
        self.list(data.len());
        self.0.extend(data);
        self.0.resize(self.0.len().next_multiple_of(4), 0);
        self
    }
    /// Texto terminado em zero, como em C.
    pub fn text(&mut self, s: &core::ffi::CStr) -> &mut Self {
        self.bytes(s.to_bytes_with_nul())
    }
    /// Início de uma estrutura sem extensões.
    pub fn header(&mut self, kind: u32) -> &mut Self {
        self.u32(kind).none()
    }
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

/// A resposta acabou antes do esperado ou traz um valor impossível.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Malformed> {
        let (a, b) = self.0.split_at_checked(n).ok_or(Malformed)?;
        self.0 = b;
        Ok(a)
    }
    pub fn u32(&mut self) -> Result<u32, Malformed> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| Malformed)?))
    }
    pub fn u64(&mut self) -> Result<u64, Malformed> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| Malformed)?))
    }
    pub fn skip(&mut self, n: usize) -> Result<(), Malformed> {
        self.take(n).map(drop)
    }
    /// Exige um valor exato.
    pub fn expect(&mut self, wanted: u64) -> Result<(), Malformed> {
        if self.u64()? == wanted { Ok(()) } else { Err(Malformed) }
    }
    /// Tamanho de uma lista, que não pode passar de `max`.
    pub fn list(&mut self, max: usize) -> Result<usize, Malformed> {
        usize::try_from(self.u64()?).ok().filter(|&n| n <= max).ok_or(Malformed)
    }
    pub fn bytes(&mut self, max: usize) -> Result<&'a [u8], Malformed> {
        let n = self.list(max)?;
        self.padded(n)
    }
    /// Bytes seguidos de zeros até completar quatro.
    pub fn padded(&mut self, n: usize) -> Result<&'a [u8], Malformed> {
        let data = self.take(n.checked_next_multiple_of(4).ok_or(Malformed)?)?;
        Ok(&data[..n])
    }
}
