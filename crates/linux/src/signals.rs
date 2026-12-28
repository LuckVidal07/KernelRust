//! Sinais: tratadores, máscaras e entrega.
//!
//! Um sinal enviado fica pendente no processo (`Life::signals`) ou em uma thread, e é
//! entregue quando ela volta ao programa. SIGSTOP e os outros que param um processo são
//! ignorados.

use crate::syscall::{Errno, LinuxProcess, Res, optional, read_words};
use Errno::*;
use abi::{Attempt, Context, Fault as Trap, Outcome, Services, lethal, reg};
use base::layout::align_down;
use core::sync::atomic::Ordering::Relaxed;

pub const KILL: u32 = 9;
pub const PIPE: u32 = 13;
pub const CHILD: u32 = 17;
const STOP: u32 = 19;
/// Sinais que nenhum programa pode tratar nem adiar.
const FORCED: u64 = bit(KILL) | bit(STOP);

const DEFAULT: u64 = 0;
pub const IGNORE: u64 = 1;

const ON_STACK: u64 = 0x0800_0000;
const RESTORER: u64 = 0x0400_0000;
const RESTART: u64 = 0x1000_0000;
const NO_DEFER: u64 = 0x4000_0000;
const RESET: u64 = 0x8000_0000;

const fn bit(signal: u32) -> u64 {
    1 << (signal - 1)
}

/// `struct sigaction`, como a chamada a usa.
#[derive(Clone, Copy, Default)]
pub struct Action {
    handler: u64,
    flags: u64,
    restorer: u64,
    mask: u64,
}

#[derive(Clone)]
pub struct Actions([Action; 64]);

impl Default for Actions {
    fn default() -> Self {
        Self([Action::default(); 64])
    }
}

impl Actions {
    pub fn get(&self, signal: u32) -> Action {
        self.0[signal as usize - 1]
    }
    pub fn ignored(&self, signal: u32) -> bool {
        let a = self.get(signal);
        a.handler == IGNORE || a.handler == DEFAULT && !lethal(signal)
    }
    /// Pedido explícito de ignorar, que muda o que `wait` faz com SIGCHLD.
    pub fn discards_children(&self) -> bool {
        self.get(CHILD).handler == IGNORE
    }
    /// Depois de `exec`, só o que era ignorado continua assim.
    pub fn after_exec(&self) -> Self {
        Self(
            self.0.map(|a| Action { handler: if a.handler == IGNORE { IGNORE } else { DEFAULT }, ..Action::default() }),
        )
    }
}

/// Parte de cada thread.
#[derive(Clone, Copy, Default)]
pub struct Masks {
    pub blocked: u64,
    pub pending: u64,
    /// Máscara a restaurar depois de `sigsuspend`.
    saved: Option<u64>,
    /// Pilha alternativa: começo e tamanho.
    alternate: (u64, u64),
    /// Chamada interrompida por um sinal, para `SA_RESTART`.
    pub interrupted: Option<u64>,
}

impl Masks {
    pub fn blocking(blocked: u64) -> Self {
        Self { blocked, ..Self::default() }
    }
    pub fn for_child(self) -> Self {
        Self { pending: 0, interrupted: None, ..self }
    }
}

pub fn signal_of(fault: Trap) -> u32 {
    match fault {
        Trap::IllegalInstruction => 4,
        Trap::Breakpoint | Trap::Step => 5,
        Trap::Alignment => 7,
        Trap::Divide | Trap::Float => 8,
        Trap::Access { .. } | Trap::FailFast => 11,
    }
}

/// Distâncias em `ucontext_t`.
const STACK_AT: usize = 16;
const REGISTERS_AT: usize = 40;
const FLOAT_AT: usize = REGISTERS_AT + 184;
const MASK_AT: usize = REGISTERS_AT + 256;
const UCONTEXT: usize = MASK_AT + 8;
const SIGINFO: usize = 128;
/// Ordem de R8..R15, RDI, RSI, RBP, RBX, RDX, RAX, RCX e RSP em `Context::general`.
const ORDER: [usize; 16] = [8, 9, 10, 11, 12, 13, 14, 15, 7, 6, 5, 3, 2, 0, 1, 4];

