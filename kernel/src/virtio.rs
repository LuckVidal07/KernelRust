//! Dispositivos virtio pelo barramento PCI, conforme a especificação 1.x da OASIS.
//!
//! Uma fila por dispositivo, sem interrupções. Os pedidos têm lugares fixos, então nada
//! é alocado ao enviar, e um pedido pode ser feito dentro da interrupção do relógio.

use crate::arch::pci;
use crate::mm;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{Ordering, fence};

const VENDOR: u16 = 0x1af4;
/// Capacidade PCI definida pelo fabricante, usada pelo virtio.
const VENDOR_CAPABILITY: u8 = 9;

// Partes que o dispositivo oferece.
const COMMON: u8 = 1;
const NOTIFY: u8 = 2;
const DEVICE: u8 = 4;
const SHARED: u8 = 8;

const ACKNOWLEDGE: u8 = 1;
const DRIVER: u8 = 2;
const DRIVER_OK: u8 = 4;
const FEATURES_OK: u8 = 8;
/// O dispositivo segue a versão 1 da especificação.
const VERSION_1: u64 = 1 << 32;

/// Registradores mapeados, acessados sempre no tamanho exato de cada um.
#[derive(Clone, Copy)]
pub struct Area {
    virt: u64,
    len: u64,
}

macro_rules! access {
    ($get:ident, $set:ident, $t:ty) => {
        #[allow(dead_code)]
        pub fn $get(self, at: u64) -> $t {
            assert!(at + size_of::<$t>() as u64 <= self.len);
            // SAFETY: dentro da área, mapeada para sempre.
            unsafe { ((self.virt + at) as *const $t).read_volatile() }
        }
        #[allow(dead_code)]
        fn $set(self, at: u64, v: $t) {
            assert!(at + size_of::<$t>() as u64 <= self.len);
            // SAFETY: idem; só este módulo escreve.
            unsafe { ((self.virt + at) as *mut $t).write_volatile(v) }
        }
    };
}
impl Area {
    access!(get8, set8, u8);
    access!(get16, set16, u16);
    access!(get32, set32, u32);

    fn set64(self, at: u64, v: u64) {
        self.set32(at, v as u32);
        self.set32(at + 4, (v >> 32) as u32);
    }
}

/// Memória do hospedeiro que o dispositivo mostra em uma faixa de endereços físicos.
#[derive(Clone, Copy)]
pub struct Shared {
    pub phys: u64,
    pub len: u64,
}

pub struct Device {
    common: Area,
    notify: Area,
    notify_step: u32,
    pub config: Area,
    pub shared: Option<Shared>,
    pub features: u64,
}

/// Uma área descrita pela capacidade em `at`: tipo, número, endereço e tamanho.
fn region(f: pci::Function, at: u32) -> Option<(u8, u8, u64, u64)> {
    let kind = (f.read(at) >> 24) as u8;
    let place = f.read(at + 4);
    let (mut offset, mut len) = (u64::from(f.read(at + 8)), u64::from(f.read(at + 12)));
    if kind == SHARED {
        offset |= u64::from(f.read(at + 16)) << 32;
        len |= u64::from(f.read(at + 20)) << 32;
    }
    let phys = f.memory_bar(place & 0xff)?.checked_add(offset)?;
    phys.checked_add(len)?;
    Some((kind, (place >> 8) as u8, phys, len))
}

