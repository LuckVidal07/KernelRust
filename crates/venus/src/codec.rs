//! Conversão entre as estruturas em C do Vulkan e os bytes do protocolo.
//!
//! O Vulkan tem centenas de comandos e de estruturas, todos com as mesmas poucas formas.
//! A tabela em `table`, gerada a partir do protocolo, descreve cada um, e o código daqui
//! só a percorre: escreve um pedido a partir da memória do programa e devolve a ela o que
//! veio na resposta.

use crate::table::STRUCTS;
use crate::wire::{Malformed, Reader, Writer};
use alloc::vec::Vec;

/// Quantos itens tem uma lista. Os números são posições de campos na estrutura.
#[derive(Clone, Copy, Debug)]
pub enum Count {
    Const(u32),
    /// Campo e tamanho dele em bytes.
    Field(u16, u8),
    /// Campo em bytes, para uma lista de palavras de quatro.
    Quarter(u16, u8),
    /// Um bit para cada unidade do campo.
    Mask(u16),
    /// Campo que aponta para a quantidade.
    Behind(u16, u8),
    /// Campo que aponta para uma estrutura, e posição da quantidade nela.
    Inside(u16, u16),
}

/// Como o campo guarda o que contém.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// No próprio lugar.
    One,
    /// Lista de tamanho fixo no próprio lugar.
    Fixed(u32),
    Ptr,
    /// Ponteiro para uma lista.
    Array(Count),
    /// Ponteiro para um texto terminado em zero.
    Text,
    /// Ponteiro para uma lista de textos.
    Texts(Count),
    /// Ponteiro que o hospedeiro exige nulo, como o do alocador.
    Null,
    /// Valor que não existe na estrutura, como o membro escolhido em uma união.
    Const(u32),
}

/// O que há em cada item. Os números são posições em `STRUCTS`.
#[derive(Clone, Copy, Debug)]
pub enum Elem {
    /// Valor com este tamanho em bytes.
    Word(u8),
    /// `VkImageLayout`, em que o da apresentação vira outro: as imagens de uma janela são comuns
    /// para o hospedeiro, que nem sempre conhece janelas.
    Layout,
    /// Ponteiro para um objeto cujo primeiro campo é o identificador.
    Object,
    /// O próprio identificador.
    Id,
    /// Identificador que quem envia escolhe.
    New,
    Struct(u16),
    /// Estrutura que o hospedeiro vai preencher: só vai o que ele precisa saber antes.
    Partial(u16),
    /// Nada além da existência ou da quantidade.
    Blank,
}

/// Quando o campo vale. O Vulkan deixa o programa pôr lixo nos que não valem.
#[derive(Clone, Copy, Debug)]
pub enum When {
    Always,
    Never,
    /// Outro campo tem este valor.
    Is(u16, u32),
    IsNot(u16, u32),
    /// Outro campo tem algum destes bits.
    Has(u16, u32),
    Lacks(u16, u32),
    /// O valor de outro campo é um destes, um bit para cada.
    OneOf(u16, u32),
    /// O identificador é de um objeto que existe.
    Known,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    at: u16,
    shape: Shape,
    elem: Elem,
    when: When,
}

pub const fn f(at: u16, shape: Shape, elem: Elem) -> Field {
    Field { at, shape, elem, when: When::Always }
}

impl Field {
    pub const fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }
}

/// Tipo da estrutura de extensão e posição dela em `STRUCTS`.
type Extensions = &'static [(u32, u16)];

pub struct Struct {
    pub size: u16,
    /// Começa com o tipo e o ponteiro para extensões.
    pub chain: bool,
    pub full: &'static [Field],
    pub partial: &'static [Field],
    pub next: Extensions,
    pub next_partial: Extensions,
}

pub struct Command {
    pub op: u32,
    /// Tamanho do valor devolvido, ou zero.
    pub returns: u8,
    pub request: &'static [Field],
    pub reply: &'static [Field],
}

