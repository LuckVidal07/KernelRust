//! Descritores e caminhos. A raiz `/` é o disco de dados, mais alguns dispositivos
//! em `/dev`. FAT não guarda donos, permissões nem atalhos: tudo pertence ao usuário
//! 0, e criar atalhos é recusado.

use crate::events::{PIPE_BUF, Ready, ready};
use crate::local;
use crate::locks;
use crate::memory::{self, Shm, shm};
use crate::syscall::Errno::{self, *};
use crate::syscall::{CHUNK, NS, Res, console_stat, read_words};
use abi::fs::{DirEntry, FsError, Info, OpenOptions, path};
use abi::io::{self, Kind, Open, Peek, Position};
use abi::section::Section;
use abi::{Common, Memory, Services};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::Cell;

pub const MAX_FDS: usize = 256;
const MAX_PATH: usize = 4096;
/// Maior trecho de arquivo copiado por vez.
const FILE_CHUNK: u64 = 64 * 1024;
const AT_FDCWD: i32 = -100;

const O_CREAT: u32 = 0o100;
const O_EXCL: u32 = 0o200;
const O_TRUNC: u32 = 0o1000;
const O_APPEND: u32 = 0o2000;
const O_DIRECTORY: u32 = 0o200_000;
const O_CLOEXEC: u32 = 0o2_000_000;
const O_NONBLOCK: u32 = 0o4000;
const O_PATH: u32 = 0o10_000_000;
const O_TMPFILE: u32 = 0o20_000_000;

impl From<FsError> for Errno {
    fn from(e: FsError) -> Self {
        match e {
            FsError::NotFound | FsError::NoVolume => Noent,
            FsError::Exists => Exist,
            FsError::NotDirectory => Notdir,
            FsError::IsDirectory => Isdir,
            FsError::NotEmpty => Notempty,
            FsError::NoSpace => Nospc,
            FsError::InvalidName => Inval,
            FsError::Busy => Busy,
            FsError::Denied => Acces,
            FsError::TooLarge => Fbig,
            FsError::Io | FsError::Corrupt => Io,
        }
    }
}

#[derive(Clone)]
struct Fd {
    open: Arc<Open>,
    cloexec: bool,
}

/// Como `fcntl` descreve o modo de abertura.
fn flags_of(o: &Open) -> u32 {
    let mode = match (o.read, o.write) {
        (true, true) => 2,
        (false, true) => 1,
        (true, false) => 0,
        (false, false) => O_PATH,
    };
    let kind = if let Kind::Directory(_) = o.kind { O_DIRECTORY } else { 0 };
    let (append, nonblocking) = o.at.with(|p| (p.append, p.nonblocking));
    mode | kind | if append { O_APPEND } else { 0 } | if nonblocking { O_NONBLOCK } else { 0 }
}

pub struct Table {
    fds: Vec<Option<Fd>>,
    pub cwd: String,
    /// Hora em que algum relógio consultado pela chamada atual vai mudar a resposta.
    pub alarm: Cell<Option<u64>>,
    /// Dono das travas de `fcntl`, conhecido quando ele cria a primeira.
    pub pid: u32,
}

/// Onde uma leitura ou escrita acontece.
#[derive(Clone, Copy)]
pub enum At {
    Current,
    Offset(u64),
}

fn device(path: &str) -> Option<Kind> {
    Some(match path {
        "/dev/tty" | "/dev/console" | "/dev/stdin" | "/dev/stdout" | "/dev/stderr" => Kind::Console,
        "/dev/null" => Kind::Null,
        "/dev/zero" => Kind::Zero,
        "/dev/random" | "/dev/urandom" => Kind::Random,
        _ => return None,
    })
}

fn stat(info: &Info) -> [u8; 144] {
    let mut st = [0u8; 144];
    let mode: u32 = if info.directory { 0o40755 } else { 0o100_755 };
    let mut put = |o: usize, v: u64| st[o..o + 8].copy_from_slice(&v.to_le_bytes());
    put(0, 0x801); // st_dev
    put(8, info.id + 1);
    put(16, if info.directory { 2 } else { 1 });
    put(24, mode.into());
    put(48, info.size);
    put(56, FILE_CHUNK);
    put(64, info.size.div_ceil(512));
    for o in [72, 88, 104] {
        put(o, info.modified);
    }
    st
}

/// `stat` do que está no disco, que pode ser o nome de um soquete.
fn stat_name(info: &Info, sys: &mut dyn Common) -> [u8; 144] {
    let mut st = stat(info);
    if local::is_name(info, sys) {
        st[24..28].copy_from_slice(&0o140_755u32.to_le_bytes());
    }
    st
}

