//! Contrato entre o carregador e o kernel.

pub const MAGIC: u64 = 0x0034_304f_4153_5546; // "FUSAO04\0"
pub const MAX_REGIONS: usize = 512;
pub const MAX_PROGRAMS: usize = 64;
pub const MAX_NAME: usize = 48;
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

/// Arquivo de `fusao/programas`, já copiado para a memória.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Program {
    pub phys: u64,
    pub size: u64,
    pub name_len: usize,
    pub name: [u8; MAX_NAME],
}

impl Program {
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len.min(MAX_NAME)]).unwrap_or("")
    }
}

/// Páginas que o carregador reserva para o kernel acordar os outros núcleos, que começam em
/// um endereço de 20 bits.
pub const LOW_PAGES: u64 = 5;

#[repr(C)]
pub struct BootInfo {
    pub magic: u64,
    pub framebuffer: Framebuffer,
    /// Endereço físico da tabela ACPI RSDP, ou zero.
    pub rsdp: u64,
    /// Endereço físico de `LOW_PAGES` páginas livres abaixo de 1 MiB, ou zero.
    pub low: u64,
    pub kernel_phys: u64,
    pub kernel_size: u64,
    pub region_count: usize,
    pub regions: [Region; MAX_REGIONS],
    /// Identificador da partição de onde o carregador veio, ou zeros.
    pub boot_partition: [u8; 16],
    /// Ela está em um dispositivo USB?
    pub boot_usb: bool,
    /// Segundos desde 1970 no início do kernel, ou zero se desconhecido.
    pub boot_time: u64,
    pub program_count: usize,
    pub programs: [Program; MAX_PROGRAMS],
    pub cmdline_len: usize,
    pub cmdline: [u8; MAX_CMDLINE],
}

impl BootInfo {
    pub fn regions(&self) -> &[Region] {
        &self.regions[..self.region_count.min(MAX_REGIONS)]
    }

    pub fn programs(&self) -> &[Program] {
        &self.programs[..self.program_count.min(MAX_PROGRAMS)]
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

/// Converte data e hora UTC em segundos desde 1970.
pub fn unix_time(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<u64> {
    const DAYS: [u64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = u64::from(year);
    // Anos bissextos completos antes deste, contando o atual só depois de fevereiro.
    let past = if month > 2 { y } else { y - 1 };
    let leaps = |y: u64| y / 4 - y / 100 + y / 400;
    let days = (y - 1970) * 365 + leaps(past) - leaps(1969) + DAYS[usize::from(month) - 1] + u64::from(day) - 1;
    Some(days * 86400 + u64::from(hour) * 3600 + u64::from(minute) * 60 + u64::from(second))
}

#[cfg(test)]
mod tests {
    use super::unix_time;

    #[test]
    fn dates() {
        assert_eq!(unix_time(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(unix_time(2000, 2, 29, 12, 0, 0), Some(951_825_600));
        assert_eq!(unix_time(2000, 3, 1, 0, 0, 0), Some(951_868_800));
        assert_eq!(unix_time(2023, 11, 14, 22, 13, 20), Some(1_700_000_000));
        assert_eq!(unix_time(2023, 13, 1, 0, 0, 0), None);
    }
}
