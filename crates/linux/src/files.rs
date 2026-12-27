//! Descritores e caminhos. A raiz `/` é o disco de dados, mais alguns dispositivos
//! em `/dev`. FAT não guarda donos, permissões nem atalhos: tudo pertence ao usuário
//! 0, e criar atalhos é recusado.

use crate::syscall::Errno::{self, *};
use crate::syscall::{CHUNK, NS, Res, console_stat, read_words};
use abi::fs::{DirEntry, FileId, Files, FsError, Info, OpenOptions, path};
use abi::{Memory, Services};
use alloc::string::String;
use alloc::vec::Vec;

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
            FsError::TooLarge => Fbig,
            FsError::Io | FsError::Corrupt => Io,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Console,
    Null,
    Zero,
    Random,
    File(FileId),
    Directory(FileId),
}

/// Abertura de um arquivo, que `dup` compartilha entre descritores.
struct Open {
    kind: Kind,
    flags: u32,
    offset: u64,
    path: String,
    refs: u32,
}

impl Open {
    fn readable(&self) -> bool {
        self.flags & 3 != 1 && self.flags & O_PATH == 0
    }
    fn writable(&self) -> bool {
        self.flags & 3 != 0 && self.flags & O_PATH == 0
    }
}

#[derive(Clone, Copy)]
struct Fd {
    open: usize,
    cloexec: bool,
}

pub struct Table {
    fds: Vec<Option<Fd>>,
    opens: Vec<Option<Open>>,
    cwd: String,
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
    pub fn new(cwd: &str) -> Self {
        let console = Open { kind: Kind::Console, flags: 2, offset: 0, path: String::new(), refs: 3 };
        Self {
            fds: alloc::vec![Some(Fd { open: 0, cloexec: false }); 3],
            opens: alloc::vec![Some(console)],
            cwd: String::from(cwd),
        }
    }

    fn fd(&mut self, fd: u64) -> Result<&mut Fd, Errno> {
        // Descritores são `int`: só os 32 bits baixos contam.
        self.fds.get_mut(fd as u32 as usize).and_then(Option::as_mut).ok_or(Badf)
    }

    fn open(&mut self, fd: u64) -> Result<&mut Open, Errno> {
        let i = self.fd(fd)?.open;
        self.opens[i].as_mut().ok_or(Badf)
    }

    pub fn check(&mut self, fd: u64) -> Result<(), Errno> {
        self.fd(fd).map(|_| ())
    }

    pub fn is_console(&mut self, fd: u64) -> Result<bool, Errno> {
        Ok(self.open(fd)?.kind == Kind::Console)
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

    fn install(&mut self, kind: Kind, flags: u32, path: String) -> Res {
        let fd = self.free_slot(0)?;
        let open = self.opens.iter().position(Option::is_none).unwrap_or_else(|| {
            self.opens.push(None);
            self.opens.len() - 1
        });
        self.opens[open] = Some(Open { kind, flags: flags & !O_CLOEXEC, offset: 0, path, refs: 1 });
        self.fds[fd] = Some(Fd { open, cloexec: flags & O_CLOEXEC != 0 });
        Ok(fd as u64)
    }

    pub fn close(&mut self, fd: u64, files: &mut dyn Files) -> Res {
        let i = self.fd(fd)?.open;
        self.fds[fd as u32 as usize] = None;
        let open = self.opens[i].as_mut().ok_or(Badf)?;
        open.refs -= 1;
        if open.refs == 0 {
            if let Kind::File(id) | Kind::Directory(id) = open.kind {
                files.close(id);
            }
            self.opens[i] = None;
        }
        Ok(0)
    }

    pub fn close_all(&mut self, files: &mut dyn Files) {
        for fd in 0..self.fds.len() {
            let _ = self.close(fd as u64, files);
        }
    }

    pub fn dup(&mut self, fd: u64, min: u64, cloexec: bool) -> Res {
        let open = self.fd(fd)?.open;
        if min >= MAX_FDS as u64 {
            return Err(Inval);
        }
        let new = self.free_slot(min as usize)?;
        self.share(open, new, cloexec)
    }

    pub fn dup_to(&mut self, fd: u64, new: u64, cloexec: bool, files: &mut dyn Files) -> Res {
        let open = self.fd(fd)?.open;
        let new = new as u32 as usize;
        if new >= MAX_FDS {
            return Err(Badf);
        }
        if new >= self.fds.len() {
            self.fds.resize(new + 1, None);
        }
        let _ = self.close(new as u64, files);
        self.share(open, new, cloexec)
    }

    fn share(&mut self, open: usize, new: usize, cloexec: bool) -> Res {
        self.opens[open].as_mut().ok_or(Badf)?.refs += 1;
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
            3 => Ok(self.open(fd)?.flags.into()),
            4 => {
                let o = self.open(fd)?;
                o.flags = o.flags & !O_APPEND | arg as u32 & O_APPEND;
                Ok(0)
            }
            _ => {
                self.fd(fd)?;
                Err(Inval)
            }
        }
    }

