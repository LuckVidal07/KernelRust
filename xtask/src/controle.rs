//! Um controle de Xbox 360 de mentira, ligado à máquina virtual pelo protocolo usbredir do
//! QEMU. Fica alternando entre apertado e solto, no estado que `controle.exe teste` espera.

use crate::Res;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

// Tipos de mensagem.
const HELLO: u32 = 0;
const CONNECT: u32 = 1;
const RESET: u32 = 3;
const INTERFACES: u32 = 4;
const ENDPOINTS: u32 = 5;
const SET_CONFIGURATION: u32 = 6;
const GET_CONFIGURATION: u32 = 7;
const CONFIGURATION: u32 = 8;
const START_INTERRUPTS: u32 = 15;
const STOP_INTERRUPTS: u32 = 16;
const INTERRUPTS: u32 = 17;
const CONTROL: u32 = 100;
const INTERRUPT: u32 = 103;

const INPUT: u8 = 0x81;
const OUTPUT: u8 = 1;
const STALL: u8 = 2;
const CLASS: [u8; 3] = [0xff, 0x5d, 1];

const DEVICE: [u8; 18] = [18, 1, 0, 2, 0xff, 0xff, 0xff, 8, 0x5e, 0x04, 0x8e, 0x02, 0x14, 1, 1, 2, 0, 1];
#[rustfmt::skip]
const CONFIG: [u8; 32] = [
    9, 2, 32, 0, 1, 1, 0, 0xa0, 250,
    9, 4, 0, 0, 2, CLASS[0], CLASS[1], CLASS[2], 0,
    7, 5, INPUT, 3, 32, 0, 4,
    7, 5, OUTPUT, 3, 32, 0, 8,
];

/// A, cima e Start; gatilhos em 64 e 255; alavancas em (20000, -20000) e (-32768, 32767).
#[rustfmt::skip]
const DOWN: [u8; 20] = [
    0, 20, 0x11, 0x10, 64, 255, 0x20, 0x4e, 0xe0, 0xb1, 0, 0x80, 0xff, 0x7f, 0, 0, 0, 0, 0, 0,
];
const UP: [u8; 20] = [0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// O aviso que acende a luz do primeiro jogador.
const LIGHT: [u8; 3] = [1, 3, 6];

/// Espera o QEMU em `path` e o atende em outra thread, até ele terminar.
pub fn serve(path: &Path) -> Res<()> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            // Um erro aqui é o fim da máquina virtual, ou aparece no teste dela.
            let _ = talk(stream);
        }
    });
    Ok(())
}

fn send(s: &mut UnixStream, kind: u32, id: u64, body: &[&[u8]]) -> std::io::Result<()> {
    let body = body.concat();
    let head = [kind, body.len() as u32].map(u32::to_le_bytes);
    // A primeira mensagem ainda usa números de 32 bits.
    let id = id.to_le_bytes();
    let id = if kind == HELLO { &id[..4] } else { &id };
    s.write_all(&[head.as_flattened(), id, &body].concat())
}

fn receive(s: &mut UnixStream) -> std::io::Result<(u32, u64, Vec<u8>)> {
    let mut head = [[0; 4]; 2];
    s.read_exact(head.as_flattened_mut())?;
    let [kind, len] = head.map(u32::from_le_bytes);
    let mut id = [0; 8];
    s.read_exact(if kind == HELLO { &mut id[..4] } else { &mut id })?;
    let id = u64::from_le_bytes(id);
    let mut body = vec![0; len as usize];
    s.read_exact(&mut body)?;
    Ok((kind, id, body))
}

fn descriptor(request: &[u8]) -> Option<Vec<u8>> {
    const GET_DESCRIPTOR: u8 = 6;
    let text = |s: &str| {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [&[units.len() as u8 + 2, 3], &units[..]].concat()
    };
    match request {
        // Ponto, pedido, tipo, estado e valor.
        [_, GET_DESCRIPTOR, 0x80, _, index, kind, ..] => match (kind, index) {
            (1, 0) => Some(DEVICE.to_vec()),
            (2, 0) => Some(CONFIG.to_vec()),
            (3, 1) => Some(text("Fusao")),
            (3, 2) => Some(text("Controle de teste")),
            _ => None,
        },
        _ => None,
    }
}

