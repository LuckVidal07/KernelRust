//! Arquivos mapeados na memória (`CreateFileMapping`).
//!
//! O kernel ainda não mapeia arquivos: cada vista é uma cópia, gravada de volta em
//! `FlushViewOfFile` e em `UnmapViewOfFile`. Duas vistas do mesmo arquivo não enxergam as
//! mudanças uma da outra. Mapeamentos sem arquivo são memória comum do processo.

use crate::*;
use alloc::vec::Vec;
use apoio::Global;
use apoio::lock::Section;
use ntabi::mem;

struct Mapping {
    handle: u64,
    /// Cópia do handle do arquivo; zero se for só memória.
    file: u64,
    size: u64,
    writable: bool,
    /// Início da memória, quando não há arquivo.
    memory: usize,
}
struct View {
    base: usize,
    len: usize,
    /// Handle próprio do arquivo, se as mudanças devem voltar a ele.
    file: u64,
    offset: u64,
    /// Memória de um mapeamento sem arquivo: não é liberada com a vista.
    shared: bool,
}
struct State {
    mappings: Vec<Mapping>,
    views: Vec<View>,
}
static STATE: Global<State> = Global::new(State { mappings: Vec::new(), views: Vec::new() });
static LOCK: Section = Section::new();

const INVALID: u64 = u64::MAX;

fn duplicate(h: u64) -> u64 {
    const SAME_ACCESS: u32 = 2;
    let mut out = 0;
    // SAFETY: variável local.
    let ok = unsafe { file::DuplicateHandle(CURRENT_PROCESS, h, CURRENT_PROCESS, &mut out, 0, 0, SAME_ACCESS) };
    if ok != 0 { out } else { 0 }
}

