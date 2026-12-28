//! O registro do Windows: uma árvore de chaves com valores, guardada em um arquivo.
//!
//! O arquivo é um diário: cada mudança acrescenta um registro ao fim, com conferência, e a
//! árvore é refeita aplicando-os em ordem sobre as chaves que já vêm com o sistema
//! ([`base`]). Um programa vê as mudanças de outro lendo só o que foi acrescentado, e uma
//! gravação interrompida perde apenas a última mudança. Quem usa isto lê e grava o arquivo.
#![no_std]

extern crate alloc;

mod base;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;
pub use base::base;

pub type Name = Vec<u16>;
/// Nomes das chaves, da raiz até a chave.
pub type Path = Vec<Name>;

pub const SZ: u32 = 1;
pub const EXPAND_SZ: u32 = 2;
pub const BINARY: u32 = 3;
pub const DWORD: u32 = 4;
pub const MULTI_SZ: u32 = 7;
pub const QWORD: u32 = 11;

/// Limites do Windows.
pub const MAX_KEY_NAME: usize = 255;
pub const MAX_VALUE_NAME: usize = 16383;
pub const MAX_DEPTH: usize = 512;
/// Limites nossos, para um programa não encher a memória dos outros.
pub const MAX_DATA: usize = 1 << 20;
pub const MAX_FILE: usize = 64 << 20;

/// Identificador do único usuário, no formato do Windows.
pub const USER: &str = "S-1-5-21-1000-1000-1000-1000";

/// Os nomes não diferenciam maiúsculas de minúsculas.
fn upper(c: u16) -> u16 {
    let Some(c1) = char::from_u32(c.into()) else { return c };
    let mut u = c1.to_uppercase();
    match (u.next(), u.next()) {
        (Some(one), None) => u16::try_from(u32::from(one)).unwrap_or(c),
        _ => c,
    }
}
fn folded(name: &[u16]) -> Name {
    name.iter().map(|&c| upper(c)).collect()
}

pub fn text(s: &str) -> Name {
    s.encode_utf16().collect()
}
/// Texto como o registro o guarda: UTF-16 com terminador.
pub fn text_data(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Separa `a\b\c`; barras a mais não contam.
pub fn split(path: &[u16]) -> Path {
    path.split(|&c| c == u16::from(b'\\')).filter(|p| !p.is_empty()).map(<[u16]>::to_vec).collect()
}

pub struct Value {
    pub name: Name,
    pub kind: u32,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Key {
    pub name: Name,
    folded: Name,
    /// Última mudança, em unidades de 100 ns desde 1601.
    pub time: u64,
    /// Em ordem de criação.
    pub values: Vec<Value>,
    /// Em ordem alfabética.
    keys: Vec<Key>,
}

impl Key {
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }
    fn position(&self, name: &[u16]) -> Result<usize, usize> {
        let name = folded(name);
        self.keys.binary_search_by(|k| k.folded.cmp(&name))
    }
    pub fn find(&self, path: &[Name]) -> Option<&Key> {
        path.iter().try_fold(self, |k, name| k.position(name).ok().map(|i| &k.keys[i]))
    }
    fn find_mut(&mut self, path: &[Name]) -> Option<&mut Key> {
        let mut key = self;
        for name in path {
            let i = key.position(name).ok()?;
            key = &mut key.keys[i];
        }
        Some(key)
    }
    /// A chave, criada com as que faltarem no caminho.
    fn make(&mut self, path: &[Name], time: u64) -> &mut Key {
        let mut key = self;
        for name in path {
            let i = key.position(name).unwrap_or_else(|i| {
                key.time = time;
                key.keys.insert(i, Key { name: name.clone(), folded: folded(name), time, ..Key::default() });
                i
            });
            key = &mut key.keys[i];
        }
        key
    }
    fn value_position(&self, name: &[u16]) -> Option<usize> {
        let same =
            |v: &Value| v.name.len() == name.len() && v.name.iter().zip(name).all(|(&a, &b)| upper(a) == upper(b));
        self.values.iter().position(same)
    }
    /// O nome vazio é o do valor padrão.
    pub fn value(&self, name: &[u16]) -> Option<&Value> {
        self.value_position(name).map(|i| &self.values[i])
    }
}

/// Uma mudança em uma chave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change<'a> {
    Create,
    /// Apaga a chave e tudo o que há nela.
    Delete,
    /// Grava um valor; cria a chave se faltar.
    Set {
        name: &'a [u16],
        kind: u32,
        data: &'a [u8],
    },
    Unset {
        name: &'a [u16],
    },
}

