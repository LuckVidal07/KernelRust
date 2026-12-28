//! Placas de rede da Realtek: RTL8168/8111 (gigabit, comum em placas-mãe) e RTL8139C+ (a que
//! o QEMU oferece). As duas usam as mesmas filas de descritores.
//!
//! Feito a partir das folhas de dados publicadas do RTL8169SC e do RTL8139C+. O que elas não
//! trazem sobre os modelos mais novos foi conferido no driver `re` do FreeBSD.

use crate::arch::pci;
use crate::mm;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{Ordering, fence};
use net::FRAME;

const VENDOR: u16 = 0x10ec;

const ADDRESS: u64 = 0x00;
const MULTICAST: u64 = 0x08;
const SEND_RING: u64 = 0x20;
const COMMAND: u64 = 0x37;
const POLL: u64 = 0x38;
const POLL_8139: u64 = 0xd9;
const INTERRUPTS: u64 = 0x3c;
const EVENTS: u64 = 0x3e;
const SEND_CONFIG: u64 = 0x40;
const RECEIVE_CONFIG: u64 = 0x44;
const LOCK: u64 = 0x50;
const LINK_8139: u64 = 0x58;
const LINK: u64 = 0x6c;
const LARGEST_RECEIVED: u64 = 0xda;
const PLUS: u64 = 0xe0;
const RECEIVE_RING: u64 = 0xe4;
const LARGEST_SENT: u64 = 0xec;
const MISC: u64 = 0xf0;

const RESET: u8 = 1 << 4;
const RUN: u8 = 1 << 3 | 1 << 2;
const UNLOCKED: u8 = 0xc0;
/// Só nos modelos a partir do 8168G: a recepção começa bloqueada.
const GATE: u32 = 1 << 19;
/// Sem limite por acesso à memória; quadros para este endereço, de difusão e de grupo.
const RECEIVE: u32 = 7 << 13 | 7 << 8 | 1 << 3 | 1 << 2 | 1 << 1;
/// Entrega o quadro só quando está inteiro na memória (8168E e F, e do G em diante).
const WHOLE: u32 = 0x3800;
const WHOLE_NEW: u32 = 0x800;
const SEND: u32 = 3 << 24 | 7 << 8;

// Marcas de um descritor.
const OWNED: u32 = 1 << 31;
const END: u32 = 1 << 30;
const FIRST: u32 = 1 << 29;
const LAST: u32 = 1 << 28;

/// Bytes de cada área; duas por página.
const AREA: u64 = PAGE / 2;

struct Ring {
    list: u64,
    areas: Vec<u64>,
    len: usize,
    next: usize,
}

impl Ring {
    /// `None` se faltar memória. O que já foi alocado fica perdido, no início do sistema.
    fn new(len: usize) -> Option<Self> {
        let areas = (0..len.div_ceil(2)).map(|_| mm::alloc_frame()).collect::<Option<_>>()?;
        Some(Self { list: mm::alloc_frame()?, areas, len, next: 0 })
    }
    fn area(&self, i: usize) -> u64 {
        self.areas[i / 2] + (i % 2) as u64 * AREA
    }
    fn at(&self, i: usize) -> *mut u32 {
        assert!(i < self.len);
        // SAFETY: a lista ocupa uma página, com 16 bytes por descritor.
        unsafe { mm::phys_to_virt(self.list).cast::<u32>().add(i * 4) }
    }
    fn flags(&self, i: usize) -> u32 {
        // SAFETY: ver `at`; a placa também escreve aqui.
        let v = unsafe { self.at(i).read_volatile() };
        fence(Ordering::SeqCst);
        v
    }
    /// Entrega um descritor à placa.
    fn give(&self, i: usize, flags: u32) {
        let area = self.area(i);
        let end = if i + 1 == self.len { END } else { 0 };
        // SAFETY: ver `at`. O dono muda por último, com o resto já escrito.
        unsafe {
            self.at(i).add(1).write_volatile(0);
            self.at(i).add(2).write_volatile(area as u32);
            self.at(i).add(3).write_volatile((area >> 32) as u32);
            fence(Ordering::SeqCst);
            self.at(i).write_volatile(flags | end | OWNED);
        }
        fence(Ordering::SeqCst);
    }
    fn advance(&mut self) {
        self.next = (self.next + 1) % self.len;
    }
}

