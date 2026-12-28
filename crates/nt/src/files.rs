//! Arquivos e pastas. `C:\` é o disco de dados. Estruturas e códigos seguem a
//! documentação da Microsoft (`ntifs.h`, `winternl.h`) e a do projeto Wine.
//!
//! Diferenças conhecidas do Windows: os modos de compartilhamento não são impostos, e
//! só existem os atributos "pasta" e "arquivo".

use crate::handles::{Item, drop_item};
use crate::io::FILE_CHUNK;
use crate::sockets::DEVICE;
use crate::syscall::{Args, EPOCH_1601, NtProcess, Res, code, finish_io, read_u64};
use crate::world::Object;
use abi::fs::{DirEntry, FileId, FsError, Info, OpenOptions, path};
use abi::io::{Kind, Open, Position};
use abi::{Outcome, Services};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use ntabi::{info, status};

const READ: u32 = 1;
const WRITE: u32 = 2;
const APPEND: u32 = 4;

const DIRECTORY_FILE: u32 = 1;
/// As operações terminam antes de voltar.
const SYNCHRONOUS: u32 = 0x30;
/// Qual dos dois modos síncronos a consulta informa.
const NONALERT: u32 = 0x20;
/// `FILE_GENERIC_READ` e `FILE_GENERIC_WRITE`.
const GENERIC_READ: u32 = 0x12_0089;
const GENERIC_WRITE: u32 = 0x12_0116;
const NON_DIRECTORY_FILE: u32 = 0x40;
const DELETE_ON_CLOSE: u32 = 0x1000;

