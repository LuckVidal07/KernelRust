//! Tipos em tempo de execução: `dynamic_cast` e `typeid`.

use crate::*;
use alloc::string::String;
use apoio::cstr;
use core::arch::global_asm;
use core::sync::atomic::{AtomicPtr, Ordering};

/// Descrição da classe completa, antes da tabela virtual. As posições são relativas à
/// imagem.
#[repr(C)]
struct Locator {
    signature: u32,
    /// Distância da tabela virtual ao início do objeto completo.
    offset: u32,
    constructor_offset: u32,
    kind: u32,
    hierarchy: u32,
    own: u32,
}
#[repr(C)]
struct Hierarchy {
    signature: u32,
    attributes: u32,
    count: u32,
    bases: u32,
}
#[repr(C)]
struct Base {
    kind: u32,
    /// Quantas das seguintes são bases desta.
    contained: u32,
    member: i32,
    virtual_table: i32,
    virtual_offset: i32,
    attributes: u32,
}
/// Não acessível a partir da classe completa, ou presente mais de uma vez nela.
const HIDDEN: u32 = 1;
const AMBIGUOUS: u32 = 2;

struct Object {
    start: usize,
    locator: *const Locator,
    image: usize,
}
impl Object {
    /// `p` aponta para um ponteiro de tabela virtual.
    unsafe fn new(p: usize) -> Self {
        // SAFETY: objeto e tabelas gerados pelo compilador.
        unsafe {
            let locator = (p as *const *const *const Locator).read().sub(1).read();
            let l = &*locator;
            let moved = match l.constructor_offset {
                0 => 0,
                at => ((p - at as usize) as *const i32).read(),
            };
            let start = (p - l.offset as usize).wrapping_sub(moved as usize);
            Self { start, locator, image: locator as usize - l.own as usize }
        }
    }
    unsafe fn at<T>(&self, rva: u32) -> &T {
        // SAFETY: idem.
        unsafe { &*((self.image + rva as usize) as *const T) }
    }
    fn count(&self) -> usize {
        // SAFETY: idem.
        unsafe { self.at::<Hierarchy>((*self.locator).hierarchy).count as usize }
    }
    fn base(&self, i: usize) -> &Base {
        // SAFETY: idem; `i` é menor que `count`.
        unsafe {
            let list = self.at::<Hierarchy>((*self.locator).hierarchy).bases;
            self.at(*self.at::<u32>(list + 4 * i as u32))
        }
    }
    fn is(&self, b: &Base, name: &[u8]) -> bool {
        // SAFETY: idem.
        unsafe { cstr((self.image as *const u8).add(b.kind as usize + 16)) == name }
    }
    fn address(&self, b: &Base) -> usize {
        let mut p = self.start.wrapping_add_signed(b.member as isize);
        if b.virtual_table >= 0 {
            // SAFETY: idem.
            unsafe {
                let table = self.start + b.virtual_table as usize;
                let entry = ((table as *const usize).read() + b.virtual_offset as usize) as *const i32;
                p = p.wrapping_add_signed(b.virtual_table as isize + entry.read() as isize);
            }
        }
        p
    }
}

/// `dynamic_cast`. `delta` é onde fica o ponteiro da tabela virtual no tipo de origem.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __RTDynamicCast(
    p: usize,
    delta: i32,
    source: *const u8,
    target: *const u8,
    reference: i32,
) -> usize {
    if p == 0 {
        return 0;
    }
    // SAFETY: contrato entre o compilador e a biblioteca.
    unsafe {
        let object = Object::new(p);
        let own = p.wrapping_sub(delta as usize);
        let (source, target) = (cstr(source.add(16)), cstr(target.add(16)));
        let found = |i: usize| object.is(object.base(i), target);
        // Primeiro, uma classe que contém esta mesma parte do objeto.
        for i in (0..object.count()).filter(|&i| found(i)) {
            let inside = i..=i + object.base(i).contained as usize;
            if inside
                .map(|k| object.base(k))
                .any(|b| b.attributes & HIDDEN == 0 && object.is(b, source) && object.address(b) == own)
            {
                return object.address(object.base(i));
            }
        }
        // Depois, outra parte acessível e única do objeto completo.
        for b in (0..object.count()).filter(|&i| found(i)).map(|i| object.base(i)) {
            if b.attributes & (HIDDEN | AMBIGUOUS) == 0 {
                return object.address(b);
            }
        }
    }
    if reference != 0 {
        // SAFETY: tabelas abaixo.
        unsafe { throw(&raw const fusao_bad_cast, c"Bad dynamic_cast!".as_ptr().cast()) }
    }
    0
}
/// `dynamic_cast<void*>`: o objeto completo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __RTCastToVoid(p: usize) -> usize {
    // SAFETY: idem.
    if p == 0 { 0 } else { unsafe { Object::new(p).start } }
}
/// `typeid` de um objeto.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __RTtypeid(p: usize) -> *const u8 {
    // SAFETY: idem.
    unsafe {
        if p == 0 {
            throw(&raw const fusao_bad_typeid, c"Attempted a typeid of nullptr pointer!".as_ptr().cast());
        }
        let object = Object::new(p);
        object.at::<u8>((*object.locator).kind)
    }
}