/// O que a conversão precisa saber de quem a usa.
pub trait Names {
    /// Um identificador que ainda não foi usado.
    fn fresh(&self) -> u64;
    /// Se há um objeto com este identificador, para os campos `When::Known`.
    fn known(&self, id: u64) -> bool;
}

/// `VK_IMAGE_LAYOUT_PRESENT_SRC_KHR`.
const PRESENT_SRC: u32 = 1_000_001_002;
const GENERAL: u32 = 1;

/// Posição do ponteiro para extensões.
const NEXT: usize = 8;
/// Limite para listas de extensões, contra uma que aponte para si mesma.
const MAX_CHAIN: usize = 64;

unsafe fn get<T>(base: *const u8, at: usize) -> T {
    // SAFETY: garantido por quem chama.
    unsafe { base.add(at).cast::<T>().read_unaligned() }
}

unsafe fn number(base: *const u8, at: usize, width: u8) -> u64 {
    // SAFETY: garantido por quem chama.
    unsafe {
        match width {
            1 => get::<u8>(base, at).into(),
            2 => get::<u16>(base, at).into(),
            4 => get::<u32>(base, at).into(),
            _ => get(base, at),
        }
    }
}

unsafe fn count(base: *const u8, c: Count) -> usize {
    // SAFETY: garantido por quem chama.
    let n = unsafe {
        match c {
            Count::Const(n) => n.into(),
            Count::Field(at, width) => number(base, at.into(), width),
            Count::Quarter(at, width) => number(base, at.into(), width) / 4,
            Count::Mask(at) => number(base, at.into(), 4).div_ceil(32),
            Count::Behind(at, width) => match get::<*const u8>(base, at.into()) {
                p if p.is_null() => 0,
                p => number(p, 0, width),
            },
            Count::Inside(at, inner) => match get::<*const u8>(base, at.into()) {
                p if p.is_null() => 0,
                p => number(p, inner.into(), 4),
            },
        }
    };
    n as usize
}

fn size(e: Elem) -> usize {
    match e {
        Elem::Word(n) => n.into(),
        Elem::Layout => 4,
        Elem::Object | Elem::Id | Elem::New => 8,
        Elem::Struct(i) | Elem::Partial(i) => STRUCTS[usize::from(i)].size.into(),
        Elem::Blank => 0,
    }
}

struct Encoder<'a, N> {
    out: &'a mut Writer,
    names: &'a N,
}