/// `stat` do que só existe na memória, em um dispositivo à parte.
fn memory_stat(section: Option<&Section>) -> [u8; 144] {
    let (id, size) = section.map_or((0, 0), |s| (s.id, s.size()));
    let mut st = stat(&Info { size, directory: section.is_none(), modified: 0, id });
    st[..8].copy_from_slice(&0x18u64.to_le_bytes());
    st
}

/// Número de um arquivo para as travas. O de memória não coincide com nenhum do disco.
pub fn number(o: &Open, sys: &mut dyn Common) -> Result<u64, Errno> {
    match &o.kind {
        Kind::File(id) | Kind::Directory(id) => Ok(sys.files().info(*id)?.id),
        Kind::Memory(s) => Ok(1 << 63 | s.id),
        _ => Err(Inval),
    }
}

pub fn read_path(mem: &mut dyn Memory, addr: u64) -> Result<String, Errno> {
    let mut out = Vec::new();
    loop {
        let mut b = [0];
        mem.read(addr.checked_add(out.len() as u64).ok_or(Fault)?, &mut b)?;
        if b[0] == 0 {
            break;
        }
        if out.len() == MAX_PATH {
            return Err(Nametoolong);
        }
        out.push(b[0]);
    }
    String::from_utf8(out).map_err(|_| Inval)
}

impl Table {
    /// Os três primeiros descritores são os dados.
    pub fn new(cwd: &str, streams: [Option<Arc<Open>>; 3]) -> Self {
        let fds = streams.into_iter().map(|s| s.map(|open| Fd { open, cloexec: false })).collect();
        Self { fds, cwd: String::from(cwd), alarm: Cell::default(), pid: 0 }
    }

    /// Cópia para um processo novo; com `exec`, sem os descritores marcados para fechar.
    pub fn inherit(&self, exec: bool) -> Self {
        let fds = self.fds.iter().map(|f| f.as_ref().filter(|f| !(exec && f.cloexec)).cloned()).collect();
        Self { fds, cwd: self.cwd.clone(), alarm: Cell::default(), pid: 0 }
    }

    /// Entrada, saída e saída de erros, para um programa da outra camada.
    pub fn streams(&self) -> [Option<Arc<Open>>; 3] {
        core::array::from_fn(|i| self.fds.get(i)?.as_ref().filter(|f| !f.cloexec).map(|f| f.open.clone()))
    }

    fn fd(&mut self, fd: u64) -> Result<&mut Fd, Errno> {
        // Descritores são `int`: só os 32 bits baixos contam.
        self.fds.get_mut(fd as u32 as usize).and_then(Option::as_mut).ok_or(Badf)
    }

    pub fn open(&self, fd: u64) -> Result<&Arc<Open>, Errno> {
        self.fds.get(fd as u32 as usize).and_then(Option::as_ref).map(|f| &f.open).ok_or(Badf)
    }

    pub fn check(&self, fd: u64) -> Result<(), Errno> {
        self.open(fd).map(|_| ())
    }

    pub fn is_console(&self, fd: u64) -> Result<bool, Errno> {
        Ok(self.open(fd)?.is_console())
    }

    /// Menor número livre a partir de `min`.
    fn free_slot(&mut self, min: usize) -> Result<usize, Errno> {
        let i = (min..self.fds.len()).find(|&i| self.fds[i].is_none()).unwrap_or(self.fds.len().max(min));
        if i >= MAX_FDS {
            return Err(Mfile);
        }
        if i >= self.fds.len() {
            self.fds.resize(i + 1, None);
        }
        Ok(i)
    }

    /// Cabe mais um descritor?
    pub fn check_room(&mut self) -> Result<(), Errno> {
        self.free_slot(0).map(|_| ())
    }

    fn install(&mut self, kind: Kind, flags: u32, path: String) -> Res {
        let fd = self.free_slot(0)?;
        let path_only = flags & O_PATH != 0;
        let (read, write) = (flags & 3 != 1 && !path_only, flags & 3 != 0 && !path_only);
        let at = Position {
            path,
            append: flags & O_APPEND != 0,
            nonblocking: flags & O_NONBLOCK != 0,
            ..Position::default()
        };
        self.fds[fd] = Some(Fd { open: Open::new(kind, read, write, at), cloexec: flags & O_CLOEXEC != 0 });
        Ok(fd as u64)
    }

    /// Instala um arquivo já aberto.
    pub fn add(&mut self, open: Arc<Open>, cloexec: bool) -> Res {
        let fd = self.free_slot(0)?;
        self.fds[fd] = Some(Fd { open, cloexec });
        Ok(fd as u64)
    }

