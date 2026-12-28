//! Carregador UEFI: lê o kernel do disco, monta as tabelas de páginas
//! definitivas, encerra o firmware e entrega o controle.
#![no_main]
#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use base::bootinfo::{BootInfo, Framebuffer, LOW_PAGES, MAGIC, MAX_NAME, PixelOrder, Program, Region, unix_time};
use base::elf::{Elf, Segment};
use base::layout::*;
use base::paging::{COMBINED, Mapper, NO_EXEC, Phys, Table, WRITE};
use core::arch::asm;
use uefi::boot::{self, AllocateType, MemoryType};
use uefi::mem::memory_map::MemoryMap;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, PixelFormat};
use uefi::proto::device_path::media::{HardDrive, PartitionSignature};
use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
use uefi::proto::loaded_image::LoadedImage;
use uefi::table::cfg::ConfigTableEntry;

const KERNEL_PATH: &uefi::CStr16 = cstr16!("\\fusao\\kernel.elf");
const PROGRAM_PATHS: [&uefi::CStr16; 2] = [cstr16!("\\fusao\\sistema"), cstr16!("\\fusao\\programas")];
const CMDLINE_PATH: &uefi::CStr16 = cstr16!("\\fusao\\cmdline.txt");

/// O firmware mantém memória física e virtual iguais.
struct Identity;

impl Phys for Identity {
    fn alloc_table(&mut self) -> Option<u64> {
        alloc_zeroed(1)
    }
    fn table(&self, phys: u64) -> *mut Table {
        phys as *mut Table
    }
}

fn alloc_zeroed(pages: u64) -> Option<u64> {
    let p = boot::allocate_pages(AllocateType::AnyPages, MemoryType::LOADER_DATA, pages as usize).ok()?;
    // SAFETY: páginas recém-alocadas, exclusivas nossas.
    unsafe { p.write_bytes(0, (pages * PAGE) as usize) };
    Some(p.as_ptr() as u64)
}

/// Faixa virtual, alinhada a páginas, ocupada por um segmento.
fn span(s: &Segment) -> (u64, u64) {
    (align_down(s.vaddr, PAGE), align_up(s.vaddr + s.mem_size, PAGE))
}

fn is_ram(t: MemoryType) -> bool {
    is_free_after_exit(t)
        || matches!(
            t,
            MemoryType::LOADER_DATA
                | MemoryType::RUNTIME_SERVICES_CODE
                | MemoryType::RUNTIME_SERVICES_DATA
                | MemoryType::ACPI_RECLAIM
                | MemoryType::ACPI_NON_VOLATILE
        )
}

/// LOADER_DATA fica de fora: guarda o kernel, as tabelas, a pilha e o BootInfo.
fn is_free_after_exit(t: MemoryType) -> bool {
    matches!(
        t,
        MemoryType::CONVENTIONAL
            | MemoryType::BOOT_SERVICES_CODE
            | MemoryType::BOOT_SERVICES_DATA
            | MemoryType::LOADER_CODE
    )
}

fn framebuffer(m: &mut Mapper<Identity>) -> Framebuffer {
    let mut fb = Framebuffer { virt: 0, size: 0, width: 0, height: 0, stride: 0, order: PixelOrder::Bgr };
    let Ok(handle) = boot::get_handle_for_protocol::<GraphicsOutput>() else { return fb };
    let Ok(mut gop) = boot::open_protocol_exclusive::<GraphicsOutput>(handle) else { return fb };
    let info = gop.current_mode_info();
    fb.order = match info.pixel_format() {
        PixelFormat::Rgb => PixelOrder::Rgb,
        PixelFormat::Bgr => PixelOrder::Bgr,
        // Sem memória linear conhecida: o kernel segue só com a porta serial.
        _ => return fb,
    };
    let (w, h) = info.resolution();
    let needed = info.stride() as u64 * h as u64 * 4;
    let mut raw = gop.frame_buffer();
    let phys = raw.as_mut_ptr() as u64;
    if (raw.size() as u64) < needed || !phys.is_multiple_of(PAGE) {
        return fb;
    }
    m.map(FRAMEBUFFER, phys, align_up(needed, PAGE), WRITE | NO_EXEC | COMBINED, true).expect("mapear vídeo");
    fb.virt = FRAMEBUFFER;
    fb.size = needed;
    fb.width = w as u32;
    fb.height = h as u32;
    fb.stride = info.stride() as u32;
    fb
}

/// Lê as DLLs do sistema e os programas.
fn read_programs(fs: &mut uefi::fs::FileSystem) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for folder in PROGRAM_PATHS {
        let Ok(dir) = fs.read_dir(folder) else { continue };
        let names: Vec<_> =
            dir.flatten().filter(|f| f.is_regular_file()).map(|f| uefi::CString16::from(f.file_name())).collect();
        for name in names {
            let mut path = uefi::CString16::from(folder);
            path.push_str(cstr16!("\\"));
            path.push_str(&name);
            let text = name.to_string();
            match fs.read(path.as_ref()) {
                Ok(data) if text.len() <= MAX_NAME && !data.is_empty() => out.push((text, data)),
                _ => uefi::println!("Fusao: programa ignorado: {text}"),
            }
        }
    }
    out
}

