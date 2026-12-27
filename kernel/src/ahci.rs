//! Discos SATA por controladores AHCI, conforme a especificação publicada pela Intel.
//!
//! Um comando por vez, sem interrupções. Os dados passam por uma área própria, então
//! o disco nunca recebe endereços de memória de programas nem do heap.

use crate::arch::{cpu, pci, timer};
use crate::{mm, process};
use alloc::string::String;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{AtomicU64, Ordering, fence};
use fs::{Device, FsError, SECTOR};

const CLASS_AHCI: u32 = 0x01_06_01;
const ATA_SIGNATURE: u32 = 0x101;

// Registradores do controlador e, abaixo, de cada porta.
const CAP: u64 = 0;
const GHC: u64 = 4;
const PI: u64 = 0xc;
const CAP2: u64 = 0x24;
const BOHC: u64 = 0x28;

const CLB: u64 = 0;
const FB: u64 = 8;
const IS: u64 = 0x10;
const IE: u64 = 0x14;
const CMD: u64 = 0x18;
const TFD: u64 = 0x20;
const SIG: u64 = 0x24;
const SSTS: u64 = 0x28;
const SCTL: u64 = 0x2c;
const SERR: u64 = 0x30;
const CI: u64 = 0x38;

const START: u32 = 1;
const FIS_ENABLE: u32 = 1 << 4;
const FIS_RUNNING: u32 = 1 << 14;
const RUNNING: u32 = 1 << 15;
/// Erro em um comando: TFES, HBFS, HBDS, IFS.
const FAILED: u32 = 0xf << 27 & !(1 << 31) | 1 << 30;

// Partes da página de controle de cada porta.
const FIS_AT: u64 = 0x400;
const TABLE_AT: u64 = 0x500;
const PRDT_AT: u64 = TABLE_AT + 0x80;

/// Quadros da área de transferência: 64 KiB por comando.
const FRAMES: usize = 16;
const MAX_SECTORS: usize = FRAMES * PAGE as usize / SECTOR;

const IDENTIFY: u8 = 0xec;
const READ: u8 = 0x25;
const WRITE: u8 = 0x35;
const FLUSH: u8 = 0xea;

fn seconds(n: u64) -> u64 {
    n * timer::HZ
}

/// Espera `done`, com o relógio andando e cedendo a vez a cada tique.
fn wait(ticks: u64, mut done: impl FnMut() -> bool) -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let irq = cpu::disable_interrupts();
    cpu::enable_interrupts();
    let limit = timer::ticks() + ticks;
    let ok = loop {
        if done() {
            break true;
        }
        let now = timer::ticks();
        if now >= limit {
            // Outra tarefa pode ter usado todo esse tempo.
            break done();
        }
        core::hint::spin_loop();
        if LAST.load(Ordering::Relaxed) != now {
            process::yield_now();
            LAST.store(timer::ticks(), Ordering::Relaxed);
        }
    };
    if !irq {
        cpu::disable_interrupts();
    }
    ok
}

#[derive(Clone, Copy)]
struct Regs(u64);

impl Regs {
    fn get(self, at: u64) -> u32 {
        // SAFETY: registradores mapeados por `mm::map_device` para sempre.
        unsafe { ((self.0 + at) as *const u32).read_volatile() }
    }
    fn set(self, at: u64, v: u32) {
        // SAFETY: idem; só este módulo usa o controlador.
        unsafe { ((self.0 + at) as *mut u32).write_volatile(v) }
    }
}

pub struct Disk {
    port: Regs,
    /// Página com lista de comandos, respostas e tabela de transferência.
    control: u64,
    frames: [u64; FRAMES],
    sectors: u64,
    pub model: String,
    /// A porta não respondeu nem ao reinício: não é mais usada.
    dead: bool,
}