// Exceções da biblioteca padrão que nascem aqui, com tudo o que `catch` e `typeid` leem.
// Cada objeto tem 24 bytes: tabela virtual, texto e se ele deve ser liberado. Aqui o texto
// é fixo, então copiar os bytes basta e não há o que destruir.
//
// `fusao_kind` cria a descrição de um tipo, e `fusao_class`, as tabelas de uma classe que
// deriva de `std::exception`, direto ou por meio de outra.
global_asm!(
    r#"
.macro fusao_kind label, name
    .p2align 3
\label\()_type:
    .quad 0, 0
    .asciz "\name"
    .p2align 2
\label\()_catchable:
    .long 0, \label\()_type@IMGREL, 0, -1, 0, 24, 0
.endm
.macro fusao_base label, kind, contained
\label:
    .long \kind\()_type@IMGREL, \contained, 0, -1, 0, 0
.endm
.macro fusao_class label, name, middle
    fusao_kind \label, "\name"
    .ifb \middle
        fusao_base \label\()_base, \label, 1
    .else
        fusao_base \label\()_base, \label, 2
        fusao_base \label\()_middle, \middle, 1
    .endif
\label\()_bases:
    .long \label\()_base@IMGREL
    .ifnb \middle
        .long \label\()_middle@IMGREL
    .endif
    .long fusao_exception_base@IMGREL
\label\()_hierarchy:
    .long 0, 0, (\label\()_hierarchy - \label\()_bases) / 4, \label\()_bases@IMGREL
\label\()_locator:
    .long 1, 0, 0, \label\()_type@IMGREL, \label\()_hierarchy@IMGREL, \label\()_locator@IMGREL
\label\()_catchables:
    .long (\label\()_hierarchy - \label\()_bases) / 4, \label\()_catchable@IMGREL
    .ifnb \middle
        .long \middle\()_catchable@IMGREL
    .endif
    .long fusao_exception_catchable@IMGREL
    .p2align 3
.globl \label
\label:
    .quad \label\()_locator, {destroy}, {what}
    .long 0, 0, 0, \label\()_catchables@IMGREL
.endm
.section .data$fusao_rtti, "dw"
fusao_kind fusao_exception, ".?AVexception@std@@"
fusao_kind fusao_logic, ".?AVlogic_error@std@@"
fusao_kind fusao_runtime, ".?AVruntime_error@std@@"
fusao_base fusao_exception_base, fusao_exception, 0
fusao_class fusao_bad_cast, ".?AVbad_cast@std@@"
fusao_class fusao_bad_typeid, ".?AVbad_typeid@std@@"
fusao_class fusao_bad_exception, ".?AVbad_exception@std@@"
fusao_class fusao_bad_alloc, ".?AVbad_alloc@std@@"
fusao_class fusao_bad_function_call, ".?AVbad_function_call@std@@"
fusao_class fusao_length_error, ".?AVlength_error@std@@", fusao_logic
fusao_class fusao_out_of_range, ".?AVout_of_range@std@@", fusao_logic
fusao_class fusao_invalid_argument, ".?AVinvalid_argument@std@@", fusao_logic
fusao_class fusao_overflow_error, ".?AVoverflow_error@std@@", fusao_runtime
fusao_class fusao_range_error, ".?AVrange_error@std@@", fusao_runtime
.text
"#,
    destroy = sym destroy,
    what = sym what,
);
/// Descrição da classe, tabela virtual e descrição do lançamento, em sequência.
#[repr(C)]
pub struct Class {
    locator: usize,
    functions: [usize; 2],
    throw: [u32; 4],
}
unsafe extern "C" {
    static fusao_bad_cast: Class;
    static fusao_bad_typeid: Class;
    pub static fusao_bad_exception: Class;
    pub static fusao_bad_alloc: Class;
    pub static fusao_bad_function_call: Class;
    pub static fusao_length_error: Class;
    pub static fusao_out_of_range: Class;
    pub static fusao_invalid_argument: Class;
    pub static fusao_overflow_error: Class;
    pub static fusao_range_error: Class;
}
#[repr(C)]
struct Exception {
    functions: *const [usize; 2],
    what: *const u8,
    owned: bool,
}
unsafe extern "C" fn destroy(e: *mut Exception, flags: u32) -> *mut Exception {
    if flags & 1 != 0 {
        // SAFETY: `delete` de um objeto alocado com `new`, que usa `malloc`.
        unsafe { free(e.cast()) };
    }
    e
}
unsafe extern "C" fn what(e: *const Exception) -> *const u8 {
    // SAFETY: objeto desta classe.
    unsafe { (*e).what }
}
/// `text` precisa durar para sempre.
pub unsafe fn throw(class: *const Class, text: *const u8) -> ! {
    // SAFETY: tabelas acima; o objeto vive na pilha, que o `catch` ainda não abandonou.
    unsafe {
        let mut e = Exception { functions: &raw const (*class).functions, what: text, owned: false };
        cxx::_CxxThrowException(&raw mut e as usize, (&raw const (*class).throw).cast())
    }
}

