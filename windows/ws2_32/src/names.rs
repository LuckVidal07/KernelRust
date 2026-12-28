//! Nomes de computadores, serviços e protocolos.

use crate::sockets::{code_of, now};
use crate::*;
use alloc::string::String;
use alloc::vec::Vec;
use apoio::Global;
use core::net::IpAddr;
use core::ptr::null;
use ntabi::net;

const PASSIVE: i32 = 1;
const CANONICAL: i32 = 2;
const NUMERIC_HOST: i32 = 4;
const NUMERIC_SERVICE: i32 = 8;

/// `ADDRINFOA` e `ADDRINFOW`: só o tipo do texto muda.
#[repr(C)]
pub struct Info {
    flags: i32,
    family: i32,
    kind: i32,
    protocol: i32,
    len: usize,
    canonical: *mut u8,
    address: *mut u8,
    next: *mut Info,
}

/// Número, nome e se é TCP, UDP ou os dois.
const SERVICES: [(u16, &str, u8); 19] = [
    (7, "echo", 3),
    (21, "ftp", 1),
    (22, "ssh", 1),
    (23, "telnet", 1),
    (25, "smtp", 1),
    (53, "domain", 3),
    (80, "http", 1),
    (110, "pop3", 1),
    (123, "ntp", 2),
    (143, "imap", 1),
    (161, "snmp", 2),
    (389, "ldap", 1),
    (443, "https", 3),
    (465, "smtps", 1),
    (587, "submission", 1),
    (993, "imaps", 1),
    (995, "pop3s", 1),
    (1433, "ms-sql-s", 1),
    (3389, "ms-wbt-server", 3),
];
const PROTOCOLS: [(i16, &str); 4] = [(1, "icmp"), (6, "tcp"), (17, "udp"), (41, "ipv6")];

/// Bytes de um `sockaddr`.
fn encode(ip: IpAddr, port: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(28);
    let port = port.to_be_bytes();
    match ip {
        IpAddr::V4(ip) => {
            b.extend((AF_INET as u16).to_le_bytes());
            b.extend(port);
            b.extend(ip.octets());
            b.extend([0; 8]);
        }
        IpAddr::V6(ip) => {
            b.extend((AF_INET6 as u16).to_le_bytes());
            b.extend(port);
            b.extend([0; 4]);
            b.extend(ip.octets());
            b.extend([0; 4]);
        }
    }
    b
}
/// O inverso de `encode`.
unsafe fn decode(at: *const u8, len: usize) -> Option<(IpAddr, u16)> {
    if at.is_null() || len < 16 {
        return None;
    }
    // SAFETY: contrato das funções que chamam esta: há `len` bytes.
    let b = unsafe { core::slice::from_raw_parts(at, len) };
    let port = u16::from_be_bytes([b[2], b[3]]);
    match i32::from(u16::from_le_bytes([b[0], b[1]])) {
        AF_INET => Some((Ipv4Addr::new(b[4], b[5], b[6], b[7]).into(), port)),
        AF_INET6 if len >= 24 => {
            let mut ip = [0; 16];
            ip.copy_from_slice(&b[8..24]);
            Some((Ipv6Addr::from(ip).into(), port))
        }
        _ => None,
    }
}

