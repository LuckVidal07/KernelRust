//! Confere os soquetes locais (`AF_UNIX`): em fluxo e por mensagens, com nome no disco e
//! abstrato, entre programas, e a passagem de arquivos abertos. Sai com 0 se tudo der certo.
use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, mem, ptr, thread};

#[repr(C)]
struct Parte {
    onde: *mut c_void,
    tamanho: usize,
}
/// `struct msghdr`.
#[repr(C)]
struct Mensagem {
    nome: *mut c_void,
    tamanho_do_nome: u32,
    partes: *mut Parte,
    quantas: usize,
    extras: *mut c_void,
    tamanho_dos_extras: usize,
    avisos: c_int,
}
/// `struct cmsghdr` seguida de até dois descritores.
#[repr(C)]
struct Extras {
    tamanho: usize,
    nivel: c_int,
    tipo: c_int,
    fds: [c_int; 2],
}

unsafe extern "C" {
    fn sendmsg(fd: c_int, m: *const Mensagem, opcoes: c_int) -> isize;
    fn recvmsg(fd: c_int, m: *mut Mensagem, opcoes: c_int) -> isize;
    fn getsockopt(fd: c_int, nivel: c_int, nome: c_int, valor: *mut c_void, tamanho: *mut u32) -> c_int;
    fn socketpair(familia: c_int, tipo: c_int, protocolo: c_int, fds: *mut c_int) -> c_int;
}

type Res = io::Result<bool>;

const EU: &str = "/proc/self/exe";
const NOME: &str = "/tmp/locais.soquete";
const SOQUETE: c_int = 1;
const DIREITOS: c_int = 1;

fn conferir(n: isize) -> io::Result<usize> {
    usize::try_from(n).map_err(|_| io::Error::last_os_error())
}

/// Monta a mensagem de um byte com `extras` e a entrega a `f`.
fn com_extras(extras: &mut Extras, f: impl FnOnce(&mut Mensagem) -> isize) -> io::Result<usize> {
    let mut byte = b'x';
    let mut parte = Parte { onde: (&raw mut byte).cast(), tamanho: 1 };
    let mut m = Mensagem {
        nome: ptr::null_mut(),
        tamanho_do_nome: 0,
        partes: &mut parte,
        quantas: 1,
        extras: (&raw mut *extras).cast(),
        tamanho_dos_extras: mem::size_of::<Extras>(),
        avisos: 0,
    };
    conferir(f(&mut m))
}

fn enviar(s: &impl AsRawFd, a: &impl AsRawFd, b: &impl AsRawFd) -> Res {
    let fds = [a.as_raw_fd(), b.as_raw_fd()];
    let mut e = Extras { tamanho: 24, nivel: SOQUETE, tipo: DIREITOS, fds };
    // SAFETY: a mensagem aponta para variáveis que vivem até o fim da chamada.
    Ok(com_extras(&mut e, |m| unsafe { sendmsg(s.as_raw_fd(), m, 0) })? == 1)
}

fn receber(s: &impl AsRawFd) -> io::Result<[OwnedFd; 2]> {
    let mut e = Extras { tamanho: 0, nivel: 0, tipo: 0, fds: [-1; 2] };
    // SAFETY: idem.
    com_extras(&mut e, |m| unsafe { recvmsg(s.as_raw_fd(), m, 0) })?;
    if (e.tamanho, e.nivel, e.tipo) != (24, SOQUETE, DIREITOS) {
        return Err(ErrorKind::InvalidData.into());
    }
    // SAFETY: o sistema acabou de criar os dois para este programa.
    Ok(e.fds.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) }))
}

/// Um servidor com nome no disco e vários clientes em outro programa.
fn com_nome() -> Res {
    _ = fs::remove_file(NOME);
    let servidor = UnixListener::bind(NOME)?;
    let mut ok = fs::metadata(NOME)?.file_type().is_socket();
    ok &= UnixListener::bind(NOME).is_err_and(|e| e.kind() == ErrorKind::AddrInUse);
    let mut filho = Command::new(EU).args(["clientes", NOME]).spawn()?;
    for _ in 0..20 {
        let (mut c, _) = servidor.accept()?;
        let (mut dados, mut quem, mut n) = (Vec::new(), [0; 3], 12);
        // SAFETY: três inteiros, do tamanho informado.
        ok &= unsafe { getsockopt(c.as_raw_fd(), SOQUETE, 17, quem.as_mut_ptr().cast(), &mut n) } == 0;
        ok &= quem[0] == filho.id();
        c.read_to_end(&mut dados)?;
        dados.reverse();
        c.write_all(&dados)?;
    }
    ok &= filho.wait()?.success();
    drop(servidor);
    // O nome continua no disco, mas ninguém atende.
    ok &= UnixStream::connect(NOME).is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused);
    fs::remove_file(NOME)?;
    Ok(ok && UnixStream::connect(NOME).is_err_and(|e| e.kind() == ErrorKind::NotFound))
}

