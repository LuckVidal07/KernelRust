//! Memória com mais de um dono e arquivos vistos como memória.
//!
//! Uma `Section` guarda páginas que podem aparecer em vários espaços de endereços ao mesmo
//! tempo. Ela pode ser só memória ou o conteúdo de um arquivo. Neste caso há uma só por
//! arquivo, quem usa o disco passa por ela, e por isso todos veem as mesmas mudanças.
//!
//! O que os programas mudam em um arquivo pela memória volta ao disco quando pedem, quando
//! gravam o arquivo de fato (`fsync`) e quando o último deixa de usá-lo.

use crate::io::Locked;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use fs::{FileId, FsError};

/// De onde vêm os quadros e o conteúdo dos arquivos. O que lê ou grava pode ceder a vez.
pub trait Backing: Sync {
    /// Quadro zerado.
    fn alloc(&self) -> Option<u64>;
    fn free(&self, frame: u64);
    /// Endereço, para o kernel, dos bytes de um quadro.
    fn bytes(&self, frame: u64) -> *mut u8;
    /// Lê direto do disco, sem olhar as páginas daqui.
    fn load(&self, file: FileId, at: u64, buf: &mut [u8]) -> Result<usize, FsError>;
    /// Grava direto no disco, sem mudar as páginas daqui nem aumentar o arquivo.
    fn store(&self, file: FileId, at: u64, data: &[u8]) -> Result<(), FsError>;
    /// Mantém o arquivo aberto até `close` e devolve o tamanho dele.
    fn open(&self, file: FileId) -> Result<u64, FsError>;
    fn close(&self, file: FileId);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageError {
    /// Depois do fim.
    Beyond,
    NoMemory,
    Disk(FsError),
}

struct State {
    size: u64,
    pages: BTreeMap<u64, u64>,
    /// Páginas de um arquivo mudadas pela memória e ainda não gravadas.
    dirty: BTreeSet<u64>,
    /// Aumenta quando o arquivo muda no disco, para que uma leitura em andamento se repita.
    changes: u64,
    /// Áreas de memória que a mostram.
    views: usize,
    /// Gravações em andamento.
    storing: usize,
}

pub struct Section {
    /// Nunca se repete.
    pub id: u64,
    backing: &'static dyn Backing,
    file: Option<FileId>,
    state: Locked<State>,
}

/// Arquivos mapeados.
static FILES: Locked<BTreeMap<u32, Arc<Section>>> = Locked::new(BTreeMap::new());
/// Algum arquivo pode ter perdido a última área.
static UNUSED: AtomicBool = AtomicBool::new(false);
/// Páginas lidas do disco de uma vez.
const AHEAD: u64 = 16;

impl Section {
    fn new(backing: &'static dyn Backing, file: Option<FileId>, size: u64) -> Arc<Self> {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let state = State { size, pages: BTreeMap::new(), dirty: BTreeSet::new(), changes: 0, views: 0, storing: 0 };
        Arc::new(Self { id: LAST.fetch_add(1, Relaxed) + 1, backing, file, state: Locked::new(state) })
    }

    /// Memória zerada.
    pub fn memory(backing: &'static dyn Backing, size: u64) -> Arc<Self> {
        Self::new(backing, None, size)
    }

    /// Uma área do arquivo `file`, que está aberto.
    pub fn view_file(backing: &'static dyn Backing, file: FileId) -> Result<View, FsError> {
        if let Some(s) = of(file) {
            return Ok(View::new(&s));
        }
        let size = backing.open(file)?;
        // A abertura pode ter cedido a vez.
        if let Some(s) = of(file) {
            let view = View::new(&s);
            backing.close(file);
            return Ok(view);
        }
        let s = Self::new(backing, Some(file), size);
        FILES.with(|f| f.insert(file.0, s.clone()));
        Ok(View::new(&s))
    }

    pub fn size(&self) -> u64 {
        self.state.with(|s| s.size)
    }

