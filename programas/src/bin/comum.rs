//! Confere a memória que programas dividem: depois do `fork`, com nome em `/dev/shm`, em um
//! descritor de `memfd_create` e em arquivos mapeados. Sai com 0 se tudo der certo.
use std::ffi::{c_char, c_int, c_long, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::{io, ptr};

unsafe extern "C" {
    fn fork() -> c_int;
    fn waitpid(pid: c_int, estado: *mut c_int, opcoes: c_int) -> c_int;
    fn _exit(codigo: c_int) -> !;
    fn mmap(onde: *mut c_void, tamanho: usize, protecao: c_int, tipo: c_int, fd: c_int, inicio: i64) -> *mut c_void;
    fn munmap(onde: *mut c_void, tamanho: usize) -> c_int;
    fn msync(onde: *mut c_void, tamanho: usize, opcoes: c_int) -> c_int;
    fn mprotect(onde: *mut c_void, tamanho: usize, protecao: c_int) -> c_int;
    fn memfd_create(nome: *const c_char, opcoes: u32) -> c_int;
    fn syscall(numero: c_long, ...) -> c_long;
}
const PAGINA: usize = 4096;
const LER: c_int = 1;
const LER_E_GRAVAR: c_int = 3;
const DIVIDIDA: c_int = 1;
const PRIVADA: c_int = 2;
const ANONIMA: c_int = 0x20;
const FUTEX: c_long = 202;
const ESPERAR: c_int = 0;
const ACORDAR: c_int = 1;

type Res = io::Result<bool>;

/// Uma vista, desfeita no fim.
struct Vista(*mut c_void, usize);
impl Vista {
    fn nova(tamanho: usize, protecao: c_int, tipo: c_int, fd: c_int, inicio: usize) -> io::Result<Self> {
        // SAFETY: o sistema escolhe um lugar livre.
        let p = unsafe { mmap(ptr::null_mut(), tamanho, protecao, tipo, fd, inicio as i64) };
        if p.addr() == usize::MAX { Err(io::Error::last_os_error()) } else { Ok(Self(p, tamanho)) }
    }
    fn arquivo(f: &File, tamanho: usize, tipo: c_int) -> io::Result<Self> {
        Self::nova(tamanho, LER_E_GRAVAR, tipo, f.as_raw_fd(), 0)
    }
    fn u32(&self, i: usize) -> &AtomicU32 {
        assert!(i * 4 < self.1);
        // SAFETY: dentro da vista, alinhado, e todos o usam como atômico.
        unsafe { &*self.0.cast::<AtomicU32>().add(i) }
    }
    fn u64(&self, i: usize) -> &AtomicU64 {
        assert!(i * 8 < self.1);
        // SAFETY: idem.
        unsafe { &*self.0.cast::<AtomicU64>().add(i) }
    }
}
impl Drop for Vista {
    fn drop(&mut self) {
        // SAFETY: a vista é só deste valor.
        unsafe { munmap(self.0, self.1) };
    }
}

/// Roda `f` em um processo filho e devolve o número dele. O filho sai com 0 se `f` der certo.
fn filho(f: impl FnOnce() -> bool) -> c_int {
    // SAFETY: programa de uma thread só.
    unsafe {
        match fork() {
            0 => _exit(c_int::from(!f())),
            n => n,
        }
    }
}
fn deu_certo(pid: c_int) -> bool {
    let mut estado = -1;
    // SAFETY: variável local.
    pid > 0 && unsafe { waitpid(pid, &mut estado, 0) } == pid && estado == 0
}

/// Trava feita com `futex` entre processos: 0 livre, 1 ocupada, 2 com alguém esperando.
fn travar(t: &AtomicU32) {
    let mut c = t.compare_exchange(0, 1, SeqCst, SeqCst).unwrap_or_else(|c| c);
    while c != 0 {
        if c == 2 || t.compare_exchange(1, 2, SeqCst, SeqCst).is_ok() {
            // SAFETY: palavra válida, sem prazo.
            unsafe { syscall(FUTEX, t.as_ptr(), ESPERAR, 2, 0usize) };
        }
        c = t.compare_exchange(0, 2, SeqCst, SeqCst).unwrap_or_else(|c| c);
    }
}
fn soltar(t: &AtomicU32) {
    if t.swap(0, SeqCst) == 2 {
        // SAFETY: palavra válida.
        unsafe { syscall(FUTEX, t.as_ptr(), ACORDAR, 1) };
    }
}

/// Vários processos somam na mesma memória, com atômicos e com uma trava.
fn depois_do_fork() -> Res {
    const VEZES: u64 = 3_000;
    let v = Vista::nova(3 * PAGINA, LER_E_GRAVAR, DIVIDIDA | ANONIMA, -1, 0)?;
    let filhos: Vec<_> = (0..4)
        .map(|_| {
            filho(|| {
                for _ in 0..VEZES {
                    v.u64(1).fetch_add(1, SeqCst);
                    travar(v.u32(0));
                    // Sem a trava, somas se perderiam entre ler e gravar.
                    let n = v.u64(PAGINA / 4).load(SeqCst);
                    v.u64(PAGINA / 4).store(n + 1, SeqCst);
                    soltar(v.u32(0));
                }
                true
            })
        })
        .collect();
    let ok = filhos.into_iter().fold(true, |ok, f| deu_certo(f) && ok);
    // A memória comum continua privada: o que o filho grava nela não chega aqui.
    let mut so_minha = std::hint::black_box(vec![1u8; 3 * PAGINA]);
    let f = filho(|| {
        so_minha.fill(2);
        std::hint::black_box(&so_minha)[PAGINA] == 2
    });
    Ok(ok
        && deu_certo(f)
        && std::hint::black_box(&so_minha).iter().all(|&b| b == 1)
        && v.u64(1).load(SeqCst) == 4 * VEZES
        && v.u64(PAGINA / 4).load(SeqCst) == 4 * VEZES)
}

/// O nome em `/dev/shm` vale para outro programa e some com `unlink`, mas a memória fica.
fn com_nome() -> Res {
    let nome = "/dev/shm/fusao-comum";
    _ = fs::remove_file(nome);
    let f = OpenOptions::new().read(true).write(true).create_new(true).open(nome)?;
    f.set_len(2 * PAGINA as u64)?;
    let v = Vista::arquivo(&f, 2 * PAGINA, DIVIDIDA)?;
    v.u32(1024).store(5, SeqCst);
    let ajudou = std::process::Command::new("/proc/self/exe").args(["somar", nome]).status()?.success();
    let repetido = OpenOptions::new().write(true).create_new(true).open(nome);
    fs::remove_file(nome)?;
    Ok(ajudou
        && v.u32(1024).load(SeqCst) == 12
        && repetido.is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)
        && File::open(nome).is_err_and(|e| e.kind() == io::ErrorKind::NotFound))
}
fn somar(nome: &str) -> Res {
    let f = OpenOptions::new().read(true).write(true).open(nome)?;
    let v = Vista::arquivo(&f, f.metadata()?.len() as usize, DIVIDIDA)?;
    v.u32(1024).fetch_add(7, SeqCst);
    Ok(true)
}