    /// `pipe2`.
    pub fn pipe(&mut self, out: u64, flags: u64, sys: &mut dyn Services) -> Res {
        let flags = flags as u32;
        if flags & !(O_CLOEXEC | O_NONBLOCK) != 0 {
            return Err(Inval);
        }
        let ends = Open::pipe();
        ends.iter().for_each(|e| e.at.with(|p| p.nonblocking = flags & O_NONBLOCK != 0));
        self.two(ends, flags & O_CLOEXEC != 0, out, sys)
    }

    /// Instala as duas pontas de um cano e grava os números delas em `out`.
    pub fn two(&mut self, ends: [Arc<Open>; 2], cloexec: bool, out: u64, sys: &mut dyn Services) -> Res {
        // Confere antes de criar: os números não podem se perder.
        sys.memory().write(out, &[0; 8])?;
        let mut numbers = [0; 8];
        let a = self.free_slot(0)?;
        let b = self.free_slot(a + 1)?;
        for (i, (fd, open)) in [a, b].into_iter().zip(ends).enumerate() {
            self.fds[fd] = Some(Fd { open, cloexec });
            numbers[i * 4..][..4].copy_from_slice(&(fd as u32).to_le_bytes());
        }
        sys.memory().write(out, &numbers)?;
        Ok(0)
    }

    pub fn close(&mut self, fd: u64, sys: &mut dyn Common) -> Res {
        self.fd(fd)?;
        if let Some(f) = self.fds[fd as u32 as usize].take() {
            Self::release(f, self.pid, sys);
        }
        Ok(0)
    }

    fn release(f: Fd, pid: u32, sys: &mut dyn Common) {
        let mut waiting = false;
        if locks::any() {
            waiting = number(&f.open, sys).is_ok_and(|n| locks::closed(pid, n));
        }
        io::close(f.open, sys);
        if waiting {
            sys.notify();
        }
    }

    pub fn close_all(&mut self, sys: &mut dyn Common) {
        for f in self.fds.drain(..).flatten() {
            Self::release(f, self.pid, sys);
        }
    }

    /// `close_range`.
    pub fn close_range(&mut self, first: u64, last: u64, flags: u64, sys: &mut dyn Common) -> Res {
        const CLOEXEC: u64 = 4;
        let (first, last) = (first as u32, last as u32);
        if first > last || flags & !(CLOEXEC | 2) != 0 {
            return Err(Inval);
        }
        for fd in first as usize..self.fds.len().min((last as usize).saturating_add(1)) {
            match &mut self.fds[fd] {
                Some(f) if flags & CLOEXEC != 0 => f.cloexec = true,
                Some(_) => {
                    let _ = self.close(fd as u64, sys);
                }
                None => {}
            }
        }
        Ok(0)
    }

    pub fn dup(&mut self, fd: u64, min: u64, cloexec: bool) -> Res {
        let open = self.open(fd)?.clone();
        // Se não couber, a cópia some sem fechar nada: o original continua aberto.
        if min >= MAX_FDS as u64 {
            return Err(Inval);
        }
        let new = self.free_slot(min as usize)?;
        self.fds[new] = Some(Fd { open, cloexec });
        Ok(new as u64)
    }

    pub fn dup_to(&mut self, fd: u64, new: u64, cloexec: bool, sys: &mut dyn Common) -> Res {
        let open = self.open(fd)?.clone();
        let new = new as u32 as usize;
        if new >= MAX_FDS {
            return Err(Badf);
        }
        if new >= self.fds.len() {
            self.fds.resize(new + 1, None);
        }
        let _ = self.close(new as u64, sys);
        self.fds[new] = Some(Fd { open, cloexec });
        Ok(new as u64)
    }

    pub fn fcntl(&mut self, fd: u64, op: u64, arg: u64) -> Res {
        match op {
            0 | 1030 => self.dup(fd, arg, op == 1030),
            1 => Ok(self.fd(fd)?.cloexec.into()),
            2 => {
                self.fd(fd)?.cloexec = arg & 1 != 0;
                Ok(0)
            }
            3 => Ok(flags_of(self.open(fd)?).into()),
            4 => {
                self.open(fd)?.at.with(|p| {
                    p.append = arg as u32 & O_APPEND != 0;
                    p.nonblocking = arg as u32 & O_NONBLOCK != 0;
                });
                Ok(0)
            }
            _ => {
                self.check(fd)?;
                Err(Inval)
            }
        }
    }

    pub fn set_nonblocking(&mut self, fd: u64, on: bool) -> Res {
        self.open(fd)?.at.with(|p| p.nonblocking = on);
        Ok(0)
    }

