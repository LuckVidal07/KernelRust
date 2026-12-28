//! Confere exceções em um programa Windows: `__try`, `__finally`, tratadores globais e
//! `catch` de C++. Sai com 0 se tudo estiver certo. Com `solta`, lança uma exceção que
//! ninguém trata; com `cxx`, uma de C++.
//!
//! Rust não tem `__try` nem `catch`, então as funções protegidas são escritas aqui em
//! assembly, com as mesmas tabelas que um compilador de C ou C++ geraria.
#![no_std]
#![no_main]
use core::arch::global_asm;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use programas_windows::*;

const ACCESS: u32 = 0xc000_0005;
const READWRITE: u32 = 4;
const READONLY: u32 = 2;
const RIP: usize = 0xf8;

#[repr(C)]
struct Registro {
    codigo: u32,
    marcas: u32,
    anterior: usize,
    endereco: usize,
    quantos: u32,
    parametros: [u64; 15],
}
#[repr(C)]
struct Ponteiros {
    registro: *const Registro,
    contexto: *mut u8,
}
type Filtro = extern "system" fn(&Ponteiros) -> i32;
type Corpo = extern "system" fn(u64) -> u64;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn __C_specific_handler();
    fn RaiseException(codigo: u32, marcas: u32, quantos: u32, parametros: *const u64);
    fn AddVectoredExceptionHandler(primeiro: u32, f: Filtro) -> usize;
    fn RemoveVectoredExceptionHandler(h: usize) -> u32;
}
#[link(name = "msvcrt", kind = "raw-dylib")]
unsafe extern "system" {
    // O nome atual, com 3 no fim, já é o do tratador vazio de `no_cxx`.
    fn __CxxFrameHandler();
    fn _CxxThrowException(objeto: *const i32, tipo: *const u8) -> !;
}

global_asm!(
    r#"
// tentar(corpo, valor, filtro): __try {{ corpo(valor) }} __except (filtro(...)) {{ código | 1 << 32 }}
.globl tentar
.seh_proc tentar
tentar:
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov [rsp + 0x20], r8
    mov rax, rcx
    mov rcx, rdx
.Ltentar0:
    call rax
    nop
.Ltentar1:
    add rsp, 0x28
    ret
.Ltentar2:
    mov eax, eax
    bts rax, 32
    add rsp, 0x28
    ret
    .seh_handler {seh}, @except
    .seh_handlerdata
    .long 1
    .long .Ltentar0@IMGREL, .Ltentar1@IMGREL, chamar_filtro@IMGREL, .Ltentar2@IMGREL
    .text
.seh_endproc
chamar_filtro:
    jmp [rdx + 0x20]

// no_fim(corpo, valor, fim): __try {{ corpo(valor) }} __finally {{ fim(1 se por exceção) }}
.globl no_fim
.seh_proc no_fim
no_fim:
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov [rsp + 0x20], r8
    mov rax, rcx
    mov rcx, rdx
.Lfim0:
    call rax
    nop
.Lfim1:
    xor ecx, ecx
    call [rsp + 0x20]
    nop
    add rsp, 0x28
    ret
    .seh_handler {seh}, @unwind, @except
    .seh_handlerdata
    .long 1
    .long .Lfim0@IMGREL, .Lfim1@IMGREL, chamar_fim@IMGREL, 0
    .text
.seh_endproc
chamar_fim:
    movzx ecx, cl
    jmp [rdx + 0x20]

// pegar(corpo, valor): try {{ corpo(valor) }} catch (int i) {{ i + 1000 }}
.globl pegar
.seh_proc pegar
pegar:
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov qword ptr [rsp + 0x28], -2
    mov rax, rcx
    mov rcx, rdx
.Lpegar0:
    call rax
    nop
.Lpegar1:
    add rsp, 0x38
    ret
.Lpegar2:
    mov eax, [rsp + 0x20]
    add rsp, 0x38
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long pegar_info@IMGREL
    .text
.seh_endproc

.seh_proc pegar_catch
pegar_catch:
    mov [rsp + 0x10], rdx
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    add dword ptr [rdx + 0x20], 1000
    lea rax, [rip + .Lpegar2]
    add rsp, 0x28
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long pegar_info@IMGREL
    .text
.seh_endproc

.section .rdata,"dr"
.balign 4
pegar_info:
    .long 0x19930522, 2, pegar_estados@IMGREL, 1, pegar_try@IMGREL
    .long 4, pegar_enderecos@IMGREL, 0x28, 0, 1
pegar_estados:
    .long -1, 0, -1, 0
pegar_try:
    .long 0, 0, 1, 1, pegar_tipos@IMGREL
pegar_tipos:
    .long 0, tipo_int@IMGREL, 0x20, pegar_catch@IMGREL, 0x38
pegar_enderecos:
    .long pegar@IMGREL, -1, .Lpegar0@IMGREL, 0, .Lpegar1@IMGREL, -1, pegar_catch@IMGREL, 1
.globl lanca_int
lanca_int:
    .long 0, 0, 0, lanca_tipos@IMGREL
lanca_tipos:
    .long 1, lanca_tipo@IMGREL
lanca_tipo:
    .long 1, tipo_int@IMGREL, 0, -1, 0, 4, 0
.data
.balign 8
tipo_int:
    .quad 0, 0
    .asciz ".H"
.text
"#,
    seh = sym __C_specific_handler,
    cxx = sym __CxxFrameHandler,
);
unsafe extern "system" {
    fn tentar(corpo: Corpo, valor: u64, filtro: Filtro) -> u64;
    fn no_fim(corpo: Corpo, valor: u64, fim: extern "system" fn(u32)) -> u64;
    fn pegar(corpo: Corpo, valor: u64) -> u64;
    static lanca_int: u8;
}

