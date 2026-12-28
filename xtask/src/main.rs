//! Tarefas de construção: `cargo xtask <imagem|rodar|testar>`. Com `vulkan` depois de
//! `rodar` ou `testar`, a máquina virtual oferece Vulkan (só em Linux).

mod bibliotecas;
mod controle;
mod gravacao;

use std::env;
use std::error::Error;
use std::fs::{self as files, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use fs::gpt::Slice;
use fs::{Device, Files, FsError, OpenOptions, Volume};

type Res<T> = Result<T, Box<dyn Error>>;

const SECTOR: u64 = 512;
const HEADS: u64 = 16;
const TRACK: u64 = 63;
/// Cerca de 128 MiB, em cilindros inteiros: parte dos programas calcula o tamanho
/// de um VHD pela geometria e cortaria o fim de um disco com outro tamanho.
/// Com programas adicionais grandes, cresce o que for preciso.
const DISK_SIZE: u64 = 260 * CYLINDER;
const CYLINDER: u64 = HEADS * TRACK * SECTOR;
/// Partição de boot. O resto do disco é a partição de dados.
const BOOT_SIZE: u64 = 40 << 20;
const UEFI: &str = "x86_64-unknown-uefi";
const BARE: &str = "x86_64-unknown-none";
const LINUX: &str = "x86_64-unknown-linux-musl";
const WINDOWS: &str = "x86_64-pc-windows-msvc";
/// Pacote e nome da DLL. O nome da do Vulkan tem um hífen, que o Rust não aceita.
const DLLS: [(&str, &str); 8] = [
    ("ntdll", "ntdll"),
    ("kernel32", "kernel32"),
    ("msvcrt", "msvcrt"),
    ("outras", "outras"),
    ("ws2_32", "ws2_32"),
    ("vulkan", "vulkan-1"),
    ("xinput", "xinput1_4"),
    ("janelas", "janelas"),
];
const TEST_TIMEOUT: Duration = Duration::from_secs(180);
/// `isa-debug-exit` devolve (valor << 1) | 1; o kernel escreve 0x10 em sucesso.
const EXIT_OK: i32 = 0x10 << 1 | 1;

/// Vídeo virtio sem aceleração, disponível em qualquer QEMU.
const SCREEN: &[&str] = &["-vga", "virtio"];
/// Vulkan do computador hospedeiro. Exige QEMU 10.2.2 ou mais novo, virglrenderer com Venus e
/// uma tela com OpenGL.
const VULKAN: &[&str] = &[
    "-vga",
    "none",
    "-device",
    "virtio-vga-gl,hostmem=1G,blob=true,venus=true",
    "-display",
    "sdl,gl=on",
    "-object",
    "memory-backend-memfd,id=ram,size=512M,share=on",
    "-machine",
    "memory-backend=ram",
];

/// Uma placa de som como a das placas-mãe. O que ela toca vai para um arquivo.
const SOUND: [&str; 6] = ["-display", "none", "-device", "ich9-intel-hda", "-device", "hda-duplex,audiodev=som"];

/// Nome, processador, MiB de memória, núcleos, onde está o disco, opções do QEMU e do kernel.
type Config = (&'static str, &'static str, &'static str, &'static str, Bus, &'static [&'static str], &'static str);

fn main() -> Res<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    env::set_current_dir(root)?;
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["imagem"] => image(),
        ["rodar"] => run(SCREEN),
        ["rodar", "vulkan"] => run(VULKAN),
        ["testar"] => test(&[
            ("basica", "qemu64", "128", "1", Bus::Sata, &["-display", "none"], ""),
            ("completa", "max", "512", "4", Bus::Sata, &SOUND, "exigir-som"),
            ("6gib", "max", "6144", "2", Bus::Nvme, &["-display", "none"], ""),
            (
                "placa",
                "max",
                "512",
                "4",
                Bus::Sata,
                &["-display", "none", "-vga", "none", "-device", "virtio-gpu-pci"],
                "exigir-placa",
            ),
            ("pendrive", "max", "512", "16", Bus::Usb, &["-display", "none"], "exigir-controle"),
        ]),
        ["testar", "vulkan"] => test(&[("vulkan", "max", "512", "4", Bus::Sata, VULKAN, "exigir-placa exigir-vulkan")]),
        _ => Err("uso: cargo xtask <imagem|rodar [vulkan]|testar [vulkan]>".into()),
    }
}

/// O que vai em cada partição: caminhos e conteúdos.
struct Contents {
    boot: Vec<(String, Vec<u8>)>,
    data: Vec<(String, Vec<u8>)>,
    /// Bytes dos programas adicionais que estão em `data`.
    extra: u64,
}

