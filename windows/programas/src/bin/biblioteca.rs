//! Confere as bibliotecas que os programas atuais do Visual C++ usam, pelos nomes com que
//! eles as pedem. Sai com 0 se tudo estiver certo. Com `disco`, confere também arquivos.
#![no_std]
#![no_main]
use core::arch::global_asm;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use programas_windows::*;

type Texto = *const u8;
type Largo = *const u16;
type Funcao = extern "C" fn();
type Recusa = extern "C" fn(Largo, Largo, Largo, u32, usize);

#[link(name = "api-ms-win-crt-stdio-l1-1-0", kind = "raw-dylib")]
unsafe extern "C" {
    fn __stdio_common_vsprintf(o: u64, para: *mut u8, cabe: usize, f: Texto, l: usize, a: *const u64) -> i32;
    fn __stdio_common_vsprintf_s(o: u64, para: *mut u8, cabe: usize, f: Texto, l: usize, a: *const u64) -> i32;
    fn __stdio_common_vswprintf(o: u64, para: *mut u16, cabe: usize, f: Largo, l: usize, a: *const u64) -> i32;
    fn __stdio_common_vsscanf(o: u64, de: Texto, n: usize, f: Texto, l: usize, a: *const u64) -> i32;
    fn _wfopen_s(f: *mut usize, nome: Largo, modo: Largo) -> i32;
    fn fputws(t: Largo, f: usize) -> i32;
    fn fgetws(t: *mut u16, n: i32, f: usize) -> *mut u16;
    fn fflush(f: usize) -> i32;
    fn fclose(f: usize) -> i32;
    fn _fileno(f: usize) -> i32;
    fn _wsopen_s(fd: *mut i32, nome: Largo, marcas: i32, partilha: i32, modo: i32) -> i32;
    fn _dup(fd: i32) -> i32;
    fn _write(fd: i32, de: *const u8, n: u32) -> i32;
    fn _close(fd: i32) -> i32;
}
#[link(name = "api-ms-win-crt-convert-l1-1-0", kind = "raw-dylib")]
unsafe extern "C" {
    fn strtod(t: Texto, fim: *mut Texto) -> f64;
    fn strtof(t: Texto, fim: *mut Texto) -> f32;
    fn _strtoui64(t: Texto, fim: *mut Texto, base: i32) -> u64;
    fn wcstombs_s(n: *mut usize, para: *mut u8, cabe: usize, de: Largo, max: usize) -> i32;
    fn _itow_s(v: i32, para: *mut u16, cabe: usize, base: u32) -> i32;
}
#[link(name = "api-ms-win-crt-environment-l1-1-0", kind = "raw-dylib")]
unsafe extern "C" {
    fn getenv(nome: Texto) -> Texto;
    fn _wgetenv(nome: Largo) -> Largo;
    fn _putenv_s(nome: Texto, valor: Texto) -> i32;
}
#[link(name = "api-ms-win-crt-runtime-l1-1-0", kind = "raw-dylib")]
unsafe extern "C" {
    fn _errno() -> *mut i32;
    fn _configure_narrow_argv(modo: i32) -> i32;
    fn __p___argc() -> *mut i32;
    fn __p___argv() -> *mut *mut Texto;
    fn _initialize_onexit_table(t: *mut [usize; 3]) -> i32;
    fn _register_onexit_function(t: *mut [usize; 3], f: Funcao) -> i32;
    fn _execute_onexit_table(t: *mut [usize; 3]) -> i32;
    fn strerror(e: i32) -> Texto;
    fn _set_invalid_parameter_handler(f: Option<Recusa>) -> Option<Recusa>;
}
#[link(name = "api-ms-win-crt-time-l1-1-0", kind = "raw-dylib")]
unsafe extern "C" {
    fn _gmtime64_s(para: *mut [i32; 9], t: *const i64) -> i32;
    fn _mktime64(t: *mut [i32; 9]) -> i64;
    fn strftime(para: *mut u8, cabe: usize, f: Texto, t: *const [i32; 9]) -> usize;
}
#[link(name = "ucrtbase", kind = "raw-dylib")]
unsafe extern "C" {
    fn _aligned_malloc(n: usize, alinhamento: usize) -> *mut u8;
    fn _aligned_realloc(p: *mut u8, n: usize, alinhamento: usize) -> *mut u8;
    fn _aligned_free(p: *mut u8);
    fn fma(a: f64, b: f64, c: f64) -> f64;
    fn cbrt(v: f64) -> f64;
    fn _fstat64i32(fd: i32, para: *mut [u32; 12]) -> i32;
    fn _wremove(nome: Largo) -> i32;
}
#[link(name = "vcruntime140", kind = "raw-dylib")]
unsafe extern "C" {
    fn _CxxThrowException(objeto: *const i32, tipo: *const u8) -> !;
    fn __std_type_info_compare(a: *const u8, b: *const u8) -> i32;
    fn __std_type_info_name(t: *const u8, lista: *mut usize) -> Texto;
    fn __uncaught_exceptions() -> i32;
}
#[link(name = "vcruntime140_1", kind = "raw-dylib")]
unsafe extern "C" {
    fn __CxxFrameHandler4();
}
#[link(name = "msvcp140", kind = "raw-dylib")]
unsafe extern "C" {
    #[link_name = "?_Xlength_error@std@@YAXPEBD@Z"]
    fn erro_de_tamanho(t: Texto) -> !;
}
#[link(name = "crypt32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CertOpenSystemStoreW(provider: usize, name: *const u16) -> usize;
    fn CertEnumCertificatesInStore(store: usize, last: *const Certificado) -> *const Certificado;
    fn CertCloseStore(store: usize, flags: u32) -> i32;
}
#[repr(C)]
struct Certificado {
    formato: u32,
    dados: *const u8,
    tamanho: u32,
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetEnvironmentVariableA(nome: Texto, para: *mut u8, cabe: u32) -> u32;
    fn ConvertThreadToFiber(valor: usize) -> usize;
    fn ConvertFiberToThread() -> i32;
    fn CreateFiber(pilha: usize, f: extern "system" fn(usize), valor: usize) -> usize;
    fn SwitchToFiber(f: usize);
    fn DeleteFiber(f: usize);
    fn FlsAlloc(limpeza: usize) -> u32;
    fn FlsSetValue(i: u32, v: usize) -> i32;
    fn FlsGetValue(i: u32) -> usize;
    fn FlsFree(i: u32) -> i32;
    fn CreateFileMappingW(h: usize, s: usize, p: u32, alto: u32, baixo: u32, nome: Largo) -> usize;
    fn MapViewOfFile(h: usize, acesso: u32, alto: u32, baixo: u32, n: usize) -> *mut u8;
    fn UnmapViewOfFile(p: *const u8) -> i32;
}

