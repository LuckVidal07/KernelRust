//! Programa Linux comum: roda igual no Fusao e em qualquer Linux x86_64.
fn main() {
    let quem = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    println!("Olá, {}!", if quem.is_empty() { "mundo" } else { &quem });
    println!("Sou um programa Linux x86_64, processo {}.", std::process::id());
}
