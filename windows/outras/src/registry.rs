//! O registro (`advapi32`). A árvore e o formato do arquivo são da crate `registro`; aqui
//! ficam as funções do Windows e a gravação.
//!
//! O arquivo está na pasta do usuário, que na sandbox é a do próprio programa: cada um tem o
//! seu registro, inteiro dele, e por isso `HKEY_LOCAL_MACHINE` também aceita gravação. Um
//! mutex com nome, que também só vale dentro da sandbox, põe em fila os processos dela.

use crate::with_variable;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use apoio::Global;
use apoio::lock::Section;
use core::ptr::{null, null_mut};
use registro::{Change, HEADER, Hive, Key, Name, Path};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, sec: usize, how: u32, flags: u32, model: usize) -> usize;
    fn ReadFile(h: usize, out: *mut u8, len: u32, done: *mut u32, overlapped: usize) -> i32;
    fn WriteFile(h: usize, data: *const u8, len: u32, done: *mut u32, overlapped: usize) -> i32;
    fn SetFilePointerEx(h: usize, to: i64, new: *mut u64, method: u32) -> i32;
    fn SetEndOfFile(h: usize) -> i32;
    fn GetFileSizeEx(h: usize, out: *mut i64) -> i32;
    fn CloseHandle(h: usize) -> i32;
    fn CreateDirectoryW(name: *const u16, sec: usize) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CreateMutexW(sec: usize, owned: i32, name: *const u16) -> usize;
    fn WaitForSingleObject(h: usize, ms: u32) -> u32;
    fn ReleaseMutex(h: usize) -> i32;
    fn GetSystemTimeAsFileTime(out: *mut u64);
    fn GetLastError() -> u32;
    fn QueryPerformanceCounter(out: *mut u64) -> i32;
    fn ExpandEnvironmentStringsW(from: *const u16, out: *mut u16, cap: u32) -> u32;
}

const OK: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const ACCESS_DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const DISK_FULL: u32 = 112;
const MORE_DATA: u32 = 234;
const NO_MORE_ITEMS: u32 = 259;
const CANTREAD: u32 = 1012;
const KEY_DELETED: u32 = 1018;
const UNSUPPORTED_TYPE: u32 = 1630;

type Res<T> = Result<T, u32>;
fn code(r: Res<()>) -> u32 {
    r.err().unwrap_or(OK)
}

// ---- arquivo ----

struct File(usize);
impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: identificador próprio.
        unsafe { CloseHandle(self.0) };
    }
}
fn last() -> u32 {
    // SAFETY: chamada simples.
    unsafe { GetLastError() }
}
impl File {
    /// `how`: 1 cria só se não existir, 2 recomeça vazio, 3 abre o que existe.
    fn open(path: &[u16], how: u32) -> Res<Self> {
        // SAFETY: o caminho termina em zero.
        let h = unsafe { CreateFileW(path.as_ptr(), 0xc000_0000, 7, 0, how, 0x80, 0) };
        if h == usize::MAX { Err(last()) } else { Ok(Self(h)) }
    }
    fn size(&self) -> Res<usize> {
        let mut n = 0;
        // SAFETY: área local.
        if unsafe { GetFileSizeEx(self.0, &mut n) } == 0 { Err(last()) } else { Ok(n as usize) }
    }
    fn seek(&self, at: usize) -> Res<()> {
        // SAFETY: chamada simples.
        if unsafe { SetFilePointerEx(self.0, at as i64, null_mut(), 0) } == 0 { Err(last()) } else { Ok(()) }
    }
    fn read(&self, at: usize, len: usize) -> Res<Vec<u8>> {
        self.seek(at)?;
        let mut out = vec![0; len];
        let mut done = 0;
        // SAFETY: a área tem `len` bytes.
        if unsafe { ReadFile(self.0, out.as_mut_ptr(), len as u32, &mut done, 0) } == 0 {
            return Err(last());
        }
        out.truncate(done as usize);
        Ok(out)
    }
    /// Grava em `at` e termina o arquivo ali.
    fn write(&self, at: usize, data: &[u8]) -> Res<()> {
        self.seek(at)?;
        let mut done = 0;
        // SAFETY: idem.
        let r = unsafe { WriteFile(self.0, data.as_ptr(), data.len() as u32, &mut done, 0) };
        let r = if r == 0 { Err(last()) } else { Ok(()) };
        if r.is_ok() && done as usize != data.len() {
            return Err(DISK_FULL);
        }
        // SAFETY: chamada simples.
        unsafe { SetEndOfFile(self.0) };
        r
    }
}

