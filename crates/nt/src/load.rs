use crate::pe::Image;
use crate::processes::{Inherited, standard};
use crate::syscall::NtProcess;
use crate::threads::create_teb;
use crate::world::World;
use abi::io::Locked;
use abi::{Host, Launch, LoadError, MemError, Memory, Personality, Program, Prot};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use base::layout::{PAGE, align_up};
use ntabi::{VERSION, params, peb};

const ENVIRONMENT: &[&str] = &[
    "PATH=C:\\Windows\\System32",
    "SystemRoot=C:\\Windows",
    "TEMP=C:\\tmp",
    "TMP=C:\\tmp",
    "USERNAME=usuario",
    "USERPROFILE=C:\\Users\\usuario",
    "APPDATA=C:\\Users\\usuario\\AppData\\Roaming",
    "LOCALAPPDATA=C:\\Users\\usuario\\AppData\\Local",
    "ProgramData=C:\\ProgramData",
    "SystemDrive=C:",
    "PATHEXT=.COM;.EXE;.BAT;.CMD",
    "ComSpec=C:\\Windows\\System32\\cmd.exe",
    "PROCESSOR_ARCHITECTURE=AMD64",
    "OS=Windows_NT",
    // As DLLs do Wine só escrevem no console o que for erro.
    "WINEDEBUG=fixme-all,err-winediag",
];

/// Mapeia o programa e a `ntdll`, e começa a execução pela `ntdll`, que liga as
/// importações e então chama o programa.
pub fn load(
    bytes: &[u8],
    launch: &mut Launch,
    mem: &mut dyn Memory,
    host: &mut dyn Host,
    world: &'static World,
) -> Result<Program, LoadError> {
    let cores = host.cores();
    let variables = match (&launch.env, launch.from) {
        (Some(env), Personality::Nt) => env.iter().map(|v| String::from_utf8_lossy(v).into_owned()).collect(),
        (env, _) => translate(env.as_deref().unwrap_or_default(), cores),
    };
    let texts = Texts {
        folder: windows(&launch.cwd, true).encode_utf16().collect(),
        image: windows(&launch.program, false).encode_utf16().collect(),
        line: launch.line.clone().unwrap_or_else(|| command_line(&launch.args).encode_utf16().collect()),
        variables: variables.iter().flat_map(|v: &String| v.encode_utf16().chain([0])).chain([0]).collect(),
    };
    let exe = Image::parse(bytes)?;
    let ntdll = Image::parse(host.file("ntdll.dll").ok_or(LoadError::MissingSystemFile)?)?;
    let base = exe.map(mem)?;
    exe.entry(base, mem)?;
    let ntdll_base = ntdll.map(mem)?;
    let entry = ntdll.entry(ntdll_base, mem)?;

    let at = mem.map_anywhere(PAGE, Prot::RW)?;
    let ((stack, stack_size), teb_at) = create_teb(mem, exe.stack_reserve, at)?;

    let handed = launch.own.as_ref().and_then(|o| o.downcast_ref::<Inherited>());
    let fresh = if handed.is_none() { Some(standard(launch.streams.clone())) } else { None };
    let handles = handed.map(|i| i.streams).or(fresh.as_ref().map(|f| f.1)).unwrap_or_default();

    let params_len = align_up(params::HEADER as u64 + texts.size(), PAGE);
    if params_len > MAX_TEXT || texts.line.len() > MAX_LINE {
        return Err(MemError::OutOfMemory.into());
    }
    let params_at = mem.map_anywhere(params_len, Prot::RW)?;
    mem.write(params_at, &parameters(params_at, &texts, handles))?;

    let mut write = |offset: usize, v: &[u8]| mem.write(at + offset as u64, v);
    write(peb::IMAGE_BASE, &base.to_le_bytes())?;
    write(peb::PARAMETERS, &params_at.to_le_bytes())?;
    write(peb::PROCESSORS, &cores.to_le_bytes())?;
    write(peb::OS_MAJOR, &VERSION.0.to_le_bytes())?;
    write(peb::OS_MINOR, &VERSION.1.to_le_bytes())?;
    write(peb::OS_BUILD, &VERSION.2.to_le_bytes())?;
    write(peb::OS_PLATFORM, &2u32.to_le_bytes())?;

    // Daqui em diante nada falha: só agora o pedido entrega o que é dele.
    let table = match fresh {
        Some((table, _)) => {
            // As cópias acima passam a ser as únicas.
            launch.streams = [const { None }; 3];
            Arc::new(Locked::new(table))
        }
        None => match launch.own.take().map(|o| o.downcast::<Inherited>()) {
            Some(Ok(i)) => i.table,
            _ => Arc::default(),
        },
    };
    Ok(Program {
        entry,
        // Como depois de um `call`: endereço de retorno nulo e espaço de sombra.
        stack: stack + stack_size - 0x28,
        gs_base: teb_at,
        process: Box::new(NtProcess::new(teb_at, entry, stack_size, table, world)),
    })
}

