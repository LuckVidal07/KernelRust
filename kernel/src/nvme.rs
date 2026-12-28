//! Discos NVMe, conforme a especificação publicada pela NVM Express.
//!
//! Um comando por vez, em duas filas (administração e dados), sem interrupções.

use crate::arch::{pci, timer};
use crate::dma::{self, Area, FRAMES};
use crate::mm;
use crate::sync::{Mutex, wait};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{Ordering, fence};
use fs::{Device, FsError, SECTOR};

const CLASS_NVME: u32 = 0x01_08_02;

// Registradores.
const CAP: u64 = 0;
const VERSION: u64 = 8;
const INTERRUPTS_OFF: u64 = 0xc;
const CONFIG: u64 = 0x14;
const STATUS: u64 = 0x1c;
const ADMIN_SIZES: u64 = 0x24;
const ADMIN_SUBMIT: u64 = 0x28;
const ADMIN_COMPLETE: u64 = 0x30;
const BELLS: u64 = 0x1000;

/// Ligado, comandos de 64 bytes, respostas de 16 e páginas de 4 KiB.
const ON: u32 = 1 | 6 << 16 | 4 << 20;
const SHUTDOWN: u32 = 1 << 14;
const READY: u32 = 1;
const FATAL: u32 = 2;

const ADMIN: usize = 0;
const DATA: usize = 1;

const CREATE_SUBMIT: u32 = 1;
const CREATE_COMPLETE: u32 = 5;
const IDENTIFY: u32 = 6;
const SET_FEATURES: u32 = 9;
const FLUSH: u32 = 0;
const WRITE: u32 = 1;
const READ: u32 = 2;

/// O que `IDENTIFY` descreve.
const NAMESPACE: u32 = 0;
const CONTROLLER: u32 = 1;
const ACTIVE: u32 = 2;

/// Lugares em cada fila. Só um é usado por vez.
const DEPTH: u16 = 8;
/// Onde fica a lista de páginas de um comando, na página das respostas de dados.
const LIST: u64 = 0x800;
const PAGE_SECTORS: usize = PAGE as usize / SECTOR;
/// Um disco comum tem um só; em servidores há mais.
const MOST_NAMESPACES: usize = 16;

fn seconds(n: u64) -> u64 {
    n * timer::HZ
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
    fn set_address(self, at: u64, v: u64) {
        self.set(at, v as u32);
        self.set(at + 4, (v >> 32) as u32);
    }
}

#[derive(Clone, Copy, Default)]
struct Queue {
    submit: u64,
    complete: u64,
    tail: u16,
    head: u16,
    /// Valor que marca as respostas ainda não lidas; muda a cada volta da fila.
    phase: bool,
}

struct Command {
    op: u32,
    namespace: u32,
    /// Quantas páginas da área o comando usa.
    pages: usize,
    args: [u32; 3],
}

struct Controller {
    regs: Regs,
    /// Espera máxima para ligar ou desligar, em tiques.
    patience: u64,
    /// Distância entre os avisos de cada fila.
    stride: u64,
    queues: [Queue; 2],
    area: Area,
    next: u16,
    /// Maior transferência, em setores.
    most: usize,
    /// Quantos discos pode ter.
    count: u32,
    model: String,
    /// Não respondeu nem ao reinício: não é mais usado, e a memória dele não volta.
    dead: bool,
}

