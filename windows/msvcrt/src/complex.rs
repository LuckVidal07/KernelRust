//! Números complexos (`_Dcomplex` e `_Fcomplex`). As contas em `float` são feitas em
//! `double`, e `long double` é o mesmo que `double`.

use libm::{atan2, cos, cosh, exp, hypot, log, sin, sinh, sqrt};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Complex {
    re: f64,
    im: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Short {
    re: f32,
    im: f32,
}
impl From<Short> for Complex {
    fn from(z: Short) -> Self {
        c(z.re.into(), z.im.into())
    }
}
impl From<Complex> for Short {
    fn from(z: Complex) -> Self {
        Self { re: z.re as f32, im: z.im as f32 }
    }
}
const fn c(re: f64, im: f64) -> Complex {
    Complex { re, im }
}
fn mul(a: Complex, b: Complex) -> Complex {
    c(a.re * b.re - a.im * b.im, a.re * b.im + a.im * b.re)
}
/// Zero vezes infinito aqui é zero: a parte some, em vez de virar NaN.
fn scale(a: f64, b: f64) -> f64 {
    if b == 0.0 { b } else { a * b }
}

macro_rules! functions {
    ($($name:ident, $short:ident, $long:ident($($z:ident),*) = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($z: Complex),*) -> Complex {
            $value
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $long($($z: Complex),*) -> Complex {
            $value
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $short($($z: Short),*) -> Short {
            $name($($z.into()),*).into()
        }
    )*};
}
functions! {
    cexp, cexpf, cexpl(z) = {
        let r = exp(z.re);
        if z.im == 0.0 { c(r, z.im) } else { c(scale(r, cos(z.im)), scale(r, sin(z.im))) }
    };
    clog, clogf, clogl(z) = c(log(hypot(z.re, z.im)), atan2(z.im, z.re));
    csqrt, csqrtf, csqrtl(z) = {
        let size = hypot(z.re, z.im);
        if size == 0.0 || !size.is_finite() {
            // Zero, infinito e NaN: pela forma polar.
            let r = sqrt(size);
            let half = atan2(z.im, z.re) / 2.0;
            c(scale(r, cos(half)), scale(r, sin(half)))
        } else {
            let t = sqrt((size + z.re.abs()) / 2.0);
            let other = z.im.abs() / (2.0 * t);
            if z.re >= 0.0 { c(t, other.copysign(z.im)) } else { c(other, t.copysign(z.im)) }
        }
    };
    csinh, csinhf, csinhl(z) = c(scale(sinh(z.re), cos(z.im)), scale(cosh(z.re), sin(z.im)));
    ccosh, ccoshf, ccoshl(z) = c(scale(cosh(z.re), cos(z.im)), scale(sinh(z.re), sin(z.im)));
    csin, csinf, csinl(z) = c(scale(cosh(z.im), sin(z.re)), scale(sinh(z.im), cos(z.re)));
    ccos, ccosf, ccosl(z) = c(scale(cosh(z.im), cos(z.re)), -scale(sinh(z.im), sin(z.re)));
    ctanh, ctanhf, ctanhl(z) = if z.re.abs() > 20.0 {
        // Os cossenos hiperbólicos já não cabem ou não importam.
        c(1f64.copysign(z.re), 2.0 * sin(2.0 * z.im) * exp(-2.0 * z.re.abs()))
    } else {
        let (s, k, t) = (sinh(z.re), cos(z.im), sin(z.im));
        let down = s * s + k * k;
        c(s * cosh(z.re) / down, t * k / down)
    };
    ctan, ctanf, ctanl(z) = {
        let t = ctanh(c(-z.im, z.re));
        c(t.im, -t.re)
    };
    cpow, cpowf, cpowl(z, w) = power(z, w);
    conj, conjf, conjl(z) = c(z.re, -z.im);
}

fn power(z: Complex, w: Complex) -> Complex {
    if w.re == 0.0 && w.im == 0.0 {
        return c(1.0, 0.0);
    }
    if z.re == 0.0 && z.im == 0.0 {
        return if w.re > 0.0 && w.im == 0.0 { c(0.0, 0.0) } else { c(f64::NAN, f64::NAN) };
    }
    // Expoentes inteiros pequenos saem exatos por multiplicação.
    let n = w.re as i32;
    if w.im == 0.0 && f64::from(n) == w.re && n.abs() <= 64 {
        let (mut result, mut base, mut left) = (c(1.0, 0.0), z, n.unsigned_abs());
        while left > 0 {
            if left & 1 != 0 {
                result = mul(result, base);
            }
            base = mul(base, base);
            left >>= 1;
        }
        if n > 0 {
            return result;
        }
        let size = result.re * result.re + result.im * result.im;
        return c(result.re / size, -result.im / size);
    }
    cexp(mul(w, clog(z)))
}

macro_rules! parts {
    ($($name:ident, $short:ident, $long:ident($z:ident) = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($z: Complex) -> f64 {
            $value
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $long($z: Complex) -> f64 {
            $value
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $short(z: Short) -> f32 {
            $name(z.into()) as f32
        }
    )*};
}
parts! {
    creal, crealf, creall(z) = z.re;
    cimag, cimagf, cimagl(z) = z.im;
    cabs, cabsf, cabsl(z) = hypot(z.re, z.im);
    carg, cargf, cargl(z) = atan2(z.im, z.re);
}
#[unsafe(no_mangle)]
pub extern "C" fn _cabs(z: Complex) -> f64 {
    cabs(z)
}
