//! Liga o programa às DLLs, prepara os dados locais de thread e o inicia.
//!
//! Roda dentro do processo, com as permissões dele: um arquivo malformado pode
//! derrubar o próprio programa, mas não alcança o kernel nem outros processos.

use crate::*;
use apoio::lock::Section;
use apoio::seh::Function;
use apoio::{Global, cstr};
use core::ffi::c_void;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicU64, Ordering};
use ntabi::{mem, peb as peb_at};

pub const MAX_MODULES: usize = 64;
const MAX_NAME: usize = 64;
const ATTACH: u32 = 1;
const DETACH: u32 = 0;
pub const THREAD_ATTACH: u32 = 2;
pub const THREAD_DETACH: u32 = 3;

/// A trava do carregador: protege todo o estado deste módulo e fica presa durante os
/// avisos às DLLs, como no Windows.
pub static LOADER: Section = Section::new();

type Entry = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32;

#[derive(Clone, Copy)]
struct Module {
    base: *mut u8,
    name: [u8; MAX_NAME],
    len: usize,
    tls: usize,
    started: bool,
}

struct State {
    modules: [Module; MAX_MODULES],
    count: usize,
    /// Módulos na ordem em que ficaram prontos: dependências antes de quem as usa.
    order: [usize; MAX_MODULES],
    ordered: usize,
    tls_count: usize,
    /// Espaço restante na página de funções ausentes.
    thunks: *mut u8,
    thunks_left: usize,
}

static STATE: Global<State> = Global::new(State {
    modules: [Module { base: null_mut(), name: [0; MAX_NAME], len: 0, tls: 0, started: false }; MAX_MODULES],
    count: 0,
    order: [0; MAX_MODULES],
    ordered: 0,
    tls_count: 0,
    thunks: null_mut(),
    thunks_left: 0,
});

unsafe extern "C" {
    static __ImageBase: u8;
}

/// Lê um valor da imagem mapeada em `base`.
unsafe fn at<T: Copy>(base: *mut u8, rva: usize) -> T {
    // SAFETY: quem chama usa posições definidas pelo formato PE.
    unsafe { base.add(rva).cast::<T>().read_unaligned() }
}

/// Posição e tamanho de um diretório de dados do cabeçalho.
unsafe fn directory(base: *mut u8, i: usize) -> Option<(usize, usize)> {
    // SAFETY: o kernel só mapeia imagens com cabeçalho PE32+ válido.
    unsafe {
        let opt = at::<u32>(base, 0x3c) as usize + 24;
        if i >= at::<u32>(base, opt + 108) as usize {
            return None;
        }
        let (rva, size) = (at::<u32>(base, opt + 112 + i * 8), at::<u32>(base, opt + 116 + i * 8));
        (rva != 0 && size != 0).then_some((rva as usize, size as usize))
    }
}

unsafe fn entry_point(base: *mut u8) -> usize {
    // SAFETY: idem.
    unsafe { at::<u32>(base, at::<u32>(base, 0x3c) as usize + 40) as usize }
}

/// Nome de arquivo normalizado: sem pasta, minúsculo, com extensão, e com os nomes
/// indiretos do Windows trocados pela DLL que os atende.
fn normalize(name: &[u8]) -> Option<([u8; MAX_NAME], usize)> {
    let file = name.rsplit(|&c| c == b'\\' || c == b'/').next()?;
    let starts = |p: &[u8]| file.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    let file = if starts(b"api-ms-win-crt-") || starts(b"ucrtbase") || starts(b"vcruntime140") {
        b"msvcrt.dll"
    } else if starts(b"api-ms-win-") || starts(b"ext-ms-win-") || starts(b"kernelbase") {
        b"kernel32.dll"
    } else {
        file
    };
    let suffix: &[u8] = if file.contains(&b'.') { b"" } else { b".dll" };
    let mut out = [0; MAX_NAME];
    let len = file.len() + suffix.len();
    let dst = out.get_mut(..len)?;
    dst[..file.len()].copy_from_slice(file);
    dst[file.len()..].copy_from_slice(suffix);
    dst.make_ascii_lowercase();
    Some((out, len))
}

