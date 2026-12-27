use crate::{Device, FsError, SECTOR};

const RESERVED: u32 = 32;
const FATS: u32 = 2;
/// Abaixo disto o volume seria FAT16 pela definição da Microsoft.
pub const MIN_CLUSTERS: u32 = 65525;

/// Cria um FAT32 vazio, apagando o que houver no dispositivo. `label` tem 11 bytes;
/// `hidden` é o setor do disco em que a partição começa.
pub fn format(dev: &mut impl Device, label: &[u8; 11], serial: u32, hidden: u32) -> Result<(), FsError> {
    let total = u32::try_from(dev.sectors()).map_err(|_| FsError::TooLarge)?;
    // Blocos de 1 KiB, ou menores se o volume não chegar ao mínimo de blocos do
    // FAT32, e maiores nos volumes grandes.
    let mut per_cluster = if total < 2 * MIN_CLUSTERS + 2048 { 1u32 } else { 2 };
    while total / per_cluster > 1 << 21 && per_cluster < 64 {
        per_cluster *= 2;
    }
    // Cada setor da FAT descreve 128 blocos, e há duas cópias.
    let usable = total.checked_sub(RESERVED).ok_or(FsError::NoSpace)?;
    let fat = (usable + 2 * per_cluster).div_ceil(128 * per_cluster + FATS);
    let clusters = usable.saturating_sub(FATS * fat) / per_cluster;
    if clusters < MIN_CLUSTERS {
        return Err(FsError::NoSpace);
    }

    let mut b = [0u8; SECTOR];
    b[..11].copy_from_slice(b"\xeb\x58\x90FUSAO0.4");
    b[11..13].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    b[13] = per_cluster as u8;
    b[14..16].copy_from_slice(&(RESERVED as u16).to_le_bytes());
    b[16] = FATS as u8;
    b[21] = 0xf8;
    b[24..26].copy_from_slice(&63u16.to_le_bytes());
    b[26..28].copy_from_slice(&255u16.to_le_bytes());
    b[28..32].copy_from_slice(&hidden.to_le_bytes());
    b[32..36].copy_from_slice(&total.to_le_bytes());
    b[36..40].copy_from_slice(&fat.to_le_bytes());
    b[44..48].copy_from_slice(&2u32.to_le_bytes()); // raiz
    b[48..50].copy_from_slice(&1u16.to_le_bytes()); // FSInfo
    b[50..52].copy_from_slice(&6u16.to_le_bytes()); // cópia do boot
    b[64] = 0x80;
    b[66] = 0x29;
    b[67..71].copy_from_slice(&serial.to_le_bytes());
    b[71..82].copy_from_slice(label);
    b[82..90].copy_from_slice(b"FAT32   ");
    b[510..].copy_from_slice(&[0x55, 0xaa]);

    let mut info = [0u8; SECTOR];
    info[..4].copy_from_slice(b"RRaA");
    info[484..488].copy_from_slice(b"rrAa");
    info[488..492].copy_from_slice(&(clusters - 1).to_le_bytes());
    info[492..496].copy_from_slice(&3u32.to_le_bytes());
    info[510..].copy_from_slice(&[0x55, 0xaa]);

    let zeros = [0u8; 64 * SECTOR];
    let end = RESERVED + FATS * fat + per_cluster;
    let mut at = 0;
    while at < end {
        let n = (end - at).min(64);
        dev.write(at.into(), &zeros[..n as usize * SECTOR])?;
        at += n;
    }
    for copy in [0, 6] {
        dev.write(copy, &b)?;
        dev.write(copy + 1, &info)?;
    }
    let mut first = [0u8; SECTOR];
    for (i, v) in [0x0fff_fff8u32, 0x0fff_ffff, 0x0fff_ffff].into_iter().enumerate() {
        first[i * 4..][..4].copy_from_slice(&v.to_le_bytes());
    }
    for i in 0..FATS {
        dev.write((RESERVED + i * fat).into(), &first)?;
    }
    // Nome do volume, como primeiro item da raiz.
    let mut root = [0u8; SECTOR];
    root[..11].copy_from_slice(label);
    root[11] = 8;
    root[24..26].copy_from_slice(&0x21u16.to_le_bytes());
    dev.write((RESERVED + FATS * fat).into(), &root)?;
    dev.flush()
}
