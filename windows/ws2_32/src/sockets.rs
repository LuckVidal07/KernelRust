//! Soquetes: abrir, conectar, trocar dados e esperar, inclusive com `OVERLAPPED`.

use crate::*;
use alloc::vec::Vec;
use core::ptr::null;
use ntabi::net::{self, Poll, PollItem, Request, option, poll};

const IO_INCOMPLETE: u32 = 996;
const IO_PENDING: u32 = 997;
const CURRENT_PROCESS: u64 = u64::MAX;

const SOL_SOCKET: i32 = 0xffff;
const FIONBIO: u32 = 0x8004_667e;
const FIONREAD: u32 = 0x4004_667f;

/// Código da `ws2_32` para um NTSTATUS.
pub fn code_of(s: u32) -> u32 {
    net::ERRORS.iter().find(|e| e.0 == s).map_or(EINVAL, |e| e.1)
}
fn check(s: u32) -> i32 {
    if s >> 30 == 3 || s == status::BUFFER_OVERFLOW { fail(code_of(s)) } else { 0 }
}

struct Notice {
    event: u64,
    routine: usize,
    context: usize,
    block: *mut [u64; 2],
}

unsafe fn control(s: u64, n: &Notice, code: u32, input: (usize, usize), out: (usize, usize)) -> u32 {
    // SAFETY: o kernel confere os endereços; quem chama garante que valem até o fim.
    unsafe {
        nt::NtDeviceIoControlFile(
            s,
            n.event,
            n.routine,
            n.context,
            n.block,
            code,
            input.0,
            input.1 as u32,
            out.0,
            out.1 as u32,
        )
    }
}

/// Uma operação que termina antes de a chamada voltar. Devolve o NTSTATUS e os bytes.
pub fn now<T: ?Sized>(s: u64, code: u32, input: &T, out: (usize, usize)) -> (u32, u32) {
    let mut block = [0; 2];
    let n = Notice { event: 0, routine: 0, context: 0, block: &raw mut block };
    let input = ((&raw const *input).cast::<u8>().addr(), size_of_val(input));
    // SAFETY: as áreas valem durante a chamada, e nada continua depois dela.
    let r = unsafe { control(s, &n, code, input, out) };
    (r, block[1] as u32)
}
fn simple<T>(s: u64, code: u32, input: &T) -> i32 {
    check(now(s, code, input, (0, 0)).0)
}

pub fn get(s: u64, what: u32) -> Result<u32, u32> {
    let mut v = 0u32;
    match now(s, net::GET, &what, ((&raw mut v).addr(), 4)).0 {
        0 => Ok(v),
        e => Err(code_of(e)),
    }
}
fn set(s: u64, what: u32, value: u32) -> i32 {
    simple(s, net::SET, &[what, value])
}

// ---- abrir e fechar ----

