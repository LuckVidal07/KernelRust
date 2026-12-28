//! Comandos do Vulkan no protocolo Venus, com que uma máquina virtual pede ao
//! computador hospedeiro que execute Vulkan de verdade.
//!
//! Só há aqui conversão entre valores e bytes, sem acesso a dispositivo. O protocolo é
//! público, com licença MIT (projetos Mesa e virglrenderer), e este código foi escrito a
//! partir dele. Aqui, cada função cobre um comando e só as opções que o kernel usa. A
//! `vulkan-1.dll`, que precisa de todos, usa a tabela gerada e o conversor em `codec`.
#![no_std]

extern crate alloc;

pub mod codec;
mod scene;
#[rustfmt::skip]
pub mod table;
mod wire;

use alloc::string::String;
use alloc::vec::Vec;
pub use scene::{BUFFER_MEMORY, Problem, REPLY_SIZE, Scene, Session, Transport, is_triangle};
pub use wire::{Id, Malformed, NONE, Reader, Writer};

pub const fn version(major: u32, minor: u32) -> u32 {
    major << 22 | minor << 12
}

// Resultados.
pub const SUCCESS: i32 = 0;
pub const NOT_READY: i32 = 1;

// Tipos de memória.
pub const HOST_VISIBLE: u32 = 2;
pub const HOST_COHERENT: u32 = 4;
pub const HOST_CACHED: u32 = 8;

/// `VK_QUEUE_GRAPHICS_BIT`.
pub const GRAPHICS: u32 = 1;

/// `VK_FORMAT_B8G8R8A8_UNORM`, a mesma ordem da tela.
const FORMAT: u32 = 44;
const COLOR: u32 = 1;
const IGNORED: u32 = u32::MAX;
const VERTEX_STAGE: u32 = 1;
const FRAGMENT_STAGE: u32 = 0x10;

// Disposições de uma imagem.
const UNDEFINED: u32 = 0;
const COLOR_ATTACHMENT: u32 = 2;
const TRANSFER_SOURCE: u32 = 6;

/// Bytes da constante enviada ao sombreador: ângulo e proporção da tela.
const PUSH_SIZE: u32 = 8;

pub const VERTEX_SHADER: &[u8] = include_bytes!("../shaders/triangulo.vert.spv");
pub const FRAGMENT_SHADER: &[u8] = include_bytes!("../shaders/triangulo.frag.spv");

/// Um comando pronto para envio.
pub struct Command {
    op: u32,
    body: Writer,
}

impl Command {
    fn new(op: u32) -> Self {
        Self { op, body: Writer::default() }
    }

    /// Comando de número `op`, com os argumentos que `f` escrever.
    pub fn with(op: u32, f: impl FnOnce(&mut Writer)) -> Self {
        let mut c = Self::new(op);
        f(&mut c.body);
        c
    }

    pub fn op(&self) -> u32 {
        self.op
    }

    /// Acrescenta o comando a `out`, pedindo ou não uma resposta.
    pub fn append(self, out: &mut Vec<u8>, reply: bool) {
        out.extend(self.op.to_le_bytes());
        out.extend(u32::from(reply).to_le_bytes());
        out.extend(self.body.finish());
    }
}

/// Onde o hospedeiro deve escrever as respostas dos comandos seguintes.
pub fn set_reply_stream(resource: u32, size: u64) -> Command {
    Command::with(178, |w| {
        w.some().u32(resource).u64(0).u64(size);
    })
}

/// Execução de comandos guardados no início de uma área compartilhada.
pub fn execute_stream(resource: u32, size: u64) -> Command {
    Command::with(180, |w| {
        w.u32(1).list(1).u32(resource).u64(0).u64(size);
        // Sem posições de resposta, dependências nem opções.
        w.none().u32(0).none().u32(0);
    })
}

/// Criação de um objeto do dispositivo: informações, sem alocador, novo identificador.
fn create(op: u32, device: Id, new: Id, info: impl FnOnce(&mut Writer)) -> Command {
    Command::with(op, |w| {
        w.id(device).some();
        info(w);
        w.none().some().id(new);
    })
}

pub fn create_instance(new: Id, api: u32) -> Command {
    Command::with(0, |w| {
        w.some().header(1).u32(0);
        w.some().header(0).text(c"Fusao").u32(1).text(c"Fusao").u32(1).u32(api);
        w.u32(0).none().u32(0).none();
        w.none().some().id(new);
    })
}