impl LinuxProcess {
    fn masks(&mut self, sys: &dyn Services) -> &mut Masks {
        &mut self.threads.of(sys).signals
    }

    /// Sinais que esta thread pode receber agora.
    fn deliverable(&mut self, sys: &dyn Services) -> u64 {
        let sent = sys.life().signals.load(Relaxed);
        let m = self.masks(sys);
        (sent | m.pending) & !(m.blocked & !FORCED)
    }

    /// Descarta os ignorados e diz se sobra algum que interrompe uma espera.
    pub fn interrupting(&mut self, sys: &dyn Services) -> bool {
        let waiting = self.deliverable(sys);
        let ignored = (1..=64).filter(|&s| waiting & bit(s) != 0 && self.actions.ignored(s)).map(bit).sum::<u64>();
        self.take(ignored, sys);
        waiting & !ignored != 0
    }

    fn take(&mut self, signals: u64, sys: &dyn Services) {
        self.masks(sys).pending &= !signals;
        sys.life().signals.fetch_and(!signals, Relaxed);
    }

    /// Envia um sinal à thread atual.
    pub fn raise(&mut self, signal: u32, sys: &dyn Services) {
        self.masks(sys).pending |= bit(signal);
        sys.life().attention.store(true, Relaxed);
    }

    /// `kill`, `tkill` e `tgkill`.
    pub fn send(&mut self, r: &abi::SyscallRegs, sys: &mut dyn Services) -> Res {
        let (target, signal) = if r.rax == 234 { (r.rsi, r.rdx) } else { (r.rdi, r.rsi) };
        let (target, signal) = (target as i32, signal as u32);
        if signal > 64 {
            return Err(Inval);
        }
        let me = sys.life();
        if r.rax != 62 {
            // Só entre threads do mesmo processo.
            if !self.threads.exists(target as u32, sys) || r.rax == 234 && r.rdi as u32 != me.pid {
                return Err(Srch);
            }
            if signal != 0 {
                self.threads.at(target as u32).signals.pending |= bit(signal);
                me.attention.store(true, Relaxed);
                sys.wake(target as u32);
            }
            return Ok(0);
        }
        let group = match target {
            1.. => None,
            0 => Some(me.group.load(Relaxed)),
            _ => Some(target.unsigned_abs()),
        };
        let chosen = |l: &abi::Life| match group {
            None => l.pid == target as u32,
            Some(1) => l.pid != me.pid, // kill(-1): todos os outros
            Some(g) => l.group.load(Relaxed) == g,
        };
        let mut found = false;
        for life in sys.lives() {
            if chosen(&life) {
                found = true;
                if signal != 0 {
                    sys.signal(&life, signal);
                }
            }
        }
        // Um filho que já terminou, mas ainda não foi recolhido, também conta.
        found |= group.is_none() && self.children.iter().any(|c| c.pid == target as u32);
        if found { Ok(0) } else { Err(Srch) }
    }

    /// `rt_sigaction`.
    pub fn action(&mut self, signal: u64, new: u64, old: u64, size: u64, sys: &mut dyn Services) -> Res {
        if signal == 0 || signal > 64 || size != 8 || new != 0 && FORCED & bit(signal as u32) != 0 {
            return Err(Inval);
        }
        let i = signal as usize - 1;
        let replacement = if new != 0 { Some(read_words::<4>(sys.memory(), new)?) } else { None };
        let a = self.actions.0[i];
        let mut b = [0; 32];
        for (k, v) in [a.handler, a.flags, a.restorer, a.mask].into_iter().enumerate() {
            b[k * 8..][..8].copy_from_slice(&v.to_le_bytes());
        }
        optional(sys.memory(), old, &b)?;
        if let Some([handler, flags, restorer, mask]) = replacement {
            self.actions.0[i] = Action { handler, flags, restorer, mask };
        }
        Ok(0)
    }

    /// `rt_sigprocmask`.
    pub fn mask(&mut self, how: u64, new: u64, old: u64, size: u64, sys: &mut dyn Services) -> Res {
        if size != 8 {
            return Err(Inval);
        }
        let set = if new != 0 { Some(read_words::<1>(sys.memory(), new)?[0]) } else { None };
        let blocked = self.masks(sys).blocked;
        optional(sys.memory(), old, &blocked.to_le_bytes())?;
        if let Some(set) = set {
            self.masks(sys).blocked = !FORCED
                & match how {
                    0 => blocked | set,
                    1 => blocked & !set,
                    2 => set,
                    _ => return Err(Inval),
                };
            sys.life().attention.store(true, Relaxed);
        }
        Ok(0)
    }