impl<N: Names> Encoder<'_, N> {
    unsafe fn holds(&self, base: *const u8, field: &Field) -> bool {
        // SAFETY: garantido por quem chama.
        let other = |at: u16| unsafe { get::<u32>(base, at.into()) };
        match field.when {
            When::Always => true,
            When::Never => false,
            When::Is(at, v) => other(at) == v,
            When::IsNot(at, v) => other(at) != v,
            When::Has(at, bits) => other(at) & bits != 0,
            When::Lacks(at, bits) => other(at) & bits == 0,
            When::OneOf(at, set) => 1u32.checked_shl(other(at)).is_some_and(|bit| set & bit != 0),
            // SAFETY: idem.
            When::Known => self.names.known(unsafe { get(base, field.at.into()) }),
        }
    }

    unsafe fn fields(&mut self, base: *const u8, fields: &[Field]) {
        for f in fields {
            // SAFETY: garantido por quem chama; a tabela dá posições dentro da estrutura.
            unsafe {
                let at = base.add(f.at.into());
                let holds = self.holds(base, f);
                match f.shape {
                    Shape::One if !holds => {
                        self.out.u32(0);
                        if size(f.elem) == 8 {
                            self.out.u32(0);
                        }
                    }
                    Shape::One => self.one(at, f.elem),
                    Shape::Fixed(n) => self.list(at, n as usize, f.elem),
                    Shape::Const(v) => {
                        self.out.u32(v);
                    }
                    Shape::Null => {
                        self.out.none();
                    }
                    Shape::Ptr | Shape::Array(_) | Shape::Text | Shape::Texts(_) => {
                        let p: *const u8 = get(at, 0);
                        if p.is_null() || !holds {
                            self.out.none();
                            continue;
                        }
                        match f.shape {
                            Shape::Array(c) => self.list(p, count(base, c), f.elem),
                            Shape::Text => self.text(p),
                            Shape::Texts(c) => {
                                let n = count(base, c);
                                self.out.list(n);
                                (0..n).for_each(|i| self.text(get(p, 8 * i)));
                            }
                            _ => {
                                self.out.some();
                                self.one(p, f.elem);
                            }
                        }
                    }
                }
            }
        }
    }

    unsafe fn text(&mut self, p: *const u8) {
        // SAFETY: garantido por quem chama: texto terminado em zero.
        self.out.text(unsafe { core::ffi::CStr::from_ptr(p.cast()) });
    }

    unsafe fn list(&mut self, p: *const u8, n: usize, e: Elem) {
        // SAFETY: garantido por quem chama: `n` itens em `p`.
        unsafe {
            match e {
                Elem::Word(1) => {
                    self.out.bytes(core::slice::from_raw_parts(p, n));
                }
                Elem::Blank => {
                    self.out.list(n);
                }
                _ => {
                    self.out.list(n);
                    (0..n).for_each(|i| self.one(p.add(i * size(e)), e));
                }
            }
        }
    }

    unsafe fn one(&mut self, p: *const u8, e: Elem) {
        // SAFETY: garantido por quem chama.
        unsafe {
            match e {
                Elem::Word(8) | Elem::Id => {
                    self.out.u64(get(p, 0));
                }
                Elem::Layout => {
                    let layout: u32 = get(p, 0);
                    self.out.u32(if layout == PRESENT_SRC { GENERAL } else { layout });
                }
                Elem::Word(n) => {
                    self.out.u32(number(p, 0, n) as u32);
                }
                Elem::Object => {
                    let object: *const u64 = get(p, 0);
                    self.out.u64(if object.is_null() { 0 } else { object.read() });
                }
                Elem::New => {
                    let id = self.names.fresh();
                    p.cast_mut().cast::<u64>().write_unaligned(id);
                    self.out.u64(id);
                }
                Elem::Struct(i) | Elem::Partial(i) => {
                    let s = &STRUCTS[usize::from(i)];
                    let full = matches!(e, Elem::Struct(_));
                    if s.chain {
                        self.out.u32(get(p, 0));
                        self.chain(if full { s.next } else { s.next_partial }, get(p, NEXT), full, 0);
                    }
                    self.fields(p, if full { s.full } else { s.partial });
                }
                Elem::Blank => {}
            }
        }
    }

    /// Extensões de uma estrutura. As que o hospedeiro não conhece ficam de fora.
    unsafe fn chain(&mut self, known: Extensions, p: *const u8, full: bool, depth: usize) {
        // SAFETY: garantido por quem chama: lista de estruturas terminada em nulo.
        unsafe {
            let Some((p, kind, i)) = find(known, p) else {
                self.out.none();
                return;
            };
            if depth == MAX_CHAIN {
                self.out.none();
                return;
            }
            self.out.some().u32(kind);
            self.chain(known, get(p, NEXT), full, depth + 1);
            let s = &STRUCTS[usize::from(i)];
            self.fields(p, if full { s.full } else { s.partial });
        }
    }
}

/// Primeira extensão conhecida a partir de `p`: endereço, tipo e posição na tabela.
unsafe fn find(known: Extensions, mut p: *const u8) -> Option<(*const u8, u32, u16)> {
    for _ in 0..MAX_CHAIN {
        if p.is_null() {
            break;
        }
        // SAFETY: garantido por quem chama.
        let kind: u32 = unsafe { get(p, 0) };
        if let Some(&(_, i)) = known.iter().find(|k| k.0 == kind) {
            return Some((p, kind, i));
        }
        // SAFETY: idem.
        p = unsafe { get(p, NEXT) };
    }
    None
}

