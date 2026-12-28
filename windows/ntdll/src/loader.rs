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

pub const MAX_MODULES: usize = 256;
/// Tamanho máximo de um caminho, em UTF-8.
const MAX_NAME: usize = 260;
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
    /// Caminho completo, ou só o nome nas DLLs do sistema.
    path: Name,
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
    modules: [Module { base: null_mut(), path: Name::EMPTY, tls: 0, started: false }; MAX_MODULES],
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

/// Nome ou caminho de um módulo.
#[derive(Clone, Copy)]
struct Name {
    text: [u8; MAX_NAME],
    len: usize,
}
impl Name {
    const EMPTY: Self = Self { text: [0; MAX_NAME], len: 0 };
    fn new(parts: &[&[u8]]) -> Option<Self> {
        let mut n = Self::EMPTY;
        for p in parts {
            n.text.get_mut(n.len..n.len + p.len())?.copy_from_slice(p);
            n.len += p.len();
        }
        Some(n)
    }
    fn bytes(&self) -> &[u8] {
        &self.text[..self.len]
    }
}

fn is_slash(c: &u8) -> bool {
    matches!(c, b'\\' | b'/')
}
/// Separa a pasta (com a barra) do nome do arquivo.
fn split(path: &[u8]) -> (&[u8], &[u8]) {
    path.split_at(path.iter().rposition(is_slash).map_or(0, |i| i + 1))
}
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.eq_ignore_ascii_case(y) || is_slash(x) && is_slash(y))
}

/// DLL do sistema que atende por este nome, sem a pasta. Os nomes indiretos do Windows
/// (`api-ms-win-*`) e os das bibliotecas do Visual C++ são todos da `kernel32` e da
/// `msvcrt`.
fn system_name(file: &[u8]) -> Option<Name> {
    let starts = |p: &[u8]| file.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    // Programas também trazem a sua cópia, com um nome parecido, que não é a do sistema.
    let own_cxx: [&[u8]; 4] = [b"msvcp140.dll", b"msvcp140_1.dll", b"msvcp140_2.dll", b"msvcp140_atomic_wait.dll"];
    let file = if starts(b"api-ms-win-crt-")
        || starts(b"ucrtbase")
        || starts(b"vcruntime140")
        || own_cxx.iter().any(|n| same(n, file))
    {
        b"msvcrt.dll"
    } else if starts(b"api-ms-win-security-")
        || starts(b"api-ms-win-core-registry")
        || starts(b"api-ms-win-core-com-")
        || starts(b"api-ms-win-core-winrt-")
    {
        b"outras.dll"
    } else if starts(b"api-ms-win-") || starts(b"ext-ms-win-") || starts(b"kernelbase") || same(b"shlwapi.dll", file) {
        b"kernel32.dll"
    } else if starts(b"xinput") {
        // Todas as versões têm as mesmas funções.
        b"xinput1_4.dll"
    } else if OTHERS.iter().any(|o| same(o, file)) {
        b"outras.dll"
    } else if WINDOWS.iter().any(|o| same(o, file)) {
        b"janelas.dll"
    } else {
        file
    };
    Name::new(&[file])
}
/// Nomes atendidos pela `outras.dll`, que reúne o pouco que existe de cada uma.
const OTHERS: [&[u8]; 17] = [
    b"advapi32.dll",
    b"avrt.dll",
    b"bcrypt.dll",
    b"bcryptprimitives.dll",
    b"combase.dll",
    b"crypt32.dll",
    b"imm32.dll",
    b"ole32.dll",
    b"oleaut32.dll",
    b"powrprof.dll",
    b"propsys.dll",
    b"rpcrt4.dll",
    b"setupapi.dll",
    b"shell32.dll",
    b"userenv.dll",
    b"version.dll",
    b"winmm.dll",
];
/// Nomes atendidos pela `janelas.dll`.
const WINDOWS: [&[u8]; 9] = [
    b"comdlg32.dll",
    b"dwmapi.dll",
    b"gdi32.dll",
    b"msimg32.dll",
    b"opengl32.dll",
    b"shcore.dll",
    b"user32.dll",
    b"uxtheme.dll",
    b"winspool.drv",
];

/// A biblioteca padrão de C++ completa é a do disco, se ele a tiver; a `msvcrt.dll` só tem a
/// parte que não depende de entrada e saída nem de idioma.
fn full_cxx(name: &[u8]) -> Option<Name> {
    const FILES: [&[u8]; 3] = [b"msvcp140.dll", b"msvcp140_1.dll", b"msvcp140_2.dll"];
    let file = split(name).1;
    let file = Name::new(&[file, suffix(name)])?;
    FILES.iter().find(|f| same(f, file.bytes())).and_then(|f| Name::new(&[SYSTEM_FOLDER, f]))
}

