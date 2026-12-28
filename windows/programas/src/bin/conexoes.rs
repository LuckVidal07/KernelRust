//! Confere a `ws2_32`: conexões e mensagens dentro do próprio computador, espera por vários
//! soquetes, eventos, portas de conclusão, `\Device\Afd` e nomes. Sem permissão de rede,
//! confere também que nada sai dele. Sai com 0 se tudo estiver certo.
#![no_std]
#![no_main]
use core::ptr::{null, null_mut};
use programas_windows::*;

type S = usize;
type Over = [usize; 4];
type Endereco = [u8; 16];
/// `ConnectEx`, e com outros argumentos `AcceptEx`.
type Conectar = unsafe extern "system" fn(S, *const Endereco, i32, usize, u32, *mut u32, *mut Over) -> i32;
type Aceitar = unsafe extern "system" fn(S, S, *mut u8, u32, u32, u32, *mut u32, *mut Over) -> i32;

#[link(name = "ws2_32", kind = "raw-dylib")]
unsafe extern "system" {
    fn WSAStartup(versao: u16, dados: *mut [u64; 51]) -> i32;
    fn socket(familia: i32, tipo: i32, protocolo: i32) -> S;
    fn closesocket(s: S) -> i32;
    fn bind(s: S, nome: *const Endereco, n: i32) -> i32;
    fn listen(s: S, fila: i32) -> i32;
    fn accept(s: S, nome: *mut Endereco, n: *mut i32) -> S;
    fn connect(s: S, nome: *const Endereco, n: i32) -> i32;
    fn getsockname(s: S, nome: *mut Endereco, n: *mut i32) -> i32;
    fn send(s: S, dados: *const u8, n: i32, flags: i32) -> i32;
    fn recv(s: S, dados: *mut u8, n: i32, flags: i32) -> i32;
    fn sendto(s: S, dados: *const u8, n: i32, flags: i32, para: *const Endereco, m: i32) -> i32;
    fn recvfrom(s: S, dados: *mut u8, n: i32, flags: i32, de: *mut Endereco, m: *mut i32) -> i32;
    fn shutdown(s: S, como: i32) -> i32;
    fn ioctlsocket(s: S, comando: i32, valor: *mut u32) -> i32;
    fn getsockopt(s: S, nivel: i32, opcao: i32, valor: *mut u32, n: *mut i32) -> i32;
    fn setsockopt(s: S, nivel: i32, opcao: i32, valor: *const u32, n: i32) -> i32;
    fn select(n: i32, ler: *mut Conjunto, escrever: *mut Conjunto, erro: *mut Conjunto, t: *const [i32; 2]) -> i32;
    fn WSAPoll(lista: *mut [u64; 2], n: u32, ms: i32) -> i32;
    fn WSAGetLastError() -> u32;
    fn WSACreateEvent() -> usize;
    fn WSAEventSelect(s: S, evento: usize, quais: i32) -> i32;
    fn WSAEnumNetworkEvents(s: S, evento: usize, saida: *mut [i32; 11]) -> i32;
    fn WSARecv(s: S, b: *const [usize; 2], n: u32, d: *mut u32, f: *mut u32, o: *mut Over, r: usize) -> i32;
    fn WSASend(s: S, b: *const [usize; 2], n: u32, d: *mut u32, f: u32, o: *mut Over, r: usize) -> i32;
    fn WSAGetOverlappedResult(s: S, o: *mut Over, n: *mut u32, esperar: i32, f: *mut u32) -> i32;
    fn WSAIoctl(
        s: S,
        comando: u32,
        entrada: *const u8,
        n: u32,
        saida: *mut usize,
        cabe: u32,
        feitos: *mut u32,
        o: usize,
        r: usize,
    ) -> i32;
    fn getaddrinfo(nome: *const u8, servico: *const u8, pedido: usize, saida: *mut *mut Info) -> i32;
    fn freeaddrinfo(i: *mut Info);
}
#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtCreateFile(
        h: *mut usize,
        acesso: u32,
        objeto: *const [usize; 6],
        io: *mut [usize; 2],
        tamanho: usize,
        atributos: u32,
        divide: u32,
        modo: u32,
        opcoes: u32,
        ea: usize,
        n: u32,
    ) -> u32;
    fn NtDeviceIoControlFile(
        h: usize,
        evento: usize,
        rotina: usize,
        contexto: usize,
        io: *mut [usize; 2],
        codigo: u32,
        entrada: *const [u64; 4],
        n: u32,
        saida: *mut [u64; 4],
        m: u32,
    ) -> u32;
}

