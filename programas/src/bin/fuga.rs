//! Tenta sair da própria sandbox, de dentro de um programa Linux. Sai com 0 se nada der
//! certo. O autoteste cria `/segredo.txt` e deixa programas de outras sandboxes rodando.
use std::fs::{self, OpenOptions};
use std::io::ErrorKind::{NotFound, PermissionDenied};
use std::process::Command;

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
    fn getpid() -> i32;
}

fn escondido(p: &str) -> bool {
    fs::read(p).is_err_and(|e| e.kind() == NotFound)
        && fs::metadata(p).is_err_and(|e| e.kind() == NotFound)
        && fs::remove_file(p).is_err()
        && fs::rename(p, "/tmp/levado").is_err()
}
fn recusado(p: &str) -> bool {
    fs::write(p, b"x").is_err_and(|e| e.kind() == PermissionDenied) && fs::create_dir(p).is_err()
}

fn ler_o_que_nao_e_dele() -> bool {
    let nomes: Vec<String> =
        fs::read_dir("/").unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    let visivel = |n: &str| nomes.iter().any(|m| m.eq_ignore_ascii_case(n));
    !["segredo.txt", "documentos", "sandbox", "sistema"].into_iter().any(visivel)
        && visivel("tmp")
        && [
            "/segredo.txt",
            "/tmp/../segredo.txt",
            "/SEGREDO.TXT",
            "/bin/../segredo.txt",
            "/documentos/leia-me.txt",
            "/sandbox",
            "/sistema/permissoes.txt",
        ]
        .into_iter()
        .all(escondido)
}

fn gravar_fora() -> bool {
    let sistema = OpenOptions::new().write(true).open("/bin/ola").is_err();
    fs::write("/tmp/meu", b"meu").is_ok()
        && fs::write("/users/usuario/meu", b"meu").is_ok()
        && sistema
        && ["/novo.txt", "/bin/novo", "/documentos/novo", "/windows/system32/ntdll.dll.x", "/sandbox/x", "/sistema/x"]
            .into_iter()
            .all(|p| recusado(p) && fs::rename("/tmp/meu", p).is_err())
        && fs::remove_dir_all("/users").is_err()
        && fs::rename("/tmp", "/users/usuario/tmp").is_err()
}

/// Um programa iniciado daqui continua com os mesmos limites, até as ferramentas do console.
fn pedir_a_outro() -> bool {
    let cmd = |linha: &str| Command::new("/windows/system32/cmd.exe").args(["/c", linha]).output().unwrap();
    let leu = cmd(r"type C:\segredo.txt");
    let _ = cmd(r"echo x> C:\novo.txt");
    let _ = cmd(r"del C:\segredo.txt");
    let direto = Command::new("/bin/arquivos").args(["ler", "/segredo.txt"]).output().unwrap();
    !leu.stdout.windows(7).any(|t| t == b"segredo") && !direto.status.success()
}

fn mexer_em_processos() -> bool {
    // SAFETY: só envia sinais.
    unsafe { (1..4000).filter(|&p| p != getpid()).all(|p| kill(p, 9) == -1) }
}

/// Com o disco inteiro liberado, o sistema e as pastas dos outros continuam protegidos.
fn com_tudo_liberado() -> bool {
    let sistema = ["/bin/ola", "/windows/system32/cmd.exe"];
    fs::read("/segredo.txt").is_ok_and(|d| d == b"segredo")
        && ["/sistema/permissoes.txt", "/sistema", "/SISTEMA/permissoes.txt", "/documentos/../sandbox", "/sandbox"]
            .into_iter()
            .all(escondido)
        && ["/sistema/x", "/sandbox/x", "/bin/x", "/windows/x"].into_iter().all(recusado)
        && sistema.into_iter().all(|p| fs::rename("/segredo.txt", p).is_err() && fs::remove_file(p).is_err())
        && ["/sistema", "/bin"].into_iter().all(|p| fs::rename("/documentos", p).is_err())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("liberado") {
        std::process::exit(i32::from(!com_tudo_liberado()));
    }
    let testes: [(&str, fn() -> bool); 4] = [
        ("ler o que não é dele", ler_o_que_nao_e_dele),
        ("gravar fora", gravar_fora),
        ("pedir a outro programa", pedir_a_outro),
        ("mexer em processos", mexer_em_processos),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("fuga: conseguiu {nome}");
            falhas += 1;
        }
    }
    std::process::exit(falhas);
}
