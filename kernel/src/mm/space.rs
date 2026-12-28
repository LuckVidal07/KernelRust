//! Espaço de endereços de um processo.

use super::{RESERVED_FRAMES, Window, alloc_frame, free_frame, kernel_root, phys_to_virt, spare_frame, stats};
use crate::arch::{cores, cpu};
use crate::gpu::{self, Blob, Client, Error};
use abi::section::{PageError, View};
use abi::{Mapping, MemError, Memory, Prot, Shared, VideoError};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use base::layout::{PAGE, USER_MIN, USER_TOP};
use base::paging::{FOREIGN, Mapper, NO_EXEC, Phys, SHARED, USER, WRITE};
use fs::FsError;

/// Onde começa a busca por espaço livre, para baixo.
const MMAP_TOP: u64 = 0x7f00_0000_0000;
/// Páginas de um arquivo copiadas de uma vez para a memória de um programa.
const AHEAD: u64 = 16;

/// Uma faixa que mostra uma `Section`.
#[derive(Clone)]
struct Region {
    end: u64,
    view: View,
    /// Posição do começo da faixa dentro dela.
    offset: u64,
    private: bool,
    writable: bool,
}

impl Region {
    /// Posição de `v` dentro da `Section`, na faixa que começa em `start`.
    fn at(&self, start: u64, v: u64) -> u64 {
        self.offset + (v - start)
    }
}

pub struct AddressSpace {
    /// Dono de toda a metade baixa, menos dos quadros de páginas `SHARED`; a alta é
    /// compartilhada com o kernel.
    tables: Mapper<Window>,
    next_map: u64,
    /// Contexto da placa de vídeo e onde está cada área dele. Fica aqui, e depois de
    /// `tables`, para que as áreas só voltem à placa quando nenhuma página as alcançar.
    video: Option<Client>,
    shared: Vec<(u64, Blob)>,
    /// Pelo endereço inicial. Os quadros delas só voltam ao alocador quando nenhuma página os
    /// alcança.
    regions: BTreeMap<u64, Region>,
}

pub enum PageFault {
    Denied,
    NoMemory,
    Disk,
}

impl From<PageError> for PageFault {
    fn from(e: PageError) -> Self {
        match e {
            PageError::Beyond => Self::Denied,
            PageError::NoMemory => Self::NoMemory,
            PageError::Disk(_) => Self::Disk,
        }
    }
}

impl From<PageFault> for MemError {
    fn from(e: PageFault) -> Self {
        match e {
            PageFault::Denied => Self::BadAddress,
            PageFault::NoMemory => Self::OutOfMemory,
            PageFault::Disk => Self::Disk,
        }
    }
}

fn flags(p: Prot) -> Result<u64, MemError> {
    if p.write && p.exec {
        return Err(MemError::WritableCode);
    }
    // Sem USER, a página existe mas é inacessível ao programa.
    let user = if p.read || p.write || p.exec { USER } else { 0 };
    Ok(user | if p.write { WRITE } else { 0 } | if p.exec { 0 } else { NO_EXEC })
}

fn check(addr: u64, len: u64) -> Result<u64, MemError> {
    let end = addr.checked_add(len).ok_or(MemError::BadAddress)?;
    let ok = addr >= USER_MIN && end <= USER_TOP && (addr | len).is_multiple_of(PAGE);
    if ok { Ok(end) } else { Err(MemError::BadAddress) }
}

pub fn refusal(e: Error) -> VideoError {
    match e {
        Error::Unsupported => VideoError::Unsupported,
        Error::Limit => VideoError::Limit,
        Error::NoMemory => VideoError::NoMemory,
        Error::Lost | Error::Timeout => VideoError::Lost,
        Error::Refused(_) | Error::Malformed | Error::Vulkan(_) => VideoError::Refused,
    }
}

/// Copia da memória de um programa. As threads dele podem estar mexendo nela em outros
/// núcleos, e por isso um número alinhado é lido de uma vez só, como elas esperam de
/// contadores e travas. O lado do kernel pode não ser alinhado.
///
/// # Safety
/// Os dois trechos devem ser válidos e distintos.
unsafe fn take(user: *const u8, to: *mut u8, n: usize) {
    // SAFETY: garantido por quem chama.
    unsafe {
        match n {
            4 if user.cast::<u32>().is_aligned() => {
                to.cast::<u32>().write_unaligned(user.cast::<u32>().read_volatile());
            }
            2 if user.cast::<u16>().is_aligned() => {
                to.cast::<u16>().write_unaligned(user.cast::<u16>().read_volatile());
            }
            8 if user.cast::<u64>().is_aligned() => {
                to.cast::<u64>().write_unaligned(user.cast::<u64>().read_volatile());
            }
            _ => to.copy_from_nonoverlapping(user, n),
        }
    }
}

