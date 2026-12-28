//! `crypt32`: a lista de autoridades que assinam os certificados da internet, tirada do mesmo
//! arquivo que os programas Linux usam. A conferência de uma cadeia de certificados ainda não
//! existe, e quem a pede recebe um erro, nunca uma aprovação.

use crate::fail;
use alloc::boxed::Box;
use alloc::vec::Vec;
use apoio::{cstr, wstr};
use core::sync::atomic::{AtomicUsize, Ordering};

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(p: *const u16, a: u32, s: u32, sec: usize, d: u32, f: u32, t: usize) -> usize;
    fn GetFileSizeEx(h: usize, out: *mut i64) -> i32;
    fn ReadFile(h: usize, buf: *mut u8, len: u32, done: *mut u32, over: usize) -> i32;
    pub fn CloseHandle(h: usize) -> i32;
}

const FILE: &str = "C:\\etc\\ssl\\certs\\ca-certificates.crt\0";
const LARGEST: i64 = 8 << 20;
const NOT_FOUND: u32 = 0x8009_2004;
const NOT_SUPPORTED: u32 = 50;
const X509: u32 = 1;

/// `CERT_CONTEXT`. Os certificados da lista duram até o fim do programa; os que ele mesmo
/// cria, também.
#[repr(C)]
pub struct Context {
    encoding: u32,
    data: *const u8,
    len: u32,
    info: *const [u64; 26],
    store: usize,
}
static NO_INFO: [u64; 26] = [0; 26];

#[derive(Default)]
struct Store(Vec<usize>);

fn certificate(der: Vec<u8>) -> usize {
    let len = der.len() as u32;
    let data = Box::leak(der.into_boxed_slice()).as_ptr();
    let c = Context { encoding: X509, data, len, info: &raw const NO_INFO, store: 0 };
    Box::into_raw(Box::new(c)).expose_provenance()
}

/// Um arquivo inteiro, até `largest` bytes. O nome termina em zero.
pub fn read(name: &[u16], largest: i64) -> Option<Vec<u8>> {
    if name.last() != Some(&0) {
        return None;
    }
    // SAFETY: nome terminado em zero e áreas do tamanho informado.
    unsafe {
        let h = CreateFileW(name.as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
        if h == usize::MAX {
            return None;
        }
        let mut size = 0;
        GetFileSizeEx(h, &mut size);
        let mut b = alloc::vec![0; size.clamp(0, largest) as usize];
        let mut done = 0;
        let ok = ReadFile(h, b.as_mut_ptr(), b.len() as u32, &mut done, 0) != 0;
        CloseHandle(h);
        b.truncate(done as usize);
        ok.then_some(b)
    }
}

fn base64(text: &[u8]) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// As autoridades, lidas na primeira vez.
fn roots() -> &'static Store {
    static ROOTS: AtomicUsize = AtomicUsize::new(0);
    const BEGIN: &[u8] = b"-----BEGIN CERTIFICATE-----";
    const END: &[u8] = b"-----END CERTIFICATE-----";
    let known = ROOTS.load(Ordering::Acquire);
    let at = if known != 0 {
        known
    } else {
        let name: Vec<u16> = FILE.encode_utf16().collect();
        let text = read(&name, LARGEST).unwrap_or_default();
        let find =
            |from: usize, what: &[u8]| text[from..].windows(what.len()).position(|w| w == what).map(|i| i + from);
        let mut all = Store::default();
        let mut at = 0;
        while let Some(start) = find(at, BEGIN)
            && let Some(end) = find(start, END)
        {
            all.0.push(certificate(base64(&text[start + BEGIN.len()..end])));
            at = end + END.len();
        }
        let new = Box::into_raw(Box::new(all)).expose_provenance();
        // Outra thread pode ter lido antes; a cópia que sobra fica sem uso.
        ROOTS.compare_exchange(0, new, Ordering::AcqRel, Ordering::Acquire).map_or_else(|other| other, |_| new)
    };
    // SAFETY: guardado acima, nunca muda nem é desfeito.
    unsafe { &*core::ptr::with_exposed_provenance::<Store>(at) }
}