/// Um módulo já carregado. Sem pasta, serve o de mesmo nome, venha de onde vier.
fn find(name: &[u8]) -> Option<usize> {
    if let Some(full) = full_cxx(name) {
        // SAFETY: referência usada só aqui.
        let s = unsafe { STATE.get() };
        if let Some(i) = s.modules[..s.count].iter().position(|m| same(m.path.bytes(), full.bytes())) {
            return Some(i);
        }
    }
    let with_suffix = Name::new(&[name, suffix(name)])?;
    let (folder, file) = split(with_suffix.bytes());
    let system = system_name(file)?;
    // SAFETY: referência usada só aqui.
    let s = unsafe { STATE.get() };
    let modules = &s.modules[..s.count];
    let known = |m: &Module| same(m.path.bytes(), system.bytes());
    modules.iter().position(known).or_else(|| {
        modules.iter().position(|m| {
            let p = m.path.bytes();
            if folder.is_empty() { same(split(p).1, file) } else { same(p, with_suffix.bytes()) }
        })
    })
}

/// O Windows completa com `.dll` os nomes sem ponto.
fn suffix(name: &[u8]) -> &'static [u8] {
    if split(name).1.contains(&b'.') { b"" } else { b".dll" }
}

fn register(base: *mut u8, path: Name) -> Option<usize> {
    // SAFETY: idem.
    let s = unsafe { STATE.get() };
    let slot = s.modules.get_mut(s.count)?;
    *slot = Module { base, path, tls: 0, started: false };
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

/// Pasta do programa, com a barra no fim. Vale depois que o módulo 0 foi registrado.
fn program_folder(path: &Name) -> &[u8] {
    split(path.bytes()).0
}

/// Pastas acrescentadas à busca por `SetDllDirectory` (a primeira) e `AddDllDirectory`.
const MAX_FOLDERS: usize = 32;
static FOLDERS: Global<[Name; MAX_FOLDERS]> = Global::new([Name::EMPTY; MAX_FOLDERS]);
/// Guarda uma pasta, com a barra no fim. A posição zero é trocada; com `u32::MAX`, a
/// escolhida é a primeira livre. Devolve a posição, ou `u32::MAX` se não houver.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoDllFolder(slot: u32, path: *const u8, len: usize) -> u32 {
    let _guard = LOADER.lock();
    // SAFETY: contrato entre as nossas DLLs; trava presa.
    unsafe {
        let folders = FOLDERS.get();
        let slot = match slot {
            u32::MAX => folders.iter().skip(1).position(|f| f.len == 0).map(|i| i + 1),
            s => Some(s as usize),
        };
        let name = Name::new(&[core::slice::from_raw_parts(path, len)]);
        match (slot.and_then(|i| Some((i, folders.get_mut(i)?))), name) {
            (Some((i, f)), Some(name)) => {
                *f = name;
                i as u32
            }
            _ => u32::MAX,
        }
    }
}

/// Mapeia o arquivo que tem o nome formado por estas partes.
fn map_file(parts: &[&[u8]]) -> Result<(*mut u8, Name), u32> {
    let path = Name::new(parts).ok_or(status::DLL_NOT_FOUND)?;
    let mut base = 0;
    // SAFETY: ponteiros locais válidos.
    match unsafe { FusaoMapImage(path.text.as_ptr(), path.len, &mut base) } {
        status::SUCCESS => Ok((base as *mut u8, path)),
        s => Err(s),
    }
}

/// Pasta das DLLs do sistema que são arquivos comuns do disco.
const SYSTEM_FOLDER: &[u8] = b"C:\\windows\\system32\\";

/// Mapeia a DLL do primeiro lugar em que ela existir: o próprio sistema, a pasta de quem
/// a pediu, a do programa, as que ele acrescentou e a do sistema no disco. A pasta atual não
/// entra, para que um arquivo deixado ali não passe por DLL do sistema.
fn map(name: &[u8], from: &[u8]) -> Result<(*mut u8, Name), u32> {
    let (folder, file) = split(name);
    let end = suffix(name);
    let system = system_name(file).ok_or(status::DLL_NOT_FOUND)?;
    let program = module(0).path;
    let mut result = map_file(&[system.bytes(), end]);
    let folders: &[&[u8]] = if folder.is_empty() { &[from, program_folder(&program)] } else { &[folder] };
    // SAFETY: trava do carregador presa por quem chama.
    let extra = unsafe { FOLDERS.get() }.iter().map(|f| f.bytes()).filter(|f| folder.is_empty() && !f.is_empty());
    let last = folder.is_empty().then_some(SYSTEM_FOLDER);
    for f in folders.iter().copied().chain(extra).chain(last) {
        if result.as_ref().err() == Some(&status::DLL_NOT_FOUND) {
            result = map_file(&[f, file, end]);
        }
    }
    result
}