/// Todos os arquivos de uma pasta, com os caminhos que terão no disco.
fn tree(from: &Path, to: &str, out: &mut Vec<(String, Vec<u8>)>) -> Res<()> {
    for f in files::read_dir(from)? {
        let f = f?;
        let to = format!("{to}/{}", f.file_name().to_string_lossy());
        if f.file_type()?.is_dir() {
            tree(&f.path(), &to, out)?;
        } else {
            out.push((to, files::read(f.path())?));
        }
    }
    Ok(())
}

/// Compila tudo e reúne os arquivos do disco.
fn build() -> Res<Contents> {
    // Sem elas o sistema funciona, mas só com programas Linux estáticos.
    let mut libraries = bibliotecas::files().unwrap_or_else(|e| {
        println!("AVISO: o disco vai sem as bibliotecas do Linux, e programas dinâmicos não vão abrir: {e}");
        vec![]
    });
    let wine = bibliotecas::wine().unwrap_or_else(|e| {
        println!("AVISO: o disco vai sem as bibliotecas do Wine: muitos programas de janela e os de DirectX 12 não vão abrir: {e}");
        vec![]
    });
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
    for (package, _) in DLLS {
        windows.args(["-p", package]);
    }
    let ok = windows
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER", "rust-lld")
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS", "-Clink-arg=/NODEFAULTLIB -Cstrip=symbols")
        .status()?
        .success();
    if !ok {
        return Err("falha ao compilar a camada Windows".into());
    }

    let dynamic = format!("target/dinamicos/{LINUX}/release/dinamico");
    if !libraries.is_empty() {
        let libs = bibliotecas::EXTRACTED;
        let flags = format!(
            "-Clinker=rust-lld -Clinker-flavor=ld.lld -Clink-self-contained=no -Ctarget-feature=-crt-static \
             -Cstrip=symbols -Clink-arg=--dynamic-linker=/lib64/ld-linux-x86-64.so.2 -Clink-arg={libs}/libc.so.6"
        );
        let ok = Command::new(env::var("CARGO").unwrap_or("cargo".into()))
            .args(["build", "--release", "--target", LINUX, "--target-dir", "target/dinamicos"])
            .args(["-p", "programas-dinamicos"])
            .env("CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS", flags)
            .status()?
            .success();
        if !ok {
            return Err("falha ao compilar programas-dinamicos".into());
        }
    }

    let mut files = vec![
        ("EFI/BOOT/BOOTX64.EFI".into(), files::read(format!("target/{UEFI}/release/loader.efi"))?),
        ("fusao/kernel.elf".into(), files::read(format!("target/{BARE}/release/kernel"))?),
    ];
    for source in files::read_dir("programas/src/bin")? {
        let name = source?.path().file_stem().unwrap().to_string_lossy().into_owned();
        files.push((format!("fusao/programas/{name}"), files::read(format!("target/{LINUX}/release/{name}"))?));
    }
    let windows = format!("target/windows/{WINDOWS}/release");
    for (package, dll) in DLLS {
        files.push((format!("fusao/sistema/{dll}.dll"), files::read(format!("{windows}/{package}.dll"))?));
    }
    for source in files::read_dir("windows/programas/src/bin")? {
        let name = source?.path().with_extension("exe").file_name().unwrap().to_string_lossy().into_owned();
        files.push((format!("fusao/programas/{name}"), files::read(format!("{windows}/{name}"))?));
    }
    if !libraries.is_empty() {
        files.push(("fusao/programas/dinamico".into(), files::read(dynamic)?));
    }
    // Programas adicionais, à escolha de quem compila: os arquivos soltos entram junto dos do
    // sistema, e cada pasta vai para a raiz do disco de dados.
    let mut folders = vec![];
    if let Ok(extra) = files::read_dir("extras") {
        for f in extra {
            let f = f?;
            if f.file_type()?.is_dir() {
                tree(&f.path(), &format!("/{}", f.file_name().to_string_lossy()), &mut folders)?;
                continue;
            }
            files.push((format!("fusao/programas/{}", f.file_name().to_string_lossy()), files::read(f.path())?));
        }
    }
    files.sort();
    libraries.extend(wine);
    let extra = folders.iter().map(|f| (f.1.len() as u64).next_multiple_of(4096)).sum();
    libraries.extend(folders);
    Ok(Contents { boot: files, data: libraries, extra })
}