// Uma função em C++ equivaleria a:
//
//     int pegar(corpo, valor) {
//         try { Contado c; return corpo(valor); }
//         catch (int i) { return i + 1000; }
//         catch (std::exception& e) { return e.what()[0] + 2001; }
//     }
//     int relancar(corpo, valor) {
//         try { return corpo(valor); }
//         catch (int) { Contado c; throw; }
//     }
//
// As tabelas estão no formato compacto: um número menor que 128 ocupa um byte, com o
// valor dobrado.
global_asm!(
    r#"
.globl pegar
.seh_proc pegar
pegar:
    sub rsp, 0x48
    .seh_stackalloc 0x48
    .seh_endprologue
    mov dword ptr [rsp + 0x30], 1
    mov rax, rcx
    mov rcx, rdx
.Lp0:
    call rax
    nop
.Lp1:
    add rsp, 0x48
    ret
.Lp2:
    mov eax, [rsp + 0x20]
    add rsp, 0x48
    ret
.Lp3:
    mov eax, [rsp + 0x20]
    inc eax
    add rsp, 0x48
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long pegar_info@IMGREL
    .text
.seh_endproc

.seh_proc pegar_int
pegar_int:
    mov [rsp + 0x10], rdx
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    add dword ptr [rdx + 0x20], 1000
    xor eax, eax
    add rsp, 0x28
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long catch_info@IMGREL
    .text
.seh_endproc

.seh_proc pegar_exception
pegar_exception:
    mov [rsp + 0x10], rdx
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, [rdx + 0x20]
    mov rax, [rax + 8]
    movzx eax, byte ptr [rax]
    add eax, 2000
    mov [rdx + 0x20], eax
    mov eax, 1
    add rsp, 0x28
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long catch_info@IMGREL
    .text
.seh_endproc

.globl relancar
.seh_proc relancar
relancar:
    sub rsp, 0x48
    .seh_stackalloc 0x48
    .seh_endprologue
    mov dword ptr [rsp + 0x30], 10
    mov rax, rcx
    mov rcx, rdx
.Lr0:
    call rax
    nop
.Lr1:
    add rsp, 0x48
    ret
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long relancar_info@IMGREL
    .text
.seh_endproc

.seh_proc relancar_catch
relancar_catch:
    mov [rsp + 0x10], rdx
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    xor ecx, ecx
    xor edx, edx
.Lc0:
    call {throw}
    nop
.Lc1:
    int3
    .seh_handler {cxx}, @unwind, @except
    .seh_handlerdata
    .long relancar_catch_info@IMGREL
    .text
.seh_endproc

.section .rdata,"dr"
pegar_info:
    .byte 0x38
    .long pegar_saidas@IMGREL, pegar_try@IMGREL, pegar_enderecos@IMGREL
pegar_saidas:
    .byte 4                                   // dois estados
    .byte 8                                   // 0: fora do try
    .byte 10                                  // 1: destruir o objeto, depois 0
    .long {destruir}@IMGREL
    .byte 0x60
pegar_try:
    .byte 2, 0, 2, 4
    .long pegar_blocos@IMGREL
pegar_blocos:
    .byte 4
    .byte 0x2e
    .long tipo_int@IMGREL
    .byte 0x40
    .long pegar_int@IMGREL, .Lp2@IMGREL, .Lp3@IMGREL
    .byte 0x2f, 16
    .long tipo_exception@IMGREL
    .byte 0x40
    .long pegar_exception@IMGREL, .Lp2@IMGREL, .Lp3@IMGREL
pegar_enderecos:
    .byte 4
    .byte (.Lp0 - pegar) * 2, 4
    .byte (.Lp1 - .Lp0) * 2, 0
catch_info:
    .byte 0x21
    .long sem_enderecos@IMGREL
    .byte 0x70
sem_enderecos:
    .byte 0
relancar_info:
    .byte 0x38
    .long relancar_saidas@IMGREL, relancar_try@IMGREL, relancar_enderecos@IMGREL
relancar_saidas:
    .byte 2, 8
relancar_try:
    .byte 2, 0, 0, 2
    .long relancar_blocos@IMGREL
relancar_blocos:
    .byte 2
    .byte 2
    .long tipo_int@IMGREL
    .long relancar_catch@IMGREL
relancar_enderecos:
    .byte 4
    .byte (.Lr0 - relancar) * 2, 2
    .byte (.Lr1 - .Lr0) * 2, 0
relancar_catch_info:
    .byte 0x29
    .long relancar_catch_saidas@IMGREL, relancar_catch_enderecos@IMGREL
    .byte 0x70
relancar_catch_saidas:
    .byte 2, 10
    .long {destruir}@IMGREL
    .byte 0x60
relancar_catch_enderecos:
    .byte 4
    .byte (.Lc0 - relancar_catch) * 2, 2
    .byte (.Lc1 - .Lc0) * 2, 0
.balign 4
.globl lanca_int
lanca_int:
    .long 0, 0, 0, lanca_tipos@IMGREL
lanca_tipos:
    .long 1, lanca_tipo@IMGREL
lanca_tipo:
    .long 1, tipo_int@IMGREL, 0, -1, 0, 4, 0
.data
.balign 8
.globl tipo_int
tipo_int:
    .quad 0, 0
    .asciz ".H"
.balign 8
.globl tipo_exception
tipo_exception:
    .quad 0, 0
    .asciz ".?AVexception@std@@"
.text
"#,
    cxx = sym __CxxFrameHandler4,
    throw = sym _CxxThrowException,
    destruir = sym destruir,
);
type Corpo = extern "system" fn(u64) -> u64;
unsafe extern "system" {
    fn pegar(corpo: Corpo, valor: u64) -> u64;
    fn relancar(corpo: Corpo, valor: u64) -> u64;
    static lanca_int: u8;
    static tipo_int: u8;
    static tipo_exception: u8;
}