unsafe fn store<'a>(h: usize) -> Option<&'a mut Store> {
    // SAFETY: contrato das funções que chamam esta: veio de `CertOpenStore`, e o programa se
    // coordena para mudar o conteúdo.
    unsafe { core::ptr::with_exposed_provenance_mut::<Store>(h).as_mut() }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertOpenStore(provider: usize, _: u32, _: usize, flags: u32, data: *const u8) -> usize {
    const MEMORY: usize = 2;
    const SYSTEM_A: usize = 9;
    const SYSTEM_W: usize = 10;
    const COLLECTION: usize = 11;
    let root = |c: &mut dyn Iterator<Item = u8>| c.map(|c| c.to_ascii_uppercase()).eq(*b"ROOT");
    // SAFETY: contrato da função: nestes provedores, um nome terminado em zero.
    let wanted = unsafe {
        match provider {
            MEMORY | COLLECTION => false,
            SYSTEM_A => root(&mut cstr(data).iter().copied()),
            SYSTEM_W => root(&mut wstr(data.cast()).iter().map(|&c| u8::try_from(c).unwrap_or(0))),
            _ => {
                fail(NOT_SUPPORTED);
                return 0;
            }
        }
    };
    // As do computador e as do usuário são as mesmas; os outros lugares estão vazios.
    let place = flags >> 16 & 0xff;
    let all = if wanted && matches!(place, 1 | 2) { roots().0.clone() } else { Vec::new() };
    Box::into_raw(Box::new(Store(all))).expose_provenance()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertOpenSystemStoreW(_: usize, name: *const u16) -> usize {
    // SAFETY: contrato da função.
    unsafe { CertOpenStore(10, 0, 0, 1 << 16, name.cast()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertOpenSystemStoreA(_: usize, name: *const u8) -> usize {
    // SAFETY: idem.
    unsafe { CertOpenStore(9, 0, 0, 1 << 16, name) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertCloseStore(h: usize, _: u32) -> i32 {
    // SAFETY: contrato da função. Os certificados continuam valendo.
    unsafe {
        if h != 0 {
            drop(Box::from_raw(core::ptr::with_exposed_provenance_mut::<Store>(h)));
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertAddStoreToCollection(to: usize, from: usize, _: u32, _: u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let (Some(to), Some(from)) = (store(to), store(from)) else { return fail(NOT_FOUND) };
        for &c in &from.0 {
            if !to.0.contains(&c) {
                to.0.push(c);
            }
        }
    }
    1
}
/// O seguinte ao de `last`; nulo depois do último.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertEnumCertificatesInStore(h: usize, last: usize) -> usize {
    // SAFETY: contrato da função.
    let all = unsafe { store(h) }.map_or(&[][..], |s| &s.0);
    let next = if last == 0 { Some(0) } else { all.iter().position(|&c| c == last).map(|i| i + 1) };
    match next.and_then(|i| all.get(i)) {
        Some(&c) => c,
        None => {
            fail(NOT_FOUND);
            0
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertCreateCertificateContext(encoding: u32, data: *const u8, len: u32) -> usize {
    if encoding & X509 == 0 || data.is_null() {
        fail(NOT_SUPPORTED);
        return 0;
    }
    // SAFETY: contrato da função.
    certificate(unsafe { core::slice::from_raw_parts(data, len as usize) }.to_vec())
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertAddCertificateContextToStore(h: usize, c: usize, _: u32, out: *mut usize) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some(s) = store(h) else { return fail(NOT_FOUND) };
        s.0.push(c);
        if !out.is_null() {
            out.write(c);
        }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CertAddEncodedCertificateToStore(
    h: usize,
    encoding: u32,
    data: *const u8,
    len: u32,
    how: u32,
    out: *mut usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        match CertCreateCertificateContext(encoding, data, len) {
            0 => 0,
            c => CertAddCertificateContextToStore(h, c, how, out),
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn CertDuplicateCertificateContext(c: usize) -> usize {
    c
}

fn unsupported() -> i32 {
    fail(NOT_SUPPORTED)
}
macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
constant! {
    CertFreeCertificateContext(usize) -> i32 = 1;
    CertFreeCRLContext(usize) -> i32 = 1;
    CertEnumCRLsInStore(usize, usize) -> usize = { fail(NOT_FOUND); 0 };
    // Nenhum certificado tem uso restrito anotado fora dele.
    CertGetEnhancedKeyUsage(usize, u32, usize, usize) -> i32 = fail(NOT_FOUND);
    CertGetCertificateContextProperty(usize, u32, usize, usize) -> i32 = fail(NOT_FOUND);
    CertSetCertificateContextProperty(usize, u32, u32, usize) -> i32 = unsupported();
    CertFindCertificateInStore(usize, u32, u32, u32, usize, usize) -> usize = { fail(NOT_FOUND); 0 };
    CertCreateCertificateChainEngine(usize, usize) -> i32 = unsupported();
    CertFreeCertificateChainEngine(usize) -> () = ();
    CertGetCertificateChain(usize, usize, usize, usize, usize, u32, usize, usize) -> i32 = unsupported();
    CertFreeCertificateChain(usize) -> () = ();
    CertVerifyCertificateChainPolicy(usize, usize, usize, usize) -> i32 = unsupported();
    CryptProtectData(usize, usize, usize, usize, usize, u32, usize) -> i32 = unsupported();
    CryptUnprotectData(usize, usize, usize, usize, usize, u32, usize) -> i32 = unsupported();
}