fn clientes(nome: &str) -> Res {
    let mut ok = true;
    for i in 0..20u8 {
        let mut c = UnixStream::connect(nome)?;
        let dados: Vec<u8> = (0..40_000u32).map(|k| (k / 7) as u8 ^ i).collect();
        c.write_all(&dados)?;
        c.shutdown(Shutdown::Write)?;
        let mut volta = Vec::new();
        c.read_to_end(&mut volta)?;
        volta.reverse();
        ok &= volta == dados;
    }
    Ok(ok)
}

/// Mensagens soltas, com nome abstrato: cada uma chega inteira e diz quem a enviou.
fn mensagens() -> Res {
    let (aqui, ali) = (SocketAddr::from_abstract_name("locais-a")?, SocketAddr::from_abstract_name("locais-b")?);
    let (a, b) = (UnixDatagram::bind_addr(&aqui)?, UnixDatagram::bind_addr(&ali)?);
    let mut ok = UnixDatagram::bind_addr(&aqui).is_err_and(|e| e.kind() == ErrorKind::AddrInUse);
    b.send_to_addr(b"primeira", &aqui)?;
    b.send_to_addr(b"", &aqui)?;
    b.send_to_addr(b"terceira", &aqui)?;
    let mut t = [0; 5];
    let (n, de) = a.recv_from(&mut t)?;
    ok &= (n, &t) == (5, b"prime") && de.as_abstract_name() == Some(b"locais-b");
    ok &= a.recv(&mut t)? == 0 && a.recv(&mut t)? == 5 && t == *b"terce";
    a.set_read_timeout(Some(Duration::from_millis(50)))?;
    let antes = Instant::now();
    ok &= a.recv(&mut t).is_err_and(|e| e.kind() == ErrorKind::WouldBlock);
    Ok(ok && antes.elapsed() >= Duration::from_millis(50))
}

/// Um arquivo e um soquete abertos aqui passam para outro programa.
fn passagem() -> Res {
    let arquivo = File::create("/tmp/locais.txt")?;
    let (eu, dele) = UnixStream::pair()?;
    let (mut conversa, outra) = UnixStream::pair()?;
    let mut filho = Command::new(EU).arg("receber").stdin(OwnedFd::from(dele)).spawn()?;
    let mut ok = enviar(&eu, &arquivo, &outra)?;
    drop((arquivo, outra));
    let mut texto = String::new();
    // Só chega ao fim quando o filho fecha a cópia dele.
    conversa.read_to_string(&mut texto)?;
    ok &= filho.wait()?.success() && texto == "pelo soquete";
    ok &= fs::read("/tmp/locais.txt")? == b"pelo arquivo";
    fs::remove_file("/tmp/locais.txt")?;
    Ok(ok)
}

fn ao_receber() -> Res {
    let [arquivo, soquete] = receber(&io::stdin())?;
    File::from(arquivo).write_all(b"pelo arquivo")?;
    UnixStream::from(soquete).write_all(b"pelo soquete")?;
    Ok(true)
}

/// Soquetes que viajam dentro deles mesmos e nunca são recebidos.
fn em_viagem() -> Res {
    let mut ok = true;
    for _ in 0..50 {
        let (a, b) = UnixStream::pair()?;
        let (c, d) = UnixDatagram::pair()?;
        ok &= enviar(&c, &a, &b)? && enviar(&a, &c, &d)?;
        let [_a, _b] = receber(&d)?;
        ok &= enviar(&c, &a, &b)?;
    }
    Ok(ok)
}

/// Um programa de Windows com um soquete no lugar da entrada e da saída.
fn de_windows() -> Res {
    let mut fds = [0; 2];
    // SAFETY: os dois descritores são criados para este programa.
    let [eu, dele] = unsafe {
        conferir(socketpair(1, 1 | 0x80000, 0, fds.as_mut_ptr()) as isize)?;
        fds.map(|fd| OwnedFd::from_raw_fd(fd))
    };
    let mut eu = UnixStream::from(eu);
    let mut c = Command::new("/windows/system32/processos.exe");
    let mut filho = c.arg("eco").stdin(Stdio::from(dele.try_clone()?)).stdout(Stdio::from(dele)).spawn()?;
    drop(c);
    let dados: Vec<u8> = (0..500_000u32).map(|i| (i * 3 + i / 253) as u8).collect();
    let (mut saida, enviados) = (eu.try_clone()?, dados.clone());
    let envio = thread::spawn(move || saida.write_all(&enviados).and_then(|()| saida.shutdown(Shutdown::Write)));
    let mut volta = Vec::new();
    eu.read_to_end(&mut volta)?;
    Ok(envio.join().unwrap().is_ok() && filho.wait()?.success() && volta == dados)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let modo = match a.get(1).map(String::as_str) {
        Some("clientes") => Some(clientes(&a[2])),
        Some("receber") => Some(ao_receber()),
        _ => None,
    };
    if let Some(r) = modo {
        std::process::exit(i32::from(!matches!(r, Ok(true))));
    }
    let testes: [(&str, fn() -> Res); 5] = [
        ("com nome", com_nome),
        ("mensagens", mensagens),
        ("passagem", passagem),
        ("em viagem", em_viagem),
        ("programa de Windows", de_windows),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        let r = teste();
        if !matches!(r, Ok(true)) {
            println!("locais: falhou em {nome}: {r:?}");
            falhas += 1;
        }
    }
    std::process::exit(falhas);
}
