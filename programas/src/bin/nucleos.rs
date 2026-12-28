//! Confere que as threads de um programa rodam juntas em vários núcleos, e que nenhum deles
//! continua usando memória que outro devolveu ou protegeu. Sai com 0 se tudo der certo. Com
//! `medir`, mostra quanto mais trabalho sai com mais threads.
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};
use std::{hint, ptr, thread};

unsafe extern "C" {
    fn mmap(onde: *mut c_void, tamanho: usize, protecao: c_int, tipo: c_int, fd: c_int, inicio: i64) -> *mut c_void;
    fn munmap(onde: *mut c_void, tamanho: usize) -> c_int;
    fn mprotect(onde: *mut c_void, tamanho: usize, protecao: c_int) -> c_int;
    fn signal(numero: c_int, tratador: extern "C" fn(c_int)) -> usize;
    fn sched_getcpu() -> c_int;
    fn sched_getaffinity(thread: c_int, tamanho: usize, mascara: *mut u64) -> c_int;
    fn sched_setaffinity(thread: c_int, tamanho: usize, mascara: *const u64) -> c_int;
}
const SIGSEGV: c_int = 11;
const LER: c_int = 1;
const LER_E_GRAVAR: c_int = 3;
const PRIVADA: c_int = 0x22;
const NO_LUGAR: c_int = 0x10;
const PAGINA: usize = 4096;

/// Um bit para cada núcleo em que esta thread pode rodar.
fn permitidos() -> u64 {
    let mut m = [0; 16];
    // SAFETY: a máscara tem 128 bytes.
    unsafe { sched_getaffinity(0, 128, m.as_mut_ptr()) };
    m[0]
}
fn escolher(mascara: u64) -> bool {
    // SAFETY: oito bytes válidos.
    unsafe { sched_setaffinity(0, 8, &mascara) == 0 }
}
fn nucleos() -> usize {
    permitidos().count_ones() as usize
}
/// Espera girando, para não sair do núcleo.
fn girar(prazo: Duration, pronto: impl Fn() -> bool) -> bool {
    let inicio = Instant::now();
    while !pronto() {
        if inicio.elapsed() > prazo {
            return false;
        }
        hint::spin_loop();
    }
    true
}
const PRAZO: Duration = Duration::from_secs(10);

/// Cada thread fica só no núcleo que escolheu, e todas estão rodando no mesmo instante.
fn lugares() -> bool {
    let todos = permitidos();
    let (n, chegaram, erros) = (nucleos() as u32, AtomicU32::new(0), AtomicU32::new(0));
    thread::scope(|s| {
        for i in (0..64).filter(|i| todos & 1 << i != 0) {
            let (chegaram, erros) = (&chegaram, &erros);
            s.spawn(move || {
                let certo = escolher(1 << i) && permitidos() == 1 << i;
                chegaram.fetch_add(1, SeqCst);
                let juntas = girar(PRAZO, || chegaram.load(SeqCst) == n);
                // SAFETY: sem parâmetros.
                let aqui = (0..200).all(|_| unsafe { sched_getcpu() } == i);
                if !(certo && juntas && aqui) {
                    erros.fetch_add(1, SeqCst);
                }
            });
        }
    });
    let recusa = !escolher(0) && (n == 64 || !escolher(1 << n));
    erros.load(SeqCst) == 0 && recusa && permitidos() == todos
}

static ONDE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static FALHAS: AtomicU32 = AtomicU32::new(0);
static LIBERADO: AtomicBool = AtomicBool::new(false);

/// A thread que grava parou na página protegida: espera a ordem e a libera.
extern "C" fn parou(_: c_int) {
    FALHAS.fetch_add(1, SeqCst);
    while !LIBERADO.load(SeqCst) {
        hint::spin_loop();
    }
    // SAFETY: a página deste teste.
    unsafe { mprotect(ONDE.load(SeqCst), PAGINA, LER_E_GRAVAR) };
}

