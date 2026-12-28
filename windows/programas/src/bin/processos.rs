//! Confere, em um programa Windows, a criação de outros programas, também de Linux.
//! Sem argumentos, sai com 0 se tudo estiver certo. Os outros modos são os dos filhos.
#![no_std]
#![no_main]
extern crate alloc;
use alloc::vec::Vec;
use core::ptr::{null, null_mut};
use programas_windows::*;

const INFINITE: u32 = u32::MAX;
const TIMEOUT: u32 = 258;
const PENDING: u32 = 997;
const SUSPENDED: u32 = 4;
const INHERIT: u32 = 1;
const USE_STREAMS: usize = 0x100;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;

/// Texto em UTF-16 terminado em zero.
fn w(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
fn fechar(h: usize) {
    // SAFETY: handle deste processo.
    unsafe { CloseHandle(h) };
}

/// Um filho e as pontas dos canos que ficaram deste lado.
struct Filho {
    processo: usize,
    thread: usize,
    entrada: usize,
    saida: usize,
}

/// Só as pontas do filho são herdadas.
fn iniciar(linha: &str, flags: u32) -> Option<Filho> {
    let mut linha = w(linha);
    let (mut dentro, mut fora, mut info) = ([0; 2], [0; 2], [0usize; 3]);
    let mut inicio = [0usize; 13];
    inicio[0] = size_of_val(&inicio);
    // SAFETY: áreas locais nos formatos documentados.
    unsafe {
        let [le, escreve] = &mut dentro;
        let [le2, escreve2] = &mut fora;
        if CreatePipe(le, escreve, 0, 0) == 0 || CreatePipe(le2, escreve2, 0, 0) == 0 {
            return None;
        }
        SetHandleInformation(dentro[0], INHERIT, INHERIT);
        SetHandleInformation(fora[1], INHERIT, INHERIT);
        inicio[7] = USE_STREAMS << 32;
        (inicio[10], inicio[11], inicio[12]) = (dentro[0], fora[1], fora[1]);
        let criou = CreateProcessW(null(), linha.as_mut_ptr(), 0, 0, 1, flags, 0, null(), &inicio, &mut info);
        fechar(dentro[0]);
        fechar(fora[1]);
        if criou == 0 {
            println!("erro {} ao criar o processo", GetLastError());
            fechar(dentro[1]);
            fechar(fora[0]);
            return None;
        }
    }
    Some(Filho { processo: info[0], thread: info[1], entrada: dentro[1], saida: fora[0] })
}

impl Filho {
    /// Manda `dados`, lê tudo o que o filho mostrar e devolve o código de saída.
    fn terminar(mut self, dados: &[u8]) -> (u32, Vec<u8>) {
        let (mut n, mut texto, mut parte) = (0, Vec::new(), [0u8; 4096]);
        // SAFETY: áreas locais.
        unsafe {
            WriteFile(self.entrada, dados.as_ptr(), dados.len() as u32, &mut n, 0);
            fechar(core::mem::take(&mut self.entrada));
            while ReadFile(self.saida, parte.as_mut_ptr(), 4096, &mut n, 0) != 0 && n != 0 {
                texto.extend_from_slice(&parte[..n as usize]);
            }
        }
        (self.codigo(), texto)
    }
    fn codigo(&self) -> u32 {
        let mut c = u32::MAX;
        // SAFETY: handle aberto.
        unsafe {
            WaitForSingleObject(self.processo, 20_000);
            GetExitCodeProcess(self.processo, &mut c);
        }
        c
    }
}
impl Drop for Filho {
    fn drop(&mut self) {
        for h in [self.processo, self.thread, self.entrada, self.saida] {
            if h != 0 {
                fechar(h);
            }
        }
    }
}

fn rodar(linha: &str, dados: &[u8]) -> Option<(u32, Vec<u8>)> {
    iniciar(linha, 0).map(|f| f.terminar(dados))
}

fn canos() -> bool {
    let dados: Vec<u8> = (0..60_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
    rodar("processos.exe eco", &dados) == Some((0, dados))
}

fn codigos() -> bool {
    let codigo = |n: u32| rodar(&alloc::format!("processos.exe sair {n}"), b"") == Some((n, Vec::new()));
    codigo(0) && codigo(70_000) && codigo(0xc000_0005) && {
        let mut linha = w("nao-existe.exe");
        let (mut inicio, mut info) = ([0usize; 13], [0; 3]);
        inicio[0] = size_of_val(&inicio);
        // SAFETY: áreas locais.
        unsafe {
            CreateProcessW(null(), linha.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &inicio, &mut info) == 0
                && GetLastError() == 2
        }
    }
}

/// Um filho parado só anda depois de liberado, e pode ser encerrado por fora.
fn parado_e_encerrado() -> bool {
    let (Some(parado), Some(preso)) = (iniciar("processos.exe sair 3", SUSPENDED), iniciar("processos.exe dormir", 0))
    else {
        return false;
    };
    // SAFETY: handles abertos.
    unsafe {
        WaitForSingleObject(parado.processo, 50) == TIMEOUT
            && ResumeThread(parado.thread) == 1
            && parado.codigo() == 3
            && WaitForSingleObject(preso.processo, 0) == TIMEOUT
            && TerminateProcess(preso.processo, 44) != 0
            && preso.codigo() == 44
    }
}

/// Fechar o grupo encerra quem está nele.
fn grupo() -> bool {
    const LIMITS: u32 = 9;
    const KILL_ON_CLOSE: u32 = 0x2000;
    let Some(preso) = iniciar("processos.exe dormir", 0) else { return false };
    let mut limites = [0u32; 36];
    limites[4] = KILL_ON_CLOSE;
    // SAFETY: estrutura do tamanho documentado.
    unsafe {
        let grupo = CreateJobObjectW(0, null());
        let ok = SetInformationJobObject(grupo, LIMITS, limites.as_ptr().cast(), 144) != 0
            && AssignProcessToJobObject(grupo, preso.processo) != 0
            && WaitForSingleObject(preso.processo, 20) == TIMEOUT;
        fechar(grupo);
        ok && WaitForSingleObject(preso.processo, 5_000) == 0
    }
}

/// O filho abre pelo nome o evento criado aqui.
fn objetos_com_nome() -> bool {
    let nome = w("Local\\fusao-teste");
    // SAFETY: texto terminado em zero.
    unsafe {
        let evento = CreateEventW(0, 1, 0, nome.as_ptr());
        let ok = rodar("processos.exe avisar", b"") == Some((0, Vec::new())) && WaitForSingleObject(evento, 0) == 0;
        fechar(evento);
        ok
    }
}

/// O filho soma na memória com nome criada aqui, e os dois veem o mesmo conteúdo.
fn memoria_dividida() -> bool {
    const TAMANHO: usize = 3 * 65_536;
    let nome = w("Local\\fusao-memoria");
    // SAFETY: a vista tem `TAMANHO` bytes, e o filho só mexe nela enquanto esperamos.
    unsafe {
        let secao = CreateFileMappingW(usize::MAX, 0, 4, 0, TAMANHO as u32, nome.as_ptr());
        let novo = secao != 0 && GetLastError() == 0;
        let vista = MapViewOfFile(secao, 6, 0, 0, 0);
        if !novo || vista.is_null() {
            return false;
        }
        let outra = MapViewOfFile(secao, 4, 0, 65_536, 4096);
        let copia = MapViewOfFile(secao, 1, 0, 65_536, 4096);
        copia.write_volatile(9);
        vista.add(65_536).write_volatile(20);
        let filho = rodar("processos.exe somar", b"") == Some((0, Vec::new()));
        let somou = vista.add(65_536).read_volatile() == 21 && outra.read_volatile() == 21;
        let separada = copia.read_volatile() == 9;
        // Posição fora do múltiplo de 64 KiB.
        let torta = MapViewOfFile(secao, 4, 0, 4096, 4096).is_null() && GetLastError() == 1132;
        // Aberta só para leitura, não aceita vista para gravar.
        let leitura = CreateFileMappingW(usize::MAX, 0, 2, 0, 4096, null());
        let negada = MapViewOfFile(leitura, 2, 0, 0, 0).is_null() && GetLastError() == 5;
        let repetida = CreateFileMappingW(usize::MAX, 0, 4, 0, 4096, nome.as_ptr());
        let existia = GetLastError() == 183;
        [secao, leitura, repetida].into_iter().for_each(fechar);
        // A vista segura a memória, mas o nome some com o último handle.
        let sumiu = OpenFileMappingW(4, 0, nome.as_ptr()) == 0 && GetLastError() == 2;
        let desfez = [vista, outra, copia].into_iter().all(|v| UnmapViewOfFile(v) != 0);
        let ok = filho && somou && separada && torta && negada && existia && sumiu && desfez;
        ok && UnmapViewOfFile(vista) == 0
    }
}
fn somar() -> bool {
    // SAFETY: texto terminado em zero; o pai criou a seção com três blocos de 64 KiB.
    unsafe {
        let secao = OpenFileMappingW(6, 0, w("Local\\fusao-memoria").as_ptr());
        let vista = MapViewOfFile(secao, 6, 0, 0, 0);
        !vista.is_null() && {
            let p = vista.add(65_536);
            p.write_volatile(p.read_volatile() + 1);
            p.read_volatile() == 21
        }
    }
}

/// Cano com nome e leitura em segundo plano, que termina em uma porta de conclusão.
fn segundo_plano() -> bool {
    const OVERLAPPED: u32 = 0x4000_0000;
    const DUPLEX: u32 = 3;
    let nome = w(r"\\.\pipe\fusao-teste");
    let (mut lido, mut b) = ([0usize; 4], [0u8; 16]);
    // SAFETY: as áreas ficam vivas até a leitura terminar.
    unsafe {
        let servidor = CreateNamedPipeW(nome.as_ptr(), DUPLEX | OVERLAPPED, 0, 1, 4096, 4096, 0, 0);
        let cliente = CreateFileW(nome.as_ptr(), READ | WRITE, 0, 0, OPEN_EXISTING, 0, 0);
        let porta = CreateIoCompletionPort(servidor, 0, 77, 1);
        let pediu = ReadFile(servidor, b.as_mut_ptr(), 16, null_mut(), (&raw mut lido).addr()) == 0
            && GetLastError() == PENDING;
        let (mut n, mut chave, mut bloco) = (0, 0, null_mut());
        let vazia = GetQueuedCompletionStatus(porta, &mut n, &mut chave, &mut bloco, 10) == 0;
        WriteFile(cliente, b"pronto".as_ptr(), 6, &mut n, 0);
        let veio = GetQueuedCompletionStatus(porta, &mut n, &mut chave, &mut bloco, 5_000) != 0;
        let mesmo = core::ptr::eq(bloco, &raw const lido);
        [servidor, cliente, porta].into_iter().for_each(fechar);
        pediu && vazia && veio && mesmo && n == 6 && chave == 77 && b[..6] == *b"pronto"
    }
}

fn relogio() -> bool {
    // SAFETY: handles e áreas locais.
    unsafe {
        let relogio = CreateWaitableTimerW(0, 0, null());
        // 30 ms a partir de agora, e depois a cada 10.
        let ok = SetWaitableTimer(relogio, &-300_000, 10, 0, 0, 0) != 0
            && WaitForSingleObject(relogio, 0) == TIMEOUT
            && (0..3).all(|_| WaitForSingleObject(relogio, 5_000) == 0)
            && CancelWaitableTimer(relogio) != 0
            && WaitForSingleObject(relogio, 30) == TIMEOUT;
        fechar(relogio);
        ok
    }
}

/// O `cmd.exe` monta canos, repete e decide pelo código de saída.
fn interpretador() -> bool {
    let roda = |linha, codigo, texto: &str| {
        let r = rodar(linha, b"");
        let ok = r.as_ref().is_some_and(|r| r.0 == codigo && r.1 == texto.as_bytes());
        if !ok {
            let texto = r.as_ref().map(|r| alloc::string::String::from_utf8_lossy(&r.1));
            println!("processos.exe: {linha}: {:?}", (r.as_ref().map(|r| r.0), texto));
        }
        ok
    };
    roda("cmd /c \"for /l %i in (1,1,3) do @echo n%i\"", 0, "n1\r\nn2\r\nn3\r\n")
        && roda("cmd /c \"echo abc| processos.exe eco\"", 0, "abc\r\n")
        && roda("cmd /c \"processos.exe sair 4 && echo sim || echo nao\"", 0, "nao\r\n")
        && roda("cmd /v:on /c \"set /a A=6*7 >nul & echo !A!& exit 9\"", 9, "42\r\n")
}

fn de_linux() -> bool {
    rodar(r"C:\bin\processos eco", b"de um sistema para o outro") == Some((0, b"de um sistema para o outro".to_vec()))
        && iniciar(r"C:\bin\processos sair 12", 0).is_some_and(|mut f| {
            // Como fazem quase todos os programas, sem esperar o filho acabar.
            fechar(core::mem::take(&mut f.thread));
            f.terminar(b"").0 == 12
        })
}

fn eco() -> u32 {
    let (mut b, mut n, mut m) = ([0u8; 4096], 0, 0);
    // SAFETY: áreas locais.
    unsafe {
        let (entrada, saida) = (GetStdHandle(STD_INPUT), GetStdHandle(STD_OUTPUT));
        while ReadFile(entrada, b.as_mut_ptr(), 4096, &mut n, 0) != 0 && n != 0 {
            if WriteFile(saida, b.as_ptr(), n, &mut m, 0) == 0 || m != n {
                return 1;
            }
        }
    }
    0
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = alloc::string::String::from_utf16_lossy(arguments());
    match a.split_once(' ').unwrap_or((&a, "")) {
        ("eco", _) => return eco(),
        ("sair", n) => return n.parse().unwrap_or(u32::MAX),
        ("dormir", _) => {
            // SAFETY: sem requisitos.
            unsafe { Sleep(INFINITE) };
        }
        ("somar", _) => return u32::from(!somar()),
        ("avisar", _) => {
            const MODIFY: u32 = 2;
            // SAFETY: texto terminado em zero.
            return unsafe { u32::from(SetEvent(OpenEventW(MODIFY, 0, w("Local\\fusao-teste").as_ptr())) == 0) };
        }
        _ => {}
    }
    let testes: [(&str, fn() -> bool); 10] = [
        ("canos", canos),
        ("códigos de saída", codigos),
        ("processo parado e encerrado", parado_e_encerrado),
        ("grupo de processos", grupo),
        ("objetos com nome", objetos_com_nome),
        ("memória dividida", memoria_dividida),
        ("operações em segundo plano", segundo_plano),
        ("relógios", relogio),
        ("cmd.exe", interpretador),
        ("programas de Linux", de_linux),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("processos.exe: falhou em {nome}");
            falhas += 1;
        }
    }
    falhas
}
