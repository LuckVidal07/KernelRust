//! Chamadas de sistema feitas pela nossa `ntdll`.

use crate::pe::Image;
use abi::{Fault, LoadError, MemError, Memory, Outcome, Process, Prot, Services, SyscallRegs};
use alloc::collections::BTreeMap;
use alloc::string::String;
use base::layout::{PAGE, USER_MIN, USER_TOP, align_down, align_up};
use ntabi::{CURRENT_PROCESS, Call, STDERR, STDIN, STDOUT, mem, status, teb};

type Res = Result<(), u32>;

const CHUNK: usize = 1024;
/// Limite de reservas por processo, para conter o uso de memória do kernel.
const MAX_REGIONS: usize = 4096;
/// Intervalos de 100 ns entre 1601 e 1970.
const EPOCH_1601: u64 = 116_444_736_000_000_000;

fn code(e: MemError) -> u32 {
    match e {
        MemError::BadAddress => status::ACCESS_VIOLATION,
        MemError::Overlap => status::CONFLICTING_ADDRESSES,
        MemError::OutOfMemory => status::NO_MEMORY,
        MemError::WritableCode => status::ACCESS_DENIED,
    }
}

pub struct NtProcess {
    teb: u64,
    started: bool,
    /// Reservas de `NtAllocateVirtualMemory`: base e tamanho.
    regions: BTreeMap<u64, u64>,
    /// Falta entregar o `\n` de um fim de linha já iniciado.
    pending_lf: bool,
}

impl NtProcess {
    pub fn new(teb: u64) -> Self {
        Self { teb, started: false, regions: BTreeMap::new(), pending_lf: false }
    }

    fn write_file(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (iosb, mut addr, len) = (a.stack(0, sys)?, a.stack(1, sys)?, a.stack(2, sys)? as u32);
        if a.0.r10 != STDOUT && a.0.r10 != STDERR {
            return Err(status::INVALID_HANDLE);
        }
        let mut buf = [0; CHUNK];
        let mut left = len as usize;
        while left > 0 {
            let part = &mut buf[..left.min(CHUNK)];
            sys.memory().read(addr, part).map_err(code)?;
            sys.console_write(part);
            left -= part.len();
            addr += part.len() as u64;
        }
        finish_io(iosb, len, sys)
    }

    fn read_file(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (iosb, addr, len) = (a.stack(0, sys)?, a.stack(1, sys)?, a.stack(2, sys)? as u32 as usize);
        if a.0.r10 != STDIN {
            return Err(status::INVALID_HANDLE);
        }
        let mut buf = [0; CHUNK];
        let n = self.read_console(&mut buf[..len.min(CHUNK)], sys);
        sys.memory().write(addr, &buf[..n]).map_err(code)?;
        finish_io(iosb, n as u32, sys)
    }

    /// Lê do console trocando o fim de linha por `\r\n`, como no Windows.
    fn read_console(&mut self, buf: &mut [u8], sys: &mut dyn Services) -> usize {
        if buf.is_empty() {
            return 0;
        }
        if core::mem::take(&mut self.pending_lf) {
            buf[0] = b'\n';
            return 1;
        }
        let room = (buf.len() - 1).max(1);
        let n = sys.console_read(&mut buf[..room]);
        if n > 0 && buf[n - 1] == b'\n' {
            buf[n - 1] = b'\r';
            if n < buf.len() {
                buf[n] = b'\n';
                return n + 1;
            }
            self.pending_lf = true;
        }
        n
    }

    /// Reserva que contém `addr`.
    fn region(&self, addr: u64) -> Option<(u64, u64)> {
        self.regions.range(..=addr).next_back().map(|(&b, &l)| (b, l)).filter(|&(b, l)| addr < b + l)
    }

