//! O triângulo girando em uma janela, com `VK_KHR_swapchain`.

use super::*;

type Proc = extern "system" fn(usize, u32, usize, isize) -> isize;

#[repr(C)]
struct Class {
    style: u32,
    proc: Proc,
    extra: [i32; 2],
    instance: usize,
    icon: usize,
    cursor: usize,
    background: usize,
    menu: usize,
    name: *const u8,
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegisterClassA(c: *const Class) -> u16;
    fn CreateWindowExA(
        ex: u32,
        class: *const u8,
        title: *const u8,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: usize,
        menu: usize,
        instance: usize,
        param: usize,
    ) -> usize;
    fn DefWindowProcA(h: usize, m: u32, w: usize, l: isize) -> isize;
    fn PeekMessageA(m: *mut [u64; 6], h: usize, min: u32, max: u32, remove: u32) -> i32;
    fn WaitMessage() -> i32;
    fn DispatchMessageA(m: *const [u64; 6]) -> isize;
    fn PostQuitMessage(code: i32);
}

const DESTROY: u32 = 2;
const QUIT: u32 = 0x12;

extern "system" fn responder(h: usize, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: chamadas comuns da API.
    unsafe {
        if m == DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcA(h, m, w, l)
    }
}

/// Lê todas as mensagens. Falso quando a janela foi fechada.
fn atender() -> bool {
    let mut m = [0; 6];
    // SAFETY: variável local, do tamanho de `MSG`.
    unsafe {
        while PeekMessageA(&mut m, 0, 0, 0, 1) != 0 {
            if m[1] as u32 == QUIT {
                return false;
            }
            DispatchMessageA(&m);
        }
    }
    true
}

/// O que é refeito quando a janela muda de tamanho.
struct Tela {
    imagens: vk::SwapchainKHR,
    tamanho: vk::Extent2D,
    alvos: Vec<(vk::Image, vk::ImageView)>,
}

struct Janela<'a> {
    p: &'a Placa,
    superficie: vk::SurfaceKHR,
    superficies: khr::surface::Instance,
    trocas: khr::swapchain::Device,
    desenho: (vk::PipelineLayout, vk::Pipeline),
    /// Imagem pronta para receber o desenho, e desenho pronto para aparecer.
    livre: vk::Semaphore,
    pronto: vk::Semaphore,
}