struct State {
    hive: Option<Hive>,
    mutex: usize,
    /// Chaves abertas. O identificador é a posição mais `FIRST`, vezes 4.
    open: Vec<Option<Path>>,
}
static LOCK: Section = Section::new();
static STATE: Global<State> = Global::new(State { hive: None, mutex: 0, open: Vec::new() });

const FIRST: usize = 0x1000;

fn now() -> u64 {
    let mut t = 0;
    // SAFETY: área local.
    unsafe { GetSystemTimeAsFileTime(&mut t) };
    t
}
/// Bytes que não se repetem. Não protegem nada, e por isso o relógio serve nos processadores
/// que não geram números aleatórios.
fn random() -> [u8; 16] {
    let mut b = [0; 16];
    // SAFETY: áreas locais.
    unsafe {
        if crate::FusaoRandom(b.as_mut_ptr(), b.len()) != 0 {
            let mut ticks = 0;
            QueryPerformanceCounter(&mut ticks);
            // Embaralha, para que horas próximas não deem números parecidos.
            let mix = |x: u64| (x ^ x >> 31).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
            b[..8].copy_from_slice(&mix(now()).to_le_bytes());
            b[8..].copy_from_slice(&mix(now() ^ ticks.rotate_left(32)).to_le_bytes());
        }
    }
    b
}
fn copy_number() -> u64 {
    u64::from_le_bytes(random()[..8].try_into().unwrap())
}

/// `<perfil>\AppData\Local\Fusao\<name>`, com terminador. `make` cria as pastas.
fn location(name: &str, make: bool) -> Vec<u16> {
    let mut path = with_variable("LOCALAPPDATA", <[u16]>::to_vec);
    if path.is_empty() {
        path = registro::text(r"C:\Users\usuario\AppData\Local");
    }
    path.extend(registro::text(r"\Fusao\"));
    if make {
        for i in (3..path.len()).filter(|&i| path[i] == u16::from(b'\\')) {
            let mut part = path[..i].to_vec();
            part.push(0);
            // SAFETY: termina em zero.
            unsafe { CreateDirectoryW(part.as_ptr(), 0) };
        }
    }
    path.extend(registro::text(name));
    path.push(0);
    path
}
const NAME: &str = "registro.dat";
const NEW: &str = "registro.novo";

/// Um arquivo novo, já com o número que identifica a instalação.
fn create() -> Res<File> {
    let mut bytes = registro::header(copy_number());
    let r = random();
    let mut id = String::new();
    for (i, b) in r.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        _ = core::fmt::write(&mut id, format_args!("{b:02x}"));
    }
    let path = registro::split(&registro::text(r"Machine\Software\Microsoft\Cryptography"));
    let (name, data) = (registro::text("MachineGuid"), registro::text_data(&id));
    bytes.extend(registro::encode(&path, now(), Change::Set { name: &name, kind: registro::SZ, data: &data }));
    replace(&bytes)
}
/// Troca o arquivo inteiro de uma vez: ou fica o antigo, ou o novo.
fn replace(bytes: &[u8]) -> Res<File> {
    let (new, path) = (location(NEW, true), location(NAME, false));
    File::open(&new, 2)?.write(0, bytes)?;
    // SAFETY: caminhos terminados em zero; 1 é MOVEFILE_REPLACE_EXISTING.
    if unsafe { MoveFileExW(new.as_ptr(), path.as_ptr(), 1) } == 0 {
        return Err(last());
    }
    File::open(&path, 3)
}

impl State {
    /// Abre o arquivo, criando-o se preciso, e aplica o que outros processos gravaram.
    fn refresh(&mut self) -> Res<File> {
        let file = match File::open(&location(NAME, false), 3) {
            Err(FILE_NOT_FOUND | 3) => create()?,
            other => other?,
        };
        let size = file.size()?;
        if size > registro::MAX_FILE {
            return Err(CANTREAD);
        }
        let header = file.read(0, HEADER)?;
        let hive = match self.hive.take() {
            Some(h) if h.same(&header) => self.hive.insert(h),
            _ => match Hive::open(&header) {
                Some(h) => self.hive.insert(h),
                // Não é um registro: guarda o que houver com outro nome e recomeça.
                None => {
                    drop(file);
                    let (from, to) = (location(NAME, false), location("registro.ruim", false));
                    // SAFETY: caminhos terminados em zero.
                    unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 1) };
                    let file = create()?;
                    let bytes = file.read(0, file.size()?)?;
                    let hive = self.hive.insert(Hive::open(&bytes).ok_or(CANTREAD)?);
                    hive.replay(&bytes[HEADER..]);
                    return Ok(file);
                }
            },
        };
        if size > hive.len() {
            let more = file.read(hive.len(), size - hive.len())?;
            hive.replay(&more);
        }
        Ok(file)
    }
    fn hive(&self) -> &Hive {
        self.hive.as_ref().unwrap()
    }
    fn path(&self, key: usize) -> Res<Path> {
        // Os números das chaves prontas chegam com ou sem o sinal estendido.
        if let Some(p) = registro::predefined(key as u32).filter(|_| matches!(key >> 32, 0 | 0xffff_ffff)) {
            return Ok(p);
        }
        let slot = (key / 4).checked_sub(FIRST).filter(|_| key.is_multiple_of(4));
        slot.and_then(|i| self.open.get(i)?.clone()).ok_or(INVALID_HANDLE)
    }
    fn child(&self, key: usize, sub: &[u16]) -> Res<Path> {
        let mut path = self.path(key)?;
        path.extend(registro::split(sub));
        if path.len() > registro::MAX_DEPTH || path.iter().any(|n| n.len() > registro::MAX_KEY_NAME) {
            return Err(INVALID_PARAMETER);
        }
        Ok(self.hive().resolve(path))
    }
    /// A chave `sub` dentro de `key`.
    fn find(&self, key: usize, sub: &[u16]) -> Res<&Key> {
        let missing = if sub.is_empty() { KEY_DELETED } else { FILE_NOT_FOUND };
        self.hive().root().find(&self.child(key, sub)?).ok_or(missing)
    }
    fn change(&mut self, file: File, path: &[Name], change: Change) -> Res<()> {
        self.append(file, &registro::encode(path, now(), change))
    }
    /// Grava mudanças já codificadas, todas de uma vez.
    fn append(&mut self, file: File, record: &[u8]) -> Res<()> {
        let at = self.hive().len();
        if at + record.len() > registro::MAX_FILE {
            return Err(DISK_FULL);
        }
        // Se parar no meio, o resto não passa na conferência e a memória segue como estava.
        file.write(at, record)?;
        let hive = self.hive.as_mut().unwrap();
        hive.replay(record);
        if hive.bloated() {
            drop(file);
            let bytes = hive.rewrite(copy_number());
            if replace(&bytes).is_err() {
                // Continua valendo o arquivo antigo, que é lido de novo na próxima vez.
                self.hive = None;
            }
        }
        Ok(())
    }
    fn handle(&mut self, path: Path) -> usize {
        let i = self.open.iter().position(Option::is_none).unwrap_or_else(|| {
            self.open.push(None);
            self.open.len() - 1
        });
        self.open[i] = Some(path);
        (FIRST + i) * 4
    }
}

