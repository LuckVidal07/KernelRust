//! Contrato entre o carregador e o kernel.

pub const MAGIC: u64 = 0x0031_304f_4153_5546; // "FUSAO01\0"
pub const MAX_REGIONS: usize = 512;
pub const MAX_CMDLINE: usize = 256;

/// Trecho de RAM livre, em endereços físicos alinhados a 4 KiB.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    pub end: u64,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    Rgb = 0,
    Bgr = 1,
}

/// Vídeo linear de 32 bits por pixel. `size == 0` quando não há vídeo.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Framebuffer {
    pub virt: u64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// Pixels por linha na memória; pode ser maior que `width`.
    pub stride: u32,
    pub order: PixelOrder,
}

#[repr(C)]
pub struct BootInfo {
    pub magic: u64,
    pub framebuffer: Framebuffer,
    /// Endereço físico da tabela ACPI RSDP, ou zero.
    pub rsdp: u64,
    pub kernel_phys: u64,
    pub kernel_size: u64,
    pub region_count: usize,
    pub regions: [Region; MAX_REGIONS],
    pub cmdline_len: usize,
    pub cmdline: [u8; MAX_CMDLINE],
}

impl BootInfo {
    pub fn regions(&self) -> &[Region] {
        &self.regions[..self.region_count.min(MAX_REGIONS)]
    }

    pub fn cmdline(&self) -> &str {
        core::str::from_utf8(&self.cmdline[..self.cmdline_len.min(MAX_CMDLINE)]).unwrap_or("")
    }

    /// Acrescenta um trecho, juntando-o ao anterior quando são vizinhos.
    /// Devolve `false` se a lista estiver cheia (a memória só deixa de ser usada).
    pub fn push_region(&mut self, r: Region) -> bool {
        if r.start >= r.end {
            return true;
        }
        if let Some(last) = self.region_count.checked_sub(1).map(|i| &mut self.regions[i])
            && last.end == r.start
        {
            last.end = r.end;
            return true;
        }
        if self.region_count == MAX_REGIONS {
            return false;
        }
        self.regions[self.region_count] = r;
        self.region_count += 1;
        true
    }
}