    pub fn ready(&self, fd: u64, sys: &mut dyn Services) -> Result<Ready, Errno> {
        Ok(ready(self.open(fd)?, &self.alarm, 0, sys))
    }

    /// `ioctl(FIONREAD)`: quanto dá para ler sem esperar.
    pub fn available(&self, fd: u64, sys: &mut dyn Services) -> Result<u32, Errno> {
        let open = self.open(fd)?;
        if let Kind::Socket(s) = &open.kind {
            return Ok(sys.net().status(s.id).waiting as u32);
        }
        if let Kind::Local(l) = &open.kind {
            return local::available(l);
        }
        let ends = open.ends().ok_or(Notty)?;
        Ok(ends.input.map_or(0, |c| c.available().0 as u32))
    }

    // ---- caminhos ----

    /// Caminho de uma pasta aberta.
    fn folder(&self, fd: u64) -> Result<String, Errno> {
        let o = self.open(fd)?;
        if !matches!(o.kind, Kind::Directory(_)) {
            return Err(Notdir);
        }
        Ok(o.at.with(|p| p.path.clone()))
    }

    /// Caminho absoluto e se ele exige uma pasta (terminava em barra).
    fn resolve(&mut self, dir: u64, addr: u64, mem: &mut dyn Memory) -> Result<(String, bool), Errno> {
        let text = read_path(mem, addr)?;
        if text.is_empty() {
            return Err(Noent);
        }
        let base = if text.starts_with('/') || dir as i32 == AT_FDCWD { self.cwd.clone() } else { self.folder(dir)? };
        Ok((path::join(&base, &text), text.ends_with('/')))
    }

