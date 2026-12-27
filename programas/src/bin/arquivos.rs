//! Confere, de dentro de um programa Linux, os arquivos no disco.
//!
//! `arquivos conferir PASTA` testa tudo em uma pasta nova; `gravar` e `ler ARQUIVO`
//! trocam um conteúdo conhecido com o programa equivalente do Windows.
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

type Res = Result<(), Box<dyn std::error::Error>>;

fn conteudo() -> Vec<u8> {
    (0..100_000u32).map(|i| (i * 7 + i / 251) as u8).collect()
}

macro_rules! conferir {
    ($nome:literal, $ok:expr) => {
        if !$ok {
            return Err(concat!("falhou em ", $nome).into());
        }
    };
}

fn conferir(base: &Path) -> Res {
    fs::create_dir(base)?;
    conferir!("pasta repetida", fs::create_dir(base).unwrap_err().kind() == ErrorKind::AlreadyExists);
    let longo = base.join("Um nome longo, com espaços e acentuação.txt");
    let dados = conteudo();
    fs::write(&longo, &dados)?;
    conferir!("leitura", fs::read(&longo)? == dados);
    conferir!("tamanho", fs::metadata(&longo)?.len() == dados.len() as u64);

    let mut f = OpenOptions::new().read(true).write(true).open(&longo)?;
    f.seek(SeekFrom::Start(50_000))?;
    f.write_all(b"MEIO")?;
    let mut b = [0; 6];
    f.read_exact_at(&mut b, 49_999)?;
    conferir!("posições", b[1..5] == *b"MEIO" && b[5] == dados[50_004] && f.stream_position()? == 50_004);
    f.set_len(10)?;
    f.seek(SeekFrom::Start(20))?;
    f.write_all(b"fim")?;
    conferir!("vão zerado", fs::read(&longo)?[10..] == *b"\0\0\0\0\0\0\0\0\0\0fim");
    f.sync_all()?;
    drop(f);

    let diario = base.join("diario.txt");
    for i in 0..50 {
        writeln!(OpenOptions::new().create(true).append(true).open(&diario)?, "linha {i}")?;
    }
    let linhas: Vec<String> = BufReader::new(File::open(&diario)?).lines().collect::<Result<_, _>>()?;
    conferir!("acréscimo", linhas.len() == 50 && linhas[49] == "linha 49");

    let copia = base.join("copia.txt");
    conferir!("cópia", fs::copy(&diario, &copia)? == fs::metadata(&diario)?.len());
    fs::rename(&copia, &longo)?;
    conferir!("troca de nome", !copia.exists() && fs::read(&longo)? == fs::read(&diario)?);

    // Um arquivo apagado continua acessível a quem já o abriu.
    let mut aberto = File::open(&longo)?;
    fs::remove_file(&longo)?;
    let mut texto = String::new();
    aberto.read_to_string(&mut texto)?;
    conferir!("apagado e aberto", texto.starts_with("linha 0\n") && !longo.exists());

    std::env::set_current_dir(base)?;
    fs::create_dir_all("a/b/c")?;
    fs::write("a/b/c/../x", b"x")?;
    let mut nomes: Vec<_> =
        fs::read_dir(".")?.map(|e| e.map(|e| e.file_name().into_string().unwrap())).collect::<Result<_, _>>()?;
    nomes.sort();
    conferir!("lista", nomes == ["a", "diario.txt"] && Path::new("a/b/x").exists());
    conferir!("pasta ocupada", fs::remove_dir("a").is_err());
    let idade = SystemTime::now().duration_since(fs::metadata("a/b/x")?.modified()?)?;
    conferir!("data", idade < Duration::from_secs(60));
    std::env::set_current_dir("/")?;
    fs::remove_dir_all(base)?;
    conferir!("limpeza", !base.exists());
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let resultado: Res = match args[..] {
        ["conferir", pasta] => conferir(Path::new(pasta)),
        ["gravar", nome] => fs::write(nome, conteudo()).map_err(Into::into),
        ["ler", nome] => match fs::read(nome) {
            Ok(d) if d == conteudo() => Ok(()),
            Ok(_) => Err("conteúdo diferente".into()),
            Err(e) => Err(e.into()),
        },
        _ => Err("uso: arquivos conferir PASTA | gravar ARQUIVO | ler ARQUIVO".into()),
    };
    if let Err(e) = resultado {
        println!("         arquivos: {e}");
        std::process::exit(1);
    }
}
