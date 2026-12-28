use crate::processes::{Kept, MAX_TEXT, translate};
use crate::signals::Masks;
use crate::syscall::LinuxProcess;
use crate::threads::{Thread, Threads};
use abi::{Host, Launch, LoadError, MemError, Memory, Personality, Program, Prot};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use base::elf::{Elf, PH_SIZE};
use base::layout::{PAGE, USER_TOP, align_down, align_up};
use core::ops::Range;

/// Também é o tamanho padrão que a glibc usa para as pilhas das threads.
pub const STACK_SIZE: u64 = 8 * 1024 * 1024;
/// Textos e ponteiros para eles.
const MAX_ARGUMENTS: u64 = 2 * MAX_TEXT as u64;
const STACK_TOP: u64 = 0x7ffe_0000_0000;
/// Base dos executáveis de posição independente.
const PIE_BASE: u64 = 0x5555_0000_0000;
/// Páginas sorteadas para cada região (28 bits de deslocamento em bytes).
const SHUFFLE_PAGES: u64 = 1 << 16;

const ENV: &[&str] =
    &["PATH=/bin:/usr/bin:/windows/system32", "HOME=/users/usuario", "TMPDIR=/tmp", "TERM=dumb", "LANG=C.UTF-8"];

pub fn interpreter(image: &[u8]) -> Result<Option<String>, LoadError> {
    let path = Elf::parse(image).and_then(|e| e.interpreter()).map_err(|_| LoadError::Malformed)?;
    Ok(path.map(String::from))
}

/// Mapeia um executável a partir de `base`. Devolve o endereço da primeira instrução e o
/// do fim.
fn place(elf: &Elf, base: u64, mem: &mut dyn Memory) -> Result<(u64, u64), LoadError> {
    let entry = base.checked_add(elf.entry).ok_or(LoadError::Malformed)?;
    let (mut end, mut entry_ok) = (0, false);
    for s in elf.segments() {
        let s = s.map_err(|_| LoadError::Malformed)?;
        let start = base.checked_add(s.vaddr).ok_or(LoadError::Malformed)?;
        let stop = start.checked_add(s.mem_size).filter(|&e| e <= USER_TOP).ok_or(LoadError::Malformed)?;
        let (a, b) = (align_down(start, PAGE), align_up(stop, PAGE));
        mem.map(a, b - a, Prot::RW)?;
        mem.write(start, s.data)?;
        mem.protect(a, b - a, Prot { read: true, write: s.write, exec: s.exec })?;
        entry_ok |= s.exec && (start..stop).contains(&entry);
        end = end.max(b);
    }
    if entry_ok { Ok((entry, end)) } else { Err(LoadError::Malformed) }
}

/// Tamanho da faixa que um executável ocupa a partir da base.
fn span(elf: &Elf) -> Result<u64, LoadError> {
    let mut end = 0;
    for s in elf.segments() {
        let s = s.map_err(|_| LoadError::Malformed)?;
        end = end.max(s.vaddr.checked_add(s.mem_size).filter(|&e| e <= USER_TOP).ok_or(LoadError::Malformed)?);
    }
    Ok(align_up(end, PAGE))
}

