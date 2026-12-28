//! Desenho em janelas: `VK_KHR_surface`, `VK_KHR_win32_surface` e `VK_KHR_swapchain`.
//!
//! O hospedeiro não conhece as janelas do Fusao. As imagens de uma janela são imagens comuns
//! dele; mostrar uma é copiá-la para memória visível e entregá-la ao sistema de janelas, que
//! copia os pontos para a tela. Quem pede espera a cópia, e por isso toda imagem já mostrada
//! está livre de novo.

use crate::calls::{ask, send};
use crate::device::{Device, Queue};
use crate::instance::give;
use crate::record::{self, CommandBuffer};
use crate::wait::{now_ns, vkWaitForFences};
use crate::{Sleep, commands, memory, result};
use alloc::boxed::Box;
use alloc::vec::Vec;
use ash::vk;
use core::ptr::{from_ref, null, null_mut};
use venus::table;

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetClientRect(window: usize, out: *mut [i32; 4]) -> i32;
    fn FusaoPresent(window: usize, w: i32, h: i32, pixels: *const u8, stride: i32) -> i32;
}

/// O sistema de janelas usa azul, verde, vermelho e um byte ignorado.
const FORMATS: [vk::SurfaceFormatKHR; 2] = [with(vk::Format::B8G8R8A8_UNORM), with(vk::Format::B8G8R8A8_SRGB)];
const fn with(format: vk::Format) -> vk::SurfaceFormatKHR {
    vk::SurfaceFormatKHR { format, color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR }
}
const MODES: [vk::PresentModeKHR; 3] =
    [vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE];
const MAX_IMAGES: u32 = 8;
const PIXEL: u64 = 4;
/// Intervalo entre imagens no modo que acompanha a tela: 60 por segundo.
const FRAME: u64 = 16_666_667;

type Res<T> = Result<T, i32>;

fn check(r: i32) -> Res<()> {
    if r == result::SUCCESS { Ok(()) } else { Err(r) }
}
fn code(r: Res<()>) -> i32 {
    r.err().unwrap_or(result::SUCCESS)
}
fn addr<T>(v: &T) -> u64 {
    from_ref(v) as u64
}

// ---- superfícies ----

/// O que está por trás de um `VkSurfaceKHR`.
struct Surface {
    window: usize,
}

impl Surface {
    /// Tamanho do conteúdo da janela, se ela ainda existe. Zero enquanto está minimizada.
    fn extent(&self) -> Option<vk::Extent2D> {
        let mut r = [0; 4];
        // SAFETY: variável local; a janela é conferida por quem responde.
        let found = unsafe { GetClientRect(self.window, &mut r) } != 0;
        found.then_some(vk::Extent2D { width: r[2].max(0) as u32, height: r[3].max(0) as u32 })
    }
}