pub struct Card {
    regs: u64,
    gigabit: bool,
    pub model: &'static str,
    pub mac: [u8; 6],
    received: Ring,
    sent: Ring,
}

impl Card {
    fn get8(&self, at: u64) -> u8 {
        // SAFETY: registrador dentro da área mapeada; só este módulo usa a placa.
        unsafe { ((self.regs + at) as *const u8).read_volatile() }
    }
    fn get32(&self, at: u64) -> u32 {
        // SAFETY: idem.
        unsafe { ((self.regs + at) as *const u32).read_volatile() }
    }
    fn set8(&self, at: u64, v: u8) {
        // SAFETY: idem.
        unsafe { ((self.regs + at) as *mut u8).write_volatile(v) }
    }
    fn set16(&self, at: u64, v: u16) {
        // SAFETY: idem.
        unsafe { ((self.regs + at) as *mut u16).write_volatile(v) }
    }
    fn set32(&self, at: u64, v: u32) {
        // SAFETY: idem.
        unsafe { ((self.regs + at) as *mut u32).write_volatile(v) }
    }

    /// A primeira placa conhecida que funcionar.
    pub fn find() -> Option<Self> {
        pci::functions().find_map(|f| {
            let gigabit = match f.vendor_and_device() {
                (VENDOR, 0x8168 | 0x8161) => true,
                // O 8139 comum tem o mesmo número, mas não as filas.
                (VENDOR, 0x8139) if f.read(8) as u8 >= 0x20 => false,
                _ => return None,
            };
            Self::start(f, gigabit)
        })
    }

    fn start(f: pci::Function, gigabit: bool) -> Option<Self> {
        wake(f);
        let bar = (0..6).find_map(|i| f.memory_bar(i))?;
        // SAFETY: liga o acesso à memória e desliga as interrupções da placa. Todos os
        // endereços que ela recebe vêm daqui.
        unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
        let regs = mm::map_device(bar, 0x100)?;
        // O 8139C+ aceita no máximo 64 descritores.
        let len = if gigabit { 256 } else { 64 };
        let mut c = Self { regs, gigabit, model: "", mac: [0; 6], received: Ring::new(len)?, sent: Ring::new(len)? };
        c.set16(INTERRUPTS, 0);
        c.set8(COMMAND, RESET);
        if !crate::sync::wait(crate::arch::timer::HZ / 5, || c.get8(COMMAND) & RESET == 0) {
            crate::log!("rede: a placa não reiniciou");
            return None;
        }
        c.mac = core::array::from_fn(|i| c.get8(ADDRESS + i as u64));
        if c.mac == [0; 6] || c.mac[0] & 1 != 0 {
            crate::log!("rede: endereço da placa inválido: {:02x?}", c.mac);
            return None;
        }
        let version = c.get32(SEND_CONFIG) & 0x7c80_0000;
        let newer = gigabit && version >= 0x4c00_0000;
        c.model = match (gigabit, newer) {
            (false, _) => "Realtek RTL8139C+",
            (_, false) => "Realtek RTL8168/8111",
            _ => "Realtek RTL8168/8111 (G ou mais nova)",
        };
        crate::log!("rede: {}, versão {version:#x}", c.model);

        for i in 0..len {
            c.received.give(i, AREA as u32);
        }
        c.set8(LOCK, UNLOCKED);
        // O bit 3 junta leituras; os dois primeiros ligam as filas do 8139C+.
        c.set16(PLUS, 1 << 3 | 0b11);
        for (at, ring) in [(SEND_RING, &c.sent), (RECEIVE_RING, &c.received)] {
            // A metade alta primeiro: a baixa é a que vale.
            c.set32(at + 4, (ring.list >> 32) as u32);
            c.set32(at, ring.list as u32);
        }
        c.set32(MULTICAST, u32::MAX);
        c.set32(MULTICAST + 4, u32::MAX);
        if newer {
            c.set32(MISC, c.get32(MISC) & !GATE);
        } else {
            // Nas anteriores, as configurações só valem com a placa já ligada.
            c.set8(COMMAND, RUN);
        }
        c.set32(SEND_CONFIG, SEND);
        let whole = match version {
            _ if !gigabit => 0,
            0x4c00_0000.. => WHOLE_NEW,
            0x2c00_0000 | 0x2c80_0000 | 0x4800_0000 => WHOLE,
            _ => 0,
        };
        c.set32(RECEIVE_CONFIG, RECEIVE | whole);
        if gigabit {
            c.set16(LARGEST_RECEIVED, AREA as u16);
            c.set8(LARGEST_SENT, 0x3b);
        }
        c.set8(COMMAND, RUN);
        c.set8(LOCK, 0);
        c.set16(EVENTS, u16::MAX);
        Some(c)
    }

