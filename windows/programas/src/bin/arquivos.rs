//! Confere, de dentro de um programa Windows, os arquivos no disco.
//!
//! `arquivos.exe conferir PASTA` testa tudo em uma pasta nova; `gravar` e `ler
//! ARQUIVO` trocam um conteúdo conhecido com o programa equivalente do Linux.
#![no_std]
#![no_main]
use programas_windows::*;

const INVALIDO: usize = usize::MAX;
const LER: u32 = 0x8000_0000;
const GRAVAR: u32 = 0x4000_0000;
const NOVO: u32 = 1;
const RECOMECAR: u32 = 2;
const EXISTENTE: u32 = 3;
const TAMANHO: usize = 100_000;

/// Caminho terminado em zero.
struct Nome([u16; 260]);
impl Nome {
    fn novo(partes: &[&[u16]]) -> Self {
        let mut n = [0; 260];
        for (o, &c) in n[..259].iter_mut().zip(partes.iter().copied().flatten()) {
            *o = c;
        }
        Self(n)
    }
    fn em(base: &[u16], resto: &str) -> Self {
        let mut r = [0; 100];
        let n = resto.encode_utf16().zip(&mut r).map(|(c, o)| *o = c).count();
        Self::novo(&[base, &r[..n]])
    }
    fn p(&self) -> *const u16 {
        self.0.as_ptr()
    }
}

fn byte(i: usize) -> u8 {
    (i * 7 + i / 251) as u8
}

fn abrir(n: &Nome, acesso: u32, como: u32) -> usize {
    // SAFETY: nome terminado em zero.
    unsafe { CreateFileW(n.p(), acesso, 7, 0, como, 0x80, 0) }
}
fn gravar(h: usize, dados: &[u8]) -> bool {
    let mut n = 0;
    // SAFETY: área válida.
    unsafe { WriteFile(h, dados.as_ptr(), dados.len() as u32, &mut n, 0) != 0 && n as usize == dados.len() }
}
fn ler(h: usize, dados: &mut [u8]) -> usize {
    let mut n = 0;
    // SAFETY: idem.
    if unsafe { ReadFile(h, dados.as_mut_ptr(), dados.len() as u32, &mut n, 0) } != 0 { n as usize } else { INVALIDO }
}
fn fechar(h: usize) -> bool {
    // SAFETY: handle deste programa.
    unsafe { CloseHandle(h) != 0 }
}

fn gravar_tudo(n: &Nome) -> bool {
    let h = abrir(n, GRAVAR, RECOMECAR);
    let mut ok = h != INVALIDO;
    let mut b = [0; 1000];
    for bloco in 0..TAMANHO / 1000 {
        for (i, o) in b.iter_mut().enumerate() {
            *o = byte(bloco * 1000 + i);
        }
        ok = ok && gravar(h, &b);
    }
    ok && fechar(h)
}

fn ler_tudo(n: &Nome) -> bool {
    let h = abrir(n, LER, EXISTENTE);
    if h == INVALIDO {
        return false;
    }
    let (mut b, mut total, mut ok) = ([0; 1536], 0, true);
    loop {
        match ler(h, &mut b) {
            0 => break,
            INVALIDO => return false,
            n => {
                ok &= b[..n].iter().enumerate().all(|(i, &v)| v == byte(total + i));
                total += n;
            }
        }
    }
    fechar(h) && ok && total == TAMANHO
}

fn existe(n: &Nome) -> bool {
    // SAFETY: nome terminado em zero.
    unsafe { GetFileAttributesW(n.p()) != u32::MAX }
}

fn posicoes(n: &Nome) -> bool {
    let h = abrir(n, LER | GRAVAR, EXISTENTE);
    let (mut b, mut tamanho, mut fim) = ([0; 6], 0, 0);
    // SAFETY: variáveis locais.
    unsafe {
        let ok = SetFilePointerEx(h, 50_000, core::ptr::null_mut(), 0) != 0
            && gravar(h, b"MEIO")
            && SetFilePointerEx(h, -5, core::ptr::null_mut(), 1) != 0
            && ler(h, &mut b) == 6
            && b[1..5] == *b"MEIO"
            && b[5] == byte(50_004)
            && SetFilePointerEx(h, 0, &mut fim, 2) != 0
            && fim == TAMANHO as i64
            && ler(h, &mut b) == 0
            && SetFilePointerEx(h, 10, core::ptr::null_mut(), 0) != 0
            && SetEndOfFile(h) != 0
            && GetFileSizeEx(h, &mut tamanho) != 0
            && tamanho == 10;
        fechar(h) && ok
    }
}

