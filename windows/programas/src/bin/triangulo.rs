//! Usa a placa de vídeo só pela interface normal do Vulkan, como um jogo. Com `janela`, abre
//! uma e desenha nela até ser fechada.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::vec::Vec;
use ash::{khr, vk};
use programas_windows::*;

#[path = "../janela_vulkan.rs"]
mod janela;

type Res<T = ()> = Result<T, vk::Result>;

const VERTICES: &[u8] = include_bytes!("../../../../crates/venus/shaders/triangulo.vert.spv");
const CORES: &[u8] = include_bytes!("../../../../crates/venus/shaders/triangulo.frag.spv");
const CONTAS: &[u8] = include_bytes!("../../../../crates/venus/shaders/contas.comp.spv");
const FORMATO: vk::Format = vk::Format::B8G8R8A8_UNORM;
const ESPERA: u64 = 20_000_000_000;

fn exigir(ok: bool, nome: &str) -> bool {
    if !ok {
        println!("         falhou: {nome}");
    }
    ok
}

/// Encontra o Vulkan como fazem os jogos: pelo nome da DLL e de uma só função.
fn vulkan() -> Option<ash::Entry> {
    // SAFETY: textos terminados em zero; a função tem a assinatura do Vulkan.
    unsafe {
        let dll = LoadLibraryA(c"vulkan-1.dll".as_ptr().cast());
        let f = GetProcAddress(dll, c"vkGetInstanceProcAddr".as_ptr().cast());
        if f == 0 {
            return None;
        }
        let get_instance_proc_addr = core::mem::transmute::<usize, vk::PFN_vkGetInstanceProcAddr>(f);
        Some(ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr }))
    }
}

struct Placa {
    instancia: ash::Instance,
    fisica: vk::PhysicalDevice,
    familia: u32,
    d: ash::Device,
    fila: vk::Queue,
    memorias: vk::PhysicalDeviceMemoryProperties,
    grupo: vk::CommandPool,
    c: vk::CommandBuffer,
    pronto: vk::Fence,
}

struct Buffer {
    b: vk::Buffer,
    m: vk::DeviceMemory,
    dados: *mut u32,
}

