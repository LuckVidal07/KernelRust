//! O que fica entre a pilha e o cabo: filas de quadros. O driver as esvazia e enche.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use smoltcp::phy::{self, ChecksumCapabilities, Device, DeviceCapabilities, Medium};
use smoltcp::time::Instant;

/// Quadros que esperam em cada sentido. O que não couber se perde, como em um cabo.
const MOST: usize = 512;
/// Maior quadro Ethernet, sem a soma de verificação.
pub const FRAME: usize = 1514;
/// Maior pacote que um programa manda a outro neste mesmo computador.
const LOCAL: usize = 65535;

pub struct Link {
    pub incoming: VecDeque<Vec<u8>>,
    pub outgoing: VecDeque<Vec<u8>>,
    /// O que sai volta, sem cabo nenhum.
    local: bool,
}

impl Link {
    pub fn new(local: bool) -> Self {
        Self { incoming: VecDeque::new(), outgoing: VecDeque::new(), local }
    }
    pub fn receive(&mut self, frame: &[u8]) {
        if self.incoming.len() < MOST {
            self.incoming.push_back(frame.into());
        }
    }
}

impl Device for Link {
    type RxToken<'a> = Arrived;
    type TxToken<'a> = Leaving<'a>;

    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        if self.local {
            c.medium = Medium::Ip;
            c.max_transmission_unit = LOCAL;
            // A memória não estraga pacotes.
            c.checksum = ChecksumCapabilities::ignored();
        } else {
            c.medium = Medium::Ethernet;
            c.max_transmission_unit = FRAME;
        }
        c
    }

    fn receive(&mut self, now: Instant) -> Option<(Arrived, Leaving<'_>)> {
        if self.incoming.is_empty() {
            return None;
        }
        // Uma resposta tem que caber, mesmo com a fila cheia.
        let frame = self.incoming.pop_front()?;
        let _ = now;
        Some((Arrived(frame), Leaving(if self.local { &mut self.incoming } else { &mut self.outgoing })))
    }

    fn transmit(&mut self, _: Instant) -> Option<Leaving<'_>> {
        let queue = if self.local { &mut self.incoming } else { &mut self.outgoing };
        (queue.len() < MOST).then_some(Leaving(queue))
    }
}

pub struct Arrived(Vec<u8>);

impl phy::RxToken for Arrived {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

pub struct Leaving<'a>(&'a mut VecDeque<Vec<u8>>);

impl phy::TxToken for Leaving<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut frame = alloc::vec![0; len];
        let result = f(&mut frame);
        self.0.push_back(frame);
        result
    }
}