fn image() -> Res<()> {
    let programs = build()?;
    files::create_dir_all("dist")?;
    let img = Path::new("dist/fusao.img");
    write_disk(img, &programs, "")?;
    let mut vhd = files::read(img)?;
    let footer = vhd_footer(vhd.len() as u64);
    vhd.extend(footer);
    files::write("dist/fusao.vhd", vhd)?;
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

/// Adapta um arquivo ao acesso por setores do sistema de arquivos do kernel.
struct Image(File);

impl Image {
    fn at(&mut self, sector: u64) -> Result<&mut File, FsError> {
        self.0.seek(SeekFrom::Start(sector * SECTOR)).map_err(|_| FsError::Io)?;
        Ok(&mut self.0)
    }
}
impl Device for Image {
    fn sectors(&self) -> u64 {
        self.0.metadata().map_or(0, |m| m.len() / SECTOR)
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        self.at(sector)?.read_exact(buf).map_err(|_| FsError::Io)
    }
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        self.at(sector)?.write_all(data).map_err(|_| FsError::Io)
    }
    fn flush(&mut self) -> Result<(), FsError> {
        self.0.flush().map_err(|_| FsError::Io)
    }
}

/// Disco de outra pessoa: GPT e FAT32 válidos, mas sem partição do Fusao. O kernel não
/// pode mudar nem um byte dele.
fn write_foreign(path: &Path) -> Res<()> {
    const SIZE: u64 = 48 << 20;
    let mut disk = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
    disk.set_len(SIZE)?;
    gpt::mbr::ProtectiveMBR::with_lb_size(u32::try_from(SIZE / SECTOR - 1)?).overwrite_lba0(&mut disk)?;
    let mut table =
        gpt::GptConfig::new().writable(true).logical_block_size(SECTOR_SIZE).create_from_device(disk, None)?;
    table.add_partition("Documentos", SIZE - (4 << 20), gpt::partition_types::BASIC, 0, Some(2048))?;
    let mut image = Image(table.write()?);
    let parts = fs::gpt::partitions(&mut image).map_err(|e| format!("disco alheio: {e:?}"))?;
    let mut part = Slice::new(image, &parts[0]);
    fs::format(&mut part, b"DOCUMENTOS ", 1, 2048).map_err(|e| format!("disco alheio: {e:?}"))?;
    Ok(())
}

/// Partição de dados de uma imagem.
fn data_partition(mut image: Image) -> Res<(Slice<Image>, u64)> {
    let parts = fs::gpt::partitions(&mut image).map_err(|e| format!("tabela de partições: {e:?}"))?;
    let p = parts.iter().find(|p| p.name == fs::PARTITION).ok_or("sem partição de dados")?;
    Ok((Slice::new(image, p), p.first))
}

const README: &str = "Este é o disco de dados do Fusao.\n\n\
    Programas de Linux o veem como / e programas de Windows como C:\\.\n\
    Esta partição é FAT32 comum: Windows e Linux também conseguem abri-la.\n";

fn write_data(disk: File, libraries: &[(String, Vec<u8>)]) -> Res<()> {
    let error = |e: FsError| format!("partição de dados: {e:?}");
    let (mut part, first) = data_partition(Image(disk))?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs();
    fs::format(&mut part, b"FUSAO DADOS", now as u32, first as u32).map_err(error)?;
    let mut v = Volume::mount(part).map_err(error)?;
    v.set_time(now);
    for dir in ["/tmp", "/documentos"] {
        v.create_dir(dir).map_err(error)?;
    }
    let new = OpenOptions { create: true, exclusive: true, truncate: false, write: true };
    let readme = ("/documentos/leia-me.txt", README.as_bytes());
    for (path, data) in libraries.iter().map(|(p, d)| (p.as_str(), &d[..])).chain([readme]) {
        for (i, _) in path.match_indices('/').skip(1) {
            match v.create_dir(&path[..i]) {
                Ok(()) | Err(FsError::Exists) => {}
                Err(e) => return Err(error(e).into()),
            }
        }
        let id = v.open(path, new).map_err(error)?;
        v.write_at(id, 0, data).map_err(error)?;
        v.close(id);
    }
    v.sync().map_err(error)?;
    Ok(())
}