/// Executa `f` com o registro em dia e nenhum outro processo mexendo nele.
fn with<R>(f: impl FnOnce(&mut State, File) -> Res<R>) -> Res<R> {
    let _guard = LOCK.lock();
    // SAFETY: protegido pela trava, e `f` nunca volta a esta função nem chama o programa.
    let state = unsafe { &mut *STATE.get() };
    if state.mutex == 0 {
        let name: Vec<u16> = "Local\\FusaoRegistro\0".encode_utf16().collect();
        // SAFETY: termina em zero.
        state.mutex = unsafe { CreateMutexW(0, 0, name.as_ptr()) };
        if state.mutex == 0 {
            return Err(last());
        }
    }
    let mutex = state.mutex;
    // SAFETY: identificador próprio. Se o dono anterior morreu, o diário aguenta.
    unsafe { WaitForSingleObject(mutex, u32::MAX) };
    let r = state.refresh().and_then(|file| f(state, file));
    // SAFETY: esta thread é a dona.
    unsafe { ReleaseMutex(mutex) };
    r
}

// ---- textos ----

/// Letra de um texto do programa: UTF-16 nas funções terminadas em W, UTF-8 nas em A.
trait Letter: Copy + Default + PartialEq {
    fn wide(s: &[Self]) -> Name;
    fn narrow(s: &[u16]) -> Vec<Self>;
    /// Dados de um valor de texto, como o programa os dá e como os recebe.
    fn store(data: &[u8]) -> Vec<u8>;
    fn show(data: &[u8]) -> Vec<u8>;
}
fn units(data: &[u8]) -> Name {
    data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
}
fn bytes(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|c| c.to_le_bytes()).collect()
}
impl Letter for u16 {
    fn wide(s: &[u16]) -> Name {
        s.to_vec()
    }
    fn narrow(s: &[u16]) -> Vec<u16> {
        s.to_vec()
    }
    fn store(data: &[u8]) -> Vec<u8> {
        data.to_vec()
    }
    fn show(data: &[u8]) -> Vec<u8> {
        data.to_vec()
    }
}
impl Letter for u8 {
    fn wide(s: &[u8]) -> Name {
        String::from_utf8_lossy(s).encode_utf16().collect()
    }
    fn narrow(s: &[u16]) -> Vec<u8> {
        String::from_utf16_lossy(s).into_bytes()
    }
    fn store(data: &[u8]) -> Vec<u8> {
        bytes(&Self::wide(data))
    }
    fn show(data: &[u8]) -> Vec<u8> {
        Self::narrow(&units(data))
    }
}
/// Texto terminado em zero; nulo vale como vazio.
unsafe fn read<T: Letter>(p: *const T) -> Name {
    if p.is_null() {
        return Name::new();
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let n = (0..).take_while(|&i| *p.add(i) != T::default()).count();
        T::wide(core::slice::from_raw_parts(p, n))
    }
}
fn is_text(kind: u32) -> bool {
    matches!(kind, registro::SZ | registro::EXPAND_SZ | registro::MULTI_SZ)
}

