//! O que as duas camadas têm em comum ao mover dados entre um programa e a rede.

use crate::io::Socket;
use crate::net::{NetError, SocketAddr};
use crate::{MemError, Memory, Services};
use alloc::vec::Vec;
use core::net::{Ipv4Addr, Ipv6Addr};

/// Maior trecho copiado por vez. Cabe qualquer mensagem.
const PART: usize = 64 << 10;

/// Por que uma operação não foi até o fim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Continua quando a rede andar.
    Wait,
    Net(NetError),
    Memory(MemError),
}
impl From<MemError> for Stop {
    fn from(e: MemError) -> Self {
        Self::Memory(e)
    }
}

/// Trechos da memória do programa que uma chamada lê ou escreve como um só: endereço e
/// tamanho.
pub struct Parts(pub Vec<(u64, u64)>);

impl Parts {
    pub fn len(&self) -> u64 {
        self.0.iter().fold(0, |n, p| n.saturating_add(p.1))
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Os trechos a partir de `skip`, com no máximo `most` bytes ao todo.
    fn after(&self, mut skip: u64, most: usize) -> impl Iterator<Item = (u64, usize)> {
        let mut left = most as u64;
        self.0.iter().filter_map(move |&(base, len)| {
            let cut = skip.min(len);
            skip -= cut;
            let n = (len - cut).min(left);
            left -= n;
            (n > 0).then_some((base.wrapping_add(cut), n as usize))
        })
    }
    /// Até uma parte dos dados do programa, a partir de `skip`.
    pub fn gather(&self, mem: &mut dyn Memory, skip: u64) -> Result<Vec<u8>, MemError> {
        let mut out = Vec::new();
        for (at, n) in self.after(skip, PART) {
            let start = out.len();
            out.resize(start + n, 0);
            mem.read(at, &mut out[start..])?;
        }
        Ok(out)
    }
    pub fn scatter(&self, mem: &mut dyn Memory, skip: u64, mut data: &[u8]) -> Result<(), MemError> {
        for (at, n) in self.after(skip, data.len()) {
            let (now, rest) = data.split_at(n);
            mem.write(at, now)?;
            data = rest;
        }
        Ok(())
    }
}

/// Resultado de uma leitura.
#[derive(Clone, Copy, Debug)]
pub struct Got {
    pub len: u64,
    /// Tamanho da mensagem inteira, que pode não ter cabido.
    pub full: u64,
    /// Só em mensagens.
    pub from: Option<SocketAddr>,
}

/// Envia tudo. Em fluxo, `done` guarda o que já foi, inclusive quando é preciso esperar.
pub fn send(
    s: &Socket,
    parts: &Parts,
    to: Option<SocketAddr>,
    done: &mut u64,
    sys: &mut dyn Services,
) -> Result<u64, Stop> {
    let len = parts.len();
    if !s.stream && len > PART as u64 {
        return Err(Stop::Net(NetError::TooLong));
    }
    loop {
        let data = parts.gather(sys.memory(), *done);
        let result = data.map_err(Stop::Memory).and_then(|data| {
            sys.net().send(s.id, &data, to).map_err(|e| if e == NetError::Again { Stop::Wait } else { Stop::Net(e) })
        });
        match result {
            Ok(n) => {
                *done += n as u64;
                if !s.stream || *done >= len {
                    return Ok(*done);
                }
            }
            Err(Stop::Wait) => return Err(Stop::Wait),
            Err(_) if *done > 0 => return Ok(*done),
            Err(e) => return Err(e),
        }
    }
}

/// Lê o que houver. `keep` deixa os dados para a próxima leitura; `all`, em fluxo, só termina
/// com o espaço cheio ou no fim da conexão.
pub fn receive(
    s: &Socket,
    parts: &Parts,
    keep: bool,
    all: bool,
    done: &mut u64,
    sys: &mut dyn Services,
) -> Result<Got, Stop> {
    let len = parts.len();
    loop {
        let mut buf = alloc::vec![0; len.saturating_sub(*done).min(PART as u64) as usize];
        let got = match sys.net().receive(s.id, &mut buf, keep) {
            Ok(got) => got,
            Err(NetError::Again) => return Err(Stop::Wait),
            Err(_) if *done > 0 => Default::default(),
            Err(e) => return Err(Stop::Net(e)),
        };
        parts.scatter(sys.memory(), *done, &buf[..got.len])?;
        *done += got.len as u64;
        if !s.stream {
            return Ok(Got { len: *done, full: got.full as u64, from: got.from });
        }
        if !all || keep || got.len == 0 || *done >= len {
            return Ok(Got { len: *done, full: *done, from: None });
        }
    }
}

/// `AF_INET`, igual nos dois sistemas.
const INET: u16 = 2;
/// Tamanho do maior endereço, o de IPv6.
pub const ADDRESS: usize = 28;

/// Lê um `sockaddr`. `inet6` é o número da família IPv6, que muda de um sistema para o outro.
/// `None` para a família que significa "nenhum".
pub fn read_address(b: &[u8], inet6: u16) -> Result<Option<SocketAddr>, NetError> {
    let Some((&[f0, f1], rest)) = b.split_first_chunk() else { return Err(NetError::Invalid) };
    let family = u16::from_le_bytes([f0, f1]);
    let port = rest.first_chunk().map_or(0, |p| u16::from_be_bytes(*p));
    match family {
        0 => Ok(None),
        INET if b.len() >= 16 => Ok(Some(SocketAddr::new(Ipv4Addr::new(b[4], b[5], b[6], b[7]).into(), port))),
        // O escopo pode faltar.
        f if f == inet6 && b.len() >= 24 => {
            let ip = Ipv6Addr::from(core::array::from_fn::<u8, 16, _>(|i| b[8 + i]));
            Ok(Some(SocketAddr::new(ip.into(), port)))
        }
        f if f == inet6 || f == INET => Err(NetError::Invalid),
        _ => Err(NetError::WrongFamily),
    }
}

pub fn write_address(a: SocketAddr, inet6: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(ADDRESS);
    b.extend((if a.is_ipv4() { INET } else { inet6 }).to_le_bytes());
    b.extend(a.port().to_be_bytes());
    match a {
        SocketAddr::V4(a) => {
            b.extend(a.ip().octets());
            b.extend([0; 8]);
        }
        SocketAddr::V6(a) => {
            b.extend([0; 4]);
            b.extend(a.ip().octets());
            b.extend(a.scope_id().to_le_bytes());
        }
    }
    b
}
