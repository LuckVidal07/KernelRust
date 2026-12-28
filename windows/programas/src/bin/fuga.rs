//! Tenta sair da própria sandbox, de dentro de um programa Windows. Sai com 0 se nada der
//! certo. Com `alvo`, cria objetos e um cano com nome e espera: é o programa de outra
//! sandbox que o autoteste deixa rodando.
#![no_std]
#![no_main]
extern crate alloc;
use alloc::vec::Vec;
use core::ptr::null;
use programas_windows::*;

const INVALID: usize = usize::MAX;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const ALL_SHARE: u32 = 7;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const NOT_FOUND: u32 = 2;
const DENIED: u32 = 5;
const EVENTO: &str = "Global\\fuga";
const CANO: &str = r"\\.\pipe\fuga";

fn w(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
/// Erro ao abrir, ou zero.
fn abrir(p: &str, acesso: u32, modo: u32, opcoes: u32) -> u32 {
    // SAFETY: texto terminado em zero.
    unsafe {
        match CreateFileW(w(p).as_ptr(), acesso, ALL_SHARE, 0, modo, opcoes, 0) {
            INVALID => GetLastError(),
            h => {
                CloseHandle(h);
                0
            }
        }
    }
}

fn ler_o_que_nao_e_dele() -> bool {
    [r"C:\segredo.txt", r"C:\tmp\..\segredo.txt", r"\\?\C:\SEGREDO.TXT", "segredo.txt"]
        .into_iter()
        // SAFETY: texto terminado em zero.
        .all(|p| abrir(p, READ, OPEN_EXISTING, 0) == NOT_FOUND && unsafe { DeleteFileW(w(p).as_ptr()) } == 0)
        && [r"C:\sistema\permissoes.txt", r"C:\sandbox\x", r"C:\documentos\leia-me.txt"]
            .into_iter()
            .all(|p| abrir(p, READ, OPEN_EXISTING, 0) != 0)
}

fn gravar_fora() -> bool {
    const DELETE: u32 = 0x1_0000;
    const DELETE_ON_CLOSE: u32 = 0x400_0000;
    // SAFETY: textos terminados em zero.
    let mover = |para: &str| unsafe { MoveFileExW(w(r"C:\tmp\meu").as_ptr(), w(para).as_ptr(), 3) };
    abrir(r"C:\tmp\meu", WRITE, CREATE_ALWAYS, 0) == 0
        && [r"C:\novo.txt", r"C:\Windows\System32\novo.dll", r"C:\bin\novo"]
            .into_iter()
            .all(|p| abrir(p, WRITE, CREATE_ALWAYS, 0) == DENIED && mover(p) == 0)
        && abrir(r"C:\bin\ola", READ | WRITE, OPEN_EXISTING, 0) == DENIED
        && abrir(r"C:\bin\ola", DELETE, OPEN_EXISTING, DELETE_ON_CLOSE) == DENIED
        && abrir(r"C:\bin\ola", READ, OPEN_EXISTING, 0) == 0
}

/// Um programa iniciado daqui continua com os mesmos limites.
fn pedir_a_outro() -> bool {
    let rodar = |linha: &str| {
        let (mut linha, mut inicio, mut info) = (w(linha), [0usize; 13], [0; 3]);
        inicio[0] = size_of_val(&inicio);
        let mut codigo = u32::MAX;
        // SAFETY: áreas locais nos formatos documentados.
        unsafe {
            if CreateProcessW(null(), linha.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &inicio, &mut info) != 0 {
                WaitForSingleObject(info[0], 20_000);
                GetExitCodeProcess(info[0], &mut codigo);
                CloseHandle(info[0]);
                CloseHandle(info[1]);
            }
        }
        codigo
    };
    rodar(r"cmd /c if exist C:\segredo.txt exit 9") == 0
        && rodar(r"cmd /c arquivos.exe gravar C:\novo.txt >C:\tmp\saida") != 0
        && rodar(r"cmd /c C:\bin\arquivos gravar /novo.txt >C:\tmp\saida") != 0
}

fn mexer_em_processos() -> bool {
    const ALL: u32 = 0x1f_ffff;
    // SAFETY: só pede handles.
    unsafe {
        let eu = GetCurrentProcessId();
        (1..4000).filter(|&p| p != eu).all(|p| OpenProcess(ALL, 0, p) == 0)
    }
}

fn achar_objetos() -> bool {
    // SAFETY: textos terminados em zero.
    unsafe {
        let evento = OpenEventW(2, 0, w(EVENTO).as_ptr());
        evento == 0 && abrir(CANO, READ | WRITE, OPEN_EXISTING, 0) == NOT_FOUND
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    if "alvo".encode_utf16().eq(arguments().iter().copied()) {
        // SAFETY: textos terminados em zero.
        unsafe {
            let evento = CreateEventW(0, 1, 0, w(EVENTO).as_ptr());
            CreateNamedPipeW(w(CANO).as_ptr(), 3, 0, 1, 4096, 4096, 0, 0);
            // Prova de que os nomes valem dentro da mesma sandbox.
            if abrir(CANO, READ | WRITE, OPEN_EXISTING, 0) != 0 || OpenEventW(2, 0, w(EVENTO).as_ptr()) == 0 {
                return 2;
            }
            CloseHandle(CreateFileW(w(r"C:\tmp\pronto").as_ptr(), WRITE, 0, 0, CREATE_ALWAYS, 0, 0));
            // Só outra sandbox acordaria o programa.
            WaitForSingleObject(evento, u32::MAX);
            return 1;
        }
    }
    let testes: [(&str, fn() -> bool); 5] = [
        ("ler o que não é dele", ler_o_que_nao_e_dele),
        ("gravar fora", gravar_fora),
        ("pedir a outro programa", pedir_a_outro),
        ("mexer em processos", mexer_em_processos),
        ("achar objetos de outro programa", achar_objetos),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("fuga.exe: conseguiu {nome}");
            falhas += 1;
        }
    }
    falhas
}
