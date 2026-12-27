//! Alocador de memória dinâmica: lista de blocos livres ordenada por endereço,
//! com junção de vizinhos. Simples e linear; suficiente para esta etapa.

use core::alloc::Layout;
use core::ptr::{self, NonNull};

const UNIT: usize = 16;

#[repr(C)]
struct Node {
    size: usize,
    next: *mut Node,
}
const _: () = assert!(size_of::<Node>() == UNIT);

pub struct Heap {
    head: *mut Node,
    free: usize,
    size: usize,
}

// SAFETY: os ponteiros se referem só à área entregue a `add`, exclusiva do Heap.
unsafe impl Send for Heap {}

fn units(layout: Layout) -> usize {
    layout.size().max(1).next_multiple_of(UNIT)
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    pub const fn new() -> Self {
        Self { head: ptr::null_mut(), free: 0, size: 0 }
    }

    /// # Safety
    /// `start..start+size` deve ser memória gravável, exclusiva e permanente.
    pub unsafe fn add(&mut self, start: *mut u8, size: usize) {
        assert!(start.addr().is_multiple_of(UNIT) && size.is_multiple_of(UNIT) && size > 0);
        self.size += size;
        // SAFETY: garantido por quem chama.
        unsafe { self.insert(start, size) }
    }

    pub fn alloc(&mut self, layout: Layout) -> Option<NonNull<u8>> {
        let size = units(layout);
        let align = layout.align().max(UNIT);
        let mut link: *mut *mut Node = &mut self.head;
        // SAFETY: a lista só contém nós válidos dentro da área do heap, e o
        // empréstimo mutável de `self` impede acesso concorrente.
        unsafe {
            while !(*link).is_null() {
                let node = *link;
                let (bsize, next) = ((*node).size, (*node).next);
                let front = node.cast::<u8>().align_offset(align);
                if let Some(back) = front.checked_add(size).and_then(|n| bsize.checked_sub(n)) {
                    let data = node.cast::<u8>().add(front);
                    let mut rest = next;
                    if back > 0 {
                        rest = data.add(size).cast::<Node>();
                        rest.write(Node { size: back, next });
                    }
                    if front > 0 {
                        node.write(Node { size: front, next: rest });
                    } else {
                        *link = rest;
                    }
                    self.free -= size;
                    return NonNull::new(data);
                }
                link = &raw mut (*node).next;
            }
        }
        None
    }

    /// # Safety
    /// `p` deve ter vindo de `alloc` com o mesmo `layout` e não ter sido liberado.
    pub unsafe fn dealloc(&mut self, p: *mut u8, layout: Layout) {
        // SAFETY: garantido por quem chama.
        unsafe { self.insert(p, units(layout)) }
    }

    unsafe fn insert(&mut self, p: *mut u8, mut size: usize) {
        self.free += size;
        let mut prev: *mut Node = ptr::null_mut();
        let mut next = self.head;
        // SAFETY: nós válidos (ver `alloc`); `p` pertence a esta área.
        unsafe {
            while !next.is_null() && next.cast::<u8>() < p {
                prev = next;
                next = (*next).next;
            }
            assert!(next.is_null() || p.add(size) <= next.cast(), "heap: liberação dupla");
            if !next.is_null() && p.add(size) == next.cast() {
                size += (*next).size;
                next = (*next).next;
            }
            if !prev.is_null() {
                let prev_end = prev.cast::<u8>().add((*prev).size);
                assert!(prev_end <= p, "heap: liberação dupla");
                if prev_end == p {
                    (*prev).size += size;
                    (*prev).next = next;
                    return;
                }
            }
            let node = p.cast::<Node>();
            node.write(Node { size, next });
            if prev.is_null() {
                self.head = node;
            } else {
                (*prev).next = node;
            }
        }
    }

    pub fn free_bytes(&self) -> usize {
        self.free
    }
    pub fn size(&self) -> usize {
        self.size
    }
    /// Quantos blocos livres separados existem (mede fragmentação).
    pub fn fragments(&self) -> usize {
        let (mut n, mut p) = (0, self.head);
        while !p.is_null() {
            n += 1;
            // SAFETY: nó válido (ver `alloc`).
            p = unsafe { (*p).next };
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(align(4096))]
    struct Area([u8; 65536]);

    #[test]
    fn random_use_keeps_blocks_intact() {
        let mut area = Box::new(Area([0; 65536]));
        let mut h = Heap::new();
        unsafe { h.add(area.0.as_mut_ptr(), 65536) };
        let mut seed = 12345u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut live: Vec<(*mut u8, Layout, u8)> = vec![];
        for i in 0..20_000u32 {
            if rnd(2) == 0 || live.is_empty() {
                let l = Layout::from_size_align(rnd(900) as usize, 1 << rnd(9)).unwrap();
                if let Some(p) = h.alloc(l) {
                    let p = p.as_ptr();
                    assert_eq!(p.addr() % l.align(), 0);
                    unsafe { p.write_bytes(i as u8, l.size()) };
                    live.push((p, l, i as u8));
                }
            } else {
                let (p, l, tag) = live.swap_remove(rnd(live.len() as u64) as usize);
                let s = unsafe { std::slice::from_raw_parts(p, l.size()) };
                assert!(s.iter().all(|&b| b == tag), "bloco sobrescrito");
                unsafe { h.dealloc(p, l) };
            }
        }
        for (p, l, _) in live {
            unsafe { h.dealloc(p, l) };
        }
        assert_eq!((h.free_bytes(), h.fragments()), (65536, 1));
    }

    #[test]
    fn too_big_is_none() {
        let mut area = Box::new(Area([0; 65536]));
        let mut h = Heap::new();
        unsafe { h.add(area.0.as_mut_ptr(), 65536) };
        assert!(h.alloc(Layout::from_size_align(65537, 1).unwrap()).is_none());
        assert!(h.alloc(Layout::from_size_align(isize::MAX as usize, 1).unwrap()).is_none());
        assert!(h.alloc(Layout::from_size_align(65536, 4096).unwrap()).is_some());
        assert!(h.alloc(Layout::from_size_align(1, 1).unwrap()).is_none());
    }
}