/// Confere, de fora da máquina virtual, o que o kernel deixou no disco: o arquivo de
/// prova e nada alterado fora da partição de dados.
fn check_disk(path: &Path, before: &[u8]) -> Res<()> {
    let (_, first) = data_partition(Image(File::open(path)?))?;
    let after = files::read(path)?;
    let start = (first * SECTOR) as usize;
    let end = after.len() - TABLE_COPY;
    if after[..start] != before[..start] || after[end..] != before[end..] {
        return Err("o kernel escreveu fora da partição de dados".into());
    }
    let (part, _) = data_partition(Image(File::open(path)?))?;
    let mut v = Volume::mount(part).map_err(|e| format!("volume: {e:?}"))?;
    let mut read = |p: &str| -> Result<Vec<u8>, FsError> {
        let id = v.open(p, OpenOptions::default())?;
        let mut b = vec![0; v.info(id)?.size as usize];
        v.read_at(id, 0, &mut b)?;
        Ok(b)
    };
    let proof = read("/autoteste.txt").map_err(|e| format!("arquivo de prova: {e:?}"))?;
    if proof != b"Todos os testes passaram.\n"
        || read("/documentos/leia-me.txt").ok().as_deref() != Some(README.as_bytes())
    {
        return Err("conteúdo inesperado no disco".into());
    }
    Ok(())
}
/// Cópia da tabela de partições no fim do disco: 33 setores.
const TABLE_COPY: usize = 33 * SECTOR as usize;