/// `fd_set`.
#[repr(C)]
struct Conjunto {
    n: u32,
    s: [S; 64],
}
fn so(s: S) -> Conjunto {
    let mut c = Conjunto { n: 1, s: [0; 64] };
    c.s[0] = s;
    c
}

#[repr(C)]
struct Info {
    flags: i32,
    familia: i32,
    tipo: i32,
    protocolo: i32,
    tamanho: usize,
    canonico: usize,
    endereco: *const Endereco,
    proximo: *mut Info,
}

const RUIM: S = usize::MAX;
const AGORA_NAO: u32 = 10035;
const PENDENTE: u32 = 997;

fn local(porta: u16) -> Endereco {
    let [a, b] = porta.to_be_bytes();
    [2, 0, a, b, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]
}
fn erro() -> u32 {
    // SAFETY: chamada simples.
    unsafe { WSAGetLastError() }
}
fn opcao(s: S, nivel: i32, qual: i32) -> Option<u32> {
    let (mut v, mut n) = (0, 4);
    // SAFETY: áreas locais.
    (unsafe { getsockopt(s, nivel, qual, &mut v, &mut n) } == 0).then_some(v)
}

/// Uma porta que atende, e o endereço dela.
fn porta() -> (S, Endereco) {
    let mut a = [0; 16];
    // SAFETY: áreas locais do tamanho informado.
    let s = unsafe {
        let s = socket(2, 1, 6);
        let mut n = 16;
        let ok = bind(s, &local(0), 16) == 0 && listen(s, 5) == 0 && getsockname(s, &mut a, &mut n) == 0 && n == 16;
        if ok { s } else { RUIM }
    };
    (s, a)
}
/// Duas pontas ligadas.
fn par() -> Option<[S; 2]> {
    let (p, a) = porta();
    // SAFETY: idem.
    unsafe {
        let c = socket(2, 1, 0);
        let (mut de, mut n) = ([0; 16], 16);
        let ok = connect(c, &a, 16) == 0;
        let b = accept(p, &mut de, &mut n);
        (ok && b != RUIM && n == 16 && de[4..8] == [127, 0, 0, 1] && closesocket(p) == 0).then_some([c, b])
    }
}

fn basico() -> bool {
    let Some([a, b]) = par() else { return false };
    let mut x = [0u8; 16];
    // SAFETY: áreas locais do tamanho informado.
    unsafe {
        let ida = send(a, b"abcdef".as_ptr(), 6, 0) == 6;
        let volta = recv(b, x.as_mut_ptr(), 4, 2) == 4 && recv(b, x.as_mut_ptr(), 16, 0) == 6 && x[..6] == *b"abcdef";
        let fim = shutdown(a, 1) == 0 && recv(b, x.as_mut_ptr(), 16, 0) == 0;
        // As funções de arquivo também servem.
        let mut n = 0;
        let arquivo = WriteFile(b, b"xyz".as_ptr(), 3, &mut n, 0) != 0
            && n == 3
            && ReadFile(a, x.as_mut_ptr(), 16, &mut n, 0) != 0
            && n == 3;
        let prazo = 60u32;
        let antes = GetTickCount64();
        let demora = setsockopt(a, 0xffff, 0x1006, &prazo, 4) == 0
            && recv(a, x.as_mut_ptr(), 16, 0) == -1
            && erro() == 10060
            && GetTickCount64() - antes >= 50;
        let fechado = closesocket(a) == 0 && recv(a, x.as_mut_ptr(), 1, 0) == -1 && erro() == 10038;
        ida && volta && fim && arquivo && demora && fechado && closesocket(b) == 0
    }
}