/// Entrega um nome; `cap` entra com o espaço e sai com o tamanho, sem contar o zero.
unsafe fn give_name<T: Letter>(name: &[u16], out: *mut T, cap: *mut u32) -> Res<()> {
    let name = T::narrow(name);
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        if out.is_null() || cap.is_null() {
            return Err(INVALID_PARAMETER);
        }
        if cap.read() as usize <= name.len() {
            return Err(MORE_DATA);
        }
        cap.write(name.len() as u32);
        out.copy_from_nonoverlapping(name.as_ptr(), name.len());
        out.add(name.len()).write(T::default());
    }
    Ok(())
}
/// Entrega os dados de um valor; qualquer saída pode ser nula.
unsafe fn give_data(data: &[u8], out: *mut u8, cap: *mut u32) -> Res<()> {
    // SAFETY: idem.
    unsafe {
        if cap.is_null() {
            return if out.is_null() { Ok(()) } else { Err(INVALID_PARAMETER) };
        }
        let room = cap.replace(data.len() as u32) as usize;
        if out.is_null() {
            return Ok(());
        }
        if room < data.len() {
            return Err(MORE_DATA);
        }
        out.copy_from_nonoverlapping(data.as_ptr(), data.len());
    }
    Ok(())
}
unsafe fn put<T>(out: *mut T, value: T) {
    if !out.is_null() {
        // SAFETY: contrato das funções que chamam esta.
        unsafe { out.write(value) };
    }
}

/// Um valor como o programa o vê.
fn value<T: Letter>(key: usize, sub: &[u16], name: &[u16]) -> Res<(u32, Vec<u8>)> {
    with(|s, _| {
        let v = s.find(key, sub)?.value(name).ok_or(FILE_NOT_FOUND)?;
        Ok((v.kind, if is_text(v.kind) { T::show(&v.data) } else { v.data.clone() }))
    })
}

// ---- operações ----

