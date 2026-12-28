//! O que cada desenho usa: amostradores, vistas de imagens e modelos de descritores.

use crate::calls::{ask, known, send};
use crate::record::record;
use crate::result;
use alloc::boxed::Box;
use alloc::vec::Vec;
use venus::codec::Command;
use venus::table;

// O Vulkan deixa lixo no lugar de um amostrador ou de uma vista que o descritor não usa, e o
// hospedeiro encerra a conversa diante de um identificador que não conhece. Por isso é
// preciso saber quais existem.

unsafe fn create(c: &Command, args: [u64; 4]) -> i32 {
    // SAFETY: garantido por quem chama; o último argumento recebe o identificador.
    unsafe {
        let r = ask(c, &args) as i32;
        if r == result::SUCCESS {
            let id = *(args[3] as *const u64);
            known(|k| k.insert(id));
        }
        r
    }
}

unsafe fn destroy(c: &Command, device: u64, id: u64) {
    known(|k| k.remove(&id));
    // SAFETY: garantido por quem chama.
    unsafe { send(c, &[device, id, 0]) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSampler(device: u64, info: u64, _: u64, out: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { create(&table::CREATE_SAMPLER, [device, info, 0, out]) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySampler(device: u64, sampler: u64, _: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { destroy(&table::DESTROY_SAMPLER, device, sampler) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateImageView(device: u64, info: u64, _: u64, out: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { create(&table::CREATE_IMAGE_VIEW, [device, info, 0, out]) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyImageView(device: u64, view: u64, _: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { destroy(&table::DESTROY_IMAGE_VIEW, device, view) }
}

/// `VkDescriptorUpdateTemplateEntry`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Entry {
    binding: u32,
    element: u32,
    count: u32,
    kind: u32,
    offset: usize,
    stride: usize,
}

#[repr(C)]
pub struct TemplateInfo {
    kind: u32,
    next: u64,
    flags: u32,
    count: u32,
    entries: *const Entry,
    purpose: u32,
    set_layout: u64,
    bind_point: u32,
    layout: u64,
    set: u32,
}

/// Um modelo diz onde, na memória do programa, está cada descritor. O hospedeiro não a
/// enxerga, então o modelo fica aqui e cada uso vira uma atualização comum.
pub struct Template {
    entries: Vec<Entry>,
    bind_point: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDescriptorUpdateTemplate(
    _: u64,
    info: *const TemplateInfo,
    _: u64,
    out: *mut *mut Template,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let info = &*info;
        let entries = core::slice::from_raw_parts(info.entries, info.count as usize).to_vec();
        out.write(Box::into_raw(Box::new(Template { entries, bind_point: info.bind_point })));
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDescriptorUpdateTemplate(_: u64, template: *mut Template, _: u64) {
    if !template.is_null() {
        // SAFETY: contrato do Vulkan: criado acima e fora de uso.
        drop(unsafe { Box::from_raw(template) });
    }
}

/// `VkWriteDescriptorSet`.
#[derive(Default)]
#[repr(C)]
struct Write {
    kind: u32,
    next: u64,
    set: u64,
    binding: u32,
    element: u32,
    count: u32,
    descriptor: u32,
    /// Listas de imagens, de buffers e de vistas de buffers.
    lists: [u64; 3],
}

/// `VkWriteDescriptorSetInlineUniformBlock`.
#[repr(C)]
struct Inline {
    kind: u32,
    next: u64,
    size: u32,
    data: *const u8,
}

const INLINE_UNIFORM: u32 = 1_000_138_000;

impl Template {
    /// Chama `f` com as atualizações que o modelo descreve.
    unsafe fn apply(&self, set: u64, data: *const u8, f: impl FnOnce(&[Write])) {
        // Os dados copiados precisam ficar no lugar até o fim: cada lista é reservada à parte.
        let mut copies: Vec<Vec<u64>> = Vec::new();
        let mut inline: Vec<Box<Inline>> = Vec::new();
        let mut writes = Vec::new();
        for e in &self.entries {
            let mut w = Write {
                kind: 35,
                set,
                binding: e.binding,
                element: e.element,
                count: e.count,
                descriptor: e.kind,
                ..Default::default()
            };
            // SAFETY: contrato do Vulkan: os dados estão onde o modelo diz.
            unsafe {
                if e.kind == INLINE_UNIFORM {
                    let block = Inline { kind: 1_000_138_002, next: 0, size: e.count, data: data.add(e.offset) };
                    let block = Box::new(block);
                    w.next = &raw const *block as u64;
                    inline.push(block);
                } else {
                    // Imagens e buffers têm três palavras; uma vista de buffer, só uma.
                    let (list, words) = match e.kind {
                        4 | 5 => (2, 1),
                        6..=9 => (1, 3),
                        _ => (0, 3),
                    };
                    let mut copy = Vec::with_capacity(e.count as usize * words);
                    for i in 0..e.count as usize {
                        let p: *const u64 = data.add(e.offset + i * e.stride).cast();
                        (0..words).for_each(|j| copy.push(p.add(j).read_unaligned()));
                    }
                    w.lists[list] = copy.as_ptr() as u64;
                    copies.push(copy);
                }
            }
            writes.push(w);
        }
        f(&writes);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUpdateDescriptorSetWithTemplate(
    device: u64,
    set: u64,
    template: *const Template,
    data: *const u8,
) {
    // SAFETY: contrato do Vulkan.
    unsafe {
        (*template).apply(set, data, |w| {
            send(&table::UPDATE_DESCRIPTOR_SETS, &[device, w.len() as u64, w.as_ptr() as u64, 0, 0]);
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushDescriptorSetWithTemplate(
    commands: u64,
    template: *const Template,
    layout: u64,
    set: u32,
    data: *const u8,
) {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let point = (*template).bind_point;
        (*template).apply(0, data, |w| {
            let args = [commands, point.into(), layout, set.into(), w.len() as u64, w.as_ptr() as u64];
            record(&table::CMD_PUSH_DESCRIPTOR_SET, &args);
        });
    }
}

#[repr(C)]
pub struct PushInfo {
    kind: u32,
    next: u64,
    template: *const Template,
    layout: u64,
    set: u32,
    data: *const u8,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushDescriptorSetWithTemplate2(commands: u64, info: *const PushInfo) {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let i = &*info;
        vkCmdPushDescriptorSetWithTemplate(commands, i.template, i.layout, i.set, i.data);
    }
}
