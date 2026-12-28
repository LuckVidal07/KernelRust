//! Confere threads e objetos de sincronização em um programa Windows. Sem argumentos,
//! sai com 0 se tudo estiver certo. Com `presa`, deixa threads ocupadas e paradas até
//! alguém encerrá-lo; com `falha`, uma thread faz um acesso inválido, que deve encerrar
//! o programa inteiro.
#![no_std]
#![no_main]
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst};
use programas_windows::*;

type Teste = (&'static str, fn() -> bool);
type Start = extern "system" fn(usize) -> u32;

const INFINITE: u32 = u32::MAX;
const TIMEOUT: u32 = 258;
const ABANDONED: u32 = 0x80;

static SECTION: Section = Section([const { AtomicU64::new(0) }; 5]);
static LOCK: AtomicUsize = AtomicUsize::new(0);
static CONDITION: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicU32 = AtomicU32::new(0);
static READY: AtomicU32 = AtomicU32::new(0);
static SLOT: AtomicU32 = AtomicU32::new(0);

fn criar(start: Start, valor: usize) -> usize {
    // SAFETY: a função recebe só um número.
    unsafe { CreateThread(0, 0, start, valor, 0, null_mut()) }
}

/// Espera as threads, confere o código de cada uma e fecha os handles.
fn terminar(threads: &[usize], codigo: impl Fn(usize) -> u32) -> bool {
    // SAFETY: handles deste processo.
    unsafe {
        let mut ok = WaitForMultipleObjects(threads.len() as u32, threads.as_ptr(), 1, 20_000) == 0;
        for (i, &t) in threads.iter().enumerate() {
            let mut saiu = 0;
            ok &= GetExitCodeThread(t, &mut saiu) != 0 && saiu == codigo(i) && CloseHandle(t) != 0;
        }
        ok
    }
}

/// Soma sem operação atômica: só dá certo se a trava funcionar.
fn mais_um() {
    TOTAL.store(TOTAL.load(SeqCst) + 1, SeqCst);
}

extern "system" fn na_secao(i: usize) -> u32 {
    for _ in 0..5_000 {
        // SAFETY: iniciada antes de criar as threads.
        unsafe {
            EnterCriticalSection(&SECTION);
            EnterCriticalSection(&SECTION); // é recursiva
            mais_um();
            LeaveCriticalSection(&SECTION);
            LeaveCriticalSection(&SECTION);
        }
    }
    100 + i as u32
}

fn secao_critica() -> bool {
    // SAFETY: área estática.
    unsafe { InitializeCriticalSection(&SECTION) };
    TOTAL.store(0, SeqCst);
    let threads: [usize; 8] = core::array::from_fn(|i| criar(na_secao, i));
    let ok = terminar(&threads, |i| 100 + i as u32) && TOTAL.load(SeqCst) == 40_000;
    // SAFETY: ninguém mais a usa.
    unsafe { DeleteCriticalSection(&SECTION) };
    ok
}

extern "system" fn na_trava(_: usize) -> u32 {
    for _ in 0..5_000 {
        // SAFETY: trava estática, liberada por quem a tomou.
        unsafe {
            AcquireSRWLockExclusive(&LOCK);
            mais_um();
            ReleaseSRWLockExclusive(&LOCK);
        }
    }
    // SAFETY: idem.
    unsafe {
        AcquireSRWLockExclusive(&LOCK);
        while READY.load(SeqCst) == 0 {
            SleepConditionVariableSRW(&CONDITION, &LOCK, INFINITE, 0);
        }
        ReleaseSRWLockExclusive(&LOCK);
    }
    0
}

fn trava_e_condicao() -> bool {
    TOTAL.store(0, SeqCst);
    READY.store(0, SeqCst);
    let threads: [usize; 4] = core::array::from_fn(|i| criar(na_trava, i));
    // SAFETY: objetos estáticos e handles deste processo.
    unsafe {
        let presas = WaitForMultipleObjects(4, threads.as_ptr(), 0, 300) == TIMEOUT;
        AcquireSRWLockExclusive(&LOCK);
        READY.store(1, SeqCst);
        ReleaseSRWLockExclusive(&LOCK);
        WakeAllConditionVariable(&CONDITION);
        presas && terminar(&threads, |_| 0) && TOTAL.load(SeqCst) == 20_000
    }
}

extern "system" fn responde(eventos: usize) -> u32 {
    // SAFETY: `eventos` aponta para dois handles que vivem mais que a thread.
    unsafe {
        let [vai, volta] = *(eventos as *const [usize; 2]);
        for _ in 0..200 {
            WaitForSingleObject(vai, INFINITE);
            TOTAL.fetch_add(1, SeqCst);
            SetEvent(volta);
        }
    }
    0
}

fn eventos() -> bool {
    TOTAL.store(0, SeqCst);
    // SAFETY: handles deste processo.
    unsafe {
        let par = [CreateEventW(0, 0, 0, null()), CreateEventW(0, 0, 0, null())];
        let t = criar(responde, &raw const par as usize);
        let mut ok = (1..=200).all(|i| {
            SetEvent(par[0]);
            WaitForSingleObject(par[1], 5_000) == 0 && TOTAL.load(SeqCst) == i
        });
        ok &= terminar(&[t], |_| 0);
        // Automático: a espera acima já o desligou. O prazo é cumprido.
        let antes = GetTickCount64();
        ok &= WaitForSingleObject(par[1], 50) == TIMEOUT && GetTickCount64() - antes >= 40;
        // Manual: continua ligado até ser desligado.
        let manual = CreateEventW(0, 1, 1, null());
        ok &= WaitForSingleObject(manual, 0) == 0 && WaitForSingleObject(manual, 0) == 0;
        ok &= WaitForMultipleObjects(2, [par[1], manual].as_ptr(), 0, 0) == 1;
        ok &= WaitForMultipleObjects(2, [par[1], manual].as_ptr(), 1, 0) == TIMEOUT;
        ResetEvent(manual);
        ok &= WaitForSingleObject(manual, 0) == TIMEOUT;
        [par[0], par[1], manual].into_iter().all(|h| CloseHandle(h) != 0) && ok
    }
}

extern "system" fn abandona(mutex: usize) -> u32 {
    // SAFETY: handle deste processo.
    unsafe { WaitForSingleObject(mutex, INFINITE) }
}

fn mutex_e_semaforo() -> bool {
    // SAFETY: handles deste processo.
    unsafe {
        let mutex = CreateMutexW(0, 0, null());
        // Uma thread termina com ele na mão: quem espera fica sabendo.
        let mut ok = terminar(&[criar(abandona, mutex)], |_| 0);
        ok &= WaitForSingleObject(mutex, 1_000) == ABANDONED && WaitForSingleObject(mutex, 0) == 0;
        ok &= ReleaseMutex(mutex) != 0 && ReleaseMutex(mutex) != 0 && ReleaseMutex(mutex) == 0;
        let semaforo = CreateSemaphoreW(0, 1, 3, null());
        let mut antes = 0;
        ok &= ReleaseSemaphore(semaforo, 2, &mut antes) != 0 && antes == 1;
        ok &= ReleaseSemaphore(semaforo, 1, null_mut()) == 0; // passaria do máximo
        ok &= (0..3).all(|_| WaitForSingleObject(semaforo, 0) == 0);
        ok &= WaitForSingleObject(semaforo, 0) == TIMEOUT;
        CloseHandle(mutex) != 0 && CloseHandle(semaforo) != 0 && ok
    }
}

extern "system" fn guarda_valor(i: usize) -> u32 {
    let slot = SLOT.load(SeqCst);
    // SAFETY: posição reservada antes de criar as threads.
    unsafe {
        let inicial = TlsGetValue(slot);
        TlsSetValue(slot, i + 1);
        Sleep(10);
        u32::from(inicial == 0 && TlsGetValue(slot) == i + 1)
    }
}

fn valores_por_thread() -> bool {
    // SAFETY: posição reservada aqui.
    unsafe {
        let slot = TlsAlloc();
        SLOT.store(slot, SeqCst);
        TlsSetValue(slot, 99);
        let threads: [usize; 4] = core::array::from_fn(|i| criar(guarda_valor, i));
        terminar(&threads, |_| 1) && TlsGetValue(slot) == 99
    }
}

extern "system" fn devolve(i: usize) -> u32 {
    i as u32
}

fn muitas() -> bool {
    (0..20).all(|_| {
        let grupo: [usize; 20] = core::array::from_fn(|i| criar(devolve, i));
        terminar(&grupo, |i| i as u32)
    })
}

extern "system" fn laco(_: usize) -> u32 {
    loop {
        core::hint::spin_loop();
    }
}

extern "system" fn dorme(_: usize) -> u32 {
    // SAFETY: sem requisitos.
    unsafe { Sleep(INFINITE) };
    0
}

extern "system" fn falha(_: usize) -> u32 {
    // SAFETY: nenhuma; provocar a falha é o objetivo.
    unsafe { null_mut::<u8>().write_volatile(1) };
    0
}

/// Fica só no núcleo `i` até todas as threads estarem rodando no mesmo instante.
extern "system" fn em_um_nucleo(i: usize) -> u32 {
    // SAFETY: só números.
    let anterior = unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << i) };
    READY.fetch_add(1, SeqCst);
    while READY.load(SeqCst) < SLOT.load(SeqCst) {
        core::hint::spin_loop();
    }
    // SAFETY: sem parâmetros.
    let aqui = (0..100).all(|_| unsafe { GetCurrentProcessorNumber() } == i as u32);
    (anterior != 0 && aqui).into()
}

