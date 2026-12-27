//! Chamadas de sistema. Os números e formatos são os do Linux x86_64.

use crate::load::STACK_SIZE;
use abi::{Fault as Trap, MemError, Memory, Outcome, Process, Prot, Services, SyscallRegs};
use base::layout::{PAGE, USER_TOP, align_up};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Errno {
    Noent = 2,
    Srch = 3,
    Badf = 9,
    Again = 11,
    Nomem = 12,
    Acces = 13,
    Fault = 14,
    Exist = 17,
    Nodev = 19,
    Inval = 22,
    Notty = 25,
    Spipe = 29,
    Range = 34,
    Nosys = 38,
}
use Errno::*;

impl From<MemError> for Errno {
    fn from(e: MemError) -> Self {
        match e {
            MemError::BadAddress => Fault,
            MemError::Overlap => Exist,
            MemError::OutOfMemory => Nomem,
            MemError::WritableCode => Acces,
        }
    }
}

type Res = Result<u64, Errno>;

const NS: u64 = 1_000_000_000;
/// Maior bloco copiado por vez entre o programa e o kernel.
const CHUNK: usize = 1024;

pub struct LinuxProcess {
    heap_start: u64,
    heap_end: u64,
    /// Entrada, saída e erro. Ainda não há outros arquivos.
    open: [bool; 3],
}

impl LinuxProcess {
    pub fn new(heap_start: u64) -> Self {
        Self { heap_start, heap_end: heap_start, open: [true; 3] }
    }

    fn check_fd(&self, fd: u64) -> Result<(), Errno> {
        // Descritores são `int`: só os 32 bits baixos contam.
        let open = self.open.get(fd as u32 as usize).copied().unwrap_or(false);
        if open { Ok(()) } else { Err(Badf) }
    }

    fn write(&self, fd: u64, mut addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        self.check_fd(fd)?;
        let mut done = 0;
        let mut buf = [0; CHUNK];
        while done < len {
            let n = (len - done).min(CHUNK as u64);
            let part = &mut buf[..n as usize];
            if let Err(e) = sys.memory().read(addr, part) {
                return if done > 0 { Ok(done) } else { Err(e.into()) };
            }
            sys.console_write(part);
            done += n;
            addr += n;
        }
        Ok(done)
    }

    fn writev(&self, fd: u64, iov: u64, count: u64, sys: &mut dyn Services) -> Res {
        self.check_fd(fd)?;
        if count > 1024 {
            return Err(Inval);
        }
        let mut done = 0;
        for i in 0..count {
            let [base, len] = read_words(sys.memory(), iov.checked_add(i * 16).ok_or(Fault)?)?;
            if len == 0 {
                continue;
            }
            match self.write(fd, base, len, sys) {
                Ok(n) => done += n,
                Err(_) if done > 0 => break,
                Err(e) => return Err(e),
            }
        }
        Ok(done)
    }

    fn read(&self, fd: u64, addr: u64, len: u64, sys: &mut dyn Services) -> Res {
        self.check_fd(fd)?;
        if len == 0 {
            return Ok(0);
        }
        let mut buf = [0; CHUNK];
        let n = sys.console_read(&mut buf[..len.min(CHUNK as u64) as usize]);
        sys.memory().write(addr, &buf[..n])?;
        Ok(n as u64)
    }

    fn brk(&mut self, want: u64, mem: &mut dyn Memory) -> u64 {
        if want < self.heap_start || want > USER_TOP {
            return self.heap_end;
        }
        let (old, new) = (align_up(self.heap_end, PAGE), align_up(want, PAGE));
        let ok = if new > old {
            mem.map(old, new - old, Prot::RW).is_ok()
        } else {
            new == old || mem.unmap(new, old - new).is_ok()
        };
        if ok {
            self.heap_end = want;
        }
        self.heap_end
    }

    fn poll(&self, fds: u64, count: u64, timeout: u64, sys: &mut dyn Services) -> Res {
        if count > 64 {
            return Err(Inval);
        }
        if timeout as i32 != 0 {
            return Err(Nosys);
        }
        let mut ready = 0;
        for i in 0..count {
            let at = fds.checked_add(i * 8).ok_or(Fault)?;
            let mut fd = [0; 4];
            sys.memory().read(at, &mut fd)?;
            let fd = i32::from_le_bytes(fd);
            let invalid = fd >= 0 && self.check_fd(fd as u64).is_err();
            let revents: u16 = if invalid { 0x20 } else { 0 }; // POLLNVAL
            ready += u64::from(invalid);
            sys.memory().write(at + 6, &revents.to_le_bytes())?;
        }
        Ok(ready)
    }