impl Device {
    /// Procura o primeiro dispositivo do tipo `kind` e aceita, das capacidades em
    /// `wanted`, as que ele tiver.
    pub fn find(kind: u16, wanted: u64) -> Option<Self> {
        let f = pci::functions().find(|f| f.vendor_and_device() == (VENDOR, 0x1040 + kind))?;
        // SAFETY: liga o acesso à memória e desliga interrupções do dispositivo. Só este
        // módulo o usa, e todos os endereços que ele recebe vêm daqui.
        unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
        let (mut common, mut notify, mut config, mut shared) = (None, None, None, None);
        for at in f.capabilities(VENDOR_CAPABILITY) {
            let Some((kind, id, phys, len)) = region(f, at) else { continue };
            let map = || Some(Area { virt: mm::map_device(phys, len)?, len });
            // De cada tipo vale o primeiro, como manda a especificação.
            match kind {
                COMMON if common.is_none() && len >= 0x38 => common = map(),
                NOTIFY if notify.is_none() && len >= 2 => notify = map().map(|a| (a, f.read(at + 16))),
                DEVICE if config.is_none() && len > 0 => config = map(),
                SHARED if shared.is_none() && id == 1 && len > 0 => shared = Some(Shared { phys, len }),
                _ => {}
            }
        }
        let (common, (notify, notify_step), config) = (common?, notify?, config?);
        let mut d = Self { common, notify, notify_step, config, shared, features: 0 };
        d.reset().then_some(())?;
        d.add_status(ACKNOWLEDGE);
        d.add_status(DRIVER);
        let offered = (0..2).fold(0, |v, i| {
            common.set32(0, i);
            v | u64::from(common.get32(4)) << (32 * i)
        });
        d.features = offered & (wanted | VERSION_1);
        for i in 0..2 {
            common.set32(8, i);
            common.set32(12, (d.features >> (32 * i)) as u32);
        }
        d.add_status(FEATURES_OK);
        if offered & VERSION_1 == 0 || common.get8(20) & FEATURES_OK == 0 {
            d.reset();
            return None;
        }
        Some(d)
    }

    fn add_status(&self, bit: u8) {
        self.common.set8(20, self.common.get8(20) | bit);
    }

    /// Para o dispositivo. Depois disso ele não toca mais na memória.
    pub fn reset(&self) -> bool {
        self.common.set8(20, 0);
        crate::sync::wait(crate::arch::timer::HZ, || self.common.get8(20) == 0)
    }

    /// Prepara a fila zero e libera o dispositivo para uso.
    pub fn start(&self) -> Option<Queue> {
        let c = self.common;
        c.set16(22, 0);
        let size = c.get16(24).min(MAX_SIZE);
        if size < MIN_SIZE || !size.is_power_of_two() {
            return None;
        }
        let notify_at = u64::from(c.get16(30)) * u64::from(self.notify_step);
        if notify_at + 2 > self.notify.len {
            return None;
        }
        let frames: Vec<u64> = (0..FRAMES).map_while(|_| mm::alloc_frame()).collect();
        let Ok(frames) = <[u64; FRAMES]>::try_from(frames.as_slice()) else {
            frames.into_iter().for_each(mm::free_frame);
            return None;
        };
        c.set16(24, size);
        c.set16(16, 0xffff); // sem interrupções
        c.set16(26, 0xffff);
        for (at, f) in [(32, frames[0]), (40, frames[1]), (48, frames[2])] {
            c.set64(at, f);
        }
        c.set16(28, 1);
        self.add_status(DRIVER_OK);
        Some(Queue { frames, size, next: 0, seen: 0, busy: [false; SLOTS], notify: self.notify, notify_at })
    }
}

/// Lugares para pedidos simultâneos: dois curtos, um para pedidos longos e um para cada
/// cliente.
pub const SLOTS: usize = 3 + CLIENTS;
pub const CLIENTS: usize = 4;
const LONG: usize = 2;
/// Descritores de cada lugar curto e de cada cliente. O lugar longo fica com os outros.
const SHORT: u16 = 2;
const CLIENT: u16 = 20;
/// Trechos que cabem no pedido de um cliente.
pub const CLIENT_PIECES: usize = CLIENT as usize - 2;
const MIN_SIZE: u16 = 32;
/// A tabela de descritores ocupa uma página. Só uma fila deste tamanho atende clientes.
const MAX_SIZE: u16 = 256;
/// Descritores, pedidos, conclusões e, para cada lugar, o pedido e a resposta.
const FRAMES: usize = 3 + 2 * SLOTS;

/// O descritor continua em outro, ou é escrito pelo dispositivo.
const NEXT: u16 = 1;
const WRITABLE: u16 = 2;

pub struct Queue {
    frames: [u64; FRAMES],
    size: u16,
    next: u16,
    seen: u16,
    busy: [bool; SLOTS],
    notify: Area,
    notify_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong;

impl Queue {
    fn frame(&self, i: usize) -> *mut u8 {
        mm::phys_to_virt(self.frames[i])
    }