const PEGO: u64 = 1 << 32;
static VISTO: AtomicU64 = AtomicU64::new(0);
static FINS: AtomicU32 = AtomicU32::new(0);

fn registro(p: &Ponteiros) -> &Registro {
    // SAFETY: a busca passa ponteiros válidos.
    unsafe { &*p.registro }
}

extern "system" fn aceita(p: &Ponteiros) -> i32 {
    let r = registro(p);
    VISTO.store(if r.quantos > 1 { r.parametros[1] } else { 0 }, SeqCst);
    1
}
extern "system" fn recusa(_: &Ponteiros) -> i32 {
    0
}
extern "system" fn segue(_: &Ponteiros) -> i32 {
    -1
}
/// Libera a escrita na página e manda repetir a instrução.
extern "system" fn conserta(p: &Ponteiros) -> i32 {
    let r = registro(p);
    if r.codigo != ACCESS || r.parametros[0] != 1 {
        return 0;
    }
    let mut antes = 0;
    // SAFETY: página do teste.
    let ok = unsafe { VirtualProtect(r.parametros[1] as *mut u8, 1, READWRITE, &mut antes) };
    if ok != 0 { -1 } else { 0 }
}
/// Pula um `int3`, de um byte.
extern "system" fn pula_parada(p: &Ponteiros) -> i32 {
    if registro(p).codigo != 0x8000_0003 {
        return 0;
    }
    // SAFETY: contexto da thread que parou.
    unsafe { *p.contexto.add(RIP).cast::<u64>() += 1 };
    -1
}

extern "system" fn ler(endereco: u64) -> u64 {
    // SAFETY: nenhuma; provocar a falha é o objetivo.
    unsafe { (endereco as *const u8).read_volatile().into() }
}
extern "system" fn escrever(endereco: u64) -> u64 {
    // SAFETY: idem.
    unsafe { (endereco as *mut u8).write_volatile(42) };
    ler(endereco)
}
extern "system" fn dividir(por: u64) -> u64 {
    let r;
    // SAFETY: idem.
    unsafe { asm!("div {}", in(reg) por, inout("rax") 100u64 => r, inout("rdx") 0u64 => _) };
    r
}
extern "system" fn parar(_: u64) -> u64 {
    // SAFETY: idem.
    unsafe { asm!("int3") };
    7
}
extern "system" fn chamar_nulo(_: u64) -> u64 {
    // SAFETY: idem.
    unsafe { asm!("call {}", in(reg) 0u64, clobber_abi("system")) };
    0
}
extern "system" fn lancar(codigo: u64) -> u64 {
    // SAFETY: dois parâmetros válidos.
    unsafe { RaiseException(codigo as u32, 0, 2, [1, 2].as_ptr()) };
    9
}
extern "system" fn lancar_cxx(valor: u64) -> u64 {
    // SAFETY: descrição de `int` acima; o objeto vive até o fim do `catch`.
    unsafe { _CxxThrowException(&(valor as i32), &raw const lanca_int) }
}
extern "system" fn fim(por_excecao: u32) {
    FINS.fetch_add(1 + por_excecao * 100, SeqCst);
}
extern "system" fn com_fim(endereco: u64) -> u64 {
    // SAFETY: funções deste arquivo.
    unsafe { no_fim(ler, endereco, fim) }
}
extern "system" fn descer(n: u64) -> u64 {
    if n == 0 { lancar_cxx(5) } else { core::hint::black_box(descer(n - 1)) + 1 }
}
/// Uma exceção de C++ sai do meio de um `__try` que a recusa.
extern "system" fn atravessar(n: u64) -> u64 {
    // SAFETY: funções deste arquivo.
    unsafe { tentar(descer, n, recusa) }
}

