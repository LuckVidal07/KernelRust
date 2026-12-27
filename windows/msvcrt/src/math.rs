//! Matemática. As contas vêm da biblioteca `libm`, versão em Rust da usada no musl; aqui
//! ficam os nomes, os erros em `errno` e o controle do processador.

use crate::*;
use core::arch::asm;

const EDOM: i32 = 33;
const ERANGE: i32 = 34;

/// Registra em `errno` um resultado impossível ou grande demais, como pede o C.
fn report(finite_input: bool, result: f64) {
    if result.is_nan() && finite_input {
        set_errno(EDOM);
    } else if result.is_infinite() && finite_input {
        set_errno(ERANGE);
    }
}

macro_rules! one {
    ($($name:ident, $short:ident = $f:ident, $g:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64) -> f64 {
            let r = libm::$f(x);
            if !r.is_finite() {
                report(x.is_finite(), r);
            }
            r
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $short(x: f32) -> f32 {
            let r = libm::$g(x);
            if !r.is_finite() {
                report(x.is_finite(), r.into());
            }
            r
        }
    )*};
}
one! {
    acos, acosf = acos, acosf;
    acosh, acoshf = acosh, acoshf;
    asin, asinf = asin, asinf;
    asinh, asinhf = asinh, asinhf;
    atan, atanf = atan, atanf;
    atanh, atanhf = atanh, atanhf;
    cbrt, cbrtf = cbrt, cbrtf;
    ceil, ceilf = ceil, ceilf;
    cos, cosf = cos, cosf;
    cosh, coshf = cosh, coshf;
    erf, erff = erf, erff;
    erfc, erfcf = erfc, erfcf;
    exp, expf = exp, expf;
    exp2, exp2f = exp2, exp2f;
    expm1, expm1f = expm1, expm1f;
    fabs, fabsf = fabs, fabsf;
    floor, floorf = floor, floorf;
    lgamma, lgammaf = lgamma, lgammaf;
    log, logf = log, logf;
    log10, log10f = log10, log10f;
    log1p, log1pf = log1p, log1pf;
    log2, log2f = log2, log2f;
    nearbyint, nearbyintf = rint, rintf;
    rint, rintf = rint, rintf;
    round, roundf = round, roundf;
    sin, sinf = sin, sinf;
    sinh, sinhf = sinh, sinhf;
    sqrt, sqrtf = sqrt, sqrtf;
    tan, tanf = tan, tanf;
    tanh, tanhf = tanh, tanhf;
    tgamma, tgammaf = tgamma, tgammaf;
    trunc, truncf = trunc, truncf;
}
macro_rules! two {
    ($($name:ident, $short:ident = $f:ident, $g:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64, y: f64) -> f64 {
            let r = libm::$f(x, y);
            if !r.is_finite() {
                report(x.is_finite() && y.is_finite(), r);
            }
            r
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $short(x: f32, y: f32) -> f32 {
            let r = libm::$g(x, y);
            if !r.is_finite() {
                report(x.is_finite() && y.is_finite(), r.into());
            }
            r
        }
    )*};
}
two! {
    atan2, atan2f = atan2, atan2f;
    copysign, copysignf = copysign, copysignf;
    fdim, fdimf = fdim, fdimf;
    fmax, fmaxf = fmax, fmaxf;
    fmin, fminf = fmin, fminf;
    fmod, fmodf = fmod, fmodf;
    hypot, hypotf = hypot, hypotf;
    nextafter, nextafterf = nextafter, nextafterf;
    pow, powf = pow, powf;
    remainder, remainderf = remainder, remainderf;
}
#[unsafe(no_mangle)]
pub extern "C" fn nexttowardf(x: f32, y: f64) -> f32 {
    // Só a direção importa.
    let to = if y > x.into() { f32::INFINITY } else { f32::NEG_INFINITY };
    if f64::from(x) == y { x } else { libm::nextafterf(x, if y.is_nan() { f32::NAN } else { to }) }
}
#[unsafe(no_mangle)]
pub extern "C" fn fma(x: f64, y: f64, z: f64) -> f64 {
    libm::fma(x, y, z)
}
#[unsafe(no_mangle)]
pub extern "C" fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    libm::fmaf(x, y, z)
}
#[unsafe(no_mangle)]
pub extern "C" fn _chgsign(x: f64) -> f64 {
    -x
}
#[unsafe(no_mangle)]
pub extern "C" fn _chgsignf(x: f32) -> f32 {
    -x
}