impl Disk {
    fn attach(hba: Regs, index: u64) -> Option<Self> {
        let port = Regs(hba.0 + 0x100 + index * 0x80);
        if port.get(SSTS) & 0xf != 3 {
            return None; // nada conectado
        }
        let wide = hba.get(CAP) >> 31 != 0;
        let mut got: Vec<u64> = (0..=FRAMES).map_while(|_| mm::alloc_frame()).collect();
        if got.len() <= FRAMES || got.iter().any(|&f| !wide && f >= 1 << 32) || !Self::stop(port) {
            got.into_iter().for_each(mm::free_frame);
            return None;
        }
        let control = got.pop()?;
        let mut disk =
            Self { port, control, frames: got.try_into().ok()?, sectors: 0, model: String::new(), dead: false };
        port.set(IE, 0);
        disk.start();
        let ready = |p: Regs| p.get(TFD) & 0x88 == 0 && p.get(SSTS) & 0xf == 3;
        if !wait(seconds(1), || ready(port)) {
            disk.reset();
            wait(seconds(10), || ready(port));
        }
        if !ready(port) || port.get(SIG) != ATA_SIGNATURE || !disk.identify() {
            // Leitor de CD, ou disco que não atende. Só devolve a memória se o
            // controlador parou mesmo de usá-la.
            if Self::stop(port) {
                disk.frames.into_iter().chain([control]).for_each(mm::free_frame);
            }
            return None;
        }
        Some(disk)
    }

    fn stop(port: Regs) -> bool {
        port.set(CMD, port.get(CMD) & !START);
        if !wait(seconds(1), || port.get(CMD) & RUNNING == 0) {
            return false;
        }
        port.set(CMD, port.get(CMD) & !FIS_ENABLE);
        wait(seconds(1), || port.get(CMD) & FIS_RUNNING == 0)
    }

    fn start(&self) {
        let p = self.port;
        for (reg, v) in [(CLB, self.control), (FB, self.control + FIS_AT)] {
            p.set(reg, v as u32);
            p.set(reg + 4, (v >> 32) as u32);
        }
        p.set(SERR, u32::MAX);
        p.set(IS, u32::MAX);
        p.set(CMD, p.get(CMD) | FIS_ENABLE);
        p.set(CMD, p.get(CMD) | START);
    }

    /// Reinicia a conexão com o disco.
    fn reset(&mut self) {
        self.dead = !Self::stop(self.port);
        if self.dead {
            return;
        }
        self.port.set(SCTL, 0x301);
        wait(2, || false); // pelo menos 1 ms, pela especificação
        self.port.set(SCTL, 0x300);
        wait(seconds(1), || self.port.get(SSTS) & 0xf == 3);
        self.start();
    }

