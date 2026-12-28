//! Controlador de som Intel High Definition Audio, o das placas-mãe atuais (de qualquer
//! fabricante). Feito a partir da especificação 1.0a, publicada pela Intel.
//!
//! O som fica em uma área circular que o controlador lê sem parar; [`Card::refill`] mantém
//! nela um pouco mais do que já tocou. Não usa interrupções.

use crate::arch::{pci, timer};
use crate::{dma, mm, sync};
use alloc::vec::Vec;
use base::layout::PAGE;
use core::sync::atomic::{Ordering, fence};
use som::{Codec, Frame, RATE};

/// Classe "multimídia", subclasse "HD Audio".
const CLASS: u32 = 0x0403;

const CAPABILITIES: u64 = 0x00;
const CONTROL: u64 = 0x08;
const PRESENT: u64 = 0x0e;
const INTERRUPTS: u64 = 0x20;
/// Fila de comandos e fila de respostas; os registradores têm a mesma ordem nas duas.
const COMMANDS: u64 = 0x40;
const ANSWERS: u64 = 0x50;
const WRITE_AT: u64 = 0x8;
const READ_AT: u64 = 0xa;
const RUN: u64 = 0xc;
const STATUS: u64 = 0xd;
const SIZE: u64 = 0xe;
const POSITIONS: u64 = 0x70;

/// Registradores de cada canal de som, a partir de 0x80.
const STREAMS: u64 = 0x80;
const STREAM_LEN: u64 = 0x20;
const STREAM_STATUS: u64 = 0x3;
const POSITION: u64 = 0x4;
const LENGTH: u64 = 0x8;
const LAST_PIECE: u64 = 0xc;
const FORMAT: u64 = 0x12;
const PIECES: u64 = 0x18;

/// Número do nosso canal no cabo entre o controlador e os codecs.
const TAG: u8 = 1;
/// 48 kHz, 16 bits, dois canais.
const STEREO: u16 = 0x0011;

/// Onde fica cada lista na página de controle.
const COMMAND_LIST: u64 = 0;
const PIECE_LIST: u64 = 0x600;
const ANSWER_LIST: u64 = 0x800;

const AREAS: usize = 16;
const PER_AREA: usize = PAGE as usize / size_of::<Frame>();
/// Amostras na área circular: um terço de segundo.
const RING: usize = AREAS * PER_AREA;
/// Quanto fica pronto à frente do que está tocando: 40 ms. O relógio pede mais a cada 10 ms.
const AHEAD: usize = RATE as usize / 25;

/// Tira do cache do processador, para o caso de o controlador ler direto da memória.
fn flush(at: *const u8, len: usize) {
    const LINE: usize = 64;
    fence(Ordering::SeqCst);
    for line in (at.addr() & !(LINE - 1)..at.addr() + len).step_by(LINE) {
        // SAFETY: grava o cache de memória que quem chama possui; não muda o conteúdo.
        unsafe { core::arch::x86_64::_mm_clflush(line as *const u8) };
    }
    fence(Ordering::SeqCst);
}

struct Controller {
    regs: u64,
    /// Página com as listas de comandos, respostas e trechos.
    lists: u64,
    /// Entradas nas filas de comandos e de respostas, e a última usada em cada uma.
    entries: [u16; 2],
    last: [u16; 2],
}