fn apply(root: &mut Key, path: &[Name], time: u64, change: Change) {
    match change {
        Change::Create => _ = root.make(path, time),
        Change::Delete => {
            let Some((name, parent)) = path.split_last() else { return };
            if let Some(parent) = root.find_mut(parent)
                && let Ok(i) = parent.position(name)
            {
                parent.keys.remove(i);
                parent.time = time;
            }
        }
        Change::Set { name, kind, data } => {
            let key = root.make(path, time);
            key.time = time;
            match key.value_position(name) {
                Some(i) => {
                    key.values[i].kind = kind;
                    key.values[i].data = data.to_vec();
                }
                None => key.values.push(Value { name: name.to_vec(), kind, data: data.to_vec() }),
            }
        }
        Change::Unset { name } => {
            if let Some(key) = root.find_mut(path)
                && let Some(i) = key.value_position(name)
            {
                key.values.remove(i);
                key.time = time;
            }
        }
    }
}

// ---- arquivo ----

const MAGIC: &[u8; 8] = b"FUSAOREG";
/// Assinatura, versão, se o diário parte de uma árvore vazia, e o número desta cópia.
pub const HEADER: usize = 24;
const VERSION: u32 = 1;

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}
fn put_name(out: &mut Vec<u8>, name: &[u16]) {
    out.extend((name.len() as u16).to_le_bytes());
    out.extend(name.iter().flat_map(|c| c.to_le_bytes()));
}

