//! Criação de pipelines gráficos. O Vulkan manda ignorar partes da descrição conforme o
//! resto dela, e o programa pode deixar ali um ponteiro sem sentido: aqui ele vira nulo.

use crate::calls::ask;
use alloc::vec::Vec;
use venus::table;

/// `VkGraphicsPipelineCreateInfo`.
#[repr(C)]
pub struct Info {
    kind: u32,
    next: u64,
    flags: u32,
    stage_count: u32,
    stages: *const Stage,
    vertex_input: u64,
    assembly: u64,
    tessellation: u64,
    viewport: *const Viewport,
    rasterization: *const Rasterization,
    multisample: u64,
    depth: u64,
    blend: u64,
    dynamic: *const Dynamic,
    layout: u64,
    render_pass: u64,
    subpass: u32,
    base: u64,
    base_index: i32,
}

/// `VkPipelineShaderStageCreateInfo`.
#[repr(C)]
struct Stage {
    kind: u32,
    next: u64,
    flags: u32,
    stage: u32,
    rest: [u64; 3],
}

#[repr(C)]
struct Viewport {
    kind: u32,
    next: u64,
    flags: u32,
    viewport_count: u32,
    viewports: u64,
    scissor_count: u32,
    scissors: u64,
}

#[repr(C)]
struct Rasterization {
    kind: u32,
    next: u64,
    flags: u32,
    depth_clamp: u32,
    discard: u32,
}

#[repr(C)]
struct Dynamic {
    kind: u32,
    next: u64,
    flags: u32,
    count: u32,
    states: *const u32,
}

// Partes que o programa define só na hora de desenhar.
const VIEWPORT: u32 = 0;
const SCISSOR: u32 = 1;
const VIEWPORT_WITH_COUNT: u32 = 1_000_267_003;
const SCISSOR_WITH_COUNT: u32 = 1_000_267_004;
const DISCARD: u32 = 1_000_377_001;
const VERTEX_INPUT: u32 = 1_000_352_000;

/// `VK_PIPELINE_CREATE_LIBRARY_BIT_KHR`: só parte da descrição, sem o contexto do resto.
const LIBRARY: u32 = 0x800;
const TESSELLATION: u32 = 2 | 4;
const MESH: u32 = 0x80;

/// Zera em `info` o que não vale. `viewport` guarda a cópia para a qual ele passa a apontar.
unsafe fn clean(info: &mut Info, viewport: &mut Viewport) {
    // SAFETY: garantido por quem chama, para os ponteiros que valem.
    unsafe {
        let dynamic = |wanted: &[u32]| {
            info.dynamic.as_ref().is_some_and(|d| (0..d.count as usize).any(|i| wanted.contains(&*d.states.add(i))))
        };
        let stages = (0..info.stage_count as usize).fold(0, |bits, i| bits | (*info.stages.add(i)).stage);
        let discard = info.rasterization.as_ref().is_some_and(|r| r.discard != 0) && !dynamic(&[DISCARD]);
        let (any_viewport, any_scissor) =
            (dynamic(&[VIEWPORT, VIEWPORT_WITH_COUNT]), dynamic(&[SCISSOR, SCISSOR_WITH_COUNT]));
        if stages & MESH != 0 || dynamic(&[VERTEX_INPUT]) {
            info.vertex_input = 0;
        }
        if stages & TESSELLATION == 0 {
            info.tessellation = 0;
        }
        if discard {
            (info.multisample, info.depth, info.blend) = (0, 0, 0);
            info.viewport = core::ptr::null();
        } else if !info.viewport.is_null() {
            *viewport = info.viewport.read();
            if any_viewport {
                viewport.viewports = 0;
            }
            if any_scissor {
                viewport.scissors = 0;
            }
            info.viewport = viewport;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateGraphicsPipelines(
    device: u64,
    cache: u64,
    count: u32,
    infos: *const Info,
    _: u64,
    out: u64,
) -> i32 {
    // SAFETY: contrato do Vulkan: `count` descrições.
    unsafe {
        let read = |i| (infos.add(i).read(), core::mem::zeroed());
        let mut all: Vec<(Info, Viewport)> = (0..count as usize).map(read).collect();
        for (info, viewport) in all.iter_mut().filter(|(i, _)| i.flags & LIBRARY == 0) {
            clean(info, viewport);
        }
        // Em sequência, como o Vulkan espera. As cópias em `all` continuam no lugar.
        let infos: Vec<Info> = all.iter().map(|(i, _)| core::ptr::from_ref(i).read()).collect();
        ask(&table::CREATE_GRAPHICS_PIPELINES, &[device, cache, count.into(), infos.as_ptr() as u64, 0, out]) as i32
    }
}