/// Pergunta ao kernel, que espera a resposta da rede.
fn ask(name: &str, v6: bool) -> Result<Vec<IpAddr>, u32> {
    const MOST: usize = 8;
    /// O dispositivo da rede, aberto uma vez.
    static DEVICE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    use core::sync::atomic::Ordering::SeqCst;
    if name.is_empty() || name.len() > 253 {
        return Err(HOST_NOT_FOUND);
    }
    let mut h = DEVICE.load(SeqCst);
    if h == 0 {
        let path: Vec<u16> = r"\Device\Afd\Nomes".encode_utf16().collect();
        let len = path.len() * 2;
        let text = [len << 16 | len, path.as_ptr().addr()];
        let object = [48, 0, (&raw const text).addr(), 0x40, 0, 0];
        let mut io = [0; 2];
        // SAFETY: estruturas locais, no formato da chamada.
        let s = unsafe { nt::NtCreateFile(&mut h, 0xc010_0000, &object, &mut io, null(), 0, 3, 1, 0x20, 0, 0) };
        if s >> 30 == 3 {
            return Err(code_of(s));
        }
        if let Err(other) = DEVICE.compare_exchange(0, h, SeqCst, SeqCst) {
            // SAFETY: outra thread guardou o dela antes.
            unsafe { CloseHandle(h) };
            h = other;
        }
    }
    let mut input = Vec::with_capacity(1 + name.len());
    input.push(u8::from(v6));
    input.extend(name.as_bytes());
    let mut out = [[0u8; 16]; MOST];
    let (s, n) = now(h, net::RESOLVE, &input[..], ((&raw mut out).addr(), size_of_val(&out)));
    if s != 0 {
        return Err(code_of(s));
    }
    let all = &out[..(n as usize / 16).min(MOST)];
    Ok(all.iter().map(|b| if v6 { Ipv6Addr::from(*b).into() } else { Ipv6Addr::from(*b).to_canonical() }).collect())
}

/// Endereços de um nome ou de um número, só da família pedida.
fn lookup(name: &str, family: i32, numeric: bool) -> Result<Vec<IpAddr>, u32> {
    let fits = |ip: &IpAddr| family == 0 || family == if ip.is_ipv4() { AF_INET } else { AF_INET6 };
    let bare = name.trim_start_matches('[').split(['%', ']']).next().unwrap_or(name);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return if fits(&ip) { Ok(alloc::vec![ip]) } else { Err(HOST_NOT_FOUND) };
    }
    if numeric {
        return Err(HOST_NOT_FOUND);
    }
    // O próprio computador atende pelo nome que `gethostname` dá.
    let name = if name.eq_ignore_ascii_case("fusao") { "localhost" } else { name };
    let v4 = if family == AF_INET6 { Ok(Vec::new()) } else { ask(name, false) };
    if family == AF_INET {
        return v4;
    }
    let v6 = ask(name, true);
    match (v4, v6) {
        (Ok(mut a), Ok(b)) => {
            a.extend(b);
            Ok(a)
        }
        (Ok(a), Err(_)) if !a.is_empty() => Ok(a),
        (Err(_), Ok(b)) if !b.is_empty() => Ok(b),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

fn port_of(service: &str, kind: i32, flags: i32) -> Result<u16, u32> {
    if service.is_empty() {
        return Ok(0);
    }
    if let Ok(p) = service.parse() {
        return Ok(p);
    }
    let wanted = match kind {
        1 => 1,
        2 => 2,
        _ => 3,
    };
    let found = SERVICES.iter().find(|s| s.1.eq_ignore_ascii_case(service) && s.2 & wanted != 0);
    match found {
        Some(s) if flags & NUMERIC_SERVICE == 0 => Ok(s.0),
        _ => Err(TYPE_NOT_FOUND),
    }
}

/// Bloco que `free` devolve. Nulo se faltar memória.
fn block(bytes: &[u8]) -> *mut u8 {
    // SAFETY: a área nova tem o tamanho dos dados.
    unsafe {
        let p = HeapAlloc(GetProcessHeap(), 0, bytes.len());
        if !p.is_null() {
            p.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        }
        p
    }
}

/// `canonical` monta o nome no tipo de texto da função chamada.
unsafe fn find(
    node: Option<String>,
    service: Option<String>,
    hints: *const Info,
    out: *mut *mut Info,
    canonical: impl Fn(&str) -> Vec<u8>,
) -> Result<(), u32> {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        out.write(null_mut());
        let (flags, family, kind, protocol) =
            hints.as_ref().map_or((0, 0, 0, 0), |h| (h.flags, h.family, h.kind, h.protocol));
        if !matches!(family, 0 | AF_INET | AF_INET6) {
            return Err(EAFNOSUPPORT);
        }
        if node.is_none() && service.is_none() {
            return Err(HOST_NOT_FOUND);
        }
        let port = port_of(service.as_deref().unwrap_or(""), kind, flags)?;
        let all = match node.as_deref() {
            Some("") => lookup("localhost", family, false)?,
            Some(name) => lookup(name, family, flags & NUMERIC_HOST != 0)?,
            None => {
                let any = flags & PASSIVE != 0;
                let v6 = if any { Ipv6Addr::UNSPECIFIED } else { Ipv6Addr::LOCALHOST };
                let v4 = if any { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
                let all = [(AF_INET6, IpAddr::V6(v6)), (AF_INET, IpAddr::V4(v4))];
                all.into_iter().filter(|(f, _)| family == 0 || family == *f).map(|(_, ip)| ip).collect()
            }
        };
        let mut last = out;
        for (i, ip) in all.into_iter().enumerate() {
            let address = encode(ip, port);
            let name = if i == 0 && flags & CANONICAL != 0 {
                block(&canonical(node.as_deref().unwrap_or("fusao")))
            } else {
                null_mut()
            };
            let info = Info {
                flags: 0,
                family: if ip.is_ipv4() { AF_INET } else { AF_INET6 },
                kind,
                protocol,
                len: address.len(),
                canonical: name,
                address: null_mut(),
                next: null_mut(),
            };
            // O endereço fica logo depois da estrutura, no mesmo bloco.
            let p = HeapAlloc(GetProcessHeap(), 0, size_of::<Info>() + address.len()).cast::<Info>();
            if p.is_null() {
                freeaddrinfo(out.read());
                out.write(null_mut());
                return Err(ENOBUFS);
            }
            let at = p.add(1).cast::<u8>();
            at.copy_from_nonoverlapping(address.as_ptr(), address.len());
            p.write(Info { address: at, ..info });
            last.write(p);
            last = &raw mut (*p).next;
        }
        if out.read().is_null() { Err(HOST_NOT_FOUND) } else { Ok(()) }
    }
}
fn answer(r: Result<(), u32>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            fail(e);
            e as i32
        }
    }
}

