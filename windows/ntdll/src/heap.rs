//! Memória dinâmica do processo, sobre `base::heap`. Cada bloco leva um cabeçalho
//! de 16 bytes com tamanho e marca, que permite recusar ponteiros inválidos.

use crate::{NtAllocateVirtualMemory, status};
use apoio::Global;
use apoio::lock::Section;
use base::heap::Heap;
use core::alloc::Layout;
use core::ptr::null_mut;
use ntabi::{CURRENT_PROCESS, mem};

const HEADER: usize = 16;
const MAGIC: usize = 0x4655_5341_4f48_4541;
const GROWTH: usize = 1 << 20;
const ZERO: u32 = 8;

static HEAP: Global<Heap> = Global::new(Heap::new());
static LOCK: Section = Section::new();

fn layout(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(HEADER)?, 16).ok()
}

/// Cabeçalho de um bloco vivo, ou `None` se `p` não veio daqui.
unsafe fn header(p: *mut u8) -> Option<*mut [usize; 2]> {
    if p.is_null() || !p.addr().is_multiple_of(16) {
        return None;
    }
    // SAFETY: quem chama garante que `p` é legível; a marca confirma a origem.
    unsafe {
        let h = p.sub(HEADER).cast::<[usize; 2]>();
        ((*h)[1] == MAGIC).then_some(h)
    }
}

fn allocate(size: usize) -> *mut u8 {
    let Some(l) = layout(size) else { return null_mut() };
    let guard = LOCK.lock();
    // SAFETY: trava presa; a referência não sai daqui.
    let heap = unsafe { HEAP.get() };
    let block = heap.alloc(l).or_else(|| {
        let (mut base, mut len) = (0usize, l.size().checked_add(GROWTH)?.next_multiple_of(GROWTH));
        // SAFETY: variáveis locais válidas.
        let s = unsafe {
            let kind = mem::RESERVE | mem::COMMIT;
            NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut len, kind, mem::READWRITE)
        };
        if s != status::SUCCESS {
            return None;
        }
        // SAFETY: área nova, exclusiva e nunca devolvida.
        unsafe { heap.add(base as *mut u8, len) };
        heap.alloc(l)
    });
    drop(guard);
    let Some(block) = block else { return null_mut() };
    // SAFETY: o bloco tem espaço para o cabeçalho.
    unsafe {
        block.cast::<[usize; 2]>().write([size, MAGIC]);
        block.as_ptr().add(HEADER)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(_heap: usize, flags: u32, size: usize) -> *mut u8 {
    let p = allocate(size);
    if flags & ZERO != 0 && !p.is_null() {
        // SAFETY: bloco recém-criado com `size` bytes.
        unsafe { p.write_bytes(0, size) };
    }
    p
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlFreeHeap(_heap: usize, _flags: u32, p: *mut u8) -> u32 {
    if p.is_null() {
        return 1;
    }
    // SAFETY: `header` confirma a origem; apagar a marca barra a liberação dupla.
    let _guard = LOCK.lock();
    unsafe {
        let Some(h) = header(p) else { return 0 };
        let size = (*h)[0];
        (*h)[1] = 0;
        HEAP.get().dealloc(h.cast(), layout(size).unwrap());
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlSizeHeap(_heap: usize, _flags: u32, p: *mut u8) -> usize {
    // SAFETY: ver `header`.
    unsafe { header(p).map_or(usize::MAX, |h| (*h)[0]) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlReAllocateHeap(heap: usize, flags: u32, p: *mut u8, size: usize) -> *mut u8 {
    const IN_PLACE_ONLY: u32 = 0x10;
    // SAFETY: ver `header`; os dois blocos são distintos e têm os tamanhos usados.
    unsafe {
        let Some(h) = header(p) else { return null_mut() };
        let old = (*h)[0];
        // Mesmo tamanho real: basta atualizar o cabeçalho.
        if old.next_multiple_of(16) == size.next_multiple_of(16) && size > 0 && old > 0 {
            (*h)[0] = size;
            if flags & ZERO != 0 && size > old {
                p.add(old).write_bytes(0, size - old);
            }
            return p;
        }
        if flags & IN_PLACE_ONLY != 0 {
            return null_mut();
        }
        let new = RtlAllocateHeap(heap, flags, size);
        if !new.is_null() {
            new.copy_from_nonoverlapping(p, old.min(size));
            RtlFreeHeap(heap, 0, p);
        }
        new
    }
}