/// Escreve um pedido. `args` tem os argumentos da função em C, cada um em oito bytes, e os
/// identificadores novos já ficam guardados onde ela os devolve.
///
/// # Safety
/// Os argumentos precisam obedecer ao contrato da função do Vulkan, e cada `Object` precisa
/// apontar para algo que comece com o identificador.
pub unsafe fn request(c: &Command, args: &[u64], reply: bool, names: &impl Names, out: &mut Vec<u8>) {
    let mut w = Writer::default();
    w.u32(c.op).u32(reply.into());
    // SAFETY: garantido por quem chama.
    unsafe { Encoder { out: &mut w, names }.fields(args.as_ptr().cast(), c.request) };
    out.append(&mut w.finish());
}

/// Quantos bytes a resposta pode ocupar em listas cujo tamanho o programa escolhe.
///
/// # Safety
/// O mesmo de `request`.
pub unsafe fn reply_bytes(c: &Command, args: &[u64]) -> usize {
    let base = args.as_ptr().cast();
    c.reply
        .iter()
        .map(|f| match f.shape {
            // SAFETY: garantido por quem chama.
            Shape::Array(n) if args[usize::from(f.at) / 8] != 0 => {
                (unsafe { count(base, n) }).saturating_mul(size(f.elem) + 8)
            }
            _ => 0,
        })
        .fold(0, usize::saturating_add)
}

/// Zera os identificadores que `request` escolheu, quando a criação não deu certo.
///
/// # Safety
/// O mesmo de `request`.
pub unsafe fn forget(c: &Command, args: &[u64]) {
    let base: *const u8 = args.as_ptr().cast();
    for f in c.request.iter().filter(|f| matches!(f.elem, Elem::New)) {
        // SAFETY: garantido por quem chama.
        unsafe {
            let n = if let Shape::Array(n) = f.shape { count(base, n) } else { 1 };
            let p: *mut u64 = get(base, f.at.into());
            if !p.is_null() {
                p.write_bytes(0, n);
            }
        }
    }
}

/// Lê uma resposta e guarda na memória do programa o que ele pediu. Devolve o valor da função.
///
/// # Safety
/// O mesmo de `request`, com os mesmos argumentos.
pub unsafe fn answer(c: &Command, args: &[u64], data: &[u8]) -> Result<u64, Malformed> {
    let mut r = Reader(data);
    if r.u32()? != c.op {
        return Err(Malformed);
    }
    let result = match c.returns {
        0 => 0,
        // Os códigos de erro são negativos.
        4 => r.u32()? as i32 as u64,
        _ => r.u64()?,
    };
    // O espaço que o programa reservou, antes que a resposta mude as quantidades.
    let base: *const u8 = args.as_ptr().cast();
    let room = |f: &Field| match f.shape {
        // SAFETY: garantido por quem chama.
        Shape::Array(n) => unsafe { count(base, n) },
        _ => 0,
    };
    let room: Vec<usize> = c.reply.iter().map(room).collect();
    // SAFETY: garantido por quem chama.
    unsafe { read_fields(&mut r, base.cast_mut(), c.reply, Some(&room))? };
    Ok(result)
}

