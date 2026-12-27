//! Exceções de C++ no formato da Microsoft para x64 (`throw`, `catch` e destrutores).
//!
//! As tabelas são as que o Clang também gera para este alvo (`FuncInfo` 0x19930522), e os
//! nomes dos campos seguem os do LLVM. Cada função divide seu corpo em estados numerados;
//! a tabela diz como sair de cada um e quais trechos têm `catch`. Os blocos `catch` e as
//! limpezas são funções à parte ("funclets"), que recebem o quadro da função dona em RDX.
//!
//! O bloco `catch` roda antes de a pilha ser abandonada, porque o objeto lançado ainda
//! está nela. `RtlUnwindEx` faz isso ao receber o código `UNWIND_CONSOLIDATE`.
//!
//! O formato compacto, mais novo, está em `cxx4`; o tratamento é o mesmo para os dois.

use crate::*;
use apoio::seh::{Context, Dispatcher, Record, answer};
use core::arch::global_asm;
use core::ptr::null;
use core::sync::atomic::{AtomicUsize, Ordering};
use ntabi::{record, status};

pub const CODE: u32 = 0xe06d_7363;
const MAGIC: u32 = 0x1993_0520;

#[repr(C)]
struct FuncInfo {
    /// Os três bits altos são outras marcas.
    magic: u32,
    max_state: u32,
    unwind_map: u32,
    try_blocks: u32,
    try_map: u32,
    ip_states: u32,
    ip_map: u32,
    unwind_help: i32,
    types: u32,
    flags: u32,
}
impl FuncInfo {
    fn version(&self) -> u32 {
        (self.magic & 0x1fff_ffff).wrapping_sub(MAGIC)
    }
}
/// Bits de `flags`: só pega exceções de C++; não deixa nenhuma sair (`noexcept`).
const ONLY_CXX: u32 = 1;
const NO_EXCEPT: u32 = 4;

#[repr(C)]
struct Unwind {
    to: i32,
    action: u32,
}
/// Estados de um trecho com `catch`, os dos seus blocos e quais são eles.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TryBlock {
    pub low: i32,
    pub high: i32,
    pub catch_high: i32,
    pub count: u32,
    pub handlers: u32,
}
#[repr(C)]
struct OldCatch {
    adjectives: u32,
    kind: u32,
    /// Onde a função guarda a variável do `catch`; zero se não houver.
    object: i32,
    handler: u32,
    /// Onde o funclet guarda o quadro da função dona.
    parent: u32,
}
#[repr(C)]
struct IpState {
    ip: u32,
    state: i32,
}
/// Um bloco `catch`, nos dois formatos.
#[derive(Clone, Copy, Default)]
pub struct CatchBlock {
    pub adjectives: u32,
    pub kind: u32,
    pub object: i32,
    pub handler: u32,
    /// Endereços onde continuar. Se houver algum, o bloco devolve a posição de um deles, e
    /// não um endereço.
    pub next: [u64; 2],
    pub choices: usize,
}
/// Como sair de um estado.
pub enum Action {
    Nothing,
    Funclet(u32),
    /// Destrutor, onde está o objeto no quadro e se lá há só um ponteiro para ele.
    Destroy(u32, u32, bool),
}
/// As tabelas de uma função, em qualquer dos formatos.
pub trait Tables {
    /// Só pega exceções de C++; não deixa nenhuma sair.
    fn only_cxx(&self) -> bool;
    fn no_except(&self) -> bool;
    /// Estado em uma posição do código.
    fn state(&self, rva: u32) -> i32;
    /// Próximo estado e o que fazer antes.
    fn leave(&self, state: i32) -> Option<(i32, Action)>;
    fn try_block(&self, i: usize) -> Option<TryBlock>;
    fn catch_block(&self, t: &TryBlock, i: usize) -> Option<CatchBlock>;
}