/// `memfd_create`: um arquivo só na memória, lido e gravado também com `read` e `write`.
fn sem_nome() -> Res {
    // SAFETY: texto terminado em zero; o descritor é só nosso.
    let mut f = unsafe {
        let fd = memfd_create(c"teste".as_ptr(), 1);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_fd(fd)
    };
    f.write_all(b"ola, memoria")?;
    let v = Vista::arquivo(&f, PAGINA, DIVIDIDA)?;
    v.u32(1).store(u32::from_le_bytes(*b"MEMO"), SeqCst);
    f.seek(SeekFrom::Start(0))?;
    let mut texto = String::new();
    f.read_to_string(&mut texto)?;
    let copia = Vista::arquivo(&f, PAGINA, PRIVADA)?;
    copia.u32(0).store(0, SeqCst);
    Ok(texto == "ola,MEMOoria" && v.u32(0).load(SeqCst) == u32::from_le_bytes(*b"ola,"))
}

/// Um arquivo do disco: as vistas, `read` e `write` veem sempre o mesmo conteúdo.
fn arquivo() -> Res {
    let nome = "/tmp/comum.dat";
    let mut f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(nome)?;
    f.write_all(&vec![b'.'; 5 * PAGINA + 100])?;
    let v = Vista::arquivo(&f, 6 * PAGINA, DIVIDIDA)?;
    let privada = Vista::arquivo(&f, 6 * PAGINA, PRIVADA)?;
    let leitura = Vista::nova(PAGINA, LER, DIVIDIDA, f.as_raw_fd(), 4 * PAGINA)?;
    privada.u32(3 * 1024).store(0, SeqCst);
    let outro = filho(|| {
        v.u32(3 * 1024).store(u32::from_le_bytes(*b"tres"), SeqCst);
        v.u32(4 * 1024).store(u32::from_le_bytes(*b"quat"), SeqCst);
        true
    });
    let mut ok = deu_certo(outro);
    ok &= leitura.u32(0).load(SeqCst) == u32::from_le_bytes(*b"quat");
    ok &= privada.u32(3 * 1024).load(SeqCst) == 0;
    // Depois do fim do arquivo, a última página é de zeros, que não vão para ele.
    ok &= v.u32(5 * 1024 + 25).swap(9, SeqCst) == 0;
    let mut b = [0; 4];
    f.seek(SeekFrom::Start(3 * PAGINA as u64))?;
    f.read_exact(&mut b)?;
    ok &= b == *b"tres";
    f.seek(SeekFrom::Start(0))?;
    f.write_all(b"zero")?;
    ok &= v.u32(0).load(SeqCst) == u32::from_le_bytes(*b"zero");
    // SAFETY: a própria vista.
    ok &= unsafe { msync(v.0, v.1, 4) } == 0;
    // Aberto só para leitura, nem `mmap` nem `mprotect` deixam gravar.
    let so_leitura = File::open(nome)?;
    let negada = Vista::arquivo(&so_leitura, PAGINA, DIVIDIDA);
    ok &= negada.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied);
    let vista = Vista::nova(PAGINA, LER, DIVIDIDA, so_leitura.as_raw_fd(), 0)?;
    // SAFETY: idem.
    ok &= unsafe { mprotect(vista.0, PAGINA, LER_E_GRAVAR) } != 0;
    drop((v, privada, leitura, vista));
    let tudo = fs::read(nome)?;
    ok &= tudo.len() == 5 * PAGINA + 100 && tudo[..4] == *b"zero" && tudo[4 * PAGINA..][..4] == *b"quat";
    fs::remove_file(nome)?;
    Ok(ok)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).is_some_and(|x| x == "somar") {
        std::process::exit(i32::from(!matches!(somar(&a[2]), Ok(true))));
    }
    let testes: [(&str, fn() -> Res); 4] =
        [("depois do fork", depois_do_fork), ("com nome", com_nome), ("memfd", sem_nome), ("arquivo", arquivo)];
    let mut falhas = 0;
    for (nome, teste) in testes {
        let r = teste();
        if !matches!(r, Ok(true)) {
            println!("comum: falhou em {nome}: {r:?}");
            falhas += 1;
        }
    }
    std::process::exit(falhas);
}
