//! Confere threads em um programa Linux. Sem argumentos, sai com 0 se tudo estiver
//! certo. Com `presa`, deixa threads ocupadas e paradas até alguém encerrá-lo; com
//! `falha`, uma thread faz um acesso inválido, que deve encerrar o programa inteiro.
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

type Teste = (&'static str, fn() -> bool);

fn soma() -> bool {
    let total = Arc::new(Mutex::new(0u64));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let total = total.clone();
            thread::spawn(move || {
                for _ in 0..5_000 {
                    *total.lock().unwrap() += 1;
                }
            })
        })
        .collect();
    threads.into_iter().all(|t| t.join().is_ok()) && *total.lock().unwrap() == 40_000
}

fn canal() -> bool {
    let (envia, recebe) = mpsc::sync_channel(2);
    let t = thread::spawn(move || (0..1_000u64).all(|i| envia.send(i).is_ok()));
    recebe.iter().sum::<u64>() == 499_500 && t.join().unwrap()
}

fn condicao() -> bool {
    let par = (Mutex::new(false), Condvar::new());
    // Ninguém avisa: a espera precisa terminar pelo prazo, e não antes dele.
    let inicio = Instant::now();
    let (guarda, fim) = par.1.wait_timeout(par.0.lock().unwrap(), Duration::from_millis(50)).unwrap();
    drop(guarda);
    let prazo = fim.timed_out() && inicio.elapsed() >= Duration::from_millis(50);
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_millis(20));
            *par.0.lock().unwrap() = true;
            par.1.notify_all();
        });
        prazo && *par.1.wait_while(par.0.lock().unwrap(), |pronto| !*pronto).unwrap()
    })
}

fn barreira_e_leitores() -> bool {
    let (barreira, valor) = (Barrier::new(5), RwLock::new(0));
    thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                *valor.write().unwrap() += 1;
                barreira.wait();
            });
        }
        barreira.wait();
        *valor.read().unwrap() == 4
    })
}

fn valores_por_thread() -> bool {
    thread_local!(static MEU: Cell<u64> = const { Cell::new(7) });
    MEU.set(1);
    let outras = (10..14u64).map(|i| {
        thread::spawn(move || {
            let inicial = MEU.get();
            MEU.set(i);
            thread::yield_now();
            thread::sleep(Duration::from_millis(10));
            inicial == 7 && MEU.get() == i
        })
    });
    outras.collect::<Vec<_>>().into_iter().all(|t| t.join().unwrap()) && MEU.get() == 1
}

fn muitas() -> bool {
    // As que terminam precisam devolver a vaga e a pilha.
    (0..20).all(|_| {
        let grupo: Vec<_> = (0..20u64).map(|i| thread::spawn(move || i)).collect();
        grupo.into_iter().map(|t| t.join().unwrap()).sum::<u64>() == 190
    })
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("presa") => {
            static VOLTAS: AtomicU64 = AtomicU64::new(0);
            thread::spawn(|| {
                loop {
                    VOLTAS.fetch_add(1, Ordering::Relaxed);
                }
            });
            thread::spawn(|| thread::sleep(Duration::from_secs(1_000_000)));
            loop {
                thread::park();
            }
        }
        Some("falha") => {
            // SAFETY: nenhuma; provocar a falha é o objetivo.
            thread::spawn(|| unsafe { std::hint::black_box(std::ptr::null::<u8>()).read_volatile() });
            loop {
                thread::park();
            }
        }
        _ => {}
    }
    let testes: [Teste; 6] = [
        ("mutex", soma),
        ("canal", canal),
        ("condição", condicao),
        ("barreira", barreira_e_leitores),
        ("valores por thread", valores_por_thread),
        ("muitas threads", muitas),
    ];
    let falhas = testes.iter().filter(|(nome, teste)| {
        let ok = teste();
        if !ok {
            println!("threads: falhou em {nome}");
        }
        !ok
    });
    std::process::exit(falhas.count() as i32);
}