static DESTRUIDOS: AtomicU32 = AtomicU32::new(0);
extern "system" fn destruir(objeto: &u32) {
    DESTRUIDOS.fetch_add(*objeto, SeqCst);
}
extern "system" fn lancar(valor: u64) -> u64 {
    // SAFETY: descrição de `int` acima; o objeto vive até o fim do `catch`.
    unsafe { _CxxThrowException(&(valor as i32), &raw const lanca_int) }
}
extern "system" fn lancar_padrao(_: u64) -> u64 {
    // SAFETY: texto constante.
    unsafe { erro_de_tamanho(c"longo".as_ptr().cast()) }
}
extern "system" fn normal(v: u64) -> u64 {
    v
}
extern "system" fn por_dentro(v: u64) -> u64 {
    // SAFETY: funções deste arquivo.
    unsafe { relancar(lancar, v) }
}
fn catch_compacto() -> bool {
    // SAFETY: idem.
    unsafe {
        pegar(normal, 7) == 7
            && DESTRUIDOS.swap(0, SeqCst) == 0
            && (0..300).all(|i| pegar(lancar, i) == 1000 + i)
            && DESTRUIDOS.swap(0, SeqCst) == 300
            && (0..100).all(|i| pegar(por_dentro, i) == 1000 + i)
            && DESTRUIDOS.swap(0, SeqCst) == 1100
            && pegar(lancar_padrao, 0) == 2001 + u64::from(b'l')
            && __uncaught_exceptions() == 0
    }
}
fn tipos() -> bool {
    // SAFETY: `type_info` acima, a partir do campo do nome.
    unsafe {
        let (int, exception) = ((&raw const tipo_int).add(8), (&raw const tipo_exception).add(8));
        let mut lista = 0;
        __std_type_info_compare(int, int) == 0
            && __std_type_info_compare(int, exception) != 0
            && apoio::cstr(__std_type_info_name(int, &mut lista)) == b"int"
            && apoio::cstr(__std_type_info_name(exception, &mut lista)) == b"class std::exception"
    }
}