/// Pede até `ids.len()` placas, que recebem estes identificadores.
pub fn enumerate_physical_devices(instance: Id, ids: &[Id]) -> Command {
    Command::with(2, |w| {
        w.id(instance).some().u32(ids.len() as u32).list(ids.len());
        for &i in ids {
            w.id(i);
        }
    })
}

pub fn physical_device_properties(physical: Id) -> Command {
    Command::with(6, |w| {
        w.id(physical).some();
    })
}

pub fn queue_family_properties(physical: Id, count: u32) -> Command {
    Command::with(7, |w| {
        w.id(physical).some().u32(count).list(count as usize);
    })
}

const MEMORY_TYPES: usize = 32;
const MEMORY_HEAPS: usize = 16;

pub fn memory_properties(physical: Id) -> Command {
    Command::with(8, |w| {
        w.id(physical).some().list(MEMORY_TYPES).list(MEMORY_HEAPS);
    })
}

/// Dispositivo com uma fila e `dynamicRendering`, parte do Vulkan 1.3.
pub fn create_device(physical: Id, new: Id, family: u32) -> Command {
    create(11, physical, new, |w| {
        w.u32(3).some().header(53);
        for feature in 0..15 {
            w.u32(u32::from(feature == 12));
        }
        w.u32(0).u32(1).list(1);
        w.header(2).u32(0).u32(family).u32(1).list(1).f32(1.0);
        w.u32(0).none().u32(0).none().none();
    })
}

/// `timeline` identifica a fila nos avisos de conclusão do hospedeiro.
pub fn device_queue(device: Id, new: Id, family: u32, timeline: u32) -> Command {
    Command::with(155, |w| {
        w.id(device).some().u32(1_000_145_003);
        w.some().header(1_000_384_005).u32(timeline);
        w.u32(0).u32(family).u32(0);
        w.some().id(new);
    })
}

/// Buffer que só recebe cópias.
pub fn create_buffer(device: Id, new: Id, size: u64) -> Command {
    create(50, device, new, |w| {
        w.header(12).u32(0).u64(size).u32(2).u32(0).u32(0).none();
    })
}

pub fn buffer_requirements(device: Id, buffer: Id) -> Command {
    Command::with(30, |w| {
        w.id(device).id(buffer).some();
    })
}

pub fn image_requirements(device: Id, image: Id) -> Command {
    Command::with(31, |w| {
        w.id(device).id(image).some();
    })
}

pub fn allocate_memory(device: Id, new: Id, size: u64, kind: u32) -> Command {
    create(21, device, new, |w| {
        w.header(5).u64(size).u32(kind);
    })
}

pub fn bind_buffer(device: Id, buffer: Id, memory: Id) -> Command {
    Command::with(28, |w| {
        w.id(device).id(buffer).id(memory).u64(0);
    })
}

pub fn bind_image(device: Id, image: Id, memory: Id) -> Command {
    Command::with(29, |w| {
        w.id(device).id(image).id(memory).u64(0);
    })
}

/// Imagem em que se desenha e da qual se copia.
pub fn create_image(device: Id, new: Id, width: u32, height: u32) -> Command {
    create(54, device, new, |w| {
        w.header(14).all(&[0, 1, FORMAT, width, height, 1, 1, 1, 1, 0, 0x11, 0, 0]);
        w.none().u32(UNDEFINED);
    })
}

/// Cor, só o primeiro nível e a primeira camada.
const WHOLE_IMAGE: [u32; 5] = [COLOR, 0, 1, 0, 1];

pub fn create_image_view(device: Id, new: Id, image: Id) -> Command {
    create(57, device, new, |w| {
        w.header(15).u32(0).id(image).u32(1).u32(FORMAT).all(&[0; 4]).all(&WHOLE_IMAGE);
    })
}

pub fn create_shader(device: Id, new: Id, code: &[u8]) -> Command {
    create(59, device, new, |w| {
        w.header(16).u32(0).u64(code.len() as u64).list(code.len() / 4);
        for word in code.as_chunks::<4>().0 {
            w.u32(u32::from_le_bytes(*word));
        }
    })
}