/// Uma thread grava sem parar em uma página, enquanto outra a protege ou a troca por uma nova.
fn paginas() -> bool {
    // SAFETY: memória nova.
    let area = unsafe { mmap(ptr::null_mut(), PAGINA, LER_E_GRAVAR, PRIVADA, -1, 0) };
    // SAFETY: página inteira e zerada, que sempre existe enquanto `fim` estiver desligado; nas
    // trocas, quem grava espera ou é parado pelo sinal.
    let valor = unsafe { &*area.cast::<AtomicU64>() };
    ONDE.store(area, SeqCst);
    // SAFETY: tratador que só usa variáveis atômicas e uma chamada de sistema.
    unsafe { signal(SIGSEGV, parou) };
    let fim = AtomicBool::new(false);
    let anda = || {
        let antes = valor.load(SeqCst);
        girar(PRAZO, || valor.load(SeqCst) != antes)
    };
    thread::scope(|s| {
        s.spawn(|| {
            while !fim.load(SeqCst) {
                valor.fetch_add(1, SeqCst);
            }
        });
        let mut ok = true;
        // Em um só núcleo, cada passo espera a vez da outra thread.
        for volta in 1..=if nucleos() > 1 { 100 } else { 5 } {
            ok &= anda();
            LIBERADO.store(false, SeqCst);
            // SAFETY: a página deste teste.
            ok &= unsafe { mprotect(area, PAGINA, LER) } == 0;
            let parado = valor.load(SeqCst);
            ok &= girar(PRAZO, || FALHAS.load(SeqCst) == volta);
            ok &= valor.load(SeqCst) == parado;
            LIBERADO.store(true, SeqCst);
            ok &= anda();
            // SAFETY: idem; a nova começa zerada. Quem ainda usasse a antiga nunca mais mudaria esta.
            ok &= unsafe { mmap(area, PAGINA, LER_E_GRAVAR, PRIVADA | NO_LUGAR, -1, 0) } == area;
        }
        ok &= anda();
        fim.store(true, SeqCst);
        ok
    })
}

/// Várias threads pedem, usam e devolvem memória ao mesmo tempo. Uma página que ainda fosse
/// vista por quem a devolveu apareceria com o valor de outra thread.
fn memoria() -> bool {
    let erros = AtomicU32::new(0);
    thread::scope(|s| {
        for i in 1..=nucleos().clamp(2, 8) as u64 {
            let erros = &erros;
            s.spawn(move || {
                for volta in 0..60 {
                    let paginas = 1 + (volta * 7 + i as usize) % 90;
                    // SAFETY: memória nova, usada só aqui e devolvida inteira.
                    unsafe {
                        let area = mmap(ptr::null_mut(), paginas * PAGINA, LER_E_GRAVAR, PRIVADA, -1, 0);
                        let palavra = |p: usize| area.byte_add(p * PAGINA).cast::<u64>();
                        let zeradas = (0..paginas).all(|p| palavra(p).read_volatile() == 0);
                        (0..paginas).for_each(|p| palavra(p).write_volatile(i << 32 | p as u64));
                        thread::yield_now();
                        let minhas = (0..paginas).all(|p| palavra(p).read_volatile() == i << 32 | p as u64);
                        if !zeradas || !minhas || munmap(area, paginas * PAGINA) != 0 {
                            erros.fetch_add(1, SeqCst);
                        }
                    }
                }
            });
        }
    });
    erros.load(SeqCst) == 0
}

/// Uma conta que só usa o processador.
fn trabalho() -> u64 {
    (0..300_000_000u64).fold(1, |x, i| hint::black_box(x.wrapping_mul(0x5851_f42d_4c95_7f2d) ^ i))
}

fn medir() {
    println!("{} núcleos", nucleos());
    let mut uma = 0.0;
    let mut n = 1;
    while n <= nucleos() {
        let inicio = Instant::now();
        thread::scope(|s| (0..n).for_each(|_| _ = s.spawn(trabalho)));
        let tempo = inicio.elapsed().as_secs_f64();
        if n == 1 {
            uma = tempo;
        }
        println!("{n:3} threads: {tempo:6.2} s, {:5.2} vezes o trabalho de uma", uma * n as f64 / tempo);
        n *= 2;
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("medir") {
        return medir();
    }
    type Teste = (&'static str, fn() -> bool);
    let testes: [Teste; 3] = [("lugares", lugares), ("páginas", paginas), ("memória", memoria)];
    let falhas = testes.iter().filter(|(nome, teste)| {
        let ok = teste();
        if !ok {
            println!("nucleos: falhou em {nome}");
        }
        !ok
    });
    std::process::exit(falhas.count() as i32);
}