    fn fstat(&self, fd: u64, buf: u64, mem: &mut dyn Memory) -> Res {
        self.check_fd(fd)?;
        let mut st = [0u8; 144];
        st[16] = 1; // st_nlink
        st[24..28].copy_from_slice(&0o20620u32.to_le_bytes()); // dispositivo de caracteres
        st[40..48].copy_from_slice(&0x501u64.to_le_bytes()); // /dev/console
        st[56..64].copy_from_slice(&(CHUNK as u64).to_le_bytes()); // st_blksize
        mem.write(buf, &st)?;
        Ok(0)
    }

    fn ioctl(&self, fd: u64, request: u64, arg: u64, sys: &mut dyn Services) -> Res {
        self.check_fd(fd)?;
        match request as u32 {
            // TCGETS: modo linha, com eco.
            0x5401 => {
                let mut t = [0u8; 36];
                for (field, v) in [0x500u32, 0x5, 0xbf, 0x8a3b].into_iter().enumerate() {
                    t[field * 4..][..4].copy_from_slice(&v.to_le_bytes());
                }
                sys.memory().write(arg, &t)?;
            }
            // TIOCGWINSZ
            0x5413 => {
                let (rows, cols) = sys.console_size();
                let mut w = [0u8; 8];
                w[..2].copy_from_slice(&rows.to_le_bytes());
                w[2..4].copy_from_slice(&cols.to_le_bytes());
                sys.memory().write(arg, &w)?;
            }
            _ => return Err(Notty),
        }
        Ok(0)
    }

    fn call(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let (a, b, c, d) = (r.rdi, r.rsi, r.rdx, r.r10);
        match r.rax {
            0 => self.read(a, b, c, sys),
            1 => self.write(a, b, c, sys),
            3 => {
                self.check_fd(a)?;
                self.open[a as u32 as usize] = false;
                Ok(0)
            }
            5 => self.fstat(a, b, sys.memory()),
            7 => self.poll(a, b, c, sys),
            8 => self.check_fd(a).and(Err(Spipe)),
            9 => mmap(r, sys.memory()),
            10 => {
                let prot = prot(c)?;
                if !a.is_multiple_of(PAGE) {
                    return Err(Inval);
                }
                let len = page_len(b)?;
                sys.memory().protect(a, len, prot).map_err(|e| match e {
                    MemError::BadAddress => Nomem,
                    e => e.into(),
                })?;
                Ok(0)
            }
            11 => {
                if !a.is_multiple_of(PAGE) || b == 0 {
                    return Err(Inval);
                }
                sys.memory().unmap(a, page_len(b)?).map_err(|_| Inval)?;
                Ok(0)
            }
            12 => Ok(self.brk(a, sys.memory())),
            // rt_sigaction: aceita, mas nenhum sinal é entregue ainda.
            13 => {
                if a == 0 || a > 64 || d != 8 {
                    return Err(Inval);
                }
                optional(sys.memory(), c, &[0; 32])
            }
            // rt_sigprocmask
            14 => optional(sys.memory(), c, &[0; 8]),
            16 => self.ioctl(a, b, c, sys),
            20 => self.writev(a, b, c, sys),
            24 => {
                sys.yield_now();
                Ok(0)
            }
            28 => Ok(0), // madvise: apenas sugestão
            35 => sleep(a, sys),
            39 | 186 => Ok(sys.pid().into()),
            63 => uname(a, sys.memory()),
            72 => {
                self.check_fd(a)?;
                match b {
                    1 | 2 => Ok(0), // F_GETFD, F_SETFD
                    3 => Ok(2),     // F_GETFL: leitura e escrita
                    _ => Err(Inval),
                }
            }
            79 => {
                if b < 2 {
                    return Err(Range);
                }
                sys.memory().write(a, b"/\0")?;
                Ok(2)
            }
            96 => {
                let t = realtime(sys);
                optional(sys.memory(), a, &pair(t / NS, t % NS / 1000))
            }
            97 => rlimit(a, b, sys.memory()),
            // Sem usuários ainda: tudo é 0. getppid idem.
            102 | 104 | 107 | 108 | 110 => Ok(0),
            131 => optional(sys.memory(), b, &[0; 24]), // sigaltstack
            158 => match a {
                0x1002 if sys.set_tls(b) => Ok(0), // ARCH_SET_FS
                _ => Err(Inval),
            },
            201 => {
                // time
                let t = realtime(sys) / NS;
                optional(sys.memory(), a, &t.to_le_bytes())?;
                Ok(t)
            }
            // futex: com uma só thread, só faz sentido acordar ninguém.
            202 => match b & 0x7f {
                1 => Ok(0),
                0 => {
                    let mut v = [0; 4];
                    sys.memory().read(a, &mut v)?;
                    if u32::from_le_bytes(v) != c as u32 { Err(Again) } else { Err(Nosys) }
                }
                _ => Err(Nosys),
            },
            218 => Ok(sys.pid().into()), // set_tid_address
            228 => {
                let t = clock(a, sys)?;
                sys.memory().write(b, &pair(t / NS, t % NS))?;
                Ok(0)
            }
            229 => {
                clock(a, sys)?;
                optional(sys.memory(), b, &pair(0, 10_000_000))
            }
            230 => {
                clock(a, sys)?;
                if b & 1 != 0 { Err(Nosys) } else { sleep(c, sys) } // TIMER_ABSTIME
            }
            273 => Ok(0), // set_robust_list
            302 => {
                if c != 0 {
                    return Err(Nosys);
                }
                if d == 0 { Ok(0) } else { rlimit(b, d, sys.memory()) }
            }
            318 => getrandom(a, b, sys),
            262 if d & 0x1000 != 0 => self.fstat(a, c, sys.memory()), // AT_EMPTY_PATH
            // Ainda não há sistema de arquivos: nenhum caminho existe.
            2 | 4 | 6 | 21 | 59 | 89 | 257 | 262 | 267 | 269 => Err(Noent),
            // Conhecidas e propositalmente ausentes: mremap, statx e rseq. Os
            // programas têm alternativa para quando faltam.
            25 | 332 | 334 => Err(Nosys),
            n => {
                sys.log_unknown(n);
                Err(Nosys)
            }
        }
    }
}