fn igual(t: Texto, certo: &str) -> bool {
    // SAFETY: texto terminado em zero.
    unsafe { apoio::cstr(t) == certo.as_bytes() }
}
fn largo(t: Largo, certo: &str) -> bool {
    // SAFETY: idem.
    unsafe { certo.encode_utf16().eq(apoio::wstr(t).iter().copied()) }
}
/// Texto ASCII em UTF-16, terminado em zero.
fn w<const N: usize>(t: &[u8; N]) -> [u16; N] {
    t.map(u16::from)
}

static RECUSAS: AtomicU32 = AtomicU32::new(0);
extern "C" fn recusa(_: Largo, _: Largo, _: Largo, _: u32, _: usize) {
    RECUSAS.fetch_add(1, SeqCst);
}
fn formatar() -> bool {
    const PADRAO: u64 = 2;
    let mut b = [0u8; 64];
    let mut u = [0u16; 64];
    // SAFETY: áreas locais e argumentos do tipo que cada formato pede.
    unsafe {
        let f = c"%05d|%-4s|%.3f|%#x|%g".as_ptr().cast();
        let a = [-42i64 as u64, c"ab".as_ptr() as u64, 2.0005f64.to_bits(), 255, 1e-10f64.to_bits()];
        let n = __stdio_common_vsprintf(PADRAO, b.as_mut_ptr(), 64, f, 0, a.as_ptr());
        let inteiro = n == 27 && igual(b.as_ptr(), "-0042|ab  |2.001|0xff|1e-10");
        // Sem espaço, a versão padrão corta e diz quanto faltaria. A conferida chama o
        // tratador do programa; sem um, encerra o processo.
        let cortado =
            __stdio_common_vsprintf(PADRAO, b.as_mut_ptr(), 4, f, 0, a.as_ptr()) == n && igual(b.as_ptr(), "-00");
        let antes = _set_invalid_parameter_handler(Some(recusa));
        let recusado = __stdio_common_vsprintf_s(0, b.as_mut_ptr(), 4, f, 0, a.as_ptr()) == -1
            && b[0] == 0
            && RECUSAS.load(SeqCst) == 1
            && _set_invalid_parameter_handler(antes).is_some();
        // Nas funções largas, `%s` é UTF-16, e a largura conta unidades.
        let texto: [u16; 4] = [0xe7, 0xe3, 0x6f, 0];
        let a = [texto.as_ptr() as u64, c"xy".as_ptr() as u64];
        let n = __stdio_common_vswprintf(PADRAO, u.as_mut_ptr(), 64, w(b"%5s|%hs\0").as_ptr(), 0, a.as_ptr());
        let a = [f64::NAN, -f64::NAN, f64::NEG_INFINITY].map(f64::to_bits);
        __stdio_common_vsprintf(PADRAO, b.as_mut_ptr(), 64, c"%f %G %05e".as_ptr().cast(), 0, a.as_ptr());
        let especiais = igual(b.as_ptr(), "nan -NAN(IND)  -inf");
        especiais && inteiro && cortado && recusado && n == 8 && largo(u.as_ptr(), "  ção|xy")
    }
}
fn ler() -> bool {
    let (mut i, mut d, mut t) = (0i32, 0f64, [0u8; 8]);
    // SAFETY: idem.
    unsafe {
        let a = [&raw mut i as u64, &raw mut d as u64, t.as_mut_ptr() as u64];
        let n = __stdio_common_vsscanf(
            0,
            c"12 3.5e1 abc".as_ptr().cast(),
            usize::MAX,
            c"%d %lf %2s".as_ptr().cast(),
            0,
            a.as_ptr(),
        );
        n == 3 && i == 12 && d == 35.0 && igual(t.as_ptr(), "ab")
    }
}
fn converter() -> bool {
    // SAFETY: idem.
    unsafe {
        let mut fim = null();
        let hex = c"0x1.8p1z".as_ptr().cast::<u8>();
        let certo = strtod(hex, &mut fim) == 3.0
            && fim == hex.add(7)
            && strtof(c"16777217".as_ptr().cast(), null_mut()) == 16_777_216.0
            && strtod(c"0.1".as_ptr().cast(), null_mut()) == 0.1;
        _errno().write(0);
        let grande =
            _strtoui64(c"99999999999999999999".as_ptr().cast(), null_mut(), 10) == u64::MAX && _errno().read() == 34;
        let (mut n, mut b, mut u) = (0, [0u8; 8], [0u16; 12]);
        let narrow = wcstombs_s(&mut n, b.as_mut_ptr(), 8, [0xe9, 0x20ac, 0].as_ptr(), usize::MAX) == 0 && n == 6;
        let largos = _itow_s(-255, u.as_mut_ptr(), 12, 10) == 0 && largo(u.as_ptr(), "-255");
        certo
            && grande
            && narrow
            && igual(b.as_ptr(), "é€")
            && largos
            && igual(strerror(2), "No such file or directory")
    }
}
fn ambiente() -> bool {
    let nome = c"FUSAO_TESTE".as_ptr().cast();
    let mut b = [0u8; 16];
    // SAFETY: idem.
    unsafe {
        let ausente = getenv(nome).is_null();
        let gravou = _putenv_s(nome, c"um valor".as_ptr().cast()) == 0
            && igual(getenv(c"fusao_teste".as_ptr().cast()), "um valor")
            && largo(_wgetenv(w(b"FUSAO_TESTE\0").as_ptr()), "um valor")
            && GetEnvironmentVariableA(nome, b.as_mut_ptr(), 16) == 8;
        let apagou = _putenv_s(nome, c"".as_ptr().cast()) == 0 && getenv(nome).is_null();
        let argumentos = _configure_narrow_argv(1) == 0
            && __p___argc().read() >= 1
            && !(*__p___argv()).read().is_null()
            && (*__p___argv()).add(__p___argc().read() as usize).read().is_null();
        ausente && gravou && apagou && argumentos && !getenv(c"PATH".as_ptr().cast()).is_null()
    }
}

