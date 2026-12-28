//! Instância e placas.

use crate::calls::{Connection, Ids, ask, with};
use crate::{kernel, result};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ptr::null_mut;
use venus::codec::Names;
use venus::{Id, table};

/// O que está por trás de um objeto que o Vulkan representa por ponteiro.
#[repr(C)]
pub struct Object {
    pub id: u64,
}

impl Object {
    fn new() -> Box<Self> {
        Box::new(Self { id: Ids.fresh() })
    }
}

/// `VK_API_VERSION_1_4`, a versão que a tabela descreve.
const VERSION: u32 = venus::version(1, 4);
const MAX_DEVICES: usize = 8;

/// `VkExtensionProperties`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Extension {
    name: [u8; 256],
    version: u32,
}

impl Extension {
    fn named(name: &str, version: u32) -> Self {
        let mut e = Self { name: [0; 256], version };
        e.name[..name.len()].copy_from_slice(name.as_bytes());
        e
    }
    fn name(&self) -> &[u8] {
        self.name.split(|&b| b == 0).next().unwrap_or_default()
    }
}

/// Extensões da instância. As que não são de janelas já fazem parte do Vulkan 1.1.
const EXTENSIONS: [(&str, u32); 8] = [
    ("VK_KHR_device_group_creation", 1),
    ("VK_KHR_external_fence_capabilities", 1),
    ("VK_KHR_external_memory_capabilities", 1),
    ("VK_KHR_external_semaphore_capabilities", 1),
    ("VK_KHR_get_physical_device_properties2", 2),
    ("VK_KHR_get_surface_capabilities2", 1),
    ("VK_KHR_surface", 25),
    ("VK_KHR_win32_surface", 6),
];

