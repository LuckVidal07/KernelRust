//! Verificações feitas a cada boot, na máquina de verdade.

use crate::arch::{cpu, input, timer, trap};
use crate::disk::{self, Shared};
use crate::gpu::{Client, Error};
use crate::virtio::CLIENTS;
use crate::{area, console, gpu, mm, net, print, println, process, vulkan, windows};
use ::sandbox::{Access, Rules, private_name};
use abi::Life;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::{BOOT_STACK, PAGE, SCRATCH};
use base::paging::{NO_EXEC, WRITE};
use core::arch::asm;
use core::sync::atomic::Ordering;
use fs::{Files, FsError, OpenOptions};

type Test = (&'static str, fn() -> bool);

/// Deixado no disco quando tudo passa em `cargo xtask testar`.
pub const PROOF: &[u8] = b"Todos os testes passaram.\n";

/// Só rodam com um disco montado.
const DISK_TESTS: &[Test] = &[
    ("disco: grava, relê, apaga e devolve o espaço", disk_round_trip),
    ("arquivos por programa Linux", || run_program("arquivos conferir /tmp/autoteste-l") == Some(0)),
    ("arquivos por programa Windows", || run_program(r"arquivos.exe conferir C:\tmp\autoteste-w") == Some(0)),
    ("biblioteca C e arquivos mapeados", || run_program("biblioteca.exe disco") == Some(0)),
    ("um arquivo passa entre Linux e Windows", exchange),
    ("sandbox: nenhum programa sai da sua", sandbox),
    ("vários programas usam o disco ao mesmo tempo", disk_sharing),
    ("programa encerrado não deixa arquivos abertos", disk_leaks),
    ("conexões em programa Linux, sem sair da sandbox", || {
        run_program("conexoes") == Some(0) && run_program("conexoes fora") == Some(0)
    }),
];

/// Só rodam com a placa virtio-gpu e, o segundo grupo, com Vulkan no hospedeiro.
const SCREEN_TESTS: &[Test] = &[("vídeo: atualiza a tela e resiste a um pedido inválido", gpu::check)];
const VULKAN_TESTS: &[Test] = &[
    ("Vulkan desenha um triângulo com as cores certas", triangle),
    ("vídeo é negado a programa sem permissão", || run_program("video.exe negado") == Some(0)),
    ("programa Windows desenha com o Vulkan", || run_video("video.exe desenhar") == Some(0)),
    ("programa sem permissão vê um computador sem Vulkan", || run_program("triangulo.exe negado") == Some(0)),
    ("vulkan-1.dll: desenho, contas e esperas", || run_video("triangulo.exe") == Some(0)),
    ("Vulkan desenha em uma janela, que muda de tamanho", vulkan_window),
    ("DirectX 12: desenho conferido ponto a ponto", || directx("directx.exe")),
    ("DirectX 12: sombreadores modernos (DXIL)", || directx("directx.exe dxil")),
    ("DirectX 12 é negado a programa sem permissão", || run_program("directx.exe") == Some(1)),
    ("DirectX 12 em uma janela", || directx("directx.exe janela 30")),
    ("limites e pedidos inválidos de vídeo", || run_video("video.exe limites") == Some(0)),
    ("um programa não alcança o vídeo de outro", video_isolation),
    ("programa que trava o próprio Vulkan não trava os outros", video_stuck),
    ("Vulkan devolve toda a memória", vulkan_leaks),
];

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
    ("threads em programa Linux", || run_program("threads") == Some(0)),
    ("núcleos trabalham juntos e não veem memória devolvida", || run_program("nucleos") == Some(0)),
    ("memória dividida entre programas Linux", || run_program("comum") == Some(0)),
    ("esperas e travas em programa Linux", || run_program("eventos") == Some(0)),
    ("threads em programa Windows", || run_program("threads.exe") == Some(0)),
    ("programa Linux inicia outros, também de Windows", || run_program("processos") == Some(0)),
    ("programa Windows inicia outros, também de Linux", || run_program("processos.exe") == Some(0)),
    ("exceções em programa Windows", exception_program),
    ("conexões em programa Windows, sem sair da sandbox", || run_program("conexoes.exe") == Some(0)),
    ("bibliotecas do Visual C++ em programa Windows", || run_program("biblioteca.exe") == Some(0)),
    ("janelas: mensagens, desenho e controles", || run_program("janela.exe teste") == Some(0)),
    ("janela obedece ao mouse e ao teclado", window),
    ("menus, listas, fontes e texto em várias linhas", || run_program("controles.exe teste") == Some(0)),
    ("registro do Windows, também entre processos", || run_program("registro.exe teste") == Some(0)),
    ("encerrar um programa encerra todas as threads dele", thread_exit),
    ("processos encerrados devolvem toda a memória", process_leaks),
];