pub fn create_pipeline_layout(device: Id, new: Id) -> Command {
    create(68, device, new, |w| {
        w.header(30).u32(0).u32(0).none();
        w.u32(1).list(1).all(&[VERTEX_STAGE, 0, PUSH_SIZE]);
    })
}

/// Desenho de triângulos em uma imagem inteira, sem profundidade nem transparência.
pub fn create_pipeline(
    device: Id,
    new: Id,
    layout: Id,
    vertex: Id,
    fragment: Id,
    (width, height): (u32, u32),
) -> Command {
    Command::with(65, |w| {
        w.id(device).id(NONE).u32(1).list(1);
        // Com `dynamicRendering`, o formato da imagem vem no lugar do passo de desenho.
        w.u32(28).some().header(1_000_044_002).u32(0).u32(1).list(1).u32(FORMAT).u32(0).u32(0);
        w.u32(0).u32(2).list(2);
        for (stage, module) in [(VERTEX_STAGE, vertex), (FRAGMENT_STAGE, fragment)] {
            w.header(18).u32(0).u32(stage).id(module).text(c"main").none();
        }
        w.some().header(19).u32(0).u32(0).none().u32(0).none();
        w.some().header(20).all(&[0, 3, 0]);
        w.none();
        w.some().header(22).u32(0).u32(1).list(1);
        w.f32(0.0).f32(0.0).f32(width as f32).f32(height as f32).f32(0.0).f32(1.0);
        w.u32(1).list(1).all(&[0, 0, width, height]);
        w.some().header(23).all(&[0; 7]).f32(0.0).f32(0.0).f32(0.0).f32(1.0);
        w.some().header(24).u32(0).u32(1).u32(0).f32(0.0).none().u32(0).u32(0);
        w.none();
        w.some().header(26).all(&[0, 0, 0, 1]).list(1).all(&[0, 0, 0, 0, 0, 0, 0, 0xf]);
        w.list(4).all(&[0; 4]);
        w.none();
        w.id(layout).id(NONE).u32(0).id(NONE).u32(u32::MAX);
        w.none().list(1).id(new);
    })
}

/// Reserva comandos que podem ser gravados de novo a cada quadro.
pub fn create_command_pool(device: Id, new: Id, family: u32) -> Command {
    create(85, device, new, |w| {
        w.header(39).u32(2).u32(family);
    })
}

pub fn allocate_command_buffer(device: Id, new: Id, pool: Id) -> Command {
    Command::with(88, |w| {
        w.id(device).some().header(40).id(pool).u32(0).u32(1);
        w.list(1).id(new);
    })
}

pub fn create_fence(device: Id, new: Id) -> Command {
    create(35, device, new, |w| {
        w.header(8).u32(0);
    })
}

pub fn reset_fence(device: Id, fence: Id) -> Command {
    Command::with(37, |w| {
        w.id(device).u32(1).list(1).id(fence);
    })
}

pub fn fence_status(device: Id, fence: Id) -> Command {
    Command::with(38, |w| {
        w.id(device).id(fence);
    })
}

pub fn submit(queue: Id, commands: Id, fence: Id) -> Command {
    Command::with(18, |w| {
        w.id(queue).u32(1).list(1);
        w.header(4).u32(0).none().none().u32(1).list(1).id(commands).u32(0).none();
        w.id(fence);
    })
}

/// O que um quadro usa.
#[derive(Clone, Copy)]
pub struct Frame {
    pub commands: Id,
    pub image: Id,
    pub view: Id,
    pub pipeline: Id,
    pub layout: Id,
    pub buffer: Id,
    pub width: u32,
    pub height: u32,
}