/// O contrário de `take`.
///
/// # Safety
/// Ver `take`.
unsafe fn put(from: *const u8, user: *mut u8, n: usize) {
    // SAFETY: garantido por quem chama.
    unsafe {
        match n {
            4 if user.cast::<u32>().is_aligned() => {
                user.cast::<u32>().write_volatile(from.cast::<u32>().read_unaligned());
            }
            2 if user.cast::<u16>().is_aligned() => {
                user.cast::<u16>().write_volatile(from.cast::<u16>().read_unaligned());
            }
            8 if user.cast::<u64>().is_aligned() => {
                user.cast::<u64>().write_volatile(from.cast::<u64>().read_unaligned());
            }
            _ => user.copy_from_nonoverlapping(from, n),
        }
    }
}

impl AddressSpace {
    pub fn new() -> Option<Self> {
        let root = alloc_frame()?;
        let window = Window;
        // SAFETY: `root` é novo e só nosso; a tabela do kernel é apenas lida, e suas
        // entradas de nível 4 não mudam depois de `mm::init`.
        let tables = unsafe {
            let kernel = &*window.table(kernel_root());
            (&mut *window.table(root))[256..].copy_from_slice(&kernel[256..]);
            Mapper::new(root, window)
        };
        let mut shift = [0; 4];
        cpu::random(&mut shift);
        let next_map = MMAP_TOP - u64::from(u32::from_le_bytes(shift) >> 8) * PAGE;
        Some(Self { tables, next_map, video: None, shared: Vec::new(), regions: BTreeMap::new() })
    }

    pub fn root(&self) -> u64 {
        self.tables.root
    }

    /// Cópia independente. As páginas prometidas e ainda não usadas continuam assim, e as
    /// divididas são as mesmas nas duas.
    pub fn duplicate(&mut self) -> Option<Self> {
        let mut new = Self::new()?;
        new.next_map = self.next_map;
        new.regions.clone_from(&self.regions);
        let mut at = 0;
        while let Some(v) = self.tables.next_mapped(at, USER_TOP) {
            at = v + PAGE;
            if self.tables.lookup(v).is_some_and(|(_, bits)| bits & FOREIGN != 0) {
                continue; // a placa é só de quem a abriu
            }
            let (from, bits) = match self.tables.lazy(v) {
                Some(bits) => (None, bits),
                None => self.tables.lookup(v).map(|(phys, bits)| ((bits & SHARED == 0).then_some(phys), bits))?,
            };
            new.tables.map_lazy(v, bits & (USER | WRITE | NO_EXEC)).ok()?;
            if let Some(from) = from {
                let to = spare_frame()?;
                // SAFETY: dois quadros inteiros e distintos; o segundo é só deste espaço.
                unsafe { phys_to_virt(to).copy_from_nonoverlapping(phys_to_virt(from), PAGE as usize) };
                new.tables.fill(v, to, 0);
            }
        }
        Some(new)
    }

    pub fn open_video(&mut self) -> Result<(), VideoError> {
        if self.video.is_some() {
            return Err(VideoError::Invalid);
        }
        self.video = Some(Client::open().map_err(refusal)?);
        Ok(())
    }

    pub fn video(&mut self) -> Result<&mut Client, VideoError> {
        self.video.as_mut().ok_or(VideoError::Invalid)
    }

    pub fn close_video(&mut self) -> Result<(), VideoError> {
        self.video()?;
        for (addr, blob) in core::mem::take(&mut self.shared) {
            self.release(addr, addr + blob.len);
        }
        self.video = None;
        Ok(())
    }

    /// Mapeia no programa uma área da placa, que nunca aceita execução.
    pub fn share_video(&mut self, memory: u64, size: u64) -> Result<Shared, VideoError> {
        let blob = self.video()?.share(memory, size).map_err(refusal)?;
        let mapped = self.reserve(blob.len).ok().filter(|&at| {
            let flags = USER | WRITE | NO_EXEC | FOREIGN;
            self.shared.try_reserve(1).is_ok() && self.tables.map(at, blob.phys(), blob.len, flags, false).is_ok() || {
                self.release(at, at + blob.len);
                false
            }
        });
        let Some(addr) = mapped else {
            self.video()?.unshare(blob);
            return Err(VideoError::NoMemory);
        };
        self.shared.push((addr, blob));
        Ok(Shared { addr, resource: blob.resource })
    }