fn find(name: &[u8]) -> Option<usize> {
    let (name, len) = normalize(name)?;
    // SAFETY: referência usada só aqui.
    let s = unsafe { STATE.get() };
    s.modules[..s.count].iter().position(|m| m.name[..m.len] == name[..len])
}

fn register(base: *mut u8, name: &[u8]) -> Option<usize> {
    let (name, len) = normalize(name)?;
    // SAFETY: idem.
    let s = unsafe { STATE.get() };
    let slot = s.modules.get_mut(s.count)?;
    *slot = Module { base, name, len, tls: 0, started: false };
    s.count += 1;
    IMAGES[s.count - 1].store(base as u64, Ordering::Release);
    Some(s.count - 1)
}

/// Início de cada imagem, na ordem de carga. À parte de `STATE` porque o tratamento de
/// exceções a consulta sem trava. Imagens nunca são descarregadas.
static IMAGES: [AtomicU64; MAX_MODULES] = [const { AtomicU64::new(0) }; MAX_MODULES];

/// Imagem que contém `pc`.
pub fn image_of(pc: u64) -> Option<u64> {
    let bases = IMAGES.iter().map(|i| i.load(Ordering::Acquire)).take_while(|&b| b != 0);
    // SAFETY: cabeçalho validado pelo kernel; SizeOfImage fica 80 bytes depois do início
    // da assinatura.
    let size = |b: u64| unsafe { at::<u32>(b as *mut u8, at::<u32>(b as *mut u8, 0x3c) as usize + 80) };
    bases.into_iter().find(|&b| (b..b + u64::from(size(b))).contains(&pc))
}

/// Tabela de funções da imagem que contém `pc`, em ordem crescente.
pub fn function_table(pc: u64) -> Option<(u64, &'static [Function])> {
    let base = image_of(pc)?;
    // SAFETY: diretório da imagem, que nunca é descarregada.
    let table = unsafe {
        match directory(base as *mut u8, 3) {
            Some((rva, len)) => {
                core::slice::from_raw_parts((base as usize + rva) as *const Function, len / size_of::<Function>())
            }
            None => &[],
        }
    };
    Some((base, table))
}

fn module(i: usize) -> Module {
    // SAFETY: idem; devolve cópia.
    unsafe { STATE.get().modules[i] }
}

/// Carrega uma DLL e tudo de que ela depende, sem executar código dela.
fn load(name: &[u8]) -> Result<usize, u32> {
    if let Some(i) = find(name) {
        return Ok(i);
    }
    let (file, len) = normalize(name).ok_or(status::DLL_NOT_FOUND)?;
    let mut base = 0;
    // SAFETY: ponteiros locais válidos.
    let s = unsafe { FusaoMapImage(file.as_ptr(), len, &mut base) };
    if s != status::SUCCESS {
        return Err(s);
    }
    // Registrada antes de ligar, para que dependências circulares terminem.
    let i = register(base as *mut u8, name).ok_or(status::NO_MEMORY)?;
    // SAFETY: imagem recém-mapeada pelo kernel.
    unsafe { link(i)? };
    Ok(i)
}

/// Preenche a tabela de importações do módulo e prepara seus dados de thread.
unsafe fn link(i: usize) -> Result<(), u32> {
    let base = module(i).base;
    // SAFETY: estruturas do formato PE dentro da imagem.
    unsafe {
        if let Some((mut d, _)) = directory(base, 1) {
            while at::<u32>(base, d + 12) != 0 {
                let dll = base.add(at::<u32>(base, d + 12) as usize);
                let iat = at::<u32>(base, d + 16) as usize;
                let names = match at::<u32>(base, d) as usize {
                    0 => iat,
                    n => n,
                };
                let source = load(cstr(dll)).ok();
                let mut count = 0;
                while at::<u64>(base, names + count * 8) != 0 {
                    count += 1;
                }
                // A tabela costuma ficar em página somente leitura.
                unprotected(base.add(iat), count * 8, || {
                    for k in 0..count {
                        let want = at::<u64>(base, names + k * 8);
                        let (name, ordinal) = if want >> 63 != 0 {
                            (null_mut(), want as u16)
                        } else {
                            (base.add(want as u32 as usize + 2), 0)
                        };
                        let f = source.and_then(|m| export(m, cstr(name), ordinal, 0));
                        let f = f.unwrap_or_else(|| missing(dll, name));
                        base.add(iat + k * 8).cast::<usize>().write_unaligned(f);
                    }
                })?;
                d += 20;
            }
        }
        prepare_tls(i)?;
        let s = STATE.get();
        s.order[s.ordered] = i;
        s.ordered += 1;
        Ok(())
    }
}

