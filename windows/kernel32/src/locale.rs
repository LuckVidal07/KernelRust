//! Idioma, classificação de caracteres, comparação de textos e mensagens de erro. A única
//! localidade é a invariante, com nomes em inglês.

use crate::file::widen;
use crate::*;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::cmp::Ordering;

const UTF8: u32 = 65001;

#[unsafe(no_mangle)]
pub extern "system" fn GetOEMCP() -> u32 {
    UTF8
}
#[unsafe(no_mangle)]
pub extern "system" fn IsValidCodePage(cp: u32) -> i32 {
    text::Page::new(cp).is_some().into()
}
/// CPINFO: bytes por caractere, caractere padrão e bytes iniciais, que o UTF-8 não tem.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCPInfo(cp: u32, out: *mut u8) -> i32 {
    let Some(page) = text::Page::new(cp) else { return fail(error::INVALID_PARAMETER) };
    // SAFETY: contrato da função: 20 bytes.
    unsafe {
        out.write_bytes(0, 20);
        out.cast::<u32>().write(if page == text::Page::Utf8 { 4 } else { 1 });
        out.add(4).write(b'?');
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCPInfoExW(cp: u32, _flags: u32, out: *mut u8) -> i32 {
    // SAFETY: idem; depois vêm o caractere padrão, a página e um nome de 260 unidades.
    unsafe {
        if GetCPInfo(cp, out) == 0 {
            return FALSE;
        }
        out.add(20).write_bytes(0, 8 + 520);
        out.add(20).cast::<u16>().write(u16::from(b'?'));
        out.add(24).cast::<u32>().write(cp);
    }
    TRUE
}

/// Bits de CT_CTYPE1.
fn class(c: char) -> u16 {
    let mut v = 0;
    let mut set = |on: bool, bit: u16| v |= if on { bit } else { 0 };
    set(c.is_uppercase(), 1);
    set(c.is_lowercase(), 2);
    set(c.is_ascii_digit(), 4);
    set(c.is_whitespace(), 8);
    set(c.is_ascii_punctuation() || matches!(c, '\u{a1}'..='\u{bf}' | '\u{d7}' | '\u{f7}'), 0x10);
    set(c.is_control(), 0x20);
    set(matches!(c, ' ' | '\t' | '\u{a0}'), 0x40);
    set(c.is_ascii_hexdigit(), 0x80);
    set(c.is_alphabetic(), 0x100);
    v | 0x200
}
fn as_char(c: u16) -> char {
    char::from_u32(c.into()).unwrap_or(char::REPLACEMENT_CHARACTER)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStringTypeW(kind: u32, src: *const u16, len: i32, out: *mut u16) -> i32 {
    // SAFETY: contrato da função: `out` tem uma posição por unidade.
    unsafe {
        let Some(s) = text::input(src, len, wstr) else { return fail(error::INVALID_PARAMETER) };
        for (i, &c) in s.iter().enumerate() {
            // Os tipos 2 e 3 (direção e forma de escrita) não têm dados.
            out.add(i).write(if kind == 1 { class(as_char(c)) } else { 0 });
        }
    }
    TRUE
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStringTypeExW(_: u32, kind: u32, src: *const u16, len: i32, out: *mut u16) -> i32 {
    // SAFETY: idem.
    unsafe { GetStringTypeW(kind, src, len, out) }
}

/// Uma unidade em maiúscula ou minúscula, se a conversão couber em uma só.
pub fn upper(c: u16) -> u16 {
    single(as_char(c).to_uppercase(), c)
}
pub fn lower(c: u16) -> u16 {
    single(as_char(c).to_lowercase(), c)
}
fn single(mut to: impl ExactSizeIterator<Item = char>, c: u16) -> u16 {
    if to.len() != 1 || (0xd800..0xe000).contains(&c) {
        return c;
    }
    to.next().and_then(|u| u16::try_from(u32::from(u)).ok()).unwrap_or(c)
}

const LOWERCASE: u32 = 0x100;
const UPPERCASE: u32 = 0x200;
const SORT_KEY: u32 = 0x400;
const IGNORE_CASE: u32 = 1;
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LCMapStringEx(
    _locale: *const u16,
    flags: u32,
    src: *const u16,
    len: i32,
    out: *mut u16,
    cap: i32,
    _version: usize,
    _reserved: usize,
    _handle: usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some(s) = text::input(src, len, wstr) else { return fail(error::INVALID_PARAMETER) };
        if flags & SORT_KEY != 0 {
            // A chave é uma sequência de bytes que se compara na ordem dos textos.
            let units = s.iter().map(|&c| if flags & IGNORE_CASE != 0 { lower(c) } else { c }).filter(|&c| c != 0);
            return text::output(units.flat_map(u16::to_be_bytes).chain([0]), out.cast::<u8>(), cap);
        }
        let units = s.iter().map(|&c| match flags & (LOWERCASE | UPPERCASE) {
            LOWERCASE => lower(c),
            UPPERCASE => upper(c),
            _ => c,
        });
        text::output(units, out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn LCMapStringW(
    _: u32,
    flags: u32,
    src: *const u16,
    len: i32,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { LCMapStringEx(core::ptr::null(), flags, src, len, out, cap, 0, 0, 0) }
}

/// Devolve 1, 2 ou 3: menor, igual ou maior.
unsafe fn compare(a: *const u16, a_len: i32, b: *const u16, b_len: i32, linguistic: bool, fold: bool) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    let text =
        |p: *const u16, n: i32| unsafe { if n < 0 { wstr(p) } else { core::slice::from_raw_parts(p, n as usize) } };
    if a.is_null() || b.is_null() {
        return fail(error::INVALID_PARAMETER);
    }
    let (a, b) = (text(a, a_len), text(b, b_len));
    let by = |f: fn(u16) -> u16| a.iter().map(|&c| f(c)).cmp(b.iter().map(|&c| f(c)));
    let same = |c| c;
    let order = match (linguistic, fold) {
        (_, true) => by(upper),
        // Na ordem de um idioma, a caixa só desempata, com a minúscula antes.
        (true, false) => by(lower).then_with(|| by(same).reverse()),
        (false, false) => by(same),
    };
    match order {
        Ordering::Less => 1,
        Ordering::Equal => 2,
        Ordering::Greater => 3,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CompareStringOrdinal(
    a: *const u16,
    a_len: i32,
    b: *const u16,
    b_len: i32,
    fold: i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { compare(a, a_len, b, b_len, false, fold != 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CompareStringW(
    _: u32,
    flags: u32,
    a: *const u16,
    a_len: i32,
    b: *const u16,
    b_len: i32,
) -> i32 {
    // NORM_IGNORECASE, LINGUISTIC_IGNORECASE
    // SAFETY: idem.
    unsafe { compare(a, a_len, b, b_len, true, flags & 0x11 != 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CompareStringA(
    locale: u32,
    flags: u32,
    a: *const u8,
    a_len: i32,
    b: *const u8,
    b_len: i32,
) -> i32 {
    if a.is_null() || b.is_null() {
        return fail(error::INVALID_PARAMETER);
    }
    // SAFETY: idem.
    unsafe {
        let wide = |p: *const u8, n: i32| {
            let bytes = if n < 0 { apoio::cstr(p) } else { core::slice::from_raw_parts(p, n as usize) };
            alloc::string::String::from_utf8_lossy(bytes).encode_utf16().collect::<alloc::vec::Vec<u16>>()
        };
        let (a, b) = (wide(a, a_len), wide(b, b_len));
        CompareStringW(locale, flags, a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CompareStringEx(
    _: *const u16,
    flags: u32,
    a: *const u16,
    a_len: i32,
    b: *const u16,
    b_len: i32,
    _: usize,
    _: usize,
    _: usize,
) -> i32 {
    // SAFETY: idem.
    unsafe { CompareStringW(0, flags, a, a_len, b, b_len) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcmpW(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, -1, b, -1, true, false) - 2 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcmpA(a: *const u8, b: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { lstrcmpW(widen(a).as_ptr(), widen(b).as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcmpiW(a: *const u16, b: *const u16) -> i32 {
    // SAFETY: idem.
    unsafe { compare(a, -1, b, -1, true, true) - 2 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcmpiA(a: *const u8, b: *const u8) -> i32 {
    // SAFETY: idem.
    unsafe { lstrcmpiW(widen(a).as_ptr(), widen(b).as_ptr()) }
}

const INVARIANT: u32 = 0x7f;
/// O idioma dos menus e das mensagens, no sistema e nos programas que trazem vários: pt-BR.
pub const PORTUGUESE: u16 = 0x416;
macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
constant! {
    GetUserDefaultLCID() -> u32 = INVARIANT;
    GetSystemDefaultLCID() -> u32 = INVARIANT;
    GetThreadLocale() -> u32 = INVARIANT;
    GetUserDefaultLangID() -> u16 = INVARIANT as u16;
    GetSystemDefaultLangID() -> u16 = INVARIANT as u16;
    GetUserDefaultUILanguage() -> u16 = PORTUGUESE;
    LocaleNameToLCID(*const u16, u32) -> u32 = INVARIANT;
    IsValidLocale(u32, u32) -> i32 = TRUE;
    IsValidLocaleName(*const u16) -> i32 = TRUE;
    AreFileApisANSI() -> i32 = TRUE;
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetUserDefaultLocaleName(out: *mut u16, cap: i32) -> i32 {
    if cap < 1 {
        return fail(error::INSUFFICIENT_BUFFER);
    }
    // SAFETY: contrato da função. A localidade invariante tem nome vazio.
    unsafe { out.write(0) };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn EnumSystemLocalesW(f: unsafe extern "system" fn(*const u16) -> i32, _: u32) -> i32 {
    // SAFETY: função do programa, que recebe o número da localidade em hexadecimal.
    unsafe { f("0000007F\0".encode_utf16().collect::<Vec<u16>>().as_ptr()) };
    TRUE
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Texto de um item da localidade (LCTYPE).
fn info(kind: u32) -> Option<&'static str> {
    Some(match kind & 0xffff {
        0x02 | 0x1001 | 0x72 => "Invariant Language (Invariant Country)",
        0x03 | 0x07 => "IVL",
        0x0b | 0x1004 => "65001",
        0x0c | 0x16 => ",",
        0x0e | 0x17 => ".",
        0x0f | 0x18 => ",",
        0x10 => "3;0",
        0x11 | 0x19 => "2",
        0x14 => "\u{a4}",
        0x1d => "/",
        0x1e => ":",
        0x1f => "MM/dd/yyyy",
        0x20 => "dddd, dd MMMM yyyy",
        0x28 => "AM",
        0x29 => "PM",
        0x50 => "",
        0x51 => "-",
        0x59 => "iv",
        0x5a => "IV",
        0x5c => "",
        0x1003 => "HH:mm:ss",
        k @ 0x2a..=0x30 => DAYS[k as usize - 0x2a],
        k @ 0x31..=0x37 => &DAYS[k as usize - 0x31][..3],
        k @ 0x38..=0x43 => MONTHS[k as usize - 0x38],
        k @ 0x44..=0x4f => &MONTHS[k as usize - 0x44][..3],
        _ => return None,
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoW(_: u32, kind: u32, out: *mut u16, cap: i32) -> i32 {
    const AS_NUMBER: u32 = 0x2000_0000;
    let Some(t) = info(kind) else { return fail(1004) }; // ERROR_INVALID_FLAGS
    // SAFETY: contrato da função.
    unsafe {
        if kind & AS_NUMBER != 0 {
            let v: u32 = t.parse().unwrap_or(0);
            return text::output([v as u16, (v >> 16) as u16].into_iter(), out, cap);
        }
        text::output(t.encode_utf16().chain([0]), out, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoEx(_: *const u16, kind: u32, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: idem.
    unsafe { GetLocaleInfoW(0, kind, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLocaleInfoA(_: u32, kind: u32, out: *mut u8, cap: i32) -> i32 {
    // SAFETY: idem.
    match info(kind) {
        Some(t) => unsafe { text::output(t.bytes().chain([0]), out, cap) },
        None => fail(1004),
    }
}

/// Data ou hora pelo modelo do Windows: repetições de `d`, `M`, `y`, `h`, `H`, `m`, `s`
/// e `t`, com texto entre apóstrofos.
unsafe fn moment(system_time: *const [u16; 8], model: *const u16, default: &str, out: *mut u16, cap: i32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    let (t, model): ([u16; 8], Vec<u16>) = unsafe {
        let t = if system_time.is_null() { time::now() } else { system_time.read() };
        (t, if model.is_null() { default.encode_utf16().collect() } else { wstr(model).to_vec() })
    };
    let mut s = alloc::string::String::new();
    let mut i = 0;
    while i < model.len() {
        let c = as_char(model[i]);
        let n = model[i..].iter().take_while(|&&k| k == model[i]).count();
        i += n;
        let mut number = |v: u16| s.push_str(&if n == 1 { alloc::format!("{v}") } else { alloc::format!("{v:02}") });
        match c {
            'd' if n > 2 => {
                let day = DAYS[(usize::from(t[2]) + 6) % 7];
                s.push_str(if n == 3 { &day[..3] } else { day });
            }
            'd' => number(t[3]),
            'M' if n > 2 => {
                let month = MONTHS[usize::from(t[1].clamp(1, 12)) - 1];
                s.push_str(if n == 3 { &month[..3] } else { month });
            }
            'M' => number(t[1]),
            'y' if n > 2 => s.push_str(&alloc::format!("{:04}", t[0])),
            'y' => number(t[0] % 100),
            'H' => number(t[4]),
            'h' => number((t[4] + 11) % 12 + 1),
            'm' => number(t[5]),
            's' => number(t[6]),
            't' => s.push_str(&(if t[4] < 12 { "AM" } else { "PM" })[..n.min(2)]),
            '\'' => {
                let end = model[i..].iter().position(|&k| k == 39).map_or(model.len(), |e| i + e);
                s.extend(model[i..end].iter().map(|&k| as_char(k)));
                i = end + 1;
            }
            c => s.extend(core::iter::repeat_n(c, n)),
        }
    }
    // SAFETY: idem.
    unsafe { text::output(s.encode_utf16().chain([0]), out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDateFormatW(
    _: u32,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // DATE_LONGDATE
    // SAFETY: contrato da função.
    unsafe { moment(t, model, if flags & 2 != 0 { "dddd, dd MMMM yyyy" } else { "MM/dd/yyyy" }, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeFormatW(
    _: u32,
    _: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { moment(t, model, "HH:mm:ss", out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetDateFormatEx(
    _: *const u16,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
    _: *const u16,
) -> i32 {
    // SAFETY: idem.
    unsafe { GetDateFormatW(0, flags, t, model, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetTimeFormatEx(
    _: *const u16,
    flags: u32,
    t: *const [u16; 8],
    model: *const u16,
    out: *mut u16,
    cap: i32,
) -> i32 {
    // SAFETY: idem.
    unsafe { GetTimeFormatW(0, flags, t, model, out, cap) }
}

/// Texto dos erros que as nossas funções devolvem, em inglês para quem pede e em português
/// para os outros.
fn message(code: u32, language: u32) -> Option<&'static str> {
    const ENGLISH: u32 = 9;
    let (en, pt) = match code {
        0 => ("The operation completed successfully.", "A operação foi concluída."),
        1 => ("Incorrect function.", "Função incorreta."),
        2 => ("The system cannot find the file specified.", "O sistema não encontrou o arquivo especificado."),
        3 => ("The system cannot find the path specified.", "O sistema não encontrou o caminho especificado."),
        4 => ("The system cannot open the file.", "O sistema não conseguiu abrir o arquivo."),
        5 => ("Access is denied.", "Acesso negado."),
        6 => ("The handle is invalid.", "O identificador é inválido."),
        8 | 14 => (
            "Not enough memory resources are available to complete this operation.",
            "Não há memória suficiente para concluir esta operação.",
        ),
        13 => ("The data is invalid.", "Os dados são inválidos."),
        15 => ("The system cannot find the drive specified.", "O sistema não encontrou a unidade especificada."),
        18 => ("There are no more files.", "Não há mais arquivos."),
        19 => ("The media is write protected.", "A mídia está protegida contra gravação."),
        32 => (
            "The process cannot access the file because it is being used by another process.",
            "O arquivo está sendo usado por outro processo.",
        ),
        33 => (
            "The process cannot access the file because another process has locked a portion of the file.",
            "Outro processo bloqueou uma parte do arquivo.",
        ),
        38 => ("Reached the end of the file.", "Fim do arquivo."),
        50 => ("The request is not supported.", "Não há suporte para este pedido."),
        53 => ("The network path was not found.", "O caminho de rede não foi encontrado."),
        80 => ("The file exists.", "O arquivo já existe."),
        87 => ("The parameter is incorrect.", "Parâmetro incorreto."),
        109 => ("The pipe has been ended.", "O pipe foi encerrado."),
        112 => ("There is not enough space on the disk.", "Não há espaço suficiente no disco."),
        120 => ("This function is not supported on this system.", "Não há suporte para esta função neste sistema."),
        122 => (
            "The data area passed to a system call is too small.",
            "A área de dados passada para a chamada do sistema é pequena demais.",
        ),
        123 => (
            "The filename, directory name, or volume label syntax is incorrect.",
            "O nome do arquivo, da pasta ou do volume está incorreto.",
        ),
        126 => ("The specified module could not be found.", "O módulo especificado não foi encontrado."),
        127 => ("The specified procedure could not be found.", "O procedimento especificado não foi encontrado."),
        145 => ("The directory is not empty.", "A pasta não está vazia."),
        183 => {
            ("Cannot create a file when that file already exists.", "Não é possível criar um arquivo que já existe.")
        }
        193 => ("%1 is not a valid Win32 application.", "%1 não é um aplicativo Win32 válido."),
        203 => (
            "The system could not find the environment option that was entered.",
            "O sistema não encontrou a variável de ambiente.",
        ),
        206 => ("The filename or extension is too long.", "O nome do arquivo ou a extensão é grande demais."),
        223 => (
            "The file size exceeds the limit allowed and cannot be saved.",
            "O arquivo passa do tamanho permitido e não pode ser salvo.",
        ),
        234 => ("More data is available.", "Há mais dados disponíveis."),
        259 => ("No more data is available.", "Não há mais dados disponíveis."),
        267 => ("The directory name is invalid.", "O nome da pasta é inválido."),
        487 => ("Attempt to access invalid address.", "Tentativa de acesso a um endereço inválido."),
        995 => (
            "The I/O operation has been aborted because of either a thread exit or an application request.",
            "A operação de E/S foi cancelada porque a thread terminou ou o programa pediu.",
        ),
        998 => ("Invalid access to memory location.", "Acesso inválido à memória."),
        1117 => (
            "The request could not be performed because of an I/O device error.",
            "O pedido falhou por causa de um erro no dispositivo de E/S.",
        ),
        1168 => ("Element not found.", "Elemento não encontrado."),
        1392 => (
            "The file or directory is corrupted and unreadable.",
            "O arquivo ou a pasta está corrompido e não pode ser lido.",
        ),
        1460 => ("This operation returned because the timeout period expired.", "A operação passou do tempo limite."),
        10093 => (
            "Either the application has not called WSAStartup, or WSAStartup failed.",
            "O programa não chamou WSAStartup, ou WSAStartup falhou.",
        ),
        _ => return None,
    };
    Some(if language & 0x3ff == ENGLISH { en } else { pt })
}

const ALLOCATE: u32 = 0x100;
const IGNORE_INSERTS: u32 = 0x200;
const FROM_STRING: u32 = 0x400;
const FROM_SYSTEM: u32 = 0x1000;
const ARRAY: u32 = 0x2000;

/// Monta a mensagem. Os marcadores `%1` a `%99` são textos; `args` aponta para eles.
unsafe fn format(flags: u32, model: &[u16], args: usize, wide: bool) -> Vec<u16> {
    let mut out = Vec::new();
    let mut args = args as *const usize;
    if flags & ARRAY == 0 && !args.is_null() {
        // Sem a opção de vetor, `args` aponta para uma `va_list`.
        // SAFETY: contrato de `FormatMessage`.
        args = unsafe { args.read() } as *const usize;
    }
    let mut i = 0;
    while let Some(&c) = model.get(i) {
        i += 1;
        let next = model.get(i).copied().unwrap_or(0);
        if c != u16::from(b'%') || flags & IGNORE_INSERTS != 0 {
            out.push(c);
            continue;
        }
        i += 1;
        match u8::try_from(next).unwrap_or(0) {
            b'0' => break,
            b'n' => out.extend([13, 10]),
            b'1'..=b'9' => {
                let mut n = usize::from(next) - 0x30;
                if let Some(d) = model.get(i).filter(|d| (0x30..0x3a).contains(*d)) {
                    n = n * 10 + usize::from(*d) - 0x30;
                    i += 1;
                }
                // Um formato entre `!` pode seguir; só `%s` e números simples são comuns.
                let mut number = false;
                if model.get(i) == Some(&33)
                    && let Some(end) = model[i + 1..].iter().position(|&k| k == 33)
                {
                    number = model[i + 1..i + 1 + end].last().is_some_and(|&k| k != u16::from(b's'));
                    i += end + 2;
                }
                if args.is_null() {
                    out.extend([c, next]);
                    continue;
                }
                // SAFETY: idem: há tantos argumentos quantos o texto pede.
                unsafe {
                    let v = args.add(n - 1).read();
                    if number {
                        out.extend(alloc::format!("{}", v as u32).encode_utf16());
                    } else if wide {
                        out.extend_from_slice(wstr(v as *const u16));
                    } else {
                        let t = widen(v as *const u8);
                        out.extend_from_slice(&t[..t.len() - 1]);
                    }
                }
            }
            _ => out.push(next),
        }
    }
    out
}

/// Texto do modelo ou do sistema, já montado; `None` se o código for desconhecido.
unsafe fn compose(flags: u32, source: usize, code: u32, language: u32, args: usize, wide: bool) -> Option<Vec<u16>> {
    let model = if flags & FROM_STRING != 0 {
        // SAFETY: contrato de `FormatMessage`.
        unsafe {
            if wide {
                wstr(source as *const u16).to_vec()
            } else {
                let mut t = widen(source as *const u8);
                t.pop();
                t
            }
        }
    } else {
        // Um HRESULT de erro do Windows leva o código na metade baixa.
        let code = if code >> 16 == 0x8007 { code & 0xffff } else { code };
        let t = (flags & FROM_SYSTEM != 0).then(|| message(code, language)).flatten();
        let Some(t) = t else {
            SetLastError(317); // ERROR_MR_MID_NOT_FOUND
            return None;
        };
        t.encode_utf16().chain([13, 10]).collect()
    };
    // SAFETY: idem.
    Some(unsafe { format(flags, &model, args, wide) })
}

unsafe fn deliver<T: Copy + Default>(text: &[T], flags: u32, out: *mut T, cap: u32) -> u32 {
    // SAFETY: contrato de `FormatMessage`: com ALLOCATE, `out` é onde guardar o ponteiro.
    unsafe {
        let mut to = out;
        if flags & ALLOCATE != 0 {
            to = memory::LocalAlloc(0, (text.len() + 1).max(cap as usize) * size_of::<T>()).cast();
            out.cast::<*mut T>().write_unaligned(to);
            if to.is_null() {
                return 0;
            }
        } else if text.len() >= cap as usize {
            return fail(error::INSUFFICIENT_BUFFER) as u32;
        }
        to.copy_from_nonoverlapping(text.as_ptr(), text.len());
        to.add(text.len()).write(T::default());
    }
    text.len() as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FormatMessageW(
    flags: u32,
    source: usize,
    code: u32,
    language: u32,
    out: *mut u16,
    cap: u32,
    args: usize,
) -> u32 {
    // SAFETY: contrato da função.
    unsafe { compose(flags, source, code, language, args, true).map_or(0, |t| deliver(&t, flags, out, cap)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FormatMessageA(
    flags: u32,
    source: usize,
    code: u32,
    language: u32,
    out: *mut u8,
    cap: u32,
    args: usize,
) -> u32 {
    // SAFETY: idem.
    unsafe {
        compose(flags, source, code, language, args, false).map_or(0, |t| deliver(&file::narrow(&t), flags, out, cap))
    }
}

/// Sem depurador, as mensagens de depuração somem, como no Windows.
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringW(_: *const u16) {}
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringA(_: *const u8) {}

/// `lstrcpynW`: copia no máximo `cap - 1` unidades e termina com zero.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcpynW(out: *mut u16, src: *const u16, cap: i32) -> *mut u16 {
    // SAFETY: contrato da função.
    unsafe {
        let s = wstr(src);
        let n = s.len().min((cap.max(1) - 1) as usize);
        out.copy_from_nonoverlapping(s.as_ptr(), n);
        out.add(n).write(0);
    }
    out
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn lstrcpynA(out: *mut u8, src: *const u8, cap: i32) -> *mut u8 {
    // SAFETY: idem.
    unsafe {
        let s = cstr(src);
        let n = s.len().min((cap.max(1) - 1) as usize);
        out.copy_from_nonoverlapping(s.as_ptr(), n);
        out.add(n).write(0);
    }
    out
}