/// Carrega uma DLL e tudo de que ela depende, sem executar código dela. `from` é a pasta
/// de quem a pediu.
fn load(name: &[u8], from: &[u8]) -> Result<usize, u32> {
    let known = find(name);
    let full = full_cxx(name).filter(|f| known.is_none_or(|i| !same(module(i).path.bytes(), f.bytes())));
    let (base, path) = match (full.and_then(|f| map_file(&[f.bytes()]).ok()), known) {
        (Some(found), _) => found,
        (None, Some(i)) => return Ok(i),
        (None, None) => map(name, from)?,
    };
    // Registrada antes de ligar, para que dependências circulares terminem.
    let i = register(base, path).ok_or(status::NO_MEMORY)?;
    // SAFETY: imagem recém-mapeada pelo kernel.
    unsafe { link(i)? };
    Ok(i)
}

/// Preenche a tabela de importações do módulo e prepara seus dados de thread.
unsafe fn link(i: usize) -> Result<(), u32> {
    let Module { base, path, .. } = module(i);
    let folder = split(path.bytes()).0;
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
                let source = load(cstr(dll), folder).ok();
                let mut count = 0;
                while at::<u64>(base, names + count * 8) != 0 {
                    count += 1;
                }
                // A tabela costuma ficar em página somente leitura.
                unprotected(base.add(iat), count * 8, || {
                    for k in 0..count {
                        let want = at::<u64>(base, names + k * 8);
                        let (name, ordinal) = if want >> 63 != 0 {
                            (core::ptr::without_provenance_mut(usize::from(want as u16)), want as u16)
                        } else {
                            (base.add(want as u32 as usize + 2), 0)
                        };
                        let f = source.and_then(|m| match ordinal {
                            0 => export(m, cstr(name), 0, 0).or_else(|| elsewhere(cstr(dll), cstr(name))),
                            n => by_number(m, n),
                        });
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

/// Funções que os programas pedem por número. Nas DLLs do sistema, os números que o
/// vinculador escolheu não são os do Windows, e só estes valem.
const NUMBERED: [(&[u8], &[(u16, &[u8])]); 2] = [
    (
        b"outras.dll",
        &[
            (2, b"SysAllocString"),
            (4, b"SysAllocStringLen"),
            (6, b"SysFreeString"),
            (7, b"SysStringLen"),
            (8, b"VariantInit"),
            (9, b"VariantClear"),
            (10, b"VariantCopy"),
            (149, b"SysStringByteLen"),
            (150, b"SysAllocStringByteLen"),
            (200, b"GetErrorInfo"),
            (201, b"SetErrorInfo"),
            (313, b"VarBstrCat"),
        ],
    ),
    (
        b"ws2_32.dll",
        &[
            (1, b"accept"),
            (2, b"bind"),
            (3, b"closesocket"),
            (4, b"connect"),
            (5, b"getpeername"),
            (6, b"getsockname"),
            (7, b"getsockopt"),
            (8, b"htonl"),
            (9, b"htons"),
            (10, b"ioctlsocket"),
            (11, b"inet_addr"),
            (12, b"inet_ntoa"),
            (13, b"listen"),
            (14, b"ntohl"),
            (15, b"ntohs"),
            (16, b"recv"),
            (17, b"recvfrom"),
            (18, b"select"),
            (19, b"send"),
            (20, b"sendto"),
            (21, b"setsockopt"),
            (22, b"shutdown"),
            (23, b"socket"),
            (51, b"gethostbyaddr"),
            (52, b"gethostbyname"),
            (53, b"getprotobyname"),
            (54, b"getprotobynumber"),
            (55, b"getservbyname"),
            (56, b"getservbyport"),
            (57, b"gethostname"),
            (101, b"WSAAsyncSelect"),
            (111, b"WSAGetLastError"),
            (112, b"WSASetLastError"),
            (115, b"WSAStartup"),
            (116, b"WSACleanup"),
            (151, b"__WSAFDIsSet"),
        ],
    ),
];
fn by_number(m: usize, number: u16) -> Option<usize> {
    let path = module(m).path;
    let path = path.bytes();
    // As nossas, sem uma lista, não têm nenhuma função pedida por número.
    const OURS: [&[u8]; 7] =
        [b"janelas.dll", b"kernel32.dll", b"msvcrt.dll", b"ntdll.dll", b"outras.dll", b"vulkan-1.dll", b"ws2_32.dll"];
    if !OURS.iter().any(|o| same(o, path)) {
        // SAFETY: módulo carregado.
        return unsafe { export(m, b"", number, 0) };
    }
    let list = NUMBERED.iter().find(|n| same(n.0, path))?.1;
    let name = list.iter().find(|n| n.0 == number)?.1;
    // SAFETY: idem.
    unsafe { export(m, name, 0, 0) }
}

/// A `shcore` repete funções de várias DLLs, que aqui ficam em arquivos diferentes.
fn elsewhere(dll: &[u8], name: &[u8]) -> Option<usize> {
    if !same(dll, b"shcore.dll") {
        return None;
    }
    // SAFETY: módulos do sistema.
    [&b"kernel32.dll"[..], b"shell32.dll"].iter().find_map(|m| unsafe { export(load(m, b"").ok()?, name, 0, 0) })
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
        let next = load(&target[..dot], split(module(m).path.bytes()).0).ok()?;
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
    let mut digits = *b"numero 00000";
    let number = name.addr();
    let (dll, name) = if number < 0x1_0000 {
        for (i, d) in digits[7..].iter_mut().rev().enumerate() {
            *d += (number / 10usize.pow(i as u32) % 10) as u8;
        }
        (unsafe { cstr(dll) }, &digits[..])
    } else {
        unsafe { (cstr(dll), cstr(name)) }
    };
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
        // Só uma DLL tem `DllMain`. O item 0 é o próprio programa, e outro programa também
        // pode ser carregado, por exemplo para ler seus recursos.
        const IS_DLL: u16 = 0x2000;
        let entry = entry_point(m.base);
        let kind = at::<u16>(m.base, at::<u32>(m.base, 0x3c) as usize + 22);
        if i != 0 && entry != 0 && kind & IS_DLL != 0 {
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

/// Caminho do programa, tirado dos parâmetros do processo.
fn program_path() -> Name {
    let mut path = Name::EMPTY;
    // SAFETY: campos preenchidos pelo kernel.
    let wide = unsafe {
        let p = peb().add(peb_at::PARAMETERS).cast::<*const u8>().read();
        apoio::wstr(p.add(ntabi::params::IMAGE_PATH + 8).cast::<*const u16>().read())
    };
    for c in char::decode_utf16(wide.iter().copied()) {
        let mut b = [0; 4];
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut b).as_bytes();
        let Some(to) = path.text.get_mut(path.len..path.len + c.len()) else { break };
        to.copy_from_slice(c);
        path.len += c.len();
    }
    path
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
        register(base, program_path());
        register((&raw const __ImageBase).cast_mut(), Name::new(&[b"ntdll.dll"]).unwrap_or(Name::EMPTY));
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
        match load(core::slice::from_raw_parts(name, len), b"") {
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
        let f = m.and_then(|m| match len {
            0 => by_number(m, ordinal),
            _ => export(m, core::slice::from_raw_parts(name, len), 0, 0),
        });
        f.unwrap_or(0)
    }
}

/// Caminho do módulo que contém `at`, copiado para `out`; devolve o tamanho, ou zero se
/// não houver. Em `base`, onde ele começa.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FusaoModuleOf(at: usize, base: *mut usize, out: *mut u8, cap: usize) -> usize {
    let _guard = LOADER.lock();
    let Some(image) = image_of(at as u64) else { return 0 };
    // SAFETY: contrato entre as nossas DLLs: `out` tem `cap` bytes.
    unsafe {
        base.write(image as usize);
        let s = STATE.get();
        let Some(m) = s.modules[..s.count].iter().find(|m| m.base as u64 == image) else { return 0 };
        let path = m.path.bytes();
        let system: &[u8] = if path.contains(&b'\\') { b"" } else { b"C:\\Windows\\System32\\" };
        let n = system.len() + path.len();
        if n > cap {
            return 0;
        }
        out.copy_from_nonoverlapping(system.as_ptr(), system.len());
        out.add(system.len()).copy_from_nonoverlapping(path.as_ptr(), path.len());
        n
    }
}