/// Conta os itens de uma pasta que atendem ao filtro.
fn contar(filtro: &Nome) -> usize {
    let mut dados = [0u32; 148];
    // SAFETY: 592 bytes, o tamanho de WIN32_FIND_DATAW.
    unsafe {
        let h = FindFirstFileW(filtro.p(), dados.as_mut_ptr().cast());
        if h == INVALIDO {
            return 0;
        }
        let mut n = 1;
        while FindNextFileW(h, dados.as_mut_ptr().cast()) != 0 {
            n += 1;
        }
        let fim = GetLastError() == 18;
        FindClose(h);
        if fim { n } else { 0 }
    }
}

fn conferir(base: &[u16]) -> Result<(), &'static str> {
    let pasta = Nome::novo(&[base]);
    let longo = Nome::em(base, r"\Um nome longo, com espaços e acentuação.txt");
    let outro = Nome::em(base, r"\outro.txt");
    let dentro = Nome::em(base, r"\dentro");
    let erro = |esperado: u32| {
        // SAFETY: sem argumentos.
        unsafe { GetLastError() == esperado }
    };
    // SAFETY: nomes terminados em zero.
    unsafe {
        let passos: [(&str, &dyn Fn() -> bool); 13] = [
            ("criar pasta", &|| CreateDirectoryW(pasta.p(), 0) != 0),
            ("pasta repetida", &|| CreateDirectoryW(pasta.p(), 0) == 0 && erro(183)),
            ("gravar e ler", &|| gravar_tudo(&longo) && ler_tudo(&longo)),
            ("arquivo repetido", &|| abrir(&longo, LER, NOVO) == INVALIDO && erro(80)),
            ("posições", &|| posicoes(&longo)),
            ("cópia", &|| {
                CopyFileW(longo.p(), outro.p(), 1) != 0 && CopyFileW(longo.p(), outro.p(), 1) == 0 && erro(80)
            }),
            ("mover sem trocar", &|| MoveFileExW(longo.p(), outro.p(), 0) == 0 && erro(183)),
            ("mover e trocar", &|| MoveFileExW(longo.p(), outro.p(), 1) != 0 && !existe(&longo) && existe(&outro)),
            ("subpasta", &|| CreateDirectoryW(dentro.p(), 0) != 0),
            ("lista", &|| contar(&Nome::em(base, r"\*")) == 4 && contar(&Nome::em(base, r"\OUT?O.*")) == 1),
            ("pasta ocupada", &|| RemoveDirectoryW(pasta.p()) == 0 && erro(145)),
            ("apagar", &|| DeleteFileW(outro.p()) != 0 && DeleteFileW(outro.p()) == 0 && erro(2)),
            ("limpeza", &|| RemoveDirectoryW(dentro.p()) != 0 && RemoveDirectoryW(pasta.p()) != 0 && !existe(&pasta)),
        ];
        passos.iter().find(|p| !p.1()).map_or(Ok(()), |p| Err(p.0))
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let args = arguments();
    let corte = args.iter().position(|&c| c == 32).unwrap_or(args.len());
    let (modo, resto) = (&args[..corte], &args[(corte + 1).min(args.len())..]);
    let igual = |t: &str| t.encode_utf16().eq(modo.iter().copied());
    let nome = Nome::novo(&[resto]);
    let r = if igual("conferir") {
        conferir(resto)
    } else if igual("gravar") {
        if gravar_tudo(&nome) { Ok(()) } else { Err("gravar") }
    } else if igual("ler") {
        if ler_tudo(&nome) { Ok(()) } else { Err("ler") }
    } else {
        Err("uso: arquivos.exe conferir PASTA | gravar ARQUIVO | ler ARQUIVO")
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            // SAFETY: sem argumentos.
            println!("         arquivos.exe: {e} (erro {})", unsafe { GetLastError() });
            1
        }
    }
}
