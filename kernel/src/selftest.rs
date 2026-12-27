//! Verificações feitas a cada boot, na máquina de verdade.

use crate::arch::{cpu, timer, trap};
use crate::{console, mm, print, println, process};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::ToString;
use alloc::vec::Vec;
use base::layout::{BOOT_STACK, PAGE, SCRATCH};
use base::paging::{NO_EXEC, WRITE};
use core::arch::asm;

type Test = (&'static str, fn() -> bool);

const TESTS: &[Test] = &[
    ("exceções são tratadas e o kernel continua", exceptions),
    ("relógio avança por interrupção", clock),
    ("quadros físicos: únicos, zerados e devolvidos", frames),
    ("memória dinâmica: uso e devolução sem vazamento", heap),
    ("tabelas de páginas: mapear e desmapear", paging),
    ("código e constantes não aceitam escrita", read_only),
    ("dados não podem ser executados", no_exec),
    ("ponteiro nulo e estouro de pilha são barrados", guards),
    ("proteções do processador ligadas", || cpu::protections_active()),
    ("reconhece executáveis de Windows e de Linux", executables),
    ("programa Linux roda e confere o próprio ambiente", linux_program),
    ("programa Windows roda e confere o próprio ambiente", windows_program),
    ("programa que viola o isolamento é encerrado", isolation),
    ("programa em laço infinito não trava os outros", preemption),
    ("registradores SSE não se misturam entre programas", fpu),
    ("processos encerrados devolvem toda a memória", process_leaks),
];

pub fn run() -> bool {
    let mut passed = 0;
    for (name, test) in TESTS {
        let ok = test();
        passed += usize::from(ok);
        console::set_color(if ok { console::OK } else { console::ERROR });
        print!("{}", if ok { "  ok     " } else { "  FALHOU " });
        console::set_color(console::TEXT);
        println!("{name}");
    }
    println!("Autoteste: {passed} de {} passaram", TESTS.len());
    passed == TESTS.len()
}

fn exceptions() -> bool {
    let before = trap::breakpoints();
    // SAFETY: o tratador apenas conta e retorna.
    unsafe { asm!("int3") };
    trap::breakpoints() == before + 1
}

fn clock() -> bool {
    let start = timer::ticks();
    while timer::ticks() < start + 5 {
        cpu::wait();
    }
    true
}

fn frames() -> bool {
    let before = mm::stats().free_frames;
    let got: Vec<u64> = (0..64).filter_map(|_| mm::alloc_frame()).collect();
    let mut sorted = got.clone();
    sorted.sort();
    sorted.dedup();
    let mut ok = sorted.len() == 64;
    for &f in &got {
        // SAFETY: quadros exclusivos deste teste.
        unsafe {
            let p = mm::phys_to_virt(f).cast::<u64>();
            ok &= p.read_volatile() == 0;
            p.write_volatile(u64::MAX);
        }
        mm::free_frame(f);
    }
    // O quadro sujo devolvido tem de voltar limpo.
    if let Some(f) = mm::alloc_frame() {
        // SAFETY: idem.
        ok &= unsafe { mm::phys_to_virt(f).cast::<u64>().read_volatile() } == 0;
        mm::free_frame(f);
    }
    ok && mm::stats().free_frames == before
}

fn heap() -> bool {
    let before = mm::stats().heap_free;
    let ok = {
        let map: BTreeMap<u32, _> = (0..500).map(|i| (i, i.to_string())).collect();
        let big = Box::new([7u8; 4096]);
        let sum: u32 = map.values().filter_map(|s| s.parse::<u32>().ok()).sum();
        sum == 499 * 500 / 2 && big.iter().all(|&b| b == 7)
    };
    ok && mm::stats().heap_free == before
}

fn paging() -> bool {
    let Some(f) = mm::alloc_frame() else { return false };
    if mm::map_page(SCRATCH, f).is_err() {
        return false;
    }
    // SAFETY: página recém-mapeada, vista por dois endereços.
    let same = unsafe {
        (SCRATCH as *mut u64).write_volatile(0xfeed);
        mm::phys_to_virt(f).cast::<u64>().read_volatile() == 0xfeed
    };
    let freed = mm::unmap_page(SCRATCH);
    mm::free_frame(f);
    same && freed == Some(f) && trap::write_faults(SCRATCH)
}

static CONSTANT: u64 = 0x1234;

fn read_only() -> bool {
    let code = read_only as fn() -> bool as usize as u64;
    let constant = &raw const CONSTANT as u64;
    [code, constant].into_iter().all(|v| {
        // Também pela janela de RAM, que enxerga as mesmas páginas.
        let alias = mm::lookup(v).map(|(phys, _)| mm::phys_to_virt(phys) as u64);
        trap::write_faults(v) && alias.is_some_and(trap::write_faults)
    })
}

fn no_exec() -> bool {
    const RET: u8 = 0xc3;
    let heap = Box::new(RET);
    let stack = core::hint::black_box(RET);
    let (h, s) = (&raw const *heap as u64, &raw const stack as u64);
    let phys = mm::lookup(h).map(|(p, _)| mm::phys_to_virt(p) as u64);
    // SAFETY: os três endereços contêm `ret`.
    let refused = unsafe { trap::exec_faults(h) && trap::exec_faults(s) && phys.is_some_and(|p| trap::exec_faults(p)) };
    refused && mm::lookup(h).is_some_and(|(_, bits)| bits & (WRITE | NO_EXEC) == WRITE | NO_EXEC)
}

fn guards() -> bool {
    trap::write_faults(0) && trap::write_faults(BOOT_STACK - 8) && trap::write_faults(BOOT_STACK - PAGE)
}

fn executables() -> bool {
    use abi::{Machine, Personality, identify};
    let mut elf = [0u8; 64];
    elf[..4].copy_from_slice(b"\x7fELF");
    elf[18] = 62;
    let mut pe = [0u8; 128];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3c] = 64;
    pe[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    identify(&elf) == Some((Personality::Linux, Machine::X86_64))
        && identify(&pe) == Some((Personality::Nt, Machine::X86_64))
        && identify(b"texto").is_none()
}

/// Roda um programa com limite de 20 segundos.
fn run_program(line: &str) -> Option<i32> {
    let pid = process::spawn(line).ok()?;
    let code = process::wait_until(pid, timer::ticks() + 20 * timer::HZ);
    if code.is_none() {
        process::kill(pid);
        process::wait(pid);
    }
    code
}

fn linux_program() -> bool {
    run_program("teste um dois") == Some(0)
}

fn windows_program() -> bool {
    run_program("teste.exe um dois") == Some(0)
}

fn isolation() -> bool {
    const ACCESS: i32 = 139;
    // Cada um tenta algo proibido. Se conseguir, sai com 0.
    let attempts = [
        ("violar nulo", ACCESS),
        ("violar kernel", ACCESS),
        ("violar escrever-kernel", ACCESS),
        ("violar privilegio", ACCESS),
        ("violar porta", ACCESS),
        ("violar codigo", ACCESS),
        ("violar executar-dados", ACCESS),
        ("violar pilha", ACCESS),
        ("violar int80", ACCESS),
        ("violar divisao", 136),
        ("violar.exe nulo", 0xc000_0005u32 as i32),
        ("violar.exe kernel", 0xc000_0005u32 as i32),
        ("violar.exe codigo", 0xc000_0005u32 as i32),
        ("violar.exe divisao", 0xc000_0094u32 as i32),
        ("violar.exe chamada", 5),
    ];
    attempts.into_iter().all(|(line, code)| {
        let got = run_program(line);
        if got != Some(code) {
            println!("         {line}: {got:?}");
        }
        got == Some(code)
    })
}

fn preemption() -> bool {
    let Ok(stuck) = process::spawn("violar laco") else { return false };
    let ok = run_program("teste um dois") == Some(0);
    let still_running = process::wait_until(stuck, 0).is_none();
    process::kill(stuck);
    ok && still_running && process::wait(stuck) == 130
}

fn fpu() -> bool {
    let pids: Vec<_> = (1..=3).filter_map(|i| process::spawn(["", "sse 1", "sse 2", "sse 3"][i]).ok()).collect();
    pids.len() == 3 && pids.into_iter().all(|p| process::wait(p) == 0)
}

fn process_leaks() -> bool {
    run_program("teste um dois");
    let before = (mm::stats().free_frames, mm::stats().heap_free);
    for _ in 0..5 {
        run_program("teste um dois");
        run_program("violar pilha");
        run_program("teste.exe um dois");
    }
    before == (mm::stats().free_frames, mm::stats().heap_free)
}