/// Partição de onde este carregador foi lido, e se ela está em um dispositivo USB.
fn boot_partition() -> Option<([u8; 16], bool)> {
    let me = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    let path = boot::open_protocol_exclusive::<DevicePath>(me.device()?).ok()?;
    let usb = path.node_iter().any(|n| {
        let kinds =
            [DeviceSubType::MESSAGING_USB, DeviceSubType::MESSAGING_USB_CLASS, DeviceSubType::MESSAGING_USB_WWID];
        n.device_type() == DeviceType::MESSAGING && kinds.contains(&n.sub_type())
    });
    let id = path.node_iter().find_map(|n| match <&HardDrive>::try_from(n).ok()?.partition_signature() {
        PartitionSignature::Guid(g) => Some(g.to_bytes()),
        _ => None,
    });
    Some((id.unwrap_or_default(), usb))
}

fn boot_time() -> Option<u64> {
    let t = uefi::runtime::get_time().ok()?;
    let utc = unix_time(t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second())?;
    // O fuso do UEFI é o que se soma à hora local para chegar a UTC, em minutos.
    utc.checked_add_signed(i64::from(t.time_zone().unwrap_or(0)) * 60)
}

#[entry]
fn main() -> Status {
    let cr4: u64;
    // SAFETY: apenas leitura.
    unsafe { asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags)) };
    assert!(cr4 & 1 << 12 == 0, "o firmware usa tabelas de cinco níveis, ainda sem suporte");
    uefi::println!("Fusao: carregando o kernel...");

    let (file, cmdline, programs) = {
        let mut fs = uefi::fs::FileSystem::new(
            boot::get_image_file_system(boot::image_handle()).expect("abrir o disco de boot"),
        );
        let file = fs.read(KERNEL_PATH).expect("ler kernel.elf");
        (file, fs.read(CMDLINE_PATH).unwrap_or_default(), read_programs(&mut fs))
    };
    let elf = Elf::parse(&file).expect("kernel.elf inválido");

    // Kernel: um bloco físico contíguo, com cada segmento no seu lugar.
    let (mut lo, mut hi) = (u64::MAX, 0);
    for s in elf.segments() {
        let (a, b) = span(&s.expect("segmento inválido"));
        assert!(a >= KERNEL && (hi == 0 || a >= hi), "segmentos fora de ordem ou sobrepostos");
        lo = lo.min(a);
        hi = hi.max(b);
    }
    assert!(lo < hi, "kernel vazio");
    let kernel_size = hi - lo;
    let kernel_phys = alloc_zeroed(kernel_size / PAGE).expect("memória para o kernel");

    let root = alloc_zeroed(1).expect("memória para as tabelas");
    // SAFETY: `root` é nova e zerada; sob UEFI, físico == virtual.
    let mut m = unsafe { Mapper::new(root, Identity) };

    for s in elf.segments().flatten() {
        let (a, b) = span(&s);
        // SAFETY: o destino cabe no bloco alocado (calculado pelos mesmos segmentos).
        unsafe {
            let dst = (kernel_phys + (s.vaddr - lo)) as *mut u8;
            dst.copy_from_nonoverlapping(s.data.as_ptr(), s.data.len());
        }
        let flags = if s.write { WRITE } else { 0 } | if s.exec { 0 } else { NO_EXEC };
        m.map(a, kernel_phys + (a - lo), b - a, flags, false).expect("mapear kernel");
    }

    // Janela para toda a RAM. As páginas somente leitura do kernel também são
    // somente leitura aqui, senão a janela serviria para contornar a proteção.
    let map = boot::memory_map(MemoryType::LOADER_DATA).expect("mapa de memória");
    let top = map
        .entries()
        .filter(|d| is_ram(d.ty))
        .map(|d| d.phys_start + d.page_count * PAGE)
        .max()
        .unwrap_or(0)
        .max(4 << 30); // inclui registradores de dispositivos abaixo de 4 GiB
    let top = align_up(top, PAGE_2M);
    drop(map);
    let (k0, k1) = (align_down(kernel_phys, PAGE_2M), align_up(kernel_phys + kernel_size, PAGE_2M));
    for (a, b) in [(0, k0), (k1, top)] {
        m.map(PHYS_MAP + a, a, b - a, WRITE | NO_EXEC, true).expect("mapear RAM");
    }
    for p in (k0..k1).step_by(PAGE as usize) {
        let virt = p.wrapping_sub(kernel_phys).wrapping_add(lo);
        let read_only = elf.segments().flatten().any(|s| {
            let (a, b) = span(&s);
            !s.write && (a..b).contains(&virt)
        });
        let flags = NO_EXEC | if read_only { 0 } else { WRITE };
        m.map(PHYS_MAP + p, p, PAGE, flags, false).expect("mapear RAM do kernel");
    }

    let stack = alloc_zeroed(BOOT_STACK_SIZE / PAGE).expect("memória para a pilha");
    m.map(BOOT_STACK, stack, BOOT_STACK_SIZE, WRITE | NO_EXEC, false).expect("mapear pilha");

    // O próprio carregador precisa continuar visível no instante em que troca
    // as tabelas. O kernel apaga este mapeamento ao iniciar.
    {
        let me = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).expect("LoadedImage");
        let (start, size) = me.info();
        let start = start as u64;
        let (a, b) = (align_down(start, PAGE), align_up(start + size, PAGE));
        m.map(a, a, b - a, 0, false).expect("mapear carregador");
    }

    let info_ptr = alloc_zeroed((size_of::<BootInfo>() as u64).div_ceil(PAGE)).expect("BootInfo") as *mut BootInfo;
    // SAFETY: memória zerada, do tamanho certo, e zero é válido em todos os campos.
    let info = unsafe { &mut *info_ptr };
    info.magic = MAGIC;
    info.framebuffer = framebuffer(&mut m);
    // Só o firmware sabe que partes do primeiro MiB são mesmo memória livre.
    info.low = boot::allocate_pages(AllocateType::MaxAddress(0xf_ffff), MemoryType::LOADER_DATA, LOW_PAGES as usize)
        .map_or(0, |p| p.as_ptr() as u64);
    info.kernel_phys = kernel_phys;
    info.kernel_size = kernel_size;
    info.rsdp = uefi::system::with_config_table(|t| {
        let find = |g| t.iter().find(|e| e.guid == g).map(|e| e.address as u64);
        find(ConfigTableEntry::ACPI2_GUID).or_else(|| find(ConfigTableEntry::ACPI_GUID)).unwrap_or(0)
    });
    let cmdline = cmdline.trim_ascii();
    info.cmdline_len = cmdline.len().min(info.cmdline.len());
    info.cmdline[..info.cmdline_len].copy_from_slice(&cmdline[..info.cmdline_len]);

    for (name, data) in programs {
        let Some(slot) = info.programs.get_mut(info.program_count) else { break };
        let phys = alloc_zeroed((data.len() as u64).div_ceil(PAGE)).expect("memória para os programas");
        // SAFETY: bloco recém-alocado, com espaço para `data`.
        unsafe { (phys as *mut u8).copy_from_nonoverlapping(data.as_ptr(), data.len()) };
        let mut buf = [0; MAX_NAME];
        buf[..name.len()].copy_from_slice(name.as_bytes());
        *slot = Program { phys, size: data.len() as u64, name_len: name.len(), name: buf };
        info.program_count += 1;
    }
    (info.boot_partition, info.boot_usb) = boot_partition().unwrap_or_default();
    info.boot_time = boot_time().unwrap_or(0);

    let entry = elf.entry;
    let exec_entry = elf.segments().flatten().any(|s| s.exec && (s.vaddr..s.vaddr + s.mem_size).contains(&entry));
    assert!(exec_entry, "ponto de entrada fora do código");

    // SAFETY: nenhum protocolo do firmware permanece aberto nem é usado depois.
    let map = unsafe { boot::exit_boot_services(Some(MemoryType::LOADER_DATA)) };
    for d in map.entries().filter(|d| is_free_after_exit(d.ty)) {
        // O primeiro MiB fica de fora: há firmware que o usa sem dizer.
        let start = d.phys_start.max(0x10_0000);
        info.push_region(Region { start, end: d.phys_start + d.page_count * PAGE });
    }

    // SAFETY: as novas tabelas cobrem este código, a pilha e o kernel. NXE é
    // ligado antes, pois sem ele o bit NO_EXEC seria reservado e causaria falha.
    // Registradores fixos, porque a sequência de EFER sobrescreve eax, ecx e edx.
    unsafe {
        asm!(
            "cli",
            "mov ecx, 0xC0000080", // EFER
            "rdmsr",
            "or eax, 0x800", // NXE
            "wrmsr",
            // Uma pilha de retornos do firmware (CET) não existiria nas tabelas novas.
            "mov rax, cr4",
            "btr rax, 23",
            "mov cr4, rax",
            "mov cr3, r8",
            "mov rsp, r9",
            "xor ebp, ebp",
            "call r10",
            "ud2",
            in("r8") root,
            in("r9") BOOT_STACK + BOOT_STACK_SIZE,
            in("r10") entry,
            in("rdi") PHYS_MAP + info_ptr as u64,
            options(noreturn),
        )
    }
}