#[unsafe(no_mangle)]
pub extern "C" fn ldexp(x: f64, e: i32) -> f64 {
    let r = libm::ldexp(x, e);
    if x.is_finite() && x != 0.0 && (r.is_infinite() || r == 0.0) {
        set_errno(ERANGE);
    }
    r
}
#[unsafe(no_mangle)]
pub extern "C" fn ldexpf(x: f32, e: i32) -> f32 {
    libm::ldexpf(x, e)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn frexp(x: f64, e: *mut i32) -> f64 {
    let (m, n) = libm::frexp(x);
    // SAFETY: contrato da função.
    unsafe { e.write(if x.is_finite() { n } else { 0 }) };
    m
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn frexpf(x: f32, e: *mut i32) -> f32 {
    let (m, n) = libm::frexpf(x);
    // SAFETY: idem.
    unsafe { e.write(if x.is_finite() { n } else { 0 }) };
    m
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn modf(x: f64, whole: *mut f64) -> f64 {
    let t = libm::trunc(x);
    // SAFETY: idem.
    unsafe { whole.write(t) };
    libm::copysign(if x.is_infinite() { 0.0 } else { x - t }, x)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn modff(x: f32, whole: *mut f32) -> f32 {
    let t = libm::truncf(x);
    // SAFETY: idem.
    unsafe { whole.write(t) };
    libm::copysignf(if x.is_infinite() { 0.0 } else { x - t }, x)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn remquo(x: f64, y: f64, q: *mut i32) -> f64 {
    let (r, n) = libm::remquo(x, y);
    // SAFETY: idem.
    unsafe { q.write(n) };
    r
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn remquof(x: f32, y: f32, q: *mut i32) -> f32 {
    let (r, n) = libm::remquof(x, y);
    // SAFETY: idem.
    unsafe { q.write(n) };
    r
}
#[unsafe(no_mangle)]
pub extern "C" fn ilogb(x: f64) -> i32 {
    match _dclass(x) {
        ZERO => i32::MIN,
        INFINITE => i32::MAX,
        NAN => i32::MAX,
        _ => libm::ilogb(x),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn ilogbf(x: f32) -> i32 {
    ilogb(x.into())
}
#[unsafe(no_mangle)]
pub extern "C" fn logb(x: f64) -> f64 {
    match _dclass(x) {
        ZERO => {
            set_errno(ERANGE);
            f64::NEG_INFINITY
        }
        INFINITE => f64::INFINITY,
        NAN => x,
        _ => ilogb(x).into(),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn logbf(x: f32) -> f32 {
    logb(x.into()) as f32
}
#[unsafe(no_mangle)]
pub extern "C" fn lround(x: f64) -> i32 {
    libm::round(x) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn lroundf(x: f32) -> i32 {
    libm::roundf(x) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn llround(x: f64) -> i64 {
    libm::round(x) as i64
}
#[unsafe(no_mangle)]
pub extern "C" fn llroundf(x: f32) -> i64 {
    libm::roundf(x) as i64
}
#[unsafe(no_mangle)]
pub extern "C" fn lrint(x: f64) -> i32 {
    libm::rint(x) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn lrintf(x: f32) -> i32 {
    libm::rintf(x) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn llrint(x: f64) -> i64 {
    libm::rint(x) as i64
}
#[unsafe(no_mangle)]
pub extern "C" fn llrintf(x: f32) -> i64 {
    libm::rintf(x) as i64
}
#[unsafe(no_mangle)]
pub extern "C" fn nan(_: *const u8) -> f64 {
    f64::NAN
}

#[repr(C)]
pub struct Quotient<T>(T, T);
#[unsafe(no_mangle)]
pub extern "C" fn div(a: i32, b: i32) -> Quotient<i32> {
    Quotient(a.wrapping_div(b), a.wrapping_rem(b))
}
#[unsafe(no_mangle)]
pub extern "C" fn lldiv(a: i64, b: i64) -> Quotient<i64> {
    Quotient(a.wrapping_div(b), a.wrapping_rem(b))
}
#[unsafe(no_mangle)]
pub extern "C" fn abs(v: i32) -> i32 {
    v.wrapping_abs()
}
#[unsafe(no_mangle)]
pub extern "C" fn llabs(v: i64) -> i64 {
    v.wrapping_abs()
}

// ---- classes de números ----

const SUBNORMAL: i16 = -2;
const NORMAL: i16 = -1;
const ZERO: i16 = 0;
const INFINITE: i16 = 1;
const NAN: i16 = 2;

fn category(c: core::num::FpCategory) -> i16 {
    use core::num::FpCategory as C;
    match c {
        C::Subnormal => SUBNORMAL,
        C::Normal => NORMAL,
        C::Zero => ZERO,
        C::Infinite => INFINITE,
        C::Nan => NAN,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _dclass(x: f64) -> i16 {
    category(x.classify())
}
#[unsafe(no_mangle)]
pub extern "C" fn _fdclass(x: f32) -> i16 {
    category(x.classify())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _dtest(x: *const f64) -> i16 {
    // SAFETY: contrato da função.
    _dclass(unsafe { x.read() })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _fdtest(x: *const f32) -> i16 {
    // SAFETY: idem.
    _fdclass(unsafe { x.read() })
}
#[unsafe(no_mangle)]
pub extern "C" fn _dsign(x: f64) -> i32 {
    if x.is_sign_negative() { 0x8000 } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "C" fn _fdsign(x: f32) -> i32 {
    if x.is_sign_negative() { 0x8000 } else { 0 }
}
/// 1, 2 ou 4: menor, igual ou maior. Zero se não houver ordem.
#[unsafe(no_mangle)]
pub extern "C" fn _dpcomp(x: f64, y: f64) -> i32 {
    x.partial_cmp(&y).map_or(0, |o| 2 << 1 >> (1 - o as i32))
}
#[unsafe(no_mangle)]
pub extern "C" fn _fdpcomp(x: f32, y: f32) -> i32 {
    _dpcomp(x.into(), y.into())
}
#[unsafe(no_mangle)]
pub extern "C" fn _finite(x: f64) -> i32 {
    x.is_finite().into()
}
#[unsafe(no_mangle)]
pub extern "C" fn _isnan(x: f64) -> i32 {
    x.is_nan().into()
}
#[unsafe(no_mangle)]
pub extern "C" fn _finitef(x: f32) -> i32 {
    x.is_finite().into()
}
#[unsafe(no_mangle)]
pub extern "C" fn _isnanf(x: f32) -> i32 {
    x.is_nan().into()
}
#[unsafe(no_mangle)]
pub extern "C" fn _fpclass(x: f64) -> i32 {
    match (_dclass(x), x.is_sign_negative()) {
        (NAN, _) => 2,
        (INFINITE, true) => 4,
        (NORMAL, true) => 8,
        (SUBNORMAL, true) => 0x10,
        (ZERO, true) => 0x20,
        (ZERO, false) => 0x40,
        (SUBNORMAL, false) => 0x80,
        (NORMAL, false) => 0x100,
        _ => 0x200,
    }
}

// ---- controle do processador ----

fn mxcsr() -> u32 {
    let mut v = 0u32;
    // SAFETY: escreve em variável local.
    unsafe { asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack)) };
    v
}
fn set_mxcsr(v: u32) {
    // SAFETY: só os 16 bits definidos são usados.
    unsafe { asm!("ldmxcsr [{}]", in(reg) &(v & 0xffff), options(nostack)) };
}

/// Bits do processador e seus equivalentes no C, na ordem: inválida, denormal, divisão
/// por zero, estouro, perda por ser pequeno demais e inexata.
const FLAGS: [u32; 6] = [0x10, 0x8_0000, 8, 4, 2, 1];
fn to_c(bits: u32) -> u32 {
    (0..6).filter(|i| bits >> i & 1 != 0).map(|i| FLAGS[i]).sum()
}
fn from_c(v: u32) -> u32 {
    (0..6).filter(|&i| v & FLAGS[i] != 0).map(|i| 1 << i).sum()
}
const ROUNDING: u32 = 0x300;
/// Precisão de 53 bits, a única em SSE.
const PRECISION: u32 = 0x1_0000;

fn control() -> u32 {
    let m = mxcsr();
    to_c(m >> 7) | m >> 13 << 8 & ROUNDING | PRECISION
}
#[unsafe(no_mangle)]
pub extern "C" fn _controlfp(new: u32, mask: u32) -> u32 {
    let mask = mask & (ROUNDING | 0x1f); // a máscara de denormais não muda por aqui
    let v = control() & !mask | new & mask;
    set_mxcsr(mxcsr() & 0x3f | from_c(v) << 7 | (v & ROUNDING) << 5 | mxcsr() & 0x8040);
    control()
}
#[unsafe(no_mangle)]
pub extern "C" fn _control87(new: u32, mask: u32) -> u32 {
    _controlfp(new, mask)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _controlfp_s(out: *mut u32, new: u32, mask: u32) -> i32 {
    let v = _controlfp(new, mask);
    if !out.is_null() {
        // SAFETY: contrato da função.
        unsafe { out.write(v) };
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn _statusfp() -> u32 {
    to_c(mxcsr())
}
#[unsafe(no_mangle)]
pub extern "C" fn _clearfp() -> u32 {
    let old = mxcsr();
    set_mxcsr(old & !0x3f);
    to_c(old)
}
#[unsafe(no_mangle)]
pub extern "C" fn _fpreset() {
    set_mxcsr(0x1f80);
    // SAFETY: volta a unidade x87 ao estado inicial.
    unsafe { asm!("fninit", options(nostack, nomem)) };
}
#[unsafe(no_mangle)]
pub extern "C" fn fegetround() -> i32 {
    (control() & ROUNDING) as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn fesetround(mode: i32) -> i32 {
    if mode as u32 & !ROUNDING != 0 {
        return 1;
    }
    _controlfp(mode as u32, ROUNDING);
    0
}
/// `fenv_t`: controle e estado.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fegetenv(out: *mut [u32; 2]) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write([control(), _statusfp()]) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fesetenv(env: *const [u32; 2]) -> i32 {
    // SAFETY: idem.
    let [c, s] = unsafe { env.read() };
    _controlfp(c, u32::MAX);
    set_mxcsr(mxcsr() & !0x3f | from_c(s));
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn feholdexcept(out: *mut [u32; 2]) -> i32 {
    // SAFETY: idem.
    unsafe { fegetenv(out) };
    _clearfp();
    _controlfp(0x1f, 0x1f);
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn feclearexcept(flags: i32) -> i32 {
    set_mxcsr(mxcsr() & !from_c(flags as u32));
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn fetestexcept(flags: i32) -> i32 {
    _statusfp() as i32 & flags
}
/// Modo de arredondamento na numeração de `FLT_ROUNDS`.
#[unsafe(no_mangle)]
pub extern "C" fn __fpe_flt_rounds() -> i32 {
    [1, 3, 2, 0][fegetround() as usize >> 8]
}
#[unsafe(no_mangle)]
pub extern "C" fn scalbn(v: f64, n: i32) -> f64 {
    libm::scalbn(v, n)
}
#[unsafe(no_mangle)]
pub extern "C" fn scalbnf(v: f32, n: i32) -> f32 {
    libm::scalbnf(v, n)
}
