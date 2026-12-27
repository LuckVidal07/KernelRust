//! Exceções: a parte do programa. As funções `Rtl*` e os tratadores globais são
//! encaminhados à `ntdll` por `build.rs`.

use crate::*;
use apoio::seh::{Pointers, Record};
use ntabi::record;

/// Filtro para exceções que ninguém tratou. Devolve o anterior.
#[unsafe(no_mangle)]
pub extern "system" fn SetUnhandledExceptionFilter(filter: usize) -> usize {
    // SAFETY: só guarda o endereço.
    unsafe { nt::FusaoSetUnhandledFilter(filter) }
}

/// Consulta o filtro do programa; sem ele, manda encerrar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn UnhandledExceptionFilter(p: *mut Pointers) -> i32 {
    // SAFETY: contrato da função; o filtro foi registrado pelo programa.
    unsafe {
        match core::mem::transmute::<usize, Option<unsafe extern "system" fn(*mut Pointers) -> i32>>(
            nt::FusaoUnhandledFilter(),
        ) {
            Some(f) => f(p),
            None => 1,
        }
    }
}

/// Aceita e ignora: um estouro de pilha sempre encerra o programa.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadStackGuarantee(_size: *mut u32) -> i32 {
    TRUE
}

/// Volta se um tratador mandar continuar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RaiseException(code: u32, flags: u32, count: u32, args: *const usize) {
    let count = if args.is_null() { 0 } else { (count as usize).min(record::MAX_PARAMETERS) };
    // SAFETY: contrato da função. O bit 28 é reservado ao sistema.
    unsafe {
        let args = if count == 0 { &[] } else { core::slice::from_raw_parts(args, count) };
        let mut r = Record::new(code & !0x1000_0000, flags & record::NONCONTINUABLE, args);
        nt::RtlRaiseException(&mut r);
    }
}