impl Placa {
    /// Com `janela`, também com o que é preciso para desenhar em uma.
    fn abrir(vulkan: &ash::Entry, janela: bool) -> Res<Self> {
        // SAFETY: estruturas válidas pela duração de cada chamada, aqui e nas demais funções.
        unsafe {
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
            let nomes = [khr::surface::NAME.as_ptr(), khr::win32_surface::NAME.as_ptr()];
            let mut info = vk::InstanceCreateInfo::default().application_info(&app);
            if janela {
                info = info.enabled_extension_names(&nomes);
            }
            let instancia = vulkan.create_instance(&info, None)?;
            let fisica = instancia.enumerate_physical_devices()?[0];
            let p = instancia.get_physical_device_properties(fisica);
            let nome = p.device_name_as_c_str().map_or("?", |n| n.to_str().unwrap_or("?"));
            println!("         {nome}, {} extensões", instancia.enumerate_device_extension_properties(fisica)?.len());

            let mut v13 = vk::PhysicalDeviceVulkan13Features::default();
            let mut tem = vk::PhysicalDeviceFeatures2::default().push_next(&mut v13);
            instancia.get_physical_device_features2(fisica, &mut tem);
            if v13.dynamic_rendering == 0 {
                return Err(vk::Result::ERROR_FEATURE_NOT_PRESENT);
            }
            let familias = instancia.get_physical_device_queue_family_properties(fisica);
            let familia = familias.iter().position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS));
            let familia = familia.ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)? as u32;

            let filas = [vk::DeviceQueueCreateInfo::default().queue_family_index(familia).queue_priorities(&[1.0])];
            let mut v12 = vk::PhysicalDeviceVulkan12Features::default().timeline_semaphore(true);
            let mut v13 = vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true);
            let nomes = [khr::swapchain::NAME.as_ptr()];
            let mut info = vk::DeviceCreateInfo::default().queue_create_infos(&filas);
            if janela {
                info = info.enabled_extension_names(&nomes);
            }
            let d = instancia.create_device(fisica, &info.push_next(&mut v12).push_next(&mut v13), None)?;
            let info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(familia)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
            let grupo = d.create_command_pool(&info, None)?;
            let info = vk::CommandBufferAllocateInfo::default().command_pool(grupo).command_buffer_count(1);
            Ok(Self {
                fila: d.get_device_queue(familia, 0),
                memorias: instancia.get_physical_device_memory_properties(fisica),
                c: d.allocate_command_buffers(&info)?[0],
                pronto: d.create_fence(&vk::FenceCreateInfo::default(), None)?,
                grupo,
                familia,
                d,
                fisica,
                instancia,
            })
        }
    }

    fn fechar(self) {
        // SAFETY: nada mais está em uso.
        unsafe {
            let _ = self.d.device_wait_idle();
            self.d.destroy_fence(self.pronto, None);
            self.d.destroy_command_pool(self.grupo, None);
            self.d.destroy_device(None);
            self.instancia.destroy_instance(None);
        }
    }

    fn reservar(&self, precisa: vk::MemoryRequirements, quero: vk::MemoryPropertyFlags) -> Res<vk::DeviceMemory> {
        let serve = |(i, m): &(usize, &vk::MemoryType)| {
            precisa.memory_type_bits >> i & 1 != 0 && m.property_flags.contains(quero)
        };
        let tipo = self.memorias.memory_types_as_slice().iter().enumerate().find(serve);
        let (tipo, _) = tipo.ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)?;
        let info = vk::MemoryAllocateInfo::default().allocation_size(precisa.size).memory_type_index(tipo as u32);
        // SAFETY: ver `abrir`.
        unsafe { self.d.allocate_memory(&info, None) }
    }

    /// Buffer que o programa também lê e escreve.
    fn buffer(&self, palavras: usize, uso: vk::BufferUsageFlags) -> Res<Buffer> {
        // SAFETY: ver `abrir`.
        unsafe {
            let info = vk::BufferCreateInfo::default().size(palavras as u64 * 4).usage(uso);
            let b = self.d.create_buffer(&info, None)?;
            let visivel = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let m = self.reservar(self.d.get_buffer_memory_requirements(b), visivel)?;
            self.d.bind_buffer_memory(b, m, 0)?;
            let dados = self.d.map_memory(m, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?.cast();
            Ok(Buffer { b, m, dados })
        }
    }

    fn soltar(&self, b: Buffer) {
        // SAFETY: fora de uso.
        unsafe {
            self.d.unmap_memory(b.m);
            self.d.destroy_buffer(b.b, None);
            self.d.free_memory(b.m, None);
        }
    }

    fn sombreador(&self, codigo: &[u8]) -> Res<vk::ShaderModule> {
        let palavras: Vec<u32> = codigo.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect();
        // SAFETY: ver `abrir`.
        unsafe { self.d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&palavras), None) }
    }

    /// Grava os comandos de `f`, executa e espera terminar.
    fn executar(&self, f: impl FnOnce(&ash::Device, vk::CommandBuffer)) -> Res {
        // SAFETY: ver `abrir`.
        unsafe {
            let uma_vez = vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT;
            self.d.begin_command_buffer(self.c, &vk::CommandBufferBeginInfo::default().flags(uma_vez))?;
            f(&self.d, self.c);
            self.d.end_command_buffer(self.c)?;
            let c = [self.c];
            self.d.queue_submit(self.fila, &[vk::SubmitInfo::default().command_buffers(&c)], self.pronto)?;
            self.d.wait_for_fences(&[self.pronto], true, ESPERA)?;
            self.d.reset_fences(&[self.pronto])
        }
    }
}

const COR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

/// Muda a organização de uma imagem, depois de tudo o que já foi pedido.
fn mudar(d: &ash::Device, c: vk::CommandBuffer, imagem: vk::Image, antes: vk::ImageLayout, depois: vk::ImageLayout) {
    let tudo = vk::PipelineStageFlags::ALL_COMMANDS;
    let b = vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
        .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
        .old_layout(antes)
        .new_layout(depois)
        .image(imagem)
        .subresource_range(COR);
    // SAFETY: ver `Placa::abrir`.
    unsafe { d.cmd_pipeline_barrier(c, tudo, tudo, vk::DependencyFlags::empty(), &[], &[], &[b]) };
}