impl Process for LinuxProcess {
    fn fault_code(&self, fault: Trap) -> i32 {
        128 + match fault {
            Trap::IllegalInstruction => 4,
            Trap::Breakpoint => 5,
            Trap::Alignment => 7,
            Trap::Divide | Trap::Float => 8,
            Trap::Access | Trap::FailFast => 11,
        }
    }

    fn syscall(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        match r.rax {
            60 | 231 => return Outcome::Exit((r.rdi & 0xff) as i32),
            62 | 200 | 234 => {
                // kill, tkill e tgkill: só para o próprio processo.
                let (target, signal) = if r.rax == 234 { (r.rsi, r.rdx) } else { (r.rdi, r.rsi) };
                let own = target as u32 == sys.pid();
                return match signal as u32 {
                    _ if !own => Outcome::Return(-(Srch as i64) as u64),
                    0 => Outcome::Return(0),
                    s @ 1..=64 => Outcome::Exit(128 + s as i32),
                    _ => Outcome::Return(-(Inval as i64) as u64),
                };
            }
            _ => {}
        }
        Outcome::Return(self.call(r, sys).unwrap_or_else(|e| -(e as i64) as u64))
    }
}

fn read_words<const N: usize>(mem: &mut dyn Memory, addr: u64) -> Result<[u64; N], Errno> {
    let mut out = [0; N];
    for (i, w) in out.iter_mut().enumerate() {
        let mut b = [0; 8];
        mem.read(addr.checked_add(i as u64 * 8).ok_or(Fault)?, &mut b)?;
        *w = u64::from_le_bytes(b);
    }
    Ok(out)
}

fn pair(a: u64, b: u64) -> [u8; 16] {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&a.to_le_bytes());
    out[8..].copy_from_slice(&b.to_le_bytes());
    out
}

/// Grava uma resposta que o programa pode dispensar passando ponteiro nulo.
fn optional(mem: &mut dyn Memory, addr: u64, data: &[u8]) -> Res {
    if addr != 0 {
        mem.write(addr, data)?;
    }
    Ok(0)
}

fn page_len(len: u64) -> Result<u64, Errno> {
    if len > USER_TOP { Err(Nomem) } else { Ok(align_up(len, PAGE)) }
}

fn prot(bits: u64) -> Result<Prot, Errno> {
    if bits & !7 != 0 {
        return Err(Inval);
    }
    Ok(Prot { read: bits != 0, write: bits & 2 != 0, exec: bits & 4 != 0 })
}