struct Old<'a> {
    info: &'a FuncInfo,
    image: Image,
}
impl Old<'_> {
    fn catches(&self, t: &TryBlock) -> &[OldCatch] {
        // SAFETY: tabela gerada pelo compilador.
        unsafe { self.image.list(t.handlers, t.count) }
    }
}
impl Tables for Old<'_> {
    fn only_cxx(&self) -> bool {
        self.info.version() == 2 && self.info.flags & ONLY_CXX != 0
    }
    fn no_except(&self) -> bool {
        self.info.version() == 2 && self.info.flags & NO_EXCEPT != 0
    }
    fn state(&self, rva: u32) -> i32 {
        // SAFETY: idem.
        let map: &[IpState] = unsafe { self.image.list(self.info.ip_map, self.info.ip_states) };
        match map.partition_point(|e| e.ip <= rva) {
            0 => -1,
            i => map[i - 1].state,
        }
    }
    fn leave(&self, state: i32) -> Option<(i32, Action)> {
        // SAFETY: idem.
        let map: &[Unwind] = unsafe { self.image.list(self.info.unwind_map, self.info.max_state) };
        let e = map.get(usize::try_from(state).ok()?)?;
        Some((e.to, if e.action == 0 { Action::Nothing } else { Action::Funclet(e.action) }))
    }
    fn try_block(&self, i: usize) -> Option<TryBlock> {
        // SAFETY: idem.
        unsafe { self.image.list(self.info.try_map, self.info.try_blocks) }.get(i).copied()
    }
    fn catch_block(&self, t: &TryBlock, i: usize) -> Option<CatchBlock> {
        let c = self.catches(t).get(i)?;
        let &OldCatch { adjectives, kind, object, handler, .. } = c;
        Some(CatchBlock { adjectives, kind, object, handler, ..CatchBlock::default() })
    }
}

#[repr(C)]
pub struct ThrowInfo {
    attributes: u32,
    pub destructor: u32,
    compatible: u32,
    types: u32,
}
#[repr(C)]
pub struct Catchable {
    properties: u32,
    kind: u32,
    member: i32,
    virtual_table: i32,
    virtual_offset: i32,
    pub size: u32,
    pub copy: u32,
}
impl ThrowInfo {
    /// O próprio tipo lançado, antes das suas bases.
    pub unsafe fn first(own: *const Self, image: Image) -> *const Catchable {
        // SAFETY: tabela gerada pelo compilador na imagem.
        unsafe { image.at(image.at::<u32>((*own).types).add(1).read()) }
    }
}
/// Em `adjectives`, e os dois primeiros também em `attributes`.
const CONST: u32 = 1;
const VOLATILE: u32 = 2;
const REFERENCE: u32 = 8;
/// Em `properties`.
const SIMPLE: u32 = 1;
const ONLY_REFERENCE: u32 = 2;
const VIRTUAL_BASE: u32 = 4;

/// As tabelas usam posições relativas à imagem.
#[derive(Clone, Copy)]
pub struct Image(pub u64);
impl Image {
    pub fn at<T>(self, rva: u32) -> *const T {
        (self.0 + u64::from(rva)) as *const T
    }
    unsafe fn list<'a, T>(self, rva: u32, count: u32) -> &'a [T] {
        if count == 0 {
            return &[];
        }
        // SAFETY: tabela gerada pelo compilador na imagem.
        unsafe { core::slice::from_raw_parts(self.at(rva), count as usize) }
    }
    /// Texto que identifica um tipo, depois de dois ponteiros.
    unsafe fn type_name<'a>(self, rva: u32) -> &'a [u8] {
        // SAFETY: idem.
        unsafe { cstr(self.at::<u8>(rva).add(16)) }
    }
}
use apoio::cstr;

/// Um bloco `catch` em execução. Fica na pilha, em lista por thread, do mais interno ao
/// mais externo.
#[repr(C)]
struct Catch {
    /// Quadro da função que tem o `catch` e o estado em que ela está enquanto ele roda.
    frame: u64,
    state: i32,
    thrown: *mut Record,
    outer: *mut Catch,
}

fn catches() -> *mut *mut Catch {
    thread_field(teb_at::CATCHES)
}

/// Esquece os `catch` cujos quadros ficaram abaixo de `sp`, abandonados por `longjmp`.
pub unsafe extern "C" fn abandon(sp: usize) {
    // SAFETY: a lista só tem itens ainda na pilha.
    unsafe {
        let list = catches();
        while !(*list).is_null() && (*list as usize) < sp {
            *list = (**list).outer;
        }
    }
}

struct Thrown {
    object: usize,
    info: *const ThrowInfo,
    image: Image,
}

/// Dados de uma exceção, se ela for de C++.
unsafe fn thrown(r: *const Record) -> Option<Thrown> {
    // SAFETY: registro válido.
    let r = unsafe { &*r };
    let ours = r.code == CODE && r.count == 4 && (r.parameters[0] as u32).wrapping_sub(MAGIC) <= 2;
    (ours && r.parameters[2] != 0).then(|| Thrown {
        object: r.parameters[1],
        info: r.parameters[2] as *const ThrowInfo,
        image: Image(r.parameters[3] as u64),
    })
}