impl Janela<'_> {
    /// Nada, enquanto a janela não tem área.
    fn tela(&self, antiga: Option<Tela>) -> Res<Option<Tela>> {
        let d = &self.p.d;
        // SAFETY: ver `Placa::abrir`.
        unsafe {
            let pode = self.superficies.get_physical_device_surface_capabilities(self.p.fisica, self.superficie)?;
            let tamanho = pode.current_extent;
            let anterior = antiga.as_ref().map_or(vk::SwapchainKHR::null(), |a| a.imagens);
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(self.superficie)
                .min_image_count(3)
                .image_format(FORMATO)
                .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .image_extent(tamanho)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .pre_transform(pode.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(vk::PresentModeKHR::FIFO)
                .clipped(true)
                .old_swapchain(anterior);
            let nova = if tamanho.width * tamanho.height == 0 {
                None
            } else {
                let imagens = self.trocas.create_swapchain(&info, None)?;
                let mut alvos = Vec::new();
                for imagem in self.trocas.get_swapchain_images(imagens)? {
                    let info = vk::ImageViewCreateInfo::default()
                        .image(imagem)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(FORMATO)
                        .subresource_range(COR);
                    alvos.push((imagem, d.create_image_view(&info, None)?));
                }
                Some(Tela { imagens, tamanho, alvos })
            };
            if let Some(a) = antiga {
                self.soltar(a)?;
            }
            Ok(nova)
        }
    }

    fn soltar(&self, t: Tela) -> Res {
        // SAFETY: fora de uso depois da espera.
        unsafe {
            self.p.d.device_wait_idle()?;
            t.alvos.iter().for_each(|a| self.p.d.destroy_image_view(a.1, None));
            self.trocas.destroy_swapchain(t.imagens, None);
        }
        Ok(())
    }

    /// Desenha e mostra um quadro. Falso se a janela mudou de tamanho.
    fn quadro(&self, t: &Tela, angulo: f32) -> Res<bool> {
        let d = &self.p.d;
        let c = self.p.c;
        // SAFETY: ver `Placa::abrir`.
        let r = unsafe {
            let i = match self.trocas.acquire_next_image(t.imagens, ESPERA, self.livre, vk::Fence::null()) {
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(false),
                r => r?.0,
            };
            let uma_vez = vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT;
            d.begin_command_buffer(c, &vk::CommandBufferBeginInfo::default().flags(uma_vez))?;
            let alvo = t.alvos[i as usize];
            pintar(d, c, alvo, self.desenho, t.tamanho, angulo);
            mudar(d, c, alvo.0, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR);
            d.end_command_buffer(c)?;
            let (comandos, livre, pronto) = ([c], [self.livre], [self.pronto]);
            let info = vk::SubmitInfo::default()
                .command_buffers(&comandos)
                .wait_semaphores(&livre)
                .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS])
                .signal_semaphores(&pronto);
            d.queue_submit(self.p.fila, &[info], self.p.pronto)?;
            let (telas, indices) = ([t.imagens], [i]);
            let info =
                vk::PresentInfoKHR::default().wait_semaphores(&pronto).swapchains(&telas).image_indices(&indices);
            let r = self.trocas.queue_present(self.p.fila, &info);
            d.wait_for_fences(&[self.p.pronto], true, ESPERA)?;
            d.reset_fences(&[self.p.pronto])?;
            r
        };
        match r {
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(false),
            r => r.map(|_| true),
        }
    }

    fn girar(&self) -> Res {
        let mut tela = None;
        let mut quadros = 0u32;
        while atender() {
            let Some(t) = &tela else {
                tela = self.tela(None)?;
                if tela.is_none() {
                    // Minimizada: espera algo mudar.
                    // SAFETY: chamada simples.
                    unsafe { WaitMessage() };
                }
                continue;
            };
            if self.quadro(t, quadros as f32 * 0.02)? {
                quadros += 1;
            } else {
                tela = self.tela(tela.take())?;
            }
        }
        tela.map_or(Ok(()), |t| self.soltar(t))
    }
}

pub fn mostrar(vulkan: &ash::Entry) -> Res {
    let p = Placa::abrir(vulkan, true)?;
    // SAFETY: estruturas e textos locais, e objetos destruídos só no fim.
    unsafe {
        let nome = c"Triangulo".as_ptr().cast();
        let classe = Class {
            style: 3,
            proc: responder,
            extra: [0; 2],
            instance: 0,
            icon: 0,
            cursor: 0,
            background: 0,
            menu: 0,
            name: nome,
        };
        RegisterClassA(&classe);
        const VISIVEL: u32 = 0x10cf_0000;
        let titulo = c"Vulkan em uma janela".as_ptr().cast();
        let h = CreateWindowExA(0, nome, titulo, VISIVEL, 200, 120, 642, 509, 0, 0, 0, 0);
        let info = vk::Win32SurfaceCreateInfoKHR::default().hwnd(h as _);
        let criar = khr::win32_surface::Instance::new(vulkan, &p.instancia);
        let superficie = criar.create_win32_surface(&info, None)?;
        let superficies = khr::surface::Instance::new(vulkan, &p.instancia);
        if !superficies.get_physical_device_surface_support(p.fisica, p.familia, superficie)? {
            return Err(vk::Result::ERROR_FEATURE_NOT_PRESENT);
        }
        let semaforo = || p.d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None);
        let j = Janela {
            superficie,
            superficies,
            trocas: khr::swapchain::Device::new(&p.instancia, &p.d),
            desenho: triangulo(&p)?,
            livre: semaforo()?,
            pronto: semaforo()?,
            p: &p,
        };
        let r = j.girar();
        let _ = p.d.device_wait_idle();
        p.d.destroy_semaphore(j.livre, None);
        p.d.destroy_semaphore(j.pronto, None);
        p.d.destroy_pipeline(j.desenho.1, None);
        p.d.destroy_pipeline_layout(j.desenho.0, None);
        j.superficies.destroy_surface(superficie, None);
        r?;
    }
    p.fechar();
    Ok(())
}