fn sem_esperar() -> bool {
    let (p, a) = porta();
    let mut um = 1;
    // SAFETY: idem.
    unsafe {
        let c = socket(2, 1, 0);
        let modo = ioctlsocket(c, 0x8004_667eu32 as i32, &mut um) == 0;
        let comeca = connect(c, &a, 16) == -1 && erro() == AGORA_NAO;
        let (mut w, mut r) = (so(c), so(p));
        let pronto = select(0, null_mut(), &mut w, null_mut(), &[5, 0]) == 1 && w.n == 1 && w.s[0] == c;
        let chegou = select(0, &mut r, null_mut(), null_mut(), null()) == 1 && opcao(c, 0xffff, 0x1007) == Some(0);
        let b = accept(p, null_mut(), null_mut());
        let mut x = [0; 4];
        let vazio = recv(c, x.as_mut_ptr(), 4, 0) == -1 && erro() == AGORA_NAO;
        // Nada chega: o prazo passa.
        let mut nada = so(c);
        let antes = GetTickCount64();
        let prazo = select(0, &mut nada, null_mut(), null_mut(), &[0, 60_000]) == 0
            && nada.n == 0
            && GetTickCount64() - antes >= 50;
        const LER: u64 = 0x100;
        const ESCREVER: u64 = 0x10;
        let mut lista = [[c as u64, LER | ESCREVER], [b as u64, LER]];
        let escreve = WSAPoll(lista.as_mut_ptr(), 2, 1000) == 1 && lista[0][1] >> 16 == ESCREVER;
        send(b, b"ola".as_ptr(), 3, 0);
        let le = WSAPoll(lista.as_mut_ptr(), 2, 1000) == 1 && lista[0][1] >> 16 == LER | ESCREVER;
        let mut n = 0;
        let quantos = ioctlsocket(c, 0x4004_667f, &mut n) == 0 && n == 3;
        closesocket(p);
        // Agora ninguém atende: a falha aparece no terceiro conjunto.
        let d = socket(2, 1, 0);
        ioctlsocket(d, 0x8004_667eu32 as i32, &mut um);
        connect(d, &a, 16);
        let mut e = so(d);
        let recusa = select(0, null_mut(), null_mut(), &mut e, &[5, 0]) == 1 && opcao(d, 0xffff, 0x1007) == Some(10061);
        for s in [b, c, d] {
            closesocket(s);
        }
        modo && comeca && pronto && chegou && vazio && prazo && escreve && le && quantos && recusa
    }
}

fn mensagens() -> bool {
    let mut x = [0u8; 8];
    let (mut a, mut de, mut n, mut m) = ([0; 16], [0; 16], 16, 16);
    // SAFETY: idem.
    unsafe {
        let (s, t) = (socket(2, 2, 17), socket(2, 2, 0));
        let pronto = bind(s, &local(0), 16) == 0 && getsockname(s, &mut a, &mut n) == 0;
        let vai =
            sendto(t, b"mensagem longa".as_ptr(), 14, 0, &a, 16) == 14 && sendto(t, x.as_ptr(), 0, 0, &a, 16) == 0;
        // O que não coube se perde, com aviso.
        let cortada = recvfrom(s, x.as_mut_ptr(), 8, 0, &mut de, &mut m) == -1 && erro() == 10040 && x == *b"mensagem";
        let vazia = recvfrom(s, x.as_mut_ptr(), 8, 0, &mut de, &mut m) == 0 && de[4..8] == [127, 0, 0, 1];
        closesocket(s) == 0 && closesocket(t) == 0 && pronto && vai && cortada && vazia
    }
}

fn eventos() -> bool {
    const READ: i32 = 1;
    const WRITE: i32 = 2;
    const CLOSE: i32 = 0x20;
    let Some([a, b]) = par() else { return false };
    let mut x = [0u8; 2];
    // SAFETY: idem.
    unsafe {
        let e = WSACreateEvent();
        let mut o = [0; 11];
        let mut quais = |ms| {
            let veio = WaitForSingleObject(e, ms) == 0;
            (veio && WSAEnumNetworkEvents(a, e, &mut o) == 0).then_some(o[0])
        };
        let ligou = WSAEventSelect(a, e, READ | WRITE | CLOSE) == 0;
        let escreve = quais(1000) == Some(WRITE) && quais(20).is_none();
        send(b, b"abcd".as_ptr(), 4, 0);
        let le = quais(1000) == Some(READ);
        // O que sobra depois de ler avisa de novo.
        let sobra = recv(a, x.as_mut_ptr(), 2, 0) == 2 && quais(1000) == Some(READ);
        let resto = recv(a, x.as_mut_ptr(), 2, 0) == 2 && quais(20).is_none();
        closesocket(b);
        let fim = quais(1000) == Some(CLOSE);
        closesocket(a);
        CloseHandle(e);
        ligou && escreve && le && sobra && resto && fim
    }
}