unsafe fn read_fields(
    r: &mut Reader,
    base: *mut u8,
    fields: &[Field],
    room: Option<&[usize]>,
) -> Result<(), Malformed> {
    for (i, f) in fields.iter().enumerate() {
        // SAFETY: garantido por quem chama; a tabela dá posições dentro da estrutura.
        unsafe {
            let at = base.add(f.at.into());
            match f.shape {
                Shape::One => read_one(r, at, f.elem)?,
                Shape::Fixed(n) => {
                    r.expect(n.into())?;
                    read_list(r, at, n as usize, f.elem)?;
                }
                Shape::Const(_) => r.skip(4)?,
                Shape::Ptr => {
                    if r.list(1)? == 1 {
                        read_one(r, target(at)?, f.elem)?;
                    }
                }
                Shape::Array(c) => {
                    let n = r.list(room.map_or_else(|| count(base, c), |room| room[i]))?;
                    if n > 0 {
                        read_list(r, target(at)?, n, f.elem)?;
                    }
                }
                // Nenhuma resposta traz estas formas.
                Shape::Text | Shape::Texts(_) | Shape::Null => return Err(Malformed),
            }
        }
    }
    Ok(())
}

/// Endereço guardado em um campo, que não pode ser nulo se a resposta traz algo para ele.
unsafe fn target(at: *const u8) -> Result<*mut u8, Malformed> {
    // SAFETY: garantido por quem chama.
    let p: *mut u8 = unsafe { get(at, 0) };
    if p.is_null() { Err(Malformed) } else { Ok(p) }
}

unsafe fn read_list(r: &mut Reader, p: *mut u8, n: usize, e: Elem) -> Result<(), Malformed> {
    // SAFETY: garantido por quem chama: há lugar para `n` itens.
    unsafe {
        if let Elem::Word(1) = e {
            let data = r.padded(n)?;
            p.copy_from_nonoverlapping(data.as_ptr(), n);
            return Ok(());
        }
        (0..n).try_for_each(|i| read_one(r, p.add(i * size(e)), e))
    }
}

unsafe fn read_one(r: &mut Reader, p: *mut u8, e: Elem) -> Result<(), Malformed> {
    // SAFETY: garantido por quem chama.
    unsafe {
        match e {
            Elem::Word(8) => p.cast::<u64>().write_unaligned(r.u64()?),
            Elem::Word(4) | Elem::Layout => p.cast::<u32>().write_unaligned(r.u32()?),
            Elem::Word(2) => p.cast::<u16>().write_unaligned(r.u32()? as u16),
            Elem::Word(_) => p.write(r.u32()? as u8),
            // Quem envia já sabe os identificadores.
            Elem::Object | Elem::Id | Elem::New => r.skip(8)?,
            Elem::Struct(i) | Elem::Partial(i) => {
                let s = &STRUCTS[usize::from(i)];
                if s.chain {
                    r.skip(4)?;
                    let known = if s.next.is_empty() { s.next_partial } else { s.next };
                    read_chain(r, known, get(p, NEXT), 0)?;
                }
                read_fields(r, p, s.full, None)?;
            }
            Elem::Blank => {}
        }
    }
    Ok(())
}

