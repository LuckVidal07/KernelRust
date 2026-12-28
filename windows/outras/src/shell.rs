//! Abrir programas e arquivos a pedido de outros (`shell32`).
//!
//! As ferramentas do sistema pedem ao kernel, que abre na sandbox de cada programa. Os outros
//! só iniciam programas que já alcançam, dentro da própria sandbox.

use crate::{SetLastError, fail};
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;

use ntabi::{Call, status, window};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateProcessW(
        name: *const u16,
        line: *mut u16,
        process: usize,
        thread: usize,
        inherit: i32,
        flags: u32,
        variables: usize,
        folder: *const u16,
        startup: *const [usize; 13],
        out: *mut [usize; 3],
    ) -> i32;
    fn CloseHandle(h: usize) -> i32;
    fn GetLastError() -> u32;
    fn GetFullPathNameW(name: *const u16, cap: u32, out: *mut u16, part: usize) -> u32;
    fn GetFileAttributesW(name: *const u16) -> u32;
}

const ERROR_FILE_NOT_FOUND: u32 = 2;
const SE_ERR_NOASSOC: usize = 31;
/// Qualquer valor maior que 32 diz que deu certo.
const STARTED: usize = 42;

fn halves(p: u64) -> [i32; 2] {
    [p as i32, (p >> 32) as i32]
}

fn ask(line: &[u16], folder: &[u16]) -> u32 {
    let ([l0, l1], [f0, f1]) = (halves(line.as_ptr() as u64), halves(folder.as_ptr() as u64));
    let request = [l0, l1, line.len() as i32, f0, f1, folder.len() as i32];
    let r: u64;
    // SAFETY: o kernel só lê o pedido e os textos, que são locais.
    unsafe {
        asm!("syscall", inout("rax") Call::Window as u64 => r, in("r10") u64::from(window::OPEN),
             in("rdx") request.as_ptr(), in("r8") 0, in("r9") 0, out("rcx") _, out("r11") _);
    }
    r as u32
}

/// Caminho completo. O nome sozinho, se não houver um arquivo com ele aqui: pode ser um
/// programa do sistema.
fn full(name: &[u16]) -> Vec<u16> {
    let ended: Vec<u16> = name.iter().copied().chain([0]).collect();
    let mut out = [0u16; 520];
    // SAFETY: área local, com o tamanho dado.
    unsafe {
        let n = GetFullPathNameW(ended.as_ptr(), 520, out.as_mut_ptr(), 0) as usize;
        if n == 0 || n >= 520 || GetFileAttributesW(out.as_ptr()) == u32::MAX { name.into() } else { out[..n].into() }
    }
}

/// Inicia e devolve o handle do processo, se houver um para devolver.
fn execute(file: &[u16], parameters: &[u16], folder: &[u16]) -> Result<Option<usize>, usize> {
    let quote = u16::from(b'"');
    let file = full(file.strip_prefix(&[quote]).and_then(|f| f.strip_suffix(&[quote])).unwrap_or(file));
    let mut line: Vec<u16> = [&[quote], &file[..], &[quote]].concat();
    if !parameters.is_empty() {
        line.push(b' '.into());
        line.extend(parameters);
    }
    match ask(&line, folder) {
        0 => return Ok(None),
        status::ACCESS_DENIED | status::NO_SUCH_DEVICE => {}
        _ => return Err(SE_ERR_NOASSOC),
    }
    let name = String::from_utf16_lossy(&file).to_ascii_lowercase();
    if name.rsplit(['\\', '/']).next().is_some_and(|n| n.contains('.') && !n.ends_with(".exe")) {
        return Err(SE_ERR_NOASSOC);
    }
    line.push(0);
    let place: Vec<u16> = folder.iter().copied().chain([0]).collect();
    let mut startup = [0usize; 13];
    startup[0] = 104;
    let mut out = [0usize; 3];
    // SAFETY: textos e estruturas locais; os handles recebidos têm um só dono.
    unsafe {
        let at = if folder.is_empty() { core::ptr::null() } else { place.as_ptr() };
        if CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, at, &startup, &mut out) == 0 {
            // Os códigos até 32 são os mesmos do sistema.
            return Err((GetLastError() as usize).min(SE_ERR_NOASSOC));
        }
        CloseHandle(out[1]);
    }
    Ok(Some(out[0]))
}

fn finish(r: Result<Option<usize>, usize>) -> usize {
    match r {
        Ok(process) => {
            if let Some(h) = process {
                // SAFETY: handle recebido por `execute`.
                unsafe { CloseHandle(h) };
            }
            STARTED
        }
        Err(code) => {
            // SAFETY: chamada simples.
            unsafe { SetLastError(if code == SE_ERR_NOASSOC { 1155 } else { code as u32 }) };
            code
        }
    }
}

/// O texto em `p`, vazio se ele for nulo.
unsafe fn given<'a>(p: *const u16) -> &'a [u16] {
    // SAFETY: contrato das funções que chamam esta: nulo ou terminado em zero.
    if p.is_null() { &[] } else { unsafe { apoio::wstr(p) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ShellExecuteW(
    _: usize,
    _: *const u16,
    file: *const u16,
    parameters: *const u16,
    folder: *const u16,
    _: i32,
) -> usize {
    // SAFETY: contrato da função.
    unsafe {
        if file.is_null() {
            return ERROR_FILE_NOT_FOUND as usize;
        }
        finish(execute(given(file), given(parameters), given(folder)))
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ShellExecuteA(
    _: usize,
    _: *const u8,
    file: *const u8,
    parameters: *const u8,
    folder: *const u8,
    _: i32,
) -> usize {
    // SAFETY: contrato da função.
    unsafe {
        let wide = |p: *const u8| -> Vec<u16> {
            if p.is_null() {
                return Vec::new();
            }
            let n = (0..).take_while(|&i| p.add(i).read() != 0).count();
            String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).encode_utf16().collect()
        };
        if file.is_null() {
            return ERROR_FILE_NOT_FOUND as usize;
        }
        finish(execute(&wide(file), &wide(parameters), &wide(folder)))
    }
}

/// SHELLEXECUTEINFOW.
#[repr(C)]
pub struct Info {
    size: u32,
    mask: u32,
    owner: usize,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    folder: *const u16,
    show: i32,
    result: usize,
    rest: [usize; 5],
    process: usize,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ShellExecuteExW(info: *mut Info) -> i32 {
    const NOCLOSEPROCESS: u32 = 0x40;
    // SAFETY: contrato da função: a estrutura é válida e tem o tamanho que diz.
    unsafe {
        if info.is_null() || (*info).size as usize != size_of::<Info>() || (*info).file.is_null() {
            return fail(87);
        }
        let i = &mut *info;
        i.process = 0;
        let mut r = execute(given(i.file), given(i.parameters), given(i.folder));
        if let (Ok(h), true) = (&mut r, i.mask & NOCLOSEPROCESS != 0) {
            i.process = h.take().unwrap_or(0);
        }
        i.result = finish(r);
        (i.result > 32).into()
    }
}