    pub fn has_clients(&self) -> bool {
        self.size == MAX_SIZE
    }

    /// Primeiro descritor do lugar e quantos ele tem.
    fn place(&self, slot: usize) -> (u16, u16) {
        let clients = if self.has_clients() { CLIENTS as u16 * CLIENT } else { 0 };
        match slot {
            ..LONG => (slot as u16 * SHORT, SHORT),
            LONG => (LONG as u16 * SHORT, self.size - LONG as u16 * SHORT - clients),
            _ if clients == 0 => (self.size, 0),
            _ => (self.size - clients + (slot - LONG - 1) as u16 * CLIENT, CLIENT),
        }
    }

    fn describe(&mut self, i: u16, (addr, len): (u64, u32), flags: u16) {
        let words = [addr, u64::from(len) | u64::from(flags) << 32 | u64::from(i + 1) << 48];
        // SAFETY: `i < size`, e a tabela só é lida pelo dispositivo após `send`.
        unsafe { self.frame(0).cast::<[u64; 2]>().add(usize::from(i)).write_volatile(words) };
    }

    /// Envia `request`, seguido dos trechos físicos de `extra`. Quem chama garante que os
    /// trechos continuam válidos até `is_done`.
    pub fn send(&mut self, slot: usize, request: &[u8], extra: &[(u64, u32)]) -> Result<(), TooLong> {
        assert!(!self.busy[slot], "pedido em lugar ocupado");
        let (head, count) = self.place(slot);
        if request.len() > PAGE as usize || extra.len() + 2 > usize::from(count) {
            return Err(TooLong);
        }
        let (out, back) = (3 + 2 * slot, 4 + 2 * slot);
        // SAFETY: quadros exclusivos deste lugar, sem pedido em andamento.
        unsafe {
            self.frame(out).copy_from_nonoverlapping(request.as_ptr(), request.len());
            self.frame(back).write_bytes(0, PAGE as usize);
        }
        self.describe(head, (self.frames[out], request.len() as u32), NEXT);
        let mut at = head + 1;
        for &piece in extra {
            self.describe(at, piece, NEXT);
            at += 1;
        }
        self.describe(at, (self.frames[back], PAGE as u32), WRITABLE);
        let available = self.frame(1).cast::<u16>();
        // SAFETY: anel de `size` posições depois de dois campos, dentro da página.
        unsafe { available.add(2 + usize::from(self.next % self.size)).write_volatile(head) };
        fence(Ordering::SeqCst);
        self.next = self.next.wrapping_add(1);
        // SAFETY: idem.
        unsafe { available.add(1).write_volatile(self.next) };
        fence(Ordering::SeqCst);
        self.busy[slot] = true;
        self.notify.set16(self.notify_at, 0);
        Ok(())
    }

    pub fn is_done(&mut self, slot: usize) -> bool {
        let used = self.frame(2);
        // SAFETY: anel de `size` pares de 4 bytes depois de 4 bytes, dentro da página.
        while unsafe { used.cast::<u16>().add(1).read_volatile() } != self.seen {
            fence(Ordering::SeqCst);
            // SAFETY: idem.
            let id = unsafe { used.cast::<u32>().add(1 + usize::from(self.seen % self.size) * 2).read_volatile() };
            self.seen = self.seen.wrapping_add(1);
            // O número vem de fora: um desconhecido é ignorado.
            if let Some(slot) = (0..SLOTS).find(|&s| u32::from(self.place(s).0) == id) {
                self.busy[slot] = false;
            }
        }
        !self.busy[slot]
    }

    /// Resposta do último pedido deste lugar, já terminado.
    pub fn response(&self, slot: usize) -> &[u8] {
        assert!(!self.busy[slot], "resposta ainda não chegou");
        // SAFETY: o quadro só é escrito com um pedido em andamento, e `send` exige
        // acesso exclusivo.
        unsafe { core::slice::from_raw_parts(self.frame(4 + 2 * slot), PAGE as usize) }
    }
}