fn mmap(r: &SyscallRegs, mem: &mut dyn Memory) -> Res {
    const FIXED: u64 = 0x10;
    const ANONYMOUS: u64 = 0x20;
    const FIXED_NOREPLACE: u64 = 0x10_0000;
    let (addr, flags) = (r.rdi, r.r10);
    if r.rsi == 0 {
        return Err(Inval);
    }
    let (len, prot) = (page_len(r.rsi)?, prot(r.rdx)?);
    if flags & ANONYMOUS == 0 {
        return Err(Nodev);
    }
    if flags & (FIXED | FIXED_NOREPLACE) == 0 {
        return Ok(mem.map_anywhere(len, prot)?);
    }
    if !addr.is_multiple_of(PAGE) {
        return Err(Inval);
    }
    if prot.write && prot.exec {
        return Err(Acces);
    }
    if flags & FIXED_NOREPLACE == 0 {
        mem.unmap(addr, len).map_err(|_| Nomem)?;
    }
    mem.map(addr, len, prot).map_err(|e| if e == MemError::BadAddress { Nomem } else { e.into() })?;
    Ok(addr)
}

fn sleep(request: u64, sys: &mut dyn Services) -> Res {
    let [secs, nanos] = read_words(sys.memory(), request)?;
    if secs > i64::MAX as u64 || nanos >= NS {
        return Err(Inval);
    }
    sys.sleep_ns(secs.saturating_mul(NS).saturating_add(nanos));
    Ok(0)
}

fn realtime(sys: &dyn Services) -> u64 {
    sys.boot_time() * NS + sys.uptime_ns()
}

fn clock(id: u64, sys: &dyn Services) -> Res {
    match id as u32 {
        0 | 5 => Ok(realtime(sys)),
        1 | 4 | 6 | 7 => Ok(sys.uptime_ns()),
        _ => Err(Inval),
    }
}

fn uname(buf: u64, mem: &mut dyn Memory) -> Res {
    let mut u = [0u8; 6 * 65];
    // A versão indica o nível de compatibilidade pretendido, não um kernel Linux.
    let fields = ["Linux", "fusao", "5.10.0-fusao", concat!("Fusao ", env!("CARGO_PKG_VERSION")), "x86_64", ""];
    for (slot, s) in u.as_chunks_mut::<65>().0.iter_mut().zip(fields) {
        slot[..s.len()].copy_from_slice(s.as_bytes());
    }
    mem.write(buf, &u)?;
    Ok(0)
}

fn rlimit(resource: u64, buf: u64, mem: &mut dyn Memory) -> Res {
    let v = match resource {
        3 => STACK_SIZE,
        7 => 3, // arquivos abertos
        0..=15 => u64::MAX,
        _ => return Err(Inval),
    };
    mem.write(buf, &pair(v, v))?;
    Ok(0)
}