/// Grava um quadro: pinta o fundo, desenha o triângulo e copia o resultado para o buffer.
pub fn record(f: &Frame, background: [f32; 3], angle: f32) -> Vec<Command> {
    let cmd = |op, body: &dyn Fn(&mut Writer)| {
        Command::with(op, |w| {
            w.id(f.commands);
            body(w);
        })
    };
    // (acesso anterior, próximo acesso, disposição anterior, próxima)
    let image_barrier = |w: &mut Writer, change: [u32; 4]| {
        w.header(45).all(&change).all(&[IGNORED; 2]).id(f.image).all(&WHOLE_IMAGE);
    };
    alloc::vec![
        cmd(90, &|w| {
            w.some().header(42).u32(1).none();
        }),
        // Do início para a escrita de cor.
        cmd(126, &|w| {
            w.all(&[0x1, 0x400, 0, 0]).none().u32(0).none().u32(1).list(1);
            image_barrier(w, [0, 0x100, UNDEFINED, COLOR_ATTACHMENT]);
        }),
        cmd(213, &|w| {
            w.some().header(1_000_044_000).all(&[0, 0, 0, f.width, f.height, 1, 0, 1]).list(1);
            w.header(1_000_044_001).id(f.view).u32(COLOR_ATTACHMENT).u32(0).id(NONE).u32(0);
            // Limpa antes e guarda depois; a cor é um valor de quatro números reais.
            w.u32(1).u32(0).u32(0).u32(0).list(4);
            w.f32(background[0]).f32(background[1]).f32(background[2]).f32(1.0);
            w.none().none();
        }),
        cmd(93, &|w| {
            w.u32(0).id(f.pipeline);
        }),
        cmd(132, &|w| {
            w.id(f.layout).all(&[VERTEX_STAGE, 0, PUSH_SIZE]).list(PUSH_SIZE as usize);
            w.f32(angle).f32(f.height as f32 / f.width as f32);
        }),
        cmd(106, &|w| {
            w.all(&[3, 1, 0, 0]);
        }),
        cmd(214, &|_| {}),
        // Da escrita de cor para a cópia.
        cmd(126, &|w| {
            w.all(&[0x400, 0x1000, 0, 0]).none().u32(0).none().u32(1).list(1);
            image_barrier(w, [0x100, 0x800, COLOR_ATTACHMENT, TRANSFER_SOURCE]);
        }),
        cmd(116, &|w| {
            w.id(f.image).u32(TRANSFER_SOURCE).id(f.buffer).u32(1).list(1);
            w.u64(0).all(&[0, 0, COLOR, 0, 0, 1, 0, 0, 0, f.width, f.height, 1]);
        }),
        // Da cópia para a leitura pelo processador.
        cmd(126, &|w| {
            w.all(&[0x1000, 0x4000, 0, 0]).none().u32(1).list(1);
            w.header(44).u32(0x1000).u32(0x2000).all(&[IGNORED; 2]).id(f.buffer).u64(0).u64(u64::MAX);
            w.u32(0).none();
        }),
        cmd(91, &|_| {}),
    ]
}

// Respostas. Todas começam com o número do comando, já conferido por `reply`.

/// Confere que a resposta é deste comando.
pub fn reply(data: &[u8], op: u32) -> Result<Reader<'_>, Malformed> {
    let mut r = Reader(data);
    if r.u32()? == op { Ok(r) } else { Err(Malformed) }
}

pub fn result(mut r: Reader) -> Result<i32, Malformed> {
    Ok(r.u32()? as i32)
}