/// Com `interpreter`, quem começa é ele: lê do disco as bibliotecas e depois passa a vez
/// ao programa, que encontra pelo vetor auxiliar.
pub fn load(
    image: &[u8],
    interpreter: Option<&[u8]>,
    launch: &mut Launch,
    mem: &mut dyn Memory,
    host: &mut dyn Host,
) -> Result<Program, LoadError> {
    let elf = Elf::parse(image).map_err(|_| LoadError::Malformed)?;
    let mut shuffle = || {
        let mut b = [0; 8];
        if host.random(&mut b) { u64::from_le_bytes(b) % SHUFFLE_PAGES * PAGE } else { 0 }
    };
    let base = if elf.relocatable { PIE_BASE + shuffle() } else { 0 };
    let (heap_gap, stack_gap) = (shuffle(), shuffle());

    let (entry, end) = place(&elf, base, mem)?;
    let (start, loader) = match interpreter {
        Some(image) => {
            let elf = Elf::parse(image).map_err(|_| LoadError::Malformed)?;
            if !elf.relocatable {
                return Err(LoadError::Malformed);
            }
            let at = mem.reserve(span(&elf)?)?;
            (place(&elf, at, mem)?.0, at)
        }
        None => (entry, 0),
    };

    let top = STACK_TOP - stack_gap;
    mem.map(top - STACK_SIZE, STACK_SIZE, Prot::RW)?;
    let mut seed = [0; 16];
    host.random(&mut seed);
    let auxv = [
        (3, elf.headers_vaddr().map_or(0, |v| base + v)), // AT_PHDR
        (4, PH_SIZE),                                     // AT_PHENT
        (5, u64::from(elf.ph_count)),                     // AT_PHNUM
        (6, PAGE),                                        // AT_PAGESZ
        (7, loader),                                      // AT_BASE
        (9, entry),                                       // AT_ENTRY
        (11, 0),                                          // AT_UID
        (12, 0),                                          // AT_EUID
        (13, 0),                                          // AT_GID
        (14, 0),                                          // AT_EGID
        (17, 100),                                        // AT_CLKTCK
        (23, 0),                                          // AT_SECURE
    ];
    let env = match (&launch.env, launch.from) {
        (Some(env), Personality::Linux) => env.clone(),
        (Some(env), Personality::Nt) => translate(env, ENV),
        (None, _) => translate(&[], ENV),
    };
    let (stack, block, auxv) = initial_stack(top, &launch.args, &env, &auxv, &seed).ok_or(MemError::OutOfMemory)?;
    mem.write(stack, &block)?;
    // Daqui em diante nada falha: só agora o pedido entrega o que é dele.
    let kept = match launch.own.take().map(|k| k.downcast::<Kept>()) {
        Some(Ok(kept)) => *kept,
        other => {
            launch.own = other.and_then(Result::err);
            Kept::fresh(launch)
        }
    };
    let mut process = LinuxProcess::new(end + PAGE + heap_gap, kept.files, &launch.program);
    process.auxv = block[auxv].to_vec();
    process.children = kept.children;
    process.actions = kept.actions;
    process.threads = Threads::starting(Thread::new(0, Masks::blocking(kept.blocked)));
    Ok(Program { entry: start, stack, gs_base: 0, process: Box::new(process) })
}

/// Monta o conteúdo inicial da pilha definido pela ABI System V: argc, argv,
/// ambiente, vetor auxiliar e, acima deles, os textos apontados.
fn initial_stack(
    top: u64,
    args: &[Vec<u8>],
    env: &[Vec<u8>],
    auxv: &[(u64, u64)],
    seed: &[u8; 16],
) -> Option<(u64, Vec<u8>, Range<usize>)> {
    let text: usize = args.iter().chain(env).map(|s| s.len() + 1).sum::<usize>() + seed.len();
    let words = 1 + args.len() + 1 + env.len() + 1 + 2 * (auxv.len() + 3);
    let total = (words * 8 + text) as u64;
    if total > MAX_ARGUMENTS {
        return None;
    }
    let sp = (top - total) & !15;
    let mut strings = sp + words as u64 * 8;
    let seed_at = strings;
    strings += seed.len() as u64;

    let mut out = Vec::with_capacity(total as usize);
    let mut word = |v: u64| out.extend_from_slice(&v.to_le_bytes());
    word(args.len() as u64);
    let program_name = strings;
    for list in [args, env] {
        for s in list {
            word(strings);
            strings += s.len() as u64 + 1;
        }
        word(0);
    }
    let auxv_at = out.len();
    let mut word = |v: u64| out.extend_from_slice(&v.to_le_bytes());
    for &(k, v) in auxv.iter().chain(&[(25, seed_at), (31, program_name), (0, 0)]) {
        word(k);
        word(v);
    }
    let auxv = auxv_at..out.len();
    out.extend_from_slice(seed);
    for s in args.iter().chain(env) {
        out.extend_from_slice(s);
        out.push(0);
    }
    Some((sp, out, auxv))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_follows_abi() {
        let top = 0x7000_0000;
        let (sp, b, _) =
            initial_stack(top, &[b"ola".to_vec(), "ação".into()], &[b"A=1".to_vec()], &[(6, 4096)], &[9; 16]).unwrap();
        assert_eq!(sp % 16, 0);
        assert!(sp + b.len() as u64 <= top);
        let w = |i: usize| u64::from_le_bytes(b[i * 8..][..8].try_into().unwrap());
        let text = |p: u64| {
            let t = &b[(p - sp) as usize..];
            std::str::from_utf8(&t[..t.iter().position(|&c| c == 0).unwrap()]).unwrap()
        };
        assert_eq!(w(0), 2);
        assert_eq!((text(w(1)), text(w(2)), w(3)), ("ola", "ação", 0));
        assert_eq!((text(w(4)), w(5)), ("A=1", 0));
        assert_eq!((w(6), w(7), w(8)), (6, 4096, 25));
        assert_eq!(b[(w(9) - sp) as usize..][..16], [9; 16]);
        assert_eq!((w(10), text(w(11)), w(12), w(13)), (31, "ola", 0, 0));
    }

    #[test]
    fn refuses_huge_arguments() {
        let big = vec![b'x'; STACK_SIZE as usize];
        assert!(initial_stack(0x7000_0000, &[big], &[], &[], &[0; 16]).is_none());
    }
}
