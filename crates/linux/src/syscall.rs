//! Chamadas de sistema. Os números e formatos são os do Linux x86_64.

use crate::files::{At, Table, read_path};
use crate::load::STACK_SIZE;
use crate::memory;
use crate::signals::{self, Actions};
use crate::threads::Threads;
use abi::{Common, ConsoleMode, Fault as Trap, Life, MemError, Memory, Outcome, Process, Prot, Services, SyscallRegs};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::{PAGE, USER_TOP, align_up};
use core::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Errno {
    Perm = 1,
    Noent = 2,
    Srch = 3,
    Intr = 4,
    Io = 5,
    Nxio = 6,
    TooBig = 7,
    Noexec = 8,
    Badf = 9,
    Child = 10,
    Again = 11,
    Nomem = 12,
    Acces = 13,
    Fault = 14,
    Busy = 16,
    Exist = 17,
    Xdev = 18,
    Nodev = 19,
    Notdir = 20,
    Isdir = 21,
    Inval = 22,
    Mfile = 24,
    Notty = 25,
    Fbig = 27,
    Nospc = 28,
    Spipe = 29,
    Pipe = 32,
    Range = 34,
    Nametoolong = 36,
    Nolck = 37,
    Nosys = 38,
    Notempty = 39,
    Libbad = 80,
    Notsock = 88,
    Destaddrreq = 89,
    Msgsize = 90,
    Prototype = 91,
    Noprotoopt = 92,
    Protonosupport = 93,
    Socktnosupport = 94,
    Opnotsupp = 95,
    Afnosupport = 97,
    Addrinuse = 98,
    Addrnotavail = 99,
    Netunreach = 101,
    Connreset = 104,
    Nobufs = 105,
    Isconn = 106,
    Notconn = 107,
    Toomanyrefs = 109,
    Timedout = 110,
    Connrefused = 111,
    Already = 114,
    Inprogress = 115,
    /// Uso interno: a entrada ainda não tem dados, e a chamada deve ser repetida.
    Pending = 0xffff,
    /// Idem, à espera de outro processo.
    Blocked = 0xfffe,
}
use Errno::*;

impl From<MemError> for Errno {
    fn from(e: MemError) -> Self {
        match e {
            MemError::BadAddress => Fault,
            MemError::Overlap => Exist,
            MemError::OutOfMemory => Nomem,
            MemError::WritableCode | MemError::ReadOnly => Acces,
            MemError::Disk => Io,
        }
    }
}

pub type Res = Result<u64, Errno>;

pub const NS: u64 = 1_000_000_000;
/// Maior bloco copiado por vez entre o programa e o kernel.
pub const CHUNK: usize = 1024;

pub struct LinuxProcess {
    pub heap_start: u64,
    pub heap_end: u64,
    pub files: Table,
    pub threads: Threads,
    pub actions: Actions,
    /// Processos criados por este e ainda não recolhidos por `wait`.
    pub children: Vec<Arc<Life>>,
    /// Caminho do próprio programa.
    pub program: String,
    /// Vetor auxiliar entregue ao programa.
    pub auxv: Vec<u8>,
}

/// AT_FDCWD: caminhos relativos partem da pasta atual.
const CWD: u64 = -100i64 as u64;

impl LinuxProcess {
    pub fn new(heap_start: u64, files: Table, program: &str) -> Self {
        Self {
            heap_start,
            heap_end: heap_start,
            files,
            threads: Threads::default(),
            actions: Actions::default(),
            children: Vec::new(),
            program: String::from(program),
            auxv: Vec::new(),
        }
    }

    /// Escreve a partir do que já foi entregue antes de uma espera.
    pub fn write(&mut self, fd: u64, addr: u64, len: u64, at: At, sys: &mut dyn Services) -> Res {
        let t = self.threads.of(sys);
        let result = self.files.write(fd, addr, len, at, &mut t.progress, sys);
        if result == Err(Pipe) {
            self.raise(signals::PIPE, sys);
        }
        result
    }