static ORDEM: AtomicU32 = AtomicU32::new(0);
extern "C" fn primeira() {
    ORDEM.store(ORDEM.load(SeqCst) % 10 * 10 + 1, SeqCst);
}
extern "C" fn segunda() {
    ORDEM.store(ORDEM.load(SeqCst) % 10 * 10 + 2, SeqCst);
}
fn fim_do_programa() -> bool {
    let mut t = [0; 3];
    // SAFETY: tabela local.
    unsafe {
        _initialize_onexit_table(&mut t) == 0
            && _register_onexit_function(&mut t, primeira) == 0
            && (0..40).all(|_| _register_onexit_function(&mut t, segunda) == 0)
            && _register_onexit_function(&mut t, primeira) == 0
            && _execute_onexit_table(&mut t) == 0
            && ORDEM.load(SeqCst) == 21
    }
}
fn datas() -> bool {
    let (mut t, mut b) = ([0; 9], [0u8; 32]);
    // SAFETY: áreas locais.
    unsafe {
        _gmtime64_s(&mut t, &1_798_368_245) == 0
            && t[..8] == [5, 44, 10, 27, 11, 126, 0, 360]
            && strftime(b.as_mut_ptr(), 32, c"%Y-%m-%d %H:%M:%S %a".as_ptr().cast(), &t) == 23
            && igual(b.as_ptr(), "2026-12-27 10:44:05 Sun")
            && _mktime64(&mut t) == 1_798_368_245
    }
}
fn memoria_e_contas() -> bool {
    // SAFETY: blocos usados dentro do tamanho pedido.
    unsafe {
        let p = _aligned_malloc(100, 256);
        p.write_bytes(9, 100);
        let q = _aligned_realloc(p, 5000, 1024);
        let certo = q.addr().is_multiple_of(1024) && (0..100).all(|i| q.add(i).read() == 9);
        _aligned_free(q);
        certo && fma(1e16, 1.0 + f64::EPSILON, -1e16) == 1e16 * f64::EPSILON && (cbrt(27.0) - 3.0).abs() < 1e-15
    }
}

