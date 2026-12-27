//! Conta até cinco, com pausas. Rode dois ao mesmo tempo para ver a alternância.
use std::time::Duration;

fn main() {
    let nome = std::env::args().nth(1).unwrap_or("contador".into());
    for i in 1..=5 {
        println!("{nome}: {i}");
        std::thread::sleep(Duration::from_millis(300));
    }
}