/// Disco GPT com a partição de boot (sistema EFI) e a de dados.
fn write_disk(path: &Path, contents: &Contents, cmdline: &str) -> Res<()> {
    let mut disk = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
    let size = DISK_SIZE + contents.extra.next_multiple_of(CYLINDER);
    disk.set_len(size)?;
    let sectors = u32::try_from(size / SECTOR - 1)?;
    gpt::mbr::ProtectiveMBR::with_lb_size(sectors).overwrite_lba0(&mut disk)?;

    let mut table = gpt::GptConfig::new()
        .writable(true)
        .logical_block_size(gpt::disk::LogicalBlockSize::Lb512)
        .create_from_device(disk, None)?;
    let id = table.add_partition("Fusao", BOOT_SIZE, gpt::partition_types::EFI, 0, Some(2048))?;
    // Deixa 1 MiB no fim, para a cópia da tabela e o alinhamento.
    let rest = size - BOOT_SIZE - (2 << 20);
    table.add_partition(fs::PARTITION, rest, gpt::partition_types::BASIC, 0, Some(2048))?;
    let (start, len) = {
        let p = &table.partitions()[&id];
        (p.bytes_start(SECTOR_SIZE)?, p.bytes_len(SECTOR_SIZE)?)
    };
    let disk = table.write()?;
    write_data(disk.try_clone()?, &contents.data)?;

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
        for (name, data) in &contents.boot {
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

/// Memória de variáveis do firmware. Sem ela, o firmware grava as variáveis em um
/// arquivo na partição de boot.
fn firmware_variables() -> Res<PathBuf> {
    find(
        "OVMF_VARS",
        "modelo de variáveis UEFI",
        &[
            "/usr/share/OVMF/OVMF_VARS_4M.fd",
            "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
            "/usr/share/edk2/ovmf/OVMF_VARS.fd",
            "/opt/homebrew/share/qemu/edk2-i386-vars.fd",
            "C:/Program Files/qemu/share/edk2-i386-vars.fd",
        ],
    )
}

/// Um PC atual que inicia por pendrive: nada de 8254, 8259, HPET nem PS/2, e o pendrive e o
/// teclado atrás de um hub, com placa de rede.
const MODERN: [&str; 14] = [
    "-machine",
    "i8042=off,pit=off,pic=off,hpet=off",
    "-device",
    "qemu-xhci,id=usb",
    "-device",
    "usb-hub,bus=usb.0,port=1",
    "-device",
    "usb-storage,bus=usb.0,port=1.1,drive=sistema,bootindex=0",
    "-device",
    "usb-kbd,bus=usb.0,port=1.2",
    "-device",
    "usb-mouse,bus=usb.0,port=2",
    "-device",
    "ide-hd,drive=interno,bus=ide.1",
];

/// Onde a máquina virtual tem o disco do sistema.
#[derive(Clone, Copy, PartialEq)]
enum Bus {
    Sata,
    Nvme,
    Usb,
}

/// Rede do próprio QEMU, com uma placa que o kernel conhece.
const NETWORK: [&str; 4] = ["-netdev", "user,id=rede", "-device", "rtl8139,netdev=rede"];

fn qemu(disk: &Path, variables: Option<&Path>, bus: Bus) -> Res<Command> {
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
        .arg(format!("if=pflash,format=raw,unit=0,readonly=on,file={}", firmware.display()))
        .arg("-drive")
        .arg(match bus {
            Bus::Sata => format!("format=raw,index=1,media=disk,file={}", disk.display()),
            Bus::Usb | Bus::Nvme => format!("if=none,id=sistema,format=raw,file={}", disk.display()),
        });
    if let Bus::Nvme = bus {
        c.args(["-device", "nvme,drive=sistema,serial=fusao,bootindex=0"]);
    }
    if let Some(v) = variables {
        c.arg("-drive").arg(format!("if=pflash,format=raw,unit=1,file={}", v.display()));
    }
    Ok(c)
}

fn run(video: &[&str]) -> Res<()> {
    image()?;
    qemu(Path::new("dist/fusao.img"), None, Bus::Sata)?
        .args(["-cpu", "max", "-m", "512", "-smp", "4", "-serial", "stdio"])
        .args(video)
        .args(NETWORK)
        .status()?;
    Ok(())
}

/// Inicia o kernel em máquinas virtuais diferentes, ao mesmo tempo, e confere o
/// resultado do autoteste de cada uma.
fn test(configs: &[Config]) -> Res<()> {
    let programs = build()?;
    let mut running = vec![];
    for (name, cpu, mem, cores, bus, video, options) in configs {
        let disk = PathBuf::from(format!("target/teste-{name}.img"));
        let log = PathBuf::from(format!("target/teste-{name}.log"));
        write_disk(&disk, &programs, &format!("selftest-exit {options}"))?;
        let before = files::read(&disk)?;
        let vars = PathBuf::from(format!("target/teste-{name}.vars"));
        files::copy(firmware_variables()?, &vars)?;
        // Um disco SATA e um NVMe que não são do sistema.
        let foreign = ["sata", "nvme"].map(|k| PathBuf::from(format!("target/teste-{name}-{k}.img")));
        let modern = *bus == Bus::Usb;
        if modern {
            // Quem inicia por pendrive não pode ter nem um Fusao instalado alterado.
            write_disk(&foreign[0], &programs, "")?;
            files::copy(&foreign[0], &foreign[1])?;
        } else {
            write_foreign(&foreign[0])?;
            write_foreign(&foreign[1])?;
        }
        let foreign_before = [files::read(&foreign[0])?, files::read(&foreign[1])?];
        let mut machine = qemu(&disk, Some(&vars), *bus)?;
        machine
            .arg("-drive")
            .arg(format!("if=none,id=alheio,format=raw,file={}", foreign[1].display()))
            .args(["-device", "nvme,drive=alheio,serial=alheio"]);
        if modern {
            machine
                .arg("-drive")
                .arg(format!("if=none,id=interno,format=raw,file={}", foreign[0].display()))
                .args(MODERN)
                .args(NETWORK);
        } else {
            machine.arg("-drive").arg(format!("format=raw,index=0,media=disk,file={}", foreign[0].display()));
        }
        if options.contains("exigir-controle") {
            let socket = PathBuf::from(format!("target/teste-{name}.controle"));
            controle::serve(&socket)?;
            machine
                .arg("-chardev")
                .arg(format!("socket,id=controle,path={}", socket.display()))
                .args(["-device", "usb-redir,chardev=controle,bus=usb.0,port=3"]);
        }
        let recording = PathBuf::from(format!("target/teste-{name}.wav"));
        if options.contains("exigir-som") {
            machine.arg("-audiodev").arg(format!("wav,id=som,out.frequency=48000,path={}", recording.display()));
        }
        let child = machine
            .args(["-cpu", cpu, "-m", mem, "-smp", cores, "-no-reboot"])
            .args(*video)
            .args(["-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"])
            .arg("-serial")
            .arg(format!("file:{}", log.display()))
            .stdin(Stdio::null())
            .spawn()?;
        running.push((name, options, log, child, disk, before, foreign, foreign_before));
    }
    let deadline = Instant::now() + TEST_TIMEOUT;
    let mut failed = false;
    for (name, options, log, mut child, disk, before, foreign, foreign_before) in running {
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
        let result = if code == Some(EXIT_OK) {
            check_disk(&disk, &before).and_then(|()| {
                if [files::read(&foreign[0])?, files::read(&foreign[1])?] == foreign_before {
                    Ok(())
                } else {
                    Err("o kernel escreveu em um disco alheio".into())
                }
            })
        } else {
            Err("autoteste falhou".into())
        };
        let result = result.and_then(|()| {
            if options.contains("exigir-som") {
                gravacao::check(&PathBuf::from(format!("target/teste-{name}.wav")))
            } else {
                Ok(())
            }
        });
        if result.is_ok() {
            println!("ok      {name}");
        } else {
            failed = true;
            println!("FALHOU  {name} (saída {code:?}, {result:?})");
            println!("{}", String::from_utf8_lossy(&files::read(&log).unwrap_or_default()));
        }
    }
    if failed { Err("autoteste falhou".into()) } else { Ok(()) }
}
