//! Confere a rede pela biblioteca padrão. O mesmo arquivo vale para Linux e para Windows.
//!
//! `conexoes` conversa só com ele mesmo; `conexoes fora` exige que sair do computador seja negado, e
//! `conexoes buscar COMPUTADOR PORTA CAMINHO` traz uma página.
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

macro_rules! confere {
    ($e:expr) => {
        if !$e {
            return Err(format!("linha {}: {}", line!(), stringify!($e)).into());
        }
    };
}

fn tipo<T>(r: std::io::Result<T>) -> Option<ErrorKind> {
    r.err().map(|e| e.kind())
}

fn dados(n: usize) -> Vec<u8> {
    (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

/// Ida e volta de um volume que não cabe nas filas, com as duas pontas enviando.
fn volume(at: SocketAddr) -> Res {
    let porta = TcpListener::bind(at)?;
    let at = porta.local_addr()?;
    confere!(at.port() != 0);
    let outro = thread::spawn(move || -> std::io::Result<SocketAddr> {
        let (mut c, de) = porta.accept()?;
        let mut leitor = c.try_clone()?;
        let mut tudo = vec![];
        leitor.read_to_end(&mut tudo)?;
        c.write_all(&tudo)?;
        Ok(de)
    });
    let mut c = TcpStream::connect(at)?;
    confere!(c.peer_addr()? == at);
    let (enviado, de) = (dados(1_500_000), c.local_addr()?);
    let mut leitor = c.try_clone()?;
    let volta = thread::spawn(move || {
        let mut v = vec![];
        leitor.read_to_end(&mut v).map(|_| v)
    });
    c.write_all(&enviado)?;
    c.shutdown(Shutdown::Write)?;
    confere!(volta.join().unwrap()? == enviado);
    confere!(outro.join().unwrap()? == de);
    Ok(())
}

fn prazos_e_erros() -> Res {
    let porta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let at = porta.local_addr()?;
    confere!(tipo(TcpListener::bind(at)) == Some(ErrorKind::AddrInUse));
    porta.set_nonblocking(true)?;
    confere!(tipo(porta.accept()) == Some(ErrorKind::WouldBlock));
    porta.set_nonblocking(false)?;

    let mut a = TcpStream::connect_timeout(&at, Duration::from_secs(5))?;
    let (mut b, _) = porta.accept()?;
    a.set_nodelay(true)?;
    confere!(a.nodelay()? && !b.nodelay()?);
    let mut x = [0; 8];
    a.set_read_timeout(Some(Duration::from_millis(80)))?;
    confere!(a.read_timeout()? == Some(Duration::from_millis(80)));
    let antes = Instant::now();
    confere!(matches!(tipo(a.read(&mut x)), Some(ErrorKind::WouldBlock | ErrorKind::TimedOut)));
    confere!(antes.elapsed() >= Duration::from_millis(60));
    a.set_read_timeout(None)?;

    b.write_all(b"ola")?;
    confere!(a.peek(&mut x)? == 3 && a.peek(&mut x)? == 3);
    confere!(a.read(&mut x)? == 3 && &x[..3] == b"ola");
    a.set_nonblocking(true)?;
    confere!(tipo(a.read(&mut x)) == Some(ErrorKind::WouldBlock));
    // Sem ninguém lendo, as filas enchem.
    let grande = dados(100_000);
    let mut coube = 0;
    let cheio = loop {
        match a.write(&grande) {
            Ok(n) => coube += n,
            Err(e) => break e.kind(),
        }
        confere!(coube < 50_000_000);
    };
    confere!(cheio == ErrorKind::WouldBlock);
    let mut lido = vec![0; coube];
    b.read_exact(&mut lido)?;
    confere!(a.write(b"x")? == 1);
    a.set_nonblocking(false)?;

    drop(b); // sem ler o que chegou
    let caiu = loop {
        match a.write(&grande) {
            Ok(_) => thread::sleep(Duration::from_millis(5)),
            Err(e) => break e.kind(),
        }
    };
    confere!(matches!(caiu, ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted));

    drop(porta);
    confere!(tipo(TcpStream::connect(at)) == Some(ErrorKind::ConnectionRefused));
    Ok(())
}

fn mensagens() -> Res {
    let a = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let b = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let (la, lb) = (a.local_addr()?, b.local_addr()?);
    confere!(a.send_to(b"um", lb)? == 2);
    confere!(a.send_to(&dados(20_000), lb)? == 20_000);
    let mut x = vec![0; 30_000];
    confere!(b.recv_from(&mut x)? == (2, la) && &x[..2] == b"um");
    confere!(b.recv_from(&mut x)? == (20_000, la) && x[..20_000] == dados(20_000)[..]);
    b.connect(la)?;
    confere!(b.send(b"dois")? == 4 && a.recv(&mut x)? == 4);
    b.set_read_timeout(Some(Duration::from_millis(50)))?;
    confere!(matches!(tipo(b.recv(&mut x)), Some(ErrorKind::WouldBlock | ErrorKind::TimedOut)));
    a.set_broadcast(true)?;
    confere!(a.broadcast()? && !b.broadcast()?);
    Ok(())
}

/// Várias conexões ao mesmo tempo, cada uma em uma thread.
fn varias() -> Res {
    let porta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let at = porta.local_addr()?;
    let servidor = thread::spawn(move || -> std::io::Result<()> {
        for c in porta.incoming().take(12) {
            let mut c = c?;
            thread::spawn(move || {
                let mut b = [0; 100];
                while let Ok(n @ 1..) = c.read(&mut b) {
                    let _ = c.write_all(&b[..n]);
                }
            });
        }
        Ok(())
    });
    let clientes: Vec<_> = (0..12u8)
        .map(|i| {
            thread::spawn(move || -> std::io::Result<bool> {
                let mut c = TcpStream::connect(at)?;
                let mut b = [0; 40];
                for volta in 0..20 {
                    c.write_all(&[i ^ volta; 40])?;
                    c.read_exact(&mut b)?;
                    if b != [i ^ volta; 40] {
                        return Ok(false);
                    }
                }
                Ok(true)
            })
        })
        .collect();
    for c in clientes {
        confere!(c.join().unwrap()?);
    }
    servidor.join().unwrap()?;
    Ok(())
}

fn fora() -> Res {
    let longe = SocketAddr::from(([10, 0, 2, 2], 9));
    confere!(tipo(TcpStream::connect(longe)) == Some(ErrorKind::PermissionDenied));
    let u = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    confere!(tipo(u.send_to(b"x", longe)) == Some(ErrorKind::PermissionDenied));
    confere!(("example.com", 80).to_socket_addrs().is_err());
    Ok(())
}

fn buscar(computador: &str, porta: &str, caminho: &str) -> Res {
    let mut c = TcpStream::connect((computador, porta.parse()?))?;
    write!(c, "GET {caminho} HTTP/1.0\r\nHost: {computador}\r\n\r\n")?;
    let mut tudo = vec![];
    c.read_to_end(&mut tudo)?;
    let corpo = tudo.windows(4).position(|w| w == b"\r\n\r\n").ok_or("resposta sem cabeçalho")? + 4;
    let soma = tudo[corpo..].iter().fold(0u32, |s, &b| s.wrapping_mul(31).wrapping_add(b.into()));
    println!("{} bytes, soma {soma:08x}", tudo.len() - corpo);
    Ok(())
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(|s| &s[..]).collect();
    let resultado = match args[..] {
        [] => volume((Ipv4Addr::LOCALHOST, 0).into())
            .and_then(|()| volume((Ipv6Addr::LOCALHOST, 0).into()))
            .and_then(|()| prazos_e_erros())
            .and_then(|()| mensagens())
            .and_then(|()| varias())
            .and_then(|()| match ("localhost", 1).to_socket_addrs()?.next() {
                Some(a) if a.ip().is_loopback() => Ok(()),
                a => Err(format!("localhost: {a:?}").into()),
            }),
        ["fora"] => fora(),
        ["buscar", computador, porta, caminho] => buscar(computador, porta, caminho),
        _ => Err("uso: conexoes [fora | buscar COMPUTADOR PORTA CAMINHO]".into()),
    };
    if let Err(e) = resultado {
        println!("conexoes: {e}");
        std::process::exit(1);
    }
}
