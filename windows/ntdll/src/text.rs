//! O `printf` da `ntdll`, que algumas DLLs usam para não depender da biblioteca do C.

use apoio::printf::{Unit, format};

/// Devolve o tamanho do texto, ou −1 se ele não couber. O zero do fim só é escrito se couber.
unsafe fn bounded<U: Unit>(out: *mut U, cap: usize, f: &[U], args: *const u64) -> i32 {
    let mut n = 0usize;
    // SAFETY: contrato das funções que chamam esta: `out` tem `cap` letras.
    unsafe {
        format(f, args, &mut |c| {
            if n < cap {
                out.add(n).write(c);
            }
            n += 1;
        });
        if n < cap {
            out.add(n).write(U::new(0));
        }
    }
    if n > cap && !out.is_null() { -1 } else { i32::try_from(n).unwrap_or(-1) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vsnprintf(out: *mut u8, cap: usize, f: *const u8, args: *const u64) -> i32 {
    // SAFETY: contrato da função.
    unsafe { bounded(out, cap, apoio::cstr(f), args) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _vsnwprintf(out: *mut u16, cap: usize, f: *const u16, args: *const u64) -> i32 {
    // SAFETY: idem.
    unsafe { bounded(out, cap, apoio::wstr(f), args) }
}
apoio::variadic! {
    after_cap _snprintf => _vsnprintf;
    after_cap _snwprintf => _vsnwprintf;
}