    fn put(&self, at: u64, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            // SAFETY: dentro da página de controle, que é só deste disco.
            unsafe { mm::phys_to_virt(self.control + at).cast::<u32>().add(i).write_volatile(*w) };
        }
    }

    /// Executa um comando sobre os primeiros `count` setores da área.
    fn command(&mut self, op: u8, sector: u64, count: usize) -> Result<(), FsError> {
        if self.dead || !wait(seconds(10), || self.port.get(TFD) & 0x88 == 0) {
            return Err(FsError::Io);
        }
        let pages = (count * SECTOR).div_ceil(PAGE as usize);
        let write = u32::from(op == WRITE);
        self.put(0, &[5 | write << 6 | (pages as u32) << 16, 0, (self.control + TABLE_AT) as u32]);
        self.put(12, &[((self.control + TABLE_AT) >> 32) as u32]);
        let s = sector.to_le_bytes();
        let n = if op == IDENTIFY { 0 } else { count as u32 };
        self.put(
            TABLE_AT,
            &[
                u32::from_le_bytes([0x27, 0x80, op, 0]),
                u32::from_le_bytes([s[0], s[1], s[2], 0x40]),
                u32::from_le_bytes([s[3], s[4], s[5], 0]),
                n,
                0,
            ],
        );
        for (i, f) in self.frames[..pages].iter().enumerate() {
            let len = (count * SECTOR - i * PAGE as usize).min(PAGE as usize) as u32;
            self.put(PRDT_AT + i as u64 * 16, &[*f as u32, (*f >> 32) as u32, 0, len - 1]);
        }
        let port = self.port;
        port.set(IS, u32::MAX);
        fence(Ordering::SeqCst);
        port.set(CI, 1);
        let finished = wait(seconds(30), || port.get(CI) & 1 == 0 || port.get(IS) & FAILED != 0);
        fence(Ordering::SeqCst);
        if !finished || port.get(IS) & FAILED != 0 || port.get(TFD) & 0x21 != 0 {
            crate::log!("disco: comando {op:#x} no setor {sector} falhou, estado {:#x}", port.get(TFD));
            self.reset();
            return Err(FsError::Io);
        }
        Ok(())
    }

    /// Trechos da área de transferência, na ordem.
    fn pieces(&self, len: usize) -> impl Iterator<Item = (*mut u8, core::ops::Range<usize>)> {
        let page = PAGE as usize;
        self.frames
            .into_iter()
            .zip((0..len).step_by(page))
            .map(move |(f, at)| (mm::phys_to_virt(f), at..len.min(at + page)))
    }

    fn take(&self, buf: &mut [u8]) {
        for (p, r) in self.pieces(buf.len()) {
            let part = &mut buf[r];
            // SAFETY: quadro exclusivo deste disco, sem comando em andamento.
            unsafe { p.copy_to_nonoverlapping(part.as_mut_ptr(), part.len()) };
        }
    }

    fn identify(&mut self) -> bool {
        let mut id = [0u8; SECTOR];
        if self.command(IDENTIFY, 0, 1).is_err() {
            return false;
        }
        self.take(&mut id);
        let word = |i: usize| u16::from_le_bytes([id[i * 2], id[i * 2 + 1]]);
        // Cada palavra traz dois caracteres na ordem trocada.
        let model: String = (27..47).flat_map(|i| word(i).to_be_bytes()).filter(u8::is_ascii).map(char::from).collect();
        self.model = String::from(model.trim());
        self.sectors = (0..4).fold(0, |v, i| v | u64::from(word(100 + i)) << (16 * i));
        let lba48 = word(83) & 1 << 10 != 0;
        // Só setores de 512 bytes; os de 4096 usariam outra conta em todo lugar.
        let large = word(106) & 0xc000 == 0x4000 && word(106) & 1 << 12 != 0;
        lba48 && !large && self.sectors > 0
    }

    fn check(&self, sector: u64, len: usize) -> Result<(), FsError> {
        let end = sector.checked_add((len / SECTOR) as u64);
        if len.is_multiple_of(SECTOR) && end.is_some_and(|e| e <= self.sectors) { Ok(()) } else { Err(FsError::Io) }
    }
}

impl Device for Disk {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        self.check(sector, buf.len())?;
        for (i, part) in buf.chunks_mut(MAX_SECTORS * SECTOR).enumerate() {
            self.command(READ, sector + (i * MAX_SECTORS) as u64, part.len() / SECTOR)?;
            self.take(part);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        self.check(sector, data.len())?;
        for (i, part) in data.chunks(MAX_SECTORS * SECTOR).enumerate() {
            for (p, r) in self.pieces(part.len()) {
                // SAFETY: ver `take`.
                unsafe { p.copy_from_nonoverlapping(part[r.clone()].as_ptr(), r.len()) };
            }
            self.command(WRITE, sector + (i * MAX_SECTORS) as u64, part.len() / SECTOR)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), FsError> {
        self.command(FLUSH, 0, 0)
    }
}

fn controller(f: pci::Function) -> Option<Regs> {
    let bar = f.read(0x24);
    if bar & 1 != 0 || bar & !0xf == 0 {
        return None;
    }
    // SAFETY: liga o acesso à memória e desliga interrupções do dispositivo. Só este
    // módulo o usa, e todos os endereços que ele recebe vêm daqui.
    unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
    let hba = Regs(mm::map_device(u64::from(bar & !0xf), 0x1100)?);
    // Pede o controlador ao firmware, se ele ainda o usar.
    if hba.get(CAP2) & 1 != 0 {
        hba.set(BOHC, hba.get(BOHC) | 2);
        wait(seconds(2), || hba.get(BOHC) & 0x11 == 0);
    }
    hba.set(GHC, 1 << 31); // modo AHCI, sem interrupções
    Some(hba)
}

/// Discos encontrados em todos os controladores.
pub fn disks() -> Vec<Disk> {
    let mut out = Vec::new();
    for hba in pci::functions().filter(|f| f.class() == CLASS_AHCI).filter_map(controller) {
        let ports = hba.get(PI);
        out.extend((0..32).filter(|i| ports & 1 << i != 0).filter_map(|i| Disk::attach(hba, i)));
    }
    out
}
