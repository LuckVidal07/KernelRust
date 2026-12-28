//! Confere a gravação do que a máquina virtual tocou: as notas de `som.exe teste`.

use crate::Res;
use std::f64::consts::TAU;
use std::path::Path;

const RATE: usize = 48_000;
/// 50 ms: cabe um número inteiro de ciclos de todas as notas.
const WINDOW: usize = RATE / 20;
/// Notas de cada canal e quantas janelas elas precisam durar, com folga para as pontas.
const NOTES: [([&[f64]; 2], usize); 5] = [
    ([&[440.0], &[660.0]], 5),
    ([&[880.0], &[550.0]], 5),
    ([&[330.0], &[330.0]], 5),
    ([&[1000.0], &[1000.0]], 3),
    ([&[300.0, 700.0], &[300.0, 700.0]], 5),
];

/// A parte da energia de `sound` que está em uma nota.
fn share(sound: &[f64], hz: f64) -> f64 {
    let (mut a, mut b, mut total) = (0.0, 0.0, 1e-9);
    for (i, v) in sound.iter().enumerate() {
        let (sin, cos) = (i as f64 * hz * TAU / RATE as f64).sin_cos();
        a += v * sin;
        b += v * cos;
        total += v * v;
    }
    (a * a + b * b) * 2.0 / (sound.len() as f64 * total)
}

fn matches(sound: &[f64], notes: &[f64]) -> bool {
    /// -50 dB: abaixo disto é silêncio.
    const QUIET: f64 = 100.0;
    let level = (sound.iter().map(|v| v * v).sum::<f64>() / sound.len() as f64).sqrt();
    let shares: Vec<f64> = notes.iter().map(|&hz| share(sound, hz)).collect();
    level > QUIET && shares.iter().sum::<f64>() > 0.98 && shares.iter().all(|&s| s > 0.2)
}

pub fn check(path: &Path) -> Res<()> {
    let file = std::fs::read(path)?;
    // O cabeçalho do QEMU tem sempre este tamanho.
    let data = file.get(44..).ok_or("a gravação do som está vazia")?;
    let frames: Vec<[f64; 2]> = data
        .chunks_exact(4)
        .map(|f| [i16::from_le_bytes([f[0], f[1]]).into(), i16::from_le_bytes([f[2], f[3]]).into()])
        .collect();
    let channel = |part: &[[f64; 2]], c: usize| part.iter().map(|f| f[c]).collect::<Vec<_>>();
    for (notes, want) in NOTES {
        let good = |w: &&[[f64; 2]]| (0..2).all(|c| matches(&channel(w, c), notes[c]));
        let found = frames.chunks_exact(WINDOW).filter(good).count();
        if found < want {
            return Err(format!("o som {notes:?} tocou por {found} janelas de 50 ms, e não {want}").into());
        }
    }
    Ok(())
}
