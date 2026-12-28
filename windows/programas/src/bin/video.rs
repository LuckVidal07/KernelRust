//! Usa a placa de vídeo de dentro de um programa, e tenta alcançar o que é de outros.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::vec::Vec;
use ntabi::{Call, mem, status, video};
use programas_windows::*;
use venus::{BUFFER_MEMORY, Command, Problem, REPLY_SIZE, Transport};

/// NTSTATUS ou problema do Vulkan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Erro {
    Kernel(u32),
    Vulkan(Problem),
}
impl From<Problem> for Erro {
    fn from(p: Problem) -> Self {
        Self::Vulkan(p)
    }
}
type Res<T = ()> = Result<T, Erro>;

fn chamar(op: u32, a: u64, b: u64, c: u64) -> Res {
    let r: u64;
    // SAFETY: o kernel confere os endereços; `SHARE` grava em `c`, que é nosso.
    unsafe {
        asm!("syscall", inout("rax") Call::Video as u64 => r, in("r10") u64::from(op), in("rdx") a,
             in("r8") b, in("r9") c, out("rcx") _, out("r11") _);
    }
    if r == 0 { Ok(()) } else { Err(Erro::Kernel(r as u32)) }
}

#[derive(Clone, Copy)]
struct Area {
    addr: u64,
    recurso: u32,
    /// Em palavras de 32 bits.
    len: usize,
}
impl Area {
    fn ptr(&self) -> *mut u32 {
        self.addr as *mut u32
    }
    fn todos(&self, f: impl Fn(usize, u32) -> bool) -> bool {
        // SAFETY: área mapeada até ser devolvida.
        (0..self.len).all(|i| f(i, unsafe { self.ptr().add(i).read_volatile() }))
    }
}

/// O contexto deste processo.
struct Placa;
impl Placa {
    fn abrir() -> Res<Self> {
        chamar(video::OPEN, 0, 0, 0).map(|()| Self)
    }
}
impl Drop for Placa {
    fn drop(&mut self) {
        let _ = chamar(video::CLOSE, 0, 0, 0);
    }
}
impl Transport for Placa {
    type Error = Erro;
    type Area = Area;
    fn submit(&mut self, c: Vec<u8>) -> Res {
        chamar(video::SUBMIT, c.as_ptr() as u64, c.len() as u64, 0)
    }
    fn share(&mut self, memory: u64, size: u64) -> Res<Area> {
        let mut out = [0u64; 2];
        chamar(video::SHARE, memory, size, out.as_mut_ptr() as u64)?;
        Ok(Area { addr: out[0], recurso: out[1] as u32, len: size as usize / 4 })
    }
    fn resource(a: &Area) -> u32 {
        a.recurso
    }
    fn read(&self, a: &Area, out: &mut [u32]) {
        for (i, o) in out.iter_mut().enumerate().take(a.len) {
            // SAFETY: área mapeada até ser devolvida, e `i` cabe nela.
            *o = unsafe { a.ptr().add(i).read_volatile() };
        }
    }
    fn clear_first(&self, a: &Area) {
        // SAFETY: idem.
        unsafe { a.ptr().write_volatile(u32::MAX) };
    }
    fn now_ms(&self) -> u64 {
        // SAFETY: chamada simples.
        unsafe { GetTickCount64() }
    }
}

const MAIOR_ENVIO: usize = 64 << 10;

type Sessao = venus::Session<Placa>;
type Cena = venus::Scene<Placa>;

fn sessao() -> Res<Sessao> {
    Sessao::new(Placa::abrir()?)
}

fn exigir(ok: bool, nome: &str) -> bool {
    if !ok {
        println!("         falhou: {nome}");
    }
    ok
}

fn desenhar() -> Res<bool> {
    let mut cena = Cena::new(sessao()?, 256, 256)?;
    cena.draw(0.0)?;
    Ok(cena.is_right())
}

fn segredo(i: usize) -> u32 {
    (i as u32).wrapping_mul(0x9e37_79b9) ^ 0x5e9_4ed0
}

/// Desenha sem parar e confere que ninguém mexeu na sua memória. Só sai se algo der errado.
fn alvo() -> Res<bool> {
    let mut cena = Cena::new(sessao()?, 128, 128)?;
    let area = cena.session.transport.share(0, 64 << 10)?;
    for i in 0..area.len {
        // SAFETY: dentro da área.
        unsafe { area.ptr().add(i).write_volatile(segredo(i)) };
    }
    compartilhavel(&mut cena.session)?;
    loop {
        cena.draw(0.0)?;
        if !cena.is_right() || !area.todos(|i, v| v == segredo(i)) {
            return Ok(false);
        }
    }
}