/// Só em `cargo xtask testar`: um PC de verdade pode não ter resposta da rede.
const NETWORK_TESTS: &[Test] = &[("rede: endereço e resposta do roteador", network)];

/// Só com as bibliotecas do Linux no disco.
const LIBRARY_TESTS: &[Test] = &[
    ("programa Linux com as bibliotecas do disco", || run_program("dinamico") == Some(0)),
    ("programas dinâmicos devolvem toda a memória", library_leaks),
];

/// Só na máquina virtual, que grava o que toca: num PC de verdade as notas incomodariam.
const SOUND_TESTS: &[Test] =
    &[("som de programas Windows, por todos os caminhos", || run_program("som.exe teste") == Some(0))];
const SILENT_TESTS: &[Test] = &[("programa vê um computador sem som", || run_program("som.exe nenhum") == Some(0))];

/// Só com o controle de mentira da máquina virtual, que se aperta sozinho.
const PAD_TESTS: &[Test] =
    &[("controle de jogo por XInput e Windows.Gaming.Input", || run_program("controle.exe teste") == Some(0))];

/// Só com a biblioteca de controles do Wine no disco.
const CONTROL_TESTS: &[Test] = &[
    ("controles da comctl32 do Wine", || run_program("controles.exe teste comctl32") == Some(0)),
    ("programa de outra pasta acha as DLLs do Wine", elsewhere),
    ("barra de tarefas: abre programas, e o gerenciador muda arquivos", desktop),
];

/// Roda os testes. Sem disco ou sem bibliotecas, os que precisam deles são pulados, e com
/// `complete` isso conta como falha.
pub fn run(complete: bool) -> bool {
    // Os testes de janelas contam com a tela só para eles.
    let bar = area::set(false);
    windows::update();
    let ok = run_all(complete);
    area::set(bar);
    ok
}

fn run_all(complete: bool) -> bool {
    crate::sandbox::QUIET.store(true, Ordering::Relaxed);
    let disk = Shared.space().is_ok();
    let disk_tests = if disk { DISK_TESTS } else { &[] };
    let libraries = Shared.stat("/lib64/ld-linux-x86-64.so.2").is_ok();
    let library_tests = if libraries { LIBRARY_TESTS } else { &[] };
    let controls = Shared.stat("/windows/system32/comctl32.dll").is_ok();
    let control_tests = if controls { CONTROL_TESTS } else { &[] };
    let screen_tests = if gpu::present() { SCREEN_TESTS } else { &[] };
    let vulkan_tests = if gpu::has_vulkan() { VULKAN_TESTS } else { &[] };
    let network_tests = if complete && net::linked() { NETWORK_TESTS } else { &[] };
    let sound_tests = match crate::sound::present() {
        true if complete => SOUND_TESTS,
        true => &[],
        false => SILENT_TESTS,
    };
    let pad_tests = if complete && crate::pads::view(false)[0].is_some() { PAD_TESTS } else { &[] };
    let tests = || {
        TESTS
            .iter()
            .chain(disk_tests)
            .chain(library_tests)
            .chain(control_tests)
            .chain(screen_tests)
            .chain(vulkan_tests)
            .chain(network_tests)
            .chain(sound_tests)
            .chain(pad_tests)
    };
    let mut passed = 0;
    for (name, test) in tests() {
        let ok = test();
        passed += usize::from(ok);
        console::set_color(if ok { console::OK } else { console::ERROR });
        print!("{}", if ok { "  ok     " } else { "  FALHOU " });
        console::set_color(console::TEXT);
        println!("{name}");
    }
    let total = tests().count();
    crate::sandbox::QUIET.store(false, Ordering::Relaxed);
    println!("Autoteste: {passed} de {total} passaram");
    if !disk {
        println!("Sem disco de dados: {} testes de arquivos foram pulados", DISK_TESTS.len());
    }
    if disk && !libraries {
        println!("Sem as bibliotecas do Linux: programas dinâmicos não vão abrir");
    }
    passed == total && (libraries || !complete)
}