pub fn status_of(e: FsError) -> u32 {
    match e {
        FsError::NotFound => status::OBJECT_NAME_NOT_FOUND,
        FsError::Exists => status::OBJECT_NAME_COLLISION,
        FsError::NotDirectory => status::NOT_A_DIRECTORY,
        FsError::IsDirectory => status::FILE_IS_A_DIRECTORY,
        FsError::NotEmpty => status::DIRECTORY_NOT_EMPTY,
        FsError::NoSpace => status::DISK_FULL,
        FsError::InvalidName => status::OBJECT_NAME_INVALID,
        FsError::Busy => status::SHARING_VIOLATION,
        FsError::Denied => status::ACCESS_DENIED,
        FsError::TooLarge => status::FILE_TOO_LARGE,
        FsError::Io => status::IO_DEVICE_ERROR,
        FsError::Corrupt => status::DISK_CORRUPT_ERROR,
        FsError::NoVolume => status::NO_SUCH_DEVICE,
    }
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

pub fn unicode(at: u64, sys: &mut dyn Services) -> Result<String, u32> {
    let head = read_u64(sys.memory(), at)?;
    let (len, buffer) = (head as u16, read_u64(sys.memory(), at.wrapping_add(8))?);
    wide(buffer, len.into(), sys)
}

pub fn wide(at: u64, len: usize, sys: &mut dyn Services) -> Result<String, u32> {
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

/// Posição pedida, se houver: ponteiro nulo ou -2 significam "a atual".
pub fn position(a: &Args, sys: &mut dyn Services) -> Result<Option<i64>, u32> {
    let at = a.stack(3, sys)?;
    let v = if at == 0 { -2 } else { read_u64(sys.memory(), at)? as i64 };
    match v {
        -2 => Ok(None),
        -1 | 0.. => Ok(Some(v)),
        _ => Err(status::INVALID_PARAMETER),
    }
}

/// Caminho de um handle da pasta dos canos.
const PIPES: &str = "\\pipe";

pub enum Target {
    /// Caminho interno e se ele exige uma pasta.
    Path(String, bool),
    /// Dispositivo, com leitura e escrita permitidas.
    Device(Kind, bool, bool),
    /// Nome de um cano; vazio, um cano sem nome.
    Pipe(String),
    /// A própria pasta dos canos.
    Pipes,
    /// O dispositivo da rede.
    Network,
}

impl NtProcess {
    /// Arquivo de um handle. O original continua na tabela durante a chamada.
    pub fn file(&self, h: u64) -> Result<Arc<Open>, u32> {
        self.table.with(|t| match &t.get(h)?.item {
            Item::File(o) => Ok(o.clone()),
            Item::Object(_) => Err(status::OBJECT_TYPE_MISMATCH),
        })
    }

    pub fn close(&mut self, h: u64, sys: &mut dyn Services) -> Res {
        let item = self.table.with(|t| t.take(h))?;
        if let Item::File(o) = &item
            && !self.table.with(|t| t.holds(o))
        {
            // Sem handles, ninguém mais pode querer o resultado.
            self.cancel(|p| Arc::ptr_eq(&p.open, o), sys);
        }
        drop_item(item, self.world, sys);
        Ok(())
    }

    /// Nome, na forma dos objetos, e herança pedidos em OBJECT_ATTRIBUTES, que pode faltar.
    pub fn object_name(&self, at: u64, sys: &mut dyn Services) -> Result<(Option<String>, bool), u32> {
        if at == 0 {
            return Ok((None, false));
        }
        let name = read_u64(sys.memory(), at.wrapping_add(16))?;
        let inherit = read_u64(sys.memory(), at.wrapping_add(24))? as u32 & ntabi::OBJ_INHERIT != 0;
        let name = if name == 0 { String::new() } else { unicode(name, sys)? };
        let name = name.strip_prefix("Local\\").or(name.strip_prefix("Global\\")).unwrap_or(&name);
        Ok(((!name.is_empty()).then(|| own_name(name, sys)), inherit))
    }

    /// Interpreta OBJECT_ATTRIBUTES.
    pub fn target(&mut self, at: u64, sys: &mut dyn Services) -> Result<Target, u32> {
        let root = read_u64(sys.memory(), at.wrapping_add(8))?;
        let name = read_u64(sys.memory(), at.wrapping_add(16))?;
        let name = if name == 0 { String::new() } else { unicode(name, sys)? };
        self.target_name(root, &name, sys)
    }

    fn target_name(&mut self, root: u64, name: &str, sys: &dyn Services) -> Result<Target, u32> {
        if name.contains('\0') {
            return Err(status::OBJECT_NAME_INVALID);
        }
        let (base, pipes);
        let (base, rest) = if root != 0 {
            let o = self.file(root)?;
            // Relativo à pasta dos canos, ou à ponta do servidor de um deles.
            if matches!(o.kind, Kind::Null) && o.at.with(|p| p.path == PIPES) {
                return Ok(Target::Pipe(own_name(&name.to_lowercase(), sys)));
            }
            if matches!(o.kind, Kind::Pipe(_)) && name.is_empty() {
                return self.pipe_name(&o).map(Target::Pipe).ok_or(status::OBJECT_NAME_NOT_FOUND);
            }
            if !matches!(o.kind, Kind::Directory(_)) {
                return Err(status::NOT_A_DIRECTORY);
            }
            base = o.at.with(|p| p.path.clone());
            if name.starts_with('\\') {
                return Err(status::OBJECT_NAME_INVALID);
            }
            (base.as_str(), name)
        } else {
            if let Some(rest) = name.strip_prefix(DEVICE)
                && (rest.is_empty() || rest.starts_with('\\'))
            {
                return Ok(Target::Network);
            }
            let device = match name.strip_prefix(r"\Device\NamedPipe\") {
                Some(rest) => {
                    pipes = alloc::format!("pipe\\{rest}");
                    &pipes
                }
                None => name.strip_prefix(r"\??\").ok_or(status::OBJECT_PATH_NOT_FOUND)?,
            };
            for (n, kind, read, write) in [
                ("NUL", Kind::Null, true, true),
                ("CONOUT$", Kind::Console, false, true),
                ("CONIN$", Kind::Console, true, false),
            ] {
                if device.eq_ignore_ascii_case(n) {
                    return Ok(Target::Device(kind, read, write));
                }
            }
            if let Some((folder, name)) = device.split_once('\\')
                && folder.eq_ignore_ascii_case("pipe")
            {
                return Ok(if name.is_empty() {
                    Target::Pipes
                } else {
                    Target::Pipe(own_name(&name.to_lowercase(), sys))
                });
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
        self.table.with(|t| t.room())?;
        sys.memory().write(out, &[0; 8]).map_err(code)?;
        let inherit = read_u64(sys.memory(), object.wrapping_add(24))? as u32 & ntabi::OBJ_INHERIT != 0;
        let (reads, writes) = (access & READ != 0, access & (WRITE | APPEND) != 0);
        let at = Position {
            append: writes && access & WRITE == 0,
            delete: options & DELETE_ON_CLOSE != 0,
            overlapped: options & SYNCHRONOUS == 0,
            ..Position::default()
        };

        let special = match self.target(object, sys)? {
            Target::Path(p, slash) => Err((p, slash)),
            Target::Device(kind, r, w) => Ok(Open::new(kind, r && reads, w && writes, at_device(&at))),
            Target::Pipes => Ok(Open::new(Kind::Null, false, false, Position { path: PIPES.into(), ..at_device(&at) })),
            Target::Network => {
                Ok(Open::new(Kind::Null, true, true, Position { path: DEVICE.into(), ..at_device(&at) }))
            }
            Target::Pipe(name) => Ok(self.connect(&name, reads, writes, at_device(&at), sys)?),
        };
        let (path, slash) = match special {
            Err(p) => p,
            Ok(open) => {
                let h = self.table.with(|t| t.insert(Item::File(open), inherit));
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
        let directory = folder || found.is_some_and(|i| i.directory);
        if at.delete && found.is_some() {
            files.can_change(&path).map_err(status_of)?;
        }
        let id = files
            .open(
                &path,
                OpenOptions {
                    create: create && !folder,
                    exclusive: exclusive && !folder,
                    truncate,
                    write: writes && !directory,
                },
            )
            .map_err(status_of)?;
        let kind = if directory { Kind::Directory(id) } else { Kind::File(id) };
        let open = Open::new(kind, reads, writes, Position { path, ..at });
        let h = self.table.with(|t| t.insert(Item::File(open), inherit));
        let action = match (found.is_some(), truncate) {
            (false, _) => 2,
            (true, true) => 3,
            (true, false) => 1,
        };
        finish_io(iosb, action, sys)?;
        sys.memory().write(out, &h.to_le_bytes()).map_err(code)
    }

    /// `FlushFileBuffers`. Em um cano, espera que o outro lado leia tudo.
    pub fn flush(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let open = self.file(a.0.r10)?;
        match &open.kind {
            Kind::File(_) | Kind::Directory(_) => sys.files().sync().map_err(status_of)?,
            Kind::Pipe(e) => {
                let full = |e: &abi::io::Ends| e.output.as_ref().is_some_and(|c| c.available().0 > 0 && c.has_reader());
                if e.with(|e| full(e)) {
                    return Ok(Outcome::Wait { until: None, input: false, shared: true });
                }
            }
            _ => {}
        }
        finish_io(a.0.rdx, 0, sys)?;
        Ok(Outcome::Return(status::SUCCESS.into()))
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

    pub fn query_file(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let class = a.stack(0, sys)? as u32;
        let open = self.file(a.0.r10)?;
        let about = match (class, &open.kind) {
            (info::PIPE | info::PIPE_LOCAL, Kind::Pipe(_) | Kind::Local(_)) => Some(self.pipe_info(&open, class)),
            (info::ACCESS, _) => {
                let bits = |on, bits: u32| if on { bits } else { 0 };
                let access = bits(open.read, GENERIC_READ) | bits(open.write, GENERIC_WRITE);
                Some(access.to_le_bytes().to_vec())
            }
            (info::MODE, _) => {
                let mode = if open.at.with(|p| p.overlapped) { 0 } else { NONALERT };
                Some(mode.to_le_bytes().to_vec())
            }
            (info::NAME, Kind::Pipe(_)) => Some(name_info(&open.at.with(|p| p.path.clone()))),
            _ => None,
        };
        if let Some(b) = about {
            let n = b.len().min(a.0.r9 as u32 as usize);
            sys.memory().write(a.0.r8, &b[..n]).map_err(code)?;
            return finish_io(a.0.rdx, n as u32, sys);
        }
        let (Kind::File(id) | Kind::Directory(id)) = open.kind else { return Err(status::INVALID_DEVICE_REQUEST) };
        let i = sys.files().info(id).map_err(status_of)?;
        let (offset, delete, path) = open.at.with(|p| (p.offset, p.delete, p.path.clone()));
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
                put(&mut b, 16, 1 | u64::from(delete) << 32 | u64::from(i.directory) << 40);
                b.truncate(24);
            }
            info::INTERNAL => {
                put(&mut b, 0, i.id);
                b.truncate(8);
            }
            info::POSITION => {
                put(&mut b, 0, offset);
                b.truncate(8);
            }
            info::NETWORK_OPEN => b = network_info(&i).to_vec(),
            info::ATTRIBUTE_TAG => {
                put(&mut b, 0, attributes(&i).into());
                b.truncate(8);
            }
            info::NAME => {
                b = name_info(&path);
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
        let open = self.file(a.0.r10)?;
        let need = match class {
            info::COMPLETION => 16,
            info::BASIC => 40,
            info::RENAME | info::RENAME_EX => 20,
            info::DISPOSITION => 1,
            info::DISPOSITION_EX | info::COMPLETION_MODE => 4,
            _ => 8,
        };
        let mut b = [0u8; 40];
        if len < need {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        sys.memory().read(at, &mut b[..need]).map_err(code)?;
        let word = |o: usize| u64::from_le_bytes(*b[o..].first_chunk().unwrap());
        match class {
            info::COMPLETION => {
                let port = self.object(word(0), sys)?;
                self.world.with(|w| match w.get(port)? {
                    Object::Port(_) => Ok(()),
                    _ => Err(status::OBJECT_TYPE_MISMATCH),
                })?;
                // Uma porta por arquivo, para sempre.
                if !open.at.with(|p| p.port.is_none() && p.port.replace((port, word(8))).is_none()) {
                    return Err(status::INVALID_PARAMETER);
                }
                return finish_io(a.0.rdx, 0, sys);
            }
            info::COMPLETION_MODE => {
                open.at.with(|p| p.quiet = b[0] & 1 != 0);
                return finish_io(a.0.rdx, 0, sys);
            }
            info::PIPE => {
                self.set_pipe(&open, word(0) as u32 != 0, word(0) >> 32 != 0)?;
                return finish_io(a.0.rdx, 0, sys);
            }
            _ => {}
        }
        let (Kind::File(id) | Kind::Directory(id)) = open.kind else { return Err(status::INVALID_DEVICE_REQUEST) };
        match class {
            info::BASIC => {
                let path = open.at.with(|p| p.path.clone());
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
                let from = open.at.with(|p| p.path.clone());
                let to = if word(8) == 0 && !name.starts_with('\\') {
                    // Nome simples: continua na mesma pasta.
                    let dir = path::split(&from).map_or("/", |p| p.0);
                    path::join(dir, &name.replace('\\', "/"))
                } else {
                    match self.target_name(word(8), &name, sys)? {
                        Target::Path(p, _) => p,
                        _ => return Err(status::OBJECT_NAME_INVALID),
                    }
                };
                self.owns(id, &from, sys)?;
                sys.files().rename(&from, &to, replace).map_err(|e| match e {
                    FsError::NotFound | FsError::NotDirectory => status::OBJECT_PATH_NOT_FOUND,
                    FsError::IsDirectory => status::ACCESS_DENIED,
                    e => status_of(e),
                })?;
                open.at.with(|p| p.path = to);
            }
            info::DISPOSITION | info::DISPOSITION_EX => {
                let delete = b[0] & 1 != 0;
                if delete && let Kind::Directory(id) = open.kind {
                    if open.at.with(|p| p.path == "/") {
                        return Err(status::ACCESS_DENIED);
                    }
                    if sys.files().next_entry(id, &mut 0).map_err(status_of)?.is_some() {
                        return Err(status::DIRECTORY_NOT_EMPTY);
                    }
                }
                if delete {
                    let path = open.at.with(|p| p.path.clone());
                    self.owns(id, &path, sys)?;
                }
                open.at.with(|p| p.delete = delete);
            }
            info::POSITION => {
                if word(0) > i64::MAX as u64 {
                    return Err(status::INVALID_PARAMETER);
                }
                open.at.with(|p| p.offset = word(0));
            }
            info::ALLOCATION => {} // só reserva espaço adiantado
            info::END_OF_FILE => {
                if !open.write || open.at.with(|p| p.append) {
                    return Err(status::ACCESS_DENIED);
                }
                sys.files().set_len(id, word(0)).map_err(status_of)?;
            }
            _ => return Err(status::INVALID_INFO_CLASS),
        }
        finish_io(a.0.rdx, 0, sys)
    }

    /// O programa pode apagar o arquivo `id`, ou mudar seu nome, pelo caminho com que ele
    /// foi aberto? Um handle herdado de outra sandbox tem um caminho que não vale aqui.
    fn owns(&self, id: FileId, path: &str, sys: &mut dyn Services) -> Res {
        let files = sys.files();
        files.can_change(path).map_err(|e| match e {
            FsError::NotFound | FsError::NotDirectory => status::ACCESS_DENIED,
            e => status_of(e),
        })?;
        let same = files.info(id).is_ok_and(|a| files.stat(path).is_ok_and(|b| a.id == b.id));
        if same { Ok(()) } else { Err(status::ACCESS_DENIED) }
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
        let open = self.file(a.0.r10)?;
        let Kind::Directory(id) = open.kind else { return Err(status::INVALID_PARAMETER) };
        let pattern = if pattern == 0 { None } else { Some(unicode(pattern, sys)?) };
        // A posição fica fora do arquivo durante a leitura, que pode esperar o disco.
        let mut o = open.at.with(|p| Position {
            offset: p.offset,
            path: p.path.clone(),
            pattern: p.pattern.take(),
            ..Position::default()
        });
        let first = o.pattern.is_none();
        if first || restart && pattern.is_some() {
            o.pattern = Some(pattern.unwrap_or_default());
        }
        if restart {
            o.offset = 0;
        }
        let filter = o.pattern.clone().unwrap_or_default();
        open.at.with(|p| p.pattern.clone_from(&o.pattern));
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
        open.at.with(|p| p.offset = o.offset);
        if out.is_empty() {
            return Err(if first { status::NO_SUCH_FILE } else { status::NO_MORE_FILES });
        }
        sys.memory().write(buffer, &out).map_err(code)?;
        finish_io(iosb, out.len() as u32, sys)
    }

    pub fn volume(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let class = a.stack(0, sys)? as u32;
        let open = self.file(a.0.r10)?;
        let mut b = alloc::vec![0u8; 24];
        match class {
            info::FS_DEVICE => {
                let device: u32 = match open.kind {
                    Kind::Console => 0x50,
                    Kind::Null | Kind::Zero | Kind::Random => 0x15,
                    Kind::Pipe(_) | Kind::Local(_) | Kind::Socket(_) => 0x11,
                    _ => 7,
                };
                // FILE_READ_ONLY_DEVICE distingue os dois lados do console.
                let input = open.is_console() && open.read && !open.write;
                put(&mut b, 0, u64::from(device) | u64::from(input) << 33);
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

/// Nome de um objeto ou cano dentro da sandbox: programas de sandboxes diferentes não veem
/// os objetos uns dos outros. Um nome dado por um programa nunca contém o zero.
fn own_name(name: &str, sys: &dyn Services) -> String {
    if name.is_empty() { String::new() } else { alloc::format!("\0{}\0{name}", sys.life().sandbox) }
}

/// Tamanho do nome em bytes e o nome.
fn name_info(path: &str) -> Vec<u8> {
    let name: Vec<u8> = path.replace('/', "\\").encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut b = (name.len() as u32).to_le_bytes().to_vec();
    b.extend(name);
    b
}

fn at_device(at: &Position) -> Position {
    Position { overlapped: at.overlapped, ..Position::default() }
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
