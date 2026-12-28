use crate::*;
use alloc::vec::Vec;
use apoio::{cstr, wstr};

pub fn program_base() -> usize {
    // SAFETY: campo do PEB preenchido pelo kernel.
    unsafe { ((teb(teb_at::PEB) + peb::IMAGE_BASE) as *const usize).read() }
}

fn find(name: &[u8]) -> usize {
    // SAFETY: texto válido.
    let base = unsafe { nt::FusaoFindDll(name.as_ptr(), name.len()) };
    if base == 0 {
        SetLastError(error::MOD_NOT_FOUND);
    }
    base
}

/// Com pasta, o nome vira um caminho completo; sem ela, a `ntdll` escolhe onde procurar.
fn load(name: &[u16]) -> usize {
    let mut base = 0;
    let has_folder = name.iter().any(|&c| matches!(u8::try_from(c), Ok(b'\\' | b'/' | b':')));
    let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
    let name = match has_folder.then(|| file::full(name.strip_prefix(&verbatim[..]).unwrap_or(name))) {
        None => file::narrow(name),
        Some(Ok(p)) => file::narrow(&p),
        Some(Err(e)) => return fail(e) as usize,
    };
    // SAFETY: idem.
    if check(unsafe { nt::FusaoLoadDll(name.as_ptr(), name.len(), &mut base) }) != 0 { base } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleHandleA(name: *const u8) -> usize {
    // SAFETY: contrato da função.
    if name.is_null() { program_base() } else { find(unsafe { cstr(name) }) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleHandleW(name: *const u16) -> usize {
    if name.is_null() {
        return program_base();
    }
    // SAFETY: idem.
    find(&file::narrow(unsafe { wstr(name) }))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleHandleExW(flags: u32, name: *const u16, out: *mut usize) -> i32 {
    // SAFETY: idem.
    unsafe {
        out.write(if flags & FROM_ADDRESS != 0 { module_of(name.addr()).0 } else { GetModuleHandleW(name) });
        i32::from(out.read() != 0)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleHandleExA(flags: u32, name: *const u8, out: *mut usize) -> i32 {
    // SAFETY: idem.
    unsafe {
        out.write(if flags & FROM_ADDRESS != 0 { module_of(name.addr()).0 } else { GetModuleHandleA(name) });
        i32::from(out.read() != 0)
    }
}
/// GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS.
const FROM_ADDRESS: u32 = 4;

/// Início e caminho do módulo que contém `at`.
fn module_of(at: usize) -> (usize, Vec<u16>) {
    let (mut base, mut path) = (0, [0; 300]);
    // SAFETY: área local com o tamanho informado.
    let n = unsafe { nt::FusaoModuleOf(at, &mut base, path.as_mut_ptr(), path.len()) };
    if base == 0 {
        SetLastError(error::MOD_NOT_FOUND);
    }
    let text = core::str::from_utf8(&path[..n]).unwrap_or("");
    (base, text.encode_utf16().collect())
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryA(name: *const u8) -> usize {
    // SAFETY: idem.
    let wide = unsafe { file::widen(name) };
    load(&wide[..wide.len() - 1])
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryW(name: *const u16) -> usize {
    // SAFETY: idem.
    load(unsafe { wstr(name) })
}
/// Qualquer um destes pede só os dados do arquivo.
const ONLY_DATA: u32 = 0x02 | 0x20 | 0x40;

fn load_with(name: &[u16], flags: u32) -> usize {
    if flags & ONLY_DATA != 0 { resource::open(name) } else { load(name) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryExA(name: *const u8, _: u64, flags: u32) -> usize {
    // SAFETY: idem.
    let wide = unsafe { file::widen(name) };
    load_with(&wide[..wide.len() - 1], flags)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryExW(name: *const u16, _: u64, flags: u32) -> usize {
    // SAFETY: idem.
    load_with(unsafe { wstr(name) }, flags)
}
/// As DLLs ficam carregadas até o fim do processo. Um arquivo aberto só como dados é
/// mesmo fechado.
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibrary(base: usize) -> i32 {
    if base & 1 != 0 { mapping::UnmapViewOfFile(base & !3) } else { TRUE }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetProcAddress(base: usize, name: *const u8) -> usize {
    let base = if base == 0 { program_base() } else { base };
    // Valores abaixo de 64 Ki são números de ordem, não ponteiros.
    let ordinal = u16::try_from(name.addr()).ok();
    // SAFETY: contrato da função.
    let f = unsafe {
        let text = if ordinal.is_some() { &[][..] } else { cstr(name) };
        nt::FusaoFindExport(base, text.as_ptr(), text.len(), ordinal.unwrap_or(0))
    };
    if f == 0 {
        SetLastError(error::PROC_NOT_FOUND);
    }
    f
}

/// Copia com o terminador, seguindo a convenção de `GetModuleFileName`.
unsafe fn file_name<T: Copy>(text: impl ExactSizeIterator<Item = T>, zero: T, out: *mut T, cap: u32) -> u32 {
    let (len, cap) = (text.len(), cap as usize);
    if cap == 0 {
        SetLastError(error::INSUFFICIENT_BUFFER);
        return 0;
    }
    let n = len.min(cap - 1);
    for (i, c) in text.take(n).chain([zero]).enumerate() {
        // SAFETY: no máximo `cap` itens.
        unsafe { out.add(i).write(c) };
    }
    let truncated = n < len;
    SetLastError(if truncated { error::INSUFFICIENT_BUFFER } else { 0 });
    if truncated { cap as u32 } else { n as u32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleFileNameW(base: usize, out: *mut u16, cap: u32) -> u32 {
    let path = module_of(if base == 0 { program_base() } else { base }).1;
    // SAFETY: contrato da função.
    if path.is_empty() { 0 } else { unsafe { file_name(path.into_iter(), 0, out, cap) } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleFileNameA(base: usize, out: *mut u8, cap: u32) -> u32 {
    let path = file::narrow(&module_of(if base == 0 { program_base() } else { base }).1);
    // SAFETY: idem.
    if path.is_empty() { 0 } else { unsafe { file_name(path.into_iter(), 0, out, cap) } }
}

/// Pasta completa, com a barra no fim, pronta para a busca de DLLs.
fn folder(path: &[u16]) -> Option<Vec<u8>> {
    let mut path = file::narrow(&file::full(path).ok()?);
    while path.last() == Some(&0) {
        path.pop();
    }
    if path.last() != Some(&b'\\') {
        path.push(b'\\');
    }
    Some(path)
}
/// O valor devolvido serve apenas para `RemoveDllDirectory`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AddDllDirectory(path: *const u16) -> usize {
    // SAFETY: contrato da função.
    let Some(path) = folder(unsafe { wstr(path) }) else { return fail(error::INVALID_PARAMETER) as usize };
    // SAFETY: área local.
    match unsafe { nt::FusaoDllFolder(u32::MAX, path.as_ptr(), path.len()) } {
        u32::MAX => fail(error::NOT_ENOUGH_MEMORY) as usize,
        i => i as usize,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDllDirectory(cookie: usize) -> i32 {
    if cookie == 0 {
        return fail(error::INVALID_PARAMETER);
    }
    // SAFETY: um texto vazio libera a posição.
    let r = unsafe { nt::FusaoDllFolder(cookie as u32, b"".as_ptr(), 0) };
    if r == u32::MAX { fail(error::INVALID_PARAMETER) } else { TRUE }
}
/// Nulo ou vazio desfaz a escolha anterior.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetDllDirectoryW(path: *const u16) -> i32 {
    // SAFETY: contrato da função.
    let path = unsafe { wstr(path) };
    let path = if path.is_empty() { Some(Vec::new()) } else { folder(path) };
    let Some(path) = path else { return fail(error::INVALID_PARAMETER) };
    // SAFETY: área local.
    let r = unsafe { nt::FusaoDllFolder(0, path.as_ptr(), path.len()) };
    if r == u32::MAX { fail(error::INVALID_PARAMETER) } else { TRUE }
}