/// O `catch` terminou: destrói o objeto, a menos que `next` o esteja relançando ou que um
/// `catch` mais externo ainda o use.
unsafe fn release(c: &Catch, next: Option<usize>) {
    // SAFETY: registros e lista ainda na pilha; destrutor indicado pelo compilador.
    unsafe {
        let Some(t) = thrown(c.thrown) else { return };
        let mut outer = c.outer;
        while !outer.is_null() {
            if thrown((*outer).thrown).is_some_and(|o| o.object == t.object) {
                return;
            }
            outer = (*outer).outer;
        }
        if next != Some(t.object) && (*t.info).destructor != 0 {
            let f: unsafe extern "system" fn(usize) = core::mem::transmute(t.image.at::<u8>((*t.info).destructor));
            f(t.object);
        }
    }
}

global_asm!(
    r#"
// fusao_call_catch(bloco, quadro da função dona, Catch): devolve onde continuar.
.p2align 4
.seh_proc fusao_call_catch
fusao_call_catch:
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov [rsp + 0x20], r8
    call rcx
    nop
    add rsp, 0x28
    ret
    .seh_handler {left}, @unwind, @except
.seh_endproc
"#,
    left = sym left,
);
unsafe extern "system" {
    fn fusao_call_catch(block: u64, parent: u64, c: *mut Catch) -> usize;
}

/// Outra exceção saiu de dentro de um `catch`.
unsafe extern "system" fn left(r: *mut Record, frame: u64, _: *mut Context, _: *mut Dispatcher) -> i32 {
    // SAFETY: `frame` é o de `fusao_call_catch`, que guardou ali o seu `Catch`.
    unsafe {
        if (*r).flags & record::UNWIND != 0 {
            let c = ((frame + 0x20) as *const *mut Catch).read();
            let next = ours(r).then(|| thrown((*r).parameters[RECORD] as *const Record)).flatten();
            catches().write((*c).outer);
            // A função dona é o próximo quadro de C++ a ser desfeito, e o endereço em
            // que ela parou não diz mais o seu estado.
            thread_field::<u64>(teb_at::PENDING_FRAME).write((*c).frame);
            thread_field::<i64>(teb_at::PENDING_STATE).write((*c).state.into());
            release(&*c, next.map(|t| t.object));
        }
    }
    answer::CONTINUE_SEARCH
}

/// Parâmetros do registro com que `catch` desfaz a pilha.
const RUN: usize = 0;
const BLOCK: usize = 1;
const PARENT: usize = 2;
const FRAME: usize = 3;
const RECORD: usize = 4;
const LOW: usize = 5;
const OUTER: usize = 6;
const CHOICES: usize = 7;
const NEXT: usize = 8;

unsafe fn ours(r: *const Record) -> bool {
    // SAFETY: registro válido.
    unsafe { (*r).code == status::UNWIND_CONSOLIDATE && (*r).parameters[RUN] == run_catch as *const () as usize }
}

/// Chamada por `RtlRestoreContext`, já com os outros quadros desfeitos.
unsafe extern "system" fn run_catch(r: *mut Record) -> usize {
    // SAFETY: registro montado em `handle`.
    unsafe {
        let p = (*r).parameters;
        abandon(p[FRAME]);
        let mut c = Catch {
            frame: p[FRAME] as u64,
            state: p[OUTER] as i32,
            thrown: p[RECORD] as *mut Record,
            outer: *catches(),
        };
        let own = &raw mut c;
        catches().write(own);
        if thrown(c.thrown).is_some() {
            let uncaught = uncaught();
            uncaught.write((uncaught.read() - 1).max(0));
        }
        let next = fusao_call_catch(p[BLOCK] as u64, p[PARENT] as u64, own);
        catches().write((*own).outer);
        release(&*own, None);
        if next < p[CHOICES] { p[NEXT + next] } else { next }
    }
}

/// Estado da função no quadro `frame`.
unsafe fn state(tables: &impl Tables, d: &Dispatcher, frame: u64, unwinding: bool) -> i32 {
    // SAFETY: campos do TEB e lista desta thread.
    unsafe {
        if unwinding && thread_field::<u64>(teb_at::PENDING_FRAME).replace(0) == frame {
            return thread_field::<i64>(teb_at::PENDING_STATE).read() as i32;
        }
        let mut c = *catches();
        while !c.is_null() {
            if (*c).frame == frame {
                return (*c).state;
            }
            c = (*c).outer;
        }
    }
    tables.state((d.pc - d.image) as u32)
}

