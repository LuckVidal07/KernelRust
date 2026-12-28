//! Memória do kernel: quadros físicos, tabelas de páginas e heap.

pub mod space;
pub mod stack;

use crate::arch::cpu;
use crate::sync::Lock;
use base::bootinfo::BootInfo;
use base::frames::Frames;
use base::heap::Heap;
use base::layout::{DEVICES, HEAP, HEAP_MAX, PAGE, PAGE_2M, PHYS_MAP, align_up};
use base::paging::{MapError, Mapper, NO_EXEC, PRESENT, Phys, Table, UNCACHED, WRITE};
use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicU64, Ordering};

/// Tamanho inicial do heap e menor aumento quando ele enche.
const HEAP_SIZE: u64 = 8 * 1024 * 1024;
const HEAP_STEP: u64 = 1024 * 1024;

/// Tabela de nível 4 do próprio kernel, sem nenhum programa.
static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);

pub fn kernel_root() -> u64 {
    KERNEL_ROOT.load(Ordering::Relaxed)
}

static FRAMES: Lock<Option<Frames<'static>>> = Lock::new(None);
/// Protege as tabelas de páginas do kernel.
static TABLES: Lock<()> = Lock::new(());

struct KernelHeap(Lock<Heap>);

#[global_allocator]
static HEAP_ALLOC: KernelHeap = KernelHeap(Lock::new(Heap::new()));

// SAFETY: `Heap` devolve blocos exclusivos, alinhados e do tamanho pedido.
unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if let Some(p) = self.0.lock().alloc(layout) {
            return p.as_ptr();
        }
        // Folga para o alinhamento, que o início da área nova pode não ter.
        let wanted = layout.size().saturating_add(layout.align()) as u64;
        if !grow_heap(wanted) {
            return core::ptr::null_mut();
        }
        self.0.lock().alloc(layout).map_or(core::ptr::null_mut(), |p| p.as_ptr())
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        // SAFETY: contrato de GlobalAlloc.
        unsafe { self.0.lock().dealloc(p, layout) }
    }
}

pub fn phys_to_virt(phys: u64) -> *mut u8 {
    (PHYS_MAP + phys) as *mut u8
}

pub fn alloc_frame() -> Option<u64> {
    let f = FRAMES.lock().as_mut()?.alloc()?;
    // Zerado sempre, para que dados antigos nunca vazem para outro dono.
    // SAFETY: quadro recém-alocado, visível pela janela de RAM.
    unsafe { phys_to_virt(f).write_bytes(0, PAGE as usize) };
    Some(f)
}

/// Quadros que os programas nunca podem tomar, para o kernel seguir funcionando.
const RESERVED_FRAMES: u64 = 1024;

/// Quadro para um programa. `None` quando restam poucos.
pub fn spare_frame() -> Option<u64> {
    if (stats().free_frames as u64) < RESERVED_FRAMES { None } else { alloc_frame() }
}

pub fn free_frame(phys: u64) {
    FRAMES.lock().as_mut().expect("memória não iniciada").free(phys);
}

#[derive(Clone, Copy)]
pub struct Window;
impl Phys for Window {
    fn alloc_table(&mut self) -> Option<u64> {
        alloc_frame()
    }
    fn table(&self, phys: u64) -> *mut Table {
        phys_to_virt(phys).cast()
    }
}

fn with_tables<R>(f: impl FnOnce(&mut Mapper<Window>) -> R) -> R {
    let _guard = TABLES.lock();
    // SAFETY: CR3 aponta para a tabela ativa, e a trava dá exclusividade.
    f(&mut unsafe { Mapper::new(cpu::page_table_root(), Window) })
}

/// Mapeia um quadro como dados do kernel (sem execução).
pub fn map_page(virt: u64, phys: u64) -> Result<(), MapError> {
    let result = with_tables(|m| m.map(virt, phys, PAGE, WRITE | NO_EXEC, false));
    // Se o endereço já teve outro dono, que outro núcleo desfez, este ainda pode lembrar dele.
    cpu::flush_page(virt);
    result
}

/// Mapeia registradores de um dispositivo e devolve o endereço virtual.
pub fn map_device(phys: u64, len: u64) -> Option<u64> {
    map_outside(phys, len, UNCACHED, false)
}

/// Mapeia memória comum que um dispositivo oferece, com cache.
pub fn map_shared(phys: u64, len: u64) -> Option<u64> {
    map_outside(phys, len, 0, true)
}

