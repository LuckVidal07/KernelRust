use crate::pe::Image;
use crate::syscall::NtProcess;
use abi::{Host, LoadError, MemError, Memory, Program, Prot};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use base::layout::{PAGE, align_up};
use ntabi::{STDERR, STDIN, STDOUT, VERSION, params, peb, teb};

const MAX_STACK: u64 = 1024 * 1024;
const MIN_STACK: u64 = 64 * 1024;
const FOLDER: &str = "C:\\";
const ENVIRONMENT: &[&str] =
    &["PATH=C:\\Windows\\System32", "SystemRoot=C:\\Windows", "TEMP=C:\\Temp", "USERNAME=usuario", "OS=Windows_NT"];

/// Mapeia o programa e a `ntdll`, e começa a execução pela `ntdll`, que liga as
/// importações e então chama o programa.
pub fn load(bytes: &[u8], args: &[&str], mem: &mut dyn Memory, host: &mut dyn Host) -> Result<Program, LoadError> {
    let exe = Image::parse(bytes)?;
    if exe.graphical {
        return Err(LoadError::Graphical);
    }
    let ntdll = Image::parse(host.file("ntdll.dll").ok_or(LoadError::MissingSystemFile)?)?;
    let base = exe.map(mem)?;
    exe.entry(base, mem)?;
    let ntdll_base = ntdll.map(mem)?;
    let entry = ntdll.entry(ntdll_base, mem)?;

    let stack_size = align_up(exe.stack_reserve.clamp(MIN_STACK, MAX_STACK), PAGE);
    let stack = mem.map_anywhere(stack_size, Prot::RW)?;
    let stack_top = stack + stack_size;

    let at = mem.map_anywhere(PAGE, Prot::RW)?;
    let teb_at = mem.map_anywhere(teb::SIZE as u64, Prot::RW)?;

    let params_len = align_up(params::HEADER as u64 + text_size(args), PAGE);
    if params_len > 64 * 1024 {
        return Err(MemError::OutOfMemory.into());
    }
    let params_at = mem.map_anywhere(params_len, Prot::RW)?;
    mem.write(params_at, &parameters(params_at, args))?;

    let mut write = |offset: usize, v: &[u8]| mem.write(at + offset as u64, v);
    write(peb::IMAGE_BASE, &base.to_le_bytes())?;
    write(peb::PARAMETERS, &params_at.to_le_bytes())?;
    write(peb::PROCESSORS, &1u32.to_le_bytes())?;
    write(peb::OS_MAJOR, &VERSION.0.to_le_bytes())?;
    write(peb::OS_MINOR, &VERSION.1.to_le_bytes())?;
    write(peb::OS_BUILD, &VERSION.2.to_le_bytes())?;
    write(peb::OS_PLATFORM, &2u32.to_le_bytes())?;

    let mut write = |offset: usize, v: u64| mem.write(teb_at + offset as u64, &v.to_le_bytes());
    write(teb::STACK_BASE, stack_top)?;
    write(teb::STACK_LIMIT, stack)?;
    write(teb::SELF, teb_at)?;
    write(teb::PEB, at)?;

    Ok(Program {
        entry,
        // Como depois de um `call`: endereço de retorno nulo e espaço de sombra.
        stack: stack_top - 0x28,
        gs_base: teb_at,
        process: Box::new(NtProcess::new(teb_at)),
    })
}

fn command_line(args: &[&str]) -> String {
    args.join(" ")
}

fn text_size(args: &[&str]) -> u64 {
    let chars: usize = ENVIRONMENT.iter().chain(args).map(|s| s.len() + 1).sum();
    (chars + 2 * FOLDER.len() + args.first().map_or(0, |a| a.len()) + 8) as u64 * 2
}

/// Bloco de parâmetros: cabeçalho fixo seguido dos textos em UTF-16.
fn parameters(at: u64, args: &[&str]) -> Vec<u8> {
    let mut out = alloc::vec![0u8; params::HEADER];
    let len = out.len() as u32;
    out[..4].copy_from_slice(&len.to_le_bytes());
    out[4..8].copy_from_slice(&len.to_le_bytes());
    for (o, h) in [(params::STDIN, STDIN), (params::STDOUT, STDOUT), (params::STDERR, STDERR)] {
        out[o..o + 8].copy_from_slice(&h.to_le_bytes());
    }
    let image = String::from(FOLDER) + args.first().copied().unwrap_or("");
    for (o, text) in [
        (params::CURRENT_DIR, FOLDER),
        (params::IMAGE_PATH, image.as_str()),
        (params::COMMAND_LINE, command_line(args).as_str()),
    ] {
        let start = out.len();
        out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let bytes = (out.len() - start) as u16;
        out.extend([0, 0]);
        out[o..o + 2].copy_from_slice(&bytes.to_le_bytes());
        out[o + 2..o + 4].copy_from_slice(&(bytes + 2).to_le_bytes());
        out[o + 8..o + 16].copy_from_slice(&(at + start as u64).to_le_bytes());
    }
    let start = at + out.len() as u64;
    out[params::ENVIRONMENT..params::ENVIRONMENT + 8].copy_from_slice(&start.to_le_bytes());
    for v in ENVIRONMENT {
        out.extend(v.encode_utf16().flat_map(u16::to_le_bytes));
        out.extend([0, 0]);
    }
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;

    #[test]
    fn prepares_process() {
        let exe: &'static [u8] = crate::pe::tests::sample().leak();
        let mut m = Fake::default();
        let mut host = Fake::default();
        host.files.push(("NTDLL.dll", exe));
        let args = ["ola.exe", "ação"];
        let p = load(exe, &args, &mut m, &mut host).unwrap();
        assert_eq!(p.stack % 16, 8);
        let mut q = |a: u64| {
            let mut b = [0; 8];
            m.read(a, &mut b).unwrap();
            u64::from_le_bytes(b)
        };
        assert_eq!(q(p.gs_base + teb::SELF as u64), p.gs_base);
        let peb_at = q(p.gs_base + teb::PEB as u64);
        let params_at = q(peb_at + peb::PARAMETERS as u64);
        let line = params_at + params::COMMAND_LINE as u64;
        let (len, text) = (q(line) as u16, q(line + 8));
        let mut b = vec![0; len.into()];
        m.read(text, &mut b).unwrap();
        let wide: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(String::from_utf16(&wide).unwrap(), "ola.exe ação");
        assert!(parameters(0, &args).len() as u64 <= params::HEADER as u64 + text_size(&args));
        assert_eq!(
            load(exe, &args, &mut Fake::default(), &mut Fake::default()).err(),
            Some(LoadError::MissingSystemFile)
        );
    }
}