fn nucleos() -> bool {
    let (mut minha, mut todos, mut sobre) = (0, 0, [0; 6]);
    // SAFETY: saídas do tamanho pedido.
    let ok = unsafe {
        GetSystemInfo(sobre.as_mut_ptr());
        FlushProcessWriteBuffers();
        GetProcessAffinityMask(GetCurrentProcess(), &mut minha, &mut todos) != 0
            && SetThreadAffinityMask(GetCurrentThread(), todos) == todos
            && SetThreadAffinityMask(GetCurrentThread(), 0) == 0
    };
    let n = sobre[4] as u32;
    if !ok || minha != todos || n != todos.count_ones() || sobre[3] != todos as u64 {
        return false;
    }
    READY.store(0, SeqCst);
    SLOT.store(n, SeqCst);
    let threads: [usize; 64] = core::array::from_fn(|i| if i < n as usize { criar(em_um_nucleo, i) } else { 0 });
    terminar(&threads[..n as usize], |_| 1)
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = arguments();
    if "presa".encode_utf16().eq(a.iter().copied()) {
        criar(laco, 0);
        return dorme(0);
    }
    if "falha".encode_utf16().eq(a.iter().copied()) {
        criar(falha, 0);
        return dorme(0);
    }
    let testes: [Teste; 7] = [
        ("seção crítica", secao_critica),
        ("trava e condição", trava_e_condicao),
        ("eventos", eventos),
        ("mutex e semáforo", mutex_e_semaforo),
        ("valores por thread", valores_por_thread),
        ("muitas threads", muitas),
        ("núcleos", nucleos),
    ];
    let mut falhas = 0;
    for (nome, teste) in testes {
        if !teste() {
            println!("threads.exe: falhou em {nome}");
            falhas += 1;
        }
    }
    falhas
}
