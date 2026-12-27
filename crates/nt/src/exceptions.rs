//! Entrega de exceções ao programa. O kernel só monta os registradores e o registro da
//! exceção na pilha da thread; procurar quem a trata é trabalho da `ntdll`.

use crate::syscall::{Args, NtProcess, code};
use abi::{Attempt, Context, Fault, Outcome, Services, reg};
use base::layout::align_down;
use ntabi::{MACHINE_FRAME_AT, RECORD_AT, context, record, status};

type Raw = [u8; context::SIZE];

const RECORD_CODE: usize = 0;
const RECORD_ADDRESS: usize = 16;
/// Seletores que o Windows mostra aos programas: CS, DS, ES, FS, GS e SS.
const SEGMENTS: [u16; 6] = [0x33, 0x2b, 0x2b, 0x53, 0x2b, 0x2b];

pub fn fault_status(fault: Fault) -> u32 {
    match fault {
        Fault::Access { .. } => status::ACCESS_VIOLATION,
        Fault::Alignment => status::DATATYPE_MISALIGNMENT,
        Fault::Breakpoint => status::BREAKPOINT,
        Fault::Step => status::SINGLE_STEP,
        Fault::Divide => status::INTEGER_DIVIDE_BY_ZERO,
        Fault::FailFast => status::STACK_BUFFER_OVERRUN,
        Fault::Float => status::FLOAT_INVALID_OPERATION,
        Fault::IllegalInstruction => status::ILLEGAL_INSTRUCTION,
    }
}

fn put<const N: usize>(b: &mut [u8], at: usize, v: [u8; N]) {
    b[at..at + N].copy_from_slice(&v);
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(core::array::from_fn(|i| b[at + i]))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(core::array::from_fn(|i| b[at + i]))
}

fn encode(c: &Context) -> Raw {
    let mut b = [0; context::SIZE];
    put(&mut b, context::FLAGS, context::FULL.to_le_bytes());
    for (i, s) in SEGMENTS.into_iter().enumerate() {
        put(&mut b, context::SEGMENTS + i * 2, s.to_le_bytes());
    }
    put(&mut b, context::EFLAGS, (c.flags as u32).to_le_bytes());
    for (i, v) in c.general.into_iter().enumerate() {
        put(&mut b, context::GENERAL + i * 8, v.to_le_bytes());
    }
    put(&mut b, context::RIP, c.rip.to_le_bytes());
    put(&mut b, context::FLOAT, c.float);
    // O MXCSR aparece duas vezes; a de fora é a que vale na volta.
    b.copy_within(context::FLOAT + 24..context::FLOAT + 28, context::MXCSR);
    b
}

/// Aplica a `c` as partes que o CONTEXT diz conter.
fn decode(b: &Raw, c: &mut Context) {
    let flags = u32_at(b, context::FLAGS);
    for i in 0..16 {
        let part = if i == reg::RSP { context::CONTROL } else { context::INTEGER };
        if flags & part != 0 {
            c.general[i] = u64_at(b, context::GENERAL + i * 8);
        }
    }
    if flags & context::CONTROL != 0 {
        c.rip = u64_at(b, context::RIP);
        c.flags = u32_at(b, context::EFLAGS).into();
    }
    if flags & context::FLOATING_POINT != 0 {
        c.float.copy_from_slice(&b[context::FLOAT..context::FLOAT + 512]);
        put(&mut c.float, 24, u32_at(b, context::MXCSR).to_le_bytes());
    }
}

impl NtProcess {
    /// Desvia a thread para o tratador, com o contexto e o registro em sua pilha.
    fn deliver(&self, c: &Context, raw: &Raw, record: &[u8; record::SIZE], sys: &mut dyn Services) -> bool {
        const TOTAL: u64 = MACHINE_FRAME_AT as u64 + 48;
        let Some(at) = c.general[reg::RSP].checked_sub(TOTAL).map(|at| align_down(at, 16)) else { return false };
        // Sem espaço na pilha, como em um estouro, não há como entregar.
        let mut machine = [0; 40];
        for (i, v) in [c.rip, SEGMENTS[0].into(), c.flags, c.general[reg::RSP], SEGMENTS[5].into()].iter().enumerate() {
            put(&mut machine, i * 8, v.to_le_bytes());
        }
        if self.dispatcher == 0
            || sys.memory().write(at, raw).is_err()
            || sys.memory().write(at + RECORD_AT as u64, record).is_err()
            || sys.memory().write(at + MACHINE_FRAME_AT as u64, &machine).is_err()
        {
            return false;
        }
        let mut to = c.clone();
        to.general[reg::RSP] = at;
        to.rip = self.dispatcher;
        to.flags = 0x202;
        sys.set_context(&to)
    }

    pub fn deliver_fault(&mut self, fault: Fault, sys: &mut dyn Services) -> bool {
        if fault == Fault::FailFast {
            return false;
        }
        let mut c = sys.context();
        if fault == Fault::Breakpoint {
            c.rip = c.rip.wrapping_sub(1); // o Windows aponta para a instrução, e o processador, para depois
        }
        let mut b = [0; record::SIZE];
        put(&mut b, RECORD_CODE, fault_status(fault).to_le_bytes());
        put(&mut b, RECORD_ADDRESS, c.rip.to_le_bytes());
        if let Fault::Access { attempt, addr } = fault {
            let kind: u64 = match attempt {
                Attempt::Read => 0,
                Attempt::Write => 1,
                Attempt::Execute => 8,
            };
            put(&mut b, 24, 2u32.to_le_bytes());
            put(&mut b, 32, kind.to_le_bytes());
            put(&mut b, 40, addr.to_le_bytes());
        } else if fault == Fault::Breakpoint {
            put(&mut b, 24, 1u32.to_le_bytes());
        }
        self.deliver(&c, &encode(&c), &b, sys)
    }