/// Espaço total dos textos entregues a um programa, em bytes.
const MAX_TEXT: u64 = 1 << 20;
/// Unidades de uma linha de comando, que precisam caber em `UNICODE_STRING`.
const MAX_LINE: usize = 32767;

/// Variáveis para um programa iniciado pelo console ou por um de Linux: as de costume, e as
/// outras que quem o iniciou tinha. As pastas de PATH são somadas às do sistema.
fn translate(env: &[Vec<u8>], cores: u32) -> Vec<String> {
    let mut out: Vec<String> = ENVIRONMENT.iter().map(|v| String::from(*v)).collect();
    out.push(alloc::format!("NUMBER_OF_PROCESSORS={cores}"));
    for v in env {
        let v = String::from_utf8_lossy(v);
        let Some((name, value)) = v.split_once('=') else { continue };
        if name == "PATH" {
            for folder in value.split(':').filter(|f| f.starts_with('/')) {
                out[0].push(';');
                out[0].push_str(&windows(folder, false));
            }
        } else if !out.iter().any(|o| o.split('=').next().is_some_and(|o| o.eq_ignore_ascii_case(name))) {
            out.push(v.into_owned());
        }
    }
    out
}

/// Caminho interno na forma do Windows. Pastas terminam em barra, como em
/// `CurrentDirectory`.
fn windows(path: &str, folder: bool) -> String {
    let mut out = String::from("C:");
    out.push_str(&path.replace('/', "\\"));
    if folder && !out.ends_with('\\') {
        out.push('\\');
    }
    out
}

/// Junta os argumentos de modo que `ntabi::args::split` devolva os mesmos. O nome do
/// programa vai na forma do Windows.
fn command_line(args: &[Vec<u8>]) -> String {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        let a = String::from_utf8_lossy(a);
        let a = if i == 0 && a.starts_with('/') { windows(&a, false) } else { a.into_owned() };
        if i > 0 {
            out.push(' ');
        }
        if !a.is_empty() && !a.contains([' ', '\t', '\n', '"']) {
            out.push_str(&a);
            continue;
        }
        out.push('"');
        let mut slashes = 0;
        for c in a.chars() {
            if c == '"' {
                // As barras antes de aspas são dobradas, e as aspas, protegidas.
                (0..slashes + 1).for_each(|_| out.push('\\'));
            }
            slashes = if c == '\\' { slashes + 1 } else { 0 };
            out.push(c);
        }
        (0..slashes).for_each(|_| out.push('\\'));
        out.push('"');
    }
    out
}

struct Texts {
    folder: Vec<u16>,
    image: Vec<u16>,
    line: Vec<u16>,
    variables: Vec<u16>,
}

impl Texts {
    fn size(&self) -> u64 {
        (self.variables.len() + self.folder.len() + self.image.len() + self.line.len() + 8) as u64 * 2
    }
}