static PRINCIPAL: AtomicUsize = AtomicUsize::new(0);
static PASSOS: AtomicU32 = AtomicU32::new(0);
static LOCAL: AtomicU32 = AtomicU32::new(0);
extern "system" fn fibra(valor: usize) {
    for i in 1.. {
        // SAFETY: a principal está parada, à espera. As exceções também precisam
        // funcionar nesta pilha.
        unsafe {
            let limpo = FlsGetValue(LOCAL.load(SeqCst)) == if i == 1 { 0 } else { valor };
            FlsSetValue(LOCAL.load(SeqCst), valor);
            if limpo && pegar(por_dentro, valor as u64) == 1000 + valor as u64 {
                PASSOS.fetch_add(1, SeqCst);
            }
            SwitchToFiber(PRINCIPAL.load(SeqCst));
        }
    }
}
fn fibras() -> bool {
    // SAFETY: fibras deste teste, paradas quando apagadas.
    unsafe {
        LOCAL.store(FlsAlloc(0), SeqCst);
        let local = LOCAL.load(SeqCst);
        FlsSetValue(local, 99);
        PRINCIPAL.store(ConvertThreadToFiber(0), SeqCst);
        let outras: [usize; 3] = core::array::from_fn(|i| CreateFiber(0x1_0000, fibra, i + 1));
        for _ in 0..50 {
            outras.iter().for_each(|&f| SwitchToFiber(f));
        }
        outras.iter().for_each(|&f| DeleteFiber(f));
        let volta = ConvertFiberToThread() != 0;
        volta && PASSOS.load(SeqCst) == 150 && FlsGetValue(local) == 99 && FlsFree(local) != 0
    }
}
/// Cada autoridade é uma sequência DER do tamanho anunciado. Sem as bibliotecas do Linux no
/// disco não há lista, e ela aparece vazia.
fn autoridades() -> bool {
    // SAFETY: a lista só é usada enquanto está aberta.
    unsafe {
        let lista = CertOpenSystemStoreW(0, w(b"ROOT\0").as_ptr());
        let (mut n, mut certas, mut c) = (0, 0, null());
        loop {
            c = CertEnumCertificatesInStore(lista, c);
            let Some(um) = c.as_ref() else { break };
            let d = core::slice::from_raw_parts(um.dados, um.tamanho as usize);
            n += 1;
            certas += u32::from(
                um.formato & 1 != 0
                    && matches!(d, [0x30, 0x82, a, b, resto @ ..] if resto.len() == usize::from(*a) << 8 | usize::from(*b)),
            );
        }
        n == certas && (n == 0 || n > 100) && CertCloseStore(lista, 0) != 0
    }
}

