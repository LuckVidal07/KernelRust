//! `ws2_32.dll` do Fusao. Ainda não há rede: a biblioteca inicia, converte endereços e
//! diz que a rede está fora do ar a quem tentar abrir uma conexão.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

use apoio::{cstr, wstr};
use core::fmt::Write;
use core::net::{Ipv4Addr, Ipv6Addr};
use core::ptr::null_mut;

apoio::no_cxx!();

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetLastError(code: u32);
    fn GetLastError() -> u32;
    fn SetEvent(h: u64) -> i32;
    fn ResetEvent(h: u64) -> i32;
    fn CloseHandle(h: u64) -> i32;
    fn CreateEventW(security: usize, manual: i32, state: i32, name: *const u16) -> u64;
}

const EFAULT: u32 = 10014;
const EINVAL: u32 = 10022;
const ENOTSOCK: u32 = 10038;
const EAFNOSUPPORT: u32 = 10047;
const ENETDOWN: u32 = 10050;
const TYPE_NOT_FOUND: u32 = 10109;
const HOST_NOT_FOUND: u32 = 11001;
const NO_RECOVERY: u32 = 11003;
const AF_INET: i32 = 2;
const AF_INET6: i32 = 23;

/// SOCKET_ERROR, com o motivo guardado como último erro.
fn fail(code: u32) -> i32 {
    WSASetLastError(code);
    -1
}

