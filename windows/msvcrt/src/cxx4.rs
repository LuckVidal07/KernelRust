//! O formato compacto das tabelas de exceções de C++ (`__CxxFrameHandler4`), que o Visual
//! C++ gera desde 2019. O conteúdo é quase o mesmo do antigo, em números de tamanho
//! variável. Cada bloco `catch` tem as suas próprias tabelas.

use crate::cxx::{Action, CatchBlock, Image, Tables, TryBlock, handle};
use apoio::seh::{Context, Dispatcher, Record};

/// Bits do primeiro byte: o que existe e as marcas da função.
const IS_CATCH: u8 = 1;
/// O código foi dividido em pedaços, cada um com seu mapa de posições.
const SEPARATED: u8 = 2;
const HAS_FLAGS: u8 = 4;
const HAS_UNWIND: u8 = 8;
const HAS_TRIES: u8 = 0x10;
const ONLY_CXX: u8 = 0x20;
const NO_EXCEPT: u8 = 0x40;

/// Lê uma tabela em sequência.
struct Reader(*const u8);
impl Reader {
    fn byte(&mut self) -> u8 {
        // SAFETY: tabela gerada pelo compilador, lida pela sua descrição.
        unsafe {
            let v = self.0.read();
            self.0 = self.0.add(1);
            v
        }
    }
    fn word(&mut self) -> u32 {
        u32::from_le_bytes(core::array::from_fn(|_| self.byte()))
    }
    /// Os bits baixos do primeiro byte dizem o tamanho: 0, 01, 011, 0111 e 1111 para um a
    /// cinco bytes.
    fn number(&mut self) -> u32 {
        let first = self.byte();
        let extra = (first & 15).trailing_ones();
        if extra == 4 {
            return self.word();
        }
        let more = (0..extra).fold(0, |v, i| v | u32::from(self.byte()) << (8 * i));
        u32::from(first >> (extra + 1)) | more << (7 - extra)
    }
}

struct Compact {
    header: u8,
    image: Image,
    /// Início da função ou pedaço de função, relativo à imagem.
    begin: u32,
    unwind_map: u32,
    try_map: u32,
    ip_map: u32,
    /// Onde um bloco `catch` guarda o quadro da função dona.
    parent: u32,
}
impl Compact {
    fn read(image: Image, at: u32, begin: u32) -> Self {
        let mut r = Reader(image.at(at));
        let header = r.byte();
        if header & HAS_FLAGS != 0 {
            r.number();
        }
        let unwind_map = if header & HAS_UNWIND != 0 { r.word() } else { 0 };
        let try_map = if header & HAS_TRIES != 0 { r.word() } else { 0 };
        let mut ip_map = r.word();
        let parent = if header & IS_CATCH != 0 { r.number() } else { 0 };
        if header & SEPARATED != 0 {
            let mut pieces = Reader(image.at(ip_map));
            let count = pieces.number();
            ip_map = (0..count)
                .map(|_| (pieces.word(), pieces.word()))
                .find_map(|(start, map)| (start == begin).then_some(map))
                .unwrap_or(0);
        }
        Self { header, image, begin, unwind_map, try_map, ip_map, parent }
    }
    /// Lê uma tabela que começa pela contagem.
    fn table(&self, at: u32) -> (u32, Reader) {
        if at == 0 {
            return (0, Reader(core::ptr::null()));
        }
        let mut r = Reader(self.image.at(at));
        (r.number(), r)
    }
}
impl Tables for Compact {
    fn only_cxx(&self) -> bool {
        self.header & ONLY_CXX != 0
    }
    fn no_except(&self) -> bool {
        self.header & NO_EXCEPT != 0
    }
    fn state(&self, rva: u32) -> i32 {
        let (count, mut r) = self.table(self.ip_map);
        let (mut at, mut state) = (self.begin, -1);
        for _ in 0..count {
            at += r.number();
            if at > rva {
                break;
            }
            state = r.number() as i32 - 1;
        }
        state
    }
    /// Cada item diz a que distância, em bytes, está o do próximo estado. Os itens são
    /// lidos do primeiro ao pedido, e depois de novo até o que está naquela posição.
    fn leave(&self, state: i32) -> Option<(i32, Action)> {
        let (count, mut r) = self.table(self.unwind_map);
        if !(0..count as i32).contains(&state) {
            return None;
        }
        let first = r.0;
        let next = |r: &mut Reader| {
            let head = r.number();
            let action = match head & 3 {
                0 => Action::Nothing,
                3 => Action::Funclet(r.word()),
                kind => Action::Destroy(r.word(), r.number(), kind == 2),
            };
            (head >> 2, action)
        };
        for _ in 0..state {
            next(&mut r);
        }
        let at = r.0;
        let (back, action) = next(&mut r);
        let target = at.wrapping_sub(back as usize);
        if target < first || back == 0 {
            return Some((-1, action));
        }
        let mut to = 0;
        r.0 = first;
        while r.0 < target {
            next(&mut r);
            to += 1;
        }
        Some((to, action))
    }
    fn try_block(&self, i: usize) -> Option<TryBlock> {
        let (count, mut r) = self.table(self.try_map);
        if i >= count as usize {
            return None;
        }
        let mut item = || {
            let [low, high, catch_high] = core::array::from_fn(|_| r.number() as i32);
            let map = r.word();
            TryBlock { low, high, catch_high, count: self.table(map).0, handlers: map }
        };
        for _ in 0..i {
            item();
        }
        Some(item())
    }
    fn catch_block(&self, t: &TryBlock, i: usize) -> Option<CatchBlock> {
        /// Bits do primeiro byte de cada bloco; os dois últimos contam os endereços.
        const ADJECTIVES: u8 = 1;
        const TYPE: u8 = 2;
        const OBJECT: u8 = 4;
        const FROM_IMAGE: u8 = 8;
        if i >= t.count as usize {
            return None;
        }
        let (_, mut r) = self.table(t.handlers);
        let mut c = CatchBlock::default();
        for _ in 0..=i {
            let header = r.byte();
            let has = |bit| header & bit != 0;
            c = CatchBlock::default();
            c.adjectives = if has(ADJECTIVES) { r.number() } else { 0 };
            c.kind = if has(TYPE) { r.word() } else { 0 };
            c.object = if has(OBJECT) { r.number() as i32 } else { 0 };
            c.handler = r.word();
            c.choices = usize::from(header >> 4 & 3).min(2);
            for next in &mut c.next[..c.choices] {
                let rva = if has(FROM_IMAGE) { r.word() } else { self.begin + r.number() };
                *next = self.image.0 + u64::from(rva);
            }
        }
        Some(c)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn __CxxFrameHandler4(
    r: *mut Record,
    frame: u64,
    _: *mut Context,
    d: *mut Dispatcher,
) -> i32 {
    // SAFETY: ponteiros da busca da `ntdll`; tabelas geradas pelo compilador.
    unsafe {
        let d = &*d;
        let tables = Compact::read(Image(d.image), d.data.read(), (*d.function).begin);
        // Os estados de um bloco `catch` são só dele, mas os dados ficam no quadro da
        // função dona.
        let catch = tables.header & IS_CATCH != 0;
        let parent = if catch { ((frame + u64::from(tables.parent)) as *const u64).read() } else { frame };
        handle(&tables, parent, None, r, frame, d)
    }
}
