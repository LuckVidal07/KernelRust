//! Entrada e saída padrão.

use crate::*;
use apoio::cstr;
use core::arch::naked_asm;

/// Mesmo tamanho da `FILE` pública do MinGW, que indexa a tabela por conta própria.
#[repr(C)]
pub struct File([u64; 6]);
const EOF: i32 = -1;
const BUFFER: usize = 1024;

static FILES: Global<[File; 20]> = Global::new([const { File([0; 6]) }; 20]);

struct Output {
    data: [u8; BUFFER],
    len: usize,
}
static OUT: Global<Output> = Global::new(Output { data: [0; BUFFER], len: 0 });

struct Input {
    data: [u8; 256],
    at: usize,
    len: usize,
    pushed: Option<u8>,
    ended: bool,
}
static IN: Global<Input> = Global::new(Input { data: [0; 256], at: 0, len: 0, pushed: None, ended: false });

#[unsafe(no_mangle)]
pub extern "C" fn __iob_func() -> *mut File {
    FILES.ptr().cast()
}

/// 0 = entrada, 1 = saída, 2 = erro.
fn number(f: *mut File) -> Option<usize> {
    let offset = f.addr().wrapping_sub(FILES.ptr().addr());
    (offset.is_multiple_of(size_of::<File>()) && offset < 3 * size_of::<File>()).then(|| offset / size_of::<File>())
}

fn write_raw(which: u32, data: &[u8]) -> bool {
    let mut done = 0;
    // SAFETY: dados válidos.
    unsafe { k32::WriteFile(k32::GetStdHandle(which), data.as_ptr(), data.len() as u32, &mut done, 0) != 0 }
}

pub fn raw_error(text: &[u8]) {
    write_raw(-12i32 as u32, text);
}

pub fn flush_all() -> bool {
    // SAFETY: uma só thread.
    let out = unsafe { OUT.get() };
    let n = core::mem::take(&mut out.len);
    n == 0 || write_raw(-11i32 as u32, &out.data[..n])
}

/// Escreve em modo texto: `\n` vira `\r\n`. A saída padrão é entregue por linha, e a
/// de erro imediatamente.
pub fn write(f: *mut File, data: &[u8]) -> bool {
    match number(f) {
        Some(1) => {
            let mut ok = true;
            for &b in data {
                // SAFETY: a referência acaba antes de `flush_all`.
                let full = unsafe {
                    let out = OUT.get();
                    if b == b'\n' {
                        out.data[out.len] = b'\r';
                        out.len += 1;
                    }
                    out.data[out.len] = b;
                    out.len += 1;
                    b == b'\n' || out.len + 2 > BUFFER
                };
                if full {
                    ok &= flush_all();
                }
            }
            ok
        }
        Some(2) => {
            flush_all();
            data.split_inclusive(|&b| b == b'\n').all(|line| match line.strip_suffix(b"\n") {
                Some(text) => (text.is_empty() || write_raw(-12i32 as u32, text)) && write_raw(-12i32 as u32, b"\r\n"),
                None => write_raw(-12i32 as u32, line),
            })
        }
        _ => {
            set_errno(9); // EBADF
            false
        }
    }
}

fn read_byte(f: *mut File) -> Option<u8> {
    if number(f) != Some(0) {
        set_errno(9);
        return None;
    }
    // SAFETY: uma só thread.
    let input = unsafe { IN.get() };
    if let Some(b) = input.pushed.take() {
        return Some(b);
    }
    loop {
        if input.at == input.len {
            flush_all();
            let mut done = 0;
            // SAFETY: área válida.
            let ok =
                unsafe { k32::ReadFile(k32::GetStdHandle(-10i32 as u32), input.data.as_mut_ptr(), 256, &mut done, 0) };
            if ok == 0 || done == 0 {
                input.ended = true;
                return None;
            }
            (input.at, input.len) = (0, done as usize);
        }
        input.at += 1;
        match input.data[input.at - 1] {
            b'\r' => {} // modo texto: `\r\n` vira `\n`
            b => return Some(b),
        }
    }
}

fn status(ok: bool, value: i32) -> i32 {
    if ok { value } else { EOF }
}