    pub fn unshare_video(&mut self, addr: u64) -> Result<(), VideoError> {
        let i = self.shared.iter().position(|s| s.0 == addr).ok_or(VideoError::Invalid)?;
        let (_, blob) = self.shared.swap_remove(i);
        self.release(addr, addr + blob.len);
        self.video()?.unshare(blob);
        Ok(())
    }

    /// Faixa que contém `v`, e onde ela começa.
    fn region(&self, v: u64) -> Option<(u64, &Region)> {
        self.regions.range(..=v).next_back().filter(|(_, r)| v < r.end).map(|(s, r)| (*s, r))
    }

    /// Anota na `Section` que uma página dela foi escrita por aqui.
    fn touched(&self, v: u64) {
        if let Some((start, r)) = self.region(v) {
            r.view.touched(r.at(start, v) / PAGE);
        }
    }

    /// Tira os quadros das páginas de `addr..end`. Com `keep`, elas continuam prometidas.
    fn clear(&mut self, addr: u64, end: u64, keep: bool) {
        let (mut at, mut more) = (addr, true);
        while more {
            // Sem tradução antiga em cache, em nenhum núcleo, antes de o quadro mudar de
            // dono. Avisar os outros é demorado, e por isso vai de muitos em muitos.
            let (mut frames, mut n) = ([None; 64], 0);
            more = false;
            while let Some(v) = self.tables.next_mapped(at, end) {
                at = v + PAGE;
                let Some(old) = self.tables.clear(v, keep) else { continue };
                cpu::flush_page(v);
                if old.shared && old.dirty {
                    self.touched(v);
                }
                frames[n] = (!old.shared).then_some(old.frame);
                n += 1;
                if n == frames.len() {
                    more = true;
                    break;
                }
            }
            if n > 0 {
                cores::flush_others(self.root());
            }
            frames[..n].iter().flatten().for_each(|&f| free_frame(f));
        }
    }

    fn release(&mut self, addr: u64, end: u64) {
        self.clear(addr, end, false);
        // Só agora as `Section` podem perder os quadros.
        let inside = self.regions.range(..end).rev().take_while(|(_, r)| r.end > addr).map(|(s, _)| *s);
        for start in inside.collect::<Vec<_>>() {
            let Some(r) = self.regions.remove(&start) else { continue };
            if r.end > end {
                self.regions.insert(end, Region { offset: r.at(start, end), ..r.clone() });
            }
            if start < addr {
                self.regions.insert(start, Region { end: addr, ..r });
            }
        }
    }

    /// Larga todas as `Section`, com o que foi escrito nelas já anotado. Para quando o
    /// programa termina, ainda onde se pode esperar o disco.
    pub fn close_sections(&mut self) {
        for (start, end) in self.regions.iter().map(|(s, r)| (*s, r.end)).collect::<Vec<_>>() {
            self.release(start, end);
        }
    }

    /// Entrega o quadro de uma página prometida. Pode ceder a vez, se ela vier de um arquivo.
    fn fill(&mut self, v: u64) -> Result<(), PageFault> {
        self.tables.lazy(v).ok_or(PageFault::Denied)?;
        let Some((start, r)) = self.region(v) else {
            self.tables.fill(v, spare_frame().ok_or(PageFault::NoMemory)?, 0);
            return Ok(());
        };
        let at = r.at(start, v);
        if !r.private {
            let frame = r.view.page(at / PAGE)?;
            self.tables.fill(v, frame, SHARED);
            return Ok(());
        }
        // Cópia própria. Quem usa uma página de um arquivo costuma usar as seguintes.
        let mut data = alloc::vec![0; ((r.end - v) / PAGE).min(AHEAD) as usize * PAGE as usize];
        let n = r.view.read(at, &mut data).map_err(|_| PageFault::Disk)?;
        if n == 0 {
            return Err(PageFault::Denied);
        }
        for (i, part) in data[..n].chunks(PAGE as usize).enumerate() {
            let v = v + i as u64 * PAGE;
            if self.tables.lazy(v).is_none() {
                continue;
            }
            let Some(frame) = spare_frame() else {
                return if i == 0 { Err(PageFault::NoMemory) } else { Ok(()) };
            };
            // SAFETY: quadro inteiro e ainda só nosso.
            unsafe { phys_to_virt(frame).copy_from_nonoverlapping(part.as_ptr(), part.len()) };
            self.tables.fill(v, frame, 0);
        }
        Ok(())
    }

