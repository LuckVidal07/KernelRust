//! Processos: criar, abrir, esperar e agrupar.
//!
//! Só há um console: as opções que pedem outro, ou nenhum, são aceitas e o programa novo
//! usa o mesmo.

use crate::*;
use alloc::vec::Vec;
use apoio::wstr;
use core::ptr::null;
use ntabi::{NewProcess, new_process};

const SLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;
const QUOTE: u16 = b'"' as u16;

/// Campos usados de STARTUPINFO, que tem 104 bytes, e do ponteiro que vem depois.
mod startup {
    pub const SIZE: usize = 104;
    pub const FLAGS: usize = 60;
    pub const STREAMS: usize = 80;
    pub const USE_STREAMS: u32 = 0x100;
}

fn u16s(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// O caminho completo, se for um arquivo.
fn existing(p: &[u16]) -> Option<Vec<u16>> {
    let p = file::full(p).ok()?;
    let z = [&p[..], &[0]].concat();
    // SAFETY: texto terminado em zero.
    let attributes = unsafe { file::GetFileAttributesW(z.as_ptr()) };
    (attributes != u32::MAX && attributes & 0x10 == 0).then_some(p)
}

/// Programa de uma linha de comando sem nome à parte: na pasta do programa atual, na pasta
/// atual, na do sistema e nas de PATH. Um programa Linux não precisa de extensão.
pub fn locate(name: &[u16]) -> Option<Vec<u16>> {
    let slash = |c: &u16| *c == SLASH || *c == u16::from(b'/');
    let last = &name[name.iter().rposition(slash).map_or(0, |i| i + 1)..];
    if last.is_empty() {
        return None;
    }
    let with_exe = [name, &u16s(".exe")].concat();
    let forms = if last.contains(&DOT) { [name, &with_exe] } else { [&with_exe[..], name] };
    if name.iter().any(slash) || name.get(1) == Some(&u16::from(b':')) {
        return forms.into_iter().find_map(existing);
    }
    // SAFETY: texto dos parâmetros do processo.
    let program = unsafe { wstr(parameter_text(params::IMAGE_PATH)) };
    let mut folders = program[..program.iter().rposition(slash).unwrap_or(0)].to_vec();
    folders.extend(u16s(r";.;C:\Windows\System32;"));
    folders.extend(text::variable(&u16s("PATH")).unwrap_or_default());
    folders.extend(u16s(r";C:\bin"));
    let folders: Vec<_> = folders.split(|&c| c == u16::from(b';')).filter(|f| !f.is_empty()).collect();
    // Aspas em volta de uma pasta de PATH não fazem parte dela.
    let clean = |f: &[u16]| f.iter().copied().filter(|&c| c != QUOTE).collect::<Vec<u16>>();
    forms.into_iter().find_map(|n| folders.iter().find_map(|f| existing(&[&clean(f)[..], &[SLASH], n].concat())))
}

/// Primeiro item da linha: entre aspas, ou até um espaço. Sem aspas, o nome pode ter
/// espaços, e vale o primeiro trecho que existir.
fn first(line: &[u16]) -> Option<Vec<u16>> {
    let blank = |c: &u16| *c == 32 || *c == 9;
    if line.first() == Some(&QUOTE) {
        let end = line[1..].iter().position(|&c| c == QUOTE).map_or(line.len(), |i| i + 1);
        return locate(&line[1..end]);
    }
    let ends = line.iter().enumerate().filter(|(_, c)| blank(c)).map(|(i, _)| i).chain([line.len()]);
    ends.into_iter().filter(|&e| e > 0 && !blank(&line[e - 1])).find_map(|e| locate(&line[..e]))
}

fn is_script(path: &[u16]) -> bool {
    let end = path.len().saturating_sub(4);
    let tail: Vec<u16> = path[end..].iter().map(|&c| locale::upper(c)).collect();
    tail == u16s(".BAT") || tail == u16s(".CMD")
}

struct Request<'a> {
    name: Option<&'a [u16]>,
    line: Option<&'a [u16]>,
    /// Herança dos handles do processo e da thread.
    inheritable: [bool; 2],
    inherit: bool,
    flags: u32,
    environment: Option<Vec<u16>>,
    folder: Option<&'a [u16]>,
    startup: *const u8,
}