fn map_outside(phys: u64, len: u64, cache: u64, huge: bool) -> Option<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(DEVICES);
    let (start, end) = (phys & !(PAGE - 1), align_up(phys.checked_add(len)?, PAGE));
    // Cada área começa em um múltiplo de 2 MiB, para que páginas desse tamanho sirvam.
    let virt = NEXT.fetch_add(align_up(end - start, PAGE_2M), Ordering::Relaxed);
    with_tables(|m| m.map(virt, start, end - start, WRITE | NO_EXEC | cache, huge)).ok()?;
    Some(virt + (phys - start))
}

/// Aumenta o heap em pelo menos `min` bytes. A memória não volta ao sistema, mas é
/// reutilizada pelo próprio heap.
fn grow_heap(min: u64) -> bool {
    static END: AtomicU64 = AtomicU64::new(HEAP + HEAP_SIZE);
    if min > HEAP_MAX {
        return false;
    }
    let len = align_up(min, HEAP_STEP);
    // Deixa metade da memória que resta para os programas.
    if len / PAGE > stats().free_frames as u64 / 2 {
        return false;
    }
    let start = END.fetch_add(len, Ordering::Relaxed);
    if start + len > HEAP + HEAP_MAX {
        return false;
    }
    for at in (start..start + len).step_by(PAGE as usize) {
        let Some(f) = alloc_frame() else { return false };
        if map_page(at, f).is_err() {
            free_frame(f);
            return false;
        }
    }
    // SAFETY: área recém-mapeada, usada só pelo heap.
    unsafe { HEAP_ALLOC.0.lock().add(start as *mut u8, len as usize) };
    true
}

/// Os outros núcleos não ficam sabendo: ver `cores::flush_others`.
pub fn unmap_page(virt: u64) -> Option<u64> {
    let phys = with_tables(|m| m.unmap(virt));
    cpu::flush_page(virt);
    phys
}

/// Endereço físico e bits de permissão de um endereço virtual.
pub fn lookup(virt: u64) -> Option<(u64, u64)> {
    with_tables(|m| m.lookup(virt))
}

pub fn init(info: &BootInfo) {
    let top = info.regions().iter().map(|r| r.end).max().expect("nenhuma memória livre");
    let words = Frames::words_for(top);
    let bytes = (words as u64 * 8).next_multiple_of(PAGE);
    let home = info.regions().iter().find(|r| r.end - r.start >= bytes).expect("sem espaço para o mapa de quadros");
    // SAFETY: trecho livre segundo o firmware, retirado do alocador logo abaixo.
    let bits = unsafe { core::slice::from_raw_parts_mut(phys_to_virt(home.start).cast::<u64>(), words) };
    let mut frames = Frames::new(bits);
    for r in info.regions() {
        let start = if r.start == home.start { r.start + bytes } else { r.start };
        frames.release(start, r.end);
    }
    *FRAMES.lock() = Some(frames);

    with_tables(|m| {
        // SAFETY: a metade baixa só continha o carregador, que já terminou.
        let top = unsafe { &mut *m.phys.table(m.root) };
        top[..256].fill(0);
        // Cria já todas as tabelas de nível 3 do kernel. Cada processo copia estas
        // 256 entradas, e assim mapeamentos feitos depois valem em todos.
        for e in top[256..].iter_mut().filter(|e| **e == 0) {
            *e = alloc_frame().expect("memória para as tabelas") | PRESENT | WRITE;
        }
        KERNEL_ROOT.store(m.root, Ordering::Relaxed);
    });
    cpu::flush_all();

    for off in (0..HEAP_SIZE).step_by(PAGE as usize) {
        let f = alloc_frame().expect("memória insuficiente para o heap");
        map_page(HEAP + off, f).expect("mapear heap");
    }
    // SAFETY: área recém-mapeada, usada só pelo heap.
    unsafe { HEAP_ALLOC.0.lock().add(HEAP as *mut u8, HEAP_SIZE as usize) };
}

pub struct Stats {
    pub free_frames: usize,
    pub usable_frames: usize,
    pub heap_free: usize,
    pub heap_size: usize,
}

pub fn stats() -> Stats {
    let (free_frames, usable_frames) = FRAMES.lock().as_ref().map_or((0, 0), |f| (f.free_count(), f.usable_count()));
    let heap = HEAP_ALLOC.0.lock();
    Stats { free_frames, usable_frames, heap_free: heap.free_bytes(), heap_size: heap.size() }
}