impl Controller {
    fn get8(&self, at: u64) -> u8 {
        // SAFETY: registrador dentro da área mapeada; só este módulo usa o controlador.
        unsafe { ((self.regs + at) as *const u8).read_volatile() }
    }
    fn get16(&self, at: u64) -> u16 {
        // SAFETY: idem.
        unsafe { ((self.regs + at) as *const u16).read_volatile() }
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
    fn set_address(&self, at: u64, v: u64) {
        self.set32(at, v as u32);
        self.set32(at + 4, (v >> 32) as u32);
    }
    fn wait(&self, done: impl Fn(&Self) -> bool) -> bool {
        // Quase sempre leva microssegundos; só depois disso espera o relógio.
        (0..1000).any(|_| done(self)) || sync::wait(timer::HZ / 10, || done(self))
    }

    fn reset(&self) -> bool {
        self.set32(CONTROL, 0);
        if !self.wait(|c| c.get32(CONTROL) & 1 == 0) {
            return false;
        }
        // O cabo precisa ficar parado por 100 µs, e os codecs têm 521 µs para se apresentar.
        sync::wait(2, || false);
        self.set32(CONTROL, 1);
        let ok = self.wait(|c| c.get32(CONTROL) & 1 != 0);
        sync::wait(2, || false);
        ok
    }

    /// Prepara uma das filas, com o maior tamanho que o controlador aceita.
    fn queue(&mut self, which: usize) -> bool {
        let (at, list) = [(COMMANDS, COMMAND_LIST), (ANSWERS, ANSWER_LIST)][which];
        self.set8(at + RUN, 0);
        if !self.wait(|c| c.get8(at + RUN) & 2 == 0) {
            return false;
        }
        let sizes = self.get8(at + SIZE);
        let (code, entries) = match sizes >> 4 {
            s if s & 4 != 0 => (2, 256),
            s if s & 2 != 0 => (1, 16),
            _ => (0, 2),
        };
        self.set8(at + SIZE, sizes & !3 | code);
        self.set_address(at, self.lists + list);
        self.entries[which] = entries;
        self.last[which] = 0;
        true
    }

    fn start_queues(&mut self) -> bool {
        const RESET: u16 = 1 << 15;
        if !self.queue(0) || !self.queue(1) {
            return false;
        }
        self.set16(COMMANDS + WRITE_AT, 0);
        // A especificação pede para ver o bit ligado antes de desligar, mas nem todo
        // controlador o mostra.
        self.set16(COMMANDS + READ_AT, RESET);
        (0..1000).any(|_| self.get16(COMMANDS + READ_AT) & RESET != 0);
        self.set16(COMMANDS + READ_AT, 0);
        if !self.wait(|c| c.get16(COMMANDS + READ_AT) & RESET == 0) {
            return false;
        }
        self.set16(ANSWERS + WRITE_AT, RESET);
        // Um aviso por resposta. O registrador é o mesmo lugar da leitura na outra fila.
        self.set16(ANSWERS + READ_AT, 1);
        self.set8(COMMANDS + RUN, 2);
        // Liga também o aviso de cada resposta: o QEMU para de responder quando chega à conta
        // acima, até alguém apagar o aviso. Ele não vira interrupção, desligada em INTERRUPTS.
        self.set8(ANSWERS + RUN, 0b11);
        true
    }

    fn command(&mut self, codec: u8, node: u8, verb: u32) -> Option<u32> {
        let full = u32::from(codec) << 28 | u32::from(node) << 20 | verb & 0xf_ffff;
        let slot = (self.last[0] + 1) % self.entries[0];
        // SAFETY: a fila cabe na página, e o índice está dentro dela.
        let at = unsafe { mm::phys_to_virt(self.lists + COMMAND_LIST).cast::<u32>().add(slot.into()) };
        // SAFETY: idem; o controlador só lê a entrada depois do aviso abaixo.
        unsafe { at.write_volatile(full) };
        flush(at.cast(), 4);
        self.last[0] = slot;
        self.set16(COMMANDS + WRITE_AT, slot);
        loop {
            let last = self.last[1];
            if !self.wait(|c| c.get16(ANSWERS + WRITE_AT) & 0xff != last) {
                return None;
            }
            let slot = (last + 1) % self.entries[1];
            self.last[1] = slot;
            // SAFETY: ver acima; cada resposta tem 8 bytes.
            let at = unsafe { mm::phys_to_virt(self.lists + ANSWER_LIST).cast::<[u32; 2]>().add(slot.into()) };
            flush(at.cast(), 8);
            // SAFETY: idem; o controlador já escreveu esta entrada.
            let [answer, from] = unsafe { at.read_volatile() };
            self.set8(ANSWERS + STATUS, 0b101);
            // O bit 4 marca avisos que ninguém pediu.
            if from & 0x1f == codec.into() {
                return Some(answer);
            }
        }
    }
}

struct Link<'a>(&'a mut Controller, u8);

impl Codec for Link<'_> {
    fn send(&mut self, node: u8, verb: u32) -> Option<u32> {
        self.0.command(self.1, node, verb)
    }
}

pub struct Card {
    controller: Controller,
    /// Registradores do nosso canal.
    stream: u64,
    areas: [u64; AREAS],
    /// Última posição lida do controlador, na área circular.
    position: usize,
    /// Amostras tocadas e preparadas, desde o início.
    played: u64,
    ready: u64,
}

impl Card {
    /// O primeiro controlador com uma saída analógica. Os das placas de vídeo só têm HDMI e
    /// DisplayPort, que dependem do driver de vídeo.
    pub fn find() -> Option<Self> {
        pci::functions().filter(|f| f.class() >> 8 == CLASS).find_map(Self::start)
    }

