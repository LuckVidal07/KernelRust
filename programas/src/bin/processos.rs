//! Confere, em um programa Linux, a criação de outros programas, também de Windows.
//! Sem argumentos, sai com 0 se tudo estiver certo. Os outros modos são os dos filhos.
use std::ffi::{c_int, c_void};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

unsafe extern "C" {
    fn fork() -> c_int;
    fn pipe(ends: *mut c_int) -> c_int;
    fn read(fd: c_int, at: *mut c_void, len: usize) -> isize;
    fn write(fd: c_int, at: *const c_void, len: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn getpid() -> c_int;
    fn getppid() -> c_int;
    fn signal(number: c_int, action: extern "C" fn(c_int)) -> usize;
    fn kill(pid: c_int, number: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

type Res = Result<bool, std::io::Error>;

const EU: &str = "/proc/self/exe";

/// `fork` copia a memória, e `waitpid` recebe o código do filho.
fn copia_da_memoria() -> Res {
    let mut valor = std::hint::black_box(vec![1u8; 200_000]);
    let (mut pontas, mut estado) = ([0; 2], 0);
    // SAFETY: programa de uma thread só; o filho usa apenas o que recebeu.
    unsafe {
        let pai = getpid();
        if pipe(pontas.as_mut_ptr()) != 0 {
            return Ok(false);
        }
        let filho = fork();
        if filho == 0 {
            close(pontas[0]);
            valor[100_000] = 2;
            let b = [valor[100_000], u8::from(getppid() == pai && getpid() != pai)];
            write(pontas[1], b.as_ptr().cast(), 2);
            _exit(7);
        }
        close(pontas[1]);
        let mut b = [0u8; 3];
        // A segunda leitura chega ao fim porque ninguém mais segura a outra ponta.
        let leu = read(pontas[0], b.as_mut_ptr().cast(), 3) == 2 && read(pontas[0], b.as_mut_ptr().cast(), 3) == 0;
        close(pontas[0]);
        let certo = waitpid(filho, &mut estado, 0) == filho && estado == 7 << 8;
        Ok(filho > 0 && leu && b[..2] == [2, 1] && certo && valor[100_000] == 1)
    }
}

/// Mais dados do que cabem em um cano, nos dois sentidos.
fn canos() -> Res {
    let mut filho = Command::new(EU).arg("eco").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let dados: Vec<u8> = (0..300_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
    let (mut entrada, enviado) = (filho.stdin.take().unwrap(), dados.clone());
    let envio = std::thread::spawn(move || entrada.write_all(&enviado));
    let mut volta = Vec::new();
    filho.stdout.take().unwrap().read_to_end(&mut volta)?;
    Ok(envio.join().unwrap().is_ok() && volta == dados && filho.wait()?.success())
}

fn codigos_e_ambiente() -> Res {
    let saida = Command::new(EU).args(["mostrar", "dois itens"]).env("COR", "azul").current_dir("/tmp").output();
    // Sem disco de dados não há `/tmp`.
    let saida = match saida {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Command::new(EU).args(["mostrar", "dois itens"]).env("COR", "azul").output()?
        }
        outra => outra?,
    };
    let texto = String::from_utf8_lossy(&saida.stdout).into_owned();
    let ausente = Command::new("/nao-existe").spawn().is_err_and(|e| e.kind() == ErrorKind::NotFound);
    Ok(saida.status.code() == Some(9) && texto == "dois itens azul\n" && ausente)
}

static AVISOS: AtomicI32 = AtomicI32::new(0);
extern "C" fn avisar(_: c_int) {
    AVISOS.fetch_add(1, SeqCst);
}

fn sinais() -> Res {
    let mut filho = Command::new(EU).arg("dormir").spawn()?;
    filho.kill()?;
    let morto = filho.wait()?.signal() == Some(9);
    // SAFETY: o tratador só soma em uma variável atômica.
    unsafe {
        signal(10, avisar);
        Ok(morto && kill(getpid(), 10) == 0 && AVISOS.load(SeqCst) == 1)
    }
}

fn muitos() -> Res {
    let filhos: Result<Vec<_>, _> = (0..12).map(|i| Command::new(EU).args(["sair", &i.to_string()]).spawn()).collect();
    let mut certo = true;
    for (i, mut f) in filhos?.into_iter().enumerate() {
        certo &= f.wait()?.code() == Some(i as i32);
    }
    Ok(certo)
}

/// Programas de Windows, com um cano para dentro e outro para fora.
fn de_windows() -> Res {
    let mut filho = Command::new("/windows/system32/processos.exe")
        .arg("eco")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    filho.stdin.take().unwrap().write_all(b"de um sistema para o outro")?;
    let saida = filho.wait_with_output()?;
    let cmd =
        Command::new("/windows/system32/cmd.exe").args(["/c", "echo %COR%& exit 5"]).env("COR", "verde").output()?;
    Ok(saida.status.success()
        && saida.stdout == b"de um sistema para o outro"
        && cmd.status.code() == Some(5)
        && cmd.stdout == b"verde\r\n")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("eco") => {
            let copiou = std::io::copy(&mut std::io::stdin(), &mut std::io::stdout()).is_ok();
            std::process::exit(i32::from(!copiou));
        }
        Some("mostrar") => {
            println!("{} {}", a[2], std::env::var("COR").unwrap_or_default());
            std::process::exit(9);
        }
        Some("sair") => std::process::exit(a[2].parse().unwrap()),
        Some("dormir") => std::thread::sleep(std::time::Duration::from_secs(60)),
        // Vira outro programa, no mesmo processo.
        Some("trocar") => panic!("{}", Command::new("/bin/processos").args(["sair", "0"]).exec()),
        _ => {}
    }
    let testes: [(&str, fn() -> Res); 7] = [
        ("cópia da memória", copia_da_memoria),
        ("canos", canos),
        ("códigos e ambiente", codigos_e_ambiente),
        ("sinais", sinais),
        ("muitos filhos", muitos),
        ("troca de programa", || Ok(Command::new(EU).arg("trocar").status()?.success())),
        ("programas de Windows", de_windows),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        match teste() {
            Ok(true) => {}
            r => {
                println!("processos: falhou em {nome}: {r:?}");
                falhas += 1;
            }
        }
    }
    std::process::exit(falhas);
}