    /// `rt_sigpending`.
    pub fn pending(&mut self, out: u64, sys: &mut dyn Services) -> Res {
        let sent = sys.life().signals.load(Relaxed);
        let m = *self.masks(sys);
        optional(sys.memory(), out, &((sent | m.pending) & m.blocked).to_le_bytes())
    }

    /// `rt_sigsuspend`, e `pause` sem máscara.
    pub fn suspend(&mut self, mask: Option<u64>, sys: &mut dyn Services) -> Result<Outcome, Errno> {
        if let Some(at) = mask {
            let set = read_words::<1>(sys.memory(), at)?[0];
            let m = self.masks(sys);
            m.saved = Some(m.blocked);
            m.blocked = set & !FORCED;
        }
        Ok(self.threads.pause(sys))
    }

    /// `sigaltstack`.
    pub fn alternate(&mut self, new: u64, old: u64, sys: &mut dyn Services) -> Res {
        const DISABLE: u64 = 2;
        let wanted = if new != 0 { Some(read_words::<3>(sys.memory(), new)?) } else { None };
        let (start, size) = self.masks(sys).alternate;
        let on = {
            let sp = sys.context().general[reg::RSP];
            size > 0 && sp > start && sp <= start + size
        };
        let mut b = [0; 24];
        b[..8].copy_from_slice(&start.to_le_bytes());
        b[8] = if size == 0 { DISABLE as u8 } else { on.into() };
        b[16..].copy_from_slice(&size.to_le_bytes());
        optional(sys.memory(), old, &b)?;
        if let Some([start, flags, size]) = wanted {
            if on {
                return Err(Perm);
            }
            let off = flags & DISABLE != 0;
            if !off && (size < 2048 || start.checked_add(size).is_none()) {
                return Err(if size < 2048 { Nomem } else { Inval });
            }
            self.masks(sys).alternate = if off { (0, 0) } else { (start, size) };
        }
        Ok(0)
    }

    /// Entrega um sinal pendente, se houver, antes de a thread voltar ao programa.
    pub fn deliver(&mut self, sys: &mut dyn Services) -> Option<Outcome> {
        while self.interrupting(sys) {
            let signal = self.deliverable(sys).trailing_zeros() + 1;
            self.take(bit(signal), sys);
            if self.actions.get(signal).handler == DEFAULT || !self.enter(signal, None, sys) {
                return Some(self.die(signal, sys));
            }
        }
        self.masks(sys).interrupted = None;
        // Outra thread ainda pode ter o que receber.
        let sent = sys.life().signals.load(Relaxed);
        let left = self.threads.each().any(|m| (sent | m.pending) & !m.blocked != 0);
        sys.life().attention.store(left, Relaxed);
        None
    }

    fn die(&mut self, signal: u32, sys: &dyn Services) -> Outcome {
        sys.life().killed_by.store(signal, Relaxed);
        Outcome::Exit(128 + signal as i32)
    }

    /// Uma falha do próprio programa. `false` se ele deve ser encerrado.
    pub fn deliver_fault(&mut self, fault: Trap, sys: &mut dyn Services) -> bool {
        let signal = signal_of(fault);
        let handled = self.actions.get(signal).handler > IGNORE && self.masks(sys).blocked & bit(signal) == 0;
        if handled && self.enter(signal, Some(fault), sys) {
            return true;
        }
        sys.life().killed_by.store(signal, Relaxed);
        false
    }

