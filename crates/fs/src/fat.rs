//! FAT32 com nomes longos, conforme a especificação publicada pela Microsoft.
//!
//! As operações gravam nesta ordem: dados, depois a corrente de blocos, depois a pasta.
//! Se a máquina desligar no meio, o pior resultado é espaço ocupado sem dono.

use crate::cache::Cache;
use crate::format::MIN_CLUSTERS;
use crate::{Device, DirEntry, FileId, Files, FsError, Info, OpenOptions, SECTOR, path};
use alloc::string::String;
use alloc::vec::Vec;

type Res<T> = Result<T, FsError>;

const END: u32 = 0x0fff_ffff;
const SLOT: u64 = 32;
const DELETED: u8 = 0xe5;
const DIRECTORY: u8 = 0x10;
const VOLUME: u8 = 0x08;
const ARCHIVE: u8 = 0x20;
const LONG: u8 = 0x0f;
/// Limite da especificação para o número de itens de uma pasta.
const MAX_SLOTS: u32 = 65536;
/// Caracteres UTF-16 por item de nome longo, e onde ficam.
const LONG_CHARS: usize = 13;
const LONG_AT: [usize; LONG_CHARS] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// Item de pasta como está no disco.
#[derive(Clone)]
struct Entry {
    name: String,
    short: [u8; 11],
    raw: [u8; 32],
    /// Pasta que o contém e posição do primeiro item do nome.
    dir: u32,
    slot: u32,
    slots: u32,
    /// Posição, no volume, do item principal: identifica o arquivo.
    at: u64,
}

impl Entry {
    fn first(&self) -> u32 {
        u32::from(u16_at(&self.raw, 20)) << 16 | u32::from(u16_at(&self.raw, 26))
    }
    fn size(&self) -> u32 {
        u32_at(&self.raw, 28)
    }
    fn is_dir(&self) -> bool {
        self.raw[11] & DIRECTORY != 0
    }
    fn info(&self) -> Info {
        let modified = unix_from_dos(u16_at(&self.raw, 24), u16_at(&self.raw, 22));
        Info { size: self.size().into(), directory: self.is_dir(), modified, id: self.at }
    }
    fn matches(&self, name: &str) -> bool {
        same_name(&self.name, name) || same_name(&short_text(&self.short), name)
    }
}

/// Arquivo ou pasta em uso. Todas as aberturas do mesmo arquivo compartilham um nó.
struct Node {
    /// Posição do item na pasta; `None` depois de apagado. A raiz usa zero.
    at: Option<u64>,
    first: u32,
    size: u32,
    directory: bool,
    refs: u32,
    /// Última posição percorrida da corrente: (índice, bloco).
    cursor: (u32, u32),
}