unsafe fn text_a(p: *const u8) -> Option<String> {
    // SAFETY: contrato das funções que chamam esta.
    (!p.is_null()).then(|| String::from_utf8_lossy(unsafe { cstr(p) }).into_owned())
}
unsafe fn text_w(p: *const u16) -> Option<String> {
    // SAFETY: idem.
    (!p.is_null()).then(|| String::from_utf16_lossy(unsafe { wstr(p) }))
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn getaddrinfo(
    node: *const u8,
    service: *const u8,
    hints: *const Info,
    out: *mut *mut Info,
) -> i32 {
    // SAFETY: contrato da função.
    answer(unsafe {
        find(text_a(node), text_a(service), hints, out, |n| {
            let mut b = n.as_bytes().to_vec();
            b.push(0);
            b
        })
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetAddrInfoW(
    node: *const u16,
    service: *const u16,
    hints: *const Info,
    out: *mut *mut Info,
) -> i32 {
    // SAFETY: contrato da função.
    answer(unsafe {
        find(text_w(node), text_w(service), hints, out, |n| wide(n).into_iter().flat_map(u16::to_le_bytes).collect())
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn freeaddrinfo(mut info: *mut Info) {
    // SAFETY: contrato da função: a lista veio de `find`.
    unsafe {
        while !info.is_null() {
            let next = (*info).next;
            if !(*info).canonical.is_null() {
                HeapFree(GetProcessHeap(), 0, (*info).canonical);
            }
            HeapFree(GetProcessHeap(), 0, info.cast());
            info = next;
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn FreeAddrInfoW(info: *mut Info) {
    // SAFETY: idem.
    unsafe { freeaddrinfo(info) }
}

/// Endereço e serviço por extenso, sempre como números: não há busca pelo nome de um
/// endereço.
unsafe fn describe(address: *const u8, len: i32, flags: i32) -> Result<(String, String), u32> {
    const NAME_REQUIRED: i32 = 4;
    // SAFETY: contrato das funções que chamam esta.
    let (ip, port) = unsafe { decode(address, len.max(0) as usize) }.ok_or(EFAULT)?;
    if flags & NAME_REQUIRED != 0 {
        return Err(HOST_NOT_FOUND);
    }
    Ok((alloc::format!("{ip}"), alloc::format!("{port}")))
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getnameinfo(
    address: *const u8,
    len: i32,
    host: *mut u8,
    host_len: u32,
    service: *mut u8,
    service_len: u32,
    flags: i32,
) -> i32 {
    // SAFETY: contrato da função.
    answer(unsafe {
        describe(address, len, flags).and_then(|(h, s)| {
            for (t, out, cap) in [(h, host, host_len), (s, service, service_len)] {
                if !out.is_null() && cap > 0 {
                    if t.len() >= cap as usize {
                        return Err(EFAULT);
                    }
                    out.copy_from_nonoverlapping(t.as_ptr(), t.len());
                    out.add(t.len()).write(0);
                }
            }
            Ok(())
        })
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetNameInfoW(
    address: *const u8,
    len: i32,
    host: *mut u16,
    host_len: u32,
    service: *mut u16,
    service_len: u32,
    flags: i32,
) -> i32 {
    // SAFETY: idem.
    answer(unsafe {
        describe(address, len, flags).and_then(|(h, s)| {
            for (t, out, cap) in [(h, host, host_len), (s, service, service_len)] {
                let t = wide(&t);
                if !out.is_null() && cap > 0 {
                    if t.len() > cap as usize {
                        return Err(EFAULT);
                    }
                    out.copy_from_nonoverlapping(t.as_ptr(), t.len());
                }
            }
            Ok(())
        })
    })
}

// ---- as funções antigas ----

/// Estruturas devolvidas por elas, que valem até a próxima chamada.
struct Old {
    name: [u8; 256],
    addresses: [[u8; 4]; 8],
    list: [usize; 9],
    none: usize,
    host: [usize; 4],
    other: [usize; 4],
}
static OLD: Global<Old> =
    Global::new(Old { name: [0; 256], addresses: [[0; 4]; 8], list: [0; 9], none: 0, host: [0; 4], other: [0; 4] });

fn keep_name(o: &mut Old, name: &str) -> usize {
    let n = name.len().min(o.name.len() - 1);
    o.name[..n].copy_from_slice(&name.as_bytes()[..n]);
    o.name[n] = 0;
    o.name.as_ptr().addr()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gethostbyname(name: *const u8) -> *const usize {
    // SAFETY: contrato da função; o resultado vale até a próxima chamada, e quem a usa de
    // várias threads precisa se coordenar.
    unsafe {
        let name = text_a(name).filter(|n| !n.is_empty()).unwrap_or("localhost".into());
        let all = match lookup(&name, AF_INET, false) {
            Ok(all) => all,
            Err(e) => {
                fail(e);
                return null();
            }
        };
        let o = OLD.get();
        o.list = [0; 9];
        for (i, ip) in all.iter().take(8).enumerate() {
            if let IpAddr::V4(ip) = ip {
                o.addresses[i] = ip.octets();
                o.list[i] = (&raw const o.addresses[i]).addr();
            }
        }
        let name = keep_name(o, &name);
        o.host = [name, (&raw const o.none).addr(), AF_INET as usize | 4 << 16, o.list.as_ptr().addr()];
        o.host.as_ptr()
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn gethostbyaddr(_: usize, _: i32, _: i32) -> *const usize {
    fail(HOST_NOT_FOUND);
    null()
}

fn service(found: Option<&(u16, &str, u8)>, protocol: Option<String>) -> *const usize {
    let Some(s) = found else {
        fail(TYPE_NOT_FOUND);
        return null();
    };
    let udp = protocol.map_or(s.2 == 2, |p| p == "udp");
    // SAFETY: como em `gethostbyname`.
    let o = unsafe { OLD.get() };
    let name = keep_name(o, s.1);
    let protocol = if udp { c"udp" } else { c"tcp" }.as_ptr().addr();
    o.other = [name, (&raw const o.none).addr(), s.0.to_be().into(), protocol];
    // Em 64 bits, o protocolo vem antes da porta.
    o.other.swap(2, 3);
    o.other.as_ptr()
}
fn allows(s: &(u16, &str, u8), protocol: Option<&str>) -> bool {
    match protocol {
        Some("tcp") => s.2 & 1 != 0,
        Some("udp") => s.2 & 2 != 0,
        Some(_) => false,
        None => true,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getservbyname(name: *const u8, protocol: *const u8) -> *const usize {
    // SAFETY: contrato da função.
    let (name, p) = unsafe { (text_a(name).unwrap_or_default(), text_a(protocol)) };
    service(SERVICES.iter().find(|s| s.1.eq_ignore_ascii_case(&name) && allows(s, p.as_deref())), p)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getservbyport(port: i32, protocol: *const u8) -> *const usize {
    // SAFETY: contrato da função.
    let p = unsafe { text_a(protocol) };
    let port = u16::from_be(port as u16);
    service(SERVICES.iter().find(|s| s.0 == port && allows(s, p.as_deref())), p)
}
fn protocol(found: Option<&(i16, &str)>) -> *const usize {
    let Some(p) = found else {
        fail(NO_DATA);
        return null();
    };
    // SAFETY: como em `gethostbyname`.
    let o = unsafe { OLD.get() };
    let name = keep_name(o, p.1);
    o.other = [name, (&raw const o.none).addr(), p.0 as usize, 0];
    o.other.as_ptr()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getprotobyname(name: *const u8) -> *const usize {
    // SAFETY: contrato da função.
    let name = unsafe { text_a(name) }.unwrap_or_default();
    protocol(PROTOCOLS.iter().find(|p| p.1.eq_ignore_ascii_case(&name)))
}
#[unsafe(no_mangle)]
pub extern "system" fn getprotobynumber(n: i32) -> *const usize {
    protocol(PROTOCOLS.iter().find(|p| i32::from(p.0) == n))
}

// ---- endereços por extenso ----

/// Endereço com porta opcional, como `1.2.3.4:80` ou `[::1]:80`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAStringToAddressW(
    text: *const u16,
    family: i32,
    _: usize,
    out: *mut u8,
    len: *mut i32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let text = text_w(text).unwrap_or_default();
        let found = if let Ok(a) = text.parse::<core::net::SocketAddr>() {
            Some((a.ip(), a.port()))
        } else {
            text.parse::<IpAddr>().ok().map(|ip| (ip, 0))
        };
        let Some((ip, port)) = found.filter(|(ip, _)| ip.is_ipv4() == (family == AF_INET)) else { return fail(EINVAL) };
        let b = encode(ip, port);
        if (len.read().max(0) as usize) < b.len() {
            return fail(EFAULT);
        }
        out.copy_from_nonoverlapping(b.as_ptr(), b.len());
        len.write(b.len() as i32);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAAddressToStringW(
    address: *const u8,
    len: u32,
    _: usize,
    out: *mut u16,
    cap: *mut u32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let Some((ip, port)) = decode(address, len as usize) else { return fail(EFAULT) };
        let text =
            if port == 0 { alloc::format!("{ip}") } else { alloc::format!("{}", core::net::SocketAddr::new(ip, port)) };
        let text = wide(&text);
        let room = cap.replace(text.len() as u32) as usize;
        if room < text.len() {
            return fail(EFAULT);
        }
        out.copy_from_nonoverlapping(text.as_ptr(), text.len());
    }
    0
}