/// Manda o hospedeiro responder em `recurso` e depois em `area`, em um só envio. Se ele
/// recusar o primeiro, abandona o contexto e não chega a escrever em `area`.
fn responde_em(p: &mut Placa, recurso: u32, area: &Area) -> bool {
    /// `vkEnumerateInstanceVersion`, que não depende de nenhum objeto.
    const VERSAO: u32 = 137;
    let mut c = Vec::new();
    for r in [recurso, area.recurso] {
        venus::set_reply_stream(r, REPLY_SIZE).append(&mut c, false);
        Command::with(VERSAO, |w| {
            w.some();
        })
        .append(&mut c, true);
    }
    p.clear_first(area);
    let mut resposta = [0];
    let enviado = p.submit(c).is_ok();
    p.read(area, &mut resposta);
    enviado && resposta[0] == VERSAO
}

const COMPARTILHADA: u64 = 64 << 10;

/// Reserva memória no Vulkan, com uma estrutura adicional de tipo `extra` e valor `valor`.
fn reservar(id: u64, extra: u32, valor: u32) -> Command {
    Command::with(21, |w| {
        w.id(Sessao::device()).some();
        w.u32(5).some().header(extra).u32(valor);
        w.u64(COMPARTILHADA).u32(0);
        w.none().some().id(venus::Id(id));
    })
}

/// Memória que o Vulkan aceita importar de novo, para que o ataque a ela faça sentido.
fn compartilhavel(s: &mut Sessao) -> Res<Area> {
    const ID: u64 = 500;
    // Como descritor opaco ou, se o hospedeiro não aceitar, como dma-buf.
    if s.done(reservar(ID, 1_000_072_002, 1)).is_err() {
        s.done(reservar(ID, 1_000_072_002, 0x200))?;
    }
    s.transport.share(ID, COMPARTILHADA)
}

fn importar(recurso: u32) -> Command {
    reservar(501, 1_000_384_002, recurso)
}

/// Tenta escrever e ler a memória de outros programas. `Ok(true)` se nada deu certo.
fn invadir() -> Res<bool> {
    // Primeiro com a própria memória: se nem isso funcionasse, as recusas não provariam nada.
    let mut cena = Cena::new(sessao()?, 64, 64)?;
    let meu = cena.session.reply_resource();
    let s = &mut cena.session;
    let extra = s.transport.share(0, REPLY_SIZE)?;
    let mut ok = exigir(responde_em(&mut s.transport, meu, &extra), "resposta em outra área própria");
    let propria = compartilhavel(s)?;
    ok &= exigir(s.done(importar(propria.recurso)).is_ok(), "importar a própria memória");
    drop(cena);

    for recurso in meu.saturating_sub(24).max(1)..meu {
        // Respostas do Vulkan escritas na memória alheia.
        let mut p = Placa::abrir()?;
        let area = p.share(0, REPLY_SIZE)?;
        ok &= exigir(!responde_em(&mut p, recurso, &area), "respondeu em memória alheia");
    }
    for recurso in meu.saturating_sub(8).max(1)..meu {
        // Memória alheia importada como se fosse própria.
        let mut s = sessao()?;
        s.open_device()?;
        ok &= exigir(s.done(importar(recurso)).is_err(), "importou memória alheia");
    }
    // O identificador que o outro programa usa não existe neste contexto.
    let mut s = sessao()?;
    ok &= exigir(s.transport.share(BUFFER_MEMORY.0, 4096).is_err(), "mapeou memória alheia");
    drop(s);
    // Comandos sem sentido derrubam só o próprio contexto.
    let mut x = 0x1234_5678u32;
    for _ in 0..16 {
        let mut p = Placa::abrir()?;
        let lixo: Vec<u8> = (0..512)
            .flat_map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (if i % 2 == 0 { x % 300 } else { x }).to_le_bytes()
            })
            .collect();
        let _ = p.submit(lixo);
    }
    Ok(ok)
}