/// Executa as limpezas de `from` até o primeiro estado aceito por `stop`.
unsafe fn clean(tables: &impl Tables, image: Image, parent: u64, from: i32, stop: impl Fn(i32) -> bool) {
    let mut s = from;
    while !stop(s)
        && let Some((to, action)) = tables.leave(s)
    {
        // SAFETY: funclets e destrutores indicados pelo compilador, com o quadro deles.
        unsafe {
            match action {
                Action::Nothing => {}
                Action::Funclet(rva) => {
                    let f: unsafe extern "system" fn(usize, u64) = core::mem::transmute(image.at::<u8>(rva));
                    f(0, parent);
                }
                Action::Destroy(rva, at, pointer) => {
                    let f: unsafe extern "system" fn(u64) = core::mem::transmute(image.at::<u8>(rva));
                    let object = parent + u64::from(at);
                    f(if pointer { (object as *const u64).read() } else { object });
                }
            }
        }
        if to >= s {
            break; // tabela inválida: os estados só diminuem
        }
        s = to;
    }
}

/// Ponteiro para a parte de `object` que é do tipo pego, como uma classe base.
unsafe fn adjust(object: usize, c: &Catchable) -> usize {
    let mut p = object.wrapping_add_signed(c.member as isize);
    if c.virtual_table >= 0 {
        // SAFETY: disposição da classe descrita pelo compilador.
        unsafe {
            let table = object.wrapping_add_signed(c.virtual_table as isize) as *const usize;
            let entry = (table.read() as *const u8).offset(c.virtual_offset as isize).cast::<i32>().read();
            p = p.wrapping_add_signed(c.virtual_table as isize + entry as isize);
        }
    }
    p
}

/// O tipo lançado serve para este `catch`? Devolve `None` para `catch (...)`.
unsafe fn matches(b: &CatchBlock, image: Image, t: Option<&Thrown>) -> Option<Option<*const Catchable>> {
    // SAFETY: tabelas das imagens de quem lançou e de quem pega.
    unsafe {
        if b.kind == 0 || image.type_name(b.kind).is_empty() {
            return Some(None);
        }
        let t = t?;
        let info = &*t.info;
        if [CONST, VOLATILE].iter().any(|bit| info.attributes & bit != 0 && b.adjectives & bit == 0) {
            return None;
        }
        let list = t.image.at::<u32>(info.types);
        let types = core::slice::from_raw_parts(list.add(1), list.read() as usize);
        let found = types.iter().map(|&rva| t.image.at::<Catchable>(rva)).find(|&c| {
            t.image.type_name((*c).kind) == image.type_name(b.kind)
                && ((*c).properties & ONLY_REFERENCE == 0 || b.adjectives & REFERENCE != 0)
        });
        found.map(Some)
    }
}

/// Inicia a variável do `catch` com o objeto lançado.
unsafe fn copy_object(to: *mut usize, t: &Thrown, c: &Catchable, by_reference: bool) {
    // SAFETY: espaço reservado pelo compilador com o tamanho do tipo.
    unsafe {
        if by_reference {
            to.write(adjust(t.object, c));
        } else if c.properties & SIMPLE != 0 {
            memcpy(to.cast(), t.object as *const u8, c.size as usize);
            // Um ponteiro lançado pode precisar apontar para a classe base.
            if c.size == 8 && *to != 0 {
                *to = adjust(*to, c);
            }
        } else if c.copy == 0 {
            memcpy(to.cast(), adjust(t.object, c) as *const u8, c.size as usize);
        } else {
            let f: unsafe extern "system" fn(*mut usize, usize, i32) = core::mem::transmute(t.image.at::<u8>(c.copy));
            f(to, adjust(t.object, c), (c.properties & VIRTUAL_BASE != 0).into());
        }
    }
}
use apoio::memcpy;

