use crate::*;
use apoio::{cstr, wstr};

/// Nome em ASCII, que é o que os arquivos do sistema usam.
fn narrow(wide: &[u16], out: &mut [u8; 260]) -> usize {
    let n = wide.len().min(out.len());
    for (o, &c) in out.iter_mut().zip(wide) {
        *o = u8::try_from(c).unwrap_or(b'?');
    }
    n
}

fn program_base() -> usize {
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

fn load(name: &[u8]) -> usize {
    let mut base = 0;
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
    let mut buf = [0; 260];
    // SAFETY: idem.
    let n = narrow(unsafe { wstr(name) }, &mut buf);
    find(&buf[..n])
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleHandleExW(flags: u32, name: *const u16, out: *mut usize) -> i32 {
    // GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS ainda não existe.
    if flags & 4 != 0 {
        return fail(error::NOT_SUPPORTED);
    }
    // SAFETY: idem.
    unsafe {
        out.write(GetModuleHandleW(name));
        i32::from(out.read() != 0)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryA(name: *const u8) -> usize {
    // SAFETY: idem.
    load(unsafe { cstr(name) })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryW(name: *const u16) -> usize {
    let mut buf = [0; 260];
    // SAFETY: idem.
    let n = narrow(unsafe { wstr(name) }, &mut buf);
    load(&buf[..n])
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryExA(name: *const u8, _: u64, _flags: u32) -> usize {
    // SAFETY: idem.
    unsafe { LoadLibraryA(name) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LoadLibraryExW(name: *const u16, _: u64, _flags: u32) -> usize {
    // SAFETY: idem.
    unsafe { LoadLibraryW(name) }
}
/// As DLLs ficam carregadas até o fim do processo.
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibrary(_base: usize) -> i32 {
    TRUE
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
    if base != 0 && base != program_base() {
        return fail(error::MOD_NOT_FOUND) as u32;
    }
    // SAFETY: texto dos parâmetros e contrato da função.
    unsafe { file_name(wstr(parameter_text(params::IMAGE_PATH)).iter().copied(), 0, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetModuleFileNameA(base: usize, out: *mut u8, cap: u32) -> u32 {
    if base != 0 && base != program_base() {
        return fail(error::MOD_NOT_FOUND) as u32;
    }
    let mut buf = [0; 260];
    // SAFETY: idem.
    unsafe {
        let n = narrow(wstr(parameter_text(params::IMAGE_PATH)), &mut buf);
        file_name(buf[..n].iter().copied(), 0, out, cap)
    }
}
