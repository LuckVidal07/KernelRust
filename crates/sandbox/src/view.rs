//! O disco como um programa o vê.

use crate::*;
use alloc::format;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use fs::{DirEntry, FileId, Files, FsError, Info, OpenOptions, path};

type Res<T> = Result<T, FsError>;

/// Marca os `FileId` das pastas que só existem na sandbox. O disco nunca chega a estes
/// números, e os dos programas do sistema usam o bit acima.
const VIRTUAL: u32 = 1 << 30;
const BOOT: u32 = 1 << 31;

struct Mount {
    /// Caminho que o programa usa.
    at: String,
    /// Caminho verdadeiro.
    to: String,
    access: Access,
    /// Liberada por quem usa: não alcança as pastas reservadas.
    granted: bool,
}

/// O que um programa pode alcançar. Não muda depois que ele começa.
pub struct Space {
    /// Do caminho mais longo ao mais curto: vale o primeiro que servir.
    mounts: Vec<Mount>,
    /// Pastas que o programa não pode ler, mas que levam às que ele pode. `/` é a primeira.
    folders: Vec<String>,
}

enum Place<'a> {
    Real {
        path: String,
        access: Access,
        /// É a própria pasta liberada, que não pode ser apagada nem trocar de nome.
        root: bool,
        /// Veio de uma permissão para o disco inteiro.
        wide: bool,
    },
    Folder(usize),
    Hidden(&'a str),
}

impl Space {
    /// `app` é o resultado de `app_of`; `files`, o disco inteiro.
    pub fn new(app: &str, rules: &Rules, files: &mut impl Files) -> Self {
        let mut mounts = Vec::new();
        let mut add = |at: &str, to: String, access, granted| {
            mounts.retain(|m: &Mount| !same_path(&m.at, at));
            mounts.push(Mount { at: at.into(), to, access, granted });
        };
        for s in SHARED {
            add(s, s.into(), Access::Read, false);
        }
        if let Some(name) = private_name(app) {
            for (at, folder) in OWN {
                add(at, format!("{PRIVATE}/{name}/{folder}"), Access::Write, false);
            }
        }
        // O programa em si. Se quem usa liberou a mesma pasta para gravação, vale isso.
        add(app, app.into(), Access::Read, true);
        for r in rules.of(app) {
            // As pastas do sistema continuam só de leitura.
            if SHARED.iter().all(|s| inside(&r.path, s).is_none()) {
                add(&r.path, r.path.clone(), r.access, true);
            }
        }
        // Uma permissão também não vale se a pasta for uma das reservadas com outro nome.
        mounts.retain(|m| !m.granted || !disguised(&m.to, files));
        mounts.sort_by_key(|m| core::cmp::Reverse(parts(&m.at).count()));

        let mut folders: Vec<String> = Vec::new();
        folders.push("/".into());
        for m in &mounts {
            let mut at = String::new();
            for p in parts(&m.at) {
                at = format!("{at}/{p}");
                if !same_path(&at, &m.at) && !folders.iter().any(|f| same_path(f, &at)) {
                    folders.push(at.clone());
                }
            }
        }
        // As que estão dentro de uma pasta liberada são as verdadeiras.
        folders.retain(|f| mounts.iter().all(|m| inside(f, &m.at).is_none()));
        Self { mounts, folders }
    }

    fn place<'a>(&self, path: &'a str) -> Place<'a> {
        for m in &self.mounts {
            let Some(rest) = inside(path, &m.at) else { continue };
            // Quem tem acesso a uma pasta que contém as reservadas não as alcança.
            if m.granted && reserved(&path::join(&m.to, rest)) {
                return Place::Hidden(path);
            }
            let wide = m.granted && parts(&m.to).next().is_none();
            return Place::Real { path: path::join(&m.to, rest), access: m.access, root: rest.is_empty(), wide };
        }
        match self.folders.iter().position(|f| same_path(f, path)) {
            Some(i) => Place::Folder(i),
            None => Place::Hidden(path),
        }
    }

    /// Itens da pasta `i`, sem repetir.
    fn children(&self, i: usize) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        let Some(folder) = self.folders.get(i) else { return names };
        for m in &self.mounts {
            let name = inside(&m.at, folder).and_then(|rest| rest.split('/').next()).unwrap_or_default();
            if !name.is_empty() && !names.iter().any(|n| same_name(n, name)) {
                names.push(name);
            }
        }
        names
    }
}