    /// Falha de página do programa em `addr`: `Ok` se ele pode tentar de novo.
    pub fn page_in(&mut self, addr: u64, write: bool, exec: bool) -> Result<(), PageFault> {
        let page = addr & !(PAGE - 1);
        if page >= USER_TOP {
            return Err(PageFault::Denied);
        }
        let lazy = self.tables.lazy(page);
        // Outra thread pode ter chegado antes.
        let bits = lazy.or_else(|| self.tables.lookup(page).map(|l| l.1)).ok_or(PageFault::Denied)?;
        if bits & USER == 0 || write && bits & WRITE == 0 || exec && bits & NO_EXEC != 0 {
            return Err(PageFault::Denied);
        }
        if lazy.is_some() { self.fill(page) } else { Ok(()) }
    }

    /// Só promete: cada quadro é entregue no primeiro uso. Pilhas de thread pedem megabytes e
    /// usam poucas páginas.
    fn promise(&mut self, addr: u64, end: u64, flags: u64) -> Result<(), MemError> {
        if self.tables.next_mapped(addr, end).is_some() {
            return Err(MemError::Overlap);
        }
        for v in (addr..end).step_by(PAGE as usize) {
            if self.tables.map_lazy(v, flags).is_err() {
                self.release(addr, v);
                return Err(MemError::OutOfMemory);
            }
        }
        Ok(())
    }

    /// Percorre `addr..addr+len` em trechos dentro de uma página, entregando o
    /// ponteiro do kernel para cada um. O acesso passa pela janela de RAM, nunca
    /// pelo endereço do programa, e só depois de conferir as permissões dele.
    fn access(
        &mut self,
        addr: u64,
        len: usize,
        need: u64,
        mut f: impl FnMut(*mut u8, usize, usize),
    ) -> Result<(), MemError> {
        let mut done = 0;
        while done < len {
            let v = addr.checked_add(done as u64).filter(|&v| v < USER_TOP).ok_or(MemError::BadAddress)?;
            if self.tables.lazy(v & !(PAGE - 1)).is_some() {
                self.fill(v & !(PAGE - 1))?;
            }
            let (phys, bits) = self.tables.lookup(v).ok_or(MemError::BadAddress)?;
            if bits & need != need {
                return Err(MemError::BadAddress);
            }
            if bits & SHARED != 0 && need & WRITE != 0 {
                self.tables.touch(v);
            }
            let n = (len - done).min((PAGE - v % PAGE) as usize);
            f(if bits & FOREIGN != 0 { gpu::window_ptr(phys) } else { phys_to_virt(phys) }, done, n);
            done += n;
        }
        Ok(())
    }
}

impl Memory for AddressSpace {
    fn map(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let flags = flags(prot)?;
        let end = check(addr, len)?;
        if len / PAGE + RESERVED_FRAMES > stats().free_frames as u64 {
            return Err(MemError::OutOfMemory);
        }
        self.promise(addr, end, flags)
    }

    fn reserve(&mut self, len: u64) -> Result<u64, MemError> {
        // Só desce, deixando uma página de guarda entre os blocos. São 47 bits de
        // endereços: um programa teria de pedir terabytes para esgotá-los.
        let len = base::layout::align_up(len.min(USER_TOP), PAGE);
        let at = self.next_map.checked_sub(len + PAGE).filter(|&a| a >= USER_MIN).ok_or(MemError::OutOfMemory)?;
        self.next_map = at;
        Ok(at)
    }

    fn is_free(&mut self, addr: u64, len: u64) -> bool {
        self.tables.next_mapped(addr, addr.saturating_add(len).min(USER_TOP)).is_none()
    }

    fn query(&mut self, addr: u64) -> Option<Prot> {
        let page = addr & !(PAGE - 1);
        if page >= USER_TOP {
            return None;
        }
        let bits = self.tables.lazy(page).or_else(|| self.tables.lookup(page).map(|l| l.1))?;
        let read = bits & USER != 0;
        Some(Prot { read, write: read && bits & WRITE != 0, exec: read && bits & NO_EXEC == 0 })
    }