#[unsafe(no_mangle)]
pub extern "C" fn fputc(c: i32, f: *mut File) -> i32 {
    status(write(f, &[c as u8]), c & 0xff)
}
#[unsafe(no_mangle)]
pub extern "C" fn putc(c: i32, f: *mut File) -> i32 {
    fputc(c, f)
}
#[unsafe(no_mangle)]
pub extern "C" fn putchar(c: i32) -> i32 {
    fputc(c, stdout())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fputs(s: *const u8, f: *mut File) -> i32 {
    // SAFETY: contrato da função.
    status(write(f, unsafe { cstr(s) }), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puts(s: *const u8) -> i32 {
    // SAFETY: idem.
    status(write(stdout(), unsafe { cstr(s) }) && write(stdout(), b"\n"), 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fwrite(p: *const u8, size: usize, n: usize, f: *mut File) -> usize {
    let total = size.saturating_mul(n);
    if total == 0 {
        return 0;
    }
    // SAFETY: contrato da função.
    if write(f, unsafe { core::slice::from_raw_parts(p, total) }) { n } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "C" fn fflush(_f: *mut File) -> i32 {
    status(flush_all(), 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn setvbuf(_f: *mut File, _buf: *mut u8, _mode: i32, _size: usize) -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn setbuf(_f: *mut File, _buf: *mut u8) {}

#[unsafe(no_mangle)]
pub extern "C" fn fgetc(f: *mut File) -> i32 {
    read_byte(f).map_or(EOF, i32::from)
}
#[unsafe(no_mangle)]
pub extern "C" fn getc(f: *mut File) -> i32 {
    fgetc(f)
}
#[unsafe(no_mangle)]
pub extern "C" fn getchar() -> i32 {
    fgetc(__iob_func())
}
#[unsafe(no_mangle)]
pub extern "C" fn ungetc(c: i32, f: *mut File) -> i32 {
    if c == EOF || number(f) != Some(0) {
        return EOF;
    }
    // SAFETY: uma só thread.
    unsafe { IN.get().pushed = Some(c as u8) };
    c & 0xff
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fgets(out: *mut u8, cap: i32, f: *mut File) -> *mut u8 {
    let mut n = 0;
    while n + 1 < cap {
        let Some(b) = read_byte(f) else { break };
        // SAFETY: contrato da função.
        unsafe { out.add(n as usize).write(b) };
        n += 1;
        if b == b'\n' {
            break;
        }
    }
    if n == 0 {
        return null_mut();
    }
    // SAFETY: `n < cap`.
    unsafe { out.add(n as usize).write(0) };
    out
}
#[unsafe(no_mangle)]
pub extern "C" fn feof(f: *mut File) -> i32 {
    // SAFETY: uma só thread.
    i32::from(number(f) == Some(0) && unsafe { IN.get().ended })
}
#[unsafe(no_mangle)]
pub extern "C" fn ferror(_f: *mut File) -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn _fileno(f: *mut File) -> i32 {
    number(f).map_or(-1, |n| n as i32)
}
#[unsafe(no_mangle)]
pub extern "C" fn _isatty(fd: i32) -> i32 {
    i32::from((0..3).contains(&fd)) * 0x40
}
#[unsafe(no_mangle)]
pub extern "C" fn fopen(_path: *const u8, _mode: *const u8) -> *mut File {
    set_errno(ENOENT);
    null_mut()
}
#[unsafe(no_mangle)]
pub extern "C" fn fclose(f: *mut File) -> i32 {
    status(number(f).is_some() && flush_all(), 0)
}

fn stdout() -> *mut File {
    __iob_func().wrapping_add(1)
}

// Família `printf`. Uma `va_list` do Windows x64 é um ponteiro para palavras de 64
// bits, e quem chama uma função variádica repete números reais nos registradores
// inteiros. Então basta guardar os quatro registradores no espaço de sombra: ali
// começam os argumentos, seguidos dos que já estão na pilha.
macro_rules! variadic {
    ($($name:ident($fixed:literal) => $target:ident;)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name() {
            naked_asm!(
                "mov [rsp + 8], rcx",
                "mov [rsp + 16], rdx",
                "mov [rsp + 24], r8",
                "mov [rsp + 32], r9",
                "lea rax, [rsp + 8 + 8 * {fixed}]",
                // `rax` é a va_list; entra como o argumento seguinte aos fixos.
                ".if {fixed} == 1",
                "mov rdx, rax",
                ".elseif {fixed} == 2",
                "mov r8, rax",
                ".else",
                "mov r9, rax",
                ".endif",
                "jmp {target}",
                fixed = const $fixed,
                target = sym $target,
            )
        }
    )*};
}
variadic! {
    printf(1) => vprintf;
    fprintf(2) => vfprintf;
    sprintf(2) => vsprintf;
    _snprintf(3) => _vsnprintf;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vfprintf(f: *mut File, fmt: *const u8, args: *const u64) -> i32 {
    let mut ok = true;
    // SAFETY: contrato da função.
    let n = unsafe { format::format(cstr(fmt), args, &mut |b| ok &= write(f, b)) };
    status(ok, n as i32)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vprintf(fmt: *const u8, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { vfprintf(stdout(), fmt, args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vsprintf(out: *mut u8, fmt: *const u8, args: *const u64) -> i32 {
    let mut n = 0;
    // SAFETY: idem; o C não informa o tamanho do destino.
    unsafe {
        format::format(cstr(fmt), args, &mut |b| {
            out.add(n).copy_from_nonoverlapping(b.as_ptr(), b.len());
            n += b.len();
        });
        out.add(n).write(0);
    }
    n as i32
}
/// Como no Windows: sem terminador se encher, e -1 se não couber.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vsnprintf(out: *mut u8, cap: usize, fmt: *const u8, args: *const u64) -> i32 {
    let mut n = 0;
    // SAFETY: idem; só escreve abaixo de `cap`.
    let total = unsafe {
        let total = format::format(cstr(fmt), args, &mut |b| {
            let part = b.len().min(cap - n);
            out.add(n).copy_from_nonoverlapping(b.as_ptr(), part);
            n += part;
        });
        if n < cap {
            out.add(n).write(0);
        }
        total
    };
    if total > cap { -1 } else { total as i32 }
}