    fn allocate(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let kind = a.stack(0, sys)? as u32;
        let prot = protection(a.stack(1, sys)? as u32)?;
        let m = sys.memory();
        let (want, len) = (read_u64(m, a.0.rdx)?, read_u64(m, a.0.r9)?);
        if len == 0 || len > USER_TOP || kind & !(mem::COMMIT | mem::RESERVE | 0x10_0000) != 0 {
            return Err(status::INVALID_PARAMETER);
        }
        if prot.write && prot.exec {
            return Err(status::ACCESS_DENIED);
        }
        // Compromisso sem endereço reserva também.
        let reserve = kind & mem::RESERVE != 0 || want == 0;
        if !reserve && kind & mem::COMMIT == 0 {
            return Err(status::INVALID_PARAMETER);
        }
        let start = align_down(want, if reserve { mem::GRANULARITY } else { PAGE });
        let len = align_up(want - start + len, PAGE);
        let base = if reserve {
            let base = if want == 0 {
                let at = m.reserve(len.checked_add(mem::GRANULARITY).ok_or(status::NO_MEMORY)?).map_err(code)?;
                align_up(at, mem::GRANULARITY)
            } else {
                start
            };
            let end = base.checked_add(len).filter(|&e| base >= USER_MIN && e <= USER_TOP);
            let end = end.ok_or(status::INVALID_PARAMETER)?;
            let taken = self.region(end - 1).is_some_and(|(b, l)| b + l > base)
                || self.regions.range(base..end).next().is_some();
            // A faixa pode ter algo que não veio daqui: imagens, pilha, TEB.
            if taken || !m.is_free(base, len) {
                return Err(status::CONFLICTING_ADDRESSES);
            }
            if self.regions.len() >= MAX_REGIONS {
                return Err(status::NO_MEMORY);
            }
            base
        } else {
            let (b, l) = self.region(start).ok_or(status::CONFLICTING_ADDRESSES)?;
            if start + len > b + l {
                return Err(status::CONFLICTING_ADDRESSES);
            }
            start
        };
        if kind & mem::COMMIT != 0 {
            commit(m, base, len, prot, reserve)?;
        }
        if reserve {
            self.regions.insert(base, len);
        }
        m.write(a.0.rdx, &base.to_le_bytes()).map_err(code)?;
        m.write(a.0.r9, &len.to_le_bytes()).map_err(code)
    }

    fn free(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let m = sys.memory();
        let (addr, len) = (read_u64(m, a.0.rdx)?, read_u64(m, a.0.r8)?);
        let (base, size) = self.region(addr).ok_or(status::INVALID_PARAMETER)?;
        let (start, len) = match a.0.r9 as u32 {
            mem::RELEASE if addr == base && (len == 0 || align_up(len.min(USER_TOP), PAGE) == size) => {
                self.regions.remove(&base);
                (base, size)
            }
            mem::DECOMMIT if len == 0 && addr == base => (base, size),
            mem::DECOMMIT if len != 0 && len <= base + size - addr => {
                let start = align_down(addr, PAGE);
                (start, align_up(addr + len, PAGE) - start)
            }
            _ => return Err(status::INVALID_PARAMETER),
        };
        m.unmap(start, len).map_err(code)?;
        m.write(a.0.rdx, &start.to_le_bytes()).map_err(code)?;
        m.write(a.0.r8, &len.to_le_bytes()).map_err(code)
    }

    fn query(&self, a: &Args, sys: &mut dyn Services) -> Res {
        const MAX_PAGES: u64 = 0x1_0000;
        let len = a.stack(0, sys)?;
        if a.0.r8 as u32 != 0 || len < 48 {
            return Err(status::INVALID_PARAMETER);
        }
        let m = sys.memory();
        let start = align_down(a.0.rdx, PAGE);
        if start >= USER_TOP {
            return Err(status::INVALID_PARAMETER);
        }
        let prot = m.query(start);
        let region = self.region(start);
        let end = region.map_or(USER_TOP, |(b, l)| b + l);
        let mut stop = start + PAGE;
        while stop < end && stop - start < MAX_PAGES * PAGE && m.query(stop) == prot && self.region(stop) == region {
            stop += PAGE;
        }
        let state = match (prot, region) {
            (Some(_), _) => mem::COMMIT,
            (None, Some(_)) => mem::RESERVE,
            _ => mem::FREE,
        };
        let page = prot.map_or(0, page_flags);
        let kind = if state == mem::FREE { 0 } else { mem::PRIVATE };
        let mut out = [0u8; 48];
        out[..8].copy_from_slice(&start.to_le_bytes());
        out[8..16].copy_from_slice(&region.map_or(start, |r| r.0).to_le_bytes());
        out[16..20].copy_from_slice(&page.to_le_bytes());
        out[24..32].copy_from_slice(&(stop - start).to_le_bytes());
        out[32..36].copy_from_slice(&state.to_le_bytes());
        out[36..40].copy_from_slice(&page.to_le_bytes());
        out[40..44].copy_from_slice(&kind.to_le_bytes());
        m.write(a.0.r9, &out).map_err(code)
    }

