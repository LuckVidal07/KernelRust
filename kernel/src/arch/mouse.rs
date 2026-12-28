//! Mouse PS/2: três ou quatro bytes por movimento, pela interrupção 12.

use super::cpu::{inb, outb};
use super::{input, timer};
use crate::sync::Lock;

const DATA: u16 = 0x60;
const CONTROL: u16 = 0x64;

struct Packet {
    bytes: [u8; 4],
    count: usize,
    /// Quatro com roda, três sem.
    size: usize,
    /// Tique do último byte, para reconhecer um pacote que ficou pela metade.
    last: u64,
}
static PACKET: Lock<Packet> = Lock::new(Packet { bytes: [0; 4], count: 0, size: 3, last: 0 });

/// Espera o controlador ficar pronto, por um tempo curto.
fn ready(mask: u8, wanted: u8) -> bool {
    // SAFETY: ler o estado do controlador não muda nada.
    (0..100_000).any(|_| unsafe { inb(CONTROL) } & mask == wanted)
}
fn command(value: u8) -> Option<()> {
    // SAFETY: comandos documentados do 8042, com ele pronto para receber.
    ready(2, 0).then(|| unsafe { outb(CONTROL, value) })
}
fn write(value: u8) -> Option<()> {
    // SAFETY: idem.
    ready(2, 0).then(|| unsafe { outb(DATA, value) })
}
fn read() -> Option<u8> {
    // SAFETY: há um byte pronto.
    ready(1, 1).then(|| unsafe { inb(DATA) })
}
/// Manda um byte ao mouse e espera a confirmação.
fn tell(value: u8) -> Option<()> {
    command(0xd4)?;
    write(value)?;
    (read()? == 0xfa).then_some(())
}

/// Liga o mouse. Com as interrupções desligadas, porque as respostas usam a mesma porta das
/// teclas.
pub fn init() -> bool {
    // SAFETY: leitura do estado; 0xff é uma porta sem nada ligado.
    if unsafe { inb(CONTROL) } == 0xff {
        return false;
    }
    let _ = command(0xad); // o teclado espera
    // SAFETY: descarta o que já tinha chegado.
    while unsafe { inb(CONTROL) } & 1 != 0 && read().is_some() {}
    let found = start();
    let _ = command(0xae);
    found.is_some()
}

fn start() -> Option<()> {
    command(0xa8)?;
    command(0x20)?;
    let config = read()?;
    command(0x60)?;
    // Interrupção do mouse ligada, e o relógio dele também.
    write((config | 2) & !0x20)?;
    tell(0xf6)?;
    // Esta sequência de velocidades é o pedido, combinado entre os fabricantes, para enviar
    // também a roda.
    for rate in [200, 100, 80] {
        tell(0xf3)?;
        tell(rate)?;
    }
    tell(0xf2)?;
    if read()? == 3 {
        PACKET.lock().size = 4;
    }
    tell(0xf4)
}

pub fn irq() {
    // SAFETY: ler o estado e, se o byte é do mouse, o próprio byte.
    unsafe {
        if inb(CONTROL) & 0x21 == 0x21 {
            receive(inb(DATA));
        }
    }
}

pub fn receive(byte: u8) {
    let mut p = PACKET.lock();
    let now = timer::ticks();
    if now > p.last + 5 {
        p.count = 0;
    }
    p.last = now;
    // O primeiro byte sempre tem este bit ligado.
    if p.count == 0 && byte & 8 == 0 {
        return;
    }
    let at = p.count;
    p.bytes[at] = byte;
    p.count += 1;
    if p.count < p.size {
        return;
    }
    p.count = 0;
    let [flags, x, y, z] = p.bytes;
    let wheel = if p.size == 4 { -i32::from((z << 4) as i8 >> 4) } else { 0 };
    drop(p);
    // Deslocamento que não coube: melhor nenhum do que um errado.
    let far = flags & 0xc0 != 0;
    let signed = |v: u8, bit: u8| if far { 0 } else { i32::from(v) - if flags & bit != 0 { 256 } else { 0 } };
    input::mouse(signed(x, 0x10), -signed(y, 0x20), wheel, flags & 7);
}