fn arquivos() -> bool {
    let nome = w(b"C:\\tmp\\biblioteca.txt\0");
    let nome = nome.as_ptr();
    let mut b = [0u16; 32];
    // SAFETY: áreas locais; o arquivo é só deste teste.
    unsafe {
        let mut f = 0;
        if _wfopen_s(&mut f, nome, w(b"w+\0").as_ptr()) != 0 {
            return false;
        }
        // `olá 😀` e uma quebra de linha, que ocupa dois bytes no disco.
        let texto = [0x6f, 0x6c, 0xe1, 0x20, 0xd83d, 0xde00, 0x0a, 0];
        let mut s = [0u32; 12];
        let copia = _dup(_fileno(f));
        let gravou = fputws(texto.as_ptr(), f) >= 0
            && fflush(f) == 0
            && _write(copia, b"fim".as_ptr(), 3) == 3
            && _close(copia) == 0
            && _fstat64i32(_fileno(f), &mut s) == 0
            && s[5] == 14
            && fclose(f) == 0;
        let leu = _wfopen_s(&mut f, nome, w(b"r\0").as_ptr()) == 0
            && !fgetws(b.as_mut_ptr(), 32, f).is_null()
            && b[..8] == texto
            && !fgetws(b.as_mut_ptr(), 32, f).is_null()
            && largo(b.as_ptr(), "fim")
            && fgetws(b.as_mut_ptr(), 32, f).is_null()
            && fclose(f) == 0;
        // O mesmo arquivo, mapeado na memória, com uma alteração que volta ao disco.
        let h = CreateFileW(nome, 0xc000_0000, 3, 0, 3, 0, 0);
        let m = CreateFileMappingW(h, 0, 4, 0, 0, null());
        let v = MapViewOfFile(m, 2, 0, 0, 0);
        let mapeou = !v.is_null() && v.add(11).read() == b'f' && {
            v.add(11).write(b'F');
            UnmapViewOfFile(v) != 0 && CloseHandle(m) != 0 && CloseHandle(h) != 0
        };
        let mut fd = 0;
        let mudou = _wsopen_s(&mut fd, nome, 0x8000, 0x40, 0) == 0 && {
            let h = CreateFileW(nome, 0x8000_0000, 7, 0, 3, 0, 0);
            let (mut byte, mut n) = (0u8, 0);
            let ok = SetFilePointerEx(h, 11, null_mut(), 0) != 0 && ReadFile(h, &mut byte, 1, &mut n, 0) != 0;
            ok && byte == b'F' && CloseHandle(h) != 0 && _close(fd) == 0
        };
        gravou && leu && mapeou && mudou && _wremove(nome) == 0 && _wremove(nome) == -1 && _errno().read() == 2
    }
}

/// `std::cout << 42 << std::flush`, como o compilador o chamaria, com a biblioteca de C++ do
/// disco. Sem ela, a versão pequena da `msvcrt.dll` não tem `iostream`, e não há o que testar.
fn iostream() -> bool {
    type Fluxo = *mut u8;
    // SAFETY: textos terminados em zero; as assinaturas são as dos nomes, e o estado fica depois
    // da tabela de funções e do tamanho, em `ios_base`.
    unsafe {
        let dll = LoadLibraryA(c"msvcp140.dll".as_ptr().cast());
        let achar = |nome: &core::ffi::CStr| GetProcAddress(dll, nome.as_ptr().cast());
        let saida = achar(c"?cout@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A") as Fluxo;
        let numero = achar(c"??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@H@Z");
        let descarregar = achar(c"?flush@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@XZ");
        if saida.is_null() {
            return true;
        }
        if numero == 0 || descarregar == 0 {
            return false;
        }
        let numero: extern "C" fn(Fluxo, i32) -> Fluxo = core::mem::transmute(numero);
        let descarregar: extern "C" fn(Fluxo) -> Fluxo = core::mem::transmute(descarregar);
        let mesmo = numero(saida, 42) == saida && descarregar(saida) == saida;
        // A tabela de bases virtuais diz onde está o `ios_base`, e nele, o estado: zero é bom.
        let base = saida.cast::<*const i32>().read().add(1).read();
        println!(" (iostream)");
        mesmo && saida.offset(base as isize + 16).cast::<i32>().read() == 0
    }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    type Teste = (&'static str, fn() -> bool);
    const TESTES: [Teste; 13] = [
        ("catch no formato compacto", catch_compacto),
        ("tipos em tempo de execução", tipos),
        ("printf", formatar),
        ("scanf", ler),
        ("conversões", converter),
        ("ambiente", ambiente),
        ("fim do programa", fim_do_programa),
        ("datas", datas),
        ("memória e contas", memoria_e_contas),
        ("fibras", fibras),
        ("autoridades de certificados", autoridades),
        ("iostream", iostream),
        ("arquivos", arquivos),
    ];
    let disco = "disco".encode_utf16().eq(arguments().iter().copied());
    let testes = if disco { &TESTES[..] } else { &TESTES[..TESTES.len() - 1] };
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("biblioteca.exe: falhou em {nome}");
            falhas += 1;
        }
    }
    falhas
}