macro_rules! constant {
    ($($name:ident($($arg:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($(_: $arg),*) -> $ret {
            $value
        }
    )*};
}
// Nenhum número é de um soquete, porque nenhum chega a ser criado.
constant! {
    WSACleanup() -> i32 = 0;
    socket(i32, i32, i32) -> u64 = fail(ENETDOWN) as i64 as u64;
    WSASocketW(i32, i32, i32, usize, u32, u32) -> u64 = fail(ENETDOWN) as i64 as u64;
    WSASocketA(i32, i32, i32, usize, u32, u32) -> u64 = fail(ENETDOWN) as i64 as u64;
    accept(u64, usize, usize) -> u64 = fail(ENOTSOCK) as i64 as u64;
    bind(u64, usize, i32) -> i32 = fail(ENOTSOCK);
    closesocket(u64) -> i32 = fail(ENOTSOCK);
    connect(u64, usize, i32) -> i32 = fail(ENOTSOCK);
    getpeername(u64, usize, usize) -> i32 = fail(ENOTSOCK);
    getsockname(u64, usize, usize) -> i32 = fail(ENOTSOCK);
    getsockopt(u64, i32, i32, usize, usize) -> i32 = fail(ENOTSOCK);
    setsockopt(u64, i32, i32, usize, i32) -> i32 = fail(ENOTSOCK);
    ioctlsocket(u64, i32, usize) -> i32 = fail(ENOTSOCK);
    listen(u64, i32) -> i32 = fail(ENOTSOCK);
    recv(u64, usize, i32, i32) -> i32 = fail(ENOTSOCK);
    recvfrom(u64, usize, i32, i32, usize, usize) -> i32 = fail(ENOTSOCK);
    send(u64, usize, i32, i32) -> i32 = fail(ENOTSOCK);
    sendto(u64, usize, i32, i32, usize, i32) -> i32 = fail(ENOTSOCK);
    shutdown(u64, i32) -> i32 = fail(ENOTSOCK);
    select(i32, usize, usize, usize, usize) -> i32 = fail(EINVAL);
    WSAPoll(usize, u32, i32) -> i32 = fail(EINVAL);
    WSAConnect(u64, usize, i32, usize, usize, usize, usize) -> i32 = fail(ENOTSOCK);
    WSADuplicateSocketW(u64, u32, usize) -> i32 = fail(ENOTSOCK);
    WSAEnumNetworkEvents(u64, u64, usize) -> i32 = fail(ENOTSOCK);
    WSAEventSelect(u64, u64, i32) -> i32 = fail(ENOTSOCK);
    WSAAsyncSelect(u64, usize, u32, i32) -> i32 = fail(ENOTSOCK);
    WSAIoctl(u64, u32, usize, u32, usize, u32, usize, usize, usize) -> i32 = fail(ENOTSOCK);
    WSAGetOverlappedResult(u64, usize, usize, i32, usize) -> i32 = { fail(ENOTSOCK); 0 };
    WSARecv(u64, usize, u32, usize, usize, usize, usize) -> i32 = fail(ENOTSOCK);
    WSARecvFrom(u64, usize, u32, usize, usize, usize, usize, usize, usize) -> i32 = fail(ENOTSOCK);
    WSASend(u64, usize, u32, usize, u32, usize, usize) -> i32 = fail(ENOTSOCK);
    WSASendTo(u64, usize, u32, usize, u32, usize, i32, usize, usize) -> i32 = fail(ENOTSOCK);
    WSAEnumProtocolsW(usize, usize, usize) -> i32 = fail(ENETDOWN);
    gethostbyaddr(usize, i32, i32) -> usize = { fail(NO_RECOVERY); 0 };
    gethostbyname(usize) -> usize = { fail(HOST_NOT_FOUND); 0 };
    getprotobyname(usize) -> usize = { fail(NO_RECOVERY); 0 };
    getprotobynumber(i32) -> usize = { fail(NO_RECOVERY); 0 };
    getservbyname(usize, usize) -> usize = { fail(TYPE_NOT_FOUND); 0 };
    getservbyport(i32, usize) -> usize = { fail(TYPE_NOT_FOUND); 0 };
    getnameinfo(usize, i32, usize, u32, usize, u32, i32) -> i32 = NO_RECOVERY as i32;
    freeaddrinfo(usize) -> () = ();
    FreeAddrInfoW(usize) -> () = ();
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getaddrinfo(_: usize, _: usize, _: usize, out: *mut usize) -> i32 {
    // SAFETY: contrato da função.
    unsafe { out.write(0) };
    fail(HOST_NOT_FOUND);
    HOST_NOT_FOUND as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetAddrInfoW(node: usize, service: usize, hints: usize, out: *mut usize) -> i32 {
    // SAFETY: idem.
    unsafe { getaddrinfo(node, service, hints, out) }
}

#[unsafe(no_mangle)]
pub extern "system" fn WSAGetLastError() -> u32 {
    // SAFETY: chamada simples; no Windows também é o mesmo valor.
    unsafe { GetLastError() }
}
#[unsafe(no_mangle)]
pub extern "system" fn WSASetLastError(code: u32) {
    // SAFETY: idem.
    unsafe { SetLastError(code) }
}

/// Aceita qualquer versão pedida e oferece a 2.2. WSADATA tem 408 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAStartup(version: u16, out: *mut u8) -> i32 {
    if out.is_null() {
        return EFAULT as i32;
    }
    // SAFETY: contrato da função.
    unsafe {
        out.write_bytes(0, 408);
        out.cast::<[u16; 2]>().write([if version & 0xff >= 2 { 0x202 } else { version }, 0x202]);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn htons(v: u16) -> u16 {
    v.to_be()
}
#[unsafe(no_mangle)]
pub extern "system" fn ntohs(v: u16) -> u16 {
    v.to_be()
}
#[unsafe(no_mangle)]
pub extern "system" fn htonl(v: u32) -> u32 {
    v.to_be()
}
#[unsafe(no_mangle)]
pub extern "system" fn ntohl(v: u32) -> u32 {
    v.to_be()
}
/// `fd_set`: quantidade e lista.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn __WSAFDIsSet(s: u64, set: *const u64) -> i32 {
    // SAFETY: contrato da função; no máximo 64 itens.
    unsafe {
        let n = set.cast::<u32>().read().min(64) as usize;
        (1..=n).any(|i| set.add(i).read() == s).into()
    }
}

/// Bytes do endereço escrito em `text`, na ordem da rede, e quantos são; zero se o texto
/// não for um endereço.
fn parse(family: i32, text: &[u8]) -> Result<([u8; 16], usize), u32> {
    let text = core::str::from_utf8(text).unwrap_or("");
    let mut out = [0; 16];
    let n = match family {
        AF_INET => text.parse().map_or(0, |a: Ipv4Addr| {
            out[..4].copy_from_slice(&a.octets());
            4
        }),
        AF_INET6 => text.parse().map_or(0, |a: Ipv6Addr| {
            out = a.octets();
            16
        }),
        _ => return Err(EAFNOSUPPORT),
    };
    Ok((out, n))
}
/// 1 se o texto for um endereço, 0 se não for.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn inet_pton(family: i32, text: *const u8, out: *mut u8) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        match parse(family, cstr(text)) {
            Ok((_, 0)) => 0,
            Ok((b, n)) => {
                out.copy_from_nonoverlapping(b.as_ptr(), n);
                1
            }
            Err(e) => fail(e),
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InetPtonW(family: i32, text: *const u16, out: *mut u8) -> i32 {
    let mut b = [0u8; 65];
    // SAFETY: idem; o que passar de 64 não é um endereço.
    unsafe {
        for (to, &c) in b[..64].iter_mut().zip(wstr(text)) {
            *to = u8::try_from(c).unwrap_or(b'?');
        }
        inet_pton(family, b.as_ptr(), out)
    }
}

struct Text {
    data: [u8; 48],
    len: usize,
}
impl Write for Text {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let to = self.data.get_mut(self.len..self.len + s.len()).ok_or(core::fmt::Error)?;
        to.copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}
unsafe fn show(family: i32, address: *const u8) -> Result<Text, u32> {
    let mut t = Text { data: [0; 48], len: 0 };
    // SAFETY: contrato de quem chama: 4 ou 16 bytes, conforme a família.
    let _ = unsafe {
        match family {
            AF_INET => write!(t, "{}", Ipv4Addr::from(address.cast::<[u8; 4]>().read())),
            AF_INET6 => write!(t, "{}", Ipv6Addr::from(address.cast::<[u8; 16]>().read())),
            _ => return Err(EAFNOSUPPORT),
        }
    };
    Ok(t)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn inet_ntop(family: i32, address: *const u8, out: *mut u8, cap: usize) -> *mut u8 {
    // SAFETY: contrato da função.
    unsafe {
        let e = match show(family, address) {
            Ok(t) if t.len < cap => {
                out.copy_from_nonoverlapping(t.data.as_ptr(), t.len);
                out.add(t.len).write(0);
                return out;
            }
            Ok(_) => EINVAL,
            Err(e) => e,
        };
        fail(e);
    }
    null_mut()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn InetNtopW(family: i32, address: *const u8, out: *mut u16, cap: usize) -> *mut u16 {
    let mut b = [0u8; 48];
    // SAFETY: idem.
    unsafe {
        if inet_ntop(family, address, b.as_mut_ptr(), b.len().min(cap)).is_null() {
            return null_mut();
        }
        for (i, &c) in cstr(b.as_ptr()).iter().chain(&[0]).enumerate() {
            out.add(i).write(c.into());
        }
    }
    out
}
/// INADDR_NONE se o texto não for um endereço.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn inet_addr(text: *const u8) -> u32 {
    // SAFETY: idem.
    match parse(AF_INET, unsafe { cstr(text) }) {
        Ok(([a, b, c, d, ..], 4)) => u32::from_ne_bytes([a, b, c, d]),
        _ => u32::MAX,
    }
}
/// O texto vale até a próxima chamada.
#[unsafe(no_mangle)]
pub extern "system" fn inet_ntoa(address: u32) -> *mut u8 {
    static TEXT: apoio::Global<[u8; 16]> = apoio::Global::new([0; 16]);
    let out = TEXT.ptr().cast();
    // SAFETY: o maior endereço tem 15 caracteres.
    unsafe { inet_ntop(AF_INET, address.to_ne_bytes().as_ptr(), out, 16) }
}

const HOST: &[u8] = b"fusao\0";
#[unsafe(no_mangle)]
pub unsafe extern "system" fn gethostname(out: *mut u8, cap: i32) -> i32 {
    if cap < HOST.len() as i32 {
        return fail(EFAULT);
    }
    // SAFETY: contrato da função.
    unsafe { out.copy_from_nonoverlapping(HOST.as_ptr(), HOST.len()) };
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetHostNameW(out: *mut u16, cap: i32) -> i32 {
    if cap < HOST.len() as i32 {
        return fail(EFAULT);
    }
    // SAFETY: idem.
    unsafe { HOST.iter().enumerate().for_each(|(i, &c)| out.add(i).write(c.into())) };
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn WSACreateEvent() -> u64 {
    // SAFETY: chamada simples.
    unsafe { CreateEventW(0, 1, 0, core::ptr::null()) }
}
#[unsafe(no_mangle)]
pub extern "system" fn WSASetEvent(h: u64) -> i32 {
    // SAFETY: idem.
    unsafe { SetEvent(h) }
}
#[unsafe(no_mangle)]
pub extern "system" fn WSAResetEvent(h: u64) -> i32 {
    // SAFETY: idem.
    unsafe { ResetEvent(h) }
}
#[unsafe(no_mangle)]
pub extern "system" fn WSACloseEvent(h: u64) -> i32 {
    // SAFETY: idem.
    unsafe { CloseHandle(h) }
}