    fn show(&mut self, addr: u64, len: u64, prot: Prot, m: Mapping) -> Result<(), MemError> {
        let flags = flags(prot)?;
        let end = check(addr, len)?;
        if prot.write && !m.private && !m.writable {
            return Err(MemError::ReadOnly);
        }
        if len == 0 || !m.offset.is_multiple_of(PAGE) || m.offset.checked_add(len).is_none() {
            return Err(MemError::BadAddress);
        }
        // Só as tabelas ocupam memória agora: uma para cada 512 páginas.
        if len / PAGE / 512 + RESERVED_FRAMES > stats().free_frames as u64 {
            return Err(MemError::OutOfMemory);
        }
        self.promise(addr, end, flags)?;
        let (offset, private, writable) = (m.offset, m.private, m.writable);
        self.regions.insert(addr, Region { end, view: m.view, offset, private, writable });
        Ok(())
    }

    fn flush(&mut self, addr: u64, len: u64) -> Result<(), FsError> {
        let end = addr.saturating_add(len).min(USER_TOP);
        let shared = |(s, r): (&u64, &Region)| (!r.private && r.writable && r.end > addr).then(|| (*s, r.clone()));
        let regions: Vec<_> = self.regions.range(..end).filter_map(shared).collect();
        let mut any = false;
        for (start, r) in &regions {
            let mut at = addr.max(*start);
            while let Some(v) = self.tables.next_mapped(at, end.min(r.end)) {
                at = v + PAGE;
                if self.tables.take_dirty(v) {
                    cpu::flush_page(v);
                    r.view.touched(r.at(*start, v) / PAGE);
                    any = true;
                }
            }
        }
        if any {
            // Escritas daqui em diante voltam a ligar a marca.
            cores::flush_others(self.root());
        }
        regions.iter().map(|(_, r)| r.view.flush()).fold(Ok(()), Result::and)
    }

    fn discard(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        let end = check(addr, len)?;
        self.clear(addr, end, true);
        Ok(())
    }

    fn shared(&mut self, addr: u64) -> Option<(u64, u64)> {
        let (start, r) = self.region(addr).filter(|(_, r)| !r.private)?;
        Some((r.view.id, r.at(start, addr)))
    }

    fn prepare(&mut self, addr: u64, len: u64) {
        let end = addr.saturating_add(len).min(USER_TOP);
        if self.regions.is_empty() || addr >= end {
            return;
        }
        for v in (addr & !(PAGE - 1)..end).step_by(PAGE as usize) {
            // Se falhar, quem usar a página recebe o erro, que não cede a vez.
            if self.tables.lazy(v).is_some() && self.fill(v).is_err() {
                return;
            }
        }
    }

    fn unmap(&mut self, addr: u64, len: u64) -> Result<(), MemError> {
        let end = check(addr, len)?;
        self.release(addr, end);
        Ok(())
    }

    fn protect(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError> {
        let flags = flags(prot)?;
        let end = check(addr, len)?;
        let mut v = addr;
        while v < end {
            if self.tables.next_mapped(v, v + PAGE).is_none() {
                return Err(MemError::BadAddress);
            }
            // O hospedeiro também escreve nas áreas da placa.
            if prot.exec && self.tables.lookup(v).is_some_and(|(_, bits)| bits & FOREIGN != 0) {
                return Err(MemError::WritableCode);
            }
            v += PAGE;
        }
        let fixed = |(_, r): (&u64, &Region)| r.end > addr && !r.private && !r.writable;
        if prot.write && self.regions.range(..end).any(fixed) {
            return Err(MemError::ReadOnly);
        }
        for v in (addr..end).step_by(PAGE as usize) {
            self.tables.protect(v, flags);
            cpu::flush_page(v);
        }
        cores::flush_others(self.root());
        Ok(())
    }

    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        let out = buf.as_mut_ptr();
        // SAFETY: `access` entrega trechos válidos da janela de RAM, e `done + n`
        // nunca passa do tamanho de `buf`.
        self.access(addr, buf.len(), USER, |p, done, n| unsafe { take(p, out.add(done), n) })
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        let src = data.as_ptr();
        // SAFETY: idem, com `data`.
        self.access(addr, data.len(), USER | WRITE, |p, done, n| unsafe { put(src.add(done), p, n) })
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        assert!(!cores::uses(self.root()), "espaço de endereços ainda em uso");
        self.close_sections();
        self.tables.clear_low_half(&mut free_frame);
        free_frame(self.root());
    }
}