    pub fn path(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Result<String, Errno> {
        Ok(self.resolve(dir, addr, sys.memory())?.0)
    }

    pub fn open_at(&mut self, dir: u64, addr: u64, flags: u64, sys: &mut dyn Services) -> Res {
        let flags = flags as u32;
        let (path, slash) = self.resolve(dir, addr, sys.memory())?;
        if flags & O_TMPFILE != 0 {
            return Err(Opnotsupp);
        }
        if flags & 3 == 3 {
            return Err(Inval);
        }
        // Antes de tocar no disco, para não criar um arquivo que não caberá aqui.
        self.free_slot(0)?;
        let want_dir = flags & O_DIRECTORY != 0 || slash;
        if let Some(kind) = device(&path) {
            return if want_dir { Err(Notdir) } else { self.install(kind, flags, path) };
        }
        let create = flags & O_CREAT != 0;
        if create && want_dir {
            return Err(if slash { Isdir } else { Inval });
        }
        match shm(&path) {
            Some(Shm::Folder) if flags & 3 != 0 || create => return Err(Isdir),
            Some(Shm::Folder) => return Err(Acces), // não pode ser listada
            Some(Shm::File(name)) => {
                let section = memory::open(&name, create, flags & O_EXCL != 0, sys)?;
                if want_dir {
                    return Err(Notdir);
                }
                if flags & O_TRUNC != 0 {
                    section.resize(0);
                }
                return self.install(Kind::Memory(section), flags, path);
            }
            None => {}
        }
        let files = sys.files();
        if want_dir && !files.stat(&path)?.directory {
            return Err(Notdir);
        }
        let options = OpenOptions {
            create,
            exclusive: flags & O_EXCL != 0,
            truncate: flags & O_TRUNC != 0,
            write: flags & 3 != 0,
        };
        let id = files.open(&path, options)?;
        let info = files.info(id).map_err(Errno::from);
        let name = info.is_ok_and(|i| local::is_name(&i, sys));
        let result = info.and_then(|info| match info.directory {
            _ if name => Err(Nxio),
            true if flags & 3 != 0 || create => Err(Isdir),
            true => self.install(Kind::Directory(id), flags, path),
            false => self.install(Kind::File(id), flags, path),
        });
        if result.is_err() {
            sys.files().close(id);
        }
        result
    }

    pub fn stat_at(&mut self, dir: u64, addr: u64, out: u64, sys: &mut dyn Services) -> Res {
        let (path, slash) = self.resolve(dir, addr, sys.memory())?;
        let st = match (device(&path), shm(&path)) {
            (Some(_), _) => console_stat(),
            (_, Some(Shm::Folder)) => memory_stat(None),
            (_, Some(Shm::File(name))) => memory_stat(Some(&*memory::find(&name, sys)?)),
            _ => {
                let info = sys.files().stat(&path)?;
                if slash && !info.directory {
                    return Err(Notdir);
                }
                stat_name(&info, sys)
            }
        };
        sys.memory().write(out, &st)?;
        Ok(0)
    }

    pub fn fstat(&mut self, fd: u64, out: u64, sys: &mut dyn Services) -> Res {
        let st = match &self.open(fd)?.kind {
            Kind::File(id) | Kind::Directory(id) => {
                let info = sys.files().info(*id)?;
                stat_name(&info, sys)
            }
            Kind::Memory(s) => memory_stat(Some(s)),
            kind @ (Kind::Pipe(_) | Kind::Socket(_) | Kind::Local(_)) => {
                let mut st = console_stat();
                let mode: u32 = if !matches!(kind, Kind::Pipe(_)) { 0o140_600 } else { 0o10600 }; // soquete ou cano
                st[24..28].copy_from_slice(&mode.to_le_bytes());
                st[40..48].fill(0);
                st
            }
            _ => console_stat(),
        };
        sys.memory().write(out, &st)?;
        Ok(0)
    }

    /// Só confere se existe: `access`, `chmod`, `chown`.
    pub fn exists(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(dir, addr, sys)?;
        self.exists_path(&path, sys)
    }

    pub fn mkdir(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(dir, addr, sys)?;
        sys.files().create_dir(&path)?;
        Ok(0)
    }

    pub fn unlink(&mut self, dir: u64, addr: u64, folder: bool, sys: &mut dyn Services) -> Res {
        let path = self.path(dir, addr, sys)?;
        if device(&path).is_some() {
            return Err(Acces);
        }
        match shm(&path) {
            Some(Shm::File(name)) if folder => return memory::find(&name, sys).and(Err(Notdir)),
            Some(Shm::File(name)) => return memory::unlink(&name, sys),
            Some(Shm::Folder) => return Err(Busy),
            None => {}
        }
        if folder {
            sys.files().remove_dir(&path)?
        } else {
            sys.files().remove_file(&path, false)?
        }
        local::forget_erased(sys);
        Ok(0)
    }

    pub fn rename(&mut self, r: [u64; 4], flags: u64, sys: &mut dyn Services) -> Res {
        // Só RENAME_NOREPLACE.
        if flags & !1 != 0 {
            return Err(Inval);
        }
        let (from, to) = (self.path(r[0], r[1], sys)?, self.path(r[2], r[3], sys)?);
        match (shm(&from), shm(&to)) {
            (None, None) => {}
            (Some(Shm::File(from)), Some(Shm::File(to))) => return memory::rename(&from, &to, false, flags == 0, sys),
            _ => return Err(Xdev),
        }
        sys.files().rename(&from, &to, flags == 0).map_err(|e| match e {
            FsError::Busy if from != "/" => Inval, // para dentro de si mesma
            e => e.into(),
        })?;
        local::forget_erased(sys);
        Ok(0)
    }

    /// `link`: um segundo nome, que só existe em `/dev/shm`.
    pub fn link(&mut self, r: [u64; 4], sys: &mut dyn Services) -> Res {
        let (from, to) = (self.path(r[0], r[1], sys)?, self.path(r[2], r[3], sys)?);
        match (shm(&from), shm(&to)) {
            (Some(Shm::File(from)), Some(Shm::File(to))) => memory::rename(&from, &to, true, false, sys),
            _ => Err(Perm),
        }
    }

    /// `fallocate`. No disco, quem chama grava zeros por conta própria.
    pub fn allocate(&mut self, fd: u64, mode: u64, offset: u64, len: u64) -> Res {
        let o = self.open(fd)?;
        let Kind::Memory(s) = &o.kind else { return Err(Opnotsupp) };
        let end = offset.checked_add(len).filter(|&e| e <= i64::MAX as u64).ok_or(Fbig)?;
        match (o.write, mode, len) {
            (false, ..) => Err(Badf),
            (_, _, 0) => Err(Inval),
            (_, 0, _) => {
                if end > s.size() {
                    s.resize(end);
                }
                Ok(0)
            }
            _ => Err(Opnotsupp),
        }
    }

    pub fn truncate(&mut self, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(AT_FDCWD as u64, addr, sys)?;
        if let Some(Shm::File(name)) = shm(&path) {
            memory::find(&name, sys)?.resize(i64::try_from(len).map_err(|_| Inval)? as u64);
            return Ok(0);
        }
        let files = sys.files();
        let id = files.open(&path, OpenOptions { write: true, ..OpenOptions::default() })?;
        let result = files.set_len(id, len);
        files.close(id);
        result?;
        Ok(0)
    }

    pub fn ftruncate(&mut self, fd: u64, len: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        match &o.kind {
            _ if !o.write || len > i64::MAX as u64 => return Err(Inval),
            Kind::File(id) => sys.files().set_len(*id, len)?,
            Kind::Memory(s) => s.resize(len),
            _ => return Err(Inval),
        }
        Ok(0)
    }

    /// O único atalho que existe é o do próprio programa.
    pub fn readlink(&mut self, dir: u64, addr: u64, out: u64, len: u64, exe: &str, sys: &mut dyn Services) -> Res {
        if self.path(dir, addr, sys)? == "/proc/self/exe" {
            let n = exe.len().min(len as usize);
            sys.memory().write(out, &exe.as_bytes()[..n])?;
            return Ok(n as u64);
        }
        self.exists(dir, addr, sys).and(Err(Inval)) // existe, mas não é atalho
    }

    /// `times` aponta para acesso e modificação; `unit` é a fração de segundo de cada
    /// formato. FAT só guarda a modificação, com precisão de dois segundos.
    pub fn set_times(&mut self, dir: u64, addr: u64, times: u64, unit: u64, sys: &mut dyn Services) -> Res {
        const NOW: u64 = 0x3fff_ffff;
        const OMIT: u64 = 0x3fff_fffe;
        let path = if addr == 0 { self.open(dir)?.at.with(|p| p.path.clone()) } else { self.path(dir, addr, sys)? };
        let now = sys.boot_time() + sys.uptime_ns() / NS;
        let when = if times == 0 {
            now
        } else {
            match read_words(sys.memory(), times.wrapping_add(16))? {
                [_, NOW] if unit == NS => now,
                [_, OMIT] if unit == NS => return self.exists_path(&path, sys),
                [s, f] if f < unit => s,
                _ => return Err(Inval),
            }
        };
        if shm(&path).is_some() {
            return self.exists_path(&path, sys);
        }
        if device(&path).is_none() {
            sys.files().set_modified(&path, when)?;
        }
        Ok(0)
    }

    fn exists_path(&self, path: &str, sys: &mut dyn Services) -> Res {
        match shm(path) {
            Some(Shm::File(name)) => _ = memory::find(&name, sys)?,
            None if device(path).is_none() => _ = sys.files().stat(path)?,
            _ => {}
        }
        Ok(0)
    }

    pub fn chdir(&mut self, addr: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(AT_FDCWD as u64, addr, sys)?;
        if !sys.files().stat(&path)?.directory {
            return Err(Notdir);
        }
        self.cwd = path;
        Ok(0)
    }

    pub fn fchdir(&mut self, fd: u64) -> Res {
        self.cwd = self.folder(fd)?;
        Ok(0)
    }

    pub fn getcwd(&self, addr: u64, len: u64, mem: &mut dyn Memory) -> Res {
        let n = self.cwd.len() as u64 + 1;
        if len < n {
            return Err(Range);
        }
        mem.write(addr, self.cwd.as_bytes())?;
        mem.write(addr + n - 1, &[0])?;
        Ok(n)
    }

    // ---- dados ----

    pub fn read(&mut self, fd: u64, addr: u64, len: u64, at: At, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        if !o.read {
            return Err(Badf);
        }
        if let (
            At::Offset(_),
            Kind::Console
            | Kind::Null
            | Kind::Zero
            | Kind::Random
            | Kind::Pipe(_)
            | Kind::Counter(_)
            | Kind::Socket(_)
            | Kind::Local(_),
        ) = (at, &o.kind)
        {
            return Err(Spipe);
        }
        if len == 0 {
            return Ok(0);
        }
        match &o.kind {
            Kind::Directory(_) => Err(Isdir),
            Kind::Null => Ok(0),
            Kind::Counter(_) => self.read_counter(o, addr, len, sys),
            // Os soquetes são lidos em `sockets` e `local`.
            Kind::Watch(_) | Kind::Socket(_) | Kind::Local(_) => Err(Inval),
            Kind::File(_) | Kind::Memory(_) => {
                let mut pos = match at {
                    At::Current => o.at.with(|p| p.offset),
                    At::Offset(p) => p,
                };
                let mut buf = alloc::vec![0; len.min(FILE_CHUNK) as usize];
                let (mut done, mut result) = (0, Ok(()));
                while done < len {
                    let want = (len - done).min(FILE_CHUNK) as usize;
                    let step = match &o.kind {
                        Kind::File(id) => sys.files().read_at(*id, pos, &mut buf[..want]),
                        Kind::Memory(s) => s.read(pos, &mut buf[..want]),
                        _ => Ok(0),
                    };
                    let step = step.map_err(Errno::from);
                    let step = step.and_then(|n| Ok(sys.memory().write(addr + done, &buf[..n]).map(|_| n)?));
                    match step {
                        Ok(n) => {
                            done += n as u64;
                            pos += n as u64;
                            if n < want {
                                break;
                            }
                        }
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    }
                }
                if let At::Current = at {
                    o.at.with(|p| p.offset = pos);
                }
                if done > 0 { Ok(done) } else { result.map(|_| 0) }
            }
            Kind::Console => {
                let mut small = [0; CHUNK];
                let n = sys.console_read(&mut small[..len.min(CHUNK as u64) as usize]).ok_or(Pending)?;
                sys.memory().write(addr, &small[..n])?;
                Ok(n as u64)
            }
            Kind::Zero | Kind::Random => {
                let len = len.min(FILE_CHUNK);
                let mut small = [0; CHUNK];
                for done in (0..len).step_by(CHUNK) {
                    let part = &mut small[..(len - done).min(CHUNK as u64) as usize];
                    if let Kind::Random = o.kind
                        && !sys.random(part)
                    {
                        return Err(Io);
                    }
                    sys.memory().write(addr.wrapping_add(done), part)?;
                }
                Ok(len)
            }
            Kind::Pipe(_) => {
                let input = o.ends().and_then(|e| e.input).ok_or(Badf)?;
                let len = len.min(FILE_CHUNK);
                // Entre olhar e retirar, ninguém mais pode ler do cano.
                sys.memory().prepare(addr, len);
                let mut buf = alloc::vec![0; len as usize];
                match input.peek(&mut buf) {
                    Peek::Data { len, .. } => {
                        sys.memory().write(addr, &buf[..len])?;
                        input.consume(len).into_iter().for_each(|f| io::close(f, sys));
                        sys.notify();
                        Ok(len as u64)
                    }
                    Peek::Closed => Ok(0),
                    Peek::Empty if o.at.with(|p| p.nonblocking) => Err(Again),
                    Peek::Empty => Err(Blocked),
                }
            }
        }
    }

    /// `before` é o que uma escrita interrompida pela espera já tinha entregado.
    pub fn write(&mut self, fd: u64, addr: u64, len: u64, at: At, before: &mut u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        if !o.write {
            return Err(Badf);
        }
        if let (
            At::Offset(_),
            Kind::Console
            | Kind::Null
            | Kind::Zero
            | Kind::Random
            | Kind::Pipe(_)
            | Kind::Counter(_)
            | Kind::Socket(_)
            | Kind::Local(_),
        ) = (at, &o.kind)
        {
            return Err(Spipe);
        }
        match o.kind {
            Kind::Pipe(_) => return Self::write_pipe(o, addr, len, before, sys),
            Kind::Counter(_) => return Self::write_counter(o, addr, len, sys),
            Kind::Watch(_) | Kind::Socket(_) | Kind::Local(_) => return Err(Inval),
            _ => {}
        }
        let mut pos = match at {
            At::Current => 0,
            At::Offset(p) => p,
        };
        let chunk = if let Kind::File(_) | Kind::Memory(_) = o.kind { FILE_CHUNK } else { CHUNK as u64 };
        let mut buf = alloc::vec![0; len.min(chunk) as usize];
        let (mut done, mut result) = (0, Ok(()));
        while done < len {
            let part = &mut buf[..(len - done).min(chunk) as usize];
            let mut step = || -> Result<(), Errno> {
                sys.memory().read(addr.checked_add(done).ok_or(Fault)?, part)?;
                match &o.kind {
                    Kind::File(_) | Kind::Memory(_) => {
                        if let At::Current = at {
                            // Outros processos podem escrever pela mesma abertura.
                            let end = match &o.kind {
                                _ if !o.at.with(|p| p.append) => None,
                                Kind::File(id) => Some(sys.files().info(*id)?.size),
                                Kind::Memory(s) => Some(s.size()),
                                _ => None,
                            };
                            pos = o.at.with(|p| {
                                let start = end.unwrap_or(p.offset);
                                p.offset = start.saturating_add(part.len() as u64);
                                start
                            });
                        }
                        match &o.kind {
                            Kind::File(id) => sys.files().write_at(*id, pos, part)?,
                            Kind::Memory(s) => s.write(pos, part)?,
                            _ => {}
                        }
                        pos += part.len() as u64;
                    }
                    Kind::Console => sys.console_write(part),
                    _ => {}
                }
                Ok(())
            };
            result = step();
            if result.is_err() {
                if let (Kind::File(_) | Kind::Memory(_), At::Current) = (&o.kind, at) {
                    o.at.with(|p| p.offset = p.offset.min(pos));
                }
                break;
            }
            done += part.len() as u64;
        }
        if done > 0 { Ok(done) } else { result.map(|_| 0) }
    }

    fn write_pipe(o: &Open, addr: u64, len: u64, done: &mut u64, sys: &mut dyn Services) -> Res {
        let output = o.ends().and_then(|e| e.output).ok_or(Badf)?;
        let nonblocking = o.at.with(|p| p.nonblocking);
        let mut buf = alloc::vec![0; (len - *done).min(FILE_CHUNK) as usize];
        while *done < len {
            sys.memory().prepare(addr.saturating_add(*done), (len - *done).min(FILE_CHUNK));
            if !output.has_reader() {
                return if *done > 0 { Ok(*done) } else { Err(Pipe) };
            }
            let room = output.room();
            // As escritas pequenas de vários processos não se misturam.
            if room == 0 || len <= PIPE_BUF as u64 && (room as u64) < len {
                return match (nonblocking, *done) {
                    (true, 0) => Err(Again),
                    (true, n) => Ok(n),
                    (false, _) => Err(Blocked),
                };
            }
            let part = &mut buf[..((len - *done) as usize).min(room).min(FILE_CHUNK as usize)];
            if let Err(e) = sys.memory().read(addr.checked_add(*done).ok_or(Fault)?, part) {
                return if *done > 0 { Ok(*done) } else { Err(e.into()) };
            }
            *done += output.write(part, true, true).unwrap_or(0) as u64;
            sys.notify();
        }
        Ok(len)
    }

    pub fn seek(&mut self, fd: u64, offset: u64, whence: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        let base = match (&o.kind, whence) {
            (
                Kind::Console | Kind::Pipe(_) | Kind::Counter(_) | Kind::Watch(_) | Kind::Socket(_) | Kind::Local(_),
                _,
            ) => {
                return Err(Spipe);
            }
            (Kind::File(_) | Kind::Directory(_) | Kind::Memory(_), 0) => 0,
            (Kind::File(_) | Kind::Directory(_) | Kind::Memory(_), 1) => o.at.with(|p| p.offset),
            (Kind::File(id), 2) => sys.files().info(*id)?.size,
            (Kind::Memory(s), 2) => s.size(),
            (Kind::Null | Kind::Zero | Kind::Random, _) => return Ok(0),
            _ => return Err(Inval),
        };
        let to = base.checked_add_signed(offset as i64).filter(|&p| p <= i64::MAX as u64).ok_or(Inval)?;
        o.at.with(|p| p.offset = to);
        Ok(to)
    }

    pub fn list(&mut self, fd: u64, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        let Kind::Directory(id) = o.kind else { return Err(Notdir) };
        let mut position = o.at.with(|p| p.offset);
        let mut out: Vec<u8> = Vec::new();
        let room = len.min(FILE_CHUNK) as usize;
        loop {
            // As duas primeiras posições são `.` e `..`, que o disco não mostra.
            let (entry, next) = match position {
                p @ 0..2 => {
                    let name = String::from(if p == 0 { "." } else { ".." });
                    (DirEntry { name, info: Info { directory: true, ..Info::default() } }, p + 1)
                }
                p => {
                    let mut at = p - 2;
                    let Some(e) = sys.files().next_entry(id, &mut at)? else { break };
                    (e, at + 2)
                }
            };
            let size = (19 + entry.name.len() + 1).next_multiple_of(8);
            if out.len() + size > room {
                if out.is_empty() {
                    return Err(Inval);
                }
                break;
            }
            let start = out.len();
            out.extend((entry.info.id + 1).to_le_bytes());
            out.extend(next.to_le_bytes());
            out.extend((size as u16).to_le_bytes());
            out.push(match () {
                _ if entry.info.directory => 4,
                _ if local::is_name(&entry.info, sys) => 12,
                _ => 8,
            });
            out.extend(entry.name.as_bytes());
            out.resize(start + size, 0);
            position = next;
        }
        o.at.with(|p| p.offset = position);
        sys.memory().write(addr, &out)?;
        Ok(out.len() as u64)
    }

    pub fn statfs(&mut self, out: u64, sys: &mut dyn Services) -> Res {
        const BLOCK: u64 = 1024;
        let (total, free) = sys.files().space()?;
        let mut b = [0u8; 120];
        for (i, v) in [0x4d44, BLOCK, total / BLOCK, free / BLOCK, free / BLOCK, 0, 0, 0, 255, BLOCK].iter().enumerate()
        {
            b[i * 8..][..8].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(out, &b)?;
        Ok(0)
    }
}