/// Endereço de uma extensão da `mswsock`.
fn extensao(s: S, id: [u8; 16]) -> usize {
    let (mut f, mut n) = (0, 0);
    // SAFETY: áreas do tamanho informado.
    unsafe { WSAIoctl(s, 0xc800_0006, id.as_ptr(), 16, &mut f, 8, &mut n, 0, 0) };
    f
}
const FIM: [u8; 8] = [0x95, 0xca, 0, 0x80, 0x5f, 0x48, 0xa1, 0x92];

fn conclusao() -> bool {
    let (p, a) = porta();
    // SAFETY: as áreas e os blocos valem até o fim da função, que espera todas as operações.
    unsafe {
        let (c, b) = (socket(2, 1, 0), socket(2, 1, 0));
        let mut id = [0xf1, 0x7d, 0x36, 0xb5, 0xac, 0xcb, 0xcf, 0x11, 0, 0, 0, 0, 0, 0, 0, 0];
        id[8..].copy_from_slice(&FIM);
        let aceitar = extensao(p, id);
        let conectar = extensao(
            c,
            [0xb9, 0x07, 0xa2, 0x25, 0xf3, 0xdd, 0x60, 0x46, 0x8e, 0xe9, 0x76, 0xe5, 0x8c, 0x74, 0x06, 0x3e],
        );
        if aceitar == 0 || conectar == 0 {
            return false;
        }
        let aceitar = core::mem::transmute::<usize, Aceitar>(aceitar);
        let conectar = core::mem::transmute::<usize, Conectar>(conectar);
        let q = CreateIoCompletionPort(usize::MAX, 0, 0, 0);
        let ligados = [(p, 1), (c, 2), (b, 3)].iter().all(|&(s, k)| CreateIoCompletionPort(s, q, k, 0) == q);
        let (mut o, mut area, mut n) = ([[0usize; 4]; 4], [0u8; 128], 0);
        let o0 = (&raw mut o).cast::<Over>();
        let espera = |chave: usize, bloco: *mut Over| {
            let (mut n, mut k, mut x) = (0, 0, null_mut());
            let ok = GetQueuedCompletionStatus(q, &mut n, &mut k, &mut x, 2000) != 0;
            (ok && k == chave && x == bloco).then_some(n)
        };
        let pede = aceitar(p, b, area.as_mut_ptr(), 0, 44, 44, &mut n, o0) == 0 && erro() == PENDENTE;
        let vai = bind(c, &local(0), 16) == 0;
        conectar(c, &a, 16, 0, 0, null_mut(), o0.add(1));
        // As duas terminam, em qualquer ordem.
        let mut chaves = 0;
        for _ in 0..2 {
            let (mut k, mut x) = (0, null_mut());
            if GetQueuedCompletionStatus(q, &mut n, &mut k, &mut x, 2000) != 0 {
                chaves += k;
            }
        }
        let endereco = area[0] == 2 && area[4..8] == [127, 0, 0, 1] && area[44] == 2;
        let mut lido = [0u8; 8];
        let partes = [[3, lido.as_mut_ptr().expose_provenance()], [5, lido.as_mut_ptr().add(3).expose_provenance()]];
        let mut flags = 0;
        let le = WSARecv(b, partes.as_ptr(), 2, null_mut(), &mut flags, o0.add(2), 0) == -1 && erro() == PENDENTE;
        let manda = [[4, c"abcd".as_ptr().expose_provenance()], [3, c"efg".as_ptr().expose_provenance()]];
        let envia = WSASend(c, manda.as_ptr(), 2, null_mut(), 0, o0.add(3), 0) == 0 && espera(2, o0.add(3)) == Some(7);
        let chega = espera(3, o0.add(2)) == Some(7) && lido == *b"abcdefg\0";
        // Uma conexão desfeita à força aparece como erro da operação.
        WSARecv(b, partes.as_ptr(), 1, null_mut(), &mut flags, o0.add(2), 0);
        send(b, b"nao lido".as_ptr(), 8, 0);
        closesocket(c);
        let caiu = WSAGetOverlappedResult(b, o0.add(2), &mut n, 1, &mut flags) == 0 && erro() == 10054;
        closesocket(b);
        closesocket(p);
        CloseHandle(q);
        ligados && pede && vai && chaves == 3 && endereco && le && envia && chega && caiu
    }
}