    fn call(&mut self, call: Call, a: &Args, sys: &mut dyn Services) -> Res {
        let r = a.0;
        // O primeiro argumento destas é o processo; só existe o próprio.
        let own = matches!(
            call,
            Call::AllocateVirtualMemory
                | Call::FreeVirtualMemory
                | Call::ProtectVirtualMemory
                | Call::QueryVirtualMemory
        );
        if own && r.r10 != CURRENT_PROCESS {
            return Err(status::INVALID_HANDLE);
        }
        match call {
            Call::TerminateProcess => Err(status::INVALID_HANDLE), // o próprio é tratado antes
            Call::WriteFile => self.write_file(a, sys),
            Call::ReadFile => self.read_file(a, sys),
            Call::AllocateVirtualMemory => self.allocate(a, sys),
            Call::FreeVirtualMemory => self.free(a, sys),
            Call::ProtectVirtualMemory => {
                let old_at = a.stack(0, sys)?;
                let prot = protection(r.r9 as u32)?;
                let m = sys.memory();
                let (addr, len) = (read_u64(m, r.rdx)?, read_u64(m, r.r8)?);
                let end = addr.checked_add(len).filter(|&e| e <= USER_TOP).ok_or(status::INVALID_PARAMETER)?;
                let start = align_down(addr, PAGE);
                let len = align_up(end, PAGE) - start;
                let old = page_flags(m.query(start).ok_or(status::CONFLICTING_ADDRESSES)?);
                // Grava antes de mudar: a própria página pode deixar de aceitar escrita.
                m.write(old_at, &old.to_le_bytes()).map_err(code)?;
                m.write(r.rdx, &start.to_le_bytes()).map_err(code)?;
                m.write(r.r8, &len.to_le_bytes()).map_err(code)?;
                m.protect(start, len, prot).map_err(code)
            }
            Call::QueryVirtualMemory => self.query(a, sys),
            Call::DelayExecution => {
                let t = read_u64(sys.memory(), r.rdx)? as i64;
                // Negativo: duração; positivo: instante absoluto. Unidades de 100 ns.
                let units = if t < 0 { t.unsigned_abs() } else { (t as u64).saturating_sub(system_time(sys)) };
                if units > 0 {
                    sys.sleep_ns(units.saturating_mul(100));
                }
                Ok(())
            }
            Call::YieldExecution => {
                sys.yield_now();
                Ok(())
            }
            Call::QuerySystemTime => {
                let t = system_time(sys);
                sys.memory().write(r.r10, &t.to_le_bytes()).map_err(code)
            }
            Call::QueryPerformanceCounter => {
                let t = sys.uptime_ns() / 100;
                sys.memory().write(r.r10, &t.to_le_bytes()).map_err(code)?;
                if r.rdx != 0 {
                    sys.memory().write(r.rdx, &10_000_000u64.to_le_bytes()).map_err(code)?;
                }
                Ok(())
            }
            Call::MapImage => {
                let mut name = [0; 64];
                let name = name.get_mut(..r.rdx as usize).ok_or(status::OBJECT_NAME_NOT_FOUND)?;
                sys.memory().read(r.r10, name).map_err(code)?;
                let name = String::from_utf8_lossy(name);
                let bytes = sys.file(&name).ok_or(status::DLL_NOT_FOUND)?;
                let base = Image::parse(bytes).and_then(|i| i.map(sys.memory())).map_err(|e| match e {
                    LoadError::Memory(e) => code(e),
                    _ => status::INVALID_IMAGE_FORMAT,
                })?;
                sys.memory().write(r.r8, &base.to_le_bytes()).map_err(code)
            }
            Call::Random => {
                let mut buf = [0; 256];
                let part = buf.get_mut(..r.rdx as usize).ok_or(status::INVALID_PARAMETER)?;
                if !sys.random(part) {
                    return Err(status::NOT_SUPPORTED);
                }
                sys.memory().write(r.r10, part).map_err(code)
            }
            Call::ConsoleSize => {
                let (rows, cols) = sys.console_size();
                let v = u32::from(rows) << 16 | u32::from(cols);
                sys.memory().write(r.r10, &v.to_le_bytes()).map_err(code)
            }
        }
    }
}