    fn start(f: pci::Function) -> Option<Self> {
        let (vendor, device) = f.vendor_and_device();
        let fail = |why: &str| crate::log!("som: {vendor:04x}:{device:04x}: {why}");
        f.power_on();
        let bar = f.memory_bar(0)?;
        // SAFETY: liga o acesso à memória e desliga as interrupções. Todos os endereços que o
        // controlador recebe vêm daqui.
        unsafe { f.write(4, f.read(4) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10) };
        let regs = mm::map_device(bar, 0x4000)?;
        let mut c = Controller { regs, lists: 0, entries: [2; 2], last: [0; 2] };
        if !c.reset() {
            fail("o controlador não reiniciou");
            return None;
        }
        let capabilities = c.get16(CAPABILITIES);
        let (inputs, outputs) = (capabilities >> 8 & 0xf, capabilities >> 12);
        let present = c.get16(PRESENT);
        if outputs == 0 || present == 0 {
            fail("sem codecs ou sem saídas");
            c.set32(CONTROL, 0);
            return None;
        }
        let wide = capabilities & 1 != 0;
        let [lists] = dma::frames(wide)?;
        c.lists = lists;
        c.set32(INTERRUPTS, 0);
        c.set_address(POSITIONS, 0);
        let ready = c.start_queues() && {
            let codecs: Vec<u8> = (0..15).filter(|i| present & 1 << i != 0).collect();
            // Todos, não só o primeiro: o do painel frontal pode ser outro.
            codecs.into_iter().filter(|&i| Self::prepare(&mut Link(&mut c, i), vendor, device)).count() > 0
        };
        let areas = if ready { dma::frames::<AREAS>(wide) } else { None };
        let Some(areas) = areas else {
            fail("nenhuma saída analógica utilizável");
            // Parado, ele não usa mais a memória.
            c.set32(CONTROL, 0);
            if c.wait(|c| c.get32(CONTROL) & 1 == 0) {
                mm::free_frame(lists);
            }
            return None;
        };
        let stream = STREAMS + u64::from(inputs) * STREAM_LEN;
        let mut card = Self { controller: c, stream, areas, position: 0, played: 0, ready: 0 };
        if !card.play() {
            fail("o canal de som não começou");
            return None;
        }
        Some(card)
    }

    fn prepare(link: &mut Link, vendor: u16, device: u16) -> bool {
        let id = som::ask(link, 0, 0).unwrap_or(0);
        let Some(group) = som::power_on(link) else { return false };
        // Os amplificadores levam um tempo para acordar.
        sync::wait(2, || false);
        let widgets = som::widgets(link, group);
        let outputs = som::prepare(link, group, TAG).unwrap_or(0);
        crate::log!("som: {vendor:04x}:{device:04x}, codec {id:08x}: {widgets} nós, {outputs} saídas analógicas");
        outputs > 0
    }

    /// Começa a tocar a área circular, ainda em silêncio.
    fn play(&mut self) -> bool {
        let (c, s) = (&self.controller, self.stream);
        c.set8(s, 0);
        c.set8(s, 1);
        let on = c.wait(|c| c.get8(s) & 1 != 0);
        c.set8(s, 0);
        if !on || !c.wait(|c| c.get8(s) & 1 == 0) {
            return false;
        }
        let list = mm::phys_to_virt(c.lists + PIECE_LIST).cast::<[u64; 2]>();
        for (i, &area) in self.areas.iter().enumerate() {
            // SAFETY: 16 trechos de 16 bytes, dentro da página de listas.
            unsafe { list.add(i).write_volatile([area, PAGE]) };
        }
        flush(list.cast(), AREAS * 16);
        c.set_address(s + PIECES, c.lists + PIECE_LIST);
        c.set32(s + LENGTH, (RING * size_of::<Frame>()) as u32);
        c.set16(s + LAST_PIECE, AREAS as u16 - 1);
        c.set16(s + FORMAT, STEREO);
        c.set8(s + STREAM_STATUS, 0b1_1100);
        c.set8(s + 2, TAG << 4);
        self.areas.iter().for_each(|&a| flush(mm::phys_to_virt(a), PAGE as usize));
        c.set8(s, 2);
        c.wait(|c| c.get32(s + POSITION) != 0)
    }

    /// Entrega a `f` os pedaços da área circular a partir de `from`.
    fn pieces(&mut self, mut from: usize, mut len: usize, mut f: impl FnMut(&mut [Frame])) {
        while len > 0 {
            let at = from % RING;
            let n = len.min(PER_AREA - at % PER_AREA);
            // SAFETY: trecho de uma página que é só desta placa. O controlador apenas lê, e
            // aceita qualquer valor.
            let part = unsafe {
                let start = mm::phys_to_virt(self.areas[at / PER_AREA]).cast::<Frame>().add(at % PER_AREA);
                core::slice::from_raw_parts_mut(start, n)
            };
            f(part);
            flush(part.as_ptr().cast(), size_of_val(part));
            (from, len) = (from + n, len - n);
        }
    }

    /// Vê quanto já tocou e pede a `mix` o que falta para continuar, com a posição de cada
    /// pedaço.
    pub fn refill(&mut self, mut mix: impl FnMut(u64, &mut [Frame])) {
        let position = self.controller.get32(self.stream + POSITION) as usize / size_of::<Frame>() % RING;
        let passed = (position + RING - self.position) % RING;
        // Se o kernel demorar a voltar aqui, toca silêncio em vez de repetir o que passou.
        self.pieces(self.position, passed, |part| part.fill([0; 2]));
        self.position = position;
        self.played += passed as u64;
        self.ready = self.ready.max(self.played);
        let missing = AHEAD.saturating_sub((self.ready - self.played) as usize);
        let mut at = self.ready;
        self.pieces((at % RING as u64) as usize, missing, |part| {
            mix(at, part);
            at += part.len() as u64;
        });
        self.ready = at;
    }

    /// Amostras tocadas desde o início, contando o silêncio.
    pub fn played(&self) -> u64 {
        self.played
    }
}
