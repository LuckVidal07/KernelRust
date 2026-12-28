//! `ws2_32.dll` do Fusao: soquetes de TCP e UDP. Quem os guarda é o kernel, e aqui ficam os
//! formatos e os códigos de erro do Windows.
#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod names;
mod sockets;

use apoio::{cstr, wstr};
use core::fmt::Write;
use core::net::{Ipv4Addr, Ipv6Addr};
use core::ptr::null_mut;
use ntabi::status;

apoio::no_cxx!();

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetLastError(code: u32);
    fn GetLastError() -> u32;
    fn SetEvent(h: u64) -> i32;
    fn ResetEvent(h: u64) -> i32;
    fn CloseHandle(h: u64) -> i32;
    fn CreateEventW(security: usize, manual: i32, state: i32, name: *const u16) -> u64;
    fn WaitForMultipleObjectsEx(count: u32, handles: *const u64, all: i32, ms: u32, alertable: i32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn DuplicateHandle(source: u64, h: u64, target: u64, out: *mut u64, access: u32, inherit: i32, options: u32)
    -> i32;
    fn GetProcessHeap() -> u64;
    fn HeapAlloc(heap: u64, flags: u32, n: usize) -> *mut u8;
    fn HeapFree(heap: u64, flags: u32, p: *mut u8) -> i32;
}

mod nt {
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn NtClose(h: u64) -> u32;
        pub fn NtCreateFile(
            out: *mut u64,
            access: u32,
            object: *const [usize; 6],
            iosb: *mut [u64; 2],
            size: *const u64,
            attributes: u32,
            share: u32,
            disposition: u32,
            options: u32,
            ea: usize,
            ea_len: u32,
        ) -> u32;
        pub fn NtDeviceIoControlFile(
            file: u64,
            event: u64,
            routine: usize,
            context: usize,
            iosb: *mut [u64; 2],
            code: u32,
            input: usize,
            input_len: u32,
            out: usize,
            out_len: u32,
        ) -> u32;
        pub fn FusaoOpenSocket(out: *mut u64, flags: u32) -> u32;
        pub fn FusaoWaitIo(iosb: usize, deadline: *const i64) -> u32;
    }
}

struct Heap;
// SAFETY: `HeapAlloc` devolve blocos exclusivos, alinhados a 16 bytes; pedidos com
// alinhamento maior são recusados.
unsafe impl core::alloc::GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        if l.align() > 16 {
            return null_mut();
        }
        // SAFETY: chamada simples.
        unsafe { HeapAlloc(GetProcessHeap(), 0, l.size()) }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: core::alloc::Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { HeapFree(GetProcessHeap(), 0, p) };
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

const EFAULT: u32 = 10014;
const EINVAL: u32 = 10022;
const ENOPROTOOPT: u32 = 10042;
const EOPNOTSUPP: u32 = 10045;
const EAFNOSUPPORT: u32 = 10047;
const ENETDOWN: u32 = 10050;
const ENOBUFS: u32 = 10055;
const TYPE_NOT_FOUND: u32 = 10109;
const HOST_NOT_FOUND: u32 = 11001;
const NO_DATA: u32 = 11004;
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
constant! {
    WSACleanup() -> i32 = 0;
    WSAAsyncSelect(u64, usize, u32, i32) -> i32 = fail(EOPNOTSUPP);
    WSAEnumProtocolsW(usize, usize, usize) -> i32 = fail(ENETDOWN);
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
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAWaitForMultipleEvents(
    count: u32,
    handles: *const u64,
    all: i32,
    ms: u32,
    alertable: i32,
) -> u32 {
    // SAFETY: contrato da função.
    unsafe { WaitForMultipleObjectsEx(count, handles, all, ms, alertable) }
}
