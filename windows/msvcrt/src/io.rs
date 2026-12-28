//! Descritores (`_open`, `_read`...) e, sobre eles, os fluxos `FILE`.
//!
//! O fluxo de número N usa o descritor N. O que está em memória é sempre o conteúdo
//! real do arquivo; a troca entre `\n` e `\r\n` do modo texto é feita byte a byte na
//! entrada e na saída da memória, e assim as posições são exatas nos dois modos.

use crate::*;
use apoio::lock::Guard;
use apoio::{cstr, wstr};

/// Mesmo tamanho da `FILE` pública do MinGW, que indexa a tabela por conta própria.
#[repr(C)]
pub struct File([u64; 6]);
const EOF: i32 = -1;
const BUFFER: usize = 4096;
const MAX: usize = 512;

static FILES: Global<[File; MAX]> = Global::new([const { File([0; 6]) }; MAX]);

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Nothing,
    Reading,
    Writing,
}

#[derive(Clone, Copy)]
struct Stream {
    /// Descritor: 0 = livre (nenhum handle vale 0).
    handle: u64,
    text: bool,
    console: bool,
    pipe: bool,
    /// Fluxo.
    open: bool,
    read: bool,
    write: bool,
    unbuffered: bool,
    eof: bool,
    error: bool,
    doing: Doing,
    pushed: Option<u8>,
    /// Unidade de UTF-16 devolvida, ou a segunda metade de um par.
    pushed_wide: Option<u16>,
    data: *mut u8,
    at: usize,
    len: usize,
}
const FREE: Stream = Stream {
    handle: 0,
    text: false,
    console: false,
    pipe: false,
    open: false,
    read: false,
    write: false,
    unbuffered: false,
    eof: false,
    error: false,
    doing: Doing::Nothing,
    pushed: None,
    pushed_wide: None,
    data: null_mut(),
    at: 0,
    len: 0,
};
/// Protege a tabela e todos os fluxos.
static LOCK: Section = Section::new();
pub fn lock() -> Guard<'static> {
    LOCK.lock()
}

pub fn unlock() {
    LOCK.release();
}

struct Table([Stream; MAX]);
static TABLE: Global<Table> = Global::new(Table([FREE; MAX]));

/// Prepara os três fluxos padrão. Chamado antes de qualquer uso da tabela.
fn table() -> &'static mut Table {
    // SAFETY: quem chama segura `LOCK`; as funções deste módulo não guardam a referência
    // enquanto chamam outra que também a peça.
    let t = unsafe { TABLE.get() };
    if t.0[0].handle == 0 && t.0[1].handle == 0 {
        for (i, which) in [-10i32, -11, -12].into_iter().enumerate() {
            // SAFETY: chamadas simples.
            let handle = unsafe { k32::GetStdHandle(which as u32) };
            let (console, pipe) = kind(handle);
            t.0[i] = Stream {
                handle,
                console,
                pipe,
                text: true,
                open: true,
                read: i == 0,
                write: i != 0,
                unbuffered: i == 2,
                ..FREE
            };
        }
    }
    t
}

/// Se um handle é um dispositivo, como o console, ou um cano.
fn kind(handle: u64) -> (bool, bool) {
    // SAFETY: chamada simples.
    let kind = unsafe { k32::GetFileType(handle) };
    (kind == 2, kind == 3)
}

fn descriptor(fd: i32) -> Option<&'static mut Stream> {
    let s = usize::try_from(fd).ok().and_then(|i| table().0.get_mut(i)).filter(|s| s.handle != 0);
    if s.is_none() {
        set_errno(EBADF);
    }
    s
}

