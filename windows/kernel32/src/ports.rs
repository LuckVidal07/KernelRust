//! Portas de conclusão (`CreateIoCompletionPort`), dentro do processo. As operações de
//! arquivo terminam antes de voltar, e o aviso delas entra na fila na mesma hora.

use crate::*;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use apoio::Global;
use apoio::lock::Section;

/// OVERLAPPED_ENTRY.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Entry {
    key: usize,
    overlapped: usize,
    internal: usize,
    bytes: u32,
}
struct Port {
    /// Semáforo com a contagem da fila: é o handle da porta.
    handle: u64,
    queue: VecDeque<Entry>,
}
struct State {
    ports: Vec<Port>,
    /// Arquivo, porta e chave.
    files: Vec<(u64, u64, usize)>,
}
static STATE: Global<State> = Global::new(State { ports: Vec::new(), files: Vec::new() });
static LOCK: Section = Section::new();

pub fn closed(h: u64) {
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let s = unsafe { STATE.get() };
    s.ports.retain(|p| p.handle != h);
    s.files.retain(|f| f.0 != h && f.1 != h);
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateIoCompletionPort(file: u64, port: u64, key: usize, _threads: u32) -> u64 {
    let handle = if port != 0 { port } else { sync::CreateSemaphoreW(0, 0, i32::MAX, 0) };
    if handle == 0 {
        return 0;
    }
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let s = unsafe { STATE.get() };
    if port == 0 {
        s.ports.push(Port { handle, queue: VecDeque::new() });
    } else if !s.ports.iter().any(|p| p.handle == port) {
        return fail(error::INVALID_HANDLE) as u64;
    }
    if file != u64::MAX {
        if s.files.iter().any(|f| f.0 == file) {
            return fail(error::INVALID_PARAMETER) as u64;
        }
        s.files.push((file, handle, key));
    }
    handle
}

fn push(port: u64, entry: Entry) -> i32 {
    let guard = LOCK.lock();
    // SAFETY: trava presa.
    let Some(p) = (unsafe { STATE.get() }).ports.iter_mut().find(|p| p.handle == port) else {
        return fail(error::INVALID_HANDLE);
    };
    p.queue.push_back(entry);
    drop(guard);
    // SAFETY: sem ponteiro de saída.
    unsafe { sync::ReleaseSemaphore(port, 1, core::ptr::null_mut()) }
}
#[unsafe(no_mangle)]
pub extern "system" fn PostQueuedCompletionStatus(port: u64, bytes: u32, key: usize, overlapped: usize) -> i32 {
    push(port, Entry { key, overlapped, internal: 0, bytes })
}

/// Uma operação de `file` terminou.
pub fn finished(file: u64, overlapped: usize, bytes: u32, status: u32) {
    let found = {
        let _guard = LOCK.lock();
        // SAFETY: trava presa.
        unsafe { STATE.get() }.files.iter().find(|f| f.0 == file).copied()
    };
    if let Some((_, port, key)) = found {
        push(port, Entry { key, overlapped, internal: status as usize, bytes });
    }
}

/// Espera o primeiro aviso, até `ms`.
fn take(port: u64, ms: u32) -> Option<Entry> {
    if sync::WaitForSingleObject(port, ms) != status::WAIT_0 {
        if ms != u32::MAX {
            SetLastError(258); // WAIT_TIMEOUT
        }
        return None;
    }
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let entry = unsafe { STATE.get() }.ports.iter_mut().find(|p| p.handle == port).and_then(|p| p.queue.pop_front());
    if entry.is_none() {
        SetLastError(735); // ERROR_ABANDONED_WAIT_0
    }
    entry
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetQueuedCompletionStatus(
    port: u64,
    bytes: *mut u32,
    key: *mut usize,
    overlapped: *mut usize,
    ms: u32,
) -> i32 {
    let entry = take(port, ms);
    // SAFETY: contrato da função.
    unsafe {
        overlapped.write(entry.map_or(0, |e| e.overlapped));
        let Some(e) = entry else { return FALSE };
        bytes.write(e.bytes);
        key.write(e.key);
        check(e.internal as u32)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetQueuedCompletionStatusEx(
    port: u64,
    out: *mut Entry,
    cap: u32,
    count: *mut u32,
    ms: u32,
    _alertable: i32,
) -> i32 {
    let mut n = 0;
    while n < cap {
        let Some(e) = take(port, if n == 0 { ms } else { 0 }) else { break };
        // SAFETY: contrato da função: `cap` posições.
        unsafe { out.add(n as usize).write(e) };
        n += 1;
    }
    // SAFETY: idem.
    unsafe { count.write(n) };
    (n > 0).into()
}