    /// `NtContinue(contexto, alertável)`.
    pub fn continue_at(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let mut raw = [0; context::SIZE];
        sys.memory().read(a.0.r10, &mut raw).map_err(code)?;
        let mut c = sys.context();
        decode(&raw, &mut c);
        if sys.set_context(&c) { Ok(Outcome::Jump) } else { Err(status::INVALID_PARAMETER) }
    }

    /// `NtRaiseException(registro, contexto, primeira chance)`. Na segunda chance, ninguém
    /// tratou a exceção, e ela encerra o processo.
    pub fn raise(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let (mut b, mut raw) = ([0; record::SIZE], [0; context::SIZE]);
        sys.memory().read(a.0.r10, &mut b).map_err(code)?;
        sys.memory().read(a.0.rdx, &mut raw).map_err(code)?;
        let mut c = sys.context();
        decode(&raw, &mut c);
        if a.0.r8 as u8 != 0 && self.deliver(&c, &raw, &b, sys) {
            return Ok(Outcome::Jump);
        }
        let status = u32_at(&b, RECORD_CODE);
        sys.log_exception(status, u64_at(&b, RECORD_ADDRESS));
        Ok(Outcome::Exit(status as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;
    use abi::{Memory, Process, Prot, SyscallRegs};
    use alloc::string::String;
    use base::layout::PAGE;
    use ntabi::Call;

    const AREA: u64 = 0x10_0000;

    fn setup() -> (NtProcess, Fake) {
        let mut s = Fake::default();
        s.map(AREA, 4 * PAGE, Prot::RW).unwrap();
        for (i, r) in s.context.general.iter_mut().enumerate() {
            *r = 1000 + i as u64;
        }
        s.context.general[reg::RSP] = AREA + 2 * PAGE - 8;
        s.context.rip = 0x7777;
        s.context.float = core::array::from_fn(|i| i as u8);
        (NtProcess::new(AREA + 3 * PAGE, 0x7000, 0, String::from("/")), s)
    }
    fn go(p: &mut NtProcess, s: &mut Fake, call: Call, a: [u64; 3]) -> Outcome {
        let r =
            SyscallRegs { rax: call as u64, r10: a[0], rdx: a[1], r8: a[2], rsp: AREA + PAGE, ..Default::default() };
        p.syscall(&r, s)
    }

    #[test]
    fn delivers_and_returns() {
        let (mut p, mut s) = setup();
        let before = s.context.clone();
        let fault = Fault::Access { attempt: Attempt::Write, addr: 0x1234 };
        assert!(!p.fault(fault, &mut s)); // ninguém registrado
        assert_eq!(go(&mut p, &mut s, Call::SetDispatcher, [0x5000, 0, 0]), Outcome::Return(0));
        assert!(!p.fault(Fault::FailFast, &mut s));
        assert!(p.fault(fault, &mut s));
        let at = s.context.general[reg::RSP];
        assert_eq!((s.context.rip, at % 16), (0x5000, 0));
        let mut b = [0; record::SIZE];
        s.read(at + RECORD_AT as u64, &mut b).unwrap();
        assert_eq!((u32_at(&b, 0), u64_at(&b, 16)), (status::ACCESS_VIOLATION, 0x7777));
        assert_eq!((u32_at(&b, 24), u64_at(&b, 32), u64_at(&b, 40)), (2, 1, 0x1234));
        // Continuar com o contexto recebido devolve tudo ao que era.
        assert_eq!(go(&mut p, &mut s, Call::Continue, [at, 0, 0]), Outcome::Jump);
        assert_eq!(s.context, before);
        // Um endereço de volta no kernel é recusado.
        s.write(at + context::RIP as u64, &(1u64 << 63).to_le_bytes()).unwrap();
        assert_eq!(go(&mut p, &mut s, Call::Continue, [at, 0, 0]), Outcome::Return(status::INVALID_PARAMETER.into()));
    }

    #[test]
    fn no_stack_and_second_chance() {
        let (mut p, mut s) = setup();
        go(&mut p, &mut s, Call::SetDispatcher, [0x5000, 0, 0]);
        for rsp in [0, 100, AREA, AREA + 100, u64::MAX, 1 << 63] {
            s.context.general[reg::RSP] = rsp;
            assert!(!p.fault(Fault::Divide, &mut s), "{rsp:#x}");
        }
        s.write(AREA, &0xe06d_7363u32.to_le_bytes()).unwrap();
        let end = go(&mut p, &mut s, Call::RaiseException, [AREA, AREA + PAGE, 0]);
        assert_eq!(end, Outcome::Exit(0xe06d_7363u32 as i32));
        assert_eq!(
            go(&mut p, &mut s, Call::RaiseException, [0, AREA, 1]),
            Outcome::Return(status::ACCESS_VIOLATION.into())
        );
    }
}
