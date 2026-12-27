//! Tarefas de construção: `cargo xtask <imagem|rodar|testar>`.

use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Res<T> = Result<T, Box<dyn Error>>;

const SECTOR: u64 = 512;
const HEADS: u64 = 16;
const TRACK: u64 = 63;
/// Cerca de 64 MiB, em cilindros inteiros: parte dos programas calcula o tamanho
/// de um VHD pela geometria e cortaria o fim de um disco com outro tamanho.
const DISK_SIZE: u64 = 130 * HEADS * TRACK * SECTOR;
const UEFI: &str = "x86_64-unknown-uefi";
const BARE: &str = "x86_64-unknown-none";
const LINUX: &str = "x86_64-unknown-linux-musl";
const WINDOWS: &str = "x86_64-pc-windows-msvc";
const DLLS: [&str; 4] = ["ntdll", "kernel32", "msvcrt", "bcryptprimitives"];
const TEST_TIMEOUT: Duration = Duration::from_secs(120);
/// `isa-debug-exit` devolve (valor << 1) | 1; o kernel escreve 0x10 em sucesso.
const EXIT_OK: i32 = 0x10 << 1 | 1;

fn main() -> Res<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    env::set_current_dir(root)?;
    match env::args().nth(1).as_deref() {
        Some("imagem") => image(),
        Some("rodar") => run(),
        Some("testar") => test(),
        _ => Err("uso: cargo xtask <imagem|rodar|testar>".into()),
    }
}

/// Compila tudo e devolve os arquivos do disco, com seus caminhos.
fn build() -> Res<Vec<(String, Vec<u8>)>> {
    for (package, target) in [("loader", UEFI), ("kernel", BARE), ("programas", LINUX)] {
        let ok = Command::new(env::var("CARGO").unwrap_or("cargo".into()))
            .args(["build", "--release", "-p", package, "--target", target])
            .status()?
            .success();
        if !ok {
            return Err(format!("falha ao compilar {package}").into());
        }
    }
    // Alvo Windows à parte: no próprio Windows ele coincide com o do computador de
    // desenvolvimento, e estas opções não podem valer para as ferramentas.
    let mut windows = Command::new(env::var("CARGO").unwrap_or("cargo".into()));
    windows.args(["build", "--release", "--target", WINDOWS, "--target-dir", "target/windows"]);
    windows.args(["-p", "programas-windows"]);
    for dll in DLLS {
        windows.args(["-p", dll]);
    }
    let ok = windows
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER", "rust-lld")
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS", "-Clink-arg=/NODEFAULTLIB -Cstrip=symbols")
        .status()?
        .success();
    if !ok {
        return Err("falha ao compilar a camada Windows".into());
    }

    let mut files = vec![
        ("EFI/BOOT/BOOTX64.EFI".into(), fs::read(format!("target/{UEFI}/release/loader.efi"))?),
        ("fusao/kernel.elf".into(), fs::read(format!("target/{BARE}/release/kernel"))?),
    ];
    for source in fs::read_dir("programas/src/bin")? {
        let name = source?.path().file_stem().unwrap().to_string_lossy().into_owned();
        files.push((format!("fusao/programas/{name}"), fs::read(format!("target/{LINUX}/release/{name}"))?));
    }
    let windows = format!("target/windows/{WINDOWS}/release");
    for dll in DLLS {
        files.push((format!("fusao/sistema/{dll}.dll"), fs::read(format!("{windows}/{dll}.dll"))?));
    }
    for source in fs::read_dir("windows/programas/src/bin")? {
        let name = source?.path().with_extension("exe").file_name().unwrap().to_string_lossy().into_owned();
        files.push((format!("fusao/programas/{name}"), fs::read(format!("{windows}/{name}"))?));
    }
    // Programas adicionais, à escolha de quem compila.
    if let Ok(extra) = fs::read_dir("extras") {
        for f in extra {
            let f = f?;
            files.push((format!("fusao/programas/{}", f.file_name().to_string_lossy()), fs::read(f.path())?));
        }
    }
    files.sort();
    Ok(files)
}

fn image() -> Res<()> {
    let files = build()?;
    fs::create_dir_all("dist")?;
    let img = Path::new("dist/fusao.img");
    write_disk(img, &files, "")?;
    let mut vhd = fs::read(img)?;
    let footer = vhd_footer(vhd.len() as u64);
    vhd.extend(footer);
    fs::write("dist/fusao.vhd", vhd)?;
    println!("Prontos: dist/fusao.img (QEMU, pendrive) e dist/fusao.vhd (VirtualBox)");
    Ok(())
}