fn reserved(path: &str) -> bool {
    [PRIVATE, SYSTEM].iter().any(|r| inside(path, r).is_some())
}

/// O caminho também pode chegar às pastas reservadas por outro nome da mesma pasta, como o
/// nome curto que o FAT cria. O número delas não engana.
fn disguised(path: &str, files: &mut impl Files) -> bool {
    let Some(first) = parts(path).next() else { return false };
    let Ok(info) = files.stat(&format!("/{first}")) else { return false };
    [PRIVATE, SYSTEM].iter().any(|r| files.stat(r).is_ok_and(|i| i.id == info.id))
}

/// Recusas que vale a pena contar a quem usa, para que possa liberar a pasta.
pub trait Notes {
    fn refused(&self, path: &str, access: Access);
}

/// O disco visto por um processo. Sem `space`, é o disco inteiro: só para o próprio
/// console e as ferramentas do sistema que ele chama.
pub struct View<F, N> {
    pub space: Option<Arc<Space>>,
    pub files: F,
    pub notes: N,
}

impl<F: Files, N: Notes> View<F, N> {
    fn place<'a>(&mut self, path: &'a str) -> Place<'a> {
        let Some(space) = &self.space else {
            return Place::Real { path: path.into(), access: Access::Write, root: false, wide: false };
        };
        let place = space.place(path);
        if let Place::Real { path: real, wide: true, .. } = &place
            && disguised(real, &mut self.files)
        {
            return Place::Hidden(path);
        }
        place
    }

    fn refuse(&mut self, path: &str, access: Access) -> FsError {
        // As pastas do sistema não podem ser liberadas.
        if SHARED.iter().all(|s| inside(path, s).is_none()) {
            self.notes.refused(path, access);
        }
        FsError::Denied
    }

    /// Um caminho escondido: não existe, e só vira aviso se existir de verdade.
    fn hidden(&mut self, path: &str) -> FsError {
        if !reserved(path) && self.files.stat(path).is_ok() {
            self.notes.refused(path, Access::Read);
        }
        FsError::NotFound
    }

    /// Caminho verdadeiro de algo que o programa quer mudar, criar ou apagar.
    fn change(&mut self, path: &str, root_too: bool) -> Res<String> {
        match self.place(path) {
            Place::Real { path, access: Access::Write, root, .. } if root_too || !root => Ok(path),
            Place::Real { root: true, .. } | Place::Folder(_) => Err(FsError::Denied),
            Place::Real { .. } | Place::Hidden(_) => Err(self.refuse(path, Access::Write)),
        }
    }

    /// Como `change`, para algo que já deveria existir.
    fn change_old(&mut self, path: &str) -> Res<String> {
        self.stat(path)?;
        self.change(path, false)
    }

    /// Pasta que só existe na sandbox.
    fn folder(&self, id: FileId) -> Option<usize> {
        (self.space.is_some() && id.0 & (VIRTUAL | BOOT) == VIRTUAL).then_some((id.0 & !VIRTUAL) as usize)
    }
}

fn folder_info(i: usize) -> Info {
    Info { size: 0, directory: true, modified: 0, id: u64::from(VIRTUAL) << 32 | i as u64 }
}