/// Bloco de parâmetros: cabeçalho fixo seguido dos textos em UTF-16.
fn parameters(at: u64, texts: &Texts, handles: [u64; 3]) -> Vec<u8> {
    let mut out = alloc::vec![0u8; params::HEADER];
    let len = out.len() as u32;
    out[..4].copy_from_slice(&len.to_le_bytes());
    out[4..8].copy_from_slice(&len.to_le_bytes());
    for (o, h) in [params::STDIN, params::STDOUT, params::STDERR].into_iter().zip(handles) {
        out[o..o + 8].copy_from_slice(&h.to_le_bytes());
    }
    for (o, text) in
        [(params::CURRENT_DIR, &texts.folder), (params::IMAGE_PATH, &texts.image), (params::COMMAND_LINE, &texts.line)]
    {
        let start = out.len();
        out.extend(text.iter().flat_map(|c| c.to_le_bytes()));
        let bytes = (out.len() - start) as u16;
        out.extend([0, 0]);
        out[o..o + 2].copy_from_slice(&bytes.to_le_bytes());
        out[o + 2..o + 4].copy_from_slice(&bytes.saturating_add(2).to_le_bytes());
        out[o + 8..o + 16].copy_from_slice(&(at + start as u64).to_le_bytes());
    }
    let start = at + out.len() as u64;
    out[params::ENVIRONMENT..params::ENVIRONMENT + 8].copy_from_slice(&start.to_le_bytes());
    out.extend(texts.variables.iter().flat_map(|c| c.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::testing::Fake;
    use ntabi::teb;

    #[test]
    fn prepares_process() {
        let exe: &'static [u8] = crate::pe::tests::sample().leak();
        let mut m = Fake::default();
        let mut host = Fake::default();
        host.files.push(("NTDLL.dll", exe));
        let world: &'static World = Box::leak(Box::new(Locked::new(crate::world::State::new())));
        let console = abi::io::Open::device(abi::io::Kind::Console, true, true);
        let request = || Launch {
            program: "/dados/ola.exe".into(),
            args: ["ola.exe", "ação", "a b", r#"c:\x\ "y"#, "", r"z\"].map(|a| a.as_bytes().to_vec()).to_vec(),
            line: None,
            env: Some(["PATH=/um:/", "X=1", "temp=nada"].map(|a| a.as_bytes().to_vec()).to_vec()),
            from: Personality::Linux,
            cwd: "/dados".into(),
            streams: [Some(console.clone()), Some(console.clone()), None],
            own: None,
            suspended: false,
        };
        let mut launch = request();
        let p = load(exe, &mut launch, &mut m, &mut host, world).unwrap();
        assert!(launch.streams.iter().all(Option::is_none));
        assert_eq!(p.stack % 16, 8);
        let mut q = |a: u64| {
            let mut b = [0; 8];
            m.read(a, &mut b).unwrap();
            u64::from_le_bytes(b)
        };
        assert_eq!(q(p.gs_base + teb::SELF as u64), p.gs_base);
        let peb_at = q(p.gs_base + teb::PEB as u64);
        let params_at = q(peb_at + peb::PARAMETERS as u64);
        assert_eq!([0x20, 0x28, 0x30].map(|o| q(params_at + o)), [4, 8, 0]);
        let line = params_at + params::COMMAND_LINE as u64;
        let (len, at) = (q(line) as u16, q(line + 8));
        let mut b = vec![0; len.into()];
        m.read(at, &mut b).unwrap();
        let wide: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(String::from_utf16(&wide).unwrap(), r#"ola.exe ação "a b" "c:\x\ \"y" "" z\"#);
        // Separar de novo devolve os mesmos argumentos.
        let (mut args, mut now) = (vec![], vec![]);
        ntabi::args::split(&wide, |c| match c {
            Some(c) => now.push(c),
            None => args.push(String::from_utf16(&core::mem::take(&mut now)).unwrap().into_bytes()),
        });
        assert_eq!(args, request().args);
        let env = translate(&request().env.unwrap(), 4);
        assert_eq!(env[0], r"PATH=C:\Windows\System32;C:\um;C:\");
        assert!(env.contains(&"X=1".into()) && !env.contains(&"temp=nada".into()));
        assert_eq!(command_line(&[b"/x y/a.exe".to_vec()]), r#""C:\x y\a.exe""#);
        assert_eq!(
            load(exe, &mut request(), &mut Fake::default(), &mut Fake::default(), world).err(),
            Some(LoadError::MissingSystemFile)
        );
    }
}
