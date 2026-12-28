//! Pendrives e discos USB.

use super::xhci::{self, Error, Frame, Handle, MAX_PIECES};
use crate::arch::timer;
use crate::sync::wait;
use alloc::string::String;
use alloc::vec::Vec;
use base::layout::PAGE;
use fs::{Device, FsError, SECTOR};
use usb::Setup;
use usb::storage::{self, Command, Reply};

const MAX_SECTORS: usize = MAX_PIECES * PAGE as usize / SECTOR;

/// Onde ficam, na página dos pedidos, a confirmação e as respostas curtas.
const STATUS_AT: u64 = 512;
const ANSWER_AT: u64 = 1024;

pub struct Disk {
    handle: Handle,
    interface: u8,
    /// Endereços dos pontos de leitura e de gravação.
    input: u8,
    output: u8,
    unit: u8,
    tag: u32,
    /// Pedido e resposta de cada comando.
    envelope: Frame,
    frames: Vec<Frame>,
    sectors: u64,
    pub model: String,
    dead: bool,
}

impl Disk {
    /// Unidades de um dispositivo que são discos com setores de 512 bytes.
    pub fn attach(handle: Handle, interface: u8, input: u8, output: u8) -> Result<Vec<Self>, Error> {
        let scratch = Frame::new()?;
        // Quem tem uma unidade só pode recusar a pergunta.
        let last = match xhci::control(handle, Setup::new(0xa1, 0xfe, 0, interface.into(), 1), &scratch) {
            Ok(1) => {
                let mut b = [0];
                scratch.read(0, &mut b);
                b[0].min(15)
            }
            Err(Error::Gone) => return Err(Error::Gone),
            _ => 0,
        };
        let mut out = Vec::new();
        for unit in 0..=last {
            let mut d = Self {
                handle,
                interface,
                input,
                output,
                unit,
                tag: 1,
                envelope: Frame::new()?,
                frames: (0..MAX_PIECES).map(|_| Frame::new()).collect::<Result<_, _>>()?,
                sectors: 0,
                model: String::new(),
                dead: false,
            };
            if d.identify().is_some() {
                out.push(d);
            }
        }
        Ok(out)
    }

    pub fn belongs_to(&self, handle: Handle) -> bool {
        self.handle == handle
    }

    fn identify(&mut self) -> Option<()> {
        let mut b = [0; 36];
        self.ask(Command::inquiry(), &mut b).ok()?;
        self.model = storage::model(&b)?;
        // Alguns levam segundos para acordar, e o primeiro comando costuma ser recusado.
        // Um leitor sem cartão nunca fica pronto.
        let limit = timer::ticks() + 5 * timer::HZ;
        while self.command(Command::test_ready()).ok()? != Reply::Done {
            let mut sense = [0; 18];
            self.ask(Command::request_sense(), &mut sense).ok()?;
            const NO_MEDIUM: u8 = 0x3a;
            if sense[12] == NO_MEDIUM || timer::ticks() > limit {
                return None;
            }
            wait(10, || false);
        }
        let mut b = [0; 8];
        self.ask(Command::capacity(), &mut b).ok()?;
        let (count, size) = match storage::capacity(&b)? {
            (Some(n), size) => (n, size),
            (None, _) => {
                let mut b = [0; 32];
                self.ask(Command::capacity_long(), &mut b).ok()?;
                storage::capacity_long(&b)?
            }
        };
        if size as usize != SECTOR {
            crate::log!("usb: {} tem setores de {size} bytes, ainda sem suporte", self.model);
            return None;
        }
        self.sectors = count;
        Some(())
    }

    /// Comando que devolve poucos dados, que não passam pela área de transferência: ela
    /// pode ter dados à espera de outra tentativa.
    fn ask(&mut self, c: Command, buf: &mut [u8]) -> Result<(), Error> {
        self.envelope.write(ANSWER_AT as usize, &[0; 64]);
        // Respostas mais curtas que o pedido são comuns aqui.
        self.run(c, &[(self.envelope.address() + ANSWER_AT, c.data)])?;
        self.envelope.read(ANSWER_AT as usize, buf);
        Ok(())
    }

    /// Limpa um ponto que o dispositivo travou.
    fn unlock(&self, address: u8) -> Result<(), Error> {
        let clear = Setup::new(0x02, 1, 0, address.into(), 0);
        xhci::control(self.handle, clear, &self.envelope).map(drop)
    }