fn open(family: i32, kind: i32, protocol: i32, inherit: bool, overlapped: bool) -> u64 {
    const TCP: i32 = 6;
    const UDP: i32 = 17;
    let v6 = match family {
        AF_INET => 0,
        AF_INET6 => 1,
        _ => return fail(EAFNOSUPPORT) as i64 as u64,
    };
    let stream = match (kind, protocol) {
        (1, 0 | TCP) | (0, TCP) => 2,
        (2, 0 | UDP) | (0, UDP) => 0,
        (1 | 2, _) => return fail(10043) as i64 as u64, // WSAEPROTONOSUPPORT
        _ => return fail(10044) as i64 as u64,          // WSAESOCKTNOSUPPORT
    };
    let mut h = 0;
    let flags = v6 | stream | u32::from(inherit) << 2 | u32::from(overlapped) << 3;
    // SAFETY: variável local.
    match unsafe { nt::FusaoOpenSocket(&mut h, flags) } {
        0 => h,
        s => fail(code_of(s)) as i64 as u64,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn socket(family: i32, kind: i32, protocol: i32) -> u64 {
    open(family, kind, protocol, true, true)
}

/// Onde `WSAPROTOCOL_INFOW` guarda o handle copiado para o outro programa.
const RESERVED: usize = 112;
const INFO_W: usize = 628;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSASocketW(
    family: i32,
    kind: i32,
    protocol: i32,
    info: *const u8,
    _group: u32,
    flags: u32,
) -> u64 {
    const OVERLAPPED: u32 = 1;
    const NO_INHERIT: u32 = 0x80;
    if !info.is_null() {
        // SAFETY: contrato da função: veio de `WSADuplicateSocketW`.
        return u64::from(unsafe { info.add(RESERVED).cast::<u32>().read_unaligned() });
    }
    open(family, kind, protocol, flags & NO_INHERIT == 0, flags & OVERLAPPED != 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSASocketA(f: i32, k: i32, p: i32, info: *const u8, g: u32, flags: u32) -> u64 {
    // SAFETY: o começo da estrutura é igual nas duas versões.
    unsafe { WSASocketW(f, k, p, info, g, flags) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSADuplicateSocketW(s: u64, process: u32, info: *mut u8) -> i32 {
    const DUPLICATE: u32 = 0x40;
    const SAME_ACCESS: u32 = 2;
    let kind = match (get(s, option::STREAM), get(s, option::V6)) {
        (Ok(stream), Ok(v6)) => (stream != 0, v6 != 0),
        (Err(e), _) | (_, Err(e)) => return fail(e),
    };
    // SAFETY: contrato da função: a área tem o tamanho da estrutura.
    unsafe {
        let target =
            if process == GetCurrentProcessId() { CURRENT_PROCESS } else { OpenProcess(DUPLICATE, 0, process) };
        let mut h = 0;
        let ok = target != 0 && DuplicateHandle(CURRENT_PROCESS, s, target, &mut h, 0, 0, SAME_ACCESS) != 0;
        if target != 0 && target != CURRENT_PROCESS {
            CloseHandle(target);
        }
        if !ok {
            return fail(EINVAL);
        }
        info.write_bytes(0, INFO_W);
        let family = if kind.1 { AF_INET6 } else { AF_INET };
        let (socktype, protocol) = if kind.0 { (1, 6) } else { (2, 17) };
        for (at, v) in [(72, 2), (76, family), (88, socktype), (92, protocol), (RESERVED, h as i32)] {
            info.add(at).cast::<i32>().write_unaligned(v);
        }
    }
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn closesocket(s: u64) -> i32 {
    if let Err(e) = get(s, option::STREAM) {
        return fail(e);
    }
    // SAFETY: o programa abre mão do soquete.
    check(unsafe { nt::NtClose(s) })
}

// ---- endereços ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn bind(s: u64, name: *const u8, len: i32) -> i32 {
    let mut block = [0; 2];
    let n = Notice { event: 0, routine: 0, context: 0, block: &raw mut block };
    // SAFETY: contrato da função.
    check(unsafe { control(s, &n, net::BIND, (name.addr(), len as usize), (0, 0)) })
}
#[unsafe(no_mangle)]
pub extern "system" fn listen(s: u64, backlog: i32) -> i32 {
    simple(s, net::LISTEN, &backlog)
}
unsafe fn name_of(s: u64, far: u32, out: *mut u8, len: *mut i32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        let (r, n) = now(s, net::NAME, &far, (out.addr(), len.read().max(0) as usize));
        if r == 0 {
            len.write(n as i32);
        }
        check(r)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getsockname(s: u64, out: *mut u8, len: *mut i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { name_of(s, 0, out, len) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getpeername(s: u64, out: *mut u8, len: *mut i32) -> i32 {
    // SAFETY: idem.
    unsafe { name_of(s, 1, out, len) }
}

// ---- conexões ----

#[unsafe(no_mangle)]
pub unsafe extern "system" fn connect(s: u64, name: *const u8, len: i32) -> i32 {
    let r = Request { name: name.addr() as u64, name_len: len as u64, ..Request::default() };
    simple(s, net::CONNECT, &r)
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAConnect(
    s: u64,
    name: *const u8,
    len: i32,
    _: usize,
    _: usize,
    _: usize,
    _: usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { connect(s, name, len) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn accept(s: u64, name: *mut u8, len: *mut i32) -> u64 {
    let mut h = 0u64;
    let r = Request { name: name.addr() as u64, name_len: len.addr() as u64, ..Request::default() };
    match now(s, net::ACCEPT, &r, ((&raw mut h).addr(), 8)).0 {
        0 => h,
        e => fail(code_of(e)) as i64 as u64,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAAccept(s: u64, name: *mut u8, len: *mut i32, condition: usize, _: usize) -> u64 {
    if condition != 0 {
        return fail(EOPNOTSUPP) as i64 as u64;
    }
    // SAFETY: contrato da função.
    unsafe { accept(s, name, len) }
}
#[unsafe(no_mangle)]
pub extern "system" fn shutdown(s: u64, how: i32) -> i32 {
    simple(s, net::SHUTDOWN, &[how, 0])
}

// ---- dados ----

/// `WSABUF`.
type Buffer = [u64; 2];

fn one(data: *const u8, len: i32) -> Buffer {
    [len.max(0) as u64, data.addr() as u64]
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn sendto(s: u64, data: *const u8, len: i32, flags: i32, to: *const u8, n: i32) -> i32 {
    const DONT_ROUTE: i32 = 4;
    if flags & !DONT_ROUTE != 0 {
        return fail(EOPNOTSUPP);
    }
    let b = one(data, len);
    let r = Request {
        buffers: (&raw const b).addr() as u64,
        count: 1,
        name: to.addr() as u64,
        name_len: n as u64,
        ..Request::default()
    };
    let (r, n) = now(s, net::SEND, &r, (0, 0));
    if check(r) < 0 { -1 } else { n as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn send(s: u64, data: *const u8, len: i32, flags: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { sendto(s, data, len, flags, null(), 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn recvfrom(s: u64, data: *mut u8, len: i32, flags: i32, from: *mut u8, n: *mut i32) -> i32 {
    if flags as u32 & !(net::PEEK | net::WAIT_ALL) != 0 {
        return fail(EOPNOTSUPP);
    }
    let b = one(data, len);
    let r = Request {
        buffers: (&raw const b).addr() as u64,
        count: 1,
        flags: flags as u32,
        name: from.addr() as u64,
        name_len: n.addr() as u64,
        ..Request::default()
    };
    let (r, n) = now(s, net::RECEIVE, &r, (0, 0));
    if check(r) < 0 { -1 } else { n as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn recv(s: u64, data: *mut u8, len: i32, flags: i32) -> i32 {
    // SAFETY: contrato da função.
    unsafe { recvfrom(s, data, len, flags, null_mut(), null_mut()) }
}

type Completion = unsafe extern "system" fn(u32, u32, *mut u64, u32);

/// Rotina que o kernel guarda para as do programa.
unsafe extern "system" fn completed(f: Completion, over: *mut u64, _: usize) {
    // SAFETY: o programa mantém `OVERLAPPED` até aqui.
    unsafe {
        let s = over.read() as u32;
        let error = if s >> 30 == 3 || s == status::BUFFER_OVERFLOW { code_of(s) } else { 0 };
        f(error, over.add(1).read() as u32, over, 0);
    }
}

/// Faz uma operação que, com `OVERLAPPED`, pode continuar depois de a chamada voltar.
unsafe fn begin(s: u64, code: u32, mut r: Request, over: *mut u64, routine: usize, done: *mut u32) -> i32 {
    // SAFETY: contrato das funções que chamam esta.
    unsafe {
        if over.is_null() {
            let (r, n) = now(s, code, &r, (0, 0));
            if !done.is_null() {
                done.write(n);
            }
            return check(r);
        }
        r.flags |= net::LATER;
        let event = over.add(3).read();
        let notice = if routine != 0 {
            Notice { event: 0, routine: (completed as *const ()).addr(), context: routine, block: over.cast() }
        } else {
            // O bit mais baixo do evento dispensa o aviso à porta.
            let context = if event & 1 == 0 { over.addr() } else { 0 };
            Notice { event: event & !1, routine: 0, context, block: over.cast() }
        };
        over.write(status::PENDING.into());
        over.add(1).write(0);
        let input = ((&raw const r).addr(), Request::SIZE);
        match control(s, &notice, code, input, (0, 0)) {
            status::PENDING => fail(IO_PENDING),
            s => {
                if !done.is_null() {
                    done.write(over.add(1).read() as u32);
                }
                check(s)
            }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSASendTo(
    s: u64,
    buffers: *const Buffer,
    count: u32,
    done: *mut u32,
    _flags: u32,
    to: *const u8,
    to_len: i32,
    over: *mut u64,
    routine: usize,
) -> i32 {
    let r = Request {
        buffers: buffers.addr() as u64,
        count,
        name: to.addr() as u64,
        name_len: to_len as u64,
        ..Request::default()
    };
    // SAFETY: contrato da função.
    unsafe { begin(s, net::SEND, r, over, routine, done) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSASend(
    s: u64,
    buffers: *const Buffer,
    count: u32,
    done: *mut u32,
    flags: u32,
    over: *mut u64,
    routine: usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { WSASendTo(s, buffers, count, done, flags, null(), 0, over, routine) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSARecvFrom(
    s: u64,
    buffers: *const Buffer,
    count: u32,
    done: *mut u32,
    flags: *mut u32,
    from: *mut u8,
    from_len: *mut i32,
    over: *mut u64,
    routine: usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let asked = if flags.is_null() { 0 } else { flags.read() };
        if asked & !(net::PEEK | net::WAIT_ALL | net::PARTIAL) != 0 {
            return fail(EOPNOTSUPP);
        }
        let r = Request {
            buffers: buffers.addr() as u64,
            count,
            flags: asked & !net::PARTIAL,
            name: from.addr() as u64,
            name_len: from_len.addr() as u64,
            // Depois da chamada, as marcas são as de `WSAGetOverlappedResult`.
            flags_out: if over.is_null() { flags.addr() as u64 } else { 0 },
            ..Request::default()
        };
        begin(s, net::RECEIVE, r, over, routine, done)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSARecv(
    s: u64,
    buffers: *const Buffer,
    count: u32,
    done: *mut u32,
    flags: *mut u32,
    over: *mut u64,
    routine: usize,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe { WSARecvFrom(s, buffers, count, done, flags, null_mut(), null_mut(), over, routine) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAGetOverlappedResult(
    _s: u64,
    over: *mut u64,
    bytes: *mut u32,
    wait: i32,
    flags: *mut u32,
) -> i32 {
    let state = over.cast::<u32>();
    // SAFETY: contrato da função.
    unsafe {
        if state.read_volatile() == status::PENDING {
            if wait == 0 {
                fail(IO_INCOMPLETE);
                return 0;
            }
            nt::FusaoWaitIo(over.addr(), null());
        }
        let s = state.read_volatile();
        bytes.write(over.add(1).read_volatile() as u32);
        flags.write(if s == status::BUFFER_OVERFLOW { net::PARTIAL } else { 0 });
        (check(s) == 0).into()
    }
}

// ---- opções ----

/// Opções iguais nas duas direções.
fn known(level: i32, name: i32) -> Option<u32> {
    Some(match (level, name) {
        (SOL_SOCKET, 4) => option::REUSE,
        (SOL_SOCKET, 8) => option::KEEP_ALIVE,
        (SOL_SOCKET, 0x20) => option::BROADCAST,
        (SOL_SOCKET, 0x1005) => option::SEND_TIME,
        (SOL_SOCKET, 0x1006) => option::RECEIVE_TIME,
        (6, 1) => option::NO_DELAY,
        (41, 27) => option::ONLY_V6,
        _ => return None,
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn setsockopt(s: u64, level: i32, name: i32, value: *const u8, len: i32) -> i32 {
    if value.is_null() && len > 0 {
        return fail(EFAULT);
    }
    let mut b = [0u8; 4];
    // SAFETY: contrato da função.
    unsafe { b.as_mut_ptr().copy_from_nonoverlapping(value, (len.max(0) as usize).min(4)) };
    let v = u32::from_le_bytes(b);
    if let Some(what) = known(level, name) {
        return set(s, what, v);
    }
    if let Err(e) = get(s, option::STREAM) {
        return fail(e);
    }
    match (level, name) {
        // Aqui uma porta em uso já é sempre exclusiva, e as conexões de `AcceptEx` e
        // `ConnectEx` já estão completas.
        (SOL_SOCKET, -5 | 0x700b | 0x7010) => 0,
        // Sugestões que não mudam nada aqui: DONTROUTE, tamanho das filas, tipo de serviço e
        // IP_DONTFRAGMENT.
        (SOL_SOCKET, 0x10 | 0x1001 | 0x1002) | (0, 3 | 14) => 0,
        // O que já é o normal: LINGER e OOBINLINE desligados e DONTLINGER ligado.
        (SOL_SOCKET, 0x80) if v & 0xffff == 0 => 0,
        (SOL_SOCKET, 0x100) if v == 0 => 0,
        (SOL_SOCKET, -129) if v != 0 => 0,
        _ => fail(ENOPROTOOPT),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn getsockopt(s: u64, level: i32, name: i32, out: *mut u8, len: *mut i32) -> i32 {
    const BUFFER: u32 = 128 << 10;
    let value = match (level, name) {
        _ if let Some(what) = known(level, name) => get(s, what),
        (SOL_SOCKET, 2) => get(s, option::LISTENING),
        (SOL_SOCKET, 0x1007) => get(s, option::ERROR).map(|e| if e == 0 { 0 } else { code_of(e) }),
        (SOL_SOCKET, 0x1008) => get(s, option::STREAM).map(|v| 2 - v),
        // Segundos desde a conexão; tudo um se ela não existe.
        (SOL_SOCKET, 0x700c) => get(s, option::CONNECTED).map(|v| if v != 0 { 0 } else { u32::MAX }),
        (SOL_SOCKET, 0x1001 | 0x1002) => get(s, option::STREAM).map(|_| BUFFER),
        (SOL_SOCKET, 0x2003) => get(s, option::STREAM).map(|v| if v != 0 { 0 } else { 65507 }),
        (SOL_SOCKET, -5 | -129) => get(s, option::STREAM).map(|_| 1),
        (SOL_SOCKET, 0x10 | 0x80 | 0x100) => get(s, option::STREAM).map(|_| 0),
        _ => get(s, option::STREAM).and(Err(ENOPROTOOPT)),
    };
    let value = match value {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    // SAFETY: contrato da função.
    unsafe {
        let n = len.read().clamp(0, 4);
        if n == 0 {
            return fail(EFAULT);
        }
        out.copy_from_nonoverlapping(value.to_le_bytes().as_ptr(), n as usize);
        len.write(n);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ioctlsocket(s: u64, command: i32, value: *mut u32) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        match command as u32 {
            FIONBIO => set(s, option::NONBLOCKING, value.read()),
            FIONREAD => match get(s, option::WAITING) {
                Ok(n) => {
                    value.write(n);
                    0
                }
                Err(e) => fail(e),
            },
            _ => fail(EINVAL),
        }
    }
}

// ---- extensões ----

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
const MSWSOCK: [u8; 8] = [0x95, 0xca, 0, 0x80, 0x5f, 0x48, 0xa1, 0x92];
fn extension(id: [u8; 16]) -> Option<usize> {
    const TRANSMIT: [u8; 16] = guid(0xb536_7df0, 0xcbac, 0x11cf, MSWSOCK);
    const ACCEPT: [u8; 16] = guid(0xb536_7df1, 0xcbac, 0x11cf, MSWSOCK);
    const ADDRESSES: [u8; 16] = guid(0xb536_7df2, 0xcbac, 0x11cf, MSWSOCK);
    const CONNECT: [u8; 16] = guid(0x25a2_07b9, 0xddf3, 0x4660, [0x8e, 0xe9, 0x76, 0xe5, 0x8c, 0x74, 0x06, 0x3e]);
    const DISCONNECT: [u8; 16] = guid(0x7fda_2e11, 0x8630, 0x436f, [0xa0, 0x31, 0xf5, 0x36, 0xa6, 0xee, 0xc1, 0x57]);
    Some(match id {
        TRANSMIT => (transmit_file as *const ()).addr(),
        ACCEPT => (accept_ex as *const ()).addr(),
        ADDRESSES => (accept_addresses as *const ()).addr(),
        CONNECT => (connect_ex as *const ()).addr(),
        DISCONNECT => (disconnect_ex as *const ()).addr(),
        _ => return None,
    })
}
unsafe extern "system" fn connect_ex(
    s: u64,
    name: *const u8,
    len: i32,
    _data: *const u8,
    data_len: u32,
    done: *mut u32,
    over: *mut u64,
) -> i32 {
    if over.is_null() || data_len > 0 {
        fail(if over.is_null() { EINVAL } else { EOPNOTSUPP });
        return 0;
    }
    let r = Request { name: name.addr() as u64, name_len: len as u64, ..Request::default() };
    // SAFETY: contrato da função.
    (unsafe { begin(s, net::CONNECT, r, over, 0, done) } == 0).into()
}
/// Só sem esperar pelos primeiros dados.
unsafe extern "system" fn accept_ex(
    s: u64,
    into: u64,
    out: *mut u8,
    data_len: u32,
    near: u32,
    far: u32,
    done: *mut u32,
    over: *mut u64,
) -> i32 {
    // `SOCKADDR_IN6` e os 16 bytes que a documentação pede.
    const ROOM: u32 = 16 + 16;
    if over.is_null() || near < ROOM || far < ROOM || data_len > 0 {
        fail(if data_len > 0 { EOPNOTSUPP } else { EINVAL });
        return 0;
    }
    let r = Request {
        socket: into,
        local: out.addr() as u64,
        name: (out.addr() + near as usize) as u64,
        ..Request::default()
    };
    // SAFETY: contrato da função.
    (unsafe { begin(s, net::ACCEPT, r, over, 0, done) } == 0).into()
}
unsafe extern "system" fn accept_addresses(
    out: *mut u8,
    data_len: u32,
    near: u32,
    _far: u32,
    local: *mut *mut u8,
    local_len: *mut i32,
    remote: *mut *mut u8,
    remote_len: *mut i32,
) {
    // SAFETY: contrato da função: a área veio de `accept_ex`.
    unsafe {
        let first = out.add(data_len as usize);
        for (at, to, len) in [(first, local, local_len), (first.add(near as usize), remote, remote_len)] {
            to.write(at);
            len.write(if at.cast::<u16>().read_unaligned() == AF_INET6 as u16 { 28 } else { 16 });
        }
    }
}
/// O soquete não pode ser usado de novo depois.
unsafe extern "system" fn disconnect_ex(s: u64, over: *mut u64, flags: u32, _: u32) -> i32 {
    if flags != 0 {
        fail(EOPNOTSUPP);
        return 0;
    }
    if over.is_null() {
        return (shutdown(s, 2) == 0).into();
    }
    // SAFETY: contrato da função.
    unsafe {
        let event = over.add(3).read();
        let context = if event & 1 == 0 { over.addr() } else { 0 };
        let n = Notice { event: event & !1, routine: 0, context, block: over.cast() };
        let how = [2u32, 1];
        (check(control(s, &n, net::SHUTDOWN, ((&raw const how).addr(), 8), (0, 0))) == 0).into()
    }
}
extern "system" fn transmit_file(_: u64, _: u64, _: u32, _: u32, _: usize, _: usize, _: u32) -> i32 {
    fail(EOPNOTSUPP);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAIoctl(
    s: u64,
    command: u32,
    input: *const u8,
    input_len: u32,
    out: *mut u8,
    out_len: u32,
    done: *mut u32,
    over: usize,
    _routine: usize,
) -> i32 {
    const FUNCTION: u32 = 0xc800_0006;
    const BASE_HANDLE: u32 = 0x4800_0022;
    const SELECT_HANDLE: u32 = 0x4800_001c;
    const POLL_HANDLE: u32 = 0x4800_001d;
    const UDP_RESET: u32 = 0x9800_000c;
    const FAST_LOOPBACK: u32 = 0x9800_0010;
    if let Err(e) = get(s, option::STREAM) {
        return fail(e);
    }
    if over != 0 {
        return fail(EOPNOTSUPP);
    }
    // SAFETY: contrato da função.
    unsafe {
        let value = if input_len >= 4 { input.cast::<u32>().read_unaligned() } else { 0 };
        let answer = match command {
            FUNCTION if input_len >= 16 => extension(input.cast::<[u8; 16]>().read()).ok_or(EOPNOTSUPP),
            BASE_HANDLE | SELECT_HANDLE | POLL_HANDLE => Ok(s as usize),
            FIONBIO if input_len >= 4 => return set(s, option::NONBLOCKING, value),
            FIONREAD if out_len >= 4 => {
                done.write(4);
                return ioctlsocket(s, FIONREAD as i32, out.cast());
            }
            // Um destino UDP que não existe já não causa erro aqui.
            UDP_RESET if value == 0 => return 0,
            FAST_LOOPBACK => return 0, // uma sugestão
            _ => Err(EOPNOTSUPP),
        };
        match answer {
            Ok(v) if out_len >= 8 => {
                out.cast::<usize>().write_unaligned(v);
                done.write(8);
                0
            }
            Ok(_) => fail(EFAULT),
            Err(e) => fail(e),
        }
    }
}

// ---- esperar por vários ----

/// Espera por `items`, com prazo em unidades de 100 ns ou para sempre. O kernel devolve os
/// que têm algo, com o que têm.
fn wait(items: Vec<PollItem>, time: Option<u64>) -> Result<Vec<PollItem>, u32> {
    let first = items.first().ok_or(EINVAL)?.socket;
    let mut b: Vec<u64> = Vec::with_capacity(2 + items.len() * 2);
    // Relativo é negativo; o menor número espera para sempre.
    b.push(time.map_or(i64::MIN, |t| -(t.min(i64::MAX as u64) as i64)) as u64);
    b.push(items.len() as u64);
    for i in &items {
        b.extend([i.socket, i.events.into()]);
    }
    let mut block = [0; 2];
    let n = Notice { event: 0, routine: 0, context: 0, block: &raw mut block };
    let area = (b.as_mut_ptr().expose_provenance(), b.len() * 8);
    // SAFETY: a mesma área serve de entrada e de saída, como em `AFD_POLL_INFO`.
    match unsafe { control(first, &n, net::POLL, area, area) } {
        status::SUCCESS => {}
        status::TIMEOUT => return Ok(Vec::new()),
        s => return Err(code_of(s)),
    }
    const { assert!(size_of::<Poll>() == 16 && size_of::<PollItem>() == 16) };
    let count = b[1] as u32 as usize;
    Ok(b[2..].chunks(2).take(count).map(|c| PollItem { socket: c[0], events: c[1] as u32, status: 0 }).collect())
}

/// Soquetes de um `fd_set`, que podem passar dos 64 de costume.
unsafe fn members<'a>(set: *const u64) -> &'a [u64] {
    if set.is_null() {
        return &[];
    }
    // SAFETY: contrato de `select`: a quantidade vem antes dos soquetes.
    unsafe { core::slice::from_raw_parts(set.add(1), set.cast::<u32>().read() as usize) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn select(
    _: i32,
    read: *mut u64,
    write: *mut u64,
    except: *mut u64,
    time: *const [i32; 2],
) -> i32 {
    let sets = [
        (read, poll::RECEIVE | poll::ACCEPT | poll::DISCONNECT | poll::ABORT),
        (write, poll::SEND),
        (except, poll::CONNECT_FAIL),
    ];
    let mut items: Vec<PollItem> = Vec::new();
    // SAFETY: contrato da função.
    unsafe {
        for (set, events) in sets {
            for &s in members(set) {
                match items.iter_mut().find(|i| i.socket == s) {
                    Some(i) => i.events |= events,
                    None => items.push(PollItem { socket: s, events, status: 0 }),
                }
            }
        }
        let time = (!time.is_null()).then(|| {
            let [s, us] = time.read();
            (s.max(0) as u64 * 1_000_000 + us.max(0) as u64) * 10
        });
        let found = match wait(items, time) {
            Ok(f) => f,
            Err(e) => return fail(e),
        };
        let mut total = 0;
        for (set, events) in sets {
            if set.is_null() {
                continue;
            }
            let mut n = 0;
            for i in 0..members(set).len() {
                let s = set.add(1 + i).read();
                if found.iter().any(|f| f.socket == s && f.events & events != 0) {
                    set.add(1 + n).write(s);
                    n += 1;
                }
            }
            set.cast::<u32>().write(n as u32);
            total += n;
        }
        total as i32
    }
}

/// `WSAPOLLFD`.
#[repr(C)]
pub struct PollFd {
    socket: u64,
    events: i16,
    found: i16,
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAPoll(list: *mut PollFd, count: u32, ms: i32) -> i32 {
    const READ: i16 = 0x100;
    const WRITE: i16 = 0x10;
    const ERROR: i16 = 1;
    const HANGUP: i16 = 2;
    const INVALID: i16 = 4;
    // SAFETY: contrato da função.
    let list = unsafe { core::slice::from_raw_parts_mut(list, count as usize) };
    let mut items = Vec::new();
    let mut total = 0;
    for p in list.iter_mut() {
        p.found = 0;
        // Um número negativo pede para ser ignorado.
        if p.socket as i64 >= 0 {
            if get(p.socket, option::STREAM).is_err() {
                p.found = INVALID;
                total += 1;
                continue;
            }
            let events = poll::DISCONNECT
                | poll::ABORT
                | poll::CONNECT_FAIL
                | if p.events & READ != 0 { poll::RECEIVE | poll::ACCEPT } else { 0 }
                | if p.events & WRITE != 0 { poll::SEND } else { 0 };
            items.push(PollItem { socket: p.socket, events, status: 0 });
        }
    }
    let time = if total > 0 { Some(0) } else { u64::try_from(ms).ok().map(|ms| ms * 10_000) };
    if items.is_empty() {
        return if total > 0 { total } else { fail(EINVAL) };
    }
    let found = match wait(items, time) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    for p in list.iter_mut().filter(|p| p.found == 0) {
        let Some(f) = found.iter().find(|f| f.socket == p.socket) else { continue };
        let on = |events, bits| if f.events & events != 0 { bits } else { 0 };
        p.found = on(poll::RECEIVE | poll::ACCEPT, READ)
            | on(poll::SEND, WRITE)
            | on(poll::DISCONNECT, HANGUP)
            | on(poll::ABORT | poll::CONNECT_FAIL, HANGUP | ERROR);
        total += i32::from(p.found != 0);
    }
    total
}

#[unsafe(no_mangle)]
pub extern "system" fn WSAEventSelect(s: u64, h: u64, events: i32) -> i32 {
    simple(s, net::WATCH, &[h, events as u32 as u64])
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WSAEnumNetworkEvents(s: u64, h: u64, out: *mut [i32; 11]) -> i32 {
    let r = check(now(s, net::EVENTS, &h, (out.addr(), 44)).0);
    if r == 0 {
        // SAFETY: contrato da função: o kernel preencheu a área.
        let errors = unsafe { &mut (&mut *out)[1..] };
        errors.iter_mut().filter(|e| **e != 0).for_each(|e| *e = code_of(*e as u32) as i32);
    }
    r
}
