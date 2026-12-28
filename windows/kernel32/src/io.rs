//! Leitura e escrita, inclusive as que terminam depois (`OVERLAPPED`), e portas de
//! conclusão. Um `OVERLAPPED` começa pelo bloco de resultado que o kernel preenche.

use crate::sync::alerted;
use crate::*;
use apoio::lock::Deadline;
use core::ptr::{null, null_mut};
use ntabi::info;

const IO_INCOMPLETE: u32 = 996;
const WAIT_TIMEOUT: u32 = 258;
const FOREVER: u32 = u32::MAX;

/// Código do Windows para um NTSTATUS.
pub fn code(s: u32) -> u32 {
    // SAFETY: função pura.
    unsafe { nt::RtlNtStatusToDosError(s) }
}

/// Faz uma operação e espera o fim dela, mesmo que o handle permita não esperar. Devolve o
/// código e quantos bytes andaram.
fn whole(go: impl FnOnce(*mut [u64; 2]) -> u32) -> (u32, u32) {
    let mut io = [0u64; 2];
    let at = &raw mut io;
    let mut s = go(at);
    if s == status::PENDING {
        // SAFETY: o bloco só pode sair daqui depois que o kernel terminar com ele.
        unsafe {
            nt::FusaoWaitIo(at.addr(), null());
            s = at.cast::<u32>().read_volatile();
        }
    }
    // SAFETY: bloco local, que o kernel já preencheu.
    (s, unsafe { at.cast::<u64>().add(1).read_volatile() } as u32)
}

/// Escreve bytes, que o console interpreta como UTF-8. `at` nulo usa a posição atual.
pub fn write(h: u64, buf: *const u8, len: u32, at: *const i64) -> (u32, u32) {
    // SAFETY: o kernel confere os endereços.
    whole(|io| unsafe { nt::NtWriteFile(h, 0, 0, 0, io, buf, len, at, null()) })
}
pub fn read(h: u64, buf: *mut u8, len: u32, at: *const i64) -> (u32, u32) {
    // SAFETY: idem.
    whole(|io| unsafe { nt::NtReadFile(h, 0, 0, 0, io, buf, len, at, null()) })
}

pub unsafe fn finish((s, n): (u32, u32), done: *mut u32) -> i32 {
    if !done.is_null() {
        // SAFETY: contrato das funções que chamam esta.
        unsafe { done.write(n) };
    }
    check(s)
}

/// Campos de `OVERLAPPED` que uma operação usa: posição, evento e contexto para a porta.
unsafe fn request(over: *mut u64) -> (i64, u64, u64) {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let event = over.add(3).read();
        // O bit mais baixo do evento dispensa o aviso à porta.
        let context = if event & 1 == 0 { over.addr() as u64 } else { 0 };
        (over.add(2).read() as i64, event & !1, context)
    }
}