    /// Desvia a thread para o tratador, com o estado dela guardado na pilha no formato
    /// que o Linux documenta (`ucontext_t`). `false` se a pilha não servir.
    fn enter(&mut self, signal: u32, fault: Option<Trap>, sys: &mut dyn Services) -> bool {
        let a = self.actions.get(signal);
        if a.flags & RESTORER == 0 {
            return false;
        }
        let mut c = sys.context();
        let m = self.masks(sys);
        if let Some(number) = m.interrupted.take()
            && a.flags & RESTART != 0
        {
            c.rip -= 2; // repete `syscall`
            c.general[0] = number;
        }
        let back = m.saved.take().unwrap_or(m.blocked);
        let (start, size) = m.alternate;
        let sp = c.general[reg::RSP];
        let inside = sp > start && sp <= start + size;
        // Abaixo da pilha há 128 bytes que o programa pode estar usando.
        let top = if a.flags & ON_STACK != 0 && size > 0 && !inside { start + size } else { sp.wrapping_sub(128) };
        let Some(float) = top.checked_sub(512).map(|v| align_down(v, 64)) else { return false };
        let Some(at) = float.checked_sub((8 + UCONTEXT + SIGINFO) as u64) else { return false };
        // Como depois de um `call`: falta oito para um múltiplo de 16.
        let at = align_down(at, 16).wrapping_sub(8);
        let mut b = [0; 8 + UCONTEXT + SIGINFO];
        let mut put = |o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
        put(0, a.restorer);
        put(8 + STACK_AT, start);
        put(8 + STACK_AT + 8, if size == 0 { 2 } else { 0 });
        put(8 + STACK_AT + 16, size);
        for (i, g) in ORDER.into_iter().enumerate() {
            put(8 + REGISTERS_AT + i * 8, c.general[g]);
        }
        put(8 + REGISTERS_AT + 128, c.rip);
        put(8 + REGISTERS_AT + 136, c.flags);
        put(8 + REGISTERS_AT + 144, 0x2b << 48 | 0x33); // seletores que o Linux mostra
        put(8 + FLOAT_AT, float);
        put(8 + MASK_AT, back);
        let info = 8 + UCONTEXT;
        put(info, signal.into());
        if let Some(fault) = fault {
            put(info + 8, 1);
            if let Trap::Access { attempt, addr } = fault {
                put(info + 16, addr);
                let write = if attempt == Attempt::Write { 2 } else { 0 };
                put(8 + REGISTERS_AT + 152, 4 | write); // código de erro
                put(8 + REGISTERS_AT + 160, 14); // falha de página
                put(8 + REGISTERS_AT + 176, addr);
            } else {
                put(info + 16, c.rip);
            }
        }
        if sys.memory().write(float, &c.float).is_err() || sys.memory().write(at, &b).is_err() {
            return false;
        }
        let mut to: Context = c;
        to.general[0] = 0;
        to.general[reg::RSP] = at;
        to.general[7] = signal.into(); // RDI
        to.general[6] = at + info as u64; // RSI
        to.general[2] = at + 8; // RDX
        to.rip = a.handler;
        to.flags = 0x202;
        if !sys.set_context(&to) {
            return false;
        }
        let blocked = back | a.mask | if a.flags & NO_DEFER == 0 { bit(signal) } else { 0 };
        self.masks(sys).blocked = blocked & !FORCED;
        if a.flags & RESET != 0 {
            self.actions.0[signal as usize - 1] = Action::default();
        }
        true
    }

    /// `rt_sigreturn`: o tratador terminou.
    pub fn sigreturn(&mut self, stack: u64, sys: &mut dyn Services) -> Outcome {
        let mut restore = || -> Result<(), Errno> {
            let mut b = [0; UCONTEXT];
            sys.memory().read(stack, &mut b)?;
            let word = |o: usize| u64::from_le_bytes(core::array::from_fn(|i| b[o + i]));
            let mut c = sys.context();
            for (i, g) in ORDER.into_iter().enumerate() {
                c.general[g] = word(REGISTERS_AT + i * 8);
            }
            c.rip = word(REGISTERS_AT + 128);
            c.flags = word(REGISTERS_AT + 136);
            let float = word(FLOAT_AT);
            if float != 0 {
                sys.memory().read(float, &mut c.float)?;
            }
            if !sys.set_context(&c) {
                return Err(Fault);
            }
            self.masks(sys).blocked = word(MASK_AT) & !FORCED;
            sys.life().attention.store(true, Relaxed);
            Ok(())
        };
        match restore() {
            Ok(()) => Outcome::Jump,
            Err(_) => self.die(11, sys),
        }
    }
}