pub struct Volume<D> {
    disk: Cache<D>,
    cluster_size: u32,
    fat_at: u64,
    fat_size: u64,
    fats: u32,
    data_at: u64,
    /// Primeiro número de bloco inválido.
    limit: u32,
    root: u32,
    info_at: u64,
    free: u32,
    hint: u32,
    now: u64,
    nodes: Vec<Option<Node>>,
    pub label: [u8; 11],
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Os nomes não diferenciam maiúsculas de minúsculas.
pub fn same_name(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

fn short_text(s: &[u8; 11]) -> String {
    let part = |b: &[u8]| -> String {
        let end = b.iter().rposition(|&c| c != b' ').map_or(0, |i| i + 1);
        b[..end].iter().map(|&c| if c.is_ascii() { char::from(c) } else { '_' }).collect()
    };
    let mut out = part(&s[..8]);
    let ext = part(&s[8..]);
    if !ext.is_empty() {
        out.push('.');
        out.push_str(&ext);
    }
    out
}

fn checksum(short: &[u8; 11]) -> u8 {
    short.iter().fold(0u8, |s, &b| s.rotate_right(1).wrapping_add(b))
}

/// (data, hora) no formato DOS. Antes de 1980 vira 1980.
fn dos_time(unix: u64) -> (u16, u16) {
    let (days, secs) = (unix / 86400, unix % 86400);
    // Calendário civil a partir de 1/3/0000, em eras de 400 anos.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + u64::from(month <= 2);
    if year < 1980 {
        return (0x21, 0);
    }
    let date = (year - 1980).min(127) << 9 | month << 5 | day;
    (date as u16, ((secs / 3600) << 11 | (secs / 60 % 60) << 5 | (secs % 60 / 2)) as u16)
}

fn unix_from_dos(date: u16, time: u16) -> u64 {
    let (y, m, d) = (1980 + (date >> 9), (date >> 5 & 15) as u8, (date & 31) as u8);
    let (h, min, s) = ((time >> 11) as u8, (time >> 5 & 63) as u8, (time & 31) as u8 * 2);
    base::bootinfo::unix_time(y, m, d, h, min, s).unwrap_or(0)
}

fn valid_name(name: &str) -> bool {
    let bad = |c: char| c < ' ' || c == '\u{7f}' || "\"*/:<>?\\|".contains(c);
    !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(bad) && name.encode_utf16().count() <= 255
}

/// Nome curto exato, se `name` já for um: maiúsculas, até 8 letras, ponto e até 3.
fn exact_short(name: &str) -> Option<[u8; 11]> {
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let ok =
        |s: &str| s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"!#$%&'()-@^_`{}~".contains(&b));
    if stem.is_empty() || stem.len() > 8 || ext.len() > 3 || !ok(stem) || !ok(ext) || name.ends_with('.') {
        return None;
    }
    let mut out = [b' '; 11];
    out[..stem.len()].copy_from_slice(stem.as_bytes());
    out[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
    Some(out)
}

/// Apelido curto que ainda não existe na pasta, como `RELATO~1.TXT`.
fn alias(name: &str, taken: &[[u8; 11]]) -> Res<[u8; 11]> {
    let clean = |s: &str, n: usize| -> Vec<u8> {
        let ascii = s.bytes().filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-');
        ascii.map(|b| b.to_ascii_uppercase()).take(n).collect()
    };
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let (stem, ext) = (clean(stem, 6), clean(ext, 3));
    for n in 1..1_000_000u32 {
        let tail = alloc::format!("~{n}");
        let keep = stem.len().min(8 - tail.len());
        let mut out = [b' '; 11];
        out[..keep].copy_from_slice(&stem[..keep]);
        out[keep..keep + tail.len()].copy_from_slice(tail.as_bytes());
        out[8..8 + ext.len()].copy_from_slice(&ext);
        if !taken.contains(&out) {
            return Ok(out);
        }
    }
    Err(FsError::NoSpace)
}

impl<D: Device> Volume<D> {
    pub fn mount(device: D) -> Res<Self> {
        let sectors = device.sectors();
        let mut disk = Cache::new(device);
        let mut b = [0u8; SECTOR];
        disk.read(0, &mut b)?;
        let per_cluster = u32::from(b[13]);
        let (reserved, fats) = (u64::from(u16_at(&b, 14)), u32::from(b[16]));
        let (total, fat_size) = (u64::from(u32_at(&b, 32)), u64::from(u32_at(&b, 36)));
        let valid = b[510..] == [0x55, 0xaa]
            && usize::from(u16_at(&b, 11)) == SECTOR
            && per_cluster.is_power_of_two()
            && per_cluster <= 64
            && (1..=2).contains(&fats)
            && u16_at(&b, 17) == 0 // só FAT32 tem a raiz como corrente
            && u16_at(&b, 22) == 0
            && reserved >= 2
            && total <= sectors;
        let data = reserved + u64::from(fats) * fat_size;
        if !valid || data >= total {
            return Err(FsError::Corrupt);
        }
        let clusters = ((total - data) / u64::from(per_cluster)).min(u64::from(END) - 16) as u32;
        let limit = clusters + 2;
        let root = u32_at(&b, 44);
        if clusters < MIN_CLUSTERS || fat_size * 128 < u64::from(limit) || !(2..limit).contains(&root) {
            return Err(FsError::Corrupt);
        }
        let mut v = Self {
            disk,
            cluster_size: per_cluster * SECTOR as u32,
            fat_at: reserved * SECTOR as u64,
            fat_size: fat_size * SECTOR as u64,
            fats,
            data_at: data * SECTOR as u64,
            limit,
            root,
            info_at: u64::from(u16_at(&b, 48)) * SECTOR as u64,
            free: 0,
            hint: 2,
            now: 0,
            nodes: Vec::new(),
            label: *b[71..].first_chunk().unwrap(),
        };
        v.count_free()?;
        Ok(v)
    }

    /// Hora usada nas próximas alterações, em segundos desde 1970.
    pub fn set_time(&mut self, unix: u64) {
        self.now = unix;
    }

    #[cfg(test)]
    pub fn into_device(self) -> D {
        self.disk.device
    }

    fn count_free(&mut self) -> Res<()> {
        let mut buf = alloc::vec![0u8; 32 * 1024];
        let (mut c, mut free) = (0u32, 0);
        while c < self.limit {
            let n = ((self.limit - c) as usize).min(buf.len() / 4);
            self.disk.read(self.fat_at + u64::from(c) * 4, &mut buf[..n * 4])?;
            for (i, e) in buf[..n * 4].as_chunks::<4>().0.iter().enumerate() {
                free += u32::from(c + i as u32 >= 2 && u32::from_le_bytes(*e) & END == 0);
            }
            c += n as u32;
        }
        self.free = free;
        Ok(())
    }

    // ---- corrente de blocos ----

    fn cluster_at(&self, c: u32) -> Res<u64> {
        if !(2..self.limit).contains(&c) {
            return Err(FsError::Corrupt);
        }
        Ok(self.data_at + u64::from(c - 2) * u64::from(self.cluster_size))
    }

    fn fat_get(&mut self, c: u32) -> Res<u32> {
        self.cluster_at(c)?;
        let mut b = [0; 4];
        self.disk.read(self.fat_at + u64::from(c) * 4, &mut b)?;
        Ok(u32::from_le_bytes(b) & END)
    }

    fn fat_set(&mut self, c: u32, v: u32) -> Res<()> {
        self.cluster_at(c)?;
        let at = self.fat_at + u64::from(c) * 4;
        let mut b = [0; 4];
        self.disk.read(at, &mut b)?;
        // Os quatro bits altos são reservados e devem ser mantidos.
        let v = (u32::from_le_bytes(b) & !END | v & END).to_le_bytes();
        self.disk.write_table(at, v, self.fats, self.fat_size)
    }

    fn next(&mut self, c: u32) -> Res<Option<u32>> {
        match self.fat_get(c)? {
            0x0fff_fff8.. => Ok(None),
            n if (2..self.limit).contains(&n) => Ok(Some(n)),
            _ => Err(FsError::Corrupt),
        }
    }

    /// Reserva um bloco, ligado ao fim de `prev` se houver.
    fn allocate(&mut self, prev: Option<u32>, zero: bool) -> Res<u32> {
        if self.free == 0 {
            return Err(FsError::NoSpace);
        }
        let count = self.limit - 2;
        for i in 0..count {
            let c = 2 + (self.hint - 2 + i) % count;
            if self.fat_get(c)? != 0 {
                continue;
            }
            if zero {
                let zeros = [0u8; SECTOR];
                let at = self.cluster_at(c)?;
                for s in (0..u64::from(self.cluster_size)).step_by(SECTOR) {
                    self.disk.write(at + s, &zeros)?;
                }
            }
            self.fat_set(c, END)?;
            self.free -= 1;
            self.hint = c;
            if let Some(p) = prev {
                self.fat_set(p, c)?;
            }
            return Ok(c);
        }
        Err(FsError::NoSpace)
    }

    fn release(&mut self, first: u32) -> Res<()> {
        let mut c = first;
        // Cada bloco é zerado ao passar, então uma corrente em círculo termina.
        while c != 0 {
            let next = self.next(c)?;
            self.fat_set(c, 0)?;
            self.free += 1;
            self.hint = self.hint.min(c);
            c = next.unwrap_or(0);
        }
        self.disk.settle()
    }

    // ---- pastas ----

    /// Posição de um item, a partir de um bloco já percorrido.
    fn slot_at(&mut self, cursor: &mut (u32, u32), slot: u32) -> Res<Option<u64>> {
        let per = self.cluster_size / SLOT as u32;
        while cursor.0 < slot / per {
            match self.next(cursor.1)? {
                Some(c) => *cursor = (cursor.0 + 1, c),
                None => return Ok(None),
            }
        }
        Ok(Some(self.cluster_at(cursor.1)? + u64::from(slot % per) * SLOT))
    }

    /// Lê o próximo item válido a partir de `slot`, juntando o nome longo.
    fn read_entry(&mut self, dir: u32, cursor: &mut (u32, u32), slot: &mut u32) -> Res<Option<Entry>> {
        let mut long: Vec<u16> = Vec::new();
        let (mut expected, mut sum, mut start) = (0u8, 0u8, *slot);
        while *slot < MAX_SLOTS {
            let Some(at) = self.slot_at(cursor, *slot)? else { return Ok(None) };
            let mut raw = [0; 32];
            self.disk.read(at, &mut raw)?;
            let here = *slot;
            if raw[0] == 0 {
                return Ok(None);
            }
            *slot += 1;
            if raw[0] == DELETED {
                expected = 0;
                continue;
            }
            if raw[11] & 0x3f == LONG {
                let n = raw[0] & 0x1f;
                if raw[0] & 0x40 != 0 && (1..=20).contains(&n) {
                    (expected, sum, start) = (n, raw[13], here);
                    long = alloc::vec![0; usize::from(n) * LONG_CHARS];
                }
                if expected == 0 || n != expected || raw[13] != sum {
                    expected = 0;
                    long.clear();
                    continue;
                }
                for (i, o) in LONG_AT.into_iter().enumerate() {
                    long[usize::from(n - 1) * LONG_CHARS + i] = u16_at(&raw, o);
                }
                // Zero aqui significa "nome completo": falta só o item principal.
                expected -= 1;
                continue;
            }
            if raw[11] & VOLUME != 0 {
                (expected, long) = (0, Vec::new());
                continue;
            }
            let mut short: [u8; 11] = *raw.first_chunk().unwrap();
            let complete = !long.is_empty() && expected == 0 && checksum(&short) == sum;
            if short[0] == 5 {
                short[0] = DELETED; // disfarce previsto na especificação
            }
            let end = long.iter().position(|&c| c == 0).unwrap_or(long.len());
            let name = if complete {
                char::decode_utf16(long[..end].iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).collect()
            } else {
                start = here;
                // Windows e outros marcam aqui, em vez de criar um nome longo, que a
                // base (8) ou a extensão (16) é toda minúscula.
                let mut shown = short;
                if raw[12] & 8 != 0 {
                    shown[..8].make_ascii_lowercase();
                }
                if raw[12] & 16 != 0 {
                    shown[8..].make_ascii_lowercase();
                }
                short_text(&shown)
            };
            return Ok(Some(Entry { name, short, raw, dir, slot: start, slots: here - start + 1, at }));
        }
        Ok(None)
    }

    fn each(&mut self, dir: u32, mut f: impl FnMut(&Entry) -> bool) -> Res<Option<Entry>> {
        let (mut cursor, mut slot) = ((0, dir), 0);
        while let Some(e) = self.read_entry(dir, &mut cursor, &mut slot)? {
            if f(&e) {
                return Ok(Some(e));
            }
        }
        Ok(None)
    }

    fn find(&mut self, dir: u32, name: &str) -> Res<Option<Entry>> {
        self.each(dir, |e| e.matches(name))
    }

    /// Bloco inicial de uma pasta dada pelo caminho.
    fn walk(&mut self, dir: &str) -> Res<u32> {
        let mut at = self.root;
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            let e = self.find(at, part)?.ok_or(FsError::NotFound)?;
            if !e.is_dir() {
                return Err(FsError::NotDirectory);
            }
            at = e.first();
        }
        Ok(at)
    }

    /// Item de um caminho; `None` para a raiz.
    fn lookup(&mut self, p: &str) -> Res<Option<Entry>> {
        let Some((dir, name)) = path::split(p) else { return Ok(None) };
        let dir = self.walk(dir)?;
        self.find(dir, name)?.ok_or(FsError::NotFound).map(Some)
    }

    /// Cria um item na pasta e devolve sua posição.
    fn insert(&mut self, dir: u32, name: &str, mut raw: [u8; 32]) -> Res<u64> {
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        let mut taken = Vec::new();
        self.each(dir, |e| {
            taken.push(e.short);
            false
        })?;
        let exact = exact_short(name).filter(|s| !taken.contains(s));
        let short = match exact {
            Some(s) => s,
            None => alias(name, &taken)?,
        };
        raw[..11].copy_from_slice(&short);
        raw[12] = 0;
        let wide: Vec<u16> = name.encode_utf16().collect();
        let long = if exact.is_some() { 0 } else { wide.len().div_ceil(LONG_CHARS) as u32 };

        // Procura espaço seguido, aumentando a pasta se preciso.
        let (mut cursor, mut slot, mut run) = ((0, dir), 0, 0);
        while run < long + 1 {
            if slot >= MAX_SLOTS {
                return Err(FsError::NoSpace);
            }
            match self.slot_at(&mut cursor, slot)? {
                Some(at) => {
                    let mut first = [0];
                    self.disk.read(at, &mut first)?;
                    run = if first[0] == 0 || first[0] == DELETED { run + 1 } else { 0 };
                    slot += 1;
                }
                None => {
                    self.allocate(Some(cursor.1), true)?;
                }
            }
        }
        let start = slot - run;
        let mut cursor = (0, dir);
        for i in 0..long {
            let n = (long - i) as usize;
            let mut l = [0u8; 32];
            l[0] = n as u8 | if i == 0 { 0x40 } else { 0 };
            l[11] = LONG;
            l[13] = checksum(&short);
            for (k, o) in LONG_AT.into_iter().enumerate() {
                // Depois do nome vem um zero, e o resto é preenchido com 0xffff.
                let at = (n - 1) * LONG_CHARS + k;
                let c = wide.get(at).copied().unwrap_or(if at == wide.len() { 0 } else { 0xffff });
                l[o..o + 2].copy_from_slice(&c.to_le_bytes());
            }
            let at = self.slot_at(&mut cursor, start + i)?.ok_or(FsError::Corrupt)?;
            self.disk.write(at, &l)?;
        }
        let at = self.slot_at(&mut cursor, start + long)?.ok_or(FsError::Corrupt)?;
        self.disk.write(at, &raw)?;
        Ok(at)
    }

    fn erase(&mut self, e: &Entry) -> Res<()> {
        let mut cursor = (0, e.dir);
        for i in 0..e.slots {
            let at = self.slot_at(&mut cursor, e.slot + i)?.ok_or(FsError::Corrupt)?;
            self.disk.write(at, &[DELETED])?;
        }
        Ok(())
    }

    fn new_raw(&self, attributes: u8, first: u32) -> [u8; 32] {
        let mut raw = [0; 32];
        raw[11] = attributes;
        let (date, time) = dos_time(self.now);
        for (o, v) in [(14, time), (16, date), (18, date), (22, time), (24, date)] {
            raw[o..o + 2].copy_from_slice(&v.to_le_bytes());
        }
        put_first(&mut raw, first);
        raw
    }

    fn is_empty(&mut self, dir: u32) -> Res<bool> {
        Ok(self.each(dir, |e| e.name != "." && e.name != "..")?.is_none())
    }

    // ---- arquivos abertos ----

    fn node(&mut self, id: FileId) -> Res<&mut Node> {
        self.nodes.get_mut(id.0 as usize).and_then(Option::as_mut).ok_or(FsError::NotFound)
    }

    /// Mais uma abertura do mesmo arquivo, que também precisa ser fechada. Devolve o tamanho.
    pub fn reopen(&mut self, id: FileId) -> Res<u64> {
        let n = self.node(id)?;
        n.refs += 1;
        Ok(n.size.into())
    }

    fn open_node(&self, at: u64) -> Option<usize> {
        self.nodes.iter().position(|n| n.as_ref().is_some_and(|n| n.at == Some(at)))
    }

    fn attach(&mut self, at: u64, first: u32, size: u32, directory: bool) -> FileId {
        if let Some(i) = self.open_node(at) {
            self.nodes[i].as_mut().unwrap().refs += 1;
            return FileId(i as u32);
        }
        let node = Node { at: Some(at), first, size, directory, refs: 1, cursor: (0, first) };
        let i = self.nodes.iter().position(Option::is_none).unwrap_or_else(|| {
            self.nodes.push(None);
            self.nodes.len() - 1
        });
        self.nodes[i] = Some(node);
        FileId(i as u32)
    }

    /// Grava tamanho, início e hora no item da pasta.
    fn store(&mut self, id: FileId) -> Res<()> {
        let n = self.node(id)?;
        let (at, first, size) = (n.at, n.first, n.size);
        let Some(at) = at.filter(|&a| a != 0) else { return Ok(()) };
        let mut raw = [0; 32];
        self.disk.read(at, &mut raw)?;
        let (date, time) = dos_time(self.now);
        raw[22..24].copy_from_slice(&time.to_le_bytes());
        raw[24..26].copy_from_slice(&date.to_le_bytes());
        raw[11] |= ARCHIVE;
        put_first(&mut raw, first);
        raw[28..].copy_from_slice(&size.to_le_bytes());
        self.disk.write(at, &raw)
    }

    /// Bloco que contém o bloco lógico `index` do arquivo, se já existir.
    fn chain(&mut self, id: FileId, index: u32) -> Res<Option<u32>> {
        let n = self.node(id)?;
        if n.first == 0 {
            return Ok(None);
        }
        let mut cursor = if n.cursor.0 <= index && n.cursor.1 != 0 { n.cursor } else { (0, n.first) };
        while cursor.0 < index {
            match self.next(cursor.1)? {
                Some(c) => cursor = (cursor.0 + 1, c),
                None => break,
            }
        }
        self.node(id)?.cursor = cursor;
        Ok((cursor.0 == index).then_some(cursor.1))
    }

    /// Como `chain`, criando os blocos que faltam. Só vale para o próximo da fila.
    fn extend(&mut self, id: FileId, index: u32) -> Res<u32> {
        if let Some(c) = self.chain(id, index)? {
            return Ok(c);
        }
        let n = self.node(id)?;
        let (first, cursor) = (n.first, n.cursor);
        if first == 0 {
            let c = self.allocate(None, false)?;
            let n = self.node(id)?;
            (n.first, n.cursor) = (c, (0, c));
            return Ok(c);
        }
        if cursor.0 + 1 != index {
            return Err(FsError::Corrupt);
        }
        let c = self.allocate(Some(cursor.1), false)?;
        self.node(id)?.cursor = (index, c);
        Ok(c)
    }

    /// Percorre `offset..offset+len` em trechos contíguos no disco.
    fn transfer(&mut self, id: FileId, offset: u32, data: Transfer) -> Res<()> {
        let size = self.cluster_size;
        let len = match &data {
            Transfer::Read(b) => b.len(),
            Transfer::Write(b) => b.len(),
            Transfer::Zero(n) => *n,
        };
        let growing = !matches!(data, Transfer::Read(_));
        let mut data = data;
        let mut done = 0;
        while done < len {
            let pos = offset + done as u32;
            let get = |v: &mut Self, i| if growing { v.extend(id, i) } else { v.chain(id, i)?.ok_or(FsError::Corrupt) };
            let first = get(self, pos / size)?;
            let mut n = (size - pos % size) as usize;
            let mut last = first;
            while n < len - done && n < 1 << 16 {
                let c = get(self, (pos + n as u32) / size)?;
                if c != last + 1 {
                    break;
                }
                last = c;
                n += size as usize;
            }
            let n = n.min(len - done);
            let at = self.cluster_at(first)? + u64::from(pos % size);
            match &mut data {
                Transfer::Read(b) => self.disk.read(at, &mut b[done..done + n])?,
                Transfer::Write(b) => self.disk.write(at, &b[done..done + n])?,
                Transfer::Zero(_) => {
                    for k in (0..n).step_by(ZEROS.len()) {
                        self.disk.write(at + k as u64, &ZEROS[..ZEROS.len().min(n - k)])?;
                    }
                }
            }
            done += n;
        }
        Ok(())
    }

    fn write_or_fill(&mut self, id: FileId, offset: u64, data: Transfer, len: usize) -> Res<()> {
        let n = self.node(id)?;
        if n.directory {
            return Err(FsError::IsDirectory);
        }
        let old = n.size;
        let end = offset.checked_add(len as u64).and_then(|e| u32::try_from(e).ok()).ok_or(FsError::TooLarge)?;
        // Falha antes de começar, em vez de deixar uma escrita pela metade.
        let clusters = |bytes: u32| bytes.div_ceil(self.cluster_size);
        if clusters(end).saturating_sub(clusters(old)) > self.free {
            return Err(FsError::NoSpace);
        }
        if offset as u32 > old {
            self.transfer(id, old, Transfer::Zero((offset as u32 - old) as usize))?;
        }
        self.transfer(id, offset as u32, data)?;
        let n = self.node(id)?;
        n.size = n.size.max(end);
        self.store(id)
    }

    fn truncate(&mut self, id: FileId, len: u32) -> Res<()> {
        let size = self.cluster_size;
        let first = self.node(id)?.first;
        if len == 0 {
            let n = self.node(id)?;
            (n.first, n.size, n.cursor) = (0, 0, (0, 0));
            self.store(id)?;
            return if first == 0 { Ok(()) } else { self.release(first) };
        }
        let last = self.chain(id, (len - 1) / size)?.ok_or(FsError::Corrupt)?;
        let rest = self.next(last)?;
        self.node(id)?.size = len;
        self.store(id)?;
        self.fat_set(last, END)?;
        match rest {
            Some(c) => self.release(c),
            None => self.disk.settle(),
        }
    }

    /// `dir` está dentro de `ancestor` (ou é ele mesmo)?
    fn is_inside(&mut self, mut dir: u32, ancestor: u32) -> Res<bool> {
        for _ in 0..1024 {
            if dir == ancestor {
                return Ok(true);
            }
            if dir == self.root {
                return Ok(false);
            }
            let up = self.each(dir, |e| e.name == "..")?.ok_or(FsError::Corrupt)?.first();
            dir = if up == 0 { self.root } else { up };
        }
        Err(FsError::Corrupt)
    }

    fn unlink(&mut self, e: &Entry, only_closed: bool) -> Res<()> {
        match self.open_node(e.at) {
            Some(_) if only_closed => Err(FsError::Busy),
            Some(i) => {
                self.erase(e)?;
                self.nodes[i].as_mut().unwrap().at = None;
                Ok(())
            }
            None => {
                self.erase(e)?;
                if e.first() == 0 { Ok(()) } else { self.release(e.first()) }
            }
        }
    }
}

static ZEROS: [u8; 1 << 14] = [0; 1 << 14];

enum Transfer<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
    Zero(usize),
}