/// A resposta traz as mesmas extensões do pedido, na mesma ordem.
unsafe fn read_chain(r: &mut Reader, known: Extensions, p: *const u8, depth: usize) -> Result<(), Malformed> {
    if r.list(1)? == 0 {
        return Ok(());
    }
    // SAFETY: garantido por quem chama.
    unsafe {
        let (p, kind, i) = find(known, p).ok_or(Malformed)?;
        if r.u32()? != kind || depth == MAX_CHAIN {
            return Err(Malformed);
        }
        read_chain(r, known, get(p, NEXT), depth + 1)?;
        read_fields(r, p.cast_mut(), STRUCTS[usize::from(i)].full, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Id, NONE};
    use crate::{self as venus, table};
    use core::cell::Cell;
    use core::ptr::{from_mut, from_ref, null};

    /// Identificadores em sequência; só o 77 "existe".
    struct Ids(Cell<u64>);
    impl Names for Ids {
        fn fresh(&self) -> u64 {
            self.0.replace(self.0.get() + 1)
        }
        fn known(&self, id: u64) -> bool {
            id == 77
        }
    }

    fn words(data: &[u8]) -> Vec<u32> {
        data.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
    }

    fn encode(c: &Command, args: &[u64]) -> Vec<u32> {
        let mut out = Vec::new();
        // SAFETY: os testes montam as estruturas como em C.
        unsafe { request(c, args, false, &Ids(Cell::new(50)), &mut out) };
        words(&out)
    }

    fn by_hand(c: venus::Command) -> Vec<u32> {
        let mut out = Vec::new();
        c.append(&mut out, false);
        words(&out)
    }

    fn at<T>(v: &T) -> u64 {
        from_ref(v) as u64
    }

    const DEVICE: Id = Id(7);

    /// Início de uma estrutura.
    #[repr(C)]
    struct Head {
        kind: u32,
        next: *const u8,
    }
    fn head(kind: u32) -> Head {
        Head { kind, next: null() }
    }

    #[test]
    fn same_bytes_as_by_hand() {
        let device = at(&DEVICE);
        let new = Cell::new(0u64);

        #[repr(C)]
        struct Shader(Head, u32, usize, *const u8);
        let code = venus::VERTEX_SHADER;
        let info = Shader(head(16), 0, code.len(), code.as_ptr());
        assert_eq!(
            encode(&table::CREATE_SHADER_MODULE, &[device, at(&info), 0, at(&new)]),
            by_hand(venus::create_shader(DEVICE, Id(50), code)),
        );

        #[repr(C)]
        struct Image(Head, [u32; 13], *const u32, u32);
        // Lixo na lista de famílias, que não vale em uma imagem de uso exclusivo.
        let info = Image(head(14), [0, 1, 44, 64, 32, 1, 1, 1, 1, 0, 0x11, 0, 9], 8 as *const u32, 0);
        assert_eq!(
            encode(&table::CREATE_IMAGE, &[device, at(&info), 0, at(&new)]),
            by_hand(venus::create_image(DEVICE, Id(50), 64, 32)),
        );

        #[repr(C)]
        struct Range([u32; 3]);
        #[repr(C)]
        struct Layout(Head, u32, u32, *const u64, u32, *const Range);
        let range = Range([1, 0, 8]);
        let info = Layout(head(30), 0, 0, null(), 1, &range);
        assert_eq!(
            encode(&table::CREATE_PIPELINE_LAYOUT, &[device, at(&info), 0, at(&new)]),
            by_hand(venus::create_pipeline_layout(DEVICE, Id(50))),
        );

        #[repr(C)]
        struct Submit(Head, u32, *const u64, *const u32, u32, *const u64, u32, *const u64);
        let (queue, commands) = (Id(3), Id(4));
        let list = [at(&commands)];
        let info = Submit(head(4), 0, null(), null(), 1, list.as_ptr(), 0, null());
        assert_eq!(
            encode(&table::QUEUE_SUBMIT, &[at(&queue), 1, at(&info), 9]),
            by_hand(venus::submit(queue, commands, Id(9)))
        );

        assert_eq!(encode(&table::GET_FENCE_STATUS, &[device, 9]), by_hand(venus::fence_status(DEVICE, Id(9))));
        assert_eq!(new.get(), 50);
        assert_eq!(encode(&table::GET_FENCE_STATUS, &[0, 9]), by_hand(venus::fence_status(NONE, Id(9))));
    }

    #[test]
    fn device_and_extensions() {
        #[repr(C)]
        struct Queue(Head, [u32; 3], *const f32);
        #[repr(C)]
        struct Device(Head, u32, u32, *const Queue, u32, *const u8, u32, *const u8, *const u8);
        #[repr(C)]
        struct Features(Head, [u32; 15]);
        let mut features = Features(head(53), [0; 15]);
        features.1[12] = 1;
        // Uma extensão desconhecida no meio do caminho é omitida.
        let unknown = Head { kind: 0x7000_0000, next: from_ref(&features).cast() };
        let priority = 1.0f32;
        let queue = Queue(head(2), [0, 5, 1], &priority);
        let first = Head { kind: 3, next: from_ref(&unknown).cast() };
        let info = Device(first, 0, 1, &queue, 3, 8 as *const u8, 0, null(), null());
        let new = Cell::new(0u64);
        assert_eq!(
            encode(&table::CREATE_DEVICE, &[at(&DEVICE), at(&info), 0, at(&at(&new))]),
            by_hand(venus::create_device(DEVICE, NONE, 5)),
        );
    }

    #[test]
    fn ignored_fields_are_not_read() {
        #[repr(C)]
        struct Write(Head, u64, [u32; 4], *const [u64; 3], *const [u64; 3], *const u64);
        let bad = 8usize;
        let image = [0xdead, 77, 6];
        let info = Write(head(35), 4, [1, 0, 1, 1], &image, bad as _, bad as _);
        let got = encode(&table::UPDATE_DESCRIPTOR_SETS, &[at(&DEVICE), 1, at(&info), 0, 0]);
        // Uma imagem com o amostrador de lixo trocado por zero, e nenhuma das outras listas.
        assert_eq!(got[got.len() - 14..], [1, 0, 0, 0, 77, 0, 6, 0, 0, 0, 0, 0, 0, 0][..], "{got:?}");
    }

    #[test]
    fn answers_go_to_the_right_place() {
        #[repr(C)]
        struct Vulkan13(Head, [u32; 15]);
        #[repr(C)]
        struct Features(Head, [u32; 55]);
        let mut extra = Vulkan13(head(53), [0; 15]);
        let mut unknown = Head { kind: 0x7000_0000, next: from_mut(&mut extra).cast() };
        let mut all = Features(Head { kind: 1_000_059_000, next: from_mut(&mut unknown).cast() }, [0; 55]);
        let args = [at(&DEVICE), from_mut(&mut all) as u64];
        let c = &table::GET_PHYSICAL_DEVICE_FEATURES2;

        let mut w = Writer::default();
        w.u32(c.op).some().u32(1_000_059_000).some().u32(53).none();
        (0..15).for_each(|i| {
            w.u32(100 + i);
        });
        (0..55).for_each(|i| {
            w.u32(i);
        });
        let data = w.finish();
        // Uma resposta cortada em qualquer ponto é recusada.
        for end in 0..data.len() {
            // SAFETY: estruturas montadas como em C.
            assert!(unsafe { answer(c, &args, &data[..end]) }.is_err());
        }
        // SAFETY: idem.
        assert_eq!(unsafe { answer(c, &args, &data) }, Ok(0));
        assert_eq!((extra.1[0], extra.1[14], all.1[0], all.1[54]), (100, 114, 0, 54));
    }

    #[test]
    fn lists_never_pass_the_room_given() {
        let n = Cell::new(0u32);
        let mut list = [0u32; 3];
        let args = [at(&DEVICE), at(&n), list.as_mut_ptr() as u64];
        let c = &table::GET_PHYSICAL_DEVICE_CALIBRATEABLE_TIME_DOMAINS_KHR;
        for (count, ok) in [(2, true), (3, false)] {
            n.set(2);
            let mut w = Writer::default();
            w.u32(c.op).u32(5).some().u32(count).list(count as usize).all(&[1; 3][..count as usize]);
            // SAFETY: estruturas montadas como em C.
            assert_eq!(unsafe { answer(c, &args, &w.finish()) }.is_ok(), ok);
        }
        assert_eq!(list, [1, 1, 0]);
    }

    #[test]
    fn failed_creation_leaves_no_handle() {
        let mut new = [9u64; 3];
        let info = [0u64, 0, 0, 0, 2];
        let args = [at(&DEVICE), 0, 2, at(&info), 0, new.as_mut_ptr() as u64];
        // SAFETY: estruturas montadas como em C.
        unsafe { forget(&table::CREATE_COMPUTE_PIPELINES, &args) };
        assert_eq!(new, [0, 0, 9]);
    }
}