    fn restart(&mut self) -> Result<(), Error> {
        let reset = Setup::new(0x21, 0xff, 0, self.interface.into(), 0);
        xhci::control(self.handle, reset, &self.envelope)?;
        self.unlock(self.input)?;
        self.unlock(self.output)?;
        xhci::recover(self.handle, xhci::index(self.input))?;
        xhci::recover(self.handle, xhci::index(self.output))
    }

    fn command(&mut self, c: Command) -> Result<Reply, Error> {
        let mut pieces = [(0, 0); MAX_PIECES];
        let mut left = c.data;
        for (p, f) in pieces.iter_mut().zip(&self.frames) {
            *p = (f.address(), left.min(PAGE as u32));
            left -= p.1;
        }
        self.run(c, &pieces[..c.data.div_ceil(PAGE as u32) as usize])
    }

    fn run(&mut self, c: Command, data: &[(u64, u32)]) -> Result<Reply, Error> {
        if self.dead {
            return Err(Error::Gone);
        }
        let result = self.exchange(c, data);
        let broken = matches!(result, Ok(Reply::Broken) | Err(_));
        if result == Err(Error::Gone) || broken && self.restart().is_err() {
            self.dead = true;
        }
        result
    }

    fn exchange(&mut self, c: Command, data: &[(u64, u32)]) -> Result<Reply, Error> {
        const LIMIT: u64 = 30 * timer::HZ;
        const STALLED: Error = Error::Failed(xhci::STALL);
        self.tag = self.tag.wrapping_add(1);
        let (input, output) = (xhci::index(self.input), xhci::index(self.output));
        self.envelope.write(0, &c.request(self.tag, self.unit));
        let request = (self.envelope.address(), storage::REQUEST as u32);
        xhci::transfer(self.handle, output, &[request], LIMIT)?;

        if !data.is_empty() {
            let (address, index) = if c.input { (self.input, input) } else { (self.output, output) };
            match xhci::transfer(self.handle, index, data, LIMIT) {
                // O dispositivo recusou os dados, mas ainda dá a resposta.
                Err(STALLED) => self.unlock(address)?,
                other => _ = other?,
            }
        }

        let status = (self.envelope.address() + STATUS_AT, storage::STATUS as u32);
        let n = match xhci::transfer(self.handle, input, &[status], LIMIT) {
            Err(STALLED) => {
                self.unlock(self.input)?;
                xhci::transfer(self.handle, input, &[status], LIMIT)?
            }
            other => other?,
        };
        let mut b = [0; storage::STATUS];
        self.envelope.read(STATUS_AT as usize, &mut b);
        Ok(storage::reply(&b[..n.min(storage::STATUS)], self.tag))
    }

    fn move_data(&mut self, sector: u64, len: usize, write: bool) -> Result<(), FsError> {
        let c = Command::transfer(sector, (len / SECTOR) as u16, write);
        // Um dispositivo que acabou de acordar recusa o primeiro comando.
        for _ in 0..3 {
            match self.command(c) {
                Ok(Reply::Done) => return Ok(()),
                Ok(Reply::Failed) => {
                    let mut sense = [0; 18];
                    let _ = self.ask(Command::request_sense(), &mut sense);
                    crate::log!("usb: setor {sector} recusado, motivo {:x}/{:x}", sense[2], sense[12]);
                }
                Ok(Reply::Broken) => {}
                Err(e) => {
                    crate::log!("usb: setor {sector}: {e:?}");
                    if self.dead {
                        break;
                    }
                }
            }
        }
        Err(FsError::Io)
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
            self.move_data(sector + (i * MAX_SECTORS) as u64, part.len(), false)?;
            for (f, page) in self.frames.iter().zip(part.chunks_mut(PAGE as usize)) {
                f.read(0, page);
            }
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        self.check(sector, data.len())?;
        for (i, part) in data.chunks(MAX_SECTORS * SECTOR).enumerate() {
            for (f, page) in self.frames.iter().zip(part.chunks(PAGE as usize)) {
                f.write(0, page);
            }
            self.move_data(sector + (i * MAX_SECTORS) as u64, part.len(), true)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), FsError> {
        // Muitos pendrives não conhecem este comando, porque não guardam nada na memória.
        self.command(Command::flush()).map(drop).map_err(|_| FsError::Io)
    }
}