fn number(f: *mut File) -> Option<usize> {
    let offset = f.addr().wrapping_sub(FILES.ptr().addr());
    (offset.is_multiple_of(size_of::<File>()) && offset < MAX * size_of::<File>()).then(|| offset / size_of::<File>())
}
fn stream(f: *mut File) -> Option<&'static mut Stream> {
    descriptor(number(f).map_or(-1, |n| n as i32)).filter(|s| s.open)
}
fn file(fd: i32) -> *mut File {
    FILES.ptr().cast::<File>().wrapping_add(fd as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn __iob_func() -> *mut File {
    FILES.ptr().cast()
}
fn stdout() -> *mut File {
    file(1)
}

/// Traduz o erro do Windows para `errno` e devolve `false`.
pub fn failed() -> bool {
    // SAFETY: sem argumentos.
    set_errno(match unsafe { k32::GetLastError() } {
        2 | 3 | 15 | 18 | 53 | 123 => ENOENT,
        4 => 24,                // EMFILE
        5 | 19 | 32 | 33 => 13, // EACCES
        6 => EBADF,
        8 => ENOMEM,
        80 | 183 => 17,   // EEXIST
        112 => 28,        // ENOSPC
        145 => 41,        // ENOTEMPTY
        109 | 232 => 32,  // EPIPE
        193 => 8,         // ENOEXEC
        223 => 27,        // EFBIG
        267 => 20,        // ENOTDIR
        1117 | 1393 => 5, // EIO
        _ => EINVAL,
    });
    false
}

fn write_all(handle: u64, data: &[u8]) -> bool {
    let mut done = 0;
    // SAFETY: dados válidos.
    data.is_empty()
        || unsafe { k32::WriteFile(handle, data.as_ptr(), data.len() as u32, &mut done, null_mut()) != 0 }
        || failed()
}
/// `waits`: a leitura pode demorar, por ser do teclado ou de um cano.
fn read_some(handle: u64, waits: bool, p: *mut u8, len: usize) -> Option<usize> {
    let mut done = 0;
    // SAFETY: quem chama garante a área.
    let mut read = || unsafe { k32::ReadFile(handle, p, len as u32, &mut done, null_mut()) };
    // Quem espera não pode impedir as outras threads de escrever.
    let ok = if waits { LOCK.unlocked(read) } else { read() };
    // SAFETY: sem argumentos.
    if ok == 0 && unsafe { k32::GetLastError() } != BROKEN_PIPE {
        failed();
        return None;
    }
    // Sem ninguém do outro lado, o cano chegou ao fim.
    Some(done as usize)
}
fn seek_handle(handle: u64, distance: i64, method: u32) -> Option<i64> {
    let mut to = 0;
    // SAFETY: variável local.
    if unsafe { k32::SetFilePointerEx(handle, distance, &mut to, method) } == 0 {
        failed();
        return None;
    }
    Some(to as i64)
}

pub fn raw_error(text: &[u8]) {
    let _guard = lock();
    write_all(table().0[2].handle, text);
}

impl Stream {
    /// Entrega ao arquivo o que falta gravar.
    fn flush(&mut self) -> bool {
        if self.doing != Doing::Writing {
            return true;
        }
        let n = core::mem::take(&mut self.len);
        self.doing = Doing::Nothing;
        // SAFETY: área de `BUFFER` bytes deste fluxo.
        let ok = n == 0 || write_all(self.handle, unsafe { core::slice::from_raw_parts(self.data, n) });
        self.error |= !ok;
        ok
    }

    /// Descarta o que foi lido adiantado, voltando a posição do arquivo.
    fn settle(&mut self) -> bool {
        let ahead = self.len - self.at + usize::from(self.pushed.is_some());
        let reading = self.doing == Doing::Reading;
        if !reading {
            return self.flush();
        }
        (self.at, self.len, self.pushed, self.doing) = (0, 0, None, Doing::Nothing);
        self.pushed_wide = None;
        ahead == 0 || self.console || self.pipe || seek_handle(self.handle, -(ahead as i64), 1).is_some()
    }

    fn prepare(&mut self, doing: Doing) -> bool {
        let allowed = if doing == Doing::Reading { self.read } else { self.write };
        if !allowed {
            set_errno(EBADF);
            self.error = true;
            return false;
        }
        if self.data.is_null() {
            self.data = malloc(BUFFER);
            if self.data.is_null() {
                return false;
            }
        }
        if self.doing != doing && self.doing != Doing::Nothing && !self.settle() {
            return false;
        }
        self.doing = doing;
        true
    }

    fn put(&mut self, b: u8) -> bool {
        if self.len == BUFFER && !(self.flush() && self.prepare(Doing::Writing)) {
            return false;
        }
        // SAFETY: `len < BUFFER`.
        unsafe { self.data.add(self.len).write(b) };
        self.len += 1;
        true
    }

    fn write(&mut self, data: &[u8]) -> bool {
        if !self.prepare(Doing::Writing) {
            return false;
        }
        self.pushed_wide = None;
        for &b in data {
            if b == b'\n' && self.text && !self.put(b'\r') || !self.put(b) {
                return false;
            }
            // No console, entrega por linha.
            if b == b'\n' && self.console && !(self.flush() && self.prepare(Doing::Writing)) {
                return false;
            }
        }
        !self.unbuffered || self.flush()
    }

    /// Próximo byte real do arquivo, sem consumi-lo.
    fn peek(&mut self) -> Option<u8> {
        if self.at == self.len {
            (self.at, self.len) = (0, 0);
            let limit = if self.console { 256 } else { BUFFER };
            match read_some(self.handle, self.console || self.pipe, self.data, limit) {
                Some(0) => self.eof = true,
                Some(n) => self.len = n,
                None => self.error = true,
            }
            if self.len == 0 {
                return None;
            }
        }
        // SAFETY: `at < len <= BUFFER`.
        Some(unsafe { self.data.add(self.at).read() })
    }

    fn read(&mut self) -> Option<u8> {
        if !self.prepare(Doing::Reading) {
            return None;
        }
        if let Some(b) = self.pushed.take() {
            return Some(b);
        }
        if self.console && self.at == self.len {
            // Perguntas escritas sem fim de linha aparecem antes da espera.
            // SAFETY: outro item da tabela, já preparada; este fluxo é de leitura.
            unsafe { (*(&raw mut (*TABLE.ptr()).0[1])).flush() };
        }
        let b = self.peek()?;
        self.at += 1;
        if b == b'\r' && self.text {
            if self.peek() == Some(b'\n') {
                self.at += 1;
                return Some(b'\n');
            }
            // Um `\r` no fim do arquivo ainda é entregue antes do fim.
            self.eof = false;
        }
        Some(b)
    }

    /// Posição lógica: a do arquivo, menos o lido adiantado ou mais o não gravado.
    fn tell(&self) -> Option<i64> {
        let at = seek_handle(self.handle, 0, 1)?;
        Some(match self.doing {
            Doing::Writing => at + self.len as i64,
            Doing::Reading => at - (self.len - self.at) as i64 - i64::from(self.pushed.is_some()),
            Doing::Nothing => at,
        })
    }
}

pub fn flush_all() -> bool {
    let _guard = lock();
    let mut ok = true;
    for s in table().0.iter_mut().filter(|s| s.open) {
        ok &= s.flush();
    }
    ok
}

/// Usada pela família `printf`.
pub fn write(f: *mut File, data: &[u8]) -> bool {
    stream(f).is_some_and(|s| s.write(data))
}

/// ERROR_BROKEN_PIPE
const BROKEN_PIPE: u32 = 109;

fn status(ok: bool, value: i32) -> i32 {
    if ok { value } else { EOF }
}

// ---- abrir e fechar ----

const O_WRONLY: i32 = 1;
const O_RDWR: i32 = 2;
const O_APPEND: i32 = 8;
const O_TEMPORARY: i32 = 0x40;
const O_CREAT: i32 = 0x100;
const O_TRUNC: i32 = 0x200;
const O_EXCL: i32 = 0x400;
const O_NOINHERIT: i32 = 0x80;
pub const O_BINARY: i32 = 0x8000;

/// SECURITY_ATTRIBUTES: os programas novos recebem o handle, salvo pedido em contrário.
#[repr(C)]
struct Security([usize; 3]);
impl Security {
    fn new(flags: i32) -> Self {
        Self([24, 0, usize::from(flags & O_NOINHERIT == 0)])
    }
    fn at(&self) -> usize {
        (&raw const self.0).addr()
    }
}

fn open_descriptor(flags: i32, create: impl FnOnce(u32, u32, u32) -> u64) -> i32 {
    let t = table();
    let Some(i) = (3..MAX).find(|&i| t.0[i].handle == 0) else {
        set_errno(24); // EMFILE
        return -1;
    };
    let mut access = match flags & 3 {
        O_WRONLY => 0x4000_0000,
        O_RDWR => 0xc000_0000,
        _ => 0x8000_0000u32,
    };
    if flags & O_APPEND != 0 {
        // Só FILE_APPEND_DATA: o kernel põe cada escrita no fim.
        access = access & 0x8000_0000 | 4;
    }
    let disposition = match (flags & O_CREAT != 0, flags & O_TRUNC != 0) {
        (true, _) if flags & O_EXCL != 0 => 1,
        (true, true) => 2,
        (true, false) => 4,
        (false, true) => 5,
        (false, false) => 3,
    };
    let attributes = if flags & O_TEMPORARY != 0 { 0x0400_0080 } else { 0x80 };
    let handle = create(access, disposition, attributes);
    if handle == u64::MAX {
        failed();
        return -1;
    }
    let (console, pipe) = kind(handle);
    t.0[i] = Stream { handle, console, pipe, text: flags & O_BINARY == 0, ..FREE };
    i as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _open(path: *const u8, flags: i32) -> i32 {
    let _guard = lock();
    let security = Security::new(flags);
    // SAFETY: contrato da função.
    open_descriptor(flags, |access, how, attributes| unsafe {
        k32::CreateFileA(path, access, 3, security.at(), how, attributes, 0)
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wopen(path: *const u16, flags: i32) -> i32 {
    let _guard = lock();
    let security = Security::new(flags);
    // SAFETY: idem.
    open_descriptor(flags, |access, how, attributes| unsafe {
        k32::CreateFileW(path, access, 3, security.at(), how, attributes, 0)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn _close(fd: i32) -> i32 {
    let _guard = lock();
    let Some(s) = descriptor(fd) else { return -1 };
    let s = core::mem::replace(s, FREE);
    // SAFETY: a área veio de `malloc`, e o descritor já saiu da tabela.
    unsafe {
        free(s.data);
        status(k32::CloseHandle(s.handle) != 0 || failed(), 0)
    }
}

/// Interpreta `r`, `w+b`, `a`... Devolve as opções de `_open`.
fn mode(text: impl Iterator<Item = u8> + Clone) -> Option<i32> {
    let mut flags = match text.clone().next()? {
        b'r' => 0,
        b'w' => O_WRONLY | O_CREAT | O_TRUNC,
        b'a' => O_WRONLY | O_CREAT | O_APPEND,
        _ => return None,
    };
    for c in text.skip(1) {
        match c {
            b'+' => flags = flags & !3 | O_RDWR,
            b'b' => flags |= O_BINARY,
            b'x' => flags |= O_EXCL,
            b'N' => flags |= O_NOINHERIT,
            b',' => break,
            _ => {}
        }
    }
    // SAFETY: variável exportada; uma só thread.
    Some(flags | unsafe { (&raw const start::_fmode).read() } & O_BINARY)
}

pub fn attach(fd: i32, flags: i32) -> *mut File {
    let Some(s) = descriptor(fd) else { return null_mut() };
    (s.open, s.read, s.write) = (true, flags & 3 != O_WRONLY, flags & 3 != 0);
    file(fd)
}

unsafe fn open_stream(m: Option<i32>, open: impl FnOnce(i32) -> i32) -> *mut File {
    let Some(flags) = m else {
        set_errno(EINVAL);
        return null_mut();
    };
    match open(flags) {
        -1 => null_mut(),
        fd => attach(fd, flags),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fopen(path: *const u8, m: *const u8) -> *mut File {
    let _guard = lock();
    // SAFETY: contrato da função.
    unsafe { open_stream(mode(cstr(m).iter().copied()), |flags| _open(path, flags)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fopen64(path: *const u8, m: *const u8) -> *mut File {
    let _guard = lock();
    // SAFETY: idem.
    unsafe { fopen(path, m) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _wfopen(path: *const u16, m: *const u16) -> *mut File {
    let _guard = lock();
    // SAFETY: idem.
    unsafe { open_stream(mode(wstr(m).iter().map(|&c| c as u8)), |flags| _wopen(path, flags)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _fdopen(fd: i32, m: *const u8) -> *mut File {
    let _guard = lock();
    // SAFETY: idem.
    match mode(unsafe { cstr(m) }.iter().copied()) {
        Some(flags) => {
            if flags & O_BINARY != 0 {
                _setmode(fd, O_BINARY);
            }
            attach(fd, flags)
        }
        None => null_mut(),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn fclose(f: *mut File) -> i32 {
    let _guard = lock();
    let Some(s) = stream(f) else { return EOF };
    let ok = s.flush();
    status(_close(_fileno(f)) == 0 && ok, 0)
}

// ---- descritores ----

/// Leitura e escrita pelo descritor não passam pela memória do fluxo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _read(fd: i32, out: *mut u8, len: u32) -> i32 {
    let _guard = lock();
    let Some(s) = descriptor(fd) else { return -1 };
    let Some(n) = read_some(s.handle, s.console || s.pipe, out, len as usize) else { return -1 };
    if !s.text || n == 0 {
        return n as i32;
    }
    // SAFETY: contrato da função: `len` bytes, dos quais `n` foram lidos.
    let data = unsafe { core::slice::from_raw_parts_mut(out, n) };
    let mut kept = 0;
    for i in 0..n {
        let pair = data[i] == b'\r'
            && match data.get(i + 1) {
                Some(&b) => b == b'\n',
                None => {
                    // O par pode estar partido entre duas leituras.
                    let mut b = 0;
                    let got = !s.pipe && read_some(s.handle, s.console, &mut b, 1) == Some(1);
                    if got && !s.console {
                        seek_handle(s.handle, -1, 1);
                    }
                    got && b == b'\n' && !s.console
                }
            };
        if !pair {
            data[kept] = data[i];
            kept += 1;
        }
    }
    if kept == 0 {
        // Só havia um `\r` cujo `\n` ficou para a próxima leitura.
        // SAFETY: idem.
        return unsafe { _read(fd, out, len) };
    }
    kept as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _write(fd: i32, p: *const u8, len: u32) -> i32 {
    let _guard = lock();
    let Some(s) = descriptor(fd) else { return -1 };
    if len == 0 {
        return 0;
    }
    // SAFETY: contrato da função.
    let data = unsafe { core::slice::from_raw_parts(p, len as usize) };
    if s.pipe && !s.text {
        // Quem lê o cano pode ser outra thread deste programa, que também usa a tabela.
        let handle = s.handle;
        return status(LOCK.unlocked(|| write_all(handle, data)), len as i32);
    }
    if !s.text {
        return status(write_all(s.handle, data), len as i32);
    }
    let mut buf = [0u8; 1024];
    let mut n = 0;
    for &b in data {
        if n + 2 > buf.len() {
            if !write_all(s.handle, &buf[..n]) {
                return -1;
            }
            n = 0;
        }
        if b == b'\n' {
            buf[n] = b'\r';
            n += 1;
        }
        buf[n] = b;
        n += 1;
    }
    status(write_all(s.handle, &buf[..n]), len as i32)
}
#[unsafe(no_mangle)]
pub extern "C" fn _lseeki64(fd: i32, offset: i64, whence: i32) -> i64 {
    let _guard = lock();
    descriptor(fd).and_then(|s| seek_handle(s.handle, offset, whence as u32)).unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub extern "C" fn _lseek(fd: i32, offset: i32, whence: i32) -> i32 {
    let _guard = lock();
    i32::try_from(_lseeki64(fd, offset.into(), whence)).unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub extern "C" fn _telli64(fd: i32) -> i64 {
    let _guard = lock();
    _lseeki64(fd, 0, 1)
}
#[unsafe(no_mangle)]
pub extern "C" fn _setmode(fd: i32, flags: i32) -> i32 {
    let _guard = lock();
    let Some(s) = descriptor(fd) else { return -1 };
    let old = if s.text { 0x4000 } else { O_BINARY };
    s.text = flags & O_BINARY == 0;
    old
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_osfhandle(fd: i32) -> i64 {
    let _guard = lock();
    descriptor(fd).map_or(-1, |s| s.handle as i64)
}
#[unsafe(no_mangle)]
pub extern "C" fn _commit(fd: i32) -> i32 {
    let _guard = lock();
    // SAFETY: handle da tabela.
    descriptor(fd).map_or(-1, |s| status(unsafe { k32::FlushFileBuffers(s.handle) } != 0 || failed(), 0))
}
#[unsafe(no_mangle)]
pub extern "C" fn _chsize_s(fd: i32, size: i64) -> i32 {
    let _guard = lock();
    let Some(h) = descriptor(fd).map(|s| s.handle) else { return EBADF };
    let Some(old) = seek_handle(h, 0, 1) else { return EINVAL };
    // SAFETY: handle da tabela.
    let ok = seek_handle(h, size, 0).is_some() && (unsafe { k32::SetEndOfFile(h) } != 0 || failed());
    seek_handle(h, old, 0);
    // SAFETY: variável desta DLL.
    if ok { 0 } else { unsafe { _errno().read() } }
}
#[unsafe(no_mangle)]
pub extern "C" fn _isatty(fd: i32) -> i32 {
    let _guard = lock();
    descriptor(fd).map_or(0, |s| i32::from(s.console) * 0x40)
}

// ---- fluxos ----

#[unsafe(no_mangle)]
pub extern "C" fn fputc(c: i32, f: *mut File) -> i32 {
    let _guard = lock();
    status(write(f, &[c as u8]), c & 0xff)
}
#[unsafe(no_mangle)]
pub extern "C" fn putc(c: i32, f: *mut File) -> i32 {
    let _guard = lock();
    fputc(c, f)
}
#[unsafe(no_mangle)]
pub extern "C" fn putchar(c: i32) -> i32 {
    let _guard = lock();
    fputc(c, stdout())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fputs(s: *const u8, f: *mut File) -> i32 {
    let _guard = lock();
    // SAFETY: contrato da função.
    status(write(f, unsafe { cstr(s) }), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puts(s: *const u8) -> i32 {
    let _guard = lock();
    // SAFETY: idem.
    status(write(stdout(), unsafe { cstr(s) }) && write(stdout(), b"\n"), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fwrite(p: *const u8, size: usize, n: usize, f: *mut File) -> usize {
    let _guard = lock();
    let total = size.saturating_mul(n);
    if total == 0 {
        return 0;
    }
    // SAFETY: contrato da função.
    if write(f, unsafe { core::slice::from_raw_parts(p, total) }) { n } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fread(p: *mut u8, size: usize, n: usize, f: *mut File) -> usize {
    let _guard = lock();
    let total = size.saturating_mul(n);
    let Some(s) = stream(f) else { return 0 };
    let mut done = 0;
    while done < total {
        let Some(b) = s.read() else { break };
        // SAFETY: contrato da função.
        unsafe { p.add(done).write(b) };
        done += 1;
    }
    done.checked_div(size).unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "C" fn fflush(f: *mut File) -> i32 {
    let _guard = lock();
    status(if f.is_null() { flush_all() } else { stream(f).is_some_and(|s| s.flush()) }, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn setvbuf(f: *mut File, _buf: *mut u8, mode: i32, _size: usize) -> i32 {
    let _guard = lock();
    const NONE: i32 = 4;
    stream(f).map_or(-1, |s| {
        s.unbuffered = mode == NONE;
        0
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn setbuf(f: *mut File, buf: *mut u8) {
    let _guard = lock();
    setvbuf(f, buf, if buf.is_null() { 4 } else { 0 }, BUFFER);
}

#[unsafe(no_mangle)]
pub extern "C" fn fgetc(f: *mut File) -> i32 {
    let _guard = lock();
    stream(f).and_then(Stream::read).map_or(EOF, i32::from)
}
#[unsafe(no_mangle)]
pub extern "C" fn getc(f: *mut File) -> i32 {
    let _guard = lock();
    fgetc(f)
}
#[unsafe(no_mangle)]
pub extern "C" fn getchar() -> i32 {
    let _guard = lock();
    fgetc(__iob_func())
}
#[unsafe(no_mangle)]
pub extern "C" fn ungetc(c: i32, f: *mut File) -> i32 {
    let _guard = lock();
    let Some(s) = stream(f) else { return EOF };
    if c == EOF || s.pushed.is_some() || !s.prepare(Doing::Reading) {
        return EOF;
    }
    (s.pushed, s.eof) = (Some(c as u8), false);
    c & 0xff
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fgets(out: *mut u8, cap: i32, f: *mut File) -> *mut u8 {
    let _guard = lock();
    let Some(s) = stream(f) else { return null_mut() };
    let mut n = 0;
    while n + 1 < cap {
        let Some(b) = s.read() else { break };
        // SAFETY: contrato da função.
        unsafe { out.add(n as usize).write(b) };
        n += 1;
        if b == b'\n' {
            break;
        }
    }
    if n == 0 {
        return null_mut();
    }
    // SAFETY: `n < cap`.
    unsafe { out.add(n as usize).write(0) };
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn _fseeki64(f: *mut File, offset: i64, whence: i32) -> i32 {
    let _guard = lock();
    let Some(s) = stream(f) else { return -1 };
    // `settle` põe a posição real no ponto em que o programa pensa estar.
    let ok = s.settle() && seek_handle(s.handle, offset, whence as u32).is_some();
    s.eof &= !ok;
    status(ok, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn fseek(f: *mut File, offset: i32, whence: i32) -> i32 {
    let _guard = lock();
    _fseeki64(f, offset.into(), whence)
}
#[unsafe(no_mangle)]
pub extern "C" fn rewind(f: *mut File) {
    let _guard = lock();
    _fseeki64(f, 0, 0);
    clearerr(f);
}
#[unsafe(no_mangle)]
pub extern "C" fn _ftelli64(f: *mut File) -> i64 {
    let _guard = lock();
    stream(f).and_then(|s| s.tell()).unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub extern "C" fn ftell(f: *mut File) -> i32 {
    let _guard = lock();
    i32::try_from(_ftelli64(f)).unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fgetpos(f: *mut File, out: *mut i64) -> i32 {
    let _guard = lock();
    let at = _ftelli64(f);
    // SAFETY: contrato da função.
    unsafe { out.write(at) };
    status(at >= 0, 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fsetpos(f: *mut File, at: *const i64) -> i32 {
    let _guard = lock();
    // SAFETY: idem.
    _fseeki64(f, unsafe { at.read() }, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn feof(f: *mut File) -> i32 {
    let _guard = lock();
    stream(f).map_or(0, |s| s.eof.into())
}
#[unsafe(no_mangle)]
pub extern "C" fn ferror(f: *mut File) -> i32 {
    let _guard = lock();
    stream(f).map_or(0, |s| s.error.into())
}
#[unsafe(no_mangle)]
pub extern "C" fn clearerr(f: *mut File) {
    let _guard = lock();
    if let Some(s) = stream(f) {
        (s.eof, s.error) = (false, false);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _fileno(f: *mut File) -> i32 {
    let _guard = lock();
    number(f).map_or(-1, |n| n as i32)
}

// Família `printf`. Uma `va_list` do Windows x64 é um ponteiro para palavras de 64
// bits, e quem chama uma função variádica repete números reais nos registradores
// inteiros. Então basta guardar os quatro registradores no espaço de sombra: ali
// começam os argumentos, seguidos dos que já estão na pilha.
macro_rules! variadic {

    ($($name:ident($fixed:literal) => $target:ident;)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "mov [rsp + 8], rcx",
                "mov [rsp + 16], rdx",
                "mov [rsp + 24], r8",
                "mov [rsp + 32], r9",
                "lea rax, [rsp + 8 + 8 * {fixed}]",
                // `rax` é a va_list; entra como o argumento seguinte aos fixos.
                ".if {fixed} == 1",
                "mov rdx, rax",
                ".elseif {fixed} == 2",
                "mov r8, rax",
                ".else",
                "mov r9, rax",
                ".endif",
                "jmp {target}",
                fixed = const $fixed,
                target = sym $target,
            )
        }
    )*};
}
pub(crate) use variadic;
variadic! {
    printf(1) => vprintf;
    fprintf(2) => vfprintf;
    sprintf(2) => vsprintf;
    _snprintf(3) => _vsnprintf;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vfprintf(f: *mut File, fmt: *const u8, args: *const u64) -> i32 {
    let _guard = lock();
    let mut ok = true;
    // SAFETY: contrato da função.
    let n = unsafe { format::format(cstr(fmt), args, false, &mut |b| ok &= write(f, b)) };
    status(ok, n as i32)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vprintf(fmt: *const u8, args: *const u64) -> i32 {
    let _guard = lock();
    // SAFETY: idem.
    unsafe { vfprintf(stdout(), fmt, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vsprintf(out: *mut u8, fmt: *const u8, args: *const u64) -> i32 {
    let mut n = 0;
    // SAFETY: idem; o C não informa o tamanho do destino.
    unsafe {
        format::format(cstr(fmt), args, false, &mut |b| {
            out.add(n).copy_from_nonoverlapping(b.as_ptr(), b.len());
            n += b.len();
        });
        out.add(n).write(0);
    }
    n as i32
}
/// Como no Windows: sem terminador se encher, e -1 se não couber.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vsnprintf(out: *mut u8, cap: usize, fmt: *const u8, args: *const u64) -> i32 {
    let mut n = 0;
    // SAFETY: idem; só escreve abaixo de `cap`.
    let total = unsafe {
        let total = format::format(cstr(fmt), args, false, &mut |b| {
            let part = b.len().min(cap - n);
            out.add(n).copy_from_nonoverlapping(b.as_ptr(), part);
            n += part;
        });
        if n < cap {
            out.add(n).write(0);
        }
        total
    };
    if total > cap { -1 } else { total as i32 }
}

// ---- família nova de `printf` ----
//
// Na biblioteca universal, as funções visíveis são trechos curtos dentro do programa, que
// chamam estas com um conjunto de opções.

/// Escreve no máximo `cap` unidades e conta as que caberiam.
struct Bounded<T> {
    out: *mut T,
    cap: usize,
    at: usize,
}
impl<T: Copy + Default> Bounded<T> {
    fn put(&mut self, items: impl Iterator<Item = T>) {
        for v in items {
            if self.at < self.cap {
                // SAFETY: dentro do espaço informado pelo programa.
                unsafe { self.out.add(self.at).write(v) };
            }
            self.at += 1;
        }
    }
    /// Termina o texto na posição `at`, se houver espaço.
    fn end(&self, at: usize) {
        if at < self.cap {
            // SAFETY: idem.
            unsafe { self.out.add(at).write(T::default()) };
        }
    }
}

/// Um tipo de caractere: `u8` ou `u16`.
trait Unit: Copy + Default {
    const WIDE: bool;
    unsafe fn model(p: *const Self) -> alloc::borrow::Cow<'static, [u8]>;
    fn put(to: &mut Bounded<Self>, text: &[u8]);
}
impl Unit for u8 {
    const WIDE: bool = false;
    unsafe fn model(p: *const u8) -> alloc::borrow::Cow<'static, [u8]> {
        // SAFETY: contrato de quem chama.
        unsafe { cstr(p) }.into()
    }
    fn put(to: &mut Bounded<u8>, text: &[u8]) {
        to.put(text.iter().copied());
    }
}
impl Unit for u16 {
    const WIDE: bool = true;
    unsafe fn model(p: *const u16) -> alloc::borrow::Cow<'static, [u8]> {
        // SAFETY: idem.
        alloc::string::String::from_utf16_lossy(unsafe { wstr(p) }).into_bytes().into()
    }
    fn put(to: &mut Bounded<u16>, text: &[u8]) {
        for c in text.utf8_chunks() {
            to.put(c.valid().encode_utf16());
            if !c.invalid().is_empty() {
                to.put([0xfffd].into_iter());
            }
        }
    }
}
unsafe fn compose<T: Unit>(out: *mut T, cap: usize, fmt: *const T, args: *const u64) -> Bounded<T> {
    let mut to = Bounded { out, cap: if out.is_null() { 0 } else { cap }, at: 0 };
    // SAFETY: contrato das funções que chamam esta.
    unsafe { format::format(&T::model(fmt), args, T::WIDE, &mut |b| T::put(&mut to, b)) };
    to
}

/// Opções: sempre terminar em zero à moda antiga; seguir o C padrão, que devolve o
/// tamanho total quando não cabe.
const NULL_TERMINATE: u64 = 1;
const STANDARD: u64 = 2;

unsafe fn print_to<T: Unit>(options: u64, out: *mut T, cap: usize, fmt: *const T, args: *const u64) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    let to = unsafe { compose(out, cap, fmt, args) };
    if out.is_null() || to.at < cap {
        to.end(to.at);
        return to.at as i32;
    }
    if options & STANDARD != 0 {
        to.end(cap.wrapping_sub(1));
        return to.at as i32;
    }
    if options & NULL_TERMINATE != 0 {
        to.end(cap.wrapping_sub(1));
    }
    // Encheu exatamente: sem terminador, mas sem perda.
    if to.at == cap && options & NULL_TERMINATE == 0 { cap as i32 } else { -1 }
}
/// Não caber é erro: o destino fica vazio e o tratador de parâmetros inválidos é chamado. `max` é o limite de `_TRUNCATE` e parecidos.
unsafe fn print_checked<T: Unit>(out: *mut T, cap: usize, max: usize, fmt: *const T, args: *const u64) -> i32 {
    if out.is_null() || cap == 0 || fmt.is_null() {
        set_errno(EINVAL);
        start::_invalid_parameter_noinfo();
        return -1;
    }
    // SAFETY: idem.
    let to = unsafe { compose(out, cap, fmt, args) };
    if to.at < cap && to.at <= max {
        to.end(to.at);
        return to.at as i32;
    }
    if max < cap {
        to.end(max);
    } else if max == usize::MAX {
        to.end(cap - 1);
    } else {
        to.end(0);
        set_errno(34); // ERANGE
        start::_invalid_parameter_noinfo();
    }
    -1
}
macro_rules! printers {
    ($($plain:ident, $checked:ident, $limited:ident, $positional:ident, $stream:ident, $stream_checked:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $plain(
            options: u64, out: *mut $t, cap: usize, fmt: *const $t, _locale: usize, args: *const u64,
        ) -> i32 {
            // SAFETY: contrato da função.
            unsafe { print_to(options, out, cap, fmt, args) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $checked(
            _options: u64, out: *mut $t, cap: usize, fmt: *const $t, _locale: usize, args: *const u64,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { print_checked(out, cap, usize::MAX - 1, fmt, args) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $positional(
            _options: u64, out: *mut $t, cap: usize, fmt: *const $t, _locale: usize, args: *const u64,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { print_checked(out, cap, usize::MAX - 1, fmt, args) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $limited(
            _options: u64, out: *mut $t, cap: usize, max: usize, fmt: *const $t, _locale: usize, args: *const u64,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { print_checked(out, cap, max, fmt, args) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $stream(
            _options: u64, f: *mut File, fmt: *const $t, _locale: usize, args: *const u64,
        ) -> i32 {
            let _guard = lock();
            let mut ok = true;
            // SAFETY: idem.
            let n = unsafe { format::format(&<$t>::model(fmt), args, <$t>::WIDE, &mut |b| ok &= write(f, b)) };
            status(ok, n as i32)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $stream_checked(
            options: u64, f: *mut File, fmt: *const $t, locale: usize, args: *const u64,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { $stream(options, f, fmt, locale, args) }
        }
    )*};
}
printers! {
    __stdio_common_vsprintf, __stdio_common_vsprintf_s, __stdio_common_vsnprintf_s, __stdio_common_vsprintf_p, __stdio_common_vfprintf, __stdio_common_vfprintf_s: u8;
    __stdio_common_vswprintf, __stdio_common_vswprintf_s, __stdio_common_vsnwprintf_s, __stdio_common_vswprintf_p, __stdio_common_vfwprintf, __stdio_common_vfwprintf_s: u16;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vfwprintf(f: *mut File, fmt: *const u16, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { __stdio_common_vfwprintf(0, f, fmt, 0, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vwprintf(fmt: *const u16, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { vfwprintf(stdout(), fmt, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vsnwprintf(out: *mut u16, cap: usize, fmt: *const u16, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { print_to(0, out, cap, fmt, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vscprintf(fmt: *const u8, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { print_to(0, null_mut(), 0, fmt, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vscwprintf(fmt: *const u16, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { print_to(0, null_mut(), 0, fmt, args) }
}
variadic! {
    wprintf(1) => vwprintf;
    fwprintf(2) => vfwprintf;
    _snwprintf(3) => _vsnwprintf;
    _scprintf(1) => _vscprintf;
    _scwprintf(1) => _vscwprintf;
}

// ---- mais fluxos e descritores da biblioteca universal ----

#[unsafe(no_mangle)]
pub extern "C" fn __acrt_iob_func(i: u32) -> *mut File {
    file(i as i32)
}
/// Quem recebe estes ponteiros (o `fstream` do Visual C++) lê e grava por eles enquanto
/// houver espaço. Aqui a contagem é sempre zero, e ele recorre às funções comuns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _get_stream_buffer_pointers(
    f: *mut File,
    base: *mut *mut u64,
    at: *mut *mut u64,
    count: *mut *mut u64,
) -> i32 {
    // SAFETY: contrato da função; `File` tem seis campos, sem outro uso.
    unsafe {
        let field = |i: usize| f.cast::<u64>().add(i);
        for (p, i) in [(base, 0), (at, 1), (count, 2)] {
            if !p.is_null() {
                p.write(field(i));
            }
        }
    }
    0
}

macro_rules! openers {
    ($($safe:ident, $shared:ident, $sopen:ident, $dispatch:ident, $again:ident, $again_safe:ident, $creat:ident = $open:ident, $wopen:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $safe(out: *mut *mut File, path: *const $t, m: *const $t) -> i32 {
            // SAFETY: contrato da função.
            unsafe {
                let f = $open(path, m);
                out.write(f);
                if f.is_null() { _errno().read() } else { 0 }
            }
        }
        /// O compartilhamento é sempre o mais aberto.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $shared(path: *const $t, m: *const $t, _share: i32) -> *mut File {
            // SAFETY: idem.
            unsafe { $open(path, m) }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $sopen(out: *mut i32, path: *const $t, flags: i32, _share: i32, _mode: i32) -> i32 {
            // SAFETY: idem.
            unsafe {
                let fd = $wopen(path, flags);
                out.write(fd);
                if fd < 0 { _errno().read() } else { 0 }
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $dispatch(
            path: *const $t, flags: i32, share: i32, mode: i32, out: *mut i32, _secure: i32,
        ) -> i32 {
            // SAFETY: idem.
            unsafe { $sopen(out, path, flags, share, mode) }
        }
        /// Troca o arquivo de um fluxo, mantendo o seu número.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $again(path: *const $t, m: *const $t, f: *mut File) -> *mut File {
            let _guard = lock();
            // SAFETY: idem.
            unsafe {
                let Some(to) = number(f) else { return null_mut() };
                fclose(f);
                let new = $open(path, m);
                let Some(from) = number(new) else { return null_mut() };
                if from != to {
                    let t = table();
                    t.0[to] = core::mem::replace(&mut t.0[from], FREE);
                }
                f
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $again_safe(out: *mut *mut File, path: *const $t, m: *const $t, f: *mut File) -> i32 {
            // SAFETY: idem.
            unsafe {
                let f = $again(path, m, f);
                out.write(f);
                if f.is_null() { _errno().read() } else { 0 }
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $creat(path: *const $t, _mode: i32) -> i32 {
            // SAFETY: idem.
            unsafe { $wopen(path, O_RDWR | O_CREAT | O_TRUNC) }
        }
    )*};
}
openers! {
    fopen_s, _fsopen, _sopen_s, _sopen_dispatch, freopen, freopen_s, _creat = fopen, _open: u8;
    _wfopen_s, _wfsopen, _wsopen_s, _wsopen_dispatch, _wfreopen, _wfreopen_s, _wcreat = _wfopen, _wopen: u16;
}

/// Adota um handle aberto pelo programa. O modo é binário, salvo pedido de texto.
#[unsafe(no_mangle)]
pub extern "C" fn _open_osfhandle(h: i64, flags: i32) -> i32 {
    let _guard = lock();
    const O_TEXT: i32 = 0x4000;
    open_descriptor(if flags & O_TEXT != 0 { 0 } else { O_BINARY }, |_, _, _| h as u64)
}
fn duplicate(fd: i32) -> Option<Stream> {
    let s = *descriptor(fd)?;
    let mut handle = 0;
    // SAFETY: variável local; o processo é o atual, e o acesso, o mesmo.
    let ok = unsafe { k32::DuplicateHandle(u64::MAX, s.handle, u64::MAX, &mut handle, 0, 1, 2) };
    (ok != 0 || failed()).then_some(Stream { handle, console: s.console, pipe: s.pipe, text: s.text, ..FREE })
}
#[unsafe(no_mangle)]
pub extern "C" fn _dup(fd: i32) -> i32 {
    let _guard = lock();
    let Some(new) = duplicate(fd) else { return -1 };
    let t = table();
    let Some(i) = (0..MAX).find(|&i| t.0[i].handle == 0) else {
        // SAFETY: handle criado acima.
        unsafe { k32::CloseHandle(new.handle) };
        set_errno(24); // EMFILE
        return -1;
    };
    t.0[i] = new;
    i as i32
}
/// O número `to` passa a ser outra cópia de `from`. Se era de um fluxo, ele continua
/// aberto, agora sobre o outro arquivo.
#[unsafe(no_mangle)]
pub extern "C" fn _dup2(from: i32, to: i32) -> i32 {
    let _guard = lock();
    if !(0..MAX as i32).contains(&to) {
        set_errno(EBADF);
        return -1;
    }
    if from == to {
        return if descriptor(from).is_some() { 0 } else { -1 };
    }
    let Some(new) = duplicate(from) else { return -1 };
    let slot = &mut table().0[to as usize];
    let old = *slot;
    if old.handle != 0 {
        slot.settle();
        // SAFETY: handle da tabela, que será trocado.
        unsafe { k32::CloseHandle(slot.handle) };
    }
    let kept = *slot;
    *slot = Stream { handle: new.handle, console: new.console, pipe: new.pipe, text: new.text, ..kept };
    if let -12..=-10 = -10 - to {
        // Os três primeiros são também os handles padrão do processo.
        // SAFETY: chamada simples.
        unsafe { k32::SetStdHandle((-10 - to) as u32, new.handle) };
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn _filelengthi64(fd: i32) -> i64 {
    let _guard = lock();
    let Some(h) = descriptor(fd).map(|s| s.handle) else { return -1 };
    let mut n = 0;
    // SAFETY: variável local.
    if unsafe { k32::GetFileSizeEx(h, &mut n) } == 0 && !failed() { -1 } else { n }
}
#[unsafe(no_mangle)]
pub extern "C" fn _filelength(fd: i32) -> i32 {
    i32::try_from(_filelengthi64(fd)).unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub extern "C" fn _chsize(fd: i32, size: i32) -> i32 {
    status(_chsize_s(fd, size.into()) == 0, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn _eof(fd: i32) -> i32 {
    let _guard = lock();
    (_telli64(fd) >= _filelengthi64(fd)).into()
}
#[unsafe(no_mangle)]
pub extern "C" fn _tell(fd: i32) -> i32 {
    i32::try_from(_telli64(fd)).unwrap_or(-1)
}
/// O kernel ainda não tem travas de faixas.
#[unsafe(no_mangle)]
pub extern "C" fn _locking(fd: i32, _mode: i32, _len: i32) -> i32 {
    let _guard = lock();
    status(descriptor(fd).is_some(), 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn _fcloseall() -> i32 {
    let _guard = lock();
    (3..MAX as i32).filter(|&i| table().0[i as usize].open && fclose(file(i)) == 0).count() as i32
}

/// Próxima unidade de UTF-16: o arquivo está em UTF-8 no modo texto, e em UTF-16 no
/// binário.
#[unsafe(no_mangle)]
pub extern "C" fn fgetwc(f: *mut File) -> u16 {
    const END: u16 = u16::MAX;
    let _guard = lock();
    let Some(s) = stream(f) else { return END };
    if let Some(c) = s.pushed_wide.take() {
        return c;
    }
    let Some(first) = s.read() else { return END };
    if !s.text {
        return s.read().map_or(END, |high| u16::from_le_bytes([first, high]));
    }
    let mut b = [first, 0, 0, 0];
    let mut n = 1;
    loop {
        match wide::decode(&b[..n]) {
            Ok((c, _)) => {
                let mut u = [0; 2];
                let u = c.encode_utf16(&mut u);
                s.pushed_wide = u.get(1).copied();
                return u[0];
            }
            Err(true) if n < 4 => match s.read() {
                Some(c) => {
                    b[n] = c;
                    n += 1;
                }
                None => return 0xfffd,
            },
            Err(_) => return 0xfffd,
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn ungetwc(c: u16, f: *mut File) -> u16 {
    let _guard = lock();
    let Some(s) = stream(f) else { return u16::MAX };
    if c == u16::MAX || s.pushed_wide.is_some() || !s.prepare(Doing::Reading) {
        return u16::MAX;
    }
    (s.pushed_wide, s.eof) = (Some(c), false);
    c
}
fn write_wide(f: *mut File, text: &[u16]) -> bool {
    let Some(s) = stream(f) else { return false };
    if !s.text {
        return text.iter().all(|c| s.write(&c.to_le_bytes()));
    }
    // A primeira metade de um par espera pela segunda.
    let high = s.pushed_wide.take_if(|_| s.doing == Doing::Writing);
    let mut units = high.into_iter().chain(text.iter().copied()).peekable();
    while let Some(c) = units.next() {
        let pair = (0xd800..0xdc00).contains(&c);
        if pair && units.peek().is_none() {
            let ready = s.prepare(Doing::Writing);
            s.pushed_wide = Some(c);
            return ready;
        }
        let low = if pair { units.next_if(|l| (0xdc00..0xe000).contains(l)) } else { None };
        let c = char::decode_utf16([c].into_iter().chain(low)).next().and_then(Result::ok);
        if !s.write(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut [0; 4]).as_bytes()) {
            return false;
        }
    }
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn fputwc(c: u16, f: *mut File) -> u16 {
    let _guard = lock();
    if write_wide(f, &[c]) { c } else { u16::MAX }
}
#[unsafe(no_mangle)]
pub extern "C" fn putwchar(c: u16) -> u16 {
    fputwc(c, stdout())
}
#[unsafe(no_mangle)]
pub extern "C" fn getwchar() -> u16 {
    fgetwc(__iob_func())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fputws(s: *const u16, f: *mut File) -> i32 {
    let _guard = lock();
    // SAFETY: contrato da função.
    status(write_wide(f, unsafe { wstr(s) }), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _putws(s: *const u16) -> i32 {
    let _guard = lock();
    // SAFETY: idem.
    status(write_wide(stdout(), unsafe { wstr(s) }) && write(stdout(), b"\n"), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fgetws(out: *mut u16, cap: i32, f: *mut File) -> *mut u16 {
    let _guard = lock();
    let mut n = 0;
    while n + 1 < cap {
        let c = fgetwc(f);
        if c == u16::MAX {
            break;
        }
        // SAFETY: idem.
        unsafe { out.add(n as usize).write(c) };
        n += 1;
        if c == 10 {
            break;
        }
    }
    if n == 0 {
        return null_mut();
    }
    // SAFETY: `n < cap`.
    unsafe { out.add(n as usize).write(0) };
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gets_s(out: *mut u8, cap: usize) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let r = fgets(out, cap as i32, __iob_func());
        if !r.is_null()
            && let Some(p) = cstr(r).iter().position(|&b| b == b'\n')
        {
            r.add(p).write(0);
        }
        r
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fread_s(p: *mut u8, cap: usize, size: usize, n: usize, f: *mut File) -> usize {
    let fits = size.checked_mul(n).is_some_and(|t| t <= cap);
    // SAFETY: idem.
    if fits { unsafe { fread(p, size, n, f) } } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clearerr_s(f: *mut File) -> i32 {
    clearerr(f);
    0
}

/// Arquivo sem nome útil, apagado ao ser fechado.
#[unsafe(no_mangle)]
pub extern "C" fn tmpfile() -> *mut File {
    let mut name = [0u8; 64];
    // SAFETY: área local maior que o nome.
    unsafe {
        if tmpnam_s(name.as_mut_ptr(), 64) != 0 {
            return null_mut();
        }
        open_stream(Some(O_RDWR | O_CREAT | O_EXCL | O_BINARY | O_TEMPORARY), |flags| _open(name.as_ptr(), flags))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmpfile_s(out: *mut *mut File) -> i32 {
    let f = tmpfile();
    // SAFETY: contrato da função.
    unsafe {
        out.write(f);
        if f.is_null() { _errno().read() } else { 0 }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmpnam_s(out: *mut u8, cap: usize) -> i32 {
    static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let mut name = alloc::string::String::new();
    loop {
        let n = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        name.clear();
        // SAFETY: chamadas simples; o texto termina em zero.
        unsafe {
            let _ = core::fmt::Write::write_fmt(
                &mut name,
                format_args!("C:\\tmp\\s{:x}.{n:x}\0", k32::GetCurrentProcessId()),
            );
            if k32::GetFileAttributesA(name.as_ptr()) == u32::MAX {
                return wide::strcpy_s(out, cap, name.as_ptr());
            }
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmpnam(out: *mut u8) -> *mut u8 {
    static SHARED: Global<[u8; 64]> = Global::new([0; 64]);
    let out = if out.is_null() { SHARED.ptr().cast() } else { out };
    // SAFETY: L_tmpnam é 260.
    if unsafe { tmpnam_s(out, 64) } == 0 { out } else { null_mut() }
}

// ---- console ----

/// Uma tecla. O teclado só entrega linhas: espera pelo Enter.
#[unsafe(no_mangle)]
pub extern "C" fn _getch() -> i32 {
    getchar()
}
#[unsafe(no_mangle)]
pub extern "C" fn _getwch() -> u16 {
    getwchar()
}
#[unsafe(no_mangle)]
pub extern "C" fn _putch(c: i32) -> i32 {
    let _guard = lock();
    fflush(stdout());
    status(write_all(table().0[1].handle, &[c as u8]), c & 0xff)
}
#[unsafe(no_mangle)]
pub extern "C" fn _putwch(c: u16) -> u16 {
    let _guard = lock();
    fputwc(c, stdout());
    fflush(stdout());
    c
}
#[unsafe(no_mangle)]
pub extern "C" fn _kbhit() -> i32 {
    0
}

/// Um cano simples: `fds[0]` lê e `fds[1]` escreve.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _pipe(fds: *mut [i32; 2], _size: u32, flags: i32) -> i32 {
    let _guard = lock();
    let (mut read, mut write) = (0, 0);
    // SAFETY: variáveis locais; o resto é o contrato da função.
    unsafe {
        if k32::CreatePipe(&mut read, &mut write, Security::new(flags).at(), 0) == 0 {
            failed();
            return -1;
        }
        let a = open_descriptor(flags & O_BINARY, |_, _, _| read);
        let b = if a < 0 { -1 } else { open_descriptor(flags & O_BINARY, |_, _, _| write) };
        if b < 0 {
            if a >= 0 {
                _close(a)
            } else {
                k32::CloseHandle(read)
            };
            k32::CloseHandle(write);
            return -1;
        }
        fds.write([a, b]);
    }
    0
}

/// Cano ligado à entrada ou à saída de outro programa, para `_popen`. Devolve o nosso fluxo
/// e a ponta que vai para o programa, que não é herdada por mais ninguém.
pub fn half_pipe(ours_reads: bool, text: bool) -> Option<(*mut File, u64)> {
    let _guard = lock();
    let (mut read, mut write) = (0, 0);
    // SAFETY: variáveis locais.
    if unsafe { k32::CreatePipe(&mut read, &mut write, 0, 0) } == 0 {
        failed();
        return None;
    }
    let (ours, theirs) = if ours_reads { (read, write) } else { (write, read) };
    let fd = open_descriptor(if text { 0 } else { O_BINARY }, |_, _, _| ours);
    if fd < 0 {
        // SAFETY: handles criados acima.
        unsafe { (k32::CloseHandle(ours), k32::CloseHandle(theirs)) };
        return None;
    }
    Some((attach(fd, if ours_reads { 0 } else { O_WRONLY }), theirs))
}
pub fn text_default() -> bool {
    // SAFETY: variável exportada; uma só thread.
    unsafe { (&raw const start::_fmode).read() & O_BINARY == 0 }
}