/// Executa `f` com a faixa gravável e depois devolve a permissão anterior.
unsafe fn unprotected(p: *mut u8, len: usize, f: impl FnOnce()) -> Result<(), u32> {
    if len == 0 {
        return Ok(());
    }
    let (mut base, mut size, mut old) = (p as usize, len, 0);
    // SAFETY: variáveis locais; a faixa pertence à imagem.
    unsafe {
        let s = NtProtectVirtualMemory(CURRENT_PROCESS, &mut base, &mut size, mem::READWRITE, &mut old);
        if s != status::SUCCESS {
            return Err(s);
        }
        f();
        match NtProtectVirtualMemory(CURRENT_PROCESS, &mut base, &mut size, old, &mut old) {
            status::SUCCESS => Ok(()),
            s => Err(s),
        }
    }
}

/// Procura uma função exportada, por nome ou, se vazio, por número.
unsafe fn export(m: usize, name: &[u8], ordinal: u16, depth: u32) -> Option<usize> {
    let base = module(m).base;
    // SAFETY: estruturas do formato PE dentro da imagem.
    unsafe {
        let (dir, size) = directory(base, 0)?;
        let field = |o: usize| at::<u32>(base, dir + o) as usize;
        let (first, functions, names) = (field(16), field(20), field(24));
        let (function_table, name_table, ordinal_table) = (field(28), field(32), field(36));
        let index = if name.is_empty() {
            usize::from(ordinal).checked_sub(first)?
        } else {
            // Os nomes estão em ordem crescente.
            let (mut lo, mut hi) = (0, names);
            loop {
                if lo >= hi {
                    return None;
                }
                let mid = (lo + hi) / 2;
                match cstr(base.add(at::<u32>(base, name_table + mid * 4) as usize)).cmp(name) {
                    core::cmp::Ordering::Less => lo = mid + 1,
                    core::cmp::Ordering::Greater => hi = mid,
                    core::cmp::Ordering::Equal => break at::<u16>(base, ordinal_table + mid * 2) as usize,
                }
            }
        };
        if index >= functions {
            return None;
        }
        let rva = at::<u32>(base, function_table + index * 4) as usize;
        if rva == 0 {
            return None;
        }
        if !(dir..dir + size).contains(&rva) {
            return Some(base.add(rva) as usize);
        }
        // Encaminhamento: um texto "DLL.Função" no lugar do código.
        let target = cstr(base.add(rva));
        let dot = target.iter().position(|&c| c == b'.')?;
        let next = load(&target[..dot]).ok()?;
        if depth > 8 { None } else { export(next, &target[dot + 1..], 0, depth + 1) }
    }
}