impl Controller {
    fn open(f: pci::Function) -> Option<Self> {
        let base = f.memory_bar(0)?;
        // SAFETY: liga o acesso à memória e desliga interrupções do dispositivo. Só este
        // módulo o usa, e todos os endereços que ele recebe vêm daqui.
        unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
        let first = Regs(mm::map_device(base, 0x40)?);
        let (low, high) = (first.get(CAP), first.get(CAP + 4));
        let (nvm, smallest) = (high >> 5 & 1 != 0, high >> 16 & 0xf);
        if low == u32::MAX || !nvm || smallest != 0 || (low as u16) < DEPTH - 1 {
            crate::log!("nvme: controlador sem os recursos usados aqui: {high:#x} {low:#x}");
            return None;
        }
        let stride = 4 << (high & 0xf);
        let regs = Regs(mm::map_device(base, BELLS + 4 * stride)?);
        let patience = (u64::from(low >> 24) * timer::HZ).div_ceil(2) + timer::HZ;
        let [a, b, c, d] = dma::frames(true)?;
        let Some(area) = Area::new(true) else {
            [a, b, c, d].into_iter().for_each(mm::free_frame);
            return None;
        };
        let queue = |submit, complete| Queue { submit, complete, ..Queue::default() };
        // Se algo falhar daqui em diante, `drop` o desliga antes de devolver a memória.
        let mut new = Self {
            regs,
            patience,
            stride,
            queues: [queue(a, b), queue(c, d)],
            area,
            next: 0,
            most: FRAMES * PAGE_SECTORS,
            count: 0,
            model: String::new(),
            dead: false,
        };
        (new.start() && new.identify()).then_some(new)
    }

    /// Desliga o controlador; depois disso, ele não usa mais a memória.
    fn stop(&self) -> bool {
        self.regs.set(CONFIG, self.regs.get(CONFIG) & !1);
        wait(self.patience, || self.regs.get(STATUS) & READY == 0)
    }

    /// Liga o controlador, com as filas vazias.
    fn start(&mut self) -> bool {
        self.dead = !self.stop();
        if self.dead {
            crate::log!("nvme: o controlador não desligou, estado {:#x}", self.regs.get(STATUS));
            return false;
        }
        for q in &mut self.queues {
            for at in [q.submit, q.complete] {
                // SAFETY: páginas deste controlador, que está desligado.
                unsafe { mm::phys_to_virt(at).write_bytes(0, PAGE as usize) };
            }
            *q = Queue { submit: q.submit, complete: q.complete, tail: 0, head: 0, phase: true };
        }
        let (r, size) = (self.regs, u32::from(DEPTH) - 1);
        r.set(INTERRUPTS_OFF, u32::MAX);
        r.set(ADMIN_SIZES, size << 16 | size);
        r.set_address(ADMIN_SUBMIT, self.queues[ADMIN].submit);
        r.set_address(ADMIN_COMPLETE, self.queues[ADMIN].complete);
        fence(Ordering::SeqCst);
        r.set(CONFIG, ON);
        wait(self.patience, || r.get(STATUS) & (READY | FATAL) != 0);
        if r.get(STATUS) & (READY | FATAL) != READY {
            crate::log!("nvme: o controlador não ligou, estado {:#x}", r.get(STATUS));
            return false;
        }
        let Queue { submit, complete, .. } = self.queues[DATA];
        // Uma fila de cada tipo, contínuas na memória e sem interrupção.
        self.admin(SET_FEATURES, [7, 0, 0], None)
            && self.admin(CREATE_COMPLETE, [size << 16 | 1, 1, 0], Some(complete))
            && self.admin(CREATE_SUBMIT, [size << 16 | 1, 1 << 16 | 1, 0], Some(submit))
    }

    fn admin(&mut self, op: u32, args: [u32; 3], at: Option<u64>) -> bool {
        self.send(ADMIN, &Command { op, namespace: 0, pages: 0, args }, at).is_ok()
    }

    fn run(&mut self, queue: usize, c: &Command) -> Result<(), FsError> {
        if self.dead {
            return Err(FsError::Io);
        }
        let first = (c.pages > 0).then_some(self.area.0[0]);
        self.send(queue, c, first).map_err(|lost| {
            if lost && !self.start() {
                self.dead = true;
            }
            FsError::Io
        })
    }

