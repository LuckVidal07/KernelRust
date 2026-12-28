//! Uma ponta da rede: a placa, ou a volta para o próprio computador.

use crate::link::Link;
use alloc::boxed::Box;
use alloc::vec::Vec;
use smoltcp::iface::{Config, Interface, PollIngressSingleResult, PollResult, SocketSet};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv6Address};

/// Pacotes tratados de uma vez, para que a rede não prenda o computador.
const BURST: usize = 256;

pub struct Side {
    /// Tem alguns milhares de bytes, demais para a pilha de quem mexe nos mapas.
    pub iface: Box<Interface>,
    pub sockets: SocketSet<'static>,
    pub link: Link,
}

impl Side {
    /// Só para programas deste computador.
    pub fn local(seed: u64, now: Instant) -> Self {
        let mut link = Link::new(true);
        let mut config = Config::new(HardwareAddress::Ip);
        config.random_seed = seed;
        let mut iface = Box::new(Interface::new(config, &mut link, now));
        iface.update_ip_addrs(|a| {
            let _ = a.push(IpCidr::new(IpAddress::v4(127, 0, 0, 1), 8));
            let _ = a.push(IpCidr::new(IpAddress::Ipv6(Ipv6Address::LOCALHOST), 128));
        });
        Self { iface, sockets: SocketSet::new(Vec::new()), link }
    }

    /// A placa de rede.
    pub fn cable(mac: [u8; 6], seed: u64, now: Instant) -> Self {
        let mut link = Link::new(false);
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
        config.random_seed = seed;
        config.slaac = true;
        let mut iface = Box::new(Interface::new(config, &mut link, now));
        iface.update_ip_addrs(|a| _ = a.push(IpCidr::new(link_address(mac).into(), 64)));
        Self { iface, sockets: SocketSet::new(Vec::new()), link }
    }

    /// Trata um pacote que chegou. `None` se não havia; senão, se algum soquete mudou.
    pub fn take(&mut self, now: Instant) -> Option<bool> {
        match self.iface.poll_ingress_single(now, &mut self.link, &mut self.sockets) {
            PollIngressSingleResult::None => None,
            PollIngressSingleResult::PacketProcessed => Some(false),
            PollIngressSingleResult::SocketStateChanged => Some(true),
        }
    }

    /// Envia o que os soquetes têm para enviar.
    pub fn give(&mut self, now: Instant) -> bool {
        self.iface.poll_maintenance(now);
        let mut any = false;
        for _ in 0..BURST {
            if self.iface.poll_egress(now, &mut self.link, &mut self.sockets) == PollResult::None {
                break;
            }
            any = true;
        }
        any
    }

    pub fn has(&self, address: IpAddress) -> bool {
        self.iface.has_ip_addr(address)
    }
}

/// Endereço IPv6 que vale só neste cabo, feito a partir do endereço da placa.
fn link_address([a, b, c, d, e, f]: [u8; 6]) -> Ipv6Address {
    Ipv6Address::from([0xfe, 0x80, 0, 0, 0, 0, 0, 0, a ^ 2, b, c, 0xff, 0xfe, d, e, f])
}