    /// Quadro da página `index`, trazido do disco se preciso.
    pub fn page(&self, index: u64) -> Result<u64, PageError> {
        loop {
            let (found, size, changes) = self.state.with(|s| (s.pages.get(&index).copied(), s.size, s.changes));
            if let Some(frame) = found {
                return Ok(frame);
            }
            let end = size.div_ceil(PAGE);
            if index >= end {
                return Err(PageError::Beyond);
            }
            let Some(file) = self.file else {
                let frame = self.backing.alloc().ok_or(PageError::NoMemory)?;
                self.state.with(|s| s.pages.insert(index, frame));
                return Ok(frame);
            };
            let mut data = alloc::vec![0; ((end - index).min(AHEAD) * PAGE) as usize];
            self.backing.load(file, index * PAGE, &mut data).map_err(PageError::Disk)?;
            if self.state.with(|s| s.changes != changes) {
                continue; // foi gravado enquanto era lido
            }
            for (i, part) in (index..).zip(data.chunks(PAGE as usize)) {
                if self.state.with(|s| s.pages.contains_key(&i)) {
                    continue;
                }
                let Some(frame) = self.backing.alloc() else { break };
                // SAFETY: quadro inteiro e ainda só nosso.
                unsafe { self.backing.bytes(frame).copy_from_nonoverlapping(part.as_ptr(), part.len()) };
                self.state.with(|s| s.pages.insert(i, frame));
            }
            return self.state.with(|s| s.pages.get(&index).copied()).ok_or(PageError::NoMemory);
        }
    }

    /// Passa por cada trecho de `at..at + len` que está em uma página presente: posição na
    /// memória de quem chama, bytes no quadro e tamanho.
    fn present(&self, at: u64, len: usize, mut f: impl FnMut(usize, *mut u8, usize)) {
        self.state.with(|s| {
            let Some(end) = at.checked_add(len as u64).filter(|_| len > 0) else { return };
            for (&i, &frame) in s.pages.range(at / PAGE..end.div_ceil(PAGE)) {
                let (from, to) = ((i * PAGE).max(at), (i * PAGE + PAGE).min(end));
                // SAFETY: fica dentro do quadro.
                let bytes = unsafe { self.backing.bytes(frame).add((from % PAGE) as usize) };
                f((from - at) as usize, bytes, (to - from) as usize);
            }
        });
    }

    fn copy_present(&self, at: u64, buf: &mut [u8]) {
        let out = buf.as_mut_ptr();
        // SAFETY: `present` só passa trechos dentro de `buf` e de um quadro. Programas podem
        // mudar estes bytes durante a cópia, e então recebem uma mistura, como em qualquer
        // leitura simultânea.
        self.present(at, buf.len(), |i, bytes, n| unsafe { out.add(i).copy_from_nonoverlapping(bytes, n) });
    }

    /// Lê até o fim. Páginas nunca usadas valem zero.
    pub fn read(&self, at: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let n = self.size().saturating_sub(at).min(buf.len() as u64) as usize;
        let buf = &mut buf[..n];
        buf.fill(0);
        if let Some(file) = self.file {
            self.backing.load(file, at, buf)?;
        }
        self.copy_present(at, buf);
        Ok(n)
    }

    /// Escreve em uma que é só memória, aumentando-a se preciso.
    pub fn write(&self, at: u64, data: &[u8]) -> Result<(), FsError> {
        let end = at.checked_add(data.len() as u64).filter(|&e| e <= i64::MAX as u64).ok_or(FsError::TooLarge)?;
        if self.file.is_some() {
            return Err(FsError::Denied);
        }
        if data.is_empty() {
            return Ok(());
        }
        if end > self.size() {
            self.resize(end);
        }
        for i in at / PAGE..end.div_ceil(PAGE) {
            self.page(i).map_err(|_| FsError::NoSpace)?;
        }
        self.patch(at, data);
        Ok(())
    }

    fn patch(&self, at: u64, data: &[u8]) {
        // SAFETY: ver `copy_present`.
        self.present(at, data.len(), |i, bytes, n| unsafe { bytes.copy_from_nonoverlapping(data.as_ptr().add(i), n) });
    }