/// Uma operação com `OVERLAPPED`: pode voltar antes de terminar.
unsafe fn begin(over: *mut u64, done: *mut u32, go: impl FnOnce(u64, u64, *mut [u64; 2], *const i64) -> u32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let (at, event, context) = request(over);
        over.write(status::PENDING.into());
        over.add(1).write(0);
        let s = go(event, context, over.cast(), &at);
        // Como no Windows, um erro na hora não passa pelo bloco, que continua em andamento.
        let n = if s == status::PENDING { 0 } else { over.add(1).read() };
        finish((s, n as u32), done)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteFile(h: u64, buf: *const u8, len: u32, done: *mut u32, over: *mut u64) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        if over.is_null() {
            return finish(write(h, buf, len, null()), done);
        }
        begin(over, done, |event, context, io, at| nt::NtWriteFile(h, event, 0, context, io, buf, len, at, null()))
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadFile(h: u64, buf: *mut u8, len: u32, done: *mut u32, over: *mut u64) -> i32 {
    // SAFETY: idem.
    unsafe {
        if over.is_null() {
            let r = read(h, buf, len, null());
            // Fim do arquivo é sucesso com zero bytes.
            return finish(if r.0 == status::END_OF_FILE { (0, 0) } else { r }, done);
        }
        begin(over, done, |event, context, io, at| nt::NtReadFile(h, event, 0, context, io, buf, len, at, null()))
    }
}

type Completion = unsafe extern "system" fn(u32, u32, *mut u64);

/// Rotina que o kernel guarda para `ReadFileEx`: chama a do programa.
unsafe extern "system" fn completed(f: Completion, over: *mut u64, _: usize) {
    // SAFETY: o programa mantém `OVERLAPPED` até aqui.
    unsafe { f(code(over.read() as u32), over.add(1).read() as u32, over) }
}

unsafe fn begin_routine(over: *mut u64, go: impl FnOnce(usize, *mut [u64; 2], *const i64) -> u32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let at = over.add(2).read() as i64;
        over.write(status::PENDING.into());
        let s = go(completed as *const () as usize, over.cast(), &at);
        // Pronta ou não, quem avisa é a rotina.
        let s = if s == status::PENDING || s == status::BUFFER_OVERFLOW { 0 } else { s };
        SetLastError(0);
        check(s)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadFileEx(h: u64, buf: *mut u8, len: u32, over: *mut u64, f: usize) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        begin_routine(over, |routine, io, at| {
            nt::NtReadFile(h, 0, routine as u64, f as u64, io, buf, len, at, null())
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteFileEx(h: u64, buf: *const u8, len: u32, over: *mut u64, f: usize) -> i32 {
    // SAFETY: idem.
    unsafe {
        begin_routine(over, |routine, io, at| {
            nt::NtWriteFile(h, 0, routine as u64, f as u64, io, buf, len, at, null())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOverlappedResultEx(
    h: u64,
    over: *mut u64,
    bytes: *mut u32,
    ms: u32,
    alertable: i32,
) -> i32 {
    let state = over.cast::<u32>();
    let deadline = Deadline::new(ms);
    // SAFETY: contrato da função.
    unsafe {
        if state.read_volatile() == status::PENDING {
            let s = if alertable != 0 {
                // Só uma espera por objeto aceita ser interrompida.
                let event = over.add(3).read() & !1;
                let s = nt::NtWaitForSingleObject(if event == 0 { h } else { event }, 1, deadline.ptr(ms));
                if alerted(s) == status::USER_APC {
                    SetLastError(status::USER_APC);
                    return FALSE;
                }
                s
            } else {
                nt::FusaoWaitIo(over.addr(), deadline.ptr(ms))
            };
            if s == status::TIMEOUT {
                return fail(if ms == 0 { IO_INCOMPLETE } else { WAIT_TIMEOUT });
            }
            if s >> 30 == 3 {
                return check(s);
            }
        }
        bytes.write(over.add(1).read_volatile() as u32);
        // Sem nada em andamento, um bloco intocado vale como sucesso.
        match state.read_volatile() {
            status::PENDING => TRUE,
            s => check(s),
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetOverlappedResult(h: u64, over: *mut u64, bytes: *mut u32, wait: i32) -> i32 {
    // SAFETY: idem.
    unsafe { GetOverlappedResultEx(h, over, bytes, if wait != 0 { FOREVER } else { 0 }, 0) }
}

#[unsafe(no_mangle)]
pub extern "system" fn CancelIoEx(h: u64, over: usize) -> i32 {
    const NOT_FOUND: u32 = 1168;
    // SAFETY: o endereço só é comparado.
    match unsafe { nt::FusaoCancelIo(h, over, 0) } {
        status::OBJECT_NAME_NOT_FOUND => fail(NOT_FOUND),
        s => check(s),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn CancelIo(h: u64) -> i32 {
    // SAFETY: idem.
    check(unsafe { nt::FusaoCancelIo(h, 0, 1) })
}

// ---- portas de conclusão ----

/// OVERLAPPED_ENTRY, na forma que o kernel entrega.
type Entry = [usize; 4];

#[unsafe(no_mangle)]
pub extern "system" fn CreateIoCompletionPort(file: u64, port: u64, key: usize, _threads: u32) -> u64 {
    let mut handle = port;
    // SAFETY: variável local.
    if port == 0 && check(unsafe { nt::NtCreateIoCompletion(&mut handle, 0x1f_0003, 0, 0) }) == 0 {
        return 0;
    }
    if file != u64::MAX {
        let (mut io, data) = ([0; 2], [handle, key as u64]);
        // SAFETY: áreas locais com o tamanho informado.
        let s = unsafe { nt::NtSetInformationFile(file, &mut io, data.as_ptr().cast(), 16, info::COMPLETION) };
        if check(s) == 0 {
            if port == 0 {
                // SAFETY: porta criada acima.
                unsafe { nt::NtClose(handle) };
            }
            return 0;
        }
    }
    handle
}
#[unsafe(no_mangle)]
pub extern "system" fn PostQueuedCompletionStatus(port: u64, bytes: u32, key: usize, overlapped: usize) -> i32 {
    // SAFETY: os valores só são guardados.
    check(unsafe { nt::NtSetIoCompletion(port, key, overlapped, 0, bytes as usize) })
}

/// Espera avisos até `ms`. Devolve quantos vieram, ou zero com o erro registrado.
unsafe fn take(port: u64, out: *mut Entry, cap: u32, ms: u32, alertable: bool) -> u32 {
    let deadline = Deadline::new(ms);
    let mut n = 0;
    // SAFETY: contrato das funções que chamam esta.
    let s = alerted(unsafe {
        nt::NtRemoveIoCompletionEx(port, out, cap, &mut n, deadline.ptr(ms), alertable.into())
    });
    match s {
        0 => n,
        status::TIMEOUT => fail(WAIT_TIMEOUT) as u32,
        status::USER_APC => fail(status::USER_APC) as u32,
        s => check(s) as u32,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetQueuedCompletionStatus(
    port: u64,
    bytes: *mut u32,
    key: *mut usize,
    overlapped: *mut usize,
    ms: u32,
) -> i32 {
    let mut e: Entry = [0; 4];
    // SAFETY: contrato da função.
    unsafe {
        if take(port, &mut e, 1, ms, false) == 0 {
            overlapped.write(0);
            return FALSE;
        }
        key.write(e[0]);
        overlapped.write(e[1]);
        bytes.write(e[3] as u32);
        check(e[2] as u32)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetQueuedCompletionStatusEx(
    port: u64,
    out: *mut Entry,
    cap: u32,
    count: *mut u32,
    ms: u32,
    alertable: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let n = take(port, out, cap, ms, alertable != 0);
        count.write(n);
        (n > 0).into()
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn SetFileCompletionNotificationModes(h: u64, flags: u8) -> i32 {
    let (mut io, data) = ([0; 2], u32::from(flags).to_le_bytes());
    // SAFETY: áreas locais.
    check(unsafe { nt::NtSetInformationFile(h, &mut io, data.as_ptr(), 4, info::COMPLETION_MODE) })
}
/// Nenhuma operação que o kernel espera sem `OVERLAPPED` pode ser cancelada de fora.
#[unsafe(no_mangle)]
pub extern "system" fn CancelSynchronousIo(_thread: u64) -> i32 {
    fail(1168)
}

// ---- rotinas assíncronas ----

#[unsafe(no_mangle)]
pub extern "system" fn QueueUserAPC(f: usize, thread: u64, data: usize) -> u32 {
    // SAFETY: a rotina só é chamada em uma espera da thread escolhida.
    check(unsafe { nt::FusaoQueueApc(thread, f, data) }) as u32
}

/// Chama as rotinas que chegaram para esta thread.
pub fn run_routines() {
    type Routine = unsafe extern "system" fn(usize, usize, usize);
    let mut next = [0; 3];
    // SAFETY: rotinas entregues pelo próprio programa ao kernel.
    unsafe {
        while nt::FusaoNextApc(&mut next) == 0 {
            core::mem::transmute::<usize, Routine>(next[0])(next[1], next[2], 0);
        }
    }
}

// ---- canos ----

/// Atributos de um objeto: nome, se houver, e se os programas novos recebem o handle.
pub fn with_attributes<R>(name: &[u16], inherit: bool, f: impl FnOnce(*const [usize; 6]) -> R) -> Result<R, u32> {
    let bytes = u16::try_from(name.len() * 2).map_err(|_| error::FILENAME_EXCED_RANGE)?;
    let text = [usize::from(bytes) << 16 | usize::from(bytes), name.as_ptr().addr()];
    let flags = 0x40 | if inherit { ntabi::OBJ_INHERIT as usize } else { 0 };
    let object = [48, 0, if name.is_empty() { 0 } else { (&raw const text).addr() }, flags, 0, 0];
    Ok(f(&object))
}

/// `bInheritHandle` de SECURITY_ATTRIBUTES. O descritor de segurança não é aplicado.
pub unsafe fn inherits(security: usize) -> bool {
    // SAFETY: contrato das funções que recebem o ponteiro.
    security != 0 && unsafe { ((security + 16) as *const i32).read() } != 0
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreatePipe(read: *mut u64, write: *mut u64, security: usize, _size: u32) -> i32 {
    // SAFETY: contrato da função.
    check(unsafe { nt::FusaoCreatePipe(read, write, inherits(security).into()) })
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateNamedPipeW(
    name: *const u16,
    open_mode: u32,
    pipe_mode: u32,
    max: u32,
    _out_size: u32,
    _in_size: u32,
    _timeout: u32,
    security: usize,
) -> u64 {
    let mut h = 0;
    // SAFETY: contrato da função.
    let r = unsafe {
        file::nt_path(apoio::wstr(name)).and_then(|p| {
            with_attributes(&p, inherits(security), |o| nt::FusaoCreateNamedPipe(&mut h, o, open_mode, pipe_mode, max))
        })
    };
    if r.map_or_else(fail, check) != 0 { h } else { u64::MAX }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateNamedPipeA(
    name: *const u8,
    open_mode: u32,
    pipe_mode: u32,
    max: u32,
    out_size: u32,
    in_size: u32,
    timeout: u32,
    security: usize,
) -> u64 {
    // SAFETY: idem.
    unsafe {
        let name = file::widen(name);
        CreateNamedPipeW(name.as_ptr(), open_mode, pipe_mode, max, out_size, in_size, timeout, security)
    }
}

unsafe fn control(h: u64, code: u32, over: *mut u64) -> i32 {
    let go = |event, context: u64, io| {
        // SAFETY: o kernel confere os endereços.
        unsafe { nt::NtFsControlFile(h, event, 0, context as usize, io, code, 0, 0, null_mut(), 0) }
    };
    if over.is_null() {
        return check(whole(|io| go(0, 0, io)).0);
    }
    // SAFETY: contrato das funções que chamam esta.
    unsafe { begin(over, null_mut(), |event, context, io, _| go(event, context, io)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ConnectNamedPipe(h: u64, over: *mut u64) -> i32 {
    // SAFETY: contrato da função.
    unsafe { control(h, ntabi::pipe::LISTEN, over) }
}
#[unsafe(no_mangle)]
pub extern "system" fn DisconnectNamedPipe(h: u64) -> i32 {
    // SAFETY: sem `OVERLAPPED`.
    unsafe { control(h, ntabi::pipe::DISCONNECT, null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn PeekNamedPipe(
    h: u64,
    out: *mut u8,
    len: u32,
    read: *mut u32,
    available: *mut u32,
    left: *mut u32,
) -> i32 {
    let len = if out.is_null() { 0 } else { len.min(ntabi::PIPE_CAPACITY) };
    let mut b = alloc::vec![0u8; 16 + len as usize];
    let (mut io, code) = ([0u64; 2], ntabi::pipe::PEEK);
    // SAFETY: área local com o tamanho informado; o resto é o contrato da função.
    unsafe {
        let s = nt::NtFsControlFile(h, 0, 0, 0, &mut io, code, 0, 0, b.as_mut_ptr(), b.len() as u32);
        if s >> 30 == 3 {
            return check(s);
        }
        let field = |i: usize| b.as_ptr().cast::<u32>().add(i).read_unaligned();
        let (total, first) = (field(1), field(3));
        let n = (io[1] as u32).saturating_sub(16);
        if n > 0 {
            out.copy_from_nonoverlapping(b[16..].as_ptr(), n as usize);
        }
        // Em canos de bytes não há mensagem da qual sobrar algo.
        for (at, v) in [(read, n), (available, total), (left, first.saturating_sub(n))] {
            if !at.is_null() {
                at.write(v);
            }
        }
    }
    TRUE
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WaitNamedPipeW(name: *const u16, ms: u32) -> i32 {
    // Zero pede o prazo que o servidor escolheu, que aqui é sempre o de costume.
    let ms = if ms == 0 { 50 } else { ms };
    let deadline = Deadline::new(ms);
    // SAFETY: contrato da função.
    let r = unsafe {
        file::nt_path(apoio::wstr(name))
            .and_then(|p| with_attributes(&p, false, |o| nt::FusaoWaitPipe(o, deadline.ptr(ms))))
    };
    r.map_or_else(fail, check)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WaitNamedPipeA(name: *const u8, ms: u32) -> i32 {
    // SAFETY: idem.
    unsafe { WaitNamedPipeW(file::widen(name).as_ptr(), ms) }
}

fn words<const N: usize>(h: u64, class: u32) -> Option<[u32; N]> {
    let (mut b, mut io) = ([0; N], [0; 2]);
    // SAFETY: área local com o tamanho informado.
    let s = unsafe { nt::NtQueryInformationFile(h, &mut io, b.as_mut_ptr().cast(), N as u32 * 4, class) };
    (check(s) != 0).then_some(b)
}
unsafe fn put(at: *mut u32, v: u32) {
    if !at.is_null() {
        // SAFETY: contrato das funções que chamam esta.
        unsafe { at.write(v) };
    }
}

/// `mode`: 1 = não esperar, 2 = ler por mensagens.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetNamedPipeHandleState(h: u64, mode: *const u32, _: usize, _: usize) -> i32 {
    if mode.is_null() {
        return if words::<2>(h, info::PIPE).is_some() { TRUE } else { FALSE };
    }
    // SAFETY: contrato da função.
    let mode = unsafe { mode.read() };
    if mode & !3 != 0 {
        return fail(error::INVALID_PARAMETER);
    }
    let (mut io, data) = ([0; 2], [mode >> 1 & 1, mode & 1]);
    // SAFETY: áreas locais.
    check(unsafe { nt::NtSetInformationFile(h, &mut io, data.as_ptr().cast(), 8, info::PIPE) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNamedPipeHandleStateW(
    h: u64,
    state: *mut u32,
    instances: *mut u32,
    count: *mut u32,
    timeout: *mut u32,
    user: *mut u16,
    _cap: u32,
) -> i32 {
    let (Some(mode), Some(about)) = (words::<2>(h, info::PIPE), words::<12>(h, info::PIPE_LOCAL)) else {
        return FALSE;
    };
    // SAFETY: contrato da função.
    unsafe {
        put(state, mode[0] << 1 | mode[1]);
        put(instances, about[3]);
        put(count, 0);
        put(timeout, 0);
        if !user.is_null() {
            user.write(0);
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNamedPipeHandleStateA(
    h: u64,
    state: *mut u32,
    instances: *mut u32,
    count: *mut u32,
    timeout: *mut u32,
    user: *mut u8,
    _cap: u32,
) -> i32 {
    // SAFETY: idem.
    unsafe {
        if !user.is_null() {
            user.write(0);
        }
        GetNamedPipeHandleStateW(h, state, instances, count, timeout, null_mut(), 0)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNamedPipeInfo(
    h: u64,
    flags: *mut u32,
    out_size: *mut u32,
    in_size: *mut u32,
    max: *mut u32,
) -> i32 {
    let Some(about) = words::<12>(h, info::PIPE_LOCAL) else { return FALSE };
    // SAFETY: contrato da função.
    unsafe {
        put(flags, about[0] << 2 | about[9]);
        put(out_size, about[6]);
        put(in_size, about[4]);
        put(max, about[2].min(255));
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNamedPipeServerProcessId(h: u64, out: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    words::<12>(h, info::PIPE_LOCAL).map_or(FALSE, |w| unsafe { out.write(w[10]); TRUE })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNamedPipeClientProcessId(h: u64, out: *mut u32) -> i32 {
    // SAFETY: idem.
    words::<12>(h, info::PIPE_LOCAL).map_or(FALSE, |w| unsafe { out.write(w[11]); TRUE })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TransactNamedPipe(
    h: u64,
    input: *const u8,
    len: u32,
    out: *mut u8,
    cap: u32,
    done: *mut u32,
    over: *mut u64,
) -> i32 {
    if !over.is_null() {
        return fail(error::NOT_SUPPORTED);
    }
    match write(h, input, len, null()) {
        // SAFETY: contrato da função.
        (0, _) => unsafe { finish(read(h, out, cap, null()), done) },
        (s, _) => check(s),
    }
}