/// Grava o desenho do triângulo, girado por `angulo`.
fn pintar(
    d: &ash::Device,
    c: vk::CommandBuffer,
    (imagem, vista): (vk::Image, vk::ImageView),
    (formato, desenho): (vk::PipelineLayout, vk::Pipeline),
    tamanho: vk::Extent2D,
    angulo: f32,
) {
    // SAFETY: ver `Placa::abrir`.
    unsafe {
        let desenhando = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        mudar(d, c, imagem, vk::ImageLayout::UNDEFINED, desenhando);
        let area = vk::Rect2D::default().extent(tamanho);
        let alvo = [vk::RenderingAttachmentInfo::default()
            .image_view(vista)
            .image_layout(desenhando)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)];
        let info = vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&alvo);
        d.cmd_begin_rendering(c, &info);
        d.cmd_bind_pipeline(c, vk::PipelineBindPoint::GRAPHICS, desenho);
        let (width, height) = (tamanho.width as f32, tamanho.height as f32);
        d.cmd_set_viewport(c, 0, &[vk::Viewport { width, height, max_depth: 1.0, ..Default::default() }]);
        d.cmd_set_scissor(c, 0, &[area]);
        let giro: Vec<u8> = [angulo, height / width].iter().flat_map(|v| v.to_le_bytes()).collect();
        d.cmd_push_constants(c, formato, vk::ShaderStageFlags::VERTEX, 0, &giro);
        d.cmd_draw(c, 3, 1, 0, 0);
        d.cmd_end_rendering(c);
    }
}

/// Tudo o que define como o triângulo é desenhado.
fn triangulo(p: &Placa) -> Res<(vk::PipelineLayout, vk::Pipeline)> {
    let d = &p.d;
    // SAFETY: ver `Placa::abrir`.
    unsafe {
        let (vertices, cores) = (p.sombreador(VERTICES)?, p.sombreador(CORES)?);
        let constantes = [vk::PushConstantRange::default().stage_flags(vk::ShaderStageFlags::VERTEX).size(8)];
        let info = vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&constantes);
        let formato = d.create_pipeline_layout(&info, None)?;
        let etapa = |s, m| vk::PipelineShaderStageCreateInfo::default().stage(s).module(m).name(c"main");
        let etapas = [etapa(vk::ShaderStageFlags::VERTEX, vertices), etapa(vk::ShaderStageFlags::FRAGMENT, cores)];
        let (entrada, montagem) = (
            vk::PipelineVertexInputStateCreateInfo::default(),
            vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST),
        );
        // A tela é definida só na gravação. Aqui, o Vulkan manda ignorar estes ponteiros.
        let mut tela = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        (tela.p_viewports, tela.p_scissors) = (8 as _, 8 as _);
        let estados = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dinamico = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&estados);
        let preencher = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
        let amostras =
            vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let alvo = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
        let mistura = vk::PipelineColorBlendStateCreateInfo::default().attachments(&alvo);
        let formatos = [FORMATO];
        let mut sem_passo = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formatos);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&etapas)
            .vertex_input_state(&entrada)
            .input_assembly_state(&montagem)
            .viewport_state(&tela)
            .rasterization_state(&preencher)
            .multisample_state(&amostras)
            .color_blend_state(&mistura)
            .dynamic_state(&dinamico)
            .layout(formato)
            .push_next(&mut sem_passo);
        let desenho = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
        [vertices, cores].iter().for_each(|&s| d.destroy_shader_module(s, None));
        Ok((formato, desenho))
    }
}

fn desenhar(p: &Placa) -> Res<bool> {
    const LADO: u32 = 256;
    let d = &p.d;
    // SAFETY: ver `Placa::abrir`.
    unsafe {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMATO)
            .extent(vk::Extent3D { width: LADO, height: LADO, depth: 1 })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
        let imagem = d.create_image(&info, None)?;
        let memoria = p.reservar(d.get_image_memory_requirements(imagem), vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        d.bind_image_memory(imagem, memoria, 0)?;
        let info = vk::ImageViewCreateInfo::default()
            .image(imagem)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(FORMATO)
            .subresource_range(COR);
        let vista = d.create_image_view(&info, None)?;

        let (formato, desenho) = triangulo(p)?;
        let copia = p.buffer((LADO * LADO) as usize, vk::BufferUsageFlags::TRANSFER_DST)?;

        p.executar(|d, c| {
            pintar(d, c, (imagem, vista), (formato, desenho), vk::Extent2D { width: LADO, height: LADO }, 0.0);
            let copiando = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
            mudar(d, c, imagem, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, copiando);
            let regiao = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: COR.aspect_mask,
                    layer_count: 1,
                    ..Default::default()
                })
                .image_extent(vk::Extent3D { width: LADO, height: LADO, depth: 1 });
            d.cmd_copy_image_to_buffer(c, imagem, copiando, copia.b, &[regiao]);
        })?;
        let pontos: Vec<u32> = (0..(LADO * LADO) as usize).map(|i| copia.dados.add(i).read_volatile()).collect();

        p.soltar(copia);
        d.destroy_pipeline(desenho, None);
        d.destroy_pipeline_layout(formato, None);
        d.destroy_image_view(vista, None);
        d.destroy_image(imagem, None);
        d.free_memory(memoria, None);
        Ok(exigir(venus::is_triangle(&pontos, LADO), "o triângulo no lugar e com as cores certas"))
    }
}