/// Cria uma função que, se um dia for chamada, diz qual função falta e encerra. Assim
/// programas que importam mais do que usam funcionam.
unsafe fn missing(dll: *mut u8, name: *mut u8) -> usize {
    const SIZE: usize = 32;
    const PAGE: usize = 4096;
    // SAFETY: referência usada só aqui; a página é nossa.
    unsafe {
        let s = STATE.get();
        if s.thunks_left == 0 {
            let (mut base, mut len) = (0, PAGE);
            let kind = mem::RESERVE | mem::COMMIT;
            if NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut len, kind, mem::EXECUTE_READ) != 0 {
                return 0;
            }
            s.thunks = base as *mut u8;
            s.thunks_left = PAGE / SIZE;
        }
        let at = s.thunks;
        s.thunks = at.add(SIZE);
        s.thunks_left -= 1;
        let mut code = [0u8; SIZE];
        let parts =
            [([0x48, 0xb9], dll as usize), ([0x48, 0xba], name as usize), ([0x48, 0xb8], report as *const () as usize)];
        for (chunk, (op, v)) in code.chunks_mut(10).zip(parts) {
            chunk[..2].copy_from_slice(&op); // mov rcx / rdx / rax, valor
            chunk[2..].copy_from_slice(&v.to_le_bytes());
        }
        code[30..].copy_from_slice(&[0xff, 0xe0]); // jmp rax
        match unprotected(at, SIZE, || at.copy_from_nonoverlapping(code.as_ptr(), SIZE)) {
            Ok(()) => at as usize,
            Err(_) => 0,
        }
    }
}

unsafe extern "system" fn report(dll: *const u8, name: *const u8) -> ! {
    // SAFETY: textos dentro de imagens mapeadas.
    let (dll, name) = unsafe { (cstr(dll), cstr(name)) };
    let name = if name.is_empty() { b"(por numero)" } else { name };
    message(&[b"\r\nO programa usou uma funcao do Windows que ainda nao existe: ", dll, b"!", name, b"\r\n"]);
    // SAFETY: encerra o próprio processo.
    unsafe { NtTerminateProcess(CURRENT_PROCESS, status::ENTRYPOINT_NOT_FOUND) };
    apoio::fail_fast()
}

/// Cria uma cópia do modelo de dados locais do módulo.
unsafe fn copy_tls(i: usize) -> Result<*mut u8, u32> {
    // SAFETY: estruturas do formato PE dentro da imagem.
    unsafe {
        let m = module(i);
        let (start, end) = (at::<usize>(m.base, m.tls), at::<usize>(m.base, m.tls + 8));
        let zeros = at::<u32>(m.base, m.tls + 32) as usize;
        let len = end.checked_sub(start).ok_or(status::INVALID_IMAGE_FORMAT)?;
        let block = heap::RtlAllocateHeap(0, 8, len.saturating_add(zeros));
        if block.is_null() {
            return Err(status::NO_MEMORY);
        }
        block.copy_from_nonoverlapping(start as *const u8, len);
        Ok(block)
    }
}

/// Dados locais de todos os módulos para a thread atual, que já tem um bloco.
pub unsafe fn thread_tls() -> Result<(), u32> {
    // SAFETY: trava do carregador presa por quem chama.
    unsafe {
        let block = teb(teb_at::TLS_VECTOR) as *mut threads::Block;
        for i in 0..STATE.get().count {
            let m = module(i);
            if m.tls != 0 {
                let index = (at::<usize>(m.base, m.tls + 16) as *const u32).read();
                (*block).tls[index as usize] = copy_tls(i)?;
            }
        }
        Ok(())
    }
}

/// Dá ao módulo, se ele tiver dados locais, um índice e uma cópia para cada thread.
unsafe fn prepare_tls(i: usize) -> Result<(), u32> {
    // SAFETY: estruturas do formato PE dentro da imagem.
    unsafe {
        let base = module(i).base;
        let Some((dir, _)) = directory(base, 9) else { return Ok(()) };
        let s = STATE.get();
        let index = s.tls_count;
        s.modules[i].tls = dir;
        (at::<usize>(base, dir + 16) as *mut u32).write(index as u32);
        s.tls_count += 1;
        for b in threads::blocks() {
            (*b).tls[index] = copy_tls(i)?;
        }
        Ok(())
    }
}

/// Chama as funções de início ou fim do módulo.
unsafe fn notify(i: usize, reason: u32) {
    let m = module(i);
    // SAFETY: endereços dentro da imagem, já ajustados à base.
    unsafe {
        if m.tls != 0 {
            let mut list = at::<usize>(m.base, m.tls + 24) as *const Option<Entry>;
            while !list.is_null()
                && let Some(f) = list.read()
            {
                f(m.base.cast(), reason, null_mut());
                list = list.add(1);
            }
        }
        // O item 0 é o próprio programa, que não tem `DllMain`.
        let entry = entry_point(m.base);
        if i != 0 && entry != 0 {
            let f: Entry = core::mem::transmute(m.base.add(entry));
            f(m.base.cast(), reason, null_mut());
        }
    }
}