    /// Envia um comando e espera a resposta. O erro diz se o controlador se perdeu e precisa
    /// ser reiniciado.
    fn send(&mut self, queue: usize, c: &Command, first: Option<u64>) -> Result<(), bool> {
        let list = self.queues[DATA].complete + LIST;
        let second = match c.pages {
            0 | 1 => 0,
            2 => self.area.0[1],
            n => {
                for (i, f) in self.area.0[1..n].iter().enumerate() {
                    // SAFETY: fim da página de respostas, que a fila não usa.
                    unsafe { mm::phys_to_virt(list).cast::<u64>().add(i).write_volatile(*f) };
                }
                list
            }
        };
        let id = self.next;
        self.next = id.wrapping_add(1);
        let (regs, stride) = (self.regs, self.stride);
        let q = &mut self.queues[queue];
        let mut words = [0; 16];
        (words[0], words[1]) = (c.op | u32::from(id) << 16, c.namespace);
        for (at, v) in [(6, first.unwrap_or(0)), (8, second)] {
            (words[at], words[at + 1]) = (v as u32, (v >> 32) as u32);
        }
        words[10..13].copy_from_slice(&c.args);
        for (i, w) in words.iter().enumerate() {
            // SAFETY: lugar livre da fila deste controlador, com DEPTH comandos de 64 bytes.
            unsafe { mm::phys_to_virt(q.submit).cast::<u32>().add(usize::from(q.tail) * 16 + i).write_volatile(*w) };
        }
        fence(Ordering::SeqCst);
        q.tail = (q.tail + 1) % DEPTH;
        let bells = BELLS + 2 * queue as u64 * stride;
        regs.set(bells, q.tail.into());

        // SAFETY: a fila tem DEPTH respostas de 16 bytes; lê a palavra 2 ou 3 da próxima.
        let answer = |i: usize| unsafe {
            mm::phys_to_virt(q.complete).cast::<u32>().add(usize::from(q.head) * 4 + i).read_volatile()
        };
        let arrived = || (answer(3) >> 16 & 1 != 0) == q.phase;
        let broken = || regs.get(STATUS) & (READY | FATAL) != READY;
        // Perguntar pelo estado é lento: só depois de muita espera.
        let mut turns = 0u32;
        wait(seconds(30), || {
            turns = turns.wrapping_add(1);
            arrived() || turns.is_multiple_of(4096) && broken()
        });
        fence(Ordering::SeqCst);
        let end = answer(3);
        if !arrived() || end as u16 != id {
            crate::log!("nvme: comando {queue}/{:#x} sem resposta, estado {:#x}", c.op, regs.get(STATUS));
            return Err(true);
        }
        q.head = (q.head + 1) % DEPTH;
        q.phase ^= q.head == 0;
        regs.set(bells + stride, q.head.into());
        match end >> 17 & 0x7ff {
            0 => Ok(()),
            code => {
                crate::log!("nvme: comando {queue}/{:#x} em {:?} falhou, código {code:#x}", c.op, c.args);
                Err(false)
            }
        }
    }

    /// Pede uma descrição de 4096 bytes, que fica no começo da área.
    fn describe(&mut self, what: u32, namespace: u32) -> Option<Vec<u8>> {
        self.run(ADMIN, &Command { op: IDENTIFY, namespace, pages: 1, args: [what, 0, 0] }).ok()?;
        let mut out = alloc::vec![0; PAGE as usize];
        self.area.take(&mut out);
        Some(out)
    }

    fn identify(&mut self) -> bool {
        let Some(id) = self.describe(CONTROLLER, 0) else { return false };
        let model: String = id[24..64].iter().filter(|b| (0x20..0x7f).contains(*b)).map(|&b| char::from(b)).collect();
        self.model = String::from(model.trim());
        self.count = u32::from_le_bytes([id[516], id[517], id[518], id[519]]);
        // Zero é "sem limite".
        if let n @ 1..=8 = id[77] {
            self.most = self.most.min(PAGE_SECTORS << n);
        }
        true
    }