/// Tratador das funções com `catch` ou destrutores. `parent` é o quadro onde ficam os
/// dados, e `inside`, em um funclet de `catch`, o trecho a que ele pertence.
pub unsafe fn handle(
    tables: &impl Tables,
    parent: u64,
    inside: Option<TryBlock>,
    r: *mut Record,
    frame: u64,
    d: &Dispatcher,
) -> i32 {
    // SAFETY: ponteiros da busca da `ntdll`; tabelas geradas pelo compilador.
    unsafe {
        let image = Image(d.image);
        let within = |s: i32| inside.is_none_or(|t| t.high < s && s <= t.catch_high);
        let unwinding = (*r).flags & record::UNWIND != 0;
        let now = state(tables, d, frame, unwinding);

        if unwinding {
            if (*r).flags & record::TARGET_UNWIND == 0 {
                clean(tables, image, parent, now, |s| !within(s));
            } else if ours(r) {
                let low = (*r).parameters[LOW] as i32;
                clean(tables, image, parent, now, |s| s == low);
            }
            return answer::CONTINUE_SEARCH;
        }

        let t = thrown(r);
        if t.is_none() && tables.only_cxx() {
            return answer::CONTINUE_SEARCH;
        }
        // Os mais internos vêm primeiro. Em um funclet, só contam os que estão nele: os
        // outros são da função dona, examinada depois.
        let tries = (0..).map_while(|i| tables.try_block(i));
        for b in tries.filter(|b| b.low <= now && now <= b.high && within(b.low)) {
            for c in (0..).map_while(|i| tables.catch_block(&b, i)) {
                let Some(kind) = matches(&c, image, t.as_ref()) else { continue };
                if let (Some(kind), Some(t)) = (kind, &t)
                    && c.object != 0
                {
                    let to = parent.wrapping_add_signed(c.object.into()) as *mut usize;
                    copy_object(to, t, &*kind, c.adjectives & REFERENCE != 0);
                }
                let outer = tables.leave(b.low).map_or(-1, |u| u.0);
                let mut p = [0; NEXT + 2];
                p[RUN] = run_catch as *const () as usize;
                p[BLOCK] = image.at::<u8>(c.handler) as usize;
                p[PARENT] = parent as usize;
                p[FRAME] = frame as usize;
                p[RECORD] = r as usize;
                p[LOW] = b.low as usize;
                p[OUTER] = outer as usize;
                p[CHOICES] = c.choices;
                p[NEXT] = c.next[0] as usize;
                p[NEXT + 1] = c.next[1] as usize;
                let mut unwind = Record::new(status::UNWIND_CONSOLIDATE, record::NONCONTINUABLE, &p);
                k32::RtlUnwindEx(frame, d.pc, &mut unwind, 0, d.context, d.history);
            }
        }
        if t.is_some() && tables.no_except() {
            terminate();
        }
        answer::CONTINUE_SEARCH
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn __CxxFrameHandler3(
    r: *mut Record,
    frame: u64,
    _: *mut Context,
    d: *mut Dispatcher,
) -> i32 {
    // SAFETY: ponteiros da busca da `ntdll`; tabelas geradas pelo compilador.
    unsafe {
        let d = &*d;
        let image = Image(d.image);
        let tables = Old { info: &*image.at::<FuncInfo>(d.data.read()), image };
        if tables.info.version() > 2 {
            return answer::CONTINUE_SEARCH;
        }
        // Dentro de um funclet de `catch`, os dados ficam no quadro da função dona.
        let begin = (*d.function).begin;
        let inside = (0..).map_while(|i| tables.try_block(i)).find_map(|t| {
            let b = tables.catches(&t).iter().find(|b| b.handler == begin)?;
            Some((t, ((frame + u64::from(b.parent)) as *const u64).read()))
        });
        let parent = inside.map_or(frame, |i| i.1);
        handle(&tables, parent, inside.map(|i| i.0), r, frame, d)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn __CxxFrameHandler(
    r: *mut Record,
    frame: u64,
    c: *mut Context,
    d: *mut Dispatcher,
) -> i32 {
    // SAFETY: mesmo contrato.
    unsafe { __CxxFrameHandler3(r, frame, c, d) }
}

/// Registro de um `throw`.
pub fn record_of(object: usize, info: usize) -> Record {
    let mut image = 0;
    // SAFETY: variável local.
    unsafe { k32::RtlPcToFileHeader(info as u64, &mut image) };
    Record::new(CODE, record::NONCONTINUABLE, &[MAGIC as usize, object, info, image as usize])
}
/// Lança uma exceção já descrita.
pub unsafe fn raise(r: &Record) -> ! {
    // SAFETY: registro válido.
    unsafe {
        *uncaught() += 1;
        k32::RaiseException(r.code, r.flags & record::NONCONTINUABLE, r.count, r.parameters.as_ptr());
    }
    terminate()
}

/// `throw`. Sem objeto, relança a exceção do `catch` em execução.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn _CxxThrowException(object: usize, info: *const u8) -> ! {
    // SAFETY: contrato entre o compilador e a biblioteca.
    unsafe {
        if info.is_null() {
            let c = *catches();
            if !c.is_null() {
                raise(&(*(*c).thrown).clone());
            }
        } else {
            raise(&record_of(object, info as usize));
        }
    }
    terminate()
}

/// Quantas exceções lançadas ainda não chegaram a um `catch`.
fn uncaught() -> *mut i32 {
    thread_field(teb_at::UNCAUGHT)
}
#[unsafe(no_mangle)]
pub extern "C" fn __processing_throw() -> *mut i32 {
    uncaught()
}
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    // SAFETY: campo desta thread.
    unsafe { uncaught().read() }
}
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> bool {
    __uncaught_exceptions() != 0
}
/// Endereço de um ponteiro para a exceção do `catch` em execução.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception() -> *mut *mut Record {
    let at = thread_field::<*mut Record>(teb_at::CURRENT);
    // SAFETY: lista e campo desta thread.
    unsafe {
        let c = *catches();
        at.write(if c.is_null() { null_mut() } else { (*c).thrown });
    }
    at
}
/// Os registradores do momento da exceção não são guardados: o ponteiro é nulo.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception_context() -> *mut *mut Context {
    thread_field(teb_at::CURRENT_CONTEXT)
}
#[unsafe(no_mangle)]
pub extern "C" fn _get_terminate() -> usize {
    TERMINATE.load(Ordering::Relaxed)
}
/// Como `__C_specific_handler`, para funções `noexcept`: nenhuma exceção sai delas.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn __C_specific_handler_noexcept(
    r: *mut Record,
    frame: u64,
    c: *mut Context,
    d: *mut Dispatcher,
) -> i32 {
    // SAFETY: mesmo contrato.
    unsafe {
        let answer = k32::__C_specific_handler(r, frame, c, d);
        if answer == answer::CONTINUE_SEARCH && (*r).flags & record::UNWIND == 0 {
            terminate();
        }
        answer
    }
}