unsafe fn surface<'a>(handle: u64) -> &'a Surface {
    // SAFETY: garantido por quem chama: superfície criada aqui e ainda não destruída.
    unsafe { &*(handle as *const Surface) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateWin32SurfaceKHR(
    _: u64,
    info: *const vk::Win32SurfaceCreateInfoKHR,
    _: u64,
    out: *mut u64,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(Box::into_raw(Box::new(Surface { window: (*info).hwnd as usize })) as u64) };
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySurfaceKHR(_: u64, handle: u64, _: u64) {
    if handle != 0 {
        // SAFETY: contrato do Vulkan: criada acima e fora de uso.
        drop(unsafe { Box::from_raw(handle as *mut Surface) });
    }
}

/// Toda fila que copia imagens serve.
unsafe fn presents(physical: u64, family: u32) -> bool {
    let mut n = 0u32;
    // SAFETY: contrato do Vulkan, e lista própria do tamanho pedido.
    unsafe {
        commands::vkGetPhysicalDeviceQueueFamilyProperties(physical, &raw mut n as u64, 0);
        let mut all = alloc::vec![vk::QueueFamilyProperties::default(); n as usize];
        commands::vkGetPhysicalDeviceQueueFamilyProperties(physical, &raw mut n as u64, all.as_mut_ptr() as u64);
        let copies = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER;
        all.get(family as usize).is_some_and(|f| f.queue_flags.intersects(copies))
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceWin32PresentationSupportKHR(physical: u64, family: u32) -> u32 {
    // SAFETY: contrato do Vulkan.
    unsafe { presents(physical, family) }.into()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceSupportKHR(
    physical: u64,
    family: u32,
    _: u64,
    out: *mut u32,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(presents(physical, family).into()) };
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceCapabilitiesKHR(
    _: u64,
    handle: u64,
    out: *mut vk::SurfaceCapabilitiesKHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let Some(extent) = surface(handle).extent() else { return result::SURFACE_LOST };
        out.write(vk::SurfaceCapabilitiesKHR {
            min_image_count: 2,
            max_image_count: MAX_IMAGES,
            current_extent: extent,
            min_image_extent: extent,
            max_image_extent: extent,
            max_image_array_layers: 1,
            supported_transforms: vk::SurfaceTransformFlagsKHR::IDENTITY,
            current_transform: vk::SurfaceTransformFlagsKHR::IDENTITY,
            supported_composite_alpha: vk::CompositeAlphaFlagsKHR::OPAQUE,
            supported_usage_flags: vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::STORAGE
                | vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::INPUT_ATTACHMENT,
        });
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceCapabilities2KHR(
    physical: u64,
    info: *const vk::PhysicalDeviceSurfaceInfo2KHR,
    out: *mut vk::SurfaceCapabilities2KHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let handle = core::mem::transmute::<vk::SurfaceKHR, u64>((*info).surface);
        vkGetPhysicalDeviceSurfaceCapabilitiesKHR(physical, handle, &raw mut (*out).surface_capabilities)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceFormatsKHR(
    _: u64,
    _: u64,
    count: *mut u32,
    out: *mut vk::SurfaceFormatKHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { give(&FORMATS, count, out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfaceFormats2KHR(
    _: u64,
    _: u64,
    count: *mut u32,
    out: *mut vk::SurfaceFormat2KHR,
) -> i32 {
    // SAFETY: contrato do Vulkan: há lugar para `*count` itens em `out`, já com tipo e extensões.
    unsafe {
        if out.is_null() {
            *count = FORMATS.len() as u32;
            return result::SUCCESS;
        }
        let n = FORMATS.len().min(*count as usize);
        FORMATS.iter().take(n).enumerate().for_each(|(i, f)| (*out.add(i)).surface_format = *f);
        *count = n as u32;
        if n < FORMATS.len() { result::INCOMPLETE } else { result::SUCCESS }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSurfacePresentModesKHR(
    _: u64,
    _: u64,
    count: *mut u32,
    out: *mut vk::PresentModeKHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { give(&MODES, count, out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDevicePresentRectanglesKHR(
    _: u64,
    handle: u64,
    count: *mut u32,
    out: *mut vk::Rect2D,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let Some(extent) = surface(handle).extent() else { return result::SURFACE_LOST };
        give(&[vk::Rect2D { offset: vk::Offset2D::default(), extent }], count, out)
    }
}

/// Cada placa está em um grupo só dela, e mostra as próprias imagens.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceGroupPresentCapabilitiesKHR(
    _: u64,
    out: *mut vk::DeviceGroupPresentCapabilitiesKHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        (*out).present_mask = [0; 32];
        (*out).present_mask[0] = 1;
        (*out).modes = vk::DeviceGroupPresentModeFlagsKHR::LOCAL;
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceGroupSurfacePresentModesKHR(
    _: u64,
    _: u64,
    out: *mut vk::DeviceGroupPresentModeFlagsKHR,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { out.write(vk::DeviceGroupPresentModeFlagsKHR::LOCAL) };
    result::SUCCESS
}

// ---- imagens de uma janela ----

struct Image {
    image: u64,
    memory: u64,
    /// O programa a pegou e ainda não a mostrou.
    taken: bool,
    /// Comandos que a copiam, um para cada família de filas que já a mostrou.
    copies: Vec<(u32, *mut CommandBuffer)>,
}

/// O que está por trás de um `VkSwapchainKHR`. O Vulkan proíbe usar um em duas threads ao
/// mesmo tempo.
struct Swapchain {
    device: *const Device,
    surface: Surface,
    extent: vk::Extent2D,
    images: Vec<Image>,
    /// Posição da imagem entregue por último.
    last: usize,
    /// Por família de filas.
    pools: Vec<(u32, u64)>,
    buffer: u64,
    buffer_memory: u64,
    pixels: *const u8,
    fence: u64,
    paced: bool,
    /// Hora em que a próxima imagem pode aparecer.
    due: u64,
}

unsafe fn swapchain<'a>(handle: u64) -> &'a mut Swapchain {
    // SAFETY: garantido por quem chama: criado aqui, em uso por uma só thread.
    unsafe { &mut *(handle as *mut Swapchain) }
}

/// Reserva memória com as propriedades `wanted`, de preferência também com `better`.
unsafe fn reserve(
    device: *const Device,
    needs: &vk::MemoryRequirements,
    wanted: vk::MemoryPropertyFlags,
    better: vk::MemoryPropertyFlags,
) -> Res<u64> {
    let mut out = 0u64;
    // SAFETY: garantido por quem chama; estruturas próprias.
    unsafe {
        let mut p = vk::PhysicalDeviceMemoryProperties::default();
        let raw = (&raw mut p).cast::<[u32; 130]>();
        crate::instance::vkGetPhysicalDeviceMemoryProperties((*device).physical as u64, raw);
        let types = &p.memory_types[..p.memory_type_count as usize];
        let find = |flags| {
            types
                .iter()
                .enumerate()
                .position(|(i, t)| needs.memory_type_bits >> i & 1 != 0 && t.property_flags.contains(flags))
        };
        let index = find(wanted | better).or_else(|| find(wanted)).ok_or(result::FEATURE_NOT_PRESENT)?;
        let info = vk::MemoryAllocateInfo::default().allocation_size(needs.size).memory_type_index(index as u32);
        check(memory::vkAllocateMemory(device as u64, from_ref(&info).cast(), 0, &mut out))?;
    }
    Ok(out)
}

impl Swapchain {
    unsafe fn new(device: *const Device, info: &vk::SwapchainCreateInfoKHR) -> Res<Box<Self>> {
        // SAFETY: contrato do Vulkan. Em caso de erro, `drop` desfaz o que já existe.
        unsafe {
            let window = surface(core::mem::transmute::<vk::SurfaceKHR, u64>(info.surface)).window;
            let mut s = Box::new(Self {
                device,
                surface: Surface { window },
                extent: info.image_extent,
                images: Vec::new(),
                last: 0,
                pools: Vec::new(),
                buffer: 0,
                buffer_memory: 0,
                pixels: null(),
                fence: 0,
                paced: matches!(info.present_mode, vk::PresentModeKHR::FIFO | vk::PresentModeKHR::FIFO_RELAXED),
                due: 0,
            });
            for _ in 0..info.min_image_count.clamp(2, MAX_IMAGES) {
                s.add_image(info)?;
            }
            s.last = s.images.len() - 1;
            s.open_buffer()?;
            let fence = vk::FenceCreateInfo::default();
            check(ask(&table::CREATE_FENCE, &[device as u64, addr(&fence), 0, &raw mut s.fence as u64]) as i32)?;
            Ok(s)
        }
    }

    unsafe fn add_image(&mut self, info: &vk::SwapchainCreateInfoKHR) -> Res<()> {
        let mut flags = vk::ImageCreateFlags::empty();
        if info.flags.contains(vk::SwapchainCreateFlagsKHR::MUTABLE_FORMAT) {
            flags = vk::ImageCreateFlags::MUTABLE_FORMAT | vk::ImageCreateFlags::EXTENDED_USAGE;
        }
        let new = vk::ImageCreateInfo {
            // A lista de formatos vale aqui também. As outras extensões não chegam ao hospedeiro.
            p_next: info.p_next,
            flags,
            image_type: vk::ImageType::TYPE_2D,
            format: info.image_format,
            extent: vk::Extent3D { width: self.extent.width, height: self.extent.height, depth: 1 },
            mip_levels: 1,
            array_layers: info.image_array_layers,
            samples: vk::SampleCountFlags::TYPE_1,
            usage: info.image_usage | vk::ImageUsageFlags::TRANSFER_SRC,
            sharing_mode: info.image_sharing_mode,
            queue_family_index_count: info.queue_family_index_count,
            p_queue_family_indices: info.p_queue_family_indices,
            ..Default::default()
        };
        let device = self.device as u64;
        let mut image = Image { image: 0, memory: 0, taken: false, copies: Vec::new() };
        // SAFETY: estruturas próprias, com os ponteiros que o programa deu.
        unsafe {
            check(ask(&table::CREATE_IMAGE, &[device, addr(&new), 0, &raw mut image.image as u64]) as i32)?;
            self.images.push(image);
            let image = self.images.last_mut().ok_or(result::DEVICE_LOST)?;
            let mut needs = vk::MemoryRequirements::default();
            ask(&table::GET_IMAGE_MEMORY_REQUIREMENTS, &[device, image.image, &raw mut needs as u64]);
            let local = vk::MemoryPropertyFlags::DEVICE_LOCAL;
            image.memory = reserve(self.device, &needs, vk::MemoryPropertyFlags::empty(), local)?;
            check(ask(&table::BIND_IMAGE_MEMORY, &[device, image.image, image.memory, 0]) as i32)
        }
    }

    unsafe fn open_buffer(&mut self) -> Res<()> {
        let device = self.device as u64;
        let size = u64::from(self.extent.width) * u64::from(self.extent.height) * PIXEL;
        let info = vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_DST);
        let mut needs = vk::MemoryRequirements::default();
        // SAFETY: estruturas próprias.
        unsafe {
            check(ask(&table::CREATE_BUFFER, &[device, addr(&info), 0, &raw mut self.buffer as u64]) as i32)?;
            ask(&table::GET_BUFFER_MEMORY_REQUIREMENTS, &[device, self.buffer, &raw mut needs as u64]);
            let visible = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            self.buffer_memory = reserve(self.device, &needs, visible, vk::MemoryPropertyFlags::HOST_CACHED)?;
            check(ask(&table::BIND_BUFFER_MEMORY, &[device, self.buffer, self.buffer_memory, 0]) as i32)?;
            let mut at = 0;
            check(memory::vkMapMemory(device, self.buffer_memory, 0, vk::WHOLE_SIZE, 0, &mut at))?;
            self.pixels = at as *const u8;
        }
        Ok(())
    }

    /// Comandos que copiam a imagem `index`, para uma fila desta família. São gravados uma
    /// vez só.
    unsafe fn copy(&mut self, index: usize, family: u32) -> Res<*mut CommandBuffer> {
        if let Some(&(_, c)) = self.images[index].copies.iter().find(|c| c.0 == family) {
            return Ok(c);
        }
        let device = self.device as u64;
        // SAFETY: estruturas próprias; a imagem está com o programa, que a entregou.
        unsafe {
            let pool = match self.pools.iter().find(|p| p.0 == family) {
                Some(p) => p.1,
                None => {
                    let info = vk::CommandPoolCreateInfo::default().queue_family_index(family);
                    let mut pool = 0u64;
                    check(ask(&table::CREATE_COMMAND_POOL, &[device, addr(&info), 0, &raw mut pool as u64]) as i32)?;
                    self.pools.push((family, pool));
                    pool
                }
            };
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(core::mem::transmute::<u64, vk::CommandPool>(pool))
                .command_buffer_count(1);
            let mut c = null_mut();
            check(record::vkAllocateCommandBuffers(device, from_ref(&info).cast(), &mut c))?;
            check(record::vkBeginCommandBuffer(c, from_ref(&vk::CommandBufferBeginInfo::default()).cast()))?;
            let range = vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                level_count: 1,
                layer_count: 1,
                ..Default::default()
            };
            let (all, copying) = (vk::PipelineStageFlags::ALL_COMMANDS, vk::PipelineStageFlags::TRANSFER);
            let image = self.images[index].image;
            let drawn = vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(core::mem::transmute::<u64, vk::Image>(image))
                .subresource_range(range);
            let c64 = c as u64;
            commands::vkCmdPipelineBarrier(c64, all.as_raw(), copying.as_raw(), 0, 0, 0, 0, 0, 1, addr(&drawn));
            let region = vk::BufferImageCopy {
                image_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    layer_count: 1,
                    ..Default::default()
                },
                image_extent: vk::Extent3D { width: self.extent.width, height: self.extent.height, depth: 1 },
                ..Default::default()
            };
            let layout = vk::ImageLayout::PRESENT_SRC_KHR.as_raw() as u32;
            commands::vkCmdCopyImageToBuffer(c64, image, layout, self.buffer, 1, addr(&region));
            let copied = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ);
            let host = vk::PipelineStageFlags::HOST;
            commands::vkCmdPipelineBarrier(c64, copying.as_raw(), host.as_raw(), 0, 1, addr(&copied), 0, 0, 0, 0);
            check(record::vkEndCommandBuffer(c))?;
            self.images[index].copies.push((family, c));
            Ok(c)
        }
    }

    /// A janela ainda existe e tem o tamanho destas imagens?
    fn fits(&self) -> Res<()> {
        match self.surface.extent() {
            None => Err(result::SURFACE_LOST),
            Some(e) if e != self.extent => Err(result::OUT_OF_DATE),
            Some(_) => Ok(()),
        }
    }

    /// Entrega ao sistema de janelas a imagem já copiada.
    fn show(&mut self) -> Res<()> {
        self.fits()?;
        if self.paced {
            let now = now_ns();
            if self.due > now {
                // SAFETY: chamada simples.
                unsafe { Sleep(((self.due - now) / 1_000_000) as u32) };
            }
            // Quem se atrasou recomeça a contagem, sem correr para compensar.
            self.due = self.due.max(now.saturating_sub(FRAME)) + FRAME;
        }
        let (w, h) = (self.extent.width as i32, self.extent.height as i32);
        // SAFETY: a área tem `w * h` pontos e fica no lugar durante a chamada. Uma janela que
        // sumiu ou se escondeu neste meio-tempo só não mostra a imagem.
        unsafe { FusaoPresent(self.surface.window, w, h, self.pixels, w) };
        Ok(())
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        let device = self.device as u64;
        // SAFETY: contrato do Vulkan: nada disto está em uso, e nulos são ignorados.
        unsafe {
            self.pools.iter().for_each(|p| record::vkDestroyCommandPool(device, p.1, 0));
            send(&table::DESTROY_FENCE, &[device, self.fence, 0]);
            for image in &self.images {
                send(&table::DESTROY_IMAGE, &[device, image.image, 0]);
                memory::vkFreeMemory(device, image.memory, 0);
            }
            send(&table::DESTROY_BUFFER, &[device, self.buffer, 0]);
            memory::vkFreeMemory(device, self.buffer_memory, 0);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSwapchainKHR(
    device: *const Device,
    info: *const vk::SwapchainCreateInfoKHR,
    _: u64,
    out: *mut u64,
) -> i32 {
    // SAFETY: contrato do Vulkan. A anterior, se houver, continua inteira até ser destruída.
    unsafe {
        out.write(0);
        match Swapchain::new(device, &*info) {
            Ok(s) => out.write(Box::into_raw(s) as u64),
            Err(e) => return e,
        }
    }
    result::SUCCESS
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySwapchainKHR(_: u64, handle: u64, _: u64) {
    if handle != 0 {
        // SAFETY: contrato do Vulkan: criado acima e fora de uso.
        drop(unsafe { Box::from_raw(handle as *mut Swapchain) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetSwapchainImagesKHR(_: u64, handle: u64, count: *mut u32, out: *mut u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let images: Vec<u64> = swapchain(handle).images.iter().map(|i| i.image).collect();
        give(&images, count, out)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAcquireNextImageKHR(
    device: *const Device,
    handle: u64,
    timeout: u64,
    semaphore: u64,
    fence: u64,
    out: *mut u32,
) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let s = swapchain(handle);
        if let Err(e) = s.fits() {
            return e;
        }
        let n = s.images.len();
        let Some(i) = (1..=n).map(|i| (s.last + i) % n).find(|&i| !s.images[i].taken) else {
            // Só outra thread poderia devolver uma, e o Vulkan proíbe duas ao mesmo tempo.
            return if timeout == 0 { result::NOT_READY } else { result::TIMEOUT };
        };
        // A imagem já está livre: os avisos são dados por um envio vazio.
        let semaphores = [core::mem::transmute::<u64, vk::Semaphore>(semaphore)];
        let mut info = vk::SubmitInfo::default();
        if semaphore != 0 {
            info = info.signal_semaphores(&semaphores);
        }
        let Some(queue) = (*device).queues.first() else { return result::DEVICE_LOST };
        let r = ask(&table::QUEUE_SUBMIT, &[from_ref(&**queue) as u64, 1, addr(&info), fence]) as i32;
        if r == result::SUCCESS {
            s.images[i].taken = true;
            s.last = i;
            out.write(i as u32);
        }
        r
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAcquireNextImage2KHR(
    device: *const Device,
    info: *const vk::AcquireNextImageInfoKHR,
    out: *mut u32,
) -> i32 {
    // SAFETY: contrato do Vulkan; os objetos são números de 64 bits.
    unsafe {
        let i = &*info;
        let semaphore = core::mem::transmute::<vk::Semaphore, u64>(i.semaphore);
        let fence = core::mem::transmute::<vk::Fence, u64>(i.fence);
        let handle = core::mem::transmute::<vk::SwapchainKHR, u64>(i.swapchain);
        vkAcquireNextImageKHR(device, handle, i.timeout, semaphore, fence, out)
    }
}

/// Copia todas as imagens de um pedido em um só envio e espera por elas.
unsafe fn copy_all(queue: *const Queue, info: &vk::PresentInfoKHR, chains: &[(u64, usize)]) -> Res<()> {
    // SAFETY: contrato do Vulkan.
    unsafe {
        let copies: Result<Vec<_>, _> = chains.iter().map(|&(s, i)| swapchain(s).copy(i, (*queue).family)).collect();
        // O envio consome os semáforos mesmo que as cópias não possam ser feitas.
        let failed = copies.as_ref().err().copied();
        let copies = copies.unwrap_or_default();
        let stages = alloc::vec![vk::PipelineStageFlags::ALL_COMMANDS; info.wait_semaphore_count as usize];
        let submit = vk::SubmitInfo {
            wait_semaphore_count: info.wait_semaphore_count,
            p_wait_semaphores: info.p_wait_semaphores,
            p_wait_dst_stage_mask: stages.as_ptr(),
            command_buffer_count: copies.len() as u32,
            p_command_buffers: copies.as_ptr().cast(),
            ..Default::default()
        };
        let Some(&(first, _)) = chains.first() else { return Ok(()) };
        let (device, fence) = ((*queue).device as u64, swapchain(first).fence);
        check(ask(&table::QUEUE_SUBMIT, &[queue as u64, 1, addr(&submit), fence]) as i32)?;
        check(vkWaitForFences(device, 1, &fence, 1, u64::MAX))?;
        send(&table::RESET_FENCES, &[device, 1, addr(&fence)]);
        failed.map_or(Ok(()), Err)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueuePresentKHR(queue: *const Queue, info: *const vk::PresentInfoKHR) -> i32 {
    // SAFETY: contrato do Vulkan: `swapchain_count` itens em cada lista.
    unsafe {
        let info = &*info;
        let chains: Vec<(u64, usize)> = (0..info.swapchain_count as usize)
            .map(|i| (*info.p_swapchains.cast::<u64>().add(i), *info.p_image_indices.add(i) as usize))
            .collect();
        let copied = copy_all(queue, info, &chains);
        let mut worst = result::SUCCESS;
        for (i, &(handle, index)) in chains.iter().enumerate() {
            let s = swapchain(handle);
            s.images[index].taken = false;
            let r = code(copied.and_then(|()| s.show()));
            if !info.p_results.is_null() {
                info.p_results.add(i).write(vk::Result::from_raw(r));
            }
            if worst == result::SUCCESS {
                worst = r;
            }
        }
        worst
    }
}