unsafe fn open<T: Letter>(key: usize, sub: *const T, out: *mut usize) -> Res<()> {
    if out.is_null() {
        return Err(INVALID_PARAMETER);
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let sub = read(sub);
        out.write(0);
        out.write(with(|s, _| {
            s.find(key, &sub)?;
            let path = s.child(key, &sub)?;
            Ok(s.handle(path))
        })?);
    }
    Ok(())
}
unsafe fn create_key<T: Letter>(key: usize, sub: *const T, out: *mut usize, new: *mut u32) -> Res<()> {
    if out.is_null() {
        return Err(INVALID_PARAMETER);
    }
    // SAFETY: idem.
    unsafe {
        let sub = read(sub);
        out.write(0);
        let (handle, created) = with(|s, file| {
            let path = s.child(key, &sub)?;
            // Dentro de uma chave apagada não se cria nada.
            s.find(key, &[])?;
            let missing = s.hive().root().find(&path).is_none();
            if missing {
                s.change(file, &path, Change::Create)?;
            }
            Ok((s.handle(path), missing))
        })?;
        out.write(handle);
        // REG_CREATED_NEW_KEY ou REG_OPENED_EXISTING_KEY.
        put(new, if created { 1 } else { 2 });
    }
    Ok(())
}
unsafe fn set<T: Letter>(key: usize, sub: *const T, name: *const T, kind: u32, data: *const u8, len: u32) -> Res<()> {
    if data.is_null() && len != 0 {
        return Err(INVALID_PARAMETER);
    }
    if len as usize > registro::MAX_DATA {
        return Err(DISK_FULL);
    }
    // SAFETY: idem.
    let (sub, name, data) = unsafe {
        (read(sub), read(name), if len == 0 { &[] } else { core::slice::from_raw_parts(data, len as usize) })
    };
    if name.len() > registro::MAX_VALUE_NAME {
        return Err(INVALID_PARAMETER);
    }
    let data = if is_text(kind) { T::store(data) } else { data.to_vec() };
    with(|s, file| {
        s.find(key, &[])?;
        let path = s.child(key, &sub)?;
        s.change(file, &path, Change::Set { name: &name, kind, data: &data })
    })
}
unsafe fn unset<T: Letter>(key: usize, sub: *const T, name: *const T) -> Res<()> {
    // SAFETY: idem.
    let (sub, name) = unsafe { (read(sub), read(name)) };
    with(|s, file| {
        s.find(key, &sub)?.value(&name).ok_or(FILE_NOT_FOUND)?;
        let path = s.child(key, &sub)?;
        s.change(file, &path, Change::Unset { name: &name })
    })
}
/// `whole` apaga também as chaves de dentro. Sem `sub`, a árvore só é esvaziada.
unsafe fn delete<T: Letter>(key: usize, sub: *const T, whole: bool) -> Res<()> {
    // SAFETY: idem.
    let text = unsafe { read(sub) };
    if sub.is_null() && !whole {
        return Err(INVALID_PARAMETER);
    }
    with(|s, file| {
        let found = s.find(key, &text)?;
        if !whole && !found.keys().is_empty() {
            return Err(ACCESS_DENIED);
        }
        let empty = text.is_empty() && whole;
        let path = s.child(key, &text)?;
        // As raízes (`HKEY_LOCAL_MACHINE` e a do usuário) ficam.
        if path.len() < 2 || path == registro::predefined(0x8000_0001).unwrap() {
            return Err(ACCESS_DENIED);
        }
        s.change(file, &path, Change::Delete)?;
        if empty {
            let file = s.refresh()?;
            s.change(file, &path, Change::Create)?;
        }
        Ok(())
    })
}
fn depth(key: &Key) -> usize {
    key.keys().iter().map(|k| 1 + depth(k)).max().unwrap_or(0)
}
/// Copia os valores e as chaves de `from\sub` para dentro de `to`.
unsafe fn copy<T: Letter>(from: usize, sub: *const T, to: usize) -> Res<()> {
    fn walk(key: &Key, to: &mut Path, time: u64, out: &mut Vec<u8>) {
        out.extend(registro::encode(to, time, Change::Create));
        for v in &key.values {
            out.extend(registro::encode(to, time, Change::Set { name: &v.name, kind: v.kind, data: &v.data }));
        }
        for k in key.keys() {
            to.push(k.name.clone());
            walk(k, to, time, out);
            to.pop();
        }
    }
    // SAFETY: idem.
    let sub = unsafe { read(sub) };
    with(|s, file| {
        s.find(to, &[])?;
        let mut target = s.child(to, &[])?;
        // O arquivo recusa chaves mais fundas do que isso.
        if target.len() + depth(s.find(from, &sub)?) > registro::MAX_DEPTH {
            return Err(INVALID_PARAMETER);
        }
        let mut out = Vec::new();
        walk(s.find(from, &sub)?, &mut target, now(), &mut out);
        s.append(file, &out)
    })
}
unsafe fn query<T: Letter>(key: usize, name: *const T, kind: *mut u32, out: *mut u8, cap: *mut u32) -> Res<()> {
    // SAFETY: idem.
    unsafe {
        if !out.is_null() && cap.is_null() {
            return Err(INVALID_PARAMETER);
        }
        let (k, data) = value::<T>(key, &[], &read(name))?;
        put(kind, k);
        give_data(&data, out, cap)
    }
}
fn expand(text: &[u16]) -> Name {
    let mut from = text.to_vec();
    from.push(0);
    // SAFETY: o texto termina em zero, e a segunda chamada tem o espaço que a primeira pediu.
    unsafe {
        let n = ExpandEnvironmentStringsW(from.as_ptr(), null_mut(), 0);
        let mut out = vec![0; n as usize];
        ExpandEnvironmentStringsW(from.as_ptr(), out.as_mut_ptr(), n);
        out
    }
}
/// `RegGetValue`: confere o tipo, expande variáveis e garante o terminador dos textos.
unsafe fn get<T: Letter>(
    key: usize,
    sub: *const T,
    name: *const T,
    flags: u32,
    kind: *mut u32,
    out: *mut u8,
    cap: *mut u32,
) -> Res<()> {
    const NO_EXPAND: u32 = 0x1000_0000;
    const ZERO_ON_FAILURE: u32 = 0x2000_0000;
    // SAFETY: idem.
    unsafe {
        if !out.is_null() && cap.is_null() {
            return Err(INVALID_PARAMETER);
        }
        let room = if cap.is_null() { 0 } else { cap.read() as usize };
        let answer = || {
            let (mut k, mut data) = value::<u16>(key, &read(sub), &read(name))?;
            if is_text(k) {
                let mut text = units(&data);
                let ends = if k == registro::MULTI_SZ { 2 } else { 1 };
                while text.len() < ends || text[text.len() - ends..].iter().any(|&c| c != 0) {
                    text.push(0);
                }
                if k == registro::EXPAND_SZ && flags & NO_EXPAND == 0 {
                    let end = text.iter().position(|&c| c == 0).unwrap();
                    text = expand(&text[..end]);
                    k = registro::SZ;
                }
                data = T::show(&bytes(&text));
            }
            // Um bit por tipo; os de número também aceitam binários do mesmo tamanho.
            let allowed = match k {
                0 => 1,
                registro::SZ => 2,
                registro::EXPAND_SZ => 4,
                registro::BINARY => 8 | if data.len() == 4 { 0x10 } else { 0 } | if data.len() == 8 { 0x40 } else { 0 },
                registro::DWORD => 0x10,
                registro::MULTI_SZ => 0x20,
                registro::QWORD => 0x40,
                _ => 0,
            };
            if flags & 0xffff != 0xffff && flags & allowed == 0 {
                return Err(UNSUPPORTED_TYPE);
            }
            put(kind, k);
            give_data(&data, out, cap)
        };
        let r = answer();
        if r.is_err() && flags & ZERO_ON_FAILURE != 0 && !out.is_null() {
            out.write_bytes(0, room);
        }
        r
    }
}
unsafe fn enum_key<T: Letter>(key: usize, i: u32, out: *mut T, cap: *mut u32, time: *mut u64) -> Res<()> {
    let (name, t) = with(|s, _| {
        let k = s.find(key, &[])?.keys().get(i as usize).ok_or(NO_MORE_ITEMS)?;
        Ok((k.name.clone(), k.time))
    })?;
    // SAFETY: idem.
    unsafe {
        give_name(&name, out, cap)?;
        put(time, t);
    }
    Ok(())
}
unsafe fn enum_value<T: Letter>(
    key: usize,
    i: u32,
    out: *mut T,
    cap: *mut u32,
    kind: *mut u32,
    data: *mut u8,
    len: *mut u32,
) -> Res<()> {
    let (name, k, d) = with(|s, _| {
        let v = s.find(key, &[])?.values.get(i as usize).ok_or(NO_MORE_ITEMS)?;
        Ok((v.name.clone(), v.kind, if is_text(v.kind) { T::show(&v.data) } else { v.data.clone() }))
    })?;
    // SAFETY: idem.
    unsafe {
        give_name(&name, out, cap)?;
        put(kind, k);
        give_data(&d, data, len)
    }
}