    /// Muda o tamanho. O que passar do fim é perdido, mas uma página que algum programa ainda
    /// tem na memória fica com ele, zerada.
    pub fn resize(&self, size: u64) {
        let gone = self.state.with(|s| {
            let old = core::mem::replace(&mut s.size, size);
            s.changes += 1;
            let cut = old.min(size);
            if let Some(&frame) = s.pages.get(&(cut / PAGE)) {
                let from = (cut % PAGE) as usize;
                // SAFETY: do ponto até o fim do quadro.
                unsafe { self.backing.bytes(frame).add(from).write_bytes(0, PAGE as usize - from) };
            }
            let first = size.div_ceil(PAGE);
            let _ = s.dirty.split_off(&first);
            if s.views == 0 {
                return s.pages.split_off(&first);
            }
            for &frame in s.pages.range(first..).map(|p| p.1) {
                // SAFETY: quadro inteiro.
                unsafe { self.backing.bytes(frame).write_bytes(0, PAGE as usize) };
            }
            BTreeMap::new()
        });
        gone.into_values().for_each(|f| self.backing.free(f));
    }

    /// A página `index` foi mudada pela memória.
    pub fn touched(&self, index: u64) {
        if self.file.is_some() {
            self.state.with(|s| s.dirty.insert(index));
        }
    }

