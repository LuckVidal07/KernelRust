//! Confere as esperas do Linux: `epoll`, `eventfd`, `timerfd`, `socketpair` e as travas de
//! arquivo, entre threads e entre processos. Sai com 0 se tudo der certo.
use std::ffi::{c_int, c_void};
use std::io::{Error, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
struct Evento {
    quais: u32,
    dado: u64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Trava {
    tipo: i16,
    origem: i16,
    inicio: i64,
    tamanho: i64,
    dono: i32,
}
unsafe extern "C" {
    fn epoll_create1(flags: c_int) -> c_int;
    fn epoll_ctl(epoll: c_int, op: c_int, fd: c_int, evento: *const Evento) -> c_int;
    fn epoll_wait(epoll: c_int, eventos: *mut Evento, max: c_int, prazo: c_int) -> c_int;
    fn eventfd(valor: u32, flags: c_int) -> c_int;
    fn timerfd_create(relogio: c_int, flags: c_int) -> c_int;
    fn timerfd_settime(fd: c_int, flags: c_int, novo: *const [i64; 4], antigo: *mut [i64; 4]) -> c_int;
    fn read(fd: c_int, dados: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, dados: *const c_void, n: usize) -> isize;
    fn fcntl(fd: c_int, op: c_int, ...) -> c_int;
    fn flock(fd: c_int, op: c_int) -> c_int;
}
const IN: u32 = 1;
const EDGE: u32 = 1 << 31;
const NAO_ESPERAR: c_int = 0o4000;

fn acompanhar(epoll: RawFd, op: c_int, fd: RawFd, quais: u32) -> bool {
    // SAFETY: a estrutura tem o formato da chamada.
    unsafe { epoll_ctl(epoll, op, fd, &Evento { quais, dado: fd as u64 }) == 0 }
}
/// Primeiro descritor pronto, se houver um.
fn esperar(epoll: RawFd, prazo: c_int) -> Option<RawFd> {
    let mut e = [Evento::default(); 4];
    // SAFETY: cabem quatro eventos.
    let n = unsafe { epoll_wait(epoll, e.as_mut_ptr(), 4, prazo) };
    (n > 0).then_some(e[0].dado as RawFd)
}
fn numero(fd: RawFd) -> Option<u64> {
    let mut b = [0; 8];
    // SAFETY: cabem oito bytes.
    (unsafe { read(fd, b.as_mut_ptr().cast(), 8) } == 8).then_some(u64::from_ne_bytes(b))
}
fn somar(fd: RawFd, valor: u64) -> bool {
    // SAFETY: oito bytes válidos.
    unsafe { write(fd, (&raw const valor).cast(), 8) == 8 }
}

fn epoll_e_soquetes() -> bool {
    // SAFETY: só cria um descritor.
    let ep = unsafe { epoll_create1(0) };
    let (mut a, mut b) = UnixStream::pair().unwrap();
    let fd = b.as_raw_fd();
    let nivel = acompanhar(ep, 1, fd, IN) && esperar(ep, 0).is_none() && a.write_all(b"um").is_ok();
    let nivel = nivel && esperar(ep, 1000) == Some(fd) && esperar(ep, 0) == Some(fd);
    // Na borda, só um dado novo vira aviso.
    let borda = acompanhar(ep, 3, fd, IN | EDGE) && esperar(ep, 0) == Some(fd) && esperar(ep, 0).is_none();
    let borda = borda && a.write_all(b"dois").is_ok() && esperar(ep, 0) == Some(fd) && esperar(ep, 0).is_none();
    let repetido = !acompanhar(ep, 1, fd, IN);
    drop(a);
    let mut texto = String::new();
    let fim = esperar(ep, 0) == Some(fd) && b.read_to_string(&mut texto).is_ok() && texto == "umdois";
    drop(b);
    nivel && borda && repetido && fim && esperar(ep, 0).is_none()
}

fn contador_entre_threads() -> bool {
    // SAFETY: só cria descritores.
    let (ep, ev) = unsafe { (epoll_create1(0), eventfd(0, NAO_ESPERAR)) };
    let vazio = numero(ev).is_none() && acompanhar(ep, 1, ev, IN);
    let outra = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        somar(ev, 3) && somar(ev, 4)
    });
    let acordou = esperar(ep, 5000) == Some(ev);
    outra.join().unwrap() && vazio && acordou && numero(ev) == Some(7) && esperar(ep, 0).is_none()
}

fn relogio() -> bool {
    let inicio = Instant::now();
    // SAFETY: a estrutura tem o formato da chamada.
    let (ep, t, ligado) = unsafe {
        let t = timerfd_create(1, 0);
        (epoll_create1(0), t, timerfd_settime(t, 0, &[0, 30_000_000, 0, 30_000_000], std::ptr::null_mut()) == 0)
    };
    let certo = ligado && acompanhar(ep, 1, t, IN) && esperar(ep, 5000) == Some(t) && numero(t) >= Some(1);
    let segundo = numero(t) >= Some(1);
    certo && segundo && inicio.elapsed() >= Duration::from_millis(60)
}

fn trava(tipo: i16, inicio: i64, tamanho: i64) -> Trava {
    Trava { tipo, origem: 0, inicio, tamanho, dono: 0 }
}
const TRAVAR: c_int = 6;
const ESPERAR: c_int = 7;

fn travas(eu: &str) -> bool {
    let nome = std::env::temp_dir().join("travas");
    let Ok(f) = std::fs::File::create(&nome) else {
        return true; // sem disco de dados não há o que travar
    };
    // SAFETY: a estrutura tem o formato da chamada.
    let minha = unsafe { fcntl(f.as_raw_fd(), TRAVAR, &trava(1, 10, 10)) == 0 && flock(f.as_raw_fd(), 2) == 0 };
    let mut outro = std::process::Command::new(eu).arg("disputar").arg(&nome).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    // SAFETY: idem. O outro processo espera por estas duas.
    let solta = unsafe { fcntl(f.as_raw_fd(), TRAVAR, &trava(2, 0, 0)) == 0 && flock(f.as_raw_fd(), 8) == 0 };
    let certo = minha && solta && outro.wait().unwrap().success();
    std::fs::remove_file(nome).is_ok() && certo
}

fn disputar(nome: &str) -> bool {
    const TENTE_DE_NOVO: Option<i32> = Some(11);
    let f = std::fs::OpenOptions::new().read(true).write(true).open(nome).unwrap();
    let fd = f.as_raw_fd();
    let recusou = |r: c_int| r == -1 && Error::last_os_error().raw_os_error() == TENTE_DE_NOVO;
    // SAFETY: a estrutura tem o formato da chamada.
    unsafe {
        recusou(fcntl(fd, TRAVAR, &trava(1, 19, 5)))
            && fcntl(fd, TRAVAR, &trava(1, 20, 5)) == 0
            && recusou(flock(fd, 2 | 4))
            && fcntl(fd, ESPERAR, &trava(1, 0, 0)) == 0
            && flock(fd, 2) == 0
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, modo, nome] = &args[..]
        && modo == "disputar"
    {
        std::process::exit(i32::from(!disputar(nome)));
    }
    let testes: [(&str, fn() -> bool); 4] = [
        ("epoll e soquetes", epoll_e_soquetes),
        ("contador entre threads", contador_entre_threads),
        ("relógio", relogio),
        ("travas", || travas("/bin/eventos")),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("eventos: falhou em {nome}");
            falhas += 1;
        }
    }
    std::process::exit(falhas);
}