// ---- funções do Windows ----

/// Declara as versões W e A de cada função; `T` é a letra de cada uma.
macro_rules! both {
    ($($wide:ident $narrow:ident ($($arg:ident: $ty:ty),*) => $body:expr;)*) => {$(
        const _: () = {
            #[allow(dead_code)]
            type T = u16;
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn $wide($($arg: $ty),*) -> u32 {
                // SAFETY: contrato da função no Windows.
                code(unsafe { $body })
            }
        };
        const _: () = {
            #[allow(dead_code)]
            type T = u8;
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn $narrow($($arg: $ty),*) -> u32 {
                // SAFETY: idem.
                code(unsafe { $body })
            }
        };
    )*};
}
both! {
    RegOpenKeyExW RegOpenKeyExA (key: usize, sub: *const T, _options: u32, _access: u32, out: *mut usize)
        => open(key, sub, out);
    RegOpenKeyW RegOpenKeyA (key: usize, sub: *const T, out: *mut usize) => open(key, sub, out);
    RegOpenKeyTransactedW RegOpenKeyTransactedA
        (key: usize, sub: *const T, _options: u32, _access: u32, out: *mut usize, _transaction: usize, _reserved: usize)
        => open(key, sub, out);
    RegCreateKeyExW RegCreateKeyExA
        (key: usize, sub: *const T, _reserved: u32, _class: usize, _options: u32, _access: u32, _security: usize,
         out: *mut usize, new: *mut u32)
        => create_key(key, sub, out, new);
    RegCreateKeyW RegCreateKeyA (key: usize, sub: *const T, out: *mut usize) => create_key(key, sub, out, null_mut());
    RegCreateKeyTransactedW RegCreateKeyTransactedA
        (key: usize, sub: *const T, _reserved: u32, _class: usize, _options: u32, _access: u32, _security: usize,
         out: *mut usize, new: *mut u32, _transaction: usize, _extra: usize)
        => create_key(key, sub, out, new);
    RegSetValueExW RegSetValueExA
        (key: usize, name: *const T, _reserved: u32, kind: u32, data: *const u8, len: u32)
        => set::<T>(key, null(), name, kind, data, len);
    RegSetKeyValueW RegSetKeyValueA
        (key: usize, sub: *const T, name: *const T, kind: u32, data: *const u8, len: u32)
        => set(key, sub, name, kind, data, len);
    // As funções da época do Windows 3 só tratam do valor padrão, sempre texto.
    RegSetValueW RegSetValueA (key: usize, sub: *const T, kind: u32, data: *const T, _len: u32) => {
        let text: Vec<u16> = read(data).into_iter().chain([0]).collect();
        let text = T::narrow(&text);
        if kind == registro::SZ {
            set(key, sub, null(), kind, text.as_ptr().cast(), size_of_val(&text[..]) as u32)
        } else {
            Err(INVALID_PARAMETER)
        }
    };
    RegQueryValueW RegQueryValueA (key: usize, sub: *const T, out: *mut T, cap: *mut u32) => {
        match value::<T>(key, &read(sub), &[]) {
            Ok((_, data)) => give_data(&data, out.cast(), cap),
            // Sem valor padrão, o texto é vazio.
            Err(FILE_NOT_FOUND) if with(|s, _| s.find(key, &read(sub)).map(|_| ())).is_ok() => {
                give_data(&[0, 0][..size_of::<T>()], out.cast(), cap)
            }
            Err(e) => Err(e),
        }
    };
    RegQueryValueExW RegQueryValueExA
        (key: usize, name: *const T, _reserved: usize, kind: *mut u32, out: *mut u8, cap: *mut u32)
        => query(key, name, kind, out, cap);
    RegGetValueW RegGetValueA
        (key: usize, sub: *const T, name: *const T, flags: u32, kind: *mut u32, out: *mut u8, cap: *mut u32)
        => get(key, sub, name, flags, kind, out, cap);
    RegDeleteValueW RegDeleteValueA (key: usize, name: *const T) => unset::<T>(key, null(), name);
    RegDeleteKeyValueW RegDeleteKeyValueA (key: usize, sub: *const T, name: *const T) => unset(key, sub, name);
    RegDeleteKeyW RegDeleteKeyA (key: usize, sub: *const T) => delete(key, sub, false);
    RegDeleteKeyExW RegDeleteKeyExA (key: usize, sub: *const T, _view: u32, _reserved: u32) => delete(key, sub, false);
    RegDeleteTreeW RegDeleteTreeA (key: usize, sub: *const T) => delete(key, sub, true);
    RegCopyTreeW RegCopyTreeA (from: usize, sub: *const T, to: usize) => copy(from, sub, to);
    RegEnumKeyExW RegEnumKeyExA
        (key: usize, i: u32, out: *mut T, cap: *mut u32, _reserved: usize, _class: usize, class_cap: *mut u32,
         time: *mut u64)
        => {
            put(class_cap, 0);
            enum_key(key, i, out, cap, time)
        };
    RegEnumKeyW RegEnumKeyA (key: usize, i: u32, out: *mut T, cap: u32) => {
        let mut cap = cap;
        enum_key(key, i, out, &mut cap, null_mut())
    };
    RegEnumValueW RegEnumValueA
        (key: usize, i: u32, out: *mut T, cap: *mut u32, _reserved: usize, kind: *mut u32, data: *mut u8, len: *mut u32)
        => enum_value(key, i, out, cap, kind, data, len);
    RegQueryInfoKeyW RegQueryInfoKeyA
        (key: usize, _class: usize, class_cap: *mut u32, _reserved: usize, keys: *mut u32, longest_key: *mut u32,
         longest_class: *mut u32, values: *mut u32, longest_name: *mut u32, longest_data: *mut u32,
         security: *mut u32, time: *mut u64)
        => with(|s, _| {
            let k = s.find(key, &[])?;
            // Tamanhos em letras UTF-16, com folga para os três bytes que cada uma pode ocupar.
            let room = |n: Option<usize>, letters: bool| {
                (n.unwrap_or(0) * if letters && size_of::<T>() == 1 { 3 } else { 1 }) as u32
            };
            put(class_cap, 0);
            put(keys, k.keys().len() as u32);
            put(longest_key, room(k.keys().iter().map(|k| k.name.len()).max(), true));
            put(longest_class, 0);
            put(values, k.values.len() as u32);
            put(longest_name, room(k.values.iter().map(|v| v.name.len()).max(), true));
            put(longest_data, room(k.values.iter().map(|v| v.data.len()).max(), is_any_text(k)));
            put(security, 0);
            put(time, k.time);
            Ok(())
        });
    // Textos que apontam para o recurso de uma DLL não são buscados.
    RegLoadMUIStringW RegLoadMUIStringA
        (key: usize, name: *const T, out: *mut T, cap: u32, len: *mut u32, _flags: u32, _folder: usize)
        => {
            let mut size = cap;
            let r = get(key, null(), name, 2 | 4, null_mut(), out.cast(), &mut size);
            put(len, size);
            r
        };
}
fn is_any_text(key: &Key) -> bool {
    key.values.iter().any(|v| is_text(v.kind))
}