impl<F: Files, N: Notes> Files for View<F, N> {
    fn open(&mut self, path: &str, options: OpenOptions) -> Res<FileId> {
        match self.place(path) {
            Place::Real { path: real, access: Access::Write, .. } => self.files.open(&real, options),
            Place::Real { path: real, .. } => {
                if options.write || options.truncate {
                    self.files.stat(&real).or_else(|e| if options.create { Ok(Info::default()) } else { Err(e) })?;
                    return Err(self.refuse(path, Access::Write));
                }
                match self.files.open(&real, OpenOptions::default()) {
                    Ok(id) if options.create && options.exclusive => {
                        self.files.close(id);
                        Err(FsError::Exists)
                    }
                    Err(FsError::NotFound) if options.create => Err(self.refuse(path, Access::Write)),
                    r => r,
                }
            }
            Place::Folder(_) if options.create && options.exclusive => Err(FsError::Exists),
            Place::Folder(_) if options.create || options.write || options.truncate => Err(FsError::IsDirectory),
            Place::Folder(i) => Ok(FileId(VIRTUAL | i as u32)),
            Place::Hidden(_) if options.create => Err(self.refuse(path, Access::Write)),
            Place::Hidden(p) => Err(self.hidden(p)),
        }
    }
    fn close(&mut self, id: FileId) {
        if self.folder(id).is_none() {
            self.files.close(id);
        }
    }
    fn read_at(&mut self, id: FileId, offset: u64, buf: &mut [u8]) -> Res<usize> {
        if self.folder(id).is_some() { Err(FsError::IsDirectory) } else { self.files.read_at(id, offset, buf) }
    }
    fn write_at(&mut self, id: FileId, offset: u64, data: &[u8]) -> Res<()> {
        if self.folder(id).is_some() { Err(FsError::IsDirectory) } else { self.files.write_at(id, offset, data) }
    }
    fn info(&mut self, id: FileId) -> Res<Info> {
        self.folder(id).map_or_else(|| self.files.info(id), |i| Ok(folder_info(i)))
    }
    fn stat(&mut self, path: &str) -> Res<Info> {
        match self.place(path) {
            Place::Real { path, .. } => self.files.stat(&path),
            Place::Folder(i) => Ok(folder_info(i)),
            Place::Hidden(p) => Err(self.hidden(p)),
        }
    }
    fn set_modified(&mut self, path: &str, unix: u64) -> Res<()> {
        self.stat(path)?;
        let real = self.change(path, true)?;
        self.files.set_modified(&real, unix)
    }
    fn set_len(&mut self, id: FileId, len: u64) -> Res<()> {
        if self.folder(id).is_some() { Err(FsError::IsDirectory) } else { self.files.set_len(id, len) }
    }
    fn next_entry(&mut self, id: FileId, position: &mut u64) -> Res<Option<DirEntry>> {
        let Some(i) = self.folder(id) else { return self.files.next_entry(id, position) };
        let Some(space) = self.space.clone() else { return Ok(None) };
        let names = space.children(i);
        while let Some(name) = usize::try_from(*position).ok().and_then(|p| names.get(p)) {
            *position += 1;
            let folder = space.folders.get(i).map_or("/", |f| f.as_str());
            // O que foi liberado e já não existe não aparece.
            if let Ok(info) = self.stat(&path::join(folder, name)) {
                return Ok(Some(DirEntry { name: name.to_string(), info }));
            }
        }
        Ok(None)
    }
    fn create_dir(&mut self, path: &str) -> Res<()> {
        if self.stat(path).is_ok() {
            return Err(FsError::Exists);
        }
        let real = self.change(path, true)?;
        self.files.create_dir(&real)
    }
    fn remove_dir(&mut self, path: &str) -> Res<()> {
        let real = self.change_old(path)?;
        self.files.remove_dir(&real)
    }
    fn remove_file(&mut self, path: &str, only_closed: bool) -> Res<()> {
        let real = self.change_old(path)?;
        self.files.remove_file(&real, only_closed)
    }
    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Res<()> {
        let from = self.change_old(from)?;
        let to = self.change(to, false)?;
        self.files.rename(&from, &to, replace)
    }
    fn can_change(&mut self, path: &str) -> Res<()> {
        self.change_old(path).map(drop)
    }
    fn sync(&mut self) -> Res<()> {
        self.files.sync()
    }
    fn space(&mut self) -> Res<(u64, u64)> {
        self.files.space()
    }
}