    /// `readv` e `writev`.
    pub fn vector(&mut self, fd: u64, iov: u64, count: u64, write: bool, sys: &mut dyn Services) -> Res {
        self.files.check(fd)?;
        if count > 1024 {
            return Err(Inval);
        }
        // O que partes anteriores entregaram antes de uma espera não se repete.
        let mut skip = if write { self.threads.of(sys).progress } else { 0 };
        let mut done = 0;
        for i in 0..count {
            let [base, len] = read_words(sys.memory(), iov.checked_add(i * 16).ok_or(Fault)?)?;
            if len == 0 || skip >= len {
                skip -= len.min(skip);
                done += len;
                continue;
            }
            let part = if write {
                let mut before = core::mem::take(&mut skip);
                let part = self.files.write(fd, base, len, At::Current, &mut before, sys);
                match part {
                    Err(Blocked) => {
                        self.threads.of(sys).progress = done + before;
                        return part;
                    }
                    Err(Pipe) if done == 0 => self.raise(signals::PIPE, sys),
                    _ => {}
                }
                part
            } else {
                self.files.read(fd, base, len, At::Current, sys)
            };
            match part {
                Ok(n) => {
                    done += n;
                    if n < len {
                        break;
                    }
                }
                Err(_) if done > 0 => break,
                Err(e) => return Err(e),
            }
        }
        Ok(done)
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

    fn ioctl(&mut self, fd: u64, request: u64, arg: u64, sys: &mut dyn Services) -> Res {
        match request as u32 {
            // FIONBIO: sem espera ou com espera, conforme o número em `arg`.
            0x5421 => {
                let mut on = [0u8; 4];
                sys.memory().read(arg, &mut on)?;
                return self.files.set_nonblocking(fd, on != [0; 4]);
            }
            // FIONCLEX e FIOCLEX: a marca que fecha o arquivo na troca de programa.
            r @ 0x5450..=0x5451 => return self.files.fcntl(fd, 2, (r == 0x5451).into()),
            _ => {}
        }
        if !self.files.is_console(fd)? {
            if request as u32 != 0x541b {
                return Err(Notty);
            }
            let n = self.files.available(fd, sys)?;
            sys.memory().write(arg, &n.to_le_bytes())?;
            return Ok(0);
        }
        const LINES: u32 = 2;
        const ECHO: u32 = 8;
        match request as u32 {
            // TCGETS. Os demais campos descrevem um terminal comum e não mudam.
            0x5401 => {
                let mode = sys.console_mode().with(|m| *m);
                let local = 0x8a31 | if mode.lines { LINES } else { 0 } | if mode.echo { ECHO } else { 0 };
                let mut t = [0u8; 36];
                for (field, v) in [0x500u32, 0x5, 0xbf, local].into_iter().enumerate() {
                    t[field * 4..][..4].copy_from_slice(&v.to_le_bytes());
                }
                t[17..][..7].copy_from_slice(&[3, 28, 127, 21, 4, 0, 1]); // teclas especiais
                sys.memory().write(arg, &t)?;
            }
            // TCSETS, TCSETSW e TCSETSF.
            0x5402..=0x5404 => {
                let mut t = [0u8; 36];
                sys.memory().read(arg, &mut t)?;
                let local = u32::from_le_bytes([t[12], t[13], t[14], t[15]]);
                let mode = ConsoleMode { lines: local & LINES != 0, echo: local & ECHO != 0 };
                sys.console_mode().with(|m| *m = mode);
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
            0 => self.files.read(a, b, c, At::Current, sys),
            1 => self.write(a, b, c, At::Current, sys),
            2 => self.files.open_at(CWD, a, b, sys),
            3 => self.files.close(a, sys),
            4 | 6 => self.files.stat_at(CWD, a, b, sys),
            5 => self.files.fstat(a, b, sys),
            7 | 271 => self.poll(r, sys),
            23 | 270 => self.select(r, sys),
            8 => self.files.seek(a, b, c, sys),
            9 => self.mmap(r, sys),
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
            13 => self.action(a, b, c, d, sys),
            14 => self.mask(a, b, c, d, sys),
            22 => self.files.pipe(a, 0, sys),
            293 => self.files.pipe(a, b, sys),
            62 | 200 | 234 => self.send(r, sys),
            127 => self.pending(a, sys),
            16 => self.ioctl(a, b, c, sys),
            17 | 18 if d > i64::MAX as u64 => Err(Inval),
            17 => self.files.read(a, b, c, At::Offset(d), sys),
            18 => self.write(a, b, c, At::Offset(d), sys),
            19 => self.vector(a, b, c, false, sys),
            20 => self.vector(a, b, c, true, sys),
            21 => self.files.exists(CWD, a, sys),
            24 => {
                sys.yield_now();
                Ok(0)
            }
            26 => self.msync(a, b, c, sys),
            27 => resident(a, b, c, sys.memory()),
            28 => memory::advise(a, b, c, sys.memory()),
            32 => self.files.dup(a, 0, false),
            33 if a as u32 == b as u32 => self.files.check(a).map(|_| b),
            33 => self.files.dup_to(a, b, false, sys),
            39 => Ok(sys.pid().into()),
            186 => Ok(sys.thread().into()),
            63 => uname(a, sys.memory()),
            72 if matches!(b, 5..=7 | 36..=38) => self.files.lock(a, b, c, sys),
            72 => self.files.fcntl(a, b, c),
            73 => self.files.flock(a, b, sys),
            221 => self.files.check(a).map(|_| 0), // fadvise
            74 | 75 | 306 => {
                self.files.check(a)?;
                sys.memory().flush(0, USER_TOP)?;
                sys.files().sync()?;
                Ok(0)
            }
            76 => self.files.truncate(a, b, sys),
            77 => self.files.ftruncate(a, b, sys),
            79 => self.files.getcwd(a, b, sys.memory()),
            80 => self.files.chdir(a, sys),
            81 => self.files.fchdir(a),
            82 => self.files.rename([CWD, a, CWD, b], 0, sys),
            83 => self.files.mkdir(CWD, a, sys),
            84 => self.files.unlink(CWD, a, true, sys),
            85 => self.files.open_at(CWD, a, 0o1101, sys), // creat
            87 => self.files.unlink(CWD, a, false, sys),
            86 => self.files.link([CWD, a, CWD, b], sys),
            265 => self.files.link([a, b, c, d], sys),
            88 | 266 => Err(Perm), // atalhos: FAT não tem
            89 => self.files.readlink(CWD, a, b, c, &self.program, sys),
            // chmod e chown: aceitas sem efeito, porque FAT não guarda donos nem
            // permissões.
            90 | 92 | 94 => self.files.exists(CWD, a, sys),
            91 | 93 => self.files.check(a).map(|_| 0),
            260 | 268 => self.files.exists(a, b, sys),
            95 => Ok(0o22),
            132 | 235 | 261 | 280 => {
                let (dir, path, times) = if r.rax < 260 { (CWD, a, b) } else { (a, b, c) };
                match (r.rax, times) {
                    (132, 1..) => Err(Nosys), // utime usa outro formato
                    (280, _) => self.files.set_times(dir, path, times, NS, sys),
                    _ => self.files.set_times(dir, path, times, 1_000_000, sys),
                }
            }
            96 => {
                let t = realtime(sys);
                optional(sys.memory(), a, &pair(t / NS, t % NS / 1000))
            }
            97 => rlimit(a, b, sys.memory()),
            // Sem usuários ainda: tudo é 0.
            102 | 104 | 107 | 108 | 115 => Ok(0),
            // Trocar de usuário só é aceito se não mudar nada.
            105 | 106 | 113 | 114 | 117 | 119 => {
                let keeps = |v: u64| matches!(v as u32, 0 | u32::MAX);
                let third = !matches!(r.rax, 117 | 119) || keeps(c);
                let second = matches!(r.rax, 105 | 106) || keeps(b);
                if keeps(a) && second && third { Ok(0) } else { Err(Perm) }
            }
            118 | 120 => {
                for at in [a, b, c] {
                    sys.memory().write(at, &[0; 4])?;
                }
                Ok(0)
            }
            110 => Ok(sys.life().parent.load(Relaxed).into()),
            109 | 111 | 112 | 121 | 124 => self.group(r, sys),
            36..=38 => self.alarm(r, sys),
            61 | 247 => self.wait_child(r, sys),
            // getrusage: o tempo de processador ainda não é medido.
            98 => {
                sys.memory().write(b, &[0; 144])?;
                Ok(0)
            }
            99 => sysinfo(a, sys),
            100 => {
                optional(sys.memory(), a, &[0; 32])?;
                Ok(sys.uptime_ns() / 10_000_000)
            }
            131 => self.alternate(a, b, sys),
            436 => self.files.close_range(a, b, c, sys),
            157 => match a {
                // PR_SET_NAME: o nome não é mostrado em lugar nenhum.
                15 => Ok(0),
                // PR_GET_AUXV devolve o tamanho inteiro, mesmo que não caiba.
                0x4155_5856 if d == 0 && r.r8 == 0 => {
                    let n = self.auxv.len().min(c as usize);
                    sys.memory().write(b, &self.auxv[..n])?;
                    Ok(self.auxv.len() as u64)
                }
                _ => Err(Inval),
            },
            // setfsuid e setfsgid devolvem o valor anterior.
            122 | 123 => Ok(0),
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
            218 => self.threads.set_clear(a, sys), // set_tid_address
            // Uma só política, que não pode ser trocada.
            144 => Ok(0),
            203 => {
                let thread = if a == 0 { sys.thread() } else { a as u32 };
                sys.affinity(thread).ok_or(Srch)?;
                // Os bits que faltarem são de núcleos que não existem.
                let mut mask = [0; 8];
                let len = b.min(8) as usize;
                sys.memory().read(c, &mut mask[..len])?;
                if sys.set_affinity(thread, u64::from_le_bytes(mask)) { Ok(0) } else { Err(Inval) }
            }
            143 => optional(sys.memory(), b, &[0; 4]),
            145 => Ok(0),
            204 => {
                if b < 8 {
                    return Err(Inval);
                }
                let thread = if a == 0 { sys.thread() } else { a as u32 };
                let mask = sys.affinity(thread).ok_or(Srch)?;
                sys.memory().write(c, &mask.to_le_bytes())?;
                Ok(8)
            }
            309 => {
                let core = sys.core();
                optional(sys.memory(), a, &core.to_le_bytes())?;
                optional(sys.memory(), b, &[0; 4])
            }
            // membarrier: consulta, e a versão que vale só para este processo, com o registro
            // que a antecede.
            324 => match (a, b) {
                (0, 0) => Ok(0x18),
                (0x10, 0) => Ok(0),
                (8, 0) => {
                    sys.barrier();
                    Ok(0)
                }
                _ => Err(Inval),
            },
            137 => {
                self.files.exists(CWD, a, sys)?;
                self.files.statfs(b, sys)
            }
            138 => {
                self.files.check(a)?;
                self.files.statfs(b, sys)
            }
            162 => {
                let _ = sys.files().sync();
                Ok(0)
            }
            217 => self.files.list(a, b, c, sys),
            228 => {
                let t = clock(a, sys)?;
                sys.memory().write(b, &pair(t / NS, t % NS))?;
                Ok(0)
            }
            229 => {
                clock(a, sys)?;
                optional(sys.memory(), b, &pair(0, 10_000_000))
            }
            273 => Ok(0), // set_robust_list
            302 => {
                if c != 0 {
                    return Err(Nosys);
                }
                if d == 0 { Ok(0) } else { rlimit(b, d, sys.memory()) }
            }
            318 => getrandom(a, b, sys),
            257 => self.files.open_at(a, b, c, sys),
            258 => self.files.mkdir(a, b, sys),
            262 => {
                // AT_EMPTY_PATH com texto vazio: o próprio descritor.
                if d & 0x1000 != 0 && read_path(sys.memory(), b)?.is_empty() {
                    return self.files.fstat(a, c, sys);
                }
                self.files.stat_at(a, b, c, sys)
            }
            263 => self.files.unlink(a, b, c & 0x200 != 0, sys),
            264 => self.files.rename([a, b, c, d], 0, sys),
            316 => self.files.rename([a, b, c, d], r.r8, sys),
            267 => self.files.readlink(a, b, c, d, &self.program, sys),
            269 | 439 => self.files.exists(a, b, sys),
            285 => self.files.allocate(a, b, c, d),
            319 => self.files.memfd(a, b, sys),
            292 if a as u32 == b as u32 => Err(Inval),
            292 => self.files.dup_to(a, b, c & 0o2_000_000 != 0, sys),
            232 | 281 | 441 => self.epoll_wait(r, sys),
            213 | 291 => self.files.epoll(if r.rax == 291 { a } else { 0 }),
            233 => self.files.watch(a, b, c, d, sys),
            284 | 290 => self.files.eventfd(a, if r.rax == 290 { b } else { 0 }),
            283 => self.files.timerfd(a, b),
            286 => self.files.set_timer(r, sys),
            287 => self.files.timer(a, b, sys),
            53 => self.files.socket_pair(r, sys),
            // Atributos estendidos: FAT não tem.
            188..=199 => Err(Opnotsupp),
            // splice, tee e vmsplice: quem chama volta a ler e escrever.
            275 | 276 | 278 => Err(Inval),
            // Conhecidas e propositalmente ausentes: capacidades, NUMA, io_uring,
            // landlock, timer_create, inotify, signalfd, mremap, sendfile,
            // copy_file_range, statx, rseq e clone3. Os programas têm alternativa.
            125 | 126 | 237..=239 | 425 | 444 | 222 | 253 | 294 | 282 | 289 | 25 | 40 | 326 | 332 | 334 | 435 => {
                Err(Nosys)
            }
            n => {
                sys.log_unknown(n);
                Err(Nosys)
            }
        }
    }
}

impl Process for LinuxProcess {
    fn finish(&mut self, sys: &mut dyn Common) {
        self.threads.forget();
        self.files.close_all(sys);
    }

    fn fault(&mut self, fault: Trap, sys: &mut dyn Services) -> bool {
        self.deliver_fault(fault, sys)
    }

    fn attend(&mut self, sys: &mut dyn Services) -> Option<Outcome> {
        self.deliver(sys)
    }

    fn fault_code(&self, fault: Trap) -> i32 {
        128 + signals::signal_of(fault) as i32
    }

    fn syscall(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        match r.rax {
            231 => return Outcome::Exit((r.rdi & 0xff) as i32),
            60 => {
                self.threads.exit(sys);
                return Outcome::ExitThread((r.rdi & 0xff) as i32);
            }
            15 => return self.sigreturn(r.rsp, sys),
            59 => {
                return match self.execute(r, sys) {
                    Ok(()) => Outcome::Replace,
                    Err(e) => Outcome::Return(-(e as i64) as u64),
                };
            }
            _ => {}
        }
        let t = self.threads.of(sys);
        (t.progress, t.deadline) = (0, None);
        self.attempt(r, sys)
    }

    fn resume(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        if self.interrupting(sys) && self.threads.interrupt(sys) {
            let t = self.threads.of(sys);
            let done = core::mem::take(&mut t.progress);
            if done > 0 {
                return Outcome::Return(done);
            }
            // `pause`, `sigsuspend` e as esperas em vários descritores ou por tempo nunca se
            // repetem, nem com SA_RESTART. As demais, só se não têm prazo, que recomeçaria.
            let once = matches!(r.rax, 7 | 23 | 34 | 35 | 130 | 230 | 232 | 270 | 271 | 281 | 441);
            t.signals.interrupted = (!once && t.deadline.is_none()).then_some(r.rax);
            return Outcome::Return(-(Intr as i64) as u64);
        }
        match self.threads.resume(sys) {
            Some(outcome) => outcome,
            None => self.attempt(r, sys), // esperava o teclado ou outro processo
        }
    }
}

impl LinuxProcess {
    fn attempt(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        self.files.alarm.set(None);
        let result = self
            .waiting_call(r, sys)
            .or_else(|| self.socket_call(r, sys))
            .unwrap_or_else(|| self.call(r, sys).map(Outcome::Return));
        result.unwrap_or_else(|e| {
            let deadline = self.threads.of(sys).deadline.flatten();
            let until = [deadline, self.files.alarm.get()].into_iter().flatten().min();
            match e {
                Pending => Outcome::Wait { until, input: true, shared: true },
                Blocked => Outcome::Wait { until, input: false, shared: true },
                e => Outcome::Return(-(e as i64) as u64),
            }
        })
    }
}

pub fn read_words<const N: usize>(mem: &mut dyn Memory, addr: u64) -> Result<[u64; N], Errno> {
    let mut out = [0; N];
    for (i, w) in out.iter_mut().enumerate() {
        let mut b = [0; 8];
        mem.read(addr.checked_add(i as u64 * 8).ok_or(Fault)?, &mut b)?;
        *w = u64::from_le_bytes(b);
    }
    Ok(out)
}

/// `stat` do console e dos demais dispositivos.
pub fn console_stat() -> [u8; 144] {
    let mut st = [0u8; 144];
    st[16] = 1; // st_nlink
    st[24..28].copy_from_slice(&0o20620u32.to_le_bytes()); // dispositivo de caracteres
    st[40..48].copy_from_slice(&0x501u64.to_le_bytes()); // /dev/console
    st[56..64].copy_from_slice(&(CHUNK as u64).to_le_bytes()); // st_blksize
    st
}

pub fn pair(a: u64, b: u64) -> [u8; 16] {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&a.to_le_bytes());
    out[8..].copy_from_slice(&b.to_le_bytes());
    out
}

/// Grava uma resposta que o programa pode dispensar passando ponteiro nulo.
pub fn optional(mem: &mut dyn Memory, addr: u64, data: &[u8]) -> Res {
    if addr != 0 {
        mem.write(addr, data)?;
    }
    Ok(0)
}

pub fn page_len(len: u64) -> Result<u64, Errno> {
    if len > USER_TOP { Err(Nomem) } else { Ok(align_up(len, PAGE)) }
}

pub fn prot(bits: u64) -> Result<Prot, Errno> {
    if bits & !7 != 0 {
        return Err(Inval);
    }
    Ok(Prot { read: bits != 0, write: bits & 2 != 0, exec: bits & 4 != 0 })
}

/// `mincore`: toda página mapeada conta como presente.
fn resident(addr: u64, len: u64, out: u64, mem: &mut dyn Memory) -> Res {
    if !addr.is_multiple_of(PAGE) {
        return Err(Inval);
    }
    for i in 0..page_len(len)? / PAGE {
        addr.checked_add(i * PAGE).and_then(|a| mem.query(a)).ok_or(Nomem)?;
        mem.write(out.checked_add(i).ok_or(Fault)?, &[1])?;
    }
    Ok(0)
}

fn sysinfo(out: u64, sys: &mut dyn Services) -> Res {
    let (total, free) = sys.ram();
    let mut b = [0; 112];
    let mut put = |o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    put(0, sys.uptime_ns() / NS);
    put(32, total);
    put(40, free);
    put(80, sys.lives().len() as u64);
    put(104, 1); // unidade: bytes
    sys.memory().write(out, &b)?;
    Ok(0)
}

pub fn realtime(sys: &dyn Services) -> u64 {
    sys.boot_time() * NS + sys.uptime_ns()
}

pub fn clock(id: u64, sys: &dyn Services) -> Res {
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
        7 => crate::files::MAX_FDS as u64,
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
    use abi::fs::Files;
    use abi::io::{Kind, Open};
    use abi::testing::Fake;

    fn call(p: &mut LinuxProcess, sys: &mut Fake, n: u64, a: [u64; 4]) -> i64 {
        let r = SyscallRegs { rax: n, rdi: a[0], rsi: a[1], rdx: a[2], r10: a[3], ..Default::default() };
        match p.syscall(&r, sys) {
            Outcome::Return(v) => v as i64,
            o => panic!("{o:?}"),
        }
    }
    fn err(e: Errno) -> i64 {
        -(e as i64)
    }
    const BUF: u64 = 0x10_0000;
    fn table() -> Table {
        let console = Open::device(Kind::Console, true, true);
        Table::new("/", core::array::from_fn(|_| Some(console.clone())))
    }
    fn setup() -> (LinuxProcess, Fake) {
        let mut f = Fake::default();
        f.map(BUF, 4 * PAGE, Prot::RW).unwrap();
        (LinuxProcess::new(0x20_0000, table(), "/teste"), f)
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

    fn map(p: &mut LinuxProcess, sys: &mut Fake, len: u64, prot: u64, flags: u64, fd: i64) -> i64 {
        let r = SyscallRegs { rax: 9, rsi: len, rdx: prot, r10: flags, r8: fd as u64, ..Default::default() };
        let Outcome::Return(v) = p.syscall(&r, sys) else { panic!() };
        v as i64
    }

    #[test]
    fn memory_files() {
        let (mut p, mut s) = setup();
        s.life = Life::new(7, 41, None);
        let name = |s: &mut Fake, at: u64, n: &str| {
            s.write(BUF + at, n.as_bytes()).unwrap();
            s.write(BUF + at + n.len() as u64, &[0]).unwrap();
            BUF + at
        };
        let byte = |s: &mut Fake, at: i64| {
            let mut b = [0];
            s.read(at as u64, &mut b).map(|()| b[0])
        };
        // memfd: tamanho, leitura, escrita e duas áreas que são a mesma memória.
        let at = name(&mut s, 0, "x");
        assert_eq!(call(&mut p, &mut s, 319, [at, 0x100, 0, 0]), err(Inval));
        assert_eq!(call(&mut p, &mut s, 319, [at, 1, 0, 0]), 3);
        assert_eq!(call(&mut p, &mut s, 77, [3, 5000, 0, 0]), 0);
        let (a, b) = (map(&mut p, &mut s, 8192, 3, 1, 3), map(&mut p, &mut s, 8192, 1, 1, 3));
        let own = map(&mut p, &mut s, 4096, 3, 2, 3);
        s.write(a as u64, b"q").unwrap();
        assert_eq!((byte(&mut s, b), byte(&mut s, own)), (Ok(b'q'), Ok(b'q')));
        s.write(own as u64, b"z").unwrap();
        s.write(a as u64 + 1, b"r").unwrap();
        assert_eq!((byte(&mut s, a), byte(&mut s, own + 1)), (Ok(b'q'), Ok(0)));
        assert_eq!(call(&mut p, &mut s, 17, [3, BUF + 100, 9999, 0]), 5000);
        assert_eq!(byte(&mut s, BUF as i64 + 100), Ok(b'q'));
        assert_eq!(call(&mut p, &mut s, 8, [3, 0, 2, 0]), 5000);
        assert_eq!(call(&mut p, &mut s, 1, [3, BUF, 1, 0]), 1);
        assert_eq!(byte(&mut s, b + 5000), Ok(b'x'));
        assert_eq!(call(&mut p, &mut s, 285, [3, 0, 0, 9000]), 0);
        assert_eq!(call(&mut p, &mut s, 5, [3, BUF, 0, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + 48).unwrap(), [9000]);
        // Como `sem_open`: cria com um nome, liga ao definitivo e apaga o primeiro.
        let (tmp, fin) = (name(&mut s, 0, "/dev/shm/tmp"), name(&mut s, 64, "/dev/shm/sem.a"));
        assert_eq!(call(&mut p, &mut s, 2, [fin, 2, 0, 0]), err(Noent));
        assert_eq!(call(&mut p, &mut s, 2, [tmp, 0o302, 0o600, 0]), 4);
        assert_eq!(call(&mut p, &mut s, 2, [tmp, 0o302, 0o600, 0]), err(Exist));
        assert_eq!(call(&mut p, &mut s, 1, [4, tmp, 3, 0]), 3);
        assert_eq!(call(&mut p, &mut s, 86, [tmp, fin, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 86, [tmp, fin, 0, 0]), err(Exist));
        assert_eq!(call(&mut p, &mut s, 87, [tmp, 0, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 4, [tmp, BUF + 200, 0, 0]), err(Noent));
        assert_eq!(call(&mut p, &mut s, 4, [fin, BUF + 200, 0, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + 248).unwrap(), [3]);
        // Só leitura não vira escrita compartilhada.
        assert_eq!(call(&mut p, &mut s, 2, [fin, 0, 0, 0]), 5);
        assert_eq!(map(&mut p, &mut s, 1, 3, 1, 5), err(Acces));
        assert!(map(&mut p, &mut s, 1, 3, 2, 5) > 0);
        // Outra sandbox não vê o nome, que some com a última pessoa desta.
        s.life = Life::new(7, 42, None);
        assert_eq!(call(&mut p, &mut s, 21, [fin, 0, 0, 0]), err(Noent));
        s.life = Life::new(7, 41, None);
        assert_eq!(call(&mut p, &mut s, 21, [fin, 0, 0, 0]), 0);
        crate::memory::forget(41);
        assert_eq!(call(&mut p, &mut s, 21, [fin, 0, 0, 0]), err(Noent));
        let backing = s.backing;
        p.finish(&mut s);
        drop(s);
        assert_eq!(backing.used(), 0);
    }

    #[test]
    fn futex_in_shared_memory() {
        let (mut p, mut s) = setup();
        let at = map(&mut p, &mut s, 4096, 3, 0x21, -1) as u64;
        let futex = |p: &mut LinuxProcess, s: &mut Fake, thread: u32, at: u64, op: u64, n: u64| {
            s.thread = thread;
            let r = SyscallRegs { rax: 202, rdi: at, rsi: op, rdx: n, ..Default::default() };
            p.syscall(&r, s)
        };
        let mut other = LinuxProcess::new(0, Table::new("/", [None, None, None]), "/b");
        assert_eq!(futex(&mut p, &mut s, 301, at, 0, 0), Outcome::wait(None));
        // O mesmo endereço, mas só do processo, é outro futex.
        assert_eq!(futex(&mut other, &mut s, 302, at, 0x81, 9), Outcome::Return(0));
        assert_eq!(futex(&mut other, &mut s, 302, at, 1, 9), Outcome::Return(1));
        assert_eq!(s.woken, [301]);
        s.thread = 301;
        assert_eq!(p.threads.resume(&mut s), Some(Outcome::Return(0)));
        // Quem termina esperando deixa a lista.
        assert_eq!(futex(&mut p, &mut s, 301, at, 0, 0), Outcome::wait(None));
        p.threads.forget();
        assert_eq!(futex(&mut other, &mut s, 302, at, 1, 9), Outcome::Return(0));
    }

    #[test]
    fn unknown_and_random() {
        let (mut p, mut s) = setup();
        assert_eq!(call(&mut p, &mut s, 9999, [0; 4]), err(Nosys));
        assert_eq!(s.unknown, [9999]);
        assert_eq!(call(&mut p, &mut s, 318, [BUF, 16, 0, 0]), err(Nosys));
        assert_eq!(call(&mut p, &mut s, 257, [0; 4]), err(Fault));
    }

    #[test]
    fn exit_codes() {
        let (mut p, mut s) = setup();
        let mut go = |rax, rdi, rsi| p.syscall(&SyscallRegs { rax, rdi, rsi, ..Default::default() }, &mut s);
        assert_eq!(go(231, 0x1ff, 0), Outcome::Exit(255));
        assert_eq!(go(62, 1, 9), Outcome::Return(-3i64 as u64));
        assert_eq!(go(200, 7, 6), Outcome::Return(0));
        assert_eq!(p.attend(&mut s), Some(Outcome::Exit(134)));
    }

    fn as_thread(p: &mut LinuxProcess, s: &mut Fake, thread: u32, n: u64, a: [u64; 6]) -> Outcome {
        s.thread = thread;
        let r = SyscallRegs { rax: n, rdi: a[0], rsi: a[1], rdx: a[2], r10: a[3], r8: a[4], r9: a[5], rsp: 0 };
        p.syscall(&r, s)
    }
    const WAIT: Outcome = Outcome::wait(None);
    fn ret(v: i64) -> Outcome {
        Outcome::Return(v as u64)
    }

    #[test]
    fn threads_and_join() {
        let (mut p, mut s) = setup();
        let (parent, child) = (BUF, BUF + 4);
        let flags = 0x3d_0f00; // os da glibc
        let mut clone =
            |s: &mut Fake, flags, stack, parent| as_thread(&mut p, s, 7, 56, [flags, stack, parent, child, 0x5000, 0]);
        assert_eq!(clone(&mut s, 0x111, BUF, parent), ret(err(Inval)));
        assert_eq!(clone(&mut s, flags, 0, parent), ret(err(Inval)));
        assert_eq!(clone(&mut s, flags, BUF, 0), ret(err(Fault)));
        assert!(s.spawned.is_empty());
        assert_eq!(clone(&mut s, flags | 0x100_0000, BUF + 99, parent), ret(100));
        assert_eq!(s.spawned, [abi::Start::Copy { stack: BUF + 99, tls: Some(0x5000) }]);
        assert_eq!(read_words::<1>(&mut s, BUF).unwrap(), [100 << 32 | 100]);
        // `pthread_join`: espera o número da thread ser zerado.
        assert_eq!(as_thread(&mut p, &mut s, 7, 202, [child, 0, 100, 0, 0, 0]), WAIT);
        assert_eq!(p.resume(&SyscallRegs::default(), &mut s), WAIT);
        assert_eq!(as_thread(&mut p, &mut s, 100, 60, [3, 0, 0, 0, 0, 0]), Outcome::ExitThread(3));
        assert_eq!((read_words::<1>(&mut s, BUF).unwrap(), &s.woken[..]), ([100], &[7][..]));
        s.thread = 7;
        assert_eq!(p.resume(&SyscallRegs::default(), &mut s), ret(0));
        // Sinal para uma thread que já não existe.
        assert_eq!(as_thread(&mut p, &mut s, 7, 234, [7, 100, 6, 0, 0, 0]), ret(err(Srch)));
    }

    #[test]
    fn futex_rules() {
        let (mut p, mut s) = setup();
        let (a, b, time) = (BUF, BUF + 8, BUF + 64);
        assert_eq!(as_thread(&mut p, &mut s, 1, 202, [a, 0, 1, 0, 0, 0]), ret(err(Again)));
        assert_eq!(as_thread(&mut p, &mut s, 1, 202, [a + 1, 0, 0, 0, 0, 0]), ret(err(Inval)));
        assert_eq!(as_thread(&mut p, &mut s, 1, 202, [8, 0, 0, 0, 0, 0]), ret(err(Fault)));
        for t in 1..=4 {
            assert_eq!(as_thread(&mut p, &mut s, t, 202, [a, 128, 0, 0, 0, 0]), WAIT);
        }
        assert_eq!(as_thread(&mut p, &mut s, 5, 202, [a, 9, 0, 0, 0, 0b100]), WAIT);
        // Acorda na ordem de chegada; só com o bit certo; passa um para `b`.
        assert_eq!(as_thread(&mut p, &mut s, 9, 202, [a, 10, 9, 0, 0, 0b100]), ret(5));
        assert_eq!(std::mem::take(&mut s.woken), [1, 2, 3, 4, 5]);
        for t in 1..=4 {
            assert_eq!(as_thread(&mut p, &mut s, t, 202, [a, 0, 0, 0, 0, 0]), WAIT);
        }
        assert_eq!(as_thread(&mut p, &mut s, 9, 202, [a, 4, 1, 2, b, 0]), ret(3));
        assert_eq!(as_thread(&mut p, &mut s, 9, 202, [a, 4, 1, 2, b, 7]), ret(err(Again)));
        assert_eq!(as_thread(&mut p, &mut s, 9, 202, [b, 1, 9, 0, 0, 0]), ret(2));
        assert_eq!(s.woken, [1, 2, 3]);
        // Prazo: relativo no WAIT, instante no WAIT_BITSET.
        s.write(time, &pair(1, 5)).unwrap();
        s.now = NS / 2;
        let until = Some(NS / 2 + NS + 5 + abi::TICK_NS);
        assert_eq!(as_thread(&mut p, &mut s, 1, 202, [b, 0, 0, time, 0, 0]), Outcome::wait(until));
        let absolute = Outcome::wait(Some(NS + 5));
        assert_eq!(as_thread(&mut p, &mut s, 2, 202, [b, 9, 0, time, 0, 1]), absolute);
        s.now = NS + 5;
        assert_eq!(p.resume(&SyscallRegs::default(), &mut s), ret(err(Timedout)));
        assert_eq!(as_thread(&mut p, &mut s, 9, 202, [b, 1, 9, 0, 0, 0]), ret(1));
    }

    #[test]
    fn sleeps_until_deadline() {
        let (mut p, mut s) = setup();
        s.write(BUF, &pair(2, 0)).unwrap();
        s.now = NS;
        let absolute = Outcome::wait(Some(2 * NS));
        assert_eq!(as_thread(&mut p, &mut s, 7, 230, [1, 1, BUF, 0, 0, 0]), absolute);
        s.now = 2 * NS;
        assert_eq!(p.resume(&SyscallRegs::default(), &mut s), ret(0));
        s.write(BUF, &pair(0, NS)).unwrap();
        assert_eq!(as_thread(&mut p, &mut s, 7, 35, [BUF, 0, 0, 0, 0, 0]), ret(err(Inval)));
        // Leitura do teclado sem nada digitado.
        let input = Outcome::Wait { until: None, input: true, shared: true };
        assert_eq!(as_thread(&mut p, &mut s, 7, 0, [0, BUF, 10, 0, 0, 0]), input);
        assert_eq!(p.resume(&SyscallRegs { rsi: BUF, rdx: 10, ..Default::default() }, &mut s), input);
    }

    #[test]
    fn dontneed_clears() {
        let (mut p, mut s) = setup();
        s.write(BUF + PAGE, b"x").unwrap();
        assert_eq!(call(&mut p, &mut s, 28, [BUF + PAGE, 1, 8, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + PAGE).unwrap(), [u64::from(b'x')]);
        assert_eq!(call(&mut p, &mut s, 28, [BUF + PAGE, 1, 4, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + PAGE).unwrap(), [0]);
        assert_eq!(call(&mut p, &mut s, 28, [BUF + 3 * PAGE, 2 * PAGE, 4, 0]), err(Nomem));
    }

    const NAME: u64 = BUF + 0x800;
    fn at(p: &mut LinuxProcess, s: &mut Fake, n: u64, name: &str, rest: [u64; 2]) -> i64 {
        s.write(NAME, name.as_bytes()).unwrap();
        s.write(NAME + name.len() as u64, &[0]).unwrap();
        call(p, s, n, [NAME, rest[0], rest[1], 0])
    }

    #[test]
    fn files() {
        let (mut p, mut s) = setup();
        assert_eq!(at(&mut p, &mut s, 83, "/d", [0o755, 0]), 0);
        assert_eq!(at(&mut p, &mut s, 80, "d", [0, 0]), 0);
        assert_eq!(at(&mut p, &mut s, 2, "a.txt", [0, 0]), err(Noent));
        assert_eq!(at(&mut p, &mut s, 2, "a.txt", [0o302, 0o644]), 3);
        assert_eq!(at(&mut p, &mut s, 2, "a.txt", [0o302, 0o644]), err(Exist));
        assert_eq!(at(&mut p, &mut s, 2, "a.txt/", [0, 0]), err(Notdir));
        s.write(BUF, b"0123456789").unwrap();
        assert_eq!(call(&mut p, &mut s, 1, [3, BUF, 10, 0]), 10);
        // `dup` compartilha a posição; `pread` não a muda.
        assert_eq!(call(&mut p, &mut s, 32, [3, 0, 0, 0]), 4);
        assert_eq!(call(&mut p, &mut s, 8, [4, 4, 0, 0]), 4);
        assert_eq!(call(&mut p, &mut s, 17, [3, BUF, 3, 7]), 3);
        assert_eq!(call(&mut p, &mut s, 0, [3, BUF + 3, 100, 0]), 6);
        let mut b = [0; 9];
        s.read(BUF, &mut b).unwrap();
        assert_eq!(&b, b"789456789");
        assert_eq!(call(&mut p, &mut s, 8, [3, -11i64 as u64, 2, 0]), err(Inval));
        // Só leitura; só escrita; fim do arquivo.
        assert_eq!(at(&mut p, &mut s, 2, "/d/a.txt", [0, 0]), 5);
        assert_eq!(call(&mut p, &mut s, 1, [5, BUF, 1, 0]), err(Badf));
        assert_eq!(at(&mut p, &mut s, 2, "/d/a.txt", [0o2001, 0]), 6);
        assert_eq!(call(&mut p, &mut s, 0, [6, BUF, 1, 0]), err(Badf));
        assert_eq!(call(&mut p, &mut s, 1, [6, BUF, 2, 0]), 2);
        assert_eq!(call(&mut p, &mut s, 5, [5, BUF, 0, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + 48).unwrap(), [12]);
        // `mmap` de arquivo, com o resto da página zerado.
        let _alone = abi::testing::FILES.lock().unwrap();
        let Kind::File(id) = p.files.open(3).unwrap().kind else { panic!() };
        s.backing.put(id, b"012345678978".to_vec());
        let r = SyscallRegs { rax: 9, rsi: 5000, rdx: 1, r10: 2, r8: 3, ..Default::default() };
        let Outcome::Return(m) = p.syscall(&r, &mut s) else { panic!() };
        let mut b = [1; 13];
        s.read(m, &mut b).unwrap();
        assert_eq!(&b, b"012345678978\0");
        assert!(s.write(m, &[0]).is_err());
        assert_eq!(call(&mut p, &mut s, 11, [m, 5000, 0, 0]), 0);
        abi::section::settle();
        assert_eq!(s.backing.opens(id), 0);
        // Apagado continua legível por quem o tem aberto.
        assert_eq!(at(&mut p, &mut s, 87, "a.txt", [0, 0]), 0);
        assert_eq!(at(&mut p, &mut s, 4, "a.txt", [BUF, 0]), err(Noent));
        assert_eq!(call(&mut p, &mut s, 5, [5, BUF, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 17, [5, BUF, 100, 0]), 12);
        assert_eq!(call(&mut p, &mut s, 77, [3, 0, 0, 0]), 0);
        let (total, free) = s.volume.space().unwrap();
        p.finish(&mut s);
        assert_eq!(s.volume.space().unwrap(), (total, free));
        assert_eq!(call(&mut p, &mut s, 1, [1, BUF, 1, 0]), err(Badf));
    }

    #[test]
    fn directories() {
        let (mut p, mut s) = setup();
        for n in ["/um", "/um/dois", "/um/três"] {
            assert_eq!(at(&mut p, &mut s, 83, n, [0o755, 0]), 0);
        }
        assert_eq!(at(&mut p, &mut s, 2, "/um", [1, 0]), err(Isdir));
        assert_eq!(at(&mut p, &mut s, 2, "/um", [0o200000, 0]), 3);
        // Um espaço pequeno entrega a lista em partes, sem perder nem repetir.
        let mut names = vec![];
        loop {
            let n = call(&mut p, &mut s, 217, [3, BUF, 40, 0]);
            if n == 0 {
                break;
            }
            let mut b = vec![0; n as usize];
            s.read(BUF, &mut b).unwrap();
            let mut rest = &b[..];
            while !rest.is_empty() {
                let size = u16::from_le_bytes([rest[16], rest[17]]) as usize;
                let name = rest[19..size].split(|&c| c == 0).next().unwrap();
                names.push(String::from_utf8(name.to_vec()).unwrap());
                rest = &rest[size..];
            }
        }
        assert_eq!(names, [".", "..", "dois", "três"]);
        assert_eq!(call(&mut p, &mut s, 217, [3, BUF, 8, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 8, [3, 0, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 217, [3, BUF, 8, 0]), err(Inval));
        // Caminho relativo a um descritor.
        s.write(NAME, b"dois\0").unwrap();
        assert_eq!(call(&mut p, &mut s, 263, [3, NAME, 0, 0]), err(Isdir));
        assert_eq!(call(&mut p, &mut s, 263, [3, NAME, 0x200, 0]), 0);
        assert_eq!(at(&mut p, &mut s, 84, "/um", [0, 0]), err(Notempty));
        assert_eq!(at(&mut p, &mut s, 80, "/um/três/../três", [0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 79, [BUF, 9, 0, 0]), err(Range));
        assert_eq!(call(&mut p, &mut s, 79, [BUF, 10, 0, 0]), 10);
        assert_eq!(at(&mut p, &mut s, 2, "/dev/null", [2, 0]), 4);
        assert_eq!(call(&mut p, &mut s, 1, [4, BUF, 50, 0]), 50);
        assert_eq!(call(&mut p, &mut s, 0, [4, BUF, 50, 0]), 0);
    }

    #[test]
    fn descriptors_run_out_cleanly() {
        let (mut p, mut s) = setup();
        for fd in 3..256 {
            assert_eq!(call(&mut p, &mut s, 32, [1, 0, 0, 0]), fd);
        }
        assert_eq!(call(&mut p, &mut s, 32, [1, 0, 0, 0]), err(Mfile));
        // Não pode criar o arquivo e depois falhar.
        assert_eq!(at(&mut p, &mut s, 2, "/novo", [0o102, 0]), err(Mfile));
        assert_eq!(at(&mut p, &mut s, 4, "/novo", [BUF, 0]), err(Noent));
        assert_eq!(call(&mut p, &mut s, 33, [1, 300, 0, 0]), err(Badf));
        assert_eq!(call(&mut p, &mut s, 33, [1, 10, 0, 0]), 10);
    }

    fn raw(p: &mut LinuxProcess, s: &mut Fake, n: u64, a: [u64; 5]) -> Outcome {
        let r = SyscallRegs { rax: n, rdi: a[0], rsi: a[1], rdx: a[2], r10: a[3], r8: a[4], ..Default::default() };
        p.syscall(&r, s)
    }
    const BLOCKED: Outcome = Outcome::Wait { until: None, input: false, shared: true };

    #[test]
    fn pipes_wait_and_end() {
        let (mut p, mut s) = setup();
        assert_eq!(call(&mut p, &mut s, 293, [BUF, 0o2_000_000, 0, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF).unwrap(), [4 << 32 | 3]);
        assert_eq!(raw(&mut p, &mut s, 0, [3, BUF, 10, 0, 0]), BLOCKED);
        assert_eq!(call(&mut p, &mut s, 1, [3, BUF, 1, 0]), err(Badf));
        assert_eq!(call(&mut p, &mut s, 8, [3, 0, 0, 0]), err(Spipe));
        s.write(BUF, b"oi").unwrap();
        assert_eq!(call(&mut p, &mut s, 1, [4, BUF, 2, 0]), 2);
        assert!(s.notified > 0);
        assert_eq!(call(&mut p, &mut s, 0, [3, BUF + 8, 10, 0]), 2);
        // Uma escrita maior que o cano espera, e continua de onde parou.
        s.map(0x80_0000, 40 * PAGE, Prot::RW).unwrap();
        let big = SyscallRegs { rax: 1, rdi: 4, rsi: 0x80_0000, rdx: 100_000, ..Default::default() };
        assert_eq!(p.syscall(&big, &mut s), BLOCKED);
        assert_eq!(p.resume(&big, &mut s), BLOCKED);
        let mut got = 0;
        while got < 65536 {
            // Outra thread: cada uma tem o próprio progresso.
            let Outcome::Return(n) = as_thread(&mut p, &mut s, 8, 0, [3, 0x81_0000, 65536, 0, 0, 0]) else { panic!() };
            assert!(n > 0);
            got += n;
        }
        s.thread = 7;
        assert_eq!(p.resume(&big, &mut s), Outcome::Return(100_000));
        assert_eq!(call(&mut p, &mut s, 0, [3, 0x81_0000, 65536, 0]), 100_000 - 65536);
        // Sem quem escreva: fim. Sem quem leia: erro e SIGPIPE.
        assert_eq!(call(&mut p, &mut s, 32, [4, 0, 0, 0]), 5);
        assert_eq!(call(&mut p, &mut s, 3, [4, 0, 0, 0]), 0);
        assert_eq!(raw(&mut p, &mut s, 0, [3, BUF, 10, 0, 0]), BLOCKED);
        assert_eq!(call(&mut p, &mut s, 3, [3, 0, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 1, [5, BUF, 1, 0]), err(Pipe));
        assert_eq!(p.attend(&mut s), Some(Outcome::Exit(128 + 13)));
        assert_eq!(s.life.killed_by.load(Relaxed), 13);
    }

    #[test]
    fn poll_and_select_see_pipes() {
        let (mut p, mut s) = setup();
        call(&mut p, &mut s, 22, [BUF, 0, 0, 0]);
        let entry = |fd: u32, events: u64| u64::from(fd) | events << 32;
        s.write(BUF, &entry(3, 1).to_le_bytes()).unwrap();
        s.write(BUF + 8, &entry(4, 4).to_le_bytes()).unwrap();
        assert_eq!(call(&mut p, &mut s, 7, [BUF, 2, 0, 0]), 1);
        assert_eq!(read_words::<2>(&mut s, BUF).unwrap().map(|w| w >> 48), [0, 4]);
        let wait = SyscallRegs { rax: 7, rdi: BUF, rsi: 1, rdx: 1000, ..Default::default() };
        let until = Some(NS + abi::TICK_NS);
        assert_eq!(p.syscall(&wait, &mut s), Outcome::Wait { until, input: true, shared: true });
        // O prazo não recomeça a cada tentativa.
        s.now = NS;
        assert_eq!(p.resume(&wait, &mut s), Outcome::Wait { until, input: true, shared: true });
        s.now = 2 * NS;
        assert_eq!(p.resume(&wait, &mut s), Outcome::Return(0));
        s.write(BUF + 64, &(1u64 << 3).to_le_bytes()).unwrap();
        s.write(BUF + 72, &[0; 16]).unwrap();
        let select = SyscallRegs { rax: 23, rdi: 4, rsi: BUF + 64, r8: BUF + 72, ..Default::default() };
        assert_eq!(p.syscall(&select, &mut s), Outcome::Return(0));
        assert_eq!(read_words::<1>(&mut s, BUF + 64).unwrap(), [0]);
        call(&mut p, &mut s, 3, [4, 0, 0, 0]);
        assert_eq!(call(&mut p, &mut s, 7, [BUF, 1, 0, 0]), 1);
        assert_eq!(read_words::<1>(&mut s, BUF).unwrap()[0] >> 48, 0x10);
        assert_eq!(call(&mut p, &mut s, 7, [BUF, u64::MAX, 0, 0]), err(Inval));
    }

    #[test]
    fn ioctl_changes_blocking_and_cloexec() {
        let (mut p, mut s) = setup();
        call(&mut p, &mut s, 22, [BUF, 0, 0, 0]);
        s.write(BUF + 64, &1u32.to_le_bytes()).unwrap();
        assert_eq!(call(&mut p, &mut s, 16, [3, 0x5421, BUF + 64, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 0, [3, BUF, 1, 0]), err(Errno::Again));
        s.write(BUF + 64, &0u32.to_le_bytes()).unwrap();
        assert_eq!(call(&mut p, &mut s, 16, [3, 0x5421, BUF + 64, 0]), 0);
        let read = SyscallRegs { rax: 0, rdi: 3, rsi: BUF, rdx: 1, ..Default::default() };
        assert!(matches!(p.syscall(&read, &mut s), Outcome::Wait { .. }));
        assert_eq!(call(&mut p, &mut s, 16, [4, 0x5451, 0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 72, [4, 1, 0, 0]), 1);
        assert_eq!(call(&mut p, &mut s, 16, [99, 0x5451, 0, 0]), err(Errno::Badf));
    }

    fn handler(s: &mut Fake, flags: u64, mask: u64) {
        for (i, v) in [0x7000, 0x0400_0000 | flags, 0x6000, mask].into_iter().enumerate() {
            s.write(BUF + 256 + i as u64 * 8, &v.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn signals_enter_and_return() {
        let (mut p, mut s) = setup();
        handler(&mut s, 0x1000_0000, 0);
        assert_eq!(call(&mut p, &mut s, 13, [15, BUF + 256, 0, 8]), 0);
        assert_eq!(call(&mut p, &mut s, 13, [9, BUF + 256, 0, 8]), err(Inval));
        s.context.general = core::array::from_fn(|i| i as u64 * 11);
        s.context.general[4] = BUF + 2 * PAGE + 24;
        s.context.rip = 0x1234;
        s.context.float[7] = 9;
        let before = s.context.clone();
        // Adiado enquanto bloqueado.
        s.write(BUF, &(1u64 << 14).to_le_bytes()).unwrap();
        assert_eq!(call(&mut p, &mut s, 14, [0, BUF, 0, 8]), 0);
        assert_eq!(call(&mut p, &mut s, 62, [7, 15, 0, 0]), 0);
        assert_eq!((p.attend(&mut s), s.context.rip), (None, 0x1234));
        assert_eq!(call(&mut p, &mut s, 127, [BUF + 8, 8, 0, 0]), 0);
        assert_eq!(read_words::<1>(&mut s, BUF + 8).unwrap(), [1 << 14]);
        assert_eq!(call(&mut p, &mut s, 14, [1, BUF, 0, 8]), 0);
        assert_eq!(p.attend(&mut s), None);
        let inside = s.context.clone();
        assert_eq!((inside.rip, inside.general[7], inside.general[4] % 16), (0x7000, 15, 8));
        assert_eq!(read_words::<1>(&mut s, inside.general[4]).unwrap(), [0x6000]);
        s.context.float[7] = 0;
        // Durante o tratador, o próprio sinal espera; na volta, tudo é como antes.
        assert_eq!(call(&mut p, &mut s, 62, [7, 15, 0, 0]), 0);
        assert_eq!((p.attend(&mut s), s.context.rip), (None, 0x7000));
        let back = SyscallRegs { rax: 15, rsp: inside.general[4] + 8, ..Default::default() };
        assert_eq!(p.syscall(&back, &mut s), Outcome::Jump);
        assert!(s.context == before);
        assert_eq!((p.attend(&mut s), s.context.rip), (None, 0x7000));
        // Um estado inválido encerra o programa em vez de voltar a um endereço proibido.
        s.write(inside.general[4] + 8 + 168, &u64::MAX.to_le_bytes()).unwrap();
        assert_eq!(p.syscall(&back, &mut s), Outcome::Exit(139));
    }

    #[test]
    fn signals_interrupt_waits() {
        let (mut p, mut s) = setup();
        call(&mut p, &mut s, 22, [BUF, 0, 0, 0]);
        let read = SyscallRegs { rax: 0, rdi: 3, rsi: BUF, rdx: 10, ..Default::default() };
        s.context.general[4] = BUF + 2 * PAGE;
        s.context.rip = 0x1002;
        assert_eq!(p.syscall(&read, &mut s), BLOCKED);
        s.life.raise(17); // ignorado por padrão
        assert_eq!(p.resume(&read, &mut s), BLOCKED);
        handler(&mut s, 0x1000_0000, 0);
        call(&mut p, &mut s, 13, [10, BUF + 256, 0, 8]);
        assert_eq!(p.syscall(&read, &mut s), BLOCKED);
        s.life.raise(10);
        assert_eq!(p.resume(&read, &mut s), Outcome::Return(-4i64 as u64));
        assert_eq!(p.attend(&mut s), None);
        // SA_RESTART: a volta do tratador repete a chamada.
        let frame = s.context.general[4];
        assert_eq!(read_words::<1>(&mut s, frame + 8 + 168).unwrap(), [0x1000]);
        assert_eq!(raw(&mut p, &mut s, 34, [0; 5]), Outcome::wait(None));
        s.life.raise(9);
        assert_eq!(p.resume(&SyscallRegs { rax: 34, ..Default::default() }, &mut s), Outcome::Return(-4i64 as u64));
        assert_eq!(p.attend(&mut s), Some(Outcome::Exit(137)));
    }

    #[test]
    fn processes() {
        let (mut p, mut s) = setup();
        assert_eq!(call(&mut p, &mut s, 61, [u64::MAX, 0, 0, 0]), err(Child));
        assert_eq!(call(&mut p, &mut s, 57, [0; 4]), 200);
        assert_eq!(call(&mut p, &mut s, 61, [u64::MAX, BUF, 1, 0]), 0);
        assert_eq!(raw(&mut p, &mut s, 61, [u64::MAX, BUF, 0, 0, 0]), BLOCKED);
        s.children[0].end(3);
        assert_eq!(call(&mut p, &mut s, 61, [u64::MAX, BUF, 0, 0]), 200);
        assert_eq!(read_words::<1>(&mut s, BUF).unwrap()[0] as u32, 3 << 8);
        assert_eq!(call(&mut p, &mut s, 61, [200, BUF, 0, 0]), err(Child));
        // `vfork` só volta quando o outro larga a memória.
        assert_eq!(raw(&mut p, &mut s, 58, [0; 5]), BLOCKED);
        s.life.raise(15);
        assert_eq!(p.resume(&SyscallRegs { rax: 58, ..Default::default() }, &mut s), BLOCKED);
        s.children[1].independent.store(true, Relaxed);
        assert_eq!(p.resume(&SyscallRegs { rax: 58, ..Default::default() }, &mut s), Outcome::Return(201));
        assert_eq!(call(&mut p, &mut s, 62, [201, 9, 0, 0]), 0);
        assert_eq!(s.children[1].signals.load(Relaxed), 1 << 8);
        assert_eq!(call(&mut p, &mut s, 62, [999, 0, 0, 0]), err(Srch));
        // Outros `clone` que dividem memória ou descritores são recusados.
        for flags in [0x100, 0x411, 0x211] {
            assert_eq!(call(&mut p, &mut s, 56, [flags, 0, 0, 0]), err(Inval));
        }
        // O filho herda os descritores, e o arquivo só fecha com o último.
        let (total, free) = s.volume.space().unwrap();
        assert_eq!(at(&mut p, &mut s, 2, "/a", [0o102, 0]), 3);
        call(&mut p, &mut s, 57, [0; 4]);
        assert_eq!(at(&mut p, &mut s, 87, "/a", [0, 0]), 0);
        assert_eq!(call(&mut p, &mut s, 1, [3, BUF, 100, 0]), 100);
        p.finish(&mut s);
        assert_ne!(s.volume.space().unwrap(), (total, free));
        for mut f in core::mem::take(&mut s.forked) {
            f.finish(&mut s);
        }
        assert_eq!(s.volume.space().unwrap(), (total, free));
    }

    #[test]
    fn exec_reads_texts_and_cleans_up() {
        let (mut p, mut s) = setup();
        s.volume.create_dir("/bin").unwrap();
        let id = s.volume.open("/bin/x", abi::fs::OpenOptions { create: true, ..Default::default() }).unwrap();
        s.volume.close(id);
        s.write(BUF, b"/bin/x\0um\0A=1\0").unwrap();
        for (i, v) in [BUF, BUF + 7, 0, BUF + 10, 0].into_iter().enumerate() {
            s.write(BUF + 64 + i as u64 * 8, &v.to_le_bytes()).unwrap();
        }
        let exec = [BUF, BUF + 64, BUF + 88, 0, 0];
        assert_eq!(raw(&mut p, &mut s, 59, exec), Outcome::Replace);
        assert_eq!(s.launched, [("/bin/x".into(), vec![b"/bin/x".to_vec(), b"um".to_vec()])]);
        s.volume.remove_file("/bin/x", true).unwrap();
        assert_eq!(raw(&mut p, &mut s, 59, exec), Outcome::Return(err(Noent) as u64));
        assert_eq!(raw(&mut p, &mut s, 59, [BUF, 1, 0, 0, 0]), Outcome::Return(err(Fault) as u64));
        // As cópias dos descritores foram desfeitas: fechar o cano ainda funciona.
        call(&mut p, &mut s, 22, [BUF, 0, 0, 0]);
        s.write(BUF, b"/bin/x\0").unwrap();
        raw(&mut p, &mut s, 59, exec);
        call(&mut p, &mut s, 3, [4, 0, 0, 0]);
        assert_eq!(call(&mut p, &mut s, 0, [3, BUF, 1, 0]), 0);
    }
}