/// Avisa os módulos já iniciados de que uma thread começou ou vai terminar.
pub fn notify_thread(reason: u32) {
    // SAFETY: idem; trava presa por quem chama.
    unsafe {
        let n = STATE.get().ordered;
        for k in 0..n {
            let i = STATE.get().order[if reason == THREAD_ATTACH { k } else { n - 1 - k }];
            if module(i).started {
                notify(i, reason);
            }
        }
    }
}

/// Inicia os módulos ligados que ainda não foram iniciados.
fn start_modules() {
    // SAFETY: cada referência ao estado é usada só na própria linha.
    unsafe {
        for k in 0..STATE.get().ordered {
            let i = STATE.get().order[k];
            if !core::mem::replace(&mut STATE.get().modules[i].started, true) {
                notify(i, ATTACH);
            }
        }
    }
}

pub fn shutdown() {
    LOADER.acquire(); // e não solta mais: depois daqui nada começa
    threads::finish_fls();
    // SAFETY: idem. Desmarcar antes evita repetição se um aviso chamar `ExitProcess`.
    unsafe {
        for k in (0..STATE.get().ordered).rev() {
            let i = STATE.get().order[k];
            if core::mem::replace(&mut STATE.get().modules[i].started, false) {
                notify(i, DETACH);
            }
        }
    }
}

/// Primeira instrução de toda thread Windows. Na primeira de um processo, `start` é zero.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LdrInitializeThunk(start: usize, argument: usize) -> ! {
    // SAFETY: o kernel preparou TEB, PEB e a imagem.
    unsafe {
        if start != 0 {
            threads::run(start, argument);
        }
        // A primeira chamada faz o kernel anotar no TEB o número desta thread, de que as
        // travas dependem.
        NtYieldExecution();
        exceptions::start();
        let guard = LOADER.lock();
        let base = peb().add(peb_at::IMAGE_BASE).cast::<*mut u8>().read();
        peb().add(peb_at::HEAP).cast::<usize>().write(1);
        if threads::create_block().is_null() {
            NtTerminateProcess(CURRENT_PROCESS, status::NO_MEMORY);
        }
        register(base, b"programa.exe");
        register((&raw const __ImageBase).cast_mut(), b"ntdll.dll");
        if let Err(s) = link(0) {
            message(&[b"Nao foi possivel ligar o programa as DLLs.\r\n"]);
            NtTerminateProcess(CURRENT_PROCESS, s);
        }
        start_modules();
        drop(guard);
        let main: unsafe extern "system" fn(*mut u8) -> u32 = core::mem::transmute(base.add(entry_point(base)));
        RtlExitUserProcess(main(peb()))
    }
}

/// Interface simples para a `kernel32`. Base zero significa "não encontrado".
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoLoadDll(name: *const u8, len: usize, base: *mut usize) -> u32 {
    let _guard = LOADER.lock();
    // SAFETY: contrato entre as nossas DLLs.
    unsafe {
        match load(core::slice::from_raw_parts(name, len)) {
            Ok(i) => {
                start_modules();
                base.write(module(i).base as usize);
                status::SUCCESS
            }
            Err(s) => s,
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoFindDll(name: *const u8, len: usize) -> usize {
    let _guard = LOADER.lock();
    // SAFETY: idem.
    find(unsafe { core::slice::from_raw_parts(name, len) }).map_or(0, |i| module(i).base as usize)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoFindExport(base: usize, name: *const u8, len: usize, ordinal: u16) -> usize {
    let _guard = LOADER.lock();
    // SAFETY: idem.
    unsafe {
        let s = STATE.get();
        let m = s.modules[..s.count].iter().position(|m| m.base as usize == base);
        m.and_then(|m| export(m, core::slice::from_raw_parts(name, len), ordinal, 0)).unwrap_or(0)
    }
}