fn talk(mut s: UnixStream) -> std::io::Result<()> {
    let mut version = [0; 64];
    version[..5].copy_from_slice(b"fusao");
    // Os recursos opcionais do protocolo que um xHCI exige: o tamanho dos pacotes, e tamanhos e
    // números maiores nas mensagens.
    send(&mut s, HELLO, 0, &[&version, &(1u32 << 4 | 1 << 5 | 1 << 6).to_le_bytes()])?;
    let mut classes = [[0; 32]; 4];
    for (to, from) in classes[1..].iter_mut().zip(CLASS) {
        to[0] = from;
    }
    send(&mut s, INTERFACES, 0, &[&1u32.to_le_bytes(), classes.as_flattened()])?;
    // Os 16 pontos de saída e depois os 16 de entrada: tipo, intervalo, interface e tamanho.
    let (mut kinds, mut intervals, mut sizes) = ([255; 32], [0; 32], [[0; 2]; 32]);
    for (i, kind, interval, size) in [(0, 0, 0, 8), (16, 0, 0, 8), (1, 3, 8, 32), (17, 3, 4, 32u16)] {
        (kinds[i], intervals[i], sizes[i]) = (kind, interval, size.to_le_bytes());
    }
    send(&mut s, ENDPOINTS, 0, &[&kinds, &intervals, &[0; 32], sizes.as_flattened()])?;
    const FULL_SPEED: u8 = 1;
    send(&mut s, CONNECT, 0, &[&[FULL_SPEED, 0xff, 0xff, 0xff], &DEVICE[8..12]])?;

    // Os relatórios saem de outra thread, no ritmo deles.
    let (reports, wanted) = channel::<bool>();
    let mut out = s.try_clone()?;
    std::thread::spawn(move || {
        let (mut on, mut count) = (false, 0);
        loop {
            match wanted.recv_timeout(Duration::from_millis(200)) {
                Ok(new) => on = new,
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) if on => {
                    let report = if count % 2 == 0 { DOWN } else { UP };
                    let head = [INPUT, 0, report.len() as u8, 0];
                    if send(&mut out, INTERRUPT, count, &[&head, &report]).is_err() {
                        return;
                    }
                    count += 1;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    });
    let mut configuration = 0;
    let mut listening = false;
    let mut lit = false;
    loop {
        let (kind, id, mut body) = receive(&mut s)?;
        match kind {
            RESET => (configuration, listening, lit) = (0, false, false),
            SET_CONFIGURATION => {
                configuration = body[0];
                send(&mut s, CONFIGURATION, id, &[&[0, configuration]])?;
            }
            GET_CONFIGURATION => send(&mut s, CONFIGURATION, id, &[&[0, configuration]])?,
            START_INTERRUPTS | STOP_INTERRUPTS => {
                listening = kind == START_INTERRUPTS;
                send(&mut s, INTERRUPTS, id, &[&[0, body[0]]])?;
            }
            CONTROL => {
                let data = descriptor(&body);
                let asked = usize::from(u16::from_le_bytes([body[8], body[9]]));
                let data = data.map(|d| d[..d.len().min(asked)].to_vec());
                body.truncate(10);
                body[3] = if data.is_some() { 0 } else { STALL };
                let data = data.unwrap_or_default();
                body[8..10].copy_from_slice(&(data.len() as u16).to_le_bytes());
                send(&mut s, CONTROL, id, &[&body, &data])?;
            }
            INTERRUPT => {
                lit |= body[4..] == LIGHT;
                body.truncate(4);
                send(&mut s, INTERRUPT, id, &[&body])?;
            }
            _ => {}
        }
        // O de verdade não espera a luz, mas assim o teste confere que o aviso chegou.
        let _ = reports.send(listening && lit);
    }
}