type Terminate = unsafe extern "C" fn();
static TERMINATE: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn set_terminate(f: Option<Terminate>) -> usize {
    TERMINATE.swap(f.map_or(0, |f| f as usize), Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn terminate() -> ! {
    // SAFETY: função registrada pelo programa.
    unsafe {
        if let Some(f) = core::mem::transmute::<usize, Option<Terminate>>(TERMINATE.load(Ordering::Relaxed)) {
            f();
        }
    }
    start::abort()
}
#[unsafe(no_mangle)]
pub extern "C" fn __std_terminate() -> ! {
    terminate()
}
/// `void terminate()`, com o nome que o C++ da Microsoft lhe dá.
#[unsafe(export_name = "?terminate@@YAXXZ")]
pub extern "C" fn terminate_cxx() -> ! {
    terminate()
}
#[unsafe(no_mangle)]
pub extern "C" fn _purecall() -> i32 {
    start::abort()
}

/// Texto de `std::exception` e se ele deve ser liberado.
#[repr(C)]
pub struct ExceptionData {
    what: *const u8,
    owned: bool,
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __std_exception_copy(from: *const ExceptionData, to: *mut ExceptionData) {
    // SAFETY: contrato entre o compilador e a biblioteca.
    unsafe {
        let from = &*from;
        let mut new = ExceptionData { what: from.what, owned: false };
        if from.owned && !from.what.is_null() {
            let n = cstr(from.what).len() + 1;
            let p = malloc(n);
            new.what = p;
            if !p.is_null() {
                memcpy(p, from.what, n);
                new.owned = true;
            }
        }
        to.write(new);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __std_exception_destroy(e: *mut ExceptionData) {
    // SAFETY: idem.
    unsafe {
        if (*e).owned {
            free((*e).what.cast_mut());
        }
        e.write(ExceptionData { what: null(), owned: false });
    }
}

/// Aplica a posição de uma classe base (`PMD`: três inteiros) a um ponteiro.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __AdjustPointer(object: usize, position: *const [i32; 3]) -> usize {
    // SAFETY: contrato entre o compilador e a biblioteca.
    unsafe {
        let [member, virtual_table, virtual_offset] = position.read();
        adjust(object, &Catchable { properties: 0, kind: 0, member, virtual_table, virtual_offset, size: 0, copy: 0 })
    }
}