fn encode_into(out: &mut Vec<u8>, path: &[Name], time: u64, change: Change) {
    let start = out.len();
    out.extend([0; 8]);
    out.push(match change {
        Change::Create => 1,
        Change::Delete => 2,
        Change::Set { .. } => 3,
        Change::Unset { .. } => 4,
    });
    out.extend(time.to_le_bytes());
    out.extend((path.len() as u16).to_le_bytes());
    path.iter().for_each(|name| put_name(out, name));
    match change {
        Change::Set { name, kind, data } => {
            put_name(out, name);
            out.extend(kind.to_le_bytes());
            out.extend(data);
        }
        Change::Unset { name } => put_name(out, name),
        Change::Create | Change::Delete => {}
    }
    let len = (out.len() - start - 8) as u32;
    let check = sum(&out[start + 8..]);
    out[start..start + 4].copy_from_slice(&len.to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&check.to_le_bytes());
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<u16> {
        self.bytes(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.bytes(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn u64(&mut self) -> Option<u64> {
        self.bytes(8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn name(&mut self) -> Option<Name> {
        let n = self.u16()?;
        Some(self.bytes(usize::from(n) * 2)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect())
    }
}

/// O registro na memória, em dia com os primeiros `len` bytes do arquivo.
pub struct Hive {
    root: Key,
    /// Número da cópia do arquivo; muda quando ele é refeito.
    copy: u64,
    len: usize,
    /// Tamanho em que vale a pena refazer o arquivo.
    limit: usize,
}

const FIRST_LIMIT: usize = 1 << 20;

/// Começo de um arquivo novo.
pub fn header(copy: u64) -> Vec<u8> {
    start(copy, false)
}
fn start(copy: u64, complete: bool) -> Vec<u8> {
    let mut h = MAGIC.to_vec();
    h.extend(VERSION.to_le_bytes());
    h.extend(u32::from(complete).to_le_bytes());
    h.extend(copy.to_le_bytes());
    h
}
fn parse_header(bytes: &[u8]) -> Option<(bool, u64)> {
    let mut r = Reader(bytes);
    if r.bytes(8)? != MAGIC || r.u32()? != VERSION {
        return None;
    }
    Some((r.u32()? != 0, r.u64()?))
}

impl Hive {
    /// Começa a ler um arquivo por seu cabeçalho; `None` se ele não for um registro.
    pub fn open(header: &[u8]) -> Option<Self> {
        let (complete, copy) = parse_header(header)?;
        let root = if complete { Key::default() } else { base() };
        Some(Self { root, copy, len: HEADER, limit: FIRST_LIMIT })
    }
    /// Se o arquivo com este cabeçalho é o mesmo já lido.
    pub fn same(&self, header: &[u8]) -> bool {
        parse_header(header).is_some_and(|(_, copy)| copy == self.copy)
    }
    pub fn root(&self) -> &Key {
        &self.root
    }
    /// Quanto do arquivo já foi aplicado. É onde a próxima mudança deve ser gravada: o que
    /// houver depois é resto de uma gravação interrompida.
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len <= HEADER
    }
    /// Aplica o que foi lido a partir de `len()`, até o fim ou até o primeiro registro
    /// incompleto ou estragado.
    pub fn replay(&mut self, mut bytes: &[u8]) {
        while let Some(used) = self.step(bytes) {
            bytes = &bytes[used..];
            self.len += used;
        }
    }
    fn step(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut r = Reader(bytes);
        let (len, check) = (r.u32()? as usize, r.u32()?);
        let body = r.bytes(len)?;
        if sum(body) != check {
            return None;
        }
        let mut r = Reader(body);
        let kind = r.bytes(1)?[0];
        let time = r.u64()?;
        let depth = usize::from(r.u16()?);
        if depth > MAX_DEPTH {
            return None;
        }
        let path = (0..depth).map(|_| r.name()).collect::<Option<Path>>()?;
        let name;
        let change = match kind {
            1 => Change::Create,
            2 => Change::Delete,
            3 => {
                name = r.name()?;
                Change::Set { name: &name, kind: r.u32()?, data: r.0 }
            }
            4 => {
                name = r.name()?;
                Change::Unset { name: &name }
            }
            _ => return None,
        };
        apply(&mut self.root, &path, time, change);
        Some(8 + len)
    }
    /// O arquivo já guarda muito mais do que a árvore precisa?
    pub fn bloated(&self) -> bool {
        self.len > self.limit
    }
    /// O arquivo refeito só com o que existe agora. Depois de gravá-lo, este registro passa
    /// a valer para ele.
    pub fn rewrite(&mut self, copy: u64) -> Vec<u8> {
        let mut out = start(copy, true);
        let mut path = Path::new();
        dump(&self.root, &mut path, &mut out);
        self.copy = copy;
        self.len = out.len();
        self.limit = (out.len() * 4).max(FIRST_LIMIT);
        out
    }
}

fn dump(key: &Key, path: &mut Path, out: &mut Vec<u8>) {
    for v in &key.values {
        encode_into(out, path, key.time, Change::Set { name: &v.name, kind: v.kind, data: &v.data });
    }
    for k in &key.keys {
        path.push(k.name.clone());
        encode_into(out, path, k.time, Change::Create);
        dump(k, path, out);
        path.pop();
    }
}

/// Uma mudança como vai para o arquivo.
pub fn encode(path: &[Name], time: u64, change: Change) -> Vec<u8> {
    let mut out = Vec::new();
    encode_into(&mut out, path, time, change);
    out
}

// ---- raízes ----

/// Caminho de uma das chaves prontas (`HKEY_LOCAL_MACHINE` e outras), pelo número.
pub fn predefined(key: u32) -> Option<Path> {
    let path = |parts: &[&str]| Some(parts.iter().map(|p| text(p)).collect());
    match key {
        0x8000_0000 => path(&["Machine", "Software", "Classes"]),
        0x8000_0001 => path(&["User", USER]),
        0x8000_0002 => path(&["Machine"]),
        0x8000_0003 => path(&["User"]),
        0x8000_0005 => path(&["Machine", "System", "CurrentControlSet", "Hardware Profiles", "Current"]),
        0x8000_0007 => path(&["User", USER, "Software", "Classes", "Local Settings"]),
        _ => None,
    }
}

impl Hive {
    /// O que um programa vê em `HKEY_CLASSES_ROOT`: as classes do usuário vêm antes das do
    /// computador. As outras chaves não mudam.
    pub fn resolve(&self, path: Path) -> Path {
        let classes = predefined(0x8000_0000).unwrap();
        let inside = path.len() > classes.len() && path.iter().zip(&classes).all(|(a, b)| folded(a) == folded(b));
        if inside {
            let mut own = predefined(0x8000_0001).unwrap();
            own.extend([text("Software"), text("Classes")]);
            own.extend_from_slice(&path[classes.len()..]);
            if self.root.find(&own).is_some() {
                return own;
            }
        }
        path
    }
}