const SUSPENDED: u32 = 4;
const UNICODE_ENVIRONMENT: u32 = 0x400;
const EXTENDED: u32 = 0x8_0000;
const BREAKAWAY: u32 = 0x100_0000;

/// Cria o processo e preenche PROCESS_INFORMATION.
unsafe fn start(r: Request, out: *mut u64) -> Result<(), u32> {
    let image = match (r.name, r.line) {
        (Some(name), _) => existing(name).ok_or(error::FILE_NOT_FOUND)?,
        (None, Some(line)) if !line.is_empty() => first(line).ok_or(error::FILE_NOT_FOUND)?,
        _ => return Err(error::INVALID_PARAMETER),
    };
    let line = r.line.or(r.name).unwrap_or_default().to_vec();
    let (mut image, line) = if is_script(&image) {
        let shell = text::variable(&u16s("ComSpec")).and_then(|s| existing(&s));
        let shell = shell.or_else(|| locate(&u16s("cmd.exe"))).ok_or(error::FILE_NOT_FOUND)?;
        let line = [&[QUOTE][..], &shell, &u16s("\" /c \""), &line, &[QUOTE]].concat();
        (shell, line)
    } else {
        (image, line)
    };
    if image.starts_with(&u16s(r"\\?\")) {
        image.drain(..4);
    }
    let mut folder = file::full(r.folder.unwrap_or(&[DOT]))?;
    if folder.starts_with(&u16s(r"\\?\")) {
        folder.drain(..4);
    }
    if folder.last() != Some(&SLASH) {
        folder.push(SLASH);
    }
    let z = [&folder[..], &[0]].concat();
    // SAFETY: texto terminado em zero.
    let attributes = unsafe { file::GetFileAttributesW(z.as_ptr()) };
    if attributes == u32::MAX || attributes & 0x10 == 0 {
        return Err(error::DIRECTORY);
    }
    let environment = r.environment.unwrap_or_else(text::block);

    let mut flags = 0;
    for (on, flag) in [
        (r.inherit, new_process::INHERIT),
        (r.flags & SUSPENDED != 0, new_process::SUSPENDED),
        (r.inheritable[0], new_process::PROCESS_INHERITABLE),
        (r.inheritable[1], new_process::THREAD_INHERITABLE),
        (r.flags & BREAKAWAY != 0, new_process::BREAKAWAY),
    ] {
        flags |= if on { flag } else { 0 };
    }
    let own = [params::STDIN, params::STDOUT, params::STDERR];
    // SAFETY: campos dos parâmetros do processo; `startup` segue o contrato da função.
    let mut streams = own.map(|o| unsafe { parameter::<u64>(o).read() });
    let (mut list, mut jobs) = ([0; 2], &[][..]);
    // SAFETY: idem.
    unsafe {
        if r.startup.add(startup::FLAGS).cast::<u32>().read() & startup::USE_STREAMS != 0 {
            streams = r.startup.add(startup::STREAMS).cast::<[u64; 3]>().read();
            flags |= new_process::STREAMS;
        }
        if r.flags & EXTENDED != 0 {
            let attributes = r.startup.add(startup::SIZE).cast::<*const List>().read();
            for a in attributes.as_ref().map_or(&[][..], |l| l.used()) {
                match a[0] {
                    HANDLE_LIST => list = [a[1] as u64, a[2] as u64 / 8],
                    JOB_LIST => jobs = core::slice::from_raw_parts(a[1] as *const u64, a[2] / 8),
                    _ => {}
                }
            }
        }
    }
    let text = |t: &[u16]| [t.as_ptr().addr() as u64, t.len() as u64];
    let new = NewProcess {
        image: text(&image),
        line: text(&line),
        environment: text(&environment),
        folder: text(&folder),
        streams,
        list,
        flags,
    };
    let mut made = [0; 3];
    // SAFETY: textos locais, válidos durante a chamada; `out` segue o contrato da função.
    unsafe {
        match nt::FusaoCreateProcess(&mut made, &new) {
            0 => {}
            s => return Err(io::code(s)),
        }
        for &job in jobs {
            let s = nt::FusaoAssignJob(job, made[0], 0);
            if s != 0 {
                nt::NtTerminateProcess(made[0], 1);
                nt::NtClose(made[0]);
                nt::NtClose(made[1]);
                return Err(io::code(s));
            }
        }
        out.cast::<[u64; 3]>().write(made);
    }
    Ok(())
}

/// Bloco de variáveis: textos terminados em zero até um vazio.
unsafe fn environment(p: *const u8, wide: bool) -> Option<Vec<u16>> {
    if p.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut at = p;
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        loop {
            let (entry, size) = if wide {
                let e = wstr(at.cast());
                (e.to_vec(), (e.len() + 1) * 2)
            } else {
                let mut e = file::widen(at);
                e.pop();
                (e, apoio::cstr(at).len() + 1)
            };
            if entry.is_empty() {
                break;
            }
            out.extend(entry);
            out.push(0);
            at = at.add(size);
        }
    }
    out.push(0);
    Some(out)
}

unsafe fn text_of<'a>(p: *const u16) -> Option<&'a [u16]> {
    // SAFETY: contrato das funções que chamam esta.
    (!p.is_null()).then(|| unsafe { wstr(p) })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateProcessW(
    name: *const u16,
    line: *const u16,
    process: usize,
    thread: usize,
    inherit: i32,
    flags: u32,
    variables: *const u8,
    folder: *const u16,
    startup: *const u8,
    out: *mut u64,
) -> i32 {
    // SAFETY: contrato da função.
    file::finish(unsafe {
        let request = Request {
            name: text_of(name),
            line: text_of(line),
            inheritable: [io::inherits(process), io::inherits(thread)],
            inherit: inherit != 0,
            flags,
            environment: environment(variables, flags & UNICODE_ENVIRONMENT != 0),
            folder: text_of(folder),
            startup,
        };
        start(request, out)
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateProcessA(
    name: *const u8,
    line: *const u8,
    process: usize,
    thread: usize,
    inherit: i32,
    flags: u32,
    variables: *const u8,
    folder: *const u8,
    startup: *const u8,
    out: *mut u64,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        let [name, line, folder] = [name, line, folder].map(|p| sync::optional(p));
        let p = |t: &Option<Vec<u16>>| t.as_ref().map_or(null(), |t| t.as_ptr());
        CreateProcessW(p(&name), p(&line), process, thread, inherit, flags, variables, p(&folder), startup, out)
    }
}
/// Devolve mais de 31 se deu certo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WinExec(line: *const u8, _show: u32) -> u32 {
    let (mut startup, mut out) = ([0u64; startup::SIZE / 8], [0u64; 3]);
    startup[0] = startup::SIZE as u64;
    // SAFETY: idem, com estruturas locais.
    unsafe {
        let at = startup.as_ptr().cast();
        if CreateProcessA(null(), line, 0, 0, 0, 0, null(), null(), at, out.as_mut_ptr()) == 0 {
            return GetLastError().min(31);
        }
        nt::NtClose(out[0]);
        nt::NtClose(out[1]);
    }
    33
}

/// STARTUPINFO tem o mesmo tamanho nas versões A e W. Os handles são os de agora.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStartupInfoW(out: *mut u8) {
    // SAFETY: contrato da função.
    unsafe {
        out.write_bytes(0, startup::SIZE);
        out.cast::<u32>().write(startup::SIZE as u32);
        for (i, o) in [params::STDIN, params::STDOUT, params::STDERR].into_iter().enumerate() {
            out.add(startup::STREAMS + i * 8).cast::<u64>().write(parameter::<u64>(o).read());
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStartupInfoA(out: *mut u8) {
    // SAFETY: idem.
    unsafe { GetStartupInfoW(out) }
}

// ---- atributos extras de `CreateProcess` ----

const HANDLE_LIST: usize = 0x2_0002;
const JOB_LIST: usize = 0x2_000d;
const MITIGATION: usize = 0x2_0007;

/// PROC_THREAD_ATTRIBUTE_LIST, cujo conteúdo é nosso: quantos cabem, quantos há, e cada um
/// com tipo, endereço e tamanho.
#[repr(C)]
pub struct List {
    cap: usize,
    len: usize,
    items: [[usize; 3]; 0],
}
impl List {
    unsafe fn used(&self) -> &[[usize; 3]] {
        // SAFETY: a lista tem espaço para `cap` itens, e `len <= cap`.
        unsafe { core::slice::from_raw_parts(self.items.as_ptr(), self.len) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitializeProcThreadAttributeList(
    list: *mut List,
    count: u32,
    _flags: u32,
    size: *mut usize,
) -> i32 {
    let need = size_of::<List>() + count as usize * 24;
    // SAFETY: contrato da função.
    unsafe {
        if list.is_null() || size.read() < need {
            size.write(need);
            return fail(error::INSUFFICIENT_BUFFER);
        }
        (*list).cap = count as usize;
        (*list).len = 0;
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UpdateProcThreadAttribute(
    list: *mut List,
    _flags: u32,
    attribute: usize,
    value: usize,
    size: usize,
    _old: usize,
    _done: usize,
) -> i32 {
    // As proteções extras pedidas em MITIGATION não mudam nada aqui.
    if !matches!(attribute, HANDLE_LIST | JOB_LIST | MITIGATION) {
        return fail(error::NOT_SUPPORTED);
    }
    // SAFETY: contrato da função: a lista foi iniciada.
    unsafe {
        let l = &mut *list;
        if l.len >= l.cap {
            return fail(error::INSUFFICIENT_BUFFER);
        }
        l.items.as_mut_ptr().add(l.len).write([attribute, value, size]);
        l.len += 1;
    }
    TRUE
}
#[unsafe(no_mangle)]
pub extern "system" fn DeleteProcThreadAttributeList(_list: usize) {}

// ---- outros processos ----

#[unsafe(no_mangle)]
pub extern "system" fn TerminateProcess(process: u64, code: u32) -> i32 {
    if process == 0 {
        return fail(error::INVALID_HANDLE);
    }
    // SAFETY: o kernel confere o processo.
    check(unsafe { nt::NtTerminateProcess(process, code) })
}
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcess(_access: u32, inherit: i32, id: u32) -> u64 {
    let mut h = 0;
    // SAFETY: variável local.
    if check(unsafe { nt::FusaoOpenProcess(&mut h, id, (inherit != 0).into()) }) != 0 { h } else { 0 }
}
/// Código de saída, número e número de quem o criou.
fn about(h: u64) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    // SAFETY: variável local.
    (check(unsafe { nt::FusaoQueryProcess(h, &mut out) }) != 0).then_some(out)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetExitCodeProcess(h: u64, out: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    about(h).map_or(FALSE, |a| unsafe {
        out.write(a[0]);
        TRUE
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessId(h: u64) -> u32 {
    about(h).map_or(0, |a| a[1])
}

// ---- grupos ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateJobObjectW(security: usize, name: *const u16) -> u64 {
    // SAFETY: contrato da função.
    unsafe { sync::create(security, name, |h, o| nt::FusaoCreateJob(h, o)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateJobObjectA(security: usize, name: *const u8) -> u64 {
    // SAFETY: idem.
    unsafe { CreateJobObjectW(security, sync::optional(name).as_ref().map_or(null(), |n| n.as_ptr())) }
}
#[unsafe(no_mangle)]
pub extern "system" fn AssignProcessToJobObject(job: u64, process: u64) -> i32 {
    // SAFETY: só valores.
    check(unsafe { nt::FusaoAssignJob(job, process, 0) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn IsProcessInJob(process: u64, job: u64, out: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let s = nt::FusaoAssignJob(job, process, 1);
        out.write((s == 0).into());
        if s == status::OBJECT_NAME_NOT_FOUND { TRUE } else { check(s) }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetInformationJobObject(job: u64, class: u32, data: *const u8, len: u32) -> i32 {
    // SAFETY: o kernel confere os endereços.
    check(unsafe { nt::FusaoSetJob(job, class, data, len) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryInformationJobObject(
    job: u64,
    class: u32,
    out: *mut u8,
    len: u32,
    done: *mut u32,
) -> i32 {
    // SAFETY: idem.
    check(unsafe { nt::FusaoQueryJob(job, class, out, len, done) })
}
#[unsafe(no_mangle)]
pub extern "system" fn TerminateJobObject(job: u64, code: u32) -> i32 {
    // SAFETY: só valores.
    check(unsafe { nt::NtTerminateJobObject(job, code) })
}