    /// Há cabo ligado?
    pub fn linked(&self) -> bool {
        // No 8139 o bit 2 diz que não há.
        if self.gigabit { self.get8(LINK) & 2 != 0 } else { self.get8(LINK_8139) & 4 == 0 }
    }

    /// Entrega cada quadro que chegou. Devolve quantos foram.
    pub fn receive(&mut self, mut take: impl FnMut(&[u8])) -> usize {
        let mut n = 0;
        while n < self.received.len {
            let i = self.received.next;
            let flags = self.received.flags(i);
            if flags & OWNED != 0 {
                break;
            }
            let (length, error) = if self.gigabit { (0x3fff, 1 << 21) } else { (0x1fff, 1 << 20) };
            // Os 4 últimos são a soma de verificação do cabo.
            let len = ((flags & length) as usize).saturating_sub(4);
            if flags & (FIRST | LAST) == FIRST | LAST && flags & error == 0 && (14..=FRAME + 4).contains(&len) {
                // SAFETY: a área tem `AREA` bytes, e a placa não a usa até `give`.
                take(unsafe { core::slice::from_raw_parts(mm::phys_to_virt(self.received.area(i)), len) });
            }
            self.received.give(i, AREA as u32);
            self.received.advance();
            n += 1;
        }
        n
    }

    /// `false` se a fila está cheia.
    pub fn send(&mut self, frame: &[u8]) -> bool {
        /// Menor quadro que um cabo aceita, sem a soma.
        const SHORTEST: usize = 60;
        let i = self.sent.next;
        if self.sent.flags(i) & OWNED != 0 {
            return false;
        }
        if frame.len() > FRAME {
            return true;
        }
        let len = frame.len().max(SHORTEST);
        let area = mm::phys_to_virt(self.sent.area(i));
        // SAFETY: cabe na área, que a placa não está usando.
        unsafe {
            area.copy_from_nonoverlapping(frame.as_ptr(), frame.len());
            area.add(frame.len()).write_bytes(0, len - frame.len());
        }
        self.sent.give(i, len as u32 | FIRST | LAST);
        self.sent.advance();
        self.set8(if self.gigabit { POLL } else { POLL_8139 }, 1 << 6);
        true
    }
}

/// Tira a placa do modo de economia em que o firmware pode tê-la deixado.
fn wake(f: pci::Function) {
    const CAPABILITIES: u32 = 1 << 20;
    const POWER: u32 = 1;
    if f.read(4) & CAPABILITIES == 0 {
        return;
    }
    let mut at = f.read(0x34) & 0xfc;
    for _ in 0..48 {
        if at == 0 {
            return;
        }
        let v = f.read(at);
        if v & 0xff == POWER {
            let state = f.read(at + 4);
            if state & 3 != 0 {
                // SAFETY: estado D0, o de funcionamento normal. O bit 15 se apaga com 1.
                unsafe { f.write(at + 4, state & !(3 | 1 << 15)) };
                crate::sync::wait(3, || false);
            }
            return;
        }
        at = v >> 8 & 0xfc;
    }
}