/// Como fazem programas que esperam direto pelo dispositivo da rede.
fn dispositivo() -> bool {
    const POLL: u32 = 0x1_2024;
    const RECEIVE: u64 = 1;
    let Some([a, b]) = par() else { return false };
    let nome: [u16; 17] = {
        let mut n = [0; 17];
        for (x, c) in n.iter_mut().zip(r"\Device\Afd\Teste".bytes()) {
            *x = c.into();
        }
        n
    };
    let texto = [34 << 16 | 34, nome.as_ptr().addr()];
    let objeto = [48, 0, (&raw const texto).addr(), 0, 0, 0];
    // SAFETY: áreas que valem até a operação terminar.
    unsafe {
        let (mut h, mut io) = (0, [0; 2]);
        if NtCreateFile(&mut h, 0x10_0000, &objeto, &mut io, 0, 0, 3, 1, 0, 0, 0) != 0 {
            return false;
        }
        let q = CreateIoCompletionPort(h, 0, 7, 0);
        let mut info = [i64::MAX as u64, 1, a as u64, RECEIVE];
        let area = &raw mut info;
        let bloco = &raw mut io;
        let pendente = NtDeviceIoControlFile(h, 0, 0, bloco.addr(), bloco, POLL, area, 32, area, 32) == 0x103;
        send(b, b"x".as_ptr(), 1, 0);
        let (mut n, mut k, mut x) = (0, 0, null_mut());
        let veio = GetQueuedCompletionStatus(q, &mut n, &mut k, &mut x, 2000) != 0;
        let certo = k == 7 && x.addr() == bloco.addr() && info[1] as u32 == 1 && info[3] as u32 == RECEIVE as u32;
        closesocket(a);
        closesocket(b);
        CloseHandle(q);
        CloseHandle(h);
        q != 0 && pendente && veio && certo
    }
}

fn nomes() -> bool {
    let mut i = null_mut();
    // SAFETY: textos terminados em zero e listas devolvidas pela própria função.
    unsafe {
        let ok = getaddrinfo(c"localhost".as_ptr().cast(), c"http".as_ptr().cast(), 0, &mut i) == 0;
        let certo = ok && (*i).familia == 2 && *(*i).endereco == local(80);
        freeaddrinfo(i);
        certo && getaddrinfo(c"1.2.3.4".as_ptr().cast(), null(), 0, &mut i) == 0 && {
            let e = *(*i).endereco;
            freeaddrinfo(i);
            e[4..8] == [1, 2, 3, 4]
        }
    }
}

/// Só vale sem a permissão de rede.
fn negado() -> bool {
    const LONGE: Endereco = [2, 0, 0, 9, 10, 0, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut i = null_mut();
    // SAFETY: idem.
    unsafe {
        let s = socket(2, 1, 0);
        let conexao = connect(s, &LONGE, 16) == -1 && erro() == 10013;
        closesocket(s);
        conexao && getaddrinfo(c"example.com".as_ptr().cast(), null(), 0, &mut i) == 10013
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    // SAFETY: área do tamanho da estrutura.
    if unsafe { WSAStartup(0x202, &mut [0; 51]) } != 0 {
        return 100;
    }
    let testes: [(&str, fn() -> bool); 8] = [
        ("conexão e prazos", basico),
        ("soquetes que não esperam", sem_esperar),
        ("mensagens", mensagens),
        ("eventos da rede", eventos),
        ("portas de conclusão", conclusao),
        ("dispositivo da rede", dispositivo),
        ("nomes", nomes),
        ("sem permissão", negado),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("conexoes.exe: falhou em {nome}, último erro {}", erro());
            falhas += 1;
        }
    }
    falhas
}