fn getrandom(addr: u64, len: u64, sys: &mut dyn Services) -> Res {
    let mut buf = [0; 256];
    let part = &mut buf[..len.min(256) as usize];
    // Sem fonte confiável é melhor recusar que entregar bytes previsíveis.
    if !sys.random(part) {
        return Err(Nosys);
    }
    sys.memory().write(addr, part)?;
    Ok(part.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;

    fn call(p: &mut LinuxProcess, sys: &mut Fake, n: u64, a: [u64; 4]) -> i64 {
        let r = SyscallRegs { rax: n, rdi: a[0], rsi: a[1], rdx: a[2], r10: a[3], ..Default::default() };
        match p.syscall(&r, sys) {
            Outcome::Return(v) => v as i64,
            Outcome::Exit(c) => panic!("saiu com {c}"),
        }
    }
    fn err(e: Errno) -> i64 {
        -(e as i64)
    }
    const BUF: u64 = 0x10_0000;
    fn setup() -> (LinuxProcess, Fake) {
        let mut f = Fake::default();
        f.map(BUF, 4 * PAGE, Prot::RW).unwrap();
        (LinuxProcess::new(0x20_0000), f)
    }

    #[test]
    fn write_checks_descriptor_and_pointer() {
        let (mut p, mut s) = setup();
        s.write(BUF, b"oi").unwrap();
        assert_eq!(call(&mut p, &mut s, 1, [1, BUF, 2, 0]), 2);
        assert_eq!(s.output, b"oi");
        assert_eq!(call(&mut p, &mut s, 1, [7, BUF, 2, 0]), err(Badf));
        assert_eq!(call(&mut p, &mut s, 1, [1, 0xffff_8000_0000_0000, 2, 0]), err(Fault));
        assert_eq!(call(&mut p, &mut s, 1, [1, u64::MAX, u64::MAX, 0]), err(Fault));
        // Começa válido e sai do mapeado: devolve só o que foi escrito.
        assert_eq!(call(&mut p, &mut s, 1, [1, BUF + 3 * PAGE, u64::MAX, 0]), PAGE as i64);
        assert_eq!(call(&mut p, &mut s, 3, [1, 0, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 1, [1, BUF, 2, 0]), err(Badf));
    }

    #[test]
    fn writev_joins_and_survives_bad_vectors() {
        let (mut p, mut s) = setup();
        s.write(BUF, b"abcd").unwrap();
        for (i, v) in [BUF, 1, 0, 0, BUF + 1, 3].into_iter().enumerate() {
            s.write(BUF + 64 + i as u64 * 8, &v.to_le_bytes()).unwrap();
        }
        assert_eq!(call(&mut p, &mut s, 20, [1, BUF + 64, 3, 0]), 4);
        assert_eq!(s.output, b"abcd");
        assert_eq!(call(&mut p, &mut s, 20, [1, u64::MAX - 7, 2, 0]), err(Fault));
        assert_eq!(call(&mut p, &mut s, 20, [1, BUF, u64::MAX, 0]), err(Inval));
    }

    #[test]
    fn brk_grows_shrinks_and_refuses() {
        let (mut p, mut s) = setup();
        let start = call(&mut p, &mut s, 12, [0; 4]);
        assert_eq!(call(&mut p, &mut s, 12, [start as u64 + 5000, 0, 0, 0]), start + 5000);
        assert!(s.write(start as u64 + 8191, &[1]).is_ok() && s.write(start as u64 + 8192, &[1]).is_err());
        assert_eq!(call(&mut p, &mut s, 12, [start as u64, 0, 0, 0]), start);
        assert!(s.write(start as u64, &[1]).is_err());
        assert_eq!(call(&mut p, &mut s, 12, [u64::MAX, 0, 0, 0]), start);
    }

    #[test]
    fn mmap_rules() {
        let (mut p, mut s) = setup();
        let anon = 0x22;
        assert_eq!(call(&mut p, &mut s, 9, [0, 0, 3, anon]), err(Inval));
        assert_eq!(call(&mut p, &mut s, 9, [0, u64::MAX, 3, anon]), err(Nomem));
        assert_eq!(call(&mut p, &mut s, 9, [0, 1, 3, 2]), err(Nodev));
        assert_eq!(call(&mut p, &mut s, 9, [0, 1, 7, anon]), err(Acces));
        assert_eq!(call(&mut p, &mut s, 9, [BUF, 1, 3, anon | 0x10_0000]), err(Exist));
        // MAP_FIXED troca o que havia por páginas zeradas, mas só se for válido.
        s.write(BUF, b"x").unwrap();
        assert_eq!(call(&mut p, &mut s, 9, [BUF, 1, 7, anon | 0x10]), err(Acces));
        let mut b = [0];
        s.read(BUF, &mut b).unwrap();
        assert_eq!(b, *b"x");
        assert_eq!(call(&mut p, &mut s, 9, [BUF, 1, 3, anon | 0x10]), BUF as i64);
        s.read(BUF, &mut b).unwrap();
        assert_eq!(b, [0]);
        let at = call(&mut p, &mut s, 9, [0, 1, 1, anon]) as u64;
        assert!(s.read(at, &mut b).is_ok() && s.write(at, &b).is_err());
        assert_eq!(call(&mut p, &mut s, 10, [at, 1, 3, 0]), 0);
        assert!(s.write(at, &b).is_ok());
        assert_eq!(call(&mut p, &mut s, 11, [at, 1, 0, 0]), 0);
        assert!(s.read(at, &mut b).is_err());
    }

    #[test]
    fn unknown_and_random() {
        let (mut p, mut s) = setup();
        assert_eq!(call(&mut p, &mut s, 9999, [0; 4]), err(Nosys));
        assert_eq!(s.unknown, [9999]);
        assert_eq!(call(&mut p, &mut s, 318, [BUF, 16, 0, 0]), err(Nosys));
        assert_eq!(call(&mut p, &mut s, 257, [0; 4]), err(Noent));
    }

    #[test]
    fn exit_codes() {
        let (mut p, mut s) = setup();
        let mut go = |rax, rdi, rsi| p.syscall(&SyscallRegs { rax, rdi, rsi, ..Default::default() }, &mut s);
        assert_eq!(go(231, 0x1ff, 0), Outcome::Exit(255));
        assert_eq!(go(200, 7, 6), Outcome::Exit(134));
        assert_eq!(go(62, 1, 9), Outcome::Return(-3i64 as u64));
    }
}