    /// Grava no arquivo as páginas mudadas de que já se sabe.
    pub fn flush(&self) -> Result<(), FsError> {
        let Some(file) = self.file else { return Ok(()) };
        let mut result = Ok(());
        self.state.with(|s| s.storing += 1);
        while let Some((i, size)) = self.state.with(|s| Some((s.dirty.pop_first()?, s.size))) {
            let at = i * PAGE;
            let mut data: Vec<u8> = alloc::vec![0; size.saturating_sub(at).min(PAGE) as usize];
            if data.is_empty() {
                continue;
            }
            self.copy_present(at, &mut data);
            if let Err(e) = self.backing.store(file, at, &data) {
                result = Err(e);
            }
        }
        self.state.with(|s| s.storing -= 1);
        result
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        let pages = self.state.with(|s| core::mem::take(&mut s.pages));
        pages.into_values().for_each(|f| self.backing.free(f));
    }
}

/// Uma área de memória que mostra uma `Section`.
pub struct View(Arc<Section>);

impl View {
    pub fn new(section: &Arc<Section>) -> Self {
        section.state.with(|s| s.views += 1);
        Self(section.clone())
    }
}
impl Clone for View {
    fn clone(&self) -> Self {
        Self::new(&self.0)
    }
}
impl core::ops::Deref for View {
    type Target = Arc<Section>;
    fn deref(&self) -> &Arc<Section> {
        &self.0
    }
}
impl Drop for View {
    fn drop(&mut self) {
        if self.0.state.with(|s| {
            s.views -= 1;
            s.views == 0
        }) && self.0.file.is_some()
        {
            UNUSED.store(true, Relaxed);
        }
    }
}

fn of(file: FileId) -> Option<Arc<Section>> {
    FILES.with(|f| f.get(&file.0).cloned())
}

/// O disco devolveu `buf`, que estava em `at`: completa com o que mudou só na memória.
pub fn overlay(file: FileId, at: u64, buf: &mut [u8]) {
    if let Some(s) = of(file) {
        s.copy_present(at, buf);
    }
}

/// `data` acabou de ser gravado em `at`.
pub fn written(file: FileId, at: u64, data: &[u8]) {
    let Some(s) = of(file) else { return };
    let end = at.saturating_add(data.len() as u64);
    if end > s.size() {
        s.resize(end);
    }
    s.state.with(|s| s.changes += 1);
    s.patch(at, data);
}

/// O arquivo mudou de tamanho.
pub fn resized(file: FileId, size: u64) {
    if let Some(s) = of(file) {
        s.resize(size);
    }
}

/// Grava e larga os arquivos que nenhum programa mostra mais. Pode ceder a vez.
pub fn settle() {
    while UNUSED.swap(false, Relaxed) {
        let idle = |s: &Arc<Section>| s.state.with(|s| s.views == 0 && s.storing == 0);
        let unused: Vec<_> = FILES.with(|f| f.values().filter(|s| idle(s)).cloned().collect());
        for s in unused {
            let (Some(file), backing) = (s.file, s.backing) else { continue };
            // Sem a quem avisar de um erro: o programa que queria saber usa `msync`.
            let _ = s.flush();
            // Alguém pode ter voltado a usá-lo enquanto o disco trabalhava; se já saiu, a
            // volta seguinte cuida disso.
            let done = FILES.with(|f| {
                let done = idle(&s) && s.state.with(|s| s.dirty.is_empty()) && f.contains_key(&file.0);
                if done {
                    f.remove(&file.0);
                }
                done
            });
            if done {
                drop(s);
                backing.close(file);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Frames;

    const P: usize = PAGE as usize;

    fn bytes(s: &Section, at: u64, n: usize) -> Vec<u8> {
        let mut b = vec![0xee; n];
        let n = s.read(at, &mut b).unwrap();
        b.truncate(n);
        b
    }

    #[test]
    fn memory_grows_shrinks_and_forgets() {
        let b = Frames::leak();
        let s = Section::memory(b, 0);
        assert_eq!(s.page(0), Err(PageError::Beyond));
        s.write(P as u64 - 2, b"abcd").unwrap();
        assert_eq!((s.size(), b.used()), (P as u64 + 2, 2));
        assert_eq!(bytes(&s, P as u64 - 3, 99), b"\0abcd");
        s.resize(P as u64 - 1);
        assert_eq!(b.used(), 1);
        s.resize(3 * P as u64);
        assert_eq!(bytes(&s, P as u64 - 2, 4), b"a\0\0\0");
        // Com alguém vendo, a página fica, mas zerada.
        let view = View::new(&s);
        s.write(P as u64, b"x").unwrap();
        s.resize(1);
        assert_eq!(b.used(), 2);
        s.resize(2 * P as u64);
        assert_eq!(bytes(&s, P as u64, 1), [0]);
        assert_eq!(s.write(u64::MAX - 1, b"abc"), Err(FsError::TooLarge));
        drop(s);
        assert_eq!(b.used(), 2);
        drop(view);
        assert_eq!(b.used(), 0);
    }

    #[test]
    fn a_file_has_one_section_and_goes_back_to_disk() {
        let _alone = crate::testing::FILES.lock().unwrap();
        let b = Frames::leak();
        let file = FileId(0x100_0001);
        b.put(file, vec![1; 20 * P + 5]);
        let view = Section::view_file(b, file).unwrap();
        let other = Section::view_file(b, file).unwrap();
        assert_eq!((view.id, b.opens(file)), (other.id, 1));
        let frame = view.page(0).unwrap();
        assert_eq!((b.used(), other.page(0), view.page(21)), (16, Ok(frame), Err(PageError::Beyond)));
        // Muda pela memória: quem lê pelo disco vê, e só depois vai para ele.
        unsafe { b.bytes(frame).write(7) };
        view.touched(0);
        let mut got = [1; 2];
        overlay(file, 0, &mut got);
        assert_eq!((got, b.get(file)[0]), ([7, 1], 1));
        // Gravar pelo disco aparece na memória.
        let write = |at, data: &[u8]| {
            b.store(file, at, data).unwrap();
            written(file, at, data);
        };
        write(1, b"z");
        assert_eq!(bytes(&view, 0, 3), [7, b'z', 1]);
        write(20 * P as u64 + 5, b"fim");
        assert_eq!(view.size(), 20 * P as u64 + 8);
        view.flush().unwrap();
        assert_eq!(b.get(file)[0], 7);
        // Um pedaço além do fim não vai para o disco.
        let last = view.page(20).unwrap();
        unsafe { b.bytes(last).add(100).write(9) };
        view.touched(20);
        drop(view);
        settle();
        assert_eq!(b.opens(file), 1);
        drop(other);
        settle();
        assert_eq!((b.opens(file), b.used(), b.get(file).len()), (0, 0, 20 * P + 8));
        overlay(file, 0, &mut got); // já não há nada a completar
    }

    #[test]
    fn no_memory() {
        let b = Frames::leak();
        b.limit(1);
        let s = Section::memory(b, 2 * P as u64);
        assert!(s.page(1).is_ok());
        assert_eq!((s.page(0), s.write(0, b"a")), (Err(PageError::NoMemory), Err(FsError::NoSpace)));
    }
}