    // ---- caminhos ----

    /// Caminho absoluto e se ele exige uma pasta (terminava em barra).
    fn resolve(&mut self, dir: u64, addr: u64, mem: &mut dyn Memory) -> Result<(String, bool), Errno> {
        let text = read_path(mem, addr)?;
        if text.is_empty() {
            return Err(Noent);
        }
        let base = if text.starts_with('/') || dir as i32 == AT_FDCWD {
            self.cwd.as_str()
        } else {
            let o = self.open(dir)?;
            if !matches!(o.kind, Kind::Directory(_)) {
                return Err(Notdir);
            }
            o.path.as_str()
        };
        Ok((path::join(base, &text), text.ends_with('/')))
    }

    fn path(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Result<String, Errno> {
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
        let files = sys.files();
        if want_dir && !files.stat(&path)?.directory {
            return Err(Notdir);
        }
        let options = OpenOptions { create, exclusive: flags & O_EXCL != 0, truncate: flags & O_TRUNC != 0 };
        let id = files.open(&path, options)?;
        let result = files.info(id).map_err(Errno::from).and_then(|info| match info.directory {
            true if flags & 3 != 0 || create => Err(Isdir),
            true => self.install(Kind::Directory(id), flags, path),
            false => self.install(Kind::File(id), flags, path),
        });
        if result.is_err() {
            files.close(id);
        }
        result
    }

    pub fn stat_at(&mut self, dir: u64, addr: u64, out: u64, sys: &mut dyn Services) -> Res {
        let (path, slash) = self.resolve(dir, addr, sys.memory())?;
        let st = match device(&path) {
            Some(_) => console_stat(),
            None => {
                let info = sys.files().stat(&path)?;
                if slash && !info.directory {
                    return Err(Notdir);
                }
                stat(&info)
            }
        };
        sys.memory().write(out, &st)?;
        Ok(0)
    }

    pub fn fstat(&mut self, fd: u64, out: u64, sys: &mut dyn Services) -> Res {
        let st = match self.open(fd)?.kind {
            Kind::File(id) | Kind::Directory(id) => stat(&sys.files().info(id)?),
            _ => console_stat(),
        };
        sys.memory().write(out, &st)?;
        Ok(0)
    }

    /// Só confere se existe: `access`, `chmod`, `chown`.
    pub fn exists(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(dir, addr, sys)?;
        if device(&path).is_none() {
            sys.files().stat(&path)?;
        }
        Ok(0)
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
        if folder {
            sys.files().remove_dir(&path)?
        } else {
            sys.files().remove_file(&path, false)?
        }
        Ok(0)
    }

    pub fn rename(&mut self, r: [u64; 4], flags: u64, sys: &mut dyn Services) -> Res {
        // Só RENAME_NOREPLACE.
        if flags & !1 != 0 {
            return Err(Inval);
        }
        let (from, to) = (self.path(r[0], r[1], sys)?, self.path(r[2], r[3], sys)?);
        sys.files().rename(&from, &to, flags == 0).map_err(|e| match e {
            FsError::Busy if from != "/" => Inval, // para dentro de si mesma
            e => e.into(),
        })?;
        Ok(0)
    }

    pub fn truncate(&mut self, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        let path = self.path(AT_FDCWD as u64, addr, sys)?;
        let files = sys.files();
        let id = files.open(&path, OpenOptions::default())?;
        let result = files.set_len(id, len);
        files.close(id);
        result?;
        Ok(0)
    }

    pub fn ftruncate(&mut self, fd: u64, len: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        match o.kind {
            Kind::File(id) if o.writable() && len <= i64::MAX as u64 => sys.files().set_len(id, len)?,
            _ => return Err(Inval),
        }
        Ok(0)
    }

    pub fn readlink(&mut self, dir: u64, addr: u64, sys: &mut dyn Services) -> Res {
        self.exists(dir, addr, sys).and(Err(Inval)) // existe, mas não é atalho
    }

    /// `times` aponta para acesso e modificação; `unit` é a fração de segundo de cada
    /// formato. FAT só guarda a modificação, com precisão de dois segundos.
    pub fn set_times(&mut self, dir: u64, addr: u64, times: u64, unit: u64, sys: &mut dyn Services) -> Res {
        const NOW: u64 = 0x3fff_ffff;
        const OMIT: u64 = 0x3fff_fffe;
        let path = if addr == 0 { self.open(dir)?.path.clone() } else { self.path(dir, addr, sys)? };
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
        if device(&path).is_none() {
            sys.files().set_modified(&path, when)?;
        }
        Ok(0)
    }

    fn exists_path(&self, path: &str, sys: &mut dyn Services) -> Res {
        sys.files().stat(path)?;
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
        let o = self.open(fd)?;
        if !matches!(o.kind, Kind::Directory(_)) {
            return Err(Notdir);
        }
        self.cwd = o.path.clone();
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
        if !o.readable() {
            return Err(Badf);
        }
        if len == 0 {
            return Ok(0);
        }
        let n = len.min(CHUNK as u64) as usize;
        let mut small = [0; CHUNK];
        let n = match (o.kind, at) {
            (Kind::Directory(_), _) => return Err(Isdir),
            (Kind::File(id), _) => {
                let mut pos = match at {
                    At::Current => o.offset,
                    At::Offset(p) => p,
                };
                let mut buf = alloc::vec![0; len.min(FILE_CHUNK) as usize];
                let (mut done, mut result) = (0, Ok(()));
                while done < len {
                    let want = (len - done).min(FILE_CHUNK) as usize;
                    let step = sys.files().read_at(id, pos, &mut buf[..want]).map_err(Errno::from);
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
                    o.offset = pos;
                }
                return if done > 0 { Ok(done) } else { result.map(|_| 0) };
            }
            (_, At::Offset(_)) => return Err(Spipe),
            (Kind::Console, _) => sys.console_read(&mut small[..n]).ok_or(Pending)?,
            (Kind::Null, _) => 0,
            (Kind::Zero | Kind::Random, _) => {
                let len = len.min(FILE_CHUNK);
                for done in (0..len).step_by(CHUNK) {
                    let part = &mut small[..(len - done).min(CHUNK as u64) as usize];
                    if o.kind == Kind::Random && !sys.random(part) {
                        return Err(Io);
                    }
                    sys.memory().write(addr.wrapping_add(done), part)?;
                }
                return Ok(len);
            }
        };
        sys.memory().write(addr, &small[..n])?;
        Ok(n as u64)
    }

    pub fn write(&mut self, fd: u64, addr: u64, len: u64, at: At, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        if !o.writable() {
            return Err(Badf);
        }
        if let (At::Offset(_), Kind::Console | Kind::Null | Kind::Zero | Kind::Random) = (at, o.kind) {
            return Err(Spipe);
        }
        let mut pos = match (at, o.kind) {
            (At::Current, Kind::File(id)) if o.flags & O_APPEND != 0 => sys.files().info(id)?.size,
            (At::Current, _) => o.offset,
            (At::Offset(p), _) => p,
        };
        let chunk = if let Kind::File(_) = o.kind { FILE_CHUNK } else { CHUNK as u64 };
        let mut buf = alloc::vec![0; len.min(chunk) as usize];
        let (mut done, mut result) = (0, Ok(()));
        while done < len {
            let part = &mut buf[..(len - done).min(chunk) as usize];
            let mut step = || -> Result<(), Errno> {
                sys.memory().read(addr.checked_add(done).ok_or(Fault)?, part)?;
                match o.kind {
                    Kind::File(id) => sys.files().write_at(id, pos, part)?,
                    Kind::Console => sys.console_write(part),
                    _ => {}
                }
                Ok(())
            };
            result = step();
            if result.is_err() {
                break;
            }
            done += part.len() as u64;
            pos += part.len() as u64;
        }
        if let At::Current = at {
            o.offset = pos;
        }
        if done > 0 { Ok(done) } else { result.map(|_| 0) }
    }

    pub fn seek(&mut self, fd: u64, offset: u64, whence: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        let base = match (o.kind, whence) {
            (Kind::Console, _) => return Err(Spipe),
            (Kind::File(_) | Kind::Directory(_), 0) => 0,
            (Kind::File(_) | Kind::Directory(_), 1) => o.offset,
            (Kind::File(id), 2) => sys.files().info(id)?.size,
            (Kind::Null | Kind::Zero | Kind::Random, _) => return Ok(0),
            _ => return Err(Inval),
        };
        o.offset = base.checked_add_signed(offset as i64).filter(|&p| p <= i64::MAX as u64).ok_or(Inval)?;
        Ok(o.offset)
    }

    pub fn list(&mut self, fd: u64, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        let o = self.open(fd)?;
        let Kind::Directory(id) = o.kind else { return Err(Notdir) };
        let mut out: Vec<u8> = Vec::new();
        let room = len.min(FILE_CHUNK) as usize;
        loop {
            // As duas primeiras posições são `.` e `..`, que o disco não mostra.
            let (entry, next) = match o.offset {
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
            out.push(if entry.info.directory { 4 } else { 8 });
            out.extend(entry.name.as_bytes());
            out.resize(start + size, 0);
            o.offset = next;
        }
        sys.memory().write(addr, &out)?;
        Ok(out.len() as u64)
    }

    /// Conteúdo de um arquivo para `mmap`: uma cópia, feita no momento da chamada.
    pub fn map(&mut self, fd: u64, offset: u64, shared: bool, write: bool) -> Result<(FileId, u64), Errno> {
        let o = self.open(fd)?;
        let Kind::File(id) = o.kind else { return Err(Nodev) };
        if !o.readable() {
            return Err(Acces);
        }
        // Escrita compartilhada precisaria voltar ao disco.
        if shared && write { Err(Nodev) } else { Ok((id, offset)) }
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