/// Um handle foi fechado: se for de um mapeamento, ele acaba. As vistas continuam.
pub fn closed(h: u64) {
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let m = unsafe { &mut STATE.get().mappings };
    if let Some(i) = m.iter().position(|m| m.handle == h) {
        let m = m.swap_remove(i);
        if m.file != 0 {
            file::CloseHandle(m.file);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingW(
    h: u64,
    _security: usize,
    protect: u32,
    high: u32,
    low: u32,
    _name: *const u16,
) -> u64 {
    let writable = matches!(protect & 0xff, mem::READWRITE | mem::EXECUTE_READWRITE);
    let mut size = u64::from(high) << 32 | u64::from(low);
    let mut memory = 0;
    if h == INVALID {
        let Some(len) = usize::try_from(size).ok().filter(|&n| n != 0) else {
            return fail(error::INVALID_PARAMETER) as u64;
        };
        memory = memory::VirtualAlloc(0, len, mem::RESERVE | mem::COMMIT, mem::READWRITE);
        if memory == 0 {
            return 0;
        }
    } else {
        let mut len = 0;
        // SAFETY: variável local.
        if unsafe { file::GetFileSizeEx(h, &mut len) } == 0 {
            return 0;
        }
        if size == 0 {
            size = len;
        }
        if size == 0 {
            return fail(1006) as u64; // ERROR_FILE_INVALID
        }
        if size > len {
            if !writable {
                return fail(error::NOT_ENOUGH_MEMORY) as u64;
            }
            // O arquivo cresce até o tamanho do mapeamento.
            let end = size.to_le_bytes();
            // SAFETY: classe FileEndOfFileInfo com oito bytes.
            if unsafe { file::SetFileInformationByHandle(h, 6, end.as_ptr(), 8) } == 0 {
                return 0;
            }
        }
    }
    let copy = if h == INVALID { 0 } else { duplicate(h) };
    // Um evento empresta o seu handle, que vale para `CloseHandle` e `DuplicateHandle`.
    // SAFETY: sem nome.
    let handle = unsafe { sync::CreateEventW(0, 1, 0, core::ptr::null()) };
    if handle == 0 || (copy == 0 && h != INVALID) {
        return 0;
    }
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    unsafe { STATE.get() }.mappings.push(Mapping { handle, file: copy, size, writable, memory });
    SetLastError(0);
    handle
}
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingA(h: u64, s: usize, protect: u32, high: u32, low: u32, _: *const u8) -> u64 {
    CreateFileMappingW(h, s, protect, high, low, core::ptr::null())
}
/// Mapeamentos não têm nome fora do processo.
#[unsafe(no_mangle)]
pub extern "system" fn OpenFileMappingW(_access: u32, _inherit: i32, _name: *const u16) -> u64 {
    fail(error::FILE_NOT_FOUND) as u64
}

#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileEx(h: u64, access: u32, high: u32, low: u32, len: usize, want: usize) -> usize {
    const WRITE: u32 = 2;
    const EXECUTE: u32 = 0x20;
    let offset = u64::from(high) << 32 | u64::from(low);
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let s = unsafe { STATE.get() };
    let Some(m) = s.mappings.iter().find(|m| m.handle == h) else {
        return fail(error::INVALID_HANDLE) as usize;
    };
    if !offset.is_multiple_of(mem::GRANULARITY) {
        return fail(1132) as usize; // ERROR_MAPPED_ALIGNMENT
    }
    let left = m.size.saturating_sub(offset);
    let len = if len == 0 { left } else { len as u64 };
    let write = access & WRITE != 0;
    if len == 0 || len > left || (write && !m.writable) {
        return fail(5) as usize; // ERROR_ACCESS_DENIED
    }
    let len = len as usize;
    if m.file == 0 {
        let base = m.memory + offset as usize;
        s.views.push(View { base, len, file: 0, offset, shared: true });
        return base;
    }
    let base = memory::VirtualAlloc(want, len, mem::RESERVE | mem::COMMIT, mem::READWRITE);
    if base == 0 {
        return 0;
    }
    let mut done = 0;
    while done < len {
        let at = (offset + done as u64) as i64;
        let part = (len - done).min(1 << 20) as u32;
        match io::read(m.file, (base + done) as *mut u8, part, &at) {
            (status::END_OF_FILE, _) | (0, 0) => break,
            (0, n) => done += n as usize,
            (e, _) => {
                // SAFETY: área criada acima.
                unsafe { memory::VirtualFree(base, 0, mem::RELEASE) };
                return check(e) as usize;
            }
        }
    }
    // FILE_MAP_COPY muda só a própria vista.
    if !write && access & 1 == 0 {
        let protect = if access & EXECUTE != 0 { mem::EXECUTE_READ } else { mem::READONLY };
        let mut old = 0;
        // SAFETY: idem.
        unsafe { memory::VirtualProtect(base, len, protect, &mut old) };
    }
    let file = if write { duplicate(m.file) } else { 0 };
    s.views.push(View { base, len, file, offset, shared: false });
    base
}
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFile(h: u64, access: u32, high: u32, low: u32, len: usize) -> usize {
    MapViewOfFileEx(h, access, high, low, len, 0)
}

/// Tamanho da vista que começa em `base`.
pub fn length(base: usize) -> Option<usize> {
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    unsafe { STATE.get() }.views.iter().find(|v| v.base == base).map(|v| v.len)
}

impl View {
    fn store(&self, from: usize, len: usize) -> i32 {
        let mut done = from;
        let end = (from + len).min(self.len);
        while self.file != 0 && done < end {
            let at = (self.offset + done as u64) as i64;
            match io::write(self.file, (self.base + done) as *const u8, (end - done).min(1 << 20) as u32, &at) {
                (0, 0) => break,
                (0, n) => done += n as usize,
                (e, _) => return check(e),
            }
        }
        TRUE
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn FlushViewOfFile(at: usize, len: usize) -> i32 {
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    match unsafe { STATE.get() }.views.iter().find(|v| (v.base..v.base + v.len).contains(&at)) {
        Some(v) => v.store(at - v.base, if len == 0 { v.len } else { len }),
        None => fail(487), // ERROR_INVALID_ADDRESS
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFile(at: usize) -> i32 {
    let _guard = LOCK.lock();
    // SAFETY: trava presa.
    let views = unsafe { &mut STATE.get().views };
    let Some(i) = views.iter().position(|v| v.base == at) else { return fail(487) };
    let v = views.swap_remove(i);
    let ok = v.store(0, v.len);
    if v.file != 0 {
        file::CloseHandle(v.file);
    }
    if !v.shared {
        // SAFETY: área criada para esta vista.
        unsafe { memory::VirtualFree(v.base, 0, mem::RELEASE) };
    }
    ok
}