fn falhas_do_processador() -> bool {
    // SAFETY: funções deste arquivo.
    unsafe {
        tentar(ler, 0x18, aceita) == PEGO | u64::from(ACCESS)
            && VISTO.load(SeqCst) == 0x18
            && tentar(dividir, 0, aceita) == PEGO | 0xc000_0094
            && tentar(dividir, 4, aceita) == 25
            && tentar(chamar_nulo, 0, aceita) == PEGO | u64::from(ACCESS)
    }
}
fn continuar() -> bool {
    // SAFETY: idem.
    unsafe {
        let pagina = VirtualAlloc(null_mut(), 4096, 0x3000, READONLY);
        !pagina.is_null()
            && tentar(escrever, pagina as u64, conserta) == 42
            && tentar(lancar, 0xe000_0001, segue) == 9
            && VirtualFree(pagina, 0, 0x8000) != 0
    }
}
fn blocos_finais() -> bool {
    let valor = 3u8;
    FINS.store(0, SeqCst);
    // SAFETY: idem.
    unsafe {
        tentar(com_fim, &raw const valor as u64, aceita);
        let normal = FINS.swap(0, SeqCst) == 1;
        normal && tentar(com_fim, 0, aceita) == PEGO | u64::from(ACCESS) && FINS.load(SeqCst) == 101
    }
}
fn tratador_global() -> bool {
    // SAFETY: idem.
    unsafe {
        let h = AddVectoredExceptionHandler(1, pula_parada);
        parar(0) == 7
            && RemoveVectoredExceptionHandler(h) != 0
            && RemoveVectoredExceptionHandler(h) == 0
            && tentar(parar, 0, aceita) == PEGO | 0x8000_0003
    }
}
fn cxx() -> bool {
    // SAFETY: idem.
    unsafe {
        // Um `catch (int)` não pega exceções que não são de C++.
        extern "system" fn dentro(_: u64) -> u64 {
            // SAFETY: idem.
            unsafe { pegar(ler, 0) }
        }
        (0..500).all(|i| pegar(lancar_cxx, i) == 1000 + i)
            && pegar(atravessar, 10) == 1005
            && tentar(dentro, 0, aceita) == PEGO | u64::from(ACCESS)
    }
}
extern "system" fn em_thread(_: usize) -> u32 {
    (0..100).all(|_| falhas_do_processador() && cxx()).into()
}
fn varias_threads() -> bool {
    // SAFETY: handles deste processo.
    unsafe {
        let threads: [usize; 4] = core::array::from_fn(|i| CreateThread(0, 0, em_thread_ou_cxx, i, 0, null_mut()));
        threads.into_iter().all(|t| {
            let mut codigo = 0;
            WaitForSingleObject(t, 60_000) == 0 && GetExitCodeThread(t, &mut codigo) != 0 && codigo == 1
        })
    }
}
/// `VISTO` é um só, então apenas a primeira thread confere o endereço.
extern "system" fn em_thread_ou_cxx(i: usize) -> u32 {
    if i == 0 { em_thread(i) } else { (0..100).all(|_| cxx_sem_endereco()).into() }
}
fn cxx_sem_endereco() -> bool {
    // SAFETY: funções deste arquivo.
    unsafe { pegar(atravessar, 20) == 1005 && tentar(dividir, 0, um) == PEGO | 0xc000_0094 }
}
extern "system" fn um(_: &Ponteiros) -> i32 {
    1
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = arguments();
    if "solta".encode_utf16().eq(a.iter().copied()) {
        // SAFETY: sem parâmetros.
        unsafe { RaiseException(0xe000_1234, 0, 0, null()) };
    }
    if "cxx".encode_utf16().eq(a.iter().copied()) {
        lancar_cxx(1);
    }
    type Teste = (&'static str, fn() -> bool);
    let testes: [Teste; 6] = [
        ("falhas do processador", falhas_do_processador),
        ("continuar depois de consertar", continuar),
        ("blocos finais", blocos_finais),
        ("tratador global", tratador_global),
        ("catch de C++", cxx),
        ("várias threads", varias_threads),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("excecoes.exe: falhou em {nome}");
            falhas += 1;
        }
    }
    falhas
}
