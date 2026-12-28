//! Processos: `fork`, `exec`, `wait`, grupos, e esperas em vários descritores.

use crate::files::{Ready, Table};
use crate::signals::Actions;
use crate::syscall::{Errno, LinuxProcess, Res, optional, pair, read_words};
use crate::threads::{Thread, Threads};
use Errno::*;
use abi::io::close;
use abi::{Fork, Launch, LaunchError, Life, LoadError, Memory, Outcome, Personality, Services, SyscallRegs};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;

/// Espaço total para argumentos e variáveis de um programa novo.
pub const MAX_TEXT: usize = 512 * 1024;
const MAX_POLL: u64 = 1024;

/// O que `exec` conserva além da entrada e da saída, quando o programa novo também é de
/// Linux.
pub struct Kept {
    pub files: Table,
    pub children: Vec<Arc<Life>>,
    pub actions: Actions,
    pub blocked: u64,
}

fn text(mem: &mut dyn Memory, addr: u64, room: &mut usize) -> Result<Vec<u8>, Errno> {
    let mut out = Vec::new();
    loop {
        let mut b = [0];
        mem.read(addr.checked_add(out.len() as u64).ok_or(Fault)?, &mut b)?;
        *room = room.checked_sub(1).ok_or(TooBig)?;
        if b[0] == 0 {
            return Ok(out);
        }
        out.push(b[0]);
    }
}

/// Vetor de textos terminado em nulo.
fn texts(mem: &mut dyn Memory, addr: u64, room: &mut usize) -> Result<Vec<Vec<u8>>, Errno> {
    let mut out = Vec::new();
    if addr == 0 {
        return Ok(out);
    }
    loop {
        let [p] = read_words(mem, addr.checked_add(out.len() as u64 * 8).ok_or(Fault)?)?;
        if p == 0 {
            return Ok(out);
        }
        *room = room.checked_sub(8).ok_or(TooBig)?;
        out.push(text(mem, p, room)?);
    }
}

fn errno(e: LaunchError) -> Errno {
    match e {
        LaunchError::NotFound => Noent,
        LaunchError::Format | LaunchError::Load(LoadError::Malformed) => Noexec,
        LaunchError::NoMemory | LaunchError::Load(LoadError::Memory(_)) => Nomem,
        LaunchError::Limit => Again,
        LaunchError::Disk => Io,
        LaunchError::Load(_) => Libbad,
    }
}

/// O estado de saída no formato de `wait`.
fn status(life: &Life) -> u32 {
    match life.killed_by.load(Relaxed) {
        0 => (life.code().unwrap_or(0) as u32 & 0xff) << 8,
        signal => signal,
    }
}

