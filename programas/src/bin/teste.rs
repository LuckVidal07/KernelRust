//! Confere, de dentro de um programa Linux, o que a camada promete.
//! Espera os argumentos "um dois". Sai com 0 se tudo estiver certo.
use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant, SystemTime};

fn conferir(nome: &str, ok: bool) -> bool {
    if !ok {
        println!("         teste: falhou em {nome}");
    }
    ok
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut ok = conferir("argumentos", args == ["um", "dois"]);
    ok &= conferir("ambiente", std::env::var("HOME").is_ok());

    // Memória: muitos blocos pequenos e um grande, liberados e reusados.
    let mapa: BTreeMap<u32, String> = (0..5000).map(|i| (i, i.to_string())).collect();
    ok &= conferir("mapa", mapa.values().map(|s| s.len()).sum::<usize>() == 18890);
    for rodada in 0..8u8 {
        let grande = vec![rodada; 3 << 20];
        ok &= conferir("bloco grande", grande.iter().all(|&b| b == rodada));
    }
    ok &= conferir("memória nova zerada", vec![0u8; 1 << 20].iter().all(|&b| b == 0));

    let raiz = (1..=1000).map(|i| f64::from(i).sqrt()).sum::<f64>();
    ok &= conferir("ponto flutuante", (raiz - 21097.455887480734).abs() < 1e-6);

    let antes = Instant::now();
    std::thread::sleep(Duration::from_millis(50));
    let passou = antes.elapsed();
    ok &= conferir("pausa", passou >= Duration::from_millis(50) && passou < Duration::from_secs(5));
    let ano_2024 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_704_067_200);
    ok &= conferir("data", SystemTime::now() > ano_2024);

    ok &= conferir("arquivo inexistente", {
        let e = std::fs::File::open("/nao/existe").unwrap_err();
        e.kind() == std::io::ErrorKind::NotFound
    });
    ok &= conferir("saída", std::io::stdout().is_terminal() && std::io::stdout().flush().is_ok());
    std::process::exit(i32::from(!ok));
}