    /// Os discos que o controlador oferece, com o tamanho de cada um em setores.
    fn namespaces(&mut self) -> Vec<(u32, u64)> {
        let ids: Vec<u32> = if self.regs.get(VERSION) >= 0x1_0100 {
            let all = self.describe(ACTIVE, 0).unwrap_or_default();
            let ids = all.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b));
            ids.take_while(|&n| n != 0).take(MOST_NAMESPACES).collect()
        } else {
            (1..=self.count.min(MOST_NAMESPACES as u32)).collect()
        };
        ids.into_iter().filter_map(|n| Some((n, self.size(n)?))).collect()
    }

    fn size(&mut self, namespace: u32) -> Option<u64> {
        let d = self.describe(NAMESPACE, namespace)?;
        let sectors = d.first_chunk().map(|b| u64::from_le_bytes(*b)).filter(|&n| n != 0)?;
        let format = usize::from(d[26] & 0xf | d[26] >> 1 & 0x30);
        let [extra0, extra1, size, _] = *d[128 + 4 * format..].first_chunk()?;
        // Só setores de 512 bytes, sem dados extras em cada um.
        if (extra0, extra1, size) != (0, 0, 9) {
            crate::log!("nvme: {} usa setores de 2^{size} bytes, que ainda não são aceitos", self.model);
            return None;
        }
        Some(sectors)
    }
}

impl Drop for Controller {
    /// Avisa o disco de que ele vai ser desligado, para que guarde o que ainda tiver em trânsito.
    fn drop(&mut self) {
        if self.dead {
            return;
        }
        let r = self.regs;
        if r.get(STATUS) & (READY | FATAL) == READY {
            r.set(CONFIG, r.get(CONFIG) & !(3 << 14) | SHUTDOWN);
            wait(seconds(10), || r.get(STATUS) >> 2 & 3 == 2);
        }
        if self.stop() {
            self.queues.iter().flat_map(|q| [q.submit, q.complete]).chain(self.area.0).for_each(mm::free_frame);
        }
    }
}

pub struct Disk {
    controller: Arc<Mutex<Controller>>,
    namespace: u32,
    sectors: u64,
    pub model: String,
}

impl Disk {
    /// Confere os limites e divide a transferência em comandos de `most` setores.
    fn plan(&self, sector: u64, len: usize, most: usize) -> Result<impl Iterator<Item = u64> + use<>, FsError> {
        let end = sector.checked_add((len / SECTOR) as u64);
        if !len.is_multiple_of(SECTOR) || end.is_none_or(|e| e > self.sectors) {
            return Err(FsError::Io);
        }
        Ok((sector..).step_by(most))
    }

    fn transfer(&self, op: u32, sector: u64, len: usize) -> Command {
        Command {
            op,
            namespace: self.namespace,
            pages: len.div_ceil(PAGE as usize),
            args: [sector as u32, (sector >> 32) as u32, (len / SECTOR - 1) as u32],
        }
    }
}

impl Device for Disk {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        let mut c = self.controller.lock();
        let starts = self.plan(sector, buf.len(), c.most)?;
        for (part, at) in buf.chunks_mut(c.most * SECTOR).zip(starts) {
            c.run(DATA, &self.transfer(READ, at, part.len()))?;
            c.area.take(part);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        let mut c = self.controller.lock();
        let starts = self.plan(sector, data.len(), c.most)?;
        for (part, at) in data.chunks(c.most * SECTOR).zip(starts) {
            c.area.give(part);
            c.run(DATA, &self.transfer(WRITE, at, part.len()))?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), FsError> {
        let c = Command { op: FLUSH, namespace: self.namespace, pages: 0, args: [0; 3] };
        self.controller.lock().run(DATA, &c)
    }
}

/// Discos encontrados em todos os controladores. Um controlador é desligado quando o último
/// disco dele deixa de ser usado.
pub fn disks() -> Vec<Disk> {
    let mut out = Vec::new();
    for mut c in pci::functions().filter(|f| f.class() == CLASS_NVME).filter_map(Controller::open) {
        let (found, model) = (c.namespaces(), c.model.clone());
        let controller = Arc::new(Mutex::new(c));
        out.extend(found.into_iter().map(|(namespace, sectors)| Disk {
            controller: controller.clone(),
            namespace,
            sectors,
            model: model.clone(),
        }));
    }
    out
}