impl Process for NtProcess {
    fn syscall(&mut self, r: &SyscallRegs, sys: &mut dyn Services) -> Outcome {
        if !core::mem::replace(&mut self.started, true) {
            // O número do processo só existe depois do carregamento.
            let pid = u64::from(sys.pid()).to_le_bytes();
            for at in [teb::PROCESS_ID, teb::THREAD_ID] {
                let _ = sys.memory().write(self.teb + at as u64, &pid);
            }
        }
        let Some(&call) = Call::ALL.get(r.rax as u32 as usize) else {
            sys.log_unknown(r.rax);
            return Outcome::Return(status::NOT_IMPLEMENTED.into());
        };
        if call == Call::TerminateProcess && (r.r10 == CURRENT_PROCESS || r.r10 == 0) {
            return Outcome::Exit(r.rdx as i32);
        }
        Outcome::Return(self.call(call, &Args(r), sys).err().unwrap_or(status::SUCCESS).into())
    }

    fn fault_code(&self, fault: Fault) -> i32 {
        (match fault {
            Fault::Access => status::ACCESS_VIOLATION,
            Fault::Alignment => status::DATATYPE_MISALIGNMENT,
            Fault::Breakpoint => status::BREAKPOINT,
            Fault::Divide => status::INTEGER_DIVIDE_BY_ZERO,
            Fault::FailFast => status::STACK_BUFFER_OVERRUN,
            Fault::Float => status::FLOAT_INVALID_OPERATION,
            Fault::IllegalInstruction => status::ILLEGAL_INSTRUCTION,
        }) as i32
    }
}

struct Args<'a>(&'a SyscallRegs);

impl Args<'_> {
    /// Argumentos a partir do quinto, que ficam na pilha.
    fn stack(&self, i: u64, sys: &mut dyn Services) -> Result<u64, u32> {
        read_u64(sys.memory(), self.0.rsp.wrapping_add(0x28 + i * 8))
    }
}

fn read_u64(m: &mut dyn Memory, addr: u64) -> Result<u64, u32> {
    let mut b = [0; 8];
    m.read(addr, &mut b).map_err(code)?;
    Ok(u64::from_le_bytes(b))
}

/// Preenche `IO_STATUS_BLOCK`.
fn finish_io(iosb: u64, done: u32, sys: &mut dyn Services) -> Res {
    let mut b = [0; 16];
    b[8..12].copy_from_slice(&done.to_le_bytes());
    sys.memory().write(iosb, &b).map_err(code)
}

fn system_time(sys: &dyn Services) -> u64 {
    EPOCH_1601 + sys.boot_time() * 10_000_000 + sys.uptime_ns() / 100
}

fn protection(p: u32) -> Result<Prot, u32> {
    let (read, write, exec) = match p {
        mem::NOACCESS => (false, false, false),
        mem::READONLY => (true, false, false),
        mem::READWRITE | mem::WRITECOPY => (true, true, false),
        mem::EXECUTE | mem::EXECUTE_READ => (true, false, true),
        mem::EXECUTE_READWRITE | mem::EXECUTE_WRITECOPY => (true, true, true),
        _ => return Err(status::INVALID_PARAMETER),
    };
    Ok(Prot { read, write, exec })
}