/// Janela sobre a partição dentro do arquivo de disco.
struct Partition {
    disk: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for Partition {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min((self.len - self.pos) as usize);
        self.disk.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.disk.read(&mut buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Write for Partition {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = buf.len().min((self.len - self.pos) as usize);
        self.disk.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.disk.write(&buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.disk.flush()
    }
}
impl Seek for Partition {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = p.filter(|&p| p <= self.len).ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

/// Disco GPT com uma partição de sistema EFI em FAT.
fn write_disk(path: &Path, files: &[(String, Vec<u8>)], cmdline: &str) -> Res<()> {
    let mut disk = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
    disk.set_len(DISK_SIZE)?;
    let sectors = u32::try_from(DISK_SIZE / SECTOR - 1)?;
    gpt::mbr::ProtectiveMBR::with_lb_size(sectors).overwrite_lba0(&mut disk)?;

    let mut table = gpt::GptConfig::new()
        .writable(true)
        .logical_block_size(gpt::disk::LogicalBlockSize::Lb512)
        .create_from_device(disk, None)?;
    let id = table.add_partition("Fusao", DISK_SIZE - 4 * 1024 * 1024, gpt::partition_types::EFI, 0, Some(2048))?;
    let (start, len) = {
        let p = &table.partitions()[&id];
        (p.bytes_start(SECTOR_SIZE)?, p.bytes_len(SECTOR_SIZE)?)
    };
    let disk = table.write()?;

    let mut part = Partition { disk, start, len, pos: 0 };
    fatfs::format_volume(&mut part, fatfs::FormatVolumeOptions::new().volume_label(*b"FUSAO      "))?;
    part.seek(SeekFrom::Start(0))?;
    let fat = fatfs::FileSystem::new(part, fatfs::FsOptions::new())?;
    {
        let dir = fat.root_dir();
        dir.create_dir("EFI")?;
        dir.create_dir("EFI/BOOT")?;
        dir.create_dir("fusao")?;
        dir.create_dir("fusao/programas")?;
        dir.create_dir("fusao/sistema")?;
        for (name, data) in files {
            dir.create_file(name)?.write_all(data)?;
        }
        dir.create_file("fusao/cmdline.txt")?.write_all(cmdline.as_bytes())?;
    }
    fat.unmount()?;
    Ok(())
}
const SECTOR_SIZE: gpt::disk::LogicalBlockSize = gpt::disk::LogicalBlockSize::Lb512;

/// Rodapé de disco VHD de tamanho fixo, conforme a especificação da Microsoft.
fn vhd_footer(size: u64) -> [u8; 512] {
    let sectors = size / SECTOR;
    let cylinders = sectors / (HEADS * TRACK);
    let mut f = [0u8; 512];
    f[..8].copy_from_slice(b"conectix");
    f[8..12].copy_from_slice(&2u32.to_be_bytes());
    f[12..16].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    f[16..24].fill(0xff);
    f[28..32].copy_from_slice(b"fuso");
    f[32..36].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    f[36..40].copy_from_slice(b"Wi2k");
    f[40..48].copy_from_slice(&size.to_be_bytes());
    f[48..56].copy_from_slice(&size.to_be_bytes());
    f[56..58].copy_from_slice(&(cylinders as u16).to_be_bytes());
    f[58] = HEADS as u8;
    f[59] = TRACK as u8;
    f[60..64].copy_from_slice(&2u32.to_be_bytes());
    f[68..84].copy_from_slice(b"FusaoDiscoBoot01");
    let sum: u32 = f.iter().map(|&b| u32::from(b)).sum();
    f[64..68].copy_from_slice(&(!sum).to_be_bytes());
    f
}

fn find(var: &str, what: &str, candidates: &[&str]) -> Res<PathBuf> {
    if let Some(p) = env::var_os(var) {
        return Ok(p.into());
    }
    candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .ok_or_else(|| format!("{what} não encontrado; instale o QEMU ou defina {var}").into())
}

fn qemu(disk: &Path) -> Res<Command> {
    let exe = find(
        "QEMU",
        "QEMU",
        &[
            "/usr/bin/qemu-system-x86_64",
            "/opt/homebrew/bin/qemu-system-x86_64",
            "C:/Program Files/qemu/qemu-system-x86_64.exe",
        ],
    )?;
    let firmware = find(
        "OVMF_CODE",
        "firmware UEFI",
        &[
            "/usr/share/OVMF/OVMF_CODE_4M.fd",
            "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
            "/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "/opt/homebrew/share/qemu/edk2-x86_64-code.fd",
            "C:/Program Files/qemu/share/edk2-x86_64-code.fd",
        ],
    )?;
    let mut c = Command::new(exe);
    c.args(["-machine", "q35", "-net", "none"])
        .arg("-drive")
        .arg(format!("if=pflash,format=raw,readonly=on,file={}", firmware.display()))
        .arg("-drive")
        .arg(format!("format=raw,file={}", disk.display()));
    Ok(c)
}

fn run() -> Res<()> {
    image()?;
    qemu(Path::new("dist/fusao.img"))?.args(["-cpu", "max", "-m", "512", "-serial", "stdio"]).status()?;
    Ok(())
}

/// Inicia o kernel em máquinas virtuais diferentes, ao mesmo tempo, e confere o
/// resultado do autoteste de cada uma.
fn test() -> Res<()> {
    let files = build()?;
    let configs = [("basica", "qemu64", "128"), ("completa", "max", "512"), ("6gib", "max", "6144")];
    let mut running = vec![];
    for (name, cpu, mem) in configs {
        let disk = PathBuf::from(format!("target/teste-{name}.img"));
        let log = PathBuf::from(format!("target/teste-{name}.log"));
        write_disk(&disk, &files, "selftest-exit")?;
        let child = qemu(&disk)?
            .args(["-cpu", cpu, "-m", mem, "-display", "none", "-no-reboot"])
            .args(["-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"])
            .arg("-serial")
            .arg(format!("file:{}", log.display()))
            .stdin(Stdio::null())
            .spawn()?;
        running.push((name, log, child));
    }
    let deadline = Instant::now() + TEST_TIMEOUT;
    let mut failed = false;
    for (name, log, mut child) in running {
        let code = loop {
            if let Some(status) = child.try_wait()? {
                break status.code();
            }
            if Instant::now() > deadline {
                child.kill()?;
                child.wait()?;
                break None;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if code == Some(EXIT_OK) {
            println!("ok      {name}");
        } else {
            failed = true;
            println!("FALHOU  {name} (saída {code:?})");
            println!("{}", String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()));
        }
    }
    if failed { Err("autoteste falhou".into()) } else { Ok(()) }
}