impl LinuxProcess {
    /// `fork`, `vfork` e `clone`.
    pub fn clone(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Result<Outcome, Errno> {
        const VM: u64 = 0x100;
        const SHARED: u64 = 0x200 | 0x400 | 0x800; // FS, FILES e SIGHAND
        const VFORK: u64 = 0x4000;
        const THREAD: u64 = 0x1_0000;
        const SETTLS: u64 = 0x8_0000;
        const PARENT_SETTID: u64 = 0x10_0000;
        const CHILD_CLEARTID: u64 = 0x20_0000;
        const CHILD_SETTID: u64 = 0x100_0000;
        const CHLD: u64 = 17;
        let flags = match r.rax {
            57 => CHLD,
            58 => CHLD | VM | VFORK,
            _ => r.rdi,
        };
        if flags & THREAD != 0 {
            return self.threads.clone(r, sys).map(Outcome::Return);
        }
        let known = 0xff | VM | VFORK | SETTLS | PARENT_SETTID | CHILD_CLEARTID | CHILD_SETTID;
        // Dividir memória sem suspender quem cria, ou dividir descritores, só com threads.
        if flags & !known != 0 || flags & SHARED != 0 || flags & VM != 0 && flags & VFORK == 0 {
            return Err(Inval);
        }
        let (stack, parent_at, child_at, tls) = if r.rax == 56 { (r.rsi, r.rdx, r.r10, r.r8) } else { (0, 0, 0, 0) };
        if flags & PARENT_SETTID != 0 {
            sys.memory().write(parent_at, &[0; 4])?;
        }
        // A máscara e a pilha alternativa são herdadas; os sinais pendentes, não.
        let signals = self.threads.of(sys).signals.for_child();
        let clear = if flags & CHILD_CLEARTID != 0 { child_at } else { 0 };
        let me = Box::new(Self {
            files: self.files.inherit(false),
            actions: self.actions.clone(),
            children: Vec::new(),
            program: self.program.clone(),
            threads: Threads::starting(Thread::new(clear, signals)),
            ..*self
        });
        let how = Fork {
            stack: (stack != 0).then_some(stack),
            tls: (flags & SETTLS != 0).then_some(tls),
            number_at: (flags & CHILD_SETTID != 0).then_some(child_at),
            share: flags & VM != 0,
        };
        // Se falhar, as cópias dos descritores somem, e os originais continuam aqui.
        let life = sys.fork(me, &how).ok_or(Again)?;
        self.children.push(life.clone());
        if flags & PARENT_SETTID != 0 {
            let _ = sys.memory().write(parent_at, &life.pid.to_le_bytes());
        }
        if flags & VFORK != 0 {
            return Ok(self.threads.borrowed(life, sys));
        }
        Ok(Outcome::Return(life.pid.into()))
    }

    /// `execve`. Se der certo, este processo deixa de existir como era.
    pub fn execute(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Result<(), Errno> {
        const CWD: u64 = -100i64 as u64;
        let program = self.files.path(CWD, r.rdi, sys)?;
        let mut room = MAX_TEXT;
        let mut args = texts(sys.memory(), r.rsi, &mut room)?;
        let env = texts(sys.memory(), r.rdx, &mut room)?;
        if args.is_empty() {
            args.push(program.clone().into_bytes());
        }
        let blocked = self.threads.of(sys).signals.blocked;
        let program = if program == "/proc/self/exe" { self.program.clone() } else { program };
        let mut launch = Launch {
            program,
            args,
            line: None,
            env: Some(env),
            from: Personality::Linux,
            cwd: self.files.cwd.clone(),
            streams: self.files.streams(),
            own: Some(Box::new(Kept {
                files: self.files.inherit(true),
                children: self.children.clone(),
                actions: self.actions.after_exec(),
                blocked,
            })),
            suspended: false,
        };
        let result = sys.replace(&mut launch);
        for s in launch.streams.into_iter().flatten() {
            close(s, sys);
        }
        if let Some(mut k) = launch.own.and_then(|k| k.downcast::<Kept>().ok()) {
            k.files.close_all(sys);
        }
        result.map_err(errno)
    }

    /// `wait4` e `waitid`.
    pub fn wait_child(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const NOHANG: u64 = 1;
        const EXITED: u64 = 4;
        const NOWAIT: u64 = 0x100_0000;
        let own_group = sys.life().group.load(Relaxed);
        let (target, options) = if r.rax == 61 {
            (r.rdi as i32, r.rdx)
        } else {
            let id = r.rsi as i32;
            let target = match r.rdi {
                0 => -1,
                1 if id > 0 => id,
                2 if id == 0 => 0,
                2 if id > 1 => -id,
                _ => return Err(Inval),
            };
            if r.r10 & EXITED == 0 {
                return Err(Inval); // só o fim pode ser esperado
            }
            (target, r.r10)
        };
        if self.actions.discards_children() {
            self.children.retain(|c| c.code().is_none());
        }
        let matches = |c: &Life| match target {
            -1 => true,
            0 => c.group.load(Relaxed) == own_group,
            1.. => c.pid == target as u32,
            _ => c.group.load(Relaxed) == target.unsigned_abs(),
        };
        if !self.children.iter().any(|c| matches(c)) {
            return Err(Child);
        }
        let Some(i) = self.children.iter().position(|c| matches(c) && c.code().is_some()) else {
            if options & NOHANG == 0 {
                return Err(Blocked);
            }
            if r.rax == 247 {
                optional(sys.memory(), r.rdx, &[0; 128])?;
            }
            return Ok(0);
        };
        let life = &self.children[i];
        let (pid, status) = (life.pid, status(life));
        if r.rax == 61 {
            optional(sys.memory(), r.rsi, &status.to_le_bytes())?;
            optional(sys.memory(), r.r10, &[0; 144])?; // uso de recursos, ainda não medido
        } else {
            let (code, value) = if status & 0x7f == 0 { (1u32, status >> 8) } else { (2, status) };
            let mut info = [0u8; 128];
            for (at, v) in [(0, 17), (8, code), (16, pid), (24, value)] {
                info[at..][..4].copy_from_slice(&v.to_le_bytes());
            }
            optional(sys.memory(), r.rdx, &info)?;
        }
        if r.rax == 61 || options & NOWAIT == 0 {
            self.children.remove(i);
        }
        Ok(if r.rax == 61 { pid.into() } else { 0 })
    }

    /// `setpgid`, `getpgrp`, `setsid`, `getpgid` e `getsid`.
    pub fn group(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        let me = sys.life();
        let pid = r.rdi as u32;
        let find = |pid: u32| {
            if pid == 0 || pid == me.pid {
                return Ok(me.clone());
            }
            self.children.iter().find(|c| c.pid == pid && c.code().is_none()).cloned().ok_or(Srch)
        };
        match r.rax {
            111 => Ok(me.group.load(Relaxed).into()),
            121 => Ok(find(pid)?.group.load(Relaxed).into()),
            124 => Ok(find(pid)?.session.load(Relaxed).into()),
            112 => {
                if me.group.load(Relaxed) == me.pid
                    && sys.lives().iter().any(|l| l.pid != me.pid && l.group.load(Relaxed) == me.pid)
                {
                    return Err(Perm);
                }
                me.group.store(me.pid, Relaxed);
                me.session.store(me.pid, Relaxed);
                Ok(me.pid.into())
            }
            _ => {
                let (life, group) = (find(pid)?, r.rsi as u32);
                if group > i32::MAX as u32 {
                    return Err(Inval);
                }
                let group = if group == 0 { life.pid } else { group };
                if group != life.pid && !sys.lives().iter().any(|l| l.group.load(Relaxed) == group) {
                    return Err(Perm);
                }
                life.group.store(group, Relaxed);
                Ok(0)
            }
        }
    }

    /// `alarm`, `setitimer` e `getitimer`, só com o relógio comum.
    pub fn alarm(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const MICRO: u64 = 1_000_000;
        let life = sys.life();
        let now = sys.uptime_ns();
        let [next, every] = [&life.alarm[0], &life.alarm[1]].map(|a| a.load(Relaxed));
        let left = if next == 0 { 0 } else { next.saturating_sub(now).max(1) };
        if r.rax == 37 {
            let secs = r.rdi as u32;
            life.alarm[1].store(0, Relaxed);
            life.alarm[0].store(if secs == 0 { 0 } else { sys.after(u64::from(secs) * 1_000_000_000) }, Relaxed);
            return Ok(left.div_ceil(1_000_000_000));
        }
        if r.rdi != 0 {
            return Err(Inval);
        }
        let new = if r.rax == 38 && r.rsi != 0 {
            let [es, eu, vs, vu] = read_words(sys.memory(), r.rsi)?;
            if eu >= MICRO || vu >= MICRO || es > u64::from(u32::MAX) || vs > u64::from(u32::MAX) {
                return Err(Inval);
            }
            Some([(vs * MICRO + vu) * 1000, (es * MICRO + eu) * 1000])
        } else {
            None
        };
        let out = if r.rax == 36 { r.rsi } else { r.rdx };
        let mut b = [0; 32];
        b[..16].copy_from_slice(&pair(every / 1_000_000_000, every % 1_000_000_000 / 1000));
        b[16..].copy_from_slice(&pair(left / 1_000_000_000, left % 1_000_000_000 / 1000));
        optional(sys.memory(), out, &b)?;
        if r.rax == 38 {
            let [value, every] = new.unwrap_or_default();
            life.alarm[1].store(every, Relaxed);
            life.alarm[0].store(if value == 0 { 0 } else { sys.after(value) }, Relaxed);
        }
        Ok(0)
    }

    /// Fixa o prazo na primeira tentativa. `true` se ele já passou.
    fn expired(
        &mut self,
        timeout: impl FnOnce(&mut dyn Services) -> Result<Option<u64>, Errno>,
        sys: &mut dyn Services,
    ) -> Result<bool, Errno> {
        let until = match self.threads.of(sys).deadline {
            Some(d) => d,
            None => {
                let d = timeout(sys)?.map(|ns| if ns == 0 { 0 } else { sys.after(ns) });
                self.threads.of(sys).deadline = Some(d);
                d
            }
        };
        Ok(until.is_some_and(|t| sys.uptime_ns() >= t))
    }

    fn timespec(at: u64, unit: u64, sys: &mut dyn Services) -> Result<Option<u64>, Errno> {
        if at == 0 {
            return Ok(None);
        }
        let [secs, part] = read_words(sys.memory(), at)?;
        if secs > i64::MAX as u64 || part >= unit {
            return Err(Inval);
        }
        Ok(Some(secs.saturating_mul(1_000_000_000).saturating_add(part * (1_000_000_000 / unit))))
    }

    /// `poll` e `ppoll`.
    pub fn poll(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const IN: u16 = 0x41; // IN e RDNORM
        const OUT: u16 = 0x104;
        const ERR: u16 = 8;
        const HUP: u16 = 0x10;
        const INVALID: u16 = 0x20;
        let (fds, count) = (r.rdi, r.rsi);
        if count > MAX_POLL {
            return Err(Inval);
        }
        let limit = |sys: &mut dyn Services| match (r.rax, r.rdx as i32) {
            (7, ..0) => Ok(None),
            (7, ms) => Ok(Some(ms as u64 * 1_000_000)),
            _ => Self::timespec(r.rdx, 1_000_000_000, sys),
        };
        let expired = self.expired(limit, sys)?;
        let mut hits = 0;
        for i in 0..count {
            let at = fds.checked_add(i * 8).ok_or(Fault)?;
            let mut b = [0; 6];
            sys.memory().read(at, &mut b)?;
            let fd = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let wanted = u16::from_le_bytes([b[4], b[5]]);
            let found = if fd < 0 {
                0
            } else {
                match self.files.ready(fd as u64, sys) {
                    Err(_) => INVALID,
                    Ok(Ready { read, write, closed }) => {
                        let writing = if closed && write { ERR } else { 0 };
                        (wanted & (if read { IN } else { 0 } | if write { OUT } else { 0 }))
                            | writing
                            | if closed && !write { HUP } else { 0 }
                    }
                }
            };
            hits += u64::from(found != 0);
            sys.memory().write(at + 6, &found.to_le_bytes())?;
        }
        if hits > 0 || expired { Ok(hits) } else { Err(Pending) }
    }

    /// `select` e `pselect6`.
    pub fn select(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Res {
        const WORDS: usize = 16;
        let count = r.rdi as u32;
        if count > MAX_POLL as u32 {
            return Err(Inval);
        }
        let unit = if r.rax == 23 { 1_000_000 } else { 1_000_000_000 };
        let expired = self.expired(|sys| Self::timespec(r.r8, unit, sys), sys)?;
        let words = (count as usize).div_ceil(64);
        let sets = [r.rsi, r.rdx, r.r10];
        let mut wanted = [[0u64; WORDS]; 3];
        for (set, at) in wanted.iter_mut().zip(sets) {
            for (i, w) in set[..words].iter_mut().enumerate().filter(|_| at != 0) {
                [*w] = read_words(sys.memory(), at.checked_add(i as u64 * 8).ok_or(Fault)?)?;
            }
        }
        let mut found = [[0u64; WORDS]; 3];
        let mut hits = 0;
        for fd in 0..count as usize {
            let (word, bit) = (fd / 64, 1u64 << (fd % 64));
            if wanted.iter().all(|s| s[word] & bit == 0) {
                continue;
            }
            let ready = self.files.ready(fd as u64, sys)?;
            for (k, on) in [ready.read || ready.closed, ready.write, false].into_iter().enumerate() {
                if on && wanted[k][word] & bit != 0 {
                    found[k][word] |= bit;
                    hits += 1;
                }
            }
        }
        if hits == 0 && !expired {
            return Err(Pending);
        }
        for (set, at) in found.iter().zip(sets) {
            for (i, w) in set[..words].iter().enumerate().filter(|_| at != 0) {
                sys.memory().write(at + i as u64 * 8, &w.to_le_bytes())?;
            }
        }
        Ok(hits)
    }
}

impl Kept {
    /// Estado de um programa que não veio de `exec`.
    pub fn fresh(launch: &mut Launch) -> Self {
        Self {
            files: Table::new(&launch.cwd, core::mem::take(&mut launch.streams)),
            children: Vec::new(),
            actions: Actions::default(),
            blocked: 0,
        }
    }
}

/// Variáveis para um programa Linux iniciado por um de Windows: as que não têm um
/// significado próprio aqui.
pub fn translate(env: &[Vec<u8>], default: &[&str]) -> Vec<Vec<u8>> {
    let name = |v: &[u8]| v.split(|&c| c == b'=').next().unwrap_or(v).to_ascii_uppercase();
    let mut out: Vec<Vec<u8>> = default.iter().map(|v| v.as_bytes().to_vec()).collect();
    for v in env.iter().filter(|v| !v.starts_with(b"=")) {
        if !out.iter().any(|o| name(o) == name(v)) && !matches!(&name(v)[..], b"TEMP" | b"TMP") {
            out.push(v.clone());
        }
    }
    out
}