fn page_flags(p: Prot) -> u32 {
    match (p.read, p.write, p.exec) {
        (false, ..) => mem::NOACCESS,
        (true, false, false) => mem::READONLY,
        (true, true, false) => mem::READWRITE,
        (true, false, true) => mem::EXECUTE_READ,
        (true, true, true) => mem::EXECUTE_READWRITE,
    }
}

/// Compromete páginas. Em reservas antigas, as já comprometidas são mantidas e só
/// trocam de permissão, como no Windows.
fn commit(m: &mut dyn Memory, base: u64, len: u64, prot: Prot, fresh: bool) -> Res {
    if fresh {
        return m.map(base, len, prot).map_err(code);
    }
    for at in (base..base + len).step_by(PAGE as usize) {
        match m.query(at) {
            Some(_) => m.protect(at, PAGE, prot),
            None => m.map(at, PAGE, prot),
        }
        .map_err(code)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;

    const AREA: u64 = 0x10_0000;
    fn setup() -> (NtProcess, Fake) {
        let mut f = Fake::default();
        f.map(AREA, 4 * PAGE, Prot::RW).unwrap();
        (NtProcess::new(AREA + 2 * PAGE), f)
    }
    /// Quatro argumentos em registradores e os demais na pilha.
    fn go(p: &mut NtProcess, s: &mut Fake, call: Call, a: &[u64]) -> u32 {
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let rsp = AREA + PAGE;
        for i in 4..a.len() {
            s.write(rsp + 8 + i as u64 * 8, &a[i].to_le_bytes()).unwrap();
        }
        let r =
            SyscallRegs { rax: call as u64, r10: at(0), rdx: at(1), r8: at(2), r9: at(3), rsp, ..Default::default() };
        match p.syscall(&r, s) {
            Outcome::Return(v) => v as u32,
            Outcome::Exit(c) => panic!("saiu com {c}"),
        }
    }
    fn put(s: &mut Fake, at: u64, v: u64) -> u64 {
        s.write(AREA + at, &v.to_le_bytes()).unwrap();
        AREA + at
    }
    fn val(s: &mut Fake, at: u64) -> u64 {
        read_u64(s, AREA + at).unwrap()
    }
    const ME: u64 = CURRENT_PROCESS;

    #[test]
    fn numbers_match_table() {
        for (i, c) in Call::ALL.into_iter().enumerate() {
            assert_eq!(c as usize, i);
        }
    }

    #[test]
    fn reserve_commit_release() {
        let (mut p, mut s) = setup();
        let (b, n) = (put(&mut s, 0, 0), put(&mut s, 8, 100_000));
        let alloc = |p: &mut _, s: &mut _, kind: u32, prot: u32| {
            go(p, s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), prot.into()])
        };
        assert_eq!(alloc(&mut p, &mut s, mem::RESERVE, mem::READWRITE), 0);
        let base = val(&mut s, 0);
        assert_eq!((base % mem::GRANULARITY, val(&mut s, 8)), (0, align_up(100_000, PAGE)));
        assert!(s.write(base, &[1]).is_err());
        // Compromete só a segunda página.
        put(&mut s, 0, base + PAGE);
        put(&mut s, 8, 1);
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), 0);
        assert!(s.write(base + PAGE, &[7]).is_ok() && s.write(base, &[1]).is_err());
        // Comprometer de novo não apaga.
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), 0);
        let mut x = [0];
        s.read(base + PAGE, &mut x).unwrap();
        assert_eq!(x, [7]);
        // Fora da reserva, sobreposta, e gravável com execução.
        put(&mut s, 0, base + (100 << 12));
        assert_eq!(alloc(&mut p, &mut s, mem::COMMIT, mem::READWRITE), status::CONFLICTING_ADDRESSES);
        put(&mut s, 0, base);
        assert_eq!(alloc(&mut p, &mut s, mem::RESERVE, mem::READWRITE), status::CONFLICTING_ADDRESSES);
        put(&mut s, 0, 0);
        assert_eq!(alloc(&mut p, &mut s, 0x3000, mem::EXECUTE_READWRITE), status::ACCESS_DENIED);
        // Liberação exige a base; depois dela a memória some.
        let free = |p: &mut _, s: &mut _| go(p, s, Call::FreeVirtualMemory, &[ME, b, n, mem::RELEASE.into()]);
        put(&mut s, 0, base + PAGE);
        put(&mut s, 8, 0);
        assert_eq!(free(&mut p, &mut s), status::INVALID_PARAMETER);
        put(&mut s, 0, base);
        assert_eq!(free(&mut p, &mut s), 0);
        assert!(s.read(base + PAGE, &mut x).is_err());
        assert_eq!(free(&mut p, &mut s), status::INVALID_PARAMETER);
    }

    #[test]
    fn cannot_reserve_over_existing_memory() {
        let (mut p, mut s) = setup();
        let (b, n) = (put(&mut s, 0, AREA), put(&mut s, 8, 1));
        for kind in [mem::RESERVE, mem::RESERVE | mem::COMMIT] {
            let r = go(&mut p, &mut s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), 2]);
            assert_eq!(r, status::CONFLICTING_ADDRESSES);
        }
    }

    #[test]
    fn hostile_sizes_do_not_overflow() {
        let (mut p, mut s) = setup();
        for want in [0, 1, PAGE, 0xffff, USER_TOP - 1, USER_TOP, u64::MAX] {
            for len in [0, 1, USER_TOP, USER_TOP + 1, u64::MAX] {
                for kind in [0, mem::COMMIT, mem::RESERVE, 0x3000, u32::MAX] {
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    if len == 1 && want == 0 {
                        continue;
                    }
                    let r = go(&mut p, &mut s, Call::AllocateVirtualMemory, &[ME, b, 0, n, kind.into(), 4]);
                    if len != 1 {
                        assert_ne!(r, 0, "{want:#x} {len:#x} {kind:#x}");
                    }
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    go(&mut p, &mut s, Call::FreeVirtualMemory, &[ME, b, n, kind.into()]);
                    let (b, n) = (put(&mut s, 0, want), put(&mut s, 8, len));
                    go(&mut p, &mut s, Call::ProtectVirtualMemory, &[ME, b, n, 4, AREA + 16]);
                }
            }
        }
    }

    #[test]
    fn write_and_protect() {
        let (mut p, mut s) = setup();
        s.write(AREA + 100, b"oi").unwrap();
        let w = |h, a, n| [h, 0, 0, 0, AREA + 32, a, n, 0, 0];
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDOUT, AREA + 100, 2)), 0);
        assert_eq!(s.output, b"oi");
        assert_eq!(val(&mut s, 40), 2);
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDIN, AREA + 100, 2)), status::INVALID_HANDLE);
        assert_eq!(go(&mut p, &mut s, Call::WriteFile, &w(STDOUT, 0xffff_8000_0000_0000, 2)), status::ACCESS_VIOLATION);
        let (b, n) = (put(&mut s, 0, AREA + 3 * PAGE + 5), put(&mut s, 8, 1));
        assert_eq!(go(&mut p, &mut s, Call::ProtectVirtualMemory, &[ME, b, n, 2, AREA + 16]), 0);
        assert_eq!(val(&mut s, 16) as u32, mem::READWRITE);
        assert!(s.write(AREA + 3 * PAGE, &[0]).is_err());
        assert_eq!(go(&mut p, &mut s, Call::QueryVirtualMemory, &[ME, AREA + 3 * PAGE, 0, AREA + 200, 48]), 0);
        assert_eq!(val(&mut s, 200 + 24), PAGE);
        assert_eq!(val(&mut s, 200 + 36) as u32, mem::READONLY);
    }
}
