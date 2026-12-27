//! Handles e arquivos. `C:\` é o disco de dados. Estruturas e códigos seguem a
//! documentação da Microsoft (`ntifs.h`, `winternl.h`) e a do projeto Wine.
//!
//! Diferenças conhecidas do Windows: os modos de compartilhamento não são impostos, e
//! só existem os atributos "pasta" e "arquivo".

use crate::syscall::{Args, EPOCH_1601, Res, code, finish_io, read_u64};
use abi::Services;
use abi::fs::{DirEntry, FileId, Files, FsError, Info, OpenOptions, path};
use alloc::string::String;
use alloc::vec::Vec;
use ntabi::{STDERR, STDIN, STDOUT, info, status};

const MAX_HANDLES: usize = 4096;
const FIRST: u64 = 16;
const FILE_CHUNK: usize = 64 * 1024;
const CHUNK: usize = 1024;

const READ: u32 = 1;
const WRITE: u32 = 2;
const APPEND: u32 = 4;

const DIRECTORY_FILE: u32 = 1;
const NON_DIRECTORY_FILE: u32 = 0x40;
const DELETE_ON_CLOSE: u32 = 0x1000;

fn status_of(e: FsError) -> u32 {
    match e {
        FsError::NotFound => status::OBJECT_NAME_NOT_FOUND,
        FsError::Exists => status::OBJECT_NAME_COLLISION,
        FsError::NotDirectory => status::NOT_A_DIRECTORY,
        FsError::IsDirectory => status::FILE_IS_A_DIRECTORY,
        FsError::NotEmpty => status::DIRECTORY_NOT_EMPTY,
        FsError::NoSpace => status::DISK_FULL,
        FsError::InvalidName => status::OBJECT_NAME_INVALID,
        FsError::Busy => status::SHARING_VIOLATION,
        FsError::TooLarge => status::FILE_TOO_LARGE,
        FsError::Io => status::IO_DEVICE_ERROR,
        FsError::Corrupt => status::DISK_CORRUPT_ERROR,
        FsError::NoVolume => status::NO_SUCH_DEVICE,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Input,
    Output,
    Null,
    File(FileId),
    Directory(FileId),
    /// Evento, mutex, semáforo ou thread, pelo número em `threads`.
    Object(u32),
}

struct Open {
    kind: Kind,
    access: u32,
    offset: u64,
    path: String,
    delete: bool,
    /// Filtro escolhido na primeira leitura da pasta.
    pattern: Option<String>,
    refs: u32,
}

pub struct Handles {
    /// Índice em `opens` de cada handle.
    slots: Vec<Option<usize>>,
    opens: Vec<Option<Open>>,
    /// Falta entregar o `\n` de um fim de linha já iniciado.
    pending_lf: bool,
}

fn put(out: &mut [u8], at: usize, v: u64) {
    out[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

fn attributes(i: &Info) -> u32 {
    if i.directory { 0x10 } else { 0x20 }
}

fn file_time(i: &Info) -> u64 {
    if i.modified == 0 { 0 } else { EPOCH_1601 + i.modified * 10_000_000 }
}

/// Quatro horas (criação, acesso, escrita, mudança). FAT só guarda bem a de escrita.
fn times(out: &mut [u8], at: usize, i: &Info) {
    for k in 0..4 {
        put(out, at + k * 8, file_time(i));
    }
}

/// FILE_NETWORK_OPEN_INFORMATION.
fn network_info(i: &Info) -> [u8; 56] {
    let mut b = [0; 56];
    times(&mut b, 0, i);
    put(&mut b, 32, i.size.next_multiple_of(512));
    put(&mut b, 40, i.size);
    put(&mut b, 48, attributes(i).into());
    b
}

fn unicode(at: u64, sys: &mut dyn Services) -> Result<String, u32> {
    let head = read_u64(sys.memory(), at)?;
    let (len, buffer) = (head as u16, read_u64(sys.memory(), at.wrapping_add(8))?);
    wide(buffer, len.into(), sys)
}

fn wide(at: u64, len: usize, sys: &mut dyn Services) -> Result<String, u32> {
    if !len.is_multiple_of(2) || len > 0xffff {
        return Err(status::INVALID_PARAMETER);
    }
    let mut b = alloc::vec![0; len];
    sys.memory().read(at, &mut b).map_err(code)?;
    let units = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    char::decode_utf16(units).collect::<Result<_, _>>().map_err(|_| status::OBJECT_NAME_INVALID)
}

/// Compara com `*` e `?`, sem diferenciar maiúsculas. `<`, `>` e `"` são as formas
/// que o Windows usa internamente para os mesmos sinais.
pub fn matches(pattern: &str, name: &str) -> bool {
    if matches!(pattern, "" | "*" | "*.*") {
        return true;
    }
    let lower = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<_>>();
    let (p, n) = (lower(pattern), lower(name));
    let (mut i, mut j, mut back) = (0, 0, None);
    while j < n.len() {
        match p.get(i) {
            Some('*' | '<') => {
                back = Some((i, j));
                i += 1;
            }
            Some(&c) if c == n[j] || matches!(c, '?' | '>') || c == '"' && n[j] == '.' => {
                i += 1;
                j += 1;
            }
            _ => {
                // O último `*` passa a cobrir mais um caractere.
                let Some((star, from)) = back else { return false };
                back = Some((star, from + 1));
                (i, j) = (star + 1, from + 1);
            }
        }
    }
    p[i..].iter().all(|c| matches!(c, '*' | '<'))
}

/// Caminho interno e se ele exige uma pasta.
enum Target {
    Path(String, bool),
    Device(Kind),
}

impl Handles {
    pub fn new() -> Self {
        Self { slots: Vec::new(), opens: Vec::new(), pending_lf: false }
    }

    fn index(&self, h: u64) -> Result<usize, u32> {
        let i = h.checked_sub(FIRST).filter(|i| i.is_multiple_of(4)).ok_or(status::INVALID_HANDLE)? / 4;
        self.slots.get(i as usize).copied().flatten().ok_or(status::INVALID_HANDLE)
    }

    fn open(&mut self, h: u64) -> Result<&mut Open, u32> {
        let i = self.index(h)?;
        self.opens[i].as_mut().ok_or(status::INVALID_HANDLE)
    }

    fn kind(&self, h: u64) -> Result<Kind, u32> {
        match h {
            STDIN => Ok(Kind::Input),
            STDOUT | STDERR => Ok(Kind::Output),
            _ => Ok(self.opens[self.index(h)?].as_ref().ok_or(status::INVALID_HANDLE)?.kind),
        }
    }

    fn free_slot(&mut self) -> Result<usize, u32> {
        if let Some(i) = self.slots.iter().position(Option::is_none) {
            return Ok(i);
        }
        if self.slots.len() >= MAX_HANDLES {
            return Err(status::TOO_MANY_OPENED_FILES);
        }
        self.slots.push(None);
        Ok(self.slots.len() - 1)
    }

    fn install(&mut self, open: Open) -> Result<u64, u32> {
        let slot = self.free_slot()?;
        let i = self.opens.iter().position(Option::is_none).unwrap_or_else(|| {
            self.opens.push(None);
            self.opens.len() - 1
        });
        self.opens[i] = Some(open);
        self.slots[slot] = Some(i);
        Ok(FIRST + slot as u64 * 4)
    }

    /// Objeto de sincronização de um handle.
    pub fn object(&self, h: u64) -> Result<u32, u32> {
        match self.kind(h)? {
            Kind::Object(id) => Ok(id),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// Handle para um objeto que ainda vai ser criado.
    pub fn reserve_object(&mut self) -> Result<u64, u32> {
        self.install(Open {
            kind: Kind::Null,
            access: 0,
            offset: 0,
            path: String::new(),
            delete: false,
            pattern: None,
            refs: 1,
        })
    }

    pub fn set_object(&mut self, h: u64, id: u32) {
        if let Ok(o) = self.open(h) {
            o.kind = Kind::Object(id);
        }
    }

    pub fn cancel_object(&mut self, h: u64) {
        if let Ok(i) = self.index(h) {
            self.opens[i] = None;
            self.slots[((h - FIRST) / 4) as usize] = None;
        }
    }

    /// Outro handle para o que `i` descreve.
    fn share(&mut self, i: usize) -> Result<u64, u32> {
        let slot = self.free_slot()?;
        self.slots[slot] = Some(i);
        self.opens[i].as_mut().ok_or(status::INVALID_HANDLE)?.refs += 1;
        Ok(FIRST + slot as u64 * 4)
    }

    /// Handle para um objeto que já existe, de uma thread, por exemplo. O `bool` diz se
    /// é o primeiro.
    pub fn open_object(&mut self, id: u32) -> Result<(u64, bool), u32> {
        let same = |o: &Option<Open>| o.as_ref().is_some_and(|o| o.kind == Kind::Object(id));
        if let Some(i) = self.opens.iter().position(same) {
            return Ok((self.share(i)?, false));
        }
        let h = self.reserve_object()?;
        self.set_object(h, id);
        Ok((h, true))
    }

    /// Fecha um handle. Devolve o objeto de sincronização que ficou sem nenhum.
    pub fn close(&mut self, h: u64, files: &mut dyn Files) -> Result<Option<u32>, u32> {
        if matches!(h, STDIN | STDOUT | STDERR) {
            return Ok(None); // o console fica aberto até o fim do processo
        }
        let i = self.index(h)?;
        self.slots[((h - FIRST) / 4) as usize] = None;
        let open = self.opens[i].as_mut().ok_or(status::INVALID_HANDLE)?;
        open.refs -= 1;
        if open.refs > 0 {
            return Ok(None);
        }
        let Some(open) = self.opens[i].take() else { return Ok(None) };
        if let Kind::Object(id) = open.kind {
            return Ok(Some(id));
        }
        if let Kind::File(id) | Kind::Directory(id) = open.kind {
            // Outro programa pode ter renomeado o arquivo e posto outro no lugar.
            let same = |f: &mut dyn Files| Some(f.info(id).ok()?.id == f.stat(&open.path).ok()?.id);
            if open.delete && same(files) == Some(true) {
                let _ = match open.kind {
                    Kind::File(_) => files.remove_file(&open.path, false),
                    _ => files.remove_dir(&open.path),
                };
            }
            files.close(id);
        }
        Ok(None)
    }

    pub fn close_all(&mut self, files: &mut dyn Files) {
        for i in 0..self.slots.len() as u64 {
            let _ = self.close(FIRST + i * 4, files);
        }
    }

    pub fn duplicate(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Option<u32>, u32> {
        const CLOSE_SOURCE: u32 = 1;
        let mut closed = None;
        let options = a.stack(2, sys)? as u32;
        let (source, out) = (a.0.rdx, a.0.r9);
        let new = if matches!(source, STDIN | STDOUT | STDERR) {
            source
        } else {
            let i = self.index(source)?;
            self.share(i)?
        };
        if options & CLOSE_SOURCE != 0 {
            closed = self.close(source, sys.files())?;
        }
        sys.memory().write(out, &new.to_le_bytes()).map_err(code)?;
        Ok(closed)
    }

    /// Interpreta OBJECT_ATTRIBUTES.
    fn target(&mut self, at: u64, sys: &mut dyn Services) -> Result<Target, u32> {
        let root = read_u64(sys.memory(), at.wrapping_add(8))?;
        let name = read_u64(sys.memory(), at.wrapping_add(16))?;
        let name = if name == 0 { String::new() } else { unicode(name, sys)? };
        self.target_name(root, &name)
    }

    fn target_name(&mut self, root: u64, name: &str) -> Result<Target, u32> {
        let (base, rest) = if root != 0 {
            let o = self.open(root)?;
            if !matches!(o.kind, Kind::Directory(_)) {
                return Err(status::NOT_A_DIRECTORY);
            }
            if name.starts_with('\\') {
                return Err(status::OBJECT_NAME_INVALID);
            }
            (o.path.as_str(), name)
        } else {
            let device = name.strip_prefix("\\??\\").ok_or(status::OBJECT_PATH_NOT_FOUND)?;
            for (n, k) in [("NUL", Kind::Null), ("CONOUT$", Kind::Output), ("CONIN$", Kind::Input)] {
                if device.eq_ignore_ascii_case(n) {
                    return Ok(Target::Device(k));
                }
            }
            let (drive, rest) = device.split_at_checked(2).ok_or(status::OBJECT_PATH_NOT_FOUND)?;
            if !drive.eq_ignore_ascii_case("c:") {
                return Err(status::OBJECT_PATH_NOT_FOUND);
            }
            ("/", rest)
        };
        if name.contains('/') {
            return Err(status::OBJECT_NAME_INVALID);
        }
        Ok(Target::Path(path::join(base, &rest.trim_start_matches('\\').replace('\\', "/")), rest.ends_with('\\')))
    }

    /// `NtCreateFile`, e `NtOpenFile` com os argumentos equivalentes.
    pub fn create(&mut self, a: &Args, open_only: bool, sys: &mut dyn Services) -> Res {
        const OPEN: u32 = 1;
        let (out, mut access, object, iosb) = (a.0.r10, a.0.rdx as u32, a.0.r8, a.0.r9);
        let (disposition, options) = if open_only {
            (OPEN, a.stack(1, sys)? as u32)
        } else {
            (a.stack(3, sys)? as u32, a.stack(4, sys)? as u32)
        };
        if access & 0x1000_0000 != 0 || access & 0x0200_0000 != 0 {
            access |= READ | WRITE | APPEND; // GENERIC_ALL, MAXIMUM_ALLOWED
        }
        if access & 0x8000_0000 != 0 {
            access |= READ;
        }
        if access & 0x4000_0000 != 0 {
            access |= WRITE | APPEND;
        }
        // Não cria nada se depois faltaria onde guardar ou devolver o handle.
        self.free_slot()?;
        sys.memory().write(out, &[0; 8]).map_err(code)?;

        let (path, slash) = match self.target(object, sys)? {
            Target::Path(p, slash) => (p, slash),
            Target::Device(kind) => {
                let open = Open { kind, access, offset: 0, path: String::new(), delete: false, pattern: None, refs: 1 };
                let h = self.install(open)?;
                finish_io(iosb, 1, sys)?;
                return sys.memory().write(out, &h.to_le_bytes()).map_err(code);
            }
        };
        let (create, must_exist, exclusive, truncate) = match disposition {
            0 | 5 => (true, false, false, true),
            OPEN => (false, true, false, false),
            2 => (true, false, true, false),
            3 => (true, false, false, false),
            4 => (false, true, false, true),
            _ => return Err(status::INVALID_PARAMETER),
        };
        let folder = options & DIRECTORY_FILE != 0;
        if folder && (truncate || options & NON_DIRECTORY_FILE != 0) {
            return Err(status::INVALID_PARAMETER);
        }
        let files = sys.files();
        let found = match files.stat(&path) {
            Ok(i) => Some(i),
            Err(FsError::NotFound) => {
                // O Windows distingue "falta o arquivo" de "falta a pasta dele".
                let parent = path::split(&path).map_or("/", |p| p.0);
                if !files.stat(parent).is_ok_and(|i| i.directory) {
                    return Err(status::OBJECT_PATH_NOT_FOUND);
                }
                None
            }
            Err(FsError::NotDirectory) => return Err(status::OBJECT_PATH_NOT_FOUND),
            Err(e) => return Err(status_of(e)),
        };
        match &found {
            None if must_exist => return Err(status::OBJECT_NAME_NOT_FOUND),
            None if slash && !folder => return Err(status::OBJECT_NAME_INVALID),
            Some(_) if exclusive => return Err(status::OBJECT_NAME_COLLISION),
            Some(i) if (folder || slash) && !i.directory => return Err(status::NOT_A_DIRECTORY),
            Some(i) if i.directory && (truncate || options & NON_DIRECTORY_FILE != 0) => {
                return Err(status::FILE_IS_A_DIRECTORY);
            }
            _ => {}
        }
        if folder && found.is_none() {
            files.create_dir(&path).map_err(status_of)?;
        }
        let id = files
            .open(&path, OpenOptions { create: create && !folder, exclusive: exclusive && !folder, truncate })
            .map_err(status_of)?;
        let directory = folder || found.is_some_and(|i| i.directory);
        let kind = if directory { Kind::Directory(id) } else { Kind::File(id) };
        let delete = options & DELETE_ON_CLOSE != 0;
        let h = match self.install(Open { kind, access, offset: 0, path, delete, pattern: None, refs: 1 }) {
            Ok(h) => h,
            Err(e) => {
                sys.files().close(id);
                return Err(e);
            }
        };
        let action = match (found.is_some(), truncate) {
            (false, _) => 2,
            (true, true) => 3,
            (true, false) => 1,
        };
        finish_io(iosb, action, sys)?;
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)
    }

    /// Posição pedida, se houver: ponteiro nulo ou -2 significam "a atual".
    fn position(a: &Args, sys: &mut dyn Services) -> Result<Option<i64>, u32> {
        let at = a.stack(3, sys)?;
        let v = if at == 0 { -2 } else { read_u64(sys.memory(), at)? as i64 };
        match v {
            -2 => Ok(None),
            -1 | 0.. => Ok(Some(v)),
            _ => Err(status::INVALID_PARAMETER),
        }
    }

    pub fn write(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (iosb, addr, len) = (a.stack(0, sys)?, a.stack(1, sys)?, a.stack(2, sys)? as u32 as usize);
        let kind = self.kind(a.0.r10)?;
        let mut pos = 0;
        match kind {
            Kind::Input | Kind::Directory(_) => return Err(status::ACCESS_DENIED),
            Kind::File(id) => {
                let wanted = Self::position(a, sys)?;
                let o = self.open(a.0.r10)?;
                if o.access & (WRITE | APPEND) == 0 {
                    return Err(status::ACCESS_DENIED);
                }
                // Sem WRITE, só APPEND: tudo vai para o fim. -1 pede o mesmo.
                pos = match wanted {
                    Some(p @ 0..) if o.access & WRITE != 0 => p as u64,
                    None if o.access & WRITE != 0 => o.offset,
                    _ => sys.files().info(id).map_err(status_of)?.size,
                };
            }
            _ => {}
        }
        let chunk = if let Kind::File(_) = kind { FILE_CHUNK } else { CHUNK };
        let mut buf = alloc::vec![0; len.min(chunk)];
        let mut done = 0;
        while done < len {
            let part = &mut buf[..(len - done).min(chunk)];
            sys.memory().read(addr.wrapping_add(done as u64), part).map_err(code)?;
            match kind {
                Kind::File(id) => {
                    sys.files().write_at(id, pos, part).map_err(status_of)?;
                    pos += part.len() as u64;
                }
                Kind::Output => sys.console_write(part),
                _ => {}
            }
            done += part.len();
        }
        if let Kind::File(_) = kind {
            self.open(a.0.r10)?.offset = pos;
        }
        finish_io(iosb, len as u32, sys)
    }

    pub fn read(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (iosb, addr, len) = (a.stack(0, sys)?, a.stack(1, sys)?, a.stack(2, sys)? as u32 as usize);
        let id = match self.kind(a.0.r10)? {
            Kind::Input => {
                let mut buf = [0; CHUNK];
                let n = self.read_console(&mut buf[..len.min(CHUNK)], sys).ok_or(status::PENDING)?;
                sys.memory().write(addr, &buf[..n]).map_err(code)?;
                return finish_io(iosb, n as u32, sys);
            }
            Kind::Null => return Err(status::END_OF_FILE),
            Kind::Output => return Err(status::ACCESS_DENIED),
            Kind::Directory(_) => return Err(status::INVALID_DEVICE_REQUEST),
            Kind::Object(_) => return Err(status::OBJECT_TYPE_MISMATCH),
            Kind::File(id) => id,
        };
        let wanted = Self::position(a, sys)?;
        let o = self.open(a.0.r10)?;
        if o.access & READ == 0 {
            return Err(status::ACCESS_DENIED);
        }
        let start = match wanted {
            None => o.offset,
            Some(p @ 0..) => p as u64,
            Some(_) => return Err(status::INVALID_PARAMETER),
        };
        let mut buf = alloc::vec![0; len.min(FILE_CHUNK)];
        let mut done = 0;
        while done < len {
            let want = (len - done).min(FILE_CHUNK);
            let n = sys.files().read_at(id, start + done as u64, &mut buf[..want]).map_err(status_of)?;
            sys.memory().write(addr.wrapping_add(done as u64), &buf[..n]).map_err(code)?;
            done += n;
            if n < want {
                break;
            }
        }
        o.offset = start + done as u64;
        if done == 0 && len > 0 {
            return Err(status::END_OF_FILE);
        }
        finish_io(iosb, done as u32, sys)
    }

    /// Lê do console trocando o fim de linha por `\r\n`, como no Windows. `None` se
    /// ainda não há uma linha.
    fn read_console(&mut self, buf: &mut [u8], sys: &mut dyn Services) -> Option<usize> {
        if buf.is_empty() {
            return Some(0);
        }
        if core::mem::take(&mut self.pending_lf) {
            buf[0] = b'\n';
            return Some(1);
        }
        let room = (buf.len() - 1).max(1);
        let n = sys.console_read(&mut buf[..room])?;
        if n > 0 && buf[n - 1] == b'\n' {
            buf[n - 1] = b'\r';
            if n < buf.len() {
                buf[n] = b'\n';
                return Some(n + 1);
            }
            self.pending_lf = true;
        }
        Some(n)
    }

    pub fn flush(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        if let Kind::File(_) | Kind::Directory(_) = self.kind(a.0.r10)? {
            sys.files().sync().map_err(status_of)?;
        }
        finish_io(a.0.rdx, 0, sys)
    }

    /// `NtQueryFullAttributesFile`.
    pub fn attributes(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let Target::Path(path, slash) = self.target(a.0.r10, sys)? else {
            return Err(status::OBJECT_NAME_NOT_FOUND);
        };
        let info = sys.files().stat(&path).map_err(|e| match e {
            FsError::NotDirectory => status::OBJECT_PATH_NOT_FOUND,
            e => status_of(e),
        })?;
        if slash && !info.directory {
            return Err(status::NOT_A_DIRECTORY);
        }
        sys.memory().write(a.0.rdx, &network_info(&info)).map_err(code)
    }

    pub fn query(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let class = a.stack(0, sys)? as u32;
        let (Kind::File(id) | Kind::Directory(id)) = self.kind(a.0.r10)? else {
            return Err(status::INVALID_DEVICE_REQUEST);
        };
        let i = sys.files().info(id).map_err(status_of)?;
        let o = self.open(a.0.r10)?;
        let mut b = alloc::vec![0u8; 56];
        match class {
            info::BASIC => {
                times(&mut b, 0, &i);
                put(&mut b, 32, attributes(&i).into());
                b.truncate(40);
            }
            info::STANDARD => {
                put(&mut b, 0, i.size.next_multiple_of(512));
                put(&mut b, 8, i.size);
                put(&mut b, 16, 1 | u64::from(o.delete) << 32 | u64::from(i.directory) << 40);
                b.truncate(24);
            }
            info::INTERNAL => {
                put(&mut b, 0, i.id);
                b.truncate(8);
            }
            info::POSITION => {
                put(&mut b, 0, o.offset);
                b.truncate(8);
            }
            info::NETWORK_OPEN => b = network_info(&i).to_vec(),
            info::ATTRIBUTE_TAG => {
                put(&mut b, 0, attributes(&i).into());
                b.truncate(8);
            }
            info::NAME => {
                b.truncate(4);
                b.extend(o.path.replace('/', "\\").encode_utf16().flat_map(u16::to_le_bytes));
                let n = b.len() as u32 - 4;
                b[..4].copy_from_slice(&n.to_le_bytes());
            }
            _ => return Err(status::INVALID_INFO_CLASS),
        }
        if (a.0.r9 as u32 as usize) < b.len() {
            return Err(if class == info::NAME { status::BUFFER_OVERFLOW } else { status::INFO_LENGTH_MISMATCH });
        }
        sys.memory().write(a.0.r8, &b).map_err(code)?;
        finish_io(a.0.rdx, b.len() as u32, sys)
    }

    pub fn set(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let class = a.stack(0, sys)? as u32;
        let (at, len) = (a.0.r8, a.0.r9 as u32 as usize);
        let kind = self.kind(a.0.r10)?;
        let (Kind::File(id) | Kind::Directory(id)) = kind else { return Err(status::INVALID_DEVICE_REQUEST) };
        let need = match class {
            info::BASIC => 40,
            info::RENAME | info::RENAME_EX => 20,
            info::DISPOSITION => 1,
            info::DISPOSITION_EX => 4,
            _ => 8,
        };
        let mut b = [0u8; 40];
        if len < need {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        sys.memory().read(at, &mut b[..need]).map_err(code)?;
        let word = |o: usize| u64::from_le_bytes(*b[o..].first_chunk().unwrap());
        match class {
            info::BASIC => {
                let path = self.open(a.0.r10)?.path.clone();
                let written = word(16) as i64;
                if written > 0 {
                    let unix = (written as u64).saturating_sub(EPOCH_1601) / 10_000_000;
                    sys.files().set_modified(&path, unix).map_err(status_of)?;
                }
            }
            info::RENAME | info::RENAME_EX => {
                let replace = b[0] & 1 != 0;
                let bytes = u32::from_le_bytes([b[16], b[17], b[18], b[19]]) as usize;
                if bytes > len - 20 {
                    return Err(status::INVALID_PARAMETER);
                }
                let name = wide(at + 20, bytes, sys)?;
                let from = self.open(a.0.r10)?.path.clone();
                let to = if word(8) == 0 && !name.starts_with('\\') {
                    // Nome simples: continua na mesma pasta.
                    let dir = path::split(&from).map_or("/", |p| p.0);
                    path::join(dir, &name.replace('\\', "/"))
                } else {
                    match self.target_name(word(8), &name)? {
                        Target::Path(p, _) => p,
                        Target::Device(_) => return Err(status::OBJECT_NAME_INVALID),
                    }
                };
                sys.files().rename(&from, &to, replace).map_err(|e| match e {
                    FsError::NotFound | FsError::NotDirectory => status::OBJECT_PATH_NOT_FOUND,
                    FsError::IsDirectory => status::ACCESS_DENIED,
                    e => status_of(e),
                })?;
                self.open(a.0.r10)?.path = to;
            }
            info::DISPOSITION | info::DISPOSITION_EX => {
                let delete = b[0] & 1 != 0;
                if delete && let Kind::Directory(id) = kind {
                    if self.open(a.0.r10)?.path == "/" {
                        return Err(status::ACCESS_DENIED);
                    }
                    if sys.files().next_entry(id, &mut 0).map_err(status_of)?.is_some() {
                        return Err(status::DIRECTORY_NOT_EMPTY);
                    }
                }
                self.open(a.0.r10)?.delete = delete;
            }
            info::POSITION => {
                if word(0) > i64::MAX as u64 {
                    return Err(status::INVALID_PARAMETER);
                }
                self.open(a.0.r10)?.offset = word(0);
            }
            info::ALLOCATION => {} // só reserva espaço adiantado
            info::END_OF_FILE => {
                if self.open(a.0.r10)?.access & WRITE == 0 {
                    return Err(status::ACCESS_DENIED);
                }
                sys.files().set_len(id, word(0)).map_err(status_of)?;
            }
            _ => return Err(status::INVALID_INFO_CLASS),
        }
        finish_io(a.0.rdx, 0, sys)
    }

    pub fn list(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (iosb, buffer) = (a.stack(0, sys)?, a.stack(1, sys)?);
        let (len, class) = (a.stack(2, sys)? as u32 as usize, a.stack(3, sys)? as u32);
        let single = a.stack(4, sys)? as u8 != 0;
        let (pattern, restart) = (a.stack(5, sys)?, a.stack(6, sys)? as u8 != 0);
        // Onde começa o nome em cada formato; o começo é comum a todos.
        let name_at = match class {
            1 => 64,
            2 => 68,
            3 => 94,
            37 => 104,
            38 => 80,
            _ => return Err(status::INVALID_INFO_CLASS),
        };
        let Kind::Directory(id) = self.kind(a.0.r10)? else { return Err(status::INVALID_PARAMETER) };
        let pattern = if pattern == 0 { None } else { Some(unicode(pattern, sys)?) };
        let o = self.open(a.0.r10)?;
        let first = o.pattern.is_none();
        if first || restart && pattern.is_some() {
            o.pattern = Some(pattern.unwrap_or_default());
        }
        if restart {
            o.offset = 0;
        }
        let filter = o.pattern.clone().unwrap_or_default();
        let room = len.min(FILE_CHUNK);
        let (mut out, mut last) = (Vec::<u8>::new(), 0);
        loop {
            // As posições 0 e 1 são `.` e `..`, que a raiz não tem.
            let (entry, next) = match o.offset {
                0..2 if o.path == "/" => {
                    o.offset = 2;
                    continue;
                }
                p @ 0..2 => {
                    let name = String::from(if p == 0 { "." } else { ".." });
                    (DirEntry { name, info: Info { directory: true, ..Info::default() } }, p + 1)
                }
                p => {
                    let mut at = p - 2;
                    match sys.files().next_entry(id, &mut at).map_err(status_of)? {
                        Some(e) => (e, at + 2),
                        None => break,
                    }
                }
            };
            if !matches(&filter, &entry.name) {
                o.offset = next;
                continue;
            }
            let name: Vec<u8> = entry.name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let start = out.len().next_multiple_of(8);
            if start + name_at + name.len() > room {
                if out.is_empty() {
                    return Err(status::BUFFER_OVERFLOW);
                }
                break;
            }
            if !out.is_empty() {
                out[last..last + 4].copy_from_slice(&((start - last) as u32).to_le_bytes());
            }
            out.resize(start + name_at, 0);
            let b = &mut out[start..];
            times(b, 8, &entry.info);
            put(b, 40, entry.info.size);
            put(b, 48, entry.info.size.next_multiple_of(512));
            put(b, 56, u64::from(attributes(&entry.info)) | (name.len() as u64) << 32);
            if class >= 37 {
                put(b, name_at - 8, entry.info.id);
            }
            out.extend(name);
            last = start;
            o.offset = next;
            if single {
                break;
            }
        }
        if out.is_empty() {
            return Err(if first { status::NO_SUCH_FILE } else { status::NO_MORE_FILES });
        }
        sys.memory().write(buffer, &out).map_err(code)?;
        finish_io(iosb, out.len() as u32, sys)
    }

    pub fn volume(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let class = a.stack(0, sys)? as u32;
        let kind = self.kind(a.0.r10)?;
        let mut b = alloc::vec![0u8; 24];
        match class {
            info::FS_DEVICE => {
                let device: u32 = match kind {
                    Kind::Input | Kind::Output => 0x50,
                    Kind::Null => 0x15,
                    _ => 7,
                };
                put(&mut b, 0, device.into());
                b.truncate(8);
            }
            info::FS_SIZE => {
                const UNIT: u64 = 1024;
                let (total, free) = sys.files().space().map_err(status_of)?;
                put(&mut b, 0, total / UNIT);
                put(&mut b, 8, free / UNIT);
                put(&mut b, 16, UNIT / 512 | (512 << 32));
            }
            _ => return Err(status::INVALID_INFO_CLASS),
        }
        if (a.0.r9 as u32 as usize) < b.len() {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        sys.memory().write(a.0.r8, &b).map_err(code)?;
        finish_io(a.0.rdx, b.len() as u32, sys)
    }
}

/// DLL do disco de dados, pelo caminho completo (`C:\pasta\nome.dll`).
pub fn read_library(name: &str, sys: &mut dyn Services) -> Result<Vec<u8>, u32> {
    const MAX: u64 = 64 << 20;
    let missing = |_| status::DLL_NOT_FOUND;
    let path = match name.split_at_checked(2) {
        Some(("C:" | "c:", p)) if p.starts_with(['\\', '/']) => path::join("/", &p.replace('\\', "/")),
        _ => return Err(status::DLL_NOT_FOUND),
    };
    let files = sys.files();
    let id = files.open(&path, OpenOptions::default()).map_err(missing)?;
    let mut read = || {
        let i = files.info(id).map_err(missing)?;
        let mut data = Vec::new();
        if i.directory || i.size > MAX || data.try_reserve_exact(i.size as usize).is_err() {
            return Err(status::DLL_NOT_FOUND);
        }
        data.resize(i.size as usize, 0);
        let n = files.read_at(id, 0, &mut data).map_err(status_of)?;
        data.truncate(n);
        Ok(data)
    };
    let result = read();
    files.close(id);
    result
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn wildcards() {
        for (p, n, ok) in [
            ("*", "a", true),
            ("*.*", "sem-ponto", true),
            ("*.txt", "Ação.TXT", true),
            ("*.txt", "a.txt.bak", false),
            ("a?c*", "abcd", true),
            ("a?c", "ac", false),
            ("*b*b", "abcb", true),
            ("nome", "NOME", true),
            ("nome", "nome2", false),
        ] {
            assert_eq!(matches(p, n), ok, "{p} {n}");
        }
    }
}