fn put_first(raw: &mut [u8; 32], first: u32) {
    raw[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    raw[26..28].copy_from_slice(&(first as u16).to_le_bytes());
}

impl<D: Device> Files for Volume<D> {
    fn open(&mut self, p: &str, o: OpenOptions) -> Res<FileId> {
        let Some((dir, name)) = path::split(p) else {
            if o.create && o.exclusive {
                return Err(FsError::Exists);
            }
            return Ok(self.attach(0, self.root, 0, true));
        };
        let dir = self.walk(dir)?;
        match self.find(dir, name)? {
            Some(_) if o.create && o.exclusive => Err(FsError::Exists),
            Some(e) if e.is_dir() && o.truncate => Err(FsError::IsDirectory),
            Some(e) => {
                let id = self.attach(e.at, e.first(), e.size(), e.is_dir());
                if o.truncate
                    && let Err(e) = self.truncate(id, 0)
                {
                    self.close(id);
                    return Err(e);
                }
                Ok(id)
            }
            None if o.create => {
                let raw = self.new_raw(ARCHIVE, 0);
                let at = self.insert(dir, name, raw)?;
                Ok(self.attach(at, 0, 0, false))
            }
            None => Err(FsError::NotFound),
        }
    }

    fn close(&mut self, id: FileId) {
        let Ok(n) = self.node(id) else { return };
        n.refs -= 1;
        if n.refs == 0 {
            let (orphan, first) = (n.at.is_none(), n.first);
            self.nodes[id.0 as usize] = None;
            if orphan && first != 0 {
                // Sem a quem avisar de um erro: no pior caso sobra espaço sem dono.
                let _ = self.release(first);
            }
        }
    }

    fn read_at(&mut self, id: FileId, offset: u64, buf: &mut [u8]) -> Res<usize> {
        let n = self.node(id)?;
        if n.directory {
            return Err(FsError::IsDirectory);
        }
        let left = u64::from(n.size).saturating_sub(offset);
        let len = left.min(buf.len() as u64) as usize;
        if len > 0 {
            self.transfer(id, offset as u32, Transfer::Read(&mut buf[..len]))?;
        }
        Ok(len)
    }

    fn write_at(&mut self, id: FileId, offset: u64, data: &[u8]) -> Res<()> {
        if data.is_empty() {
            return Ok(());
        }
        self.write_or_fill(id, offset, Transfer::Write(data), data.len())
    }

    fn info(&mut self, id: FileId) -> Res<Info> {
        let n = self.node(id)?;
        let (at, size, directory) = (n.at, n.size, n.directory);
        let mut raw = [0; 32];
        if let Some(at) = at.filter(|&a| a != 0) {
            self.disk.read(at, &mut raw)?;
        }
        let modified = unix_from_dos(u16_at(&raw, 24), u16_at(&raw, 22));
        Ok(Info { size: size.into(), directory, modified, id: at.unwrap_or((1 << 62) + u64::from(id.0)) })
    }

    fn stat(&mut self, p: &str) -> Res<Info> {
        Ok(self.lookup(p)?.map_or(Info { directory: true, ..Info::default() }, |e| e.info()))
    }

    fn set_modified(&mut self, p: &str, unix: u64) -> Res<()> {
        // A raiz não tem data.
        let Some(e) = self.lookup(p)? else { return Ok(()) };
        let (date, time) = dos_time(unix);
        let [t0, t1] = time.to_le_bytes();
        let [d0, d1] = date.to_le_bytes();
        self.disk.write(e.at + 22, &[t0, t1, d0, d1])
    }

    fn set_len(&mut self, id: FileId, len: u64) -> Res<()> {
        let n = self.node(id)?;
        if n.directory {
            return Err(FsError::IsDirectory);
        }
        let old = n.size;
        let len = u32::try_from(len).map_err(|_| FsError::TooLarge)?;
        match len.cmp(&old) {
            core::cmp::Ordering::Less => self.truncate(id, len),
            core::cmp::Ordering::Equal => Ok(()),
            core::cmp::Ordering::Greater => {
                let grow = (len - old) as usize;
                self.write_or_fill(id, old.into(), Transfer::Zero(grow), grow)
            }
        }
    }

    fn next_entry(&mut self, id: FileId, position: &mut u64) -> Res<Option<DirEntry>> {
        let n = self.node(id)?;
        if !n.directory {
            return Err(FsError::NotDirectory);
        }
        if n.at.is_none() {
            return Ok(None);
        }
        let (dir, mut slot) = (n.first, u32::try_from(*position).unwrap_or(MAX_SLOTS));
        let mut cursor = (0, dir);
        loop {
            let e = self.read_entry(dir, &mut cursor, &mut slot)?;
            *position = slot.into();
            match e {
                Some(e) if e.name == "." || e.name == ".." => {}
                e => return Ok(e.map(|e| DirEntry { info: e.info(), name: e.name })),
            }
        }
    }

    fn create_dir(&mut self, p: &str) -> Res<()> {
        let (dir, name) = path::split(p).ok_or(FsError::Exists)?;
        let dir = self.walk(dir)?;
        if self.find(dir, name)?.is_some() {
            return Err(FsError::Exists);
        }
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        let c = self.allocate(None, true)?;
        let at = self.cluster_at(c)?;
        // Pela especificação, a raiz aparece como bloco zero em `..`.
        let up = if dir == self.root { 0 } else { dir };
        for (i, (dots, target)) in [(b".          ", c), (b"..         ", up)].into_iter().enumerate() {
            let mut raw = self.new_raw(DIRECTORY, target);
            raw[..11].copy_from_slice(dots);
            self.disk.write(at + i as u64 * SLOT, &raw)?;
        }
        let raw = self.new_raw(DIRECTORY, c);
        if let Err(e) = self.insert(dir, name, raw) {
            self.release(c)?;
            return Err(e);
        }
        Ok(())
    }

    fn remove_dir(&mut self, p: &str) -> Res<()> {
        let e = self.lookup(p)?.ok_or(FsError::Busy)?;
        if !e.is_dir() {
            return Err(FsError::NotDirectory);
        }
        if !self.is_empty(e.first())? {
            return Err(FsError::NotEmpty);
        }
        self.unlink(&e, false)
    }

    fn remove_file(&mut self, p: &str, only_closed: bool) -> Res<()> {
        let e = self.lookup(p)?.ok_or(FsError::IsDirectory)?;
        if e.is_dir() {
            return Err(FsError::IsDirectory);
        }
        self.unlink(&e, only_closed)
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Res<()> {
        let source = self.lookup(from)?.ok_or(FsError::Busy)?;
        let (dir, name) = path::split(to).ok_or(FsError::Exists)?;
        let dir = self.walk(dir)?;
        if !valid_name(name) {
            return Err(FsError::InvalidName);
        }
        if source.is_dir() && self.is_inside(dir, source.first())? {
            return Err(FsError::Busy);
        }
        let target = self.find(dir, name)?.filter(|t| t.at != source.at);
        if let Some(t) = &target {
            match (source.is_dir(), t.is_dir()) {
                _ if !replace => return Err(FsError::Exists),
                (true, false) => return Err(FsError::NotDirectory),
                (false, true) => return Err(FsError::IsDirectory),
                (true, true) if !self.is_empty(t.first())? => return Err(FsError::NotEmpty),
                _ => self.unlink(t, false)?,
            }
        } else if source.dir == dir && source.name == name {
            return Ok(());
        }
        // O item novo é criado antes de o antigo sumir: uma queda no meio deixa dois
        // nomes, nunca nenhum.
        let at = self.insert(dir, name, source.raw)?;
        self.erase(&source)?;
        if let Some(i) = self.open_node(source.at) {
            self.nodes[i].as_mut().unwrap().at = Some(at);
        }
        if source.is_dir() && source.dir != dir {
            let up = self.each(source.first(), |e| e.name == "..")?.ok_or(FsError::Corrupt)?;
            let mut raw = up.raw;
            put_first(&mut raw, if dir == self.root { 0 } else { dir });
            self.disk.write(up.at, &raw)?;
        }
        Ok(())
    }

    fn sync(&mut self) -> Res<()> {
        self.disk.settle()?;
        let mut b = [0; 12];
        self.disk.read(self.info_at + 484, &mut b)?;
        if &b[..4] == b"rrAa" {
            b[4..8].copy_from_slice(&self.free.to_le_bytes());
            b[8..].copy_from_slice(&self.hint.to_le_bytes());
            self.disk.write(self.info_at + 484, &b)?;
        }
        self.disk.device.flush()
    }

    fn space(&mut self) -> Res<(u64, u64)> {
        let size = u64::from(self.cluster_size);
        Ok((u64::from(self.limit - 2) * size, u64::from(self.free) * size))
    }
}