/// Devolve uma lista como o Vulkan pede: só a quantidade, se `out` for nulo, ou os itens que
/// couberem.
pub unsafe fn give<T: Copy>(items: &[T], count: *mut u32, out: *mut T) -> i32 {
    // SAFETY: contrato do Vulkan: há lugar para `*count` itens em `out`.
    unsafe {
        if out.is_null() {
            *count = items.len() as u32;
            return result::SUCCESS;
        }
        let n = items.len().min(*count as usize);
        out.copy_from_nonoverlapping(items.as_ptr(), n);
        *count = n as u32;
        if n < items.len() { result::INCOMPLETE } else { result::SUCCESS }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceVersion(out: *mut u32) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { *out = VERSION };
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceExtensionProperties(
    layer: *const u8,
    count: *mut u32,
    out: *mut Extension,
) -> i32 {
    if !layer.is_null() {
        return result::LAYER_NOT_PRESENT;
    }
    // SAFETY: contrato do Vulkan.
    unsafe { give(&EXTENSIONS.map(|(n, v)| Extension::named(n, v)), count, out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateInstanceLayerProperties(count: *mut u32, _: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { *count = 0 };
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateDeviceLayerProperties(_: u64, count: *mut u32, _: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { *count = 0 };
    result::SUCCESS
}

#[repr(C)]
pub struct InstanceInfo {
    kind: u32,
    next: u64,
    flags: u32,
    application: u64,
    layer_count: u32,
    layers: u64,
    extension_count: u32,
    extensions: *const *const u8,
}

/// Abre a conversa com o hospedeiro e descobre as placas.
fn connect() -> Result<Connection, i32> {
    // Sem placa, sem permissão ou sem lugar: para o programa, não há Vulkan.
    let mut s = Connection::open(Object::new()).map_err(|_| result::INCOMPATIBLE_DRIVER)?;
    let instance = Id(s.instance.id);
    let started = (|| {
        s.expect_reply(0).ok()?;
        let c = venus::create_instance(instance, VERSION);
        let op = c.op();
        s.push(c, true);
        let r = venus::reply(s.receive().ok()?, op).and_then(venus::result).ok()?;
        if r != result::SUCCESS {
            return None;
        }

        let mut all: Vec<Box<Object>> = (0..MAX_DEVICES).map(|_| Object::new()).collect();
        let ids: Vec<Id> = all.iter().map(|o| Id(o.id)).collect();
        s.expect_reply(0).ok()?;
        let c = venus::enumerate_physical_devices(instance, &ids);
        let op = c.op();
        s.push(c, true);
        let (r, count) = venus::reply(s.receive().ok()?, op).and_then(venus::physical_devices).ok()?;
        all.truncate(count as usize);
        s.physical = all;
        (r >= 0).then_some(())
    })();
    if started.is_none() {
        drop(s);
        kernel::close();
        return Err(result::INCOMPATIBLE_DRIVER);
    }
    Ok(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateInstance(info: *const InstanceInfo, _: u64, out: *mut *mut Object) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        out.write(null_mut());
        let info = &*info;
        if info.layer_count != 0 {
            return result::LAYER_NOT_PRESENT;
        }
        for i in 0..info.extension_count as usize {
            let name = apoio::cstr(*info.extensions.add(i));
            if !EXTENSIONS.iter().any(|(n, _)| n.as_bytes() == name) {
                return result::EXTENSION_NOT_PRESENT;
            }
        }
        with(|s| {
            if s.is_none() {
                match connect() {
                    Ok(new) => *s = Some(new),
                    Err(e) => return e,
                }
            }
            if let Some(s) = s {
                s.instances += 1;
                out.write(&raw mut *s.instance);
            }
            result::SUCCESS
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyInstance(instance: *mut Object, _: u64) {
    if instance.is_null() {
        return;
    }
    with(|slot| {
        let Some(s) = slot else { return };
        s.instances -= 1;
        if s.instances == 0 {
            // Encerrar a conversa destrói tudo o que havia nela.
            *slot = None;
            kernel::close();
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumeratePhysicalDevices(_: u64, count: *mut u32, out: *mut *mut Object) -> i32 {
    let all = physical_devices();
    // SAFETY: contrato do Vulkan.
    unsafe { give(&all, count, out) }
}

fn physical_devices() -> Vec<*mut Object> {
    with(|s| s.iter_mut().flat_map(|s| s.physical.iter_mut().map(|p| &raw mut **p)).collect())
}

/// `VkPhysicalDeviceGroupProperties`.
#[repr(C)]
pub struct Group {
    kind: u32,
    next: u64,
    count: u32,
    devices: [*mut Object; 32],
    subset: u32,
}

/// Cada placa em um grupo só dela.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumeratePhysicalDeviceGroups(_: u64, count: *mut u32, out: *mut Group) -> i32 {
    let all = physical_devices();
    // SAFETY: contrato do Vulkan: há lugar para `*count` grupos em `out`.
    unsafe {
        if out.is_null() {
            *count = all.len() as u32;
            return result::SUCCESS;
        }
        let n = all.len().min(*count as usize);
        for (i, &p) in all.iter().take(n).enumerate() {
            let g = &mut *out.add(i);
            g.count = 1;
            g.devices = [null_mut(); 32];
            g.devices[0] = p;
            g.subset = 0;
        }
        *count = n as u32;
        if n < all.len() { result::INCOMPLETE } else { result::SUCCESS }
    }
}

/// Extensões do dispositivo feitas deste lado.
pub const LOCAL: [(&str, u32); 2] = [("VK_KHR_swapchain", 70), ("VK_KHR_swapchain_mutable_format", 1)];

/// As extensões que o protocolo transporta e as feitas aqui.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkEnumerateDeviceExtensionProperties(
    physical: u64,
    layer: *const u8,
    count: *mut u32,
    out: *mut Extension,
) -> i32 {
    if !layer.is_null() {
        return result::LAYER_NOT_PRESENT;
    }
    let c = &table::ENUMERATE_DEVICE_EXTENSION_PROPERTIES;
    let mut n = 0u32;
    // SAFETY: contrato do Vulkan, e listas próprias do tamanho pedido.
    unsafe {
        let r = ask(c, &[physical, 0, &raw mut n as u64, 0]) as i32;
        if r != result::SUCCESS {
            return r;
        }
        let mut all = alloc::vec![Extension::named("", 0); n as usize];
        let r = ask(c, &[physical, 0, &raw mut n as u64, all.as_mut_ptr() as u64]) as i32;
        if r != result::SUCCESS {
            return r;
        }
        all.truncate(n as usize);
        all.retain(|e| table::EXTENSIONS.iter().any(|n| n.as_bytes() == e.name()));
        all.extend(LOCAL.map(|(n, v)| Extension::named(n, v)));
        give(&all, count, out)
    }
}

const HOST_VISIBLE: u32 = 2;
const HOST_COHERENT: u32 = 4;
const HOST_CACHED: u32 = 8;

/// Toda memória do hospedeiro aparece aqui com cache e sempre coerente. Uma que não seja
/// coerente lá não pode ser oferecida como visível, porque não haveria como avisá-lo.
unsafe fn hide_incoherent(properties: *mut [u32; 130]) {
    // SAFETY: garantido por quem chama: um `VkPhysicalDeviceMemoryProperties`.
    let p = unsafe { &mut *properties };
    for i in 0..(p[0] as usize).min(32) {
        let flags = &mut p[1 + 2 * i];
        if *flags & HOST_VISIBLE != 0 && *flags & HOST_COHERENT == 0 {
            *flags &= !(HOST_VISIBLE | HOST_CACHED);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceMemoryProperties(physical: u64, out: *mut [u32; 130]) {
    // SAFETY: contrato do Vulkan.
    unsafe {
        ask(&table::GET_PHYSICAL_DEVICE_MEMORY_PROPERTIES, &[physical, out as u64]);
        hide_incoherent(out);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceMemoryProperties2(physical: u64, out: *mut u8) {
    // SAFETY: contrato do Vulkan; as propriedades vêm depois do tipo e das extensões.
    unsafe {
        ask(&table::GET_PHYSICAL_DEVICE_MEMORY_PROPERTIES2, &[physical, out as u64]);
        hide_incoherent(out.add(16).cast());
    }
}

/// Início de toda estrutura que aceita extensões.
#[repr(C)]
struct Head {
    kind: u32,
    next: *mut Head,
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFeatures2(physical: u64, out: *mut u8) {
    /// Estrutura, e posição nela de `hostImageCopy`. A cópia entre imagens e a memória do
    /// processo, sem a placa, ainda não passa pelo protocolo.
    const HOST_IMAGE_COPY: [(u32, usize); 2] = [(55, 92), (1_000_270_000, 16)];
    // SAFETY: contrato do Vulkan.
    unsafe {
        ask(&table::GET_PHYSICAL_DEVICE_FEATURES2, &[physical, out as u64]);
        let mut p: *mut Head = out.cast();
        while !p.is_null() {
            for (kind, at) in HOST_IMAGE_COPY {
                if (*p).kind == kind {
                    p.byte_add(at).cast::<u32>().write(0);
                }
            }
            p = (*p).next;
        }
    }
}