/// Contas na placa, com os descritores vindos de um modelo, e consultas de estado.
fn contar(p: &Placa) -> Res<bool> {
    const QUANTOS: usize = 64 * 1024;
    let d = &p.d;
    // SAFETY: ver `Placa::abrir`.
    unsafe {
        let numeros = p.buffer(QUANTOS, vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST)?;
        let lugar = [vk::DescriptorSetLayoutBinding::default()
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::COMPUTE)];
        let lugares =
            [d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&lugar), None)?];
        let tamanhos = [vk::DescriptorPoolSize::default().ty(vk::DescriptorType::STORAGE_BUFFER).descriptor_count(1)];
        let info = vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&tamanhos);
        let reserva = d.create_descriptor_pool(&info, None)?;
        let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(reserva).set_layouts(&lugares);
        let conjunto = d.allocate_descriptor_sets(&info)?;
        let entrada = [vk::DescriptorUpdateTemplateEntry::default()
            .descriptor_count(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .offset(8)];
        let info = vk::DescriptorUpdateTemplateCreateInfo::default()
            .descriptor_update_entries(&entrada)
            .descriptor_set_layout(lugares[0]);
        let modelo = d.create_descriptor_update_template(&info, None)?;
        #[repr(C)]
        struct Dados(u64, vk::DescriptorBufferInfo);
        let dados = Dados(0, vk::DescriptorBufferInfo::default().buffer(numeros.b).range(vk::WHOLE_SIZE));
        d.update_descriptor_set_with_template(conjunto[0], modelo, (&raw const dados).cast());

        let valor = [vk::PushConstantRange::default().stage_flags(vk::ShaderStageFlags::COMPUTE).size(4)];
        let info = vk::PipelineLayoutCreateInfo::default().set_layouts(&lugares).push_constant_ranges(&valor);
        let formato = d.create_pipeline_layout(&info, None)?;
        let sombreador = p.sombreador(CONTAS)?;
        let etapa = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(sombreador)
            .name(c"main");
        let cache = d.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)?;
        let info = vk::ComputePipelineCreateInfo::default().stage(etapa).layout(formato);
        let conta = d.create_compute_pipelines(cache, &[info], None).map_err(|(_, e)| e)?[0];

        // Bem mais que um envio comporta: os números iniciais vão dentro dos comandos.
        let iniciais: Vec<u8> = (0..QUANTOS as u32).flat_map(|i| (i ^ 0x5a5a).to_le_bytes()).collect();
        p.executar(|d, c| {
            for (i, parte) in iniciais.chunks(1 << 16).enumerate() {
                d.cmd_update_buffer(c, numeros.b, (i << 16) as u64, parte);
            }
            let b = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE);
            let tudo = vk::PipelineStageFlags::ALL_COMMANDS;
            d.cmd_pipeline_barrier(c, tudo, tudo, vk::DependencyFlags::empty(), &[b], &[], &[]);
            d.cmd_bind_pipeline(c, vk::PipelineBindPoint::COMPUTE, conta);
            d.cmd_bind_descriptor_sets(c, vk::PipelineBindPoint::COMPUTE, formato, 0, &conjunto, &[]);
            d.cmd_push_constants(c, formato, vk::ShaderStageFlags::COMPUTE, 0, &3u32.to_le_bytes());
            d.cmd_dispatch(c, QUANTOS as u32 / 64, 1, 1);
        })?;
        let certo = |i: usize| numeros.dados.add(i).read_volatile() == (i as u32 ^ 0x5a5a).wrapping_add(i as u32 * 3);
        let mut ok = exigir((0..QUANTOS).all(certo), "contas da placa");
        ok &= exigir(!d.get_pipeline_cache_data(cache)?.is_empty(), "guardar o que foi compilado");

        d.destroy_pipeline(conta, None);
        d.destroy_pipeline_cache(cache, None);
        d.destroy_shader_module(sombreador, None);
        d.destroy_pipeline_layout(formato, None);
        d.destroy_descriptor_update_template(modelo, None);
        d.destroy_descriptor_pool(reserva, None);
        d.destroy_descriptor_set_layout(lugares[0], None);
        p.soltar(numeros);
        Ok(ok)
    }
}