// ---- type_info ----

/// `type_info` depois do ponteiro da tabela virtual.
#[repr(C)]
pub struct Data {
    /// Nome legível, criado quando pedido.
    name: AtomicPtr<u8>,
    /// Ponto e nome interno do tipo, terminado em zero.
    raw: [u8; 1],
}
unsafe fn raw<'a>(d: *const Data) -> &'a [u8] {
    // SAFETY: contrato de quem chama.
    unsafe { cstr((&raw const (*d).raw).cast()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __std_type_info_compare(a: *const Data, b: *const Data) -> i32 {
    // SAFETY: contrato entre o compilador e a biblioteca.
    if a == b { 0 } else { unsafe { raw(a).cmp(raw(b)) as i32 } }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __std_type_info_hash(d: *const Data) -> usize {
    // SAFETY: idem.
    let name = unsafe { raw(d) };
    let h =
        name.iter().skip(1).fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    (h ^ h >> 32) as usize
}
/// Nomes de classes, estruturas e enumerações simples e dos tipos básicos. Os outros ficam
/// como o compilador os escreve.
fn readable(raw: &str) -> Option<String> {
    let name = raw.strip_prefix('.')?;
    let kinds = [("?AV", "class "), ("?AU", "struct "), ("?AT", "union "), ("?AW4", "enum ")];
    if let Some((rest, kind)) = kinds.iter().find_map(|(p, k)| Some((name.strip_prefix(p)?, k))) {
        let path = rest.strip_suffix("@@")?;
        if path.contains(['?', '$']) {
            return None;
        }
        let mut out = String::from(*kind);
        for (i, part) in path.rsplit('@').enumerate() {
            // Um só dígito repete uma parte anterior.
            if part.is_empty() || part.as_bytes()[0].is_ascii_digit() {
                return None;
            }
            out += if i > 0 { "::" } else { "" };
            out += part;
        }
        return Some(out);
    }
    let basic = [
        ("X", "void"),
        ("_N", "bool"),
        ("D", "char"),
        ("C", "signed char"),
        ("E", "unsigned char"),
        ("F", "short"),
        ("G", "unsigned short"),
        ("H", "int"),
        ("I", "unsigned int"),
        ("J", "long"),
        ("K", "unsigned long"),
        ("_J", "__int64"),
        ("_K", "unsigned __int64"),
        ("_W", "wchar_t"),
        ("M", "float"),
        ("N", "double"),
        ("O", "long double"),
    ];
    basic.iter().find(|b| b.0 == name).map(|b| b.1.into())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __std_type_info_name(d: *const Data, _list: usize) -> *const u8 {
    // SAFETY: idem.
    unsafe {
        let known = (*d).name.load(Ordering::Acquire);
        if !known.is_null() {
            return known;
        }
        let raw = raw(d);
        let text = core::str::from_utf8(raw).ok().and_then(readable);
        let text = text.as_ref().map_or(raw.get(1..).unwrap_or(raw), |t| t.as_bytes());
        let new = calloc(text.len() + 1, 1);
        if new.is_null() {
            return (&raw const (*d).raw).cast();
        }
        new.copy_from_nonoverlapping(text.as_ptr(), text.len());
        match (*d).name.compare_exchange(null_mut(), new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => new,
            Err(other) => {
                free(new);
                other
            }
        }
    }
}
/// Os nomes duram até o fim do programa.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_destroy_list(_list: usize) {}