#[unsafe(no_mangle)]
pub extern "system" fn RegCloseKey(key: usize) -> u32 {
    if registro::predefined(key as u32).is_some() {
        return OK;
    }
    let _guard = LOCK.lock();
    // SAFETY: protegido pela trava.
    let open = unsafe { &mut STATE.get().open };
    let slot = (key / 4).checked_sub(FIRST).filter(|_| key.is_multiple_of(4)).and_then(|i| open.get_mut(i));
    match slot.and_then(Option::take) {
        Some(_) => OK,
        None => INVALID_HANDLE,
    }
}
fn open_predefined(key: usize, out: *mut usize) -> u32 {
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe { out.write(key) };
    OK
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RegOpenCurrentUser(_access: u32, out: *mut usize) -> u32 {
    open_predefined(0x8000_0001, out)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RegOpenUserClassesRoot(_token: u64, _: u32, _access: u32, out: *mut usize) -> u32 {
    open_predefined(0x8000_0000, out)
}
constant! {
    // Não há outros computadores nem registros em outros arquivos.
    RegConnectRegistryW(usize, usize, usize) -> u32 = NOT_SUPPORTED;
    RegConnectRegistryA(usize, usize, usize) -> u32 = NOT_SUPPORTED;
    RegLoadKeyW(usize, usize, usize) -> u32 = NOT_SUPPORTED;
    RegUnLoadKeyW(usize, usize) -> u32 = NOT_SUPPORTED;
    RegSaveKeyW(usize, usize, usize) -> u32 = NOT_SUPPORTED;
    // Cada mudança já vai para o arquivo na hora.
    RegFlushKey(usize) -> u32 = OK;
    RegDisablePredefinedCache() -> u32 = OK;
    RegDisablePredefinedCacheEx() -> u32 = OK;
    RegOverridePredefKey(usize, usize) -> u32 = NOT_SUPPORTED;
    // Ninguém é avisado de mudanças. Recusar é melhor do que nunca responder.
    RegNotifyChangeKeyValue(usize, i32, u32, usize, i32) -> u32 = NOT_SUPPORTED;
    RegGetKeySecurity(usize, u32, usize, usize) -> u32 = NOT_SUPPORTED;
    RegSetKeySecurity(usize, u32, usize) -> u32 = NOT_SUPPORTED;
    RegDisableReflectionKey(usize) -> u32 = OK;
    RegEnableReflectionKey(usize) -> u32 = OK;
}