/// Esperas com prazo e semáforos com contador.
fn esperar(p: &Placa) -> Res<bool> {
    let d = &p.d;
    // SAFETY: ver `Placa::abrir`.
    unsafe {
        let inicio = GetTickCount64();
        let r = d.wait_for_fences(&[p.pronto], true, 50_000_000);
        let demorou = GetTickCount64() - inicio;
        let mut ok = exigir(r == Err(vk::Result::TIMEOUT) && (30..2000).contains(&demorou), "prazo de uma espera");

        let mut tipo = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
        let contador = [d.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut tipo), None)?];
        let valores = [7];
        let mut avisar = vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&valores);
        let envio = vk::SubmitInfo::default().signal_semaphores(&contador).push_next(&mut avisar);
        d.queue_submit(p.fila, &[envio], vk::Fence::null())?;
        let espera = vk::SemaphoreWaitInfo::default().semaphores(&contador).values(&valores);
        d.wait_semaphores(&espera, ESPERA)?;
        ok &= exigir(d.get_semaphore_counter_value(contador[0])? == 7, "semáforo com contador");
        d.queue_wait_idle(p.fila)?;
        d.destroy_semaphore(contador[0], None);

        // Uma resposta maior que a área que normalmente as recebe.
        const MUITAS: u32 = 100_000;
        let info = vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::OCCLUSION).query_count(MUITAS);
        let consultas = d.create_query_pool(&info, None)?;
        p.executar(|d, c| d.cmd_reset_query_pool(c, consultas, 0, MUITAS))?;
        let mut valores = alloc::vec![[7u64; 2]; MUITAS as usize];
        let opcoes = vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WITH_AVAILABILITY;
        let r = d.get_query_pool_results(consultas, 0, &mut valores, opcoes);
        // Nenhuma foi feita: o que chega é que nenhuma está disponível.
        ok &= exigir(r == Err(vk::Result::NOT_READY) && valores.iter().all(|v| v[1] == 0), "resposta grande");
        d.destroy_query_pool(consultas, None);
        Ok(ok)
    }
}

fn testar(vulkan: &ash::Entry) -> Res<bool> {
    // Duas vezes: a segunda precisa encontrar tudo como a primeira.
    for _ in 0..2 {
        let p = Placa::abrir(vulkan, false)?;
        // Outra instância do mesmo programa divide a conversa com o hospedeiro.
        // SAFETY: ver `Placa::abrir`.
        let outra = unsafe { vulkan.create_instance(&vk::InstanceCreateInfo::default(), None)? };
        let ok = desenhar(&p)? & contar(&p)? & esperar(&p)?;
        // SAFETY: fora de uso.
        unsafe { outra.destroy_instance(None) };
        p.fechar();
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = arguments();
    let Some(vulkan) = vulkan() else {
        println!("         vulkan-1.dll não encontrada");
        return 1;
    };
    if "janela".encode_utf16().eq(a.iter().copied()) {
        let r = janela::mostrar(&vulkan);
        if let Err(e) = r {
            println!("triangulo.exe: {e:?}. Este programa precisa de Vulkan e da permissão de vídeo.");
        }
        return u32::from(r.is_err());
    }
    let r = testar(&vulkan);
    // Sem permissão, o programa vê um computador sem Vulkan.
    let esperado = if "negado".encode_utf16().eq(a.iter().copied()) {
        Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER)
    } else {
        Ok(true)
    };
    if r == Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER) && r != esperado {
        println!("Sem permissão. No console: permitir triangulo.exe usar video");
    } else if r != esperado {
        println!("         triangulo.exe: {r:?}");
    }
    u32::from(r != esperado)
}
