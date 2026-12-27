//! Repete o que for digitado, até uma linha vazia.
use std::io::{BufRead, stdin};

fn main() {
    println!("Digite algo; linha vazia termina.");
    for linha in stdin().lock().lines() {
        match linha {
            Ok(l) if !l.is_empty() => println!("você disse: {l}"),
            _ => break,
        }
    }
}