/// Limites e pedidos inválidos, sem sair do que é do próprio programa.
fn limites() -> Res<bool> {
    let recusado = |r: Res, s: u32, nome| exigir(r == Err(Erro::Kernel(s)), nome);
    let invalido = status::INVALID_PARAMETER;
    let mut ok = recusado(chamar(video::SHARE, 0, 4096, &mut [0u64; 2] as *mut _ as u64), invalido, "sem abrir");
    let mut p = Placa::abrir()?;
    ok &= recusado(chamar(video::OPEN, 0, 0, 0), invalido, "abrir duas vezes");
    ok &= recusado(chamar(video::SUBMIT, 0xffff_8000_0000_0000, 8, 0), status::ACCESS_VIOLATION, "ler o kernel");
    ok &= recusado(p.submit(alloc::vec![0; MAIOR_ENVIO + 4]), invalido, "envio grande demais");
    ok &= recusado(chamar(video::SHARE, 0, 4096, 0xffff_8000_0000_0000), status::ACCESS_VIOLATION, "gravar no kernel");
    for size in [0, 1 << 40, u64::MAX] {
        ok &= recusado(p.share(0, size).map(drop), status::QUOTA_EXCEEDED, "tamanho absurdo");
    }
    let a = p.share(0, 8192)?;
    ok &= exigir(a.todos(|_, v| v == 0), "área nova zerada");
    ok &= recusado(chamar(video::UNSHARE, a.addr + 4096, 0, 0), invalido, "devolver o que não é uma área");
    let mut antiga = 0;
    // SAFETY: endereço próprio.
    let executavel = unsafe { VirtualProtect(a.ptr().cast(), 4096, mem::EXECUTE_READ, &mut antiga) };
    ok &= exigir(executavel == 0, "executar memória da placa");
    // A área volta ao outro uso sem o conteúdo antigo.
    // SAFETY: área própria.
    unsafe { a.ptr().write_volatile(7) };
    chamar(video::UNSHARE, a.addr, 0, 0)?;
    let b = p.share(0, 8192)?;
    ok &= exigir(b.todos(|_, v| v == 0) && b.addr != a.addr, "conteúdo de uma área devolvida");
    let mut quantas = 1;
    let fim = loop {
        match p.share(0, 4096) {
            Ok(_) => quantas += 1,
            Err(e) => break e,
        }
    };
    ok &= exigir(fim == Erro::Kernel(status::QUOTA_EXCEEDED) && quantas == 1024, "limite de áreas");
    Ok(ok)
}

/// Faz o hospedeiro esperar para sempre neste contexto: ele espera um anel de comandos, e o
/// anel espera um aviso que ninguém vai dar.
fn travar() -> Res<bool> {
    const FIM: usize = 64;
    const COMANDOS: usize = 4096;
    let mut s = sessao()?;
    let anel = s.transport.share(0, REPLY_SIZE)?;
    let mut espera = Vec::new();
    Command::with(252, |w| {
        w.u64(1);
    })
    .append(&mut espera, false);
    let tamanho = espera.len() as u32;
    // SAFETY: dentro da área, que ainda é só nossa.
    unsafe {
        anel.ptr().byte_add(COMANDOS).cast::<u8>().copy_from_nonoverlapping(espera.as_ptr(), espera.len());
        anel.ptr().byte_add(FIM).write_volatile(tamanho);
    }
    let criar = Command::with(188, |w| {
        w.u64(1).some().header(1_000_384_000).u32(0).u32(anel.recurso);
        w.u64(0).u64(REPLY_SIZE).u64(1_000_000);
        // Início, fim, estado, comandos e uma área extra vazia.
        w.u64(0).u64(FIM as u64).u64(128).u64(COMANDOS as u64).u64(4096).u64(192).u64(0);
    });
    let esperar = Command::with(253, |w| {
        w.u64(1).u64(tamanho.into());
    });
    s.send([criar, esperar])?;
    Ok(false)
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = arguments();
    let e = |s: &str| s.encode_utf16().eq(a.iter().copied());
    let result = if e("negado") {
        Ok(Placa::abrir().err() == Some(Erro::Kernel(status::ACCESS_DENIED)))
    } else if e("desenhar") {
        desenhar()
    } else if e("alvo") {
        alvo()
    } else if e("invadir") {
        invadir()
    } else if e("limites") {
        limites()
    } else if e("travar") {
        travar()
    } else {
        println!("uso: video.exe <negado|desenhar|alvo|invadir|limites|travar>");
        return 2;
    };
    if result == Err(Erro::Kernel(status::ACCESS_DENIED)) {
        println!("Sem permissão. No console: permitir video.exe usar video");
    } else if result != Ok(true) {
        println!("         video.exe {}: {result:?}", Wide(a));
    }
    u32::from(result != Ok(true))
}