/// Resultado e quantidade de placas.
pub fn physical_devices(mut r: Reader) -> Result<(i32, u32), Malformed> {
    let result = r.u32()? as i32;
    r.expect(1)?;
    Ok((result, r.u32()?))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Properties {
    pub api: u32,
    pub kind: Kind,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Integrated,
    Discrete,
    Virtual,
    /// Vulkan calculado pelo processador, sem placa.
    Cpu,
    Other,
}

pub fn properties(mut r: Reader) -> Result<Properties, Malformed> {
    r.expect(1)?;
    let api = r.u32()?;
    r.skip(12)?; // versão do driver, fabricante e modelo
    let kind = match r.u32()? {
        1 => Kind::Integrated,
        2 => Kind::Discrete,
        3 => Kind::Virtual,
        4 => Kind::Cpu,
        _ => Kind::Other,
    };
    let name = r.bytes(256)?;
    let name = name.split(|&b| b == 0).next().unwrap_or_default();
    // Vai para a tela: nada de caracteres de controle vindos de fora.
    let name = String::from_utf8_lossy(name).chars().filter(|c| !c.is_control()).collect();
    Ok(Properties { api, kind, name })
}

/// Primeira família de filas que sabe desenhar.
pub fn graphics_family(mut r: Reader) -> Result<Option<u32>, Malformed> {
    r.expect(1)?;
    r.u32()?;
    let count = r.list(64)?;
    for i in 0..count {
        let (flags, queues) = (r.u32()?, r.u32()?);
        r.skip(16)?;
        if flags & GRAPHICS != 0 && queues > 0 {
            return Ok(Some(i as u32));
        }
    }
    Ok(None)
}

/// Características de cada tipo de memória.
pub fn memory_types(mut r: Reader) -> Result<Vec<u32>, Malformed> {
    r.expect(1)?;
    let count = r.u32()? as usize;
    if r.list(MEMORY_TYPES)? != MEMORY_TYPES || count > MEMORY_TYPES {
        return Err(Malformed);
    }
    (0..count)
        .map(|_| {
            let flags = r.u32()?;
            r.u32()?;
            Ok(flags)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Requirements {
    pub size: u64,
    /// Um bit para cada tipo de memória aceito.
    pub kinds: u32,
}

impl Requirements {
    /// Primeiro tipo aceito que tem todas as características pedidas.
    pub fn choose(&self, types: &[u32], wanted: u32) -> Option<u32> {
        (0..types.len() as u32).find(|&i| self.kinds >> i & 1 != 0 && types[i as usize] & wanted == wanted)
    }
}

pub fn requirements(mut r: Reader) -> Result<Requirements, Malformed> {
    r.expect(1)?;
    let size = r.u64()?;
    r.u64()?;
    Ok(Requirements { size, kinds: r.u32()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(c: Command, reply: bool) -> Vec<u8> {
        let mut out = Vec::new();
        c.append(&mut out, reply);
        out
    }

    #[test]
    fn commands_are_padded_words() {
        let f = Frame {
            commands: Id(1),
            image: Id(2),
            view: Id(3),
            pipeline: Id(4),
            layout: Id(5),
            buffer: Id(6),
            width: 64,
            height: 32,
        };
        let all = record(&f, [0.0; 3], 0.0).into_iter().chain([
            create_instance(Id(1), version(1, 3)),
            create_shader(Id(1), Id(2), VERTEX_SHADER),
            create_pipeline(Id(1), Id(2), Id(3), Id(4), Id(5), (64, 32)),
        ]);
        for c in all {
            assert!(bytes(c, false).len().is_multiple_of(4));
        }
    }

    #[test]
    fn known_bytes() {
        let got = bytes(fence_status(Id(7), Id(9)), true);
        let words: Vec<u32> = got.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect();
        assert_eq!(words, [38, 1, 7, 0, 9, 0]);
        let mut w = Writer::default();
        w.text(c"main");
        assert_eq!(w.finish(), *b"\x05\0\0\0\0\0\0\0main\0\0\0\0");
    }

    #[test]
    fn shaders_are_spirv() {
        for s in [VERTEX_SHADER, FRAGMENT_SHADER] {
            assert_eq!(s[..4], 0x0723_0203u32.to_le_bytes());
            assert!(s.len().is_multiple_of(4));
        }
    }

    #[test]
    fn reads_properties() {
        let mut w = Writer::default();
        w.u32(6).some().u32(version(1, 3)).all(&[0, 0, 0, 4]);
        let mut name = [0u8; 256];
        name[..8].copy_from_slice(b"pla\x1bca\0x");
        w.bytes(&name);
        let data = w.finish();
        let p = properties(reply(&data, 6).unwrap()).unwrap();
        assert_eq!(p, Properties { api: version(1, 3), kind: Kind::Cpu, name: "placa".into() });
        assert!(reply(&data, 7).is_err());
        // Uma resposta cortada em qualquer ponto é recusada, sem pânico.
        for end in 0..data.len() {
            assert!(reply(&data[..end], 6).and_then(properties).is_err());
        }
    }

    #[test]
    fn hostile_sizes_are_refused() {
        let mut w = Writer::default();
        w.some().u32(1).u64(u64::MAX);
        assert_eq!(graphics_family(Reader(&w.finish())), Err(Malformed));
        let mut w = Writer::default();
        w.some().u32(33).list(MEMORY_TYPES).all(&[0; 64]);
        assert_eq!(memory_types(Reader(&w.finish())), Err(Malformed));
    }

    #[test]
    fn chooses_memory() {
        let r = Requirements { size: 1, kinds: 0b110 };
        let types = [HOST_VISIBLE, 0, HOST_VISIBLE | HOST_COHERENT];
        assert_eq!(r.choose(&types, HOST_VISIBLE), Some(2));
        assert_eq!(r.choose(&types, 0), Some(1));
        assert_eq!(r.choose(&types, HOST_CACHED), None);
    }
}