fn network() -> bool {
    net::router().and_then(net::ping).is_ok()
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

/// Roda um programa com limite de um minuto e só com as permissões padrão.
fn run_program(line: &str) -> Option<i32> {
    run_with(line, &Rules::default())
}

fn run_with(line: &str, rules: &Rules) -> Option<i32> {
    process::spawn(line, "/", rules).ok().and_then(|life| finish(&life))
}

/// O mesmo, com permissão de vídeo.
fn run_video(line: &str) -> Option<i32> {
    spawn_video(line).and_then(|life| finish(&life))
}

/// As bibliotecas do DirectX vêm do Wine, e o disco pode ter sido feito sem elas.
fn directx(line: &str) -> bool {
    if Shared.stat("/windows/system32/d3d12.dll").is_err() {
        println!("         sem as bibliotecas do DirectX no disco");
        return true;
    }
    run_video(line) == Some(0)
}

fn spawn_video(line: &str) -> Option<Arc<Life>> {
    let mut rules = Rules::default();
    rules.allow_video("/windows/system32/video.exe");
    rules.allow_video("/windows/system32/triangulo.exe");
    rules.allow_video("/windows/system32/directx.exe");
    process::spawn(line, "/", &rules).ok()
}

fn finish(life: &Life) -> Option<i32> {
    let code = process::wait_until(life, timer::ticks() + 60 * timer::HZ);
    if code.is_none() {
        process::kill(life);
        process::wait(life);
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
    let Ok(stuck) = process::spawn("violar laco", "/", &Rules::default()) else { return false };
    let ok = run_program("teste um dois") == Some(0);
    let still_running = process::wait_until(&stuck, 0).is_none();
    process::kill(&stuck);
    ok && still_running && process::wait(&stuck) == 130
}

fn fpu() -> bool {
    let pids: Vec<_> = (1..=3)
        .filter_map(|i| process::spawn(["", "sse 1", "sse 2", "sse 3"][i], "/", &Rules::default()).ok())
        .collect();
    pids.len() == 3 && pids.into_iter().all(|p| process::wait(&p) == 0)
}

fn exception_program() -> bool {
    run_program("excecoes.exe") == Some(0)
        && run_program("excecoes.exe solta") == Some(0xe000_1234u32 as i32)
        && run_program("excecoes.exe cxx") == Some(0xe06d_7363u32 as i32)
}

/// Espera, por até 10 segundos, algo que o programa deve fazer.
fn until(done: impl FnMut() -> bool) -> bool {
    process::pause(10 * timer::HZ, done)
}

fn press(keys: &[(u16, bool)]) {
    keys.iter().for_each(|&(code, down)| input::key(code, down));
}
const ALT_F4: [(u16, bool); 4] = [(0x38, true), (0x3e, true), (0x3e, false), (0x38, false)];

/// Fecha a janela com Alt+F4 e confere que o programa terminou bem e o console voltou.
fn close_window(life: &Life) -> bool {
    press(&ALT_F4);
    finish(life) == Some(0) && until(|| windows::count() == 0 && !windows::active())
}

/// Abre a janela de demonstração e a usa como uma pessoa usaria.
fn window() -> bool {
    const FACE: u32 = 0xf0_f0f0;
    const X: i32 = 160;
    const Y: i32 = 260;
    let color = |x, y| windows::pixel(x, y).map(|c| c & 0xff_ffff);
    let Ok(life) = process::spawn("janela.exe", "/", &Rules::default()) else { return false };
    let shown = until(|| windows::count() == 1 && color(X, Y) == Some(FACE));
    // Um traço com o mouse pinta a janela por onde ele passa.
    windows::point(X, Y, 0);
    windows::point(X, Y, 1);
    windows::point(X + 60, Y, 1);
    windows::point(X + 60, Y, 0);
    let drawn = until(|| color(X + 30, Y).is_some_and(|c| c != FACE));
    // Pelo título, a janela inteira muda de lugar.
    windows::point(X + 100, 114, 0);
    windows::point(X + 100, 114, 1);
    windows::point(X + 200, 164, 1);
    windows::point(X + 200, 164, 0);
    let moved = color(X + 130, Y + 50).is_some_and(|c| c != FACE) && color(X + 130, Y + 70) == Some(FACE);
    let closed = close_window(&life);
    if !(shown && drawn && moved && closed) {
        crate::log!("janela: {shown} {drawn} {moved} {closed}");
    }
    shown && drawn && moved && closed
}

/// Usa a barra, o menu e o gerenciador de arquivos como uma pessoa usaria.
fn desktop() -> bool {
    const CLICK: &str = "/documentos/teste-da-barra";
    const TYPED: &str = "/documentos/teste-da-barra/abc";
    let Some(height) = console::screen_size().map(|s| s.1 as i32) else { return true };
    let tap = |codes: &[u16]| codes.iter().for_each(|&c| press(&[(c, true), (c, false)]));
    let click = |x, y| (0..3).for_each(|i| windows::point(x, y, i % 2));
    let gone = || until(|| windows::count() == 0 && process::running().is_empty());
    let clean = || {
        let _ = Shared.remove_dir(TYPED);
        let _ = Shared.remove_dir(CLICK);
    };
    clean();
    if Shared.create_dir(CLICK).is_err() {
        return false;
    }
    area::set(true);
    windows::update();
    // O botão da barra abre o menu, e o que se digita escolhe o programa.
    click(40, height - 18);
    let menu = until(windows::menu_open);
    tap(&[0x24, 0x1e, 0x31, 0x12, 0x26, 0x1e, 0x1c]); // janelaEnter
    let opened = until(|| windows::count() == 1);
    press(&ALT_F4);
    let closed = gone();
    // O gerenciador recebe o teclado ao abrir: Ctrl+Shift+N cria uma pasta, e o nome vem depois.
    let ordered = area::order(format!("gerente.exe C:{}", CLICK.replace('/', "\\")), "/".into()).is_ok();
    let ready = until(|| windows::title_seen("teste-da-barra - Arquivos"));
    press(&[(0x1d, true), (0x2a, true), (0x31, true), (0x31, false), (0x2a, false), (0x1d, false)]);
    let made = until(|| list_len(CLICK) == 1);
    process::pause(timer::HZ / 2, || false);
    tap(&[0x1e, 0x30, 0x2e, 0x1c]); // abcEnter
    let named = until(|| Shared.stat(TYPED).is_ok());
    press(&ALT_F4);
    let left = gone();
    area::set(false);
    windows::update();
    clean();
    let steps = [menu, opened, closed, ordered, ready, made, named, left];
    let ok = !steps.contains(&false) && !windows::active();
    if !ok {
        println!("         barra: {steps:?}");
    }
    ok
}

/// Itens em uma pasta.
fn list_len(path: &str) -> usize {
    let Ok(dir) = Shared.open(path, OpenOptions::default()) else { return 0 };
    let mut position = 0;
    let n = core::iter::from_fn(|| Shared.next_entry(dir, &mut position).ok().flatten()).count();
    Shared.close(dir);
    n
}

fn thread_exit() -> bool {
    let violated =
        run_program("threads falha") == Some(139) && run_program("threads.exe falha") == Some(0xc000_0005u32 as i32);
    // De fora, com uma thread ocupada e outras paradas em esperas sem fim.
    violated
        && ["threads presa", "threads.exe presa"].into_iter().all(|line| {
            let Ok(life) = process::spawn(line, "/", &Rules::default()) else { return false };
            let running = process::wait_until(&life, timer::ticks() + timer::HZ / 2).is_none();
            process::kill(&life);
            running && process::wait_until(&life, timer::ticks() + 5 * timer::HZ).is_some()
        })
}

fn process_leaks() -> bool {
    run_program("teste um dois");
    keeps_memory(|| {
        for _ in 0..5 {
            run_program("teste um dois");
            run_program("violar pilha");
            run_program("teste.exe um dois");
            run_program("threads falha");
            run_program("threads.exe falha");
            run_program("excecoes.exe cxx");
            run_program("biblioteca.exe");
            run_program("processos");
            run_program("eventos");
            run_program("processos.exe");
            run_program("janela.exe teste");
        }
        true
    })
}

/// O trabalho devolve toda a memória? As listas do kernel guardam a capacidade que já
/// tiveram e podem crescer uma vez, conforme a ordem em que os programas rodam. Por isso uma
/// diferença pequena no heap ganha outra chance, mas aí duas rodadas seguidas precisam
/// terminar exatamente como começaram. Quadros perdidos nunca são aceitos, e toda diferença
/// aparece no registro.
fn keeps_memory(work: impl Fn() -> bool) -> bool {
    const GROWTH: usize = 1024;
    let state = || {
        windows::update(); // devolve a memória da tela, se a última janela acabou de fechar
        (mm::stats().free_frames, mm::stats().heap_free)
    };
    let first = state();
    let (mut clean, mut needed) = (0, 1);
    for _ in 0..4 {
        let before = state();
        if !work() {
            return false;
        }
        let now = state();
        if now == before {
            clean += 1;
            if clean == needed {
                return true;
            }
            continue;
        }
        crate::log!("memória livre: eram {before:?}, agora são {now:?} (quadros, bytes do heap)");
        if now.0 != first.0 || first.1.saturating_sub(now.1) > GROWTH {
            return false;
        }
        (clean, needed) = (0, 2);
    }
    false
}

fn library_leaks() -> bool {
    run_program("dinamico");
    keeps_memory(|| (0..3).all(|_| run_program("dinamico") == Some(0)))
}

fn triangle() -> bool {
    let result = vulkan::check_triangle();
    if result != Ok(true) {
        println!("         {result:?}");
    }
    result == Ok(true)
}

/// Roda o programa até a placa ter pelo menos `areas` áreas em uso.
fn until_sharing(life: &Life, areas: usize) -> bool {
    let limit = timer::ticks() + 20 * timer::HZ;
    while gpu::usage().1 < areas {
        if timer::ticks() >= limit || process::wait_until(life, timer::ticks() + 2).is_some() {
            return false;
        }
    }
    true
}

/// Encerra um programa que deve estar rodando e confere que a placa ficou livre.
fn stop_video(life: &Life) -> bool {
    let running = process::wait_until(life, timer::ticks() + timer::HZ).is_none();
    process::kill(life);
    let ended = process::wait_until(life, timer::ticks() + 5 * timer::HZ).is_some();
    running && ended && gpu::usage() == (0, 0)
}

fn video_isolation() -> bool {
    // O alvo só sai sozinho se a memória ou os desenhos dele mudarem.
    let Some(target) = spawn_video("video.exe alvo") else { return false };
    let ready = until_sharing(&target, 4);
    let refused = run_video("video.exe invadir") == Some(0);
    stop_video(&target) && ready && refused
}

fn video_stuck() -> bool {
    let Some(stuck) = spawn_video("video.exe travar") else { return false };
    let ready = until_sharing(&stuck, 2) && process::wait_until(&stuck, timer::ticks() + timer::HZ).is_none();
    let others = run_video("video.exe desenhar") == Some(0);
    let stopped = stop_video(&stuck);
    // Todos os lugares voltaram a servir, inclusive o do programa travado.
    let all: Vec<_> = (0..CLIENTS).map_while(|_| Client::open().ok()).collect();
    ready && others && stopped && all.len() == CLIENTS && Client::open().err() == Some(Error::Limit)
}

/// O triângulo girando em uma janela, antes e depois de ela ocupar a tela.
fn vulkan_window() -> bool {
    const MAXIMIZE: (i32, i32) = (788, 134);
    // As três cores se misturam por igual no meio; os cantos ficam pretos.
    let drawn = |middle: (i32, i32), corner: (i32, i32)| {
        let gray = |c: u32| (0..3).all(|i| (0x50..0x5b).contains(&(c >> (8 * i) & 0xff)));
        until(|| {
            windows::pixel(middle.0, middle.1).is_some_and(gray)
                && windows::pixel(corner.0, corner.1).is_some_and(|c| c & 0xff_ffff == 0)
        })
    };
    let Some(life) = spawn_video("triangulo.exe janela") else { return false };
    let small = drawn((521, 389), (205, 155));
    windows::point(MAXIMIZE.0, MAXIMIZE.1, 0);
    windows::point(MAXIMIZE.0, MAXIMIZE.1, 1);
    windows::point(MAXIMIZE.0, MAXIMIZE.1, 0);
    let (w, h) = console::screen_size().map_or((0, 0), |(w, h)| (w as i32, h as i32));
    let large = drawn((w / 2, (h + 28) / 2), (5, h - 5));
    let closed = close_window(&life);
    if !(small && large && closed) {
        crate::log!("janela com Vulkan: {small} {large} {closed}");
    }
    small && large && closed && gpu::usage() == (0, 0)
}

fn vulkan_leaks() -> bool {
    let free = || {
        let ok = vulkan::check_triangle() == Ok(true)
            && run_video("video.exe desenhar") == Some(0)
            && run_video("video.exe limites") == Some(0)
            && run_video("triangulo.exe") == Some(0)
            && directx("directx.exe")
            && gpu::usage() == (0, 0);
        (ok, mm::stats().free_frames, mm::stats().heap_free)
    };
    let first = free();
    first.0 && first == free()
}

/// O mesmo programa dos controles, mas instalado longe da pasta do sistema.
fn elsewhere() -> bool {
    const FOLDER: &str = "/tmp/longe";
    const PROGRAM: &str = "/tmp/longe/controles.exe";
    temporary();
    let _ = Shared.create_dir(FOLDER);
    let copy = process::programs().find(|p| p.0 == "controles.exe").map_or(&[][..], |p| p.1);
    let ok =
        disk::write_file(PROGRAM, copy).is_ok() && run_program(&alloc::format!("{PROGRAM} teste comctl32")) == Some(0);
    let clean = Shared.remove_file(PROGRAM, true).is_ok() && Shared.remove_dir(FOLDER).is_ok();
    ok && clean
}

fn temporary() {
    // Já existe na imagem, mas pode ter sido apagada.
    let _ = Shared.create_dir("/tmp");
}

fn disk_round_trip() -> bool {
    temporary();
    let path = "/tmp/autoteste-k";
    let data: Vec<u8> = (0..300_000u32).map(|i| (i ^ i >> 8) as u8).collect();
    let _ = Shared.remove_file(path, false);
    let before = Shared.space();
    disk::write_file(path, &data).is_ok()
        && Shared.sync().is_ok()
        && disk::read_file(&mut Shared, path, 1 << 20).is_ok_and(|d| d == data)
        && Shared.remove_file(path, true).is_ok()
        && Shared.stat(path) == Err(FsError::NotFound)
        && Shared.space() == before
}

/// Libera a pasta temporária comum, no lugar da de cada programa.
fn common_folder(apps: &[&str]) -> Rules {
    let mut rules = Rules::default();
    apps.iter().for_each(|a| _ = rules.allow(a, Access::Write, "/tmp"));
    rules
}

fn exchange() -> bool {
    let rules = common_folder(&["/bin/arquivos", "/windows/system32/arquivos.exe"]);
    let run_program = |line| run_with(line, &rules);
    let ok = run_program("arquivos gravar /tmp/troca1") == Some(0)
        && run_program(r"arquivos.exe ler C:\tmp\troca1") == Some(0)
        && run_program(r"arquivos.exe gravar C:\tmp\TROCA2") == Some(0)
        && run_program("arquivos ler /tmp/troca2") == Some(0);
    ok && ["/tmp/troca1", "/tmp/troca2"].into_iter().all(|p| Shared.remove_file(p, true).is_ok())
}

fn disk_sharing() -> bool {
    let lines = [
        "arquivos conferir /tmp/autoteste-1",
        r"arquivos.exe conferir C:\tmp\autoteste-2",
        "arquivos conferir /tmp/autoteste-3",
        r"arquivos.exe conferir C:\tmp\autoteste-4",
    ];
    let before = Shared.space();
    let pids: Vec<_> = lines.iter().filter_map(|l| process::spawn(l, "/", &Rules::default()).ok()).collect();
    let ok = pids.len() == lines.len() && pids.into_iter().fold(true, |ok, p| process::wait(&p) == 0 && ok);
    ok && Shared.space() == before
}

/// Programas que tentam alcançar um arquivo solto, as permissões e outros programas.
fn sandbox() -> bool {
    const SECRET: &str = "/segredo.txt";
    const OTHER: &str = "/tmp/outro";
    const RULES: &str = ::sandbox::RULES;
    let had_rules = Shared.stat(RULES).is_ok();
    if !had_rules && crate::sandbox::save(&Rules::default()).is_err() {
        return false;
    }
    let _ = Shared.create_dir(OTHER);
    let copy = process::programs().find(|p| p.0 == "fuga.exe").map_or(&[][..], |p| p.1);
    let ready = disk::write_file(SECRET, b"segredo").is_ok() && disk::write_file("/tmp/outro/fuga.exe", copy).is_ok();
    let targets = ["/tmp/outro/fuga.exe alvo", "violar laco"];
    let lives: Vec<_> = targets.iter().filter_map(|l| process::spawn(l, "/", &Rules::default()).ok()).collect();
    // O primeiro avisa, na pasta dele, que já criou os objetos.
    let flag = alloc::format!("/sandbox/{}/tmp/pronto", private_name(OTHER).unwrap_or_default());
    // Só dá para apagar o aviso depois que ele o fecha.
    let warned = until(|| Shared.remove_file(&flag, true).is_ok());
    let steps: [(&str, &dyn Fn() -> bool); 9] = [
        ("preparar", &|| ready && lives.len() == targets.len()),
        ("aviso do alvo", &|| warned),
        ("fuga", &|| run_program("fuga") == Some(0)),
        ("fuga.exe", &|| run_program("fuga.exe") == Some(0)),
        // Com o disco inteiro liberado, ele lê o arquivo, mas não chega às permissões nem ao sistema.
        ("fuga liberado", &|| {
            let mut all = Rules::default();
            all.allow("/bin/fuga", Access::Write, "/");
            run_with("fuga liberado", &all) == Some(0)
        }),
        ("alvos vivos", &|| lives.iter().all(|l| l.code().is_none())),
        ("segredo", &|| disk::read_file(&mut Shared, SECRET, 100).is_ok_and(|d| d == b"segredo")),
        ("arquivo novo", &|| Shared.stat("/novo.txt").is_err()),
        ("limpeza", &|| {
            for l in &lives {
                process::kill(l);
                process::wait(l);
            }
            let mut clean = had_rules || Shared.remove_file(RULES, true).is_ok();
            for f in [SECRET, "/tmp/outro/fuga.exe"] {
                clean &= Shared.remove_file(f, true).is_ok();
            }
            clean && Shared.remove_dir(OTHER).is_ok()
        }),
    ];
    // Todos rodam, para que a limpeza aconteça mesmo depois de uma falha.
    steps.iter().fold(true, |ok, (name, step)| {
        let passed = step();
        if !passed {
            crate::log!("sandbox: falhou em \"{name}\"");
        }
        ok & passed
    })
}

fn disk_leaks() -> bool {
    let path = "/tmp/autoteste-x";
    let rules = common_folder(&["/bin/violar", "/windows/system32/violar.exe"]);
    let access = 0xc000_0005u32 as i32;
    for (program, target, code) in [("violar", path, 139), ("violar.exe", r"C:\tmp\autoteste-x", access)] {
        // Cria o arquivo e morre por acesso inválido com ele aberto. A exclusão que
        // exige o arquivo fechado mostra se o kernel o fechou.
        let line = alloc::format!("{program} arquivo {target}");
        if run_with(&line, &rules) != Some(code) || Shared.remove_file(path, true).is_err() {
            return false;
        }
    }
    true
}
