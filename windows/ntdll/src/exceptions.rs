//! Procura quem trata uma exceção e desfaz a pilha até lá, na ordem documentada pela
//! Microsoft: tratadores globais, quadros da pilha e, por fim, o filtro do programa.

use crate::threads::RtlExitUserThread;
use crate::unwind::{EXCEPTION, RtlCaptureContext, RtlVirtualUnwind, TERMINATION, step};
use crate::*;
use apoio::Global;
use apoio::seh::{Context, Dispatcher, Pointers, RAX, RESUME, Record, answer};
use core::arch::global_asm;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use ntabi::{RECORD_AT, record};

// As funções abaixo descrevem a própria pilha com `.seh_*`, para que ela também possa ser
// percorrida e desfeita.
global_asm!(
    r#"
// O kernel entra aqui com o CONTEXT no topo da pilha, cujo início serve de área de
// rascunho para a chamada, o EXCEPTION_RECORD depois dele e, no fim, um quadro de
// interrupção. As anotações dizem onde estão os registradores do código interrompido.
.globl KiUserExceptionDispatcher
.def KiUserExceptionDispatcher; .scl 2; .type 32; .endef
.p2align 4
.seh_proc KiUserExceptionDispatcher
KiUserExceptionDispatcher:
    .seh_pushframe
    .seh_stackalloc {machine_frame}
    .seh_savereg rbx, 0x90
    .seh_savereg rbp, 0xa0
    .seh_savereg rsi, 0xa8
    .seh_savereg rdi, 0xb0
    .seh_savereg r12, 0xd8
    .seh_savereg r13, 0xe0
    .seh_savereg r14, 0xe8
    .seh_savereg r15, 0xf0
    .seh_savexmm xmm6, 0x200
    .seh_savexmm xmm7, 0x210
    .seh_savexmm xmm8, 0x220
    .seh_savexmm xmm9, 0x230
    .seh_savexmm xmm10, 0x240
    .seh_savexmm xmm11, 0x250
    .seh_savexmm xmm12, 0x260
    .seh_savexmm xmm13, 0x270
    .seh_savexmm xmm14, 0x280
    .seh_savexmm xmm15, 0x290
    .seh_endprologue
    lea rcx, [rsp + {record}]
    mov rdx, rsp
    call {deliver}
    int3
.seh_endproc

// fusao_call_*(registro, quadro, contexto, dispatcher): chama o tratador que está no
// dispatcher. Se ele causar outra exceção, a busca nova passa por este quadro e fica
// sabendo, por `nested` ou `collided`, o que estava em andamento.
.p2align 4
.seh_proc fusao_call_search
fusao_call_search:
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov [rsp + 0x20], r9
    call [r9 + 0x30]
    nop
    add rsp, 0x28
    ret
    .seh_handler {nested}, @except, @unwind
.seh_endproc

.p2align 4
.seh_proc fusao_call_unwind
fusao_call_unwind:
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov [rsp + 0x20], r9
    call [r9 + 0x30]
    nop
    add rsp, 0x28
    ret
    .seh_handler {collided}, @except, @unwind
.seh_endproc

// fusao_consolidate(contexto, registro): chama a função do primeiro parâmetro do registro
// sem abandonar a pilha atual, onde ainda está o objeto lançado, e segue no endereço que
// ela devolver. Para quem percorrer a pilha, o quadro chamador é o do contexto. As
// anotações vêm todas antes porque só precisam valer durante a chamada, e o formato não
// comporta um início de função tão longo.
.p2align 4
.seh_proc fusao_consolidate
fusao_consolidate:
    .seh_pushframe
    .seh_stackalloc 0x108
    .seh_savereg rbx, 0x20
    .seh_savereg rbp, 0x28
    .seh_savereg rsi, 0x30
    .seh_savereg rdi, 0x38
    .seh_savereg r12, 0x40
    .seh_savereg r13, 0x48
    .seh_savereg r14, 0x50
    .seh_savereg r15, 0x58
    .seh_savexmm xmm6, 0x60
    .seh_savexmm xmm7, 0x70
    .seh_savexmm xmm8, 0x80
    .seh_savexmm xmm9, 0x90
    .seh_savexmm xmm10, 0xa0
    .seh_savexmm xmm11, 0xb0
    .seh_savexmm xmm12, 0xc0
    .seh_savexmm xmm13, 0xd0
    .seh_savexmm xmm14, 0xe0
    .seh_savexmm xmm15, 0xf0
    .seh_endprologue
    sub rsp, 8
    xor eax, eax
    push rax
    push [rcx + 0x98]
    push rax
    push rax
    push [rcx + 0xf8]
    sub rsp, 0x108
    mov rax, [rcx + 0x90]
    mov [rsp + 0x20], rax
    mov rax, [rcx + 0xa0]
    mov [rsp + 0x28], rax
    mov rax, [rcx + 0xa8]
    mov [rsp + 0x30], rax
    mov rax, [rcx + 0xb0]
    mov [rsp + 0x38], rax
    mov rax, [rcx + 0xd8]
    mov [rsp + 0x40], rax
    mov rax, [rcx + 0xe0]
    mov [rsp + 0x48], rax
    mov rax, [rcx + 0xe8]
    mov [rsp + 0x50], rax
    mov rax, [rcx + 0xf0]
    mov [rsp + 0x58], rax
    movups xmm0, [rcx + 0x200]
    movaps [rsp + 0x60], xmm0
    movups xmm0, [rcx + 0x210]
    movaps [rsp + 0x70], xmm0
    movups xmm0, [rcx + 0x220]
    movaps [rsp + 0x80], xmm0
    movups xmm0, [rcx + 0x230]
    movaps [rsp + 0x90], xmm0
    movups xmm0, [rcx + 0x240]
    movaps [rsp + 0xa0], xmm0
    movups xmm0, [rcx + 0x250]
    movaps [rsp + 0xb0], xmm0
    movups xmm0, [rcx + 0x260]
    movaps [rsp + 0xc0], xmm0
    movups xmm0, [rcx + 0x270]
    movaps [rsp + 0xd0], xmm0
    movups xmm0, [rcx + 0x280]
    movaps [rsp + 0xe0], xmm0
    movups xmm0, [rcx + 0x290]
    movaps [rsp + 0xf0], xmm0
    mov [rsp + 0x100], rcx
    mov rcx, rdx
    call [rdx + 0x20]
    mov rcx, [rsp + 0x100]
    mov [rcx + 0xf8], rax
    xor edx, edx
    call {resume}
    int3
.seh_endproc
"#,
    machine_frame = const ntabi::MACHINE_FRAME_AT,
    record = const RECORD_AT,
    deliver = sym deliver,
    nested = sym nested,
    collided = sym collided,
    resume = sym NtContinue,
);

unsafe extern "system" {
    pub fn KiUserExceptionDispatcher();
    fn fusao_call_search(r: *mut Record, frame: u64, c: *mut Context, d: *mut Dispatcher) -> i32;
    fn fusao_call_unwind(r: *mut Record, frame: u64, c: *mut Context, d: *mut Dispatcher) -> i32;
    fn fusao_consolidate(c: *mut Context, r: *mut Record) -> !;
}

/// Onde as duas funções acima guardam o dispatcher em uso.
unsafe fn saved(frame: u64) -> *mut Dispatcher {
    // SAFETY: `frame` é o quadro de uma delas.
    unsafe { ((frame + 0x20) as *const *mut Dispatcher).read() }
}

/// Uma exceção nasceu dentro de um tratador que examinava outra.
unsafe extern "system" fn nested(r: *mut Record, frame: u64, _: *mut Context, d: *mut Dispatcher) -> i32 {
    // SAFETY: chamada só pela busca, com ponteiros válidos.
    unsafe {
        if (*r).flags & record::UNWIND != 0 {
            return answer::CONTINUE_SEARCH;
        }
        (*d).frame = (*saved(frame)).frame;
        answer::NESTED
    }
}

/// Uma exceção nasceu enquanto a pilha era desfeita: retoma do quadro em que aquilo
/// estava, para não executar as mesmas limpezas duas vezes.
unsafe extern "system" fn collided(_: *mut Record, frame: u64, _: *mut Context, d: *mut Dispatcher) -> i32 {
    // SAFETY: idem.
    unsafe {
        let target = (*d).target;
        *d = Dispatcher { target, ..*saved(frame) };
    }
    answer::COLLIDED
}

// ---- Tratadores globais ----

const MAX_GLOBAL: usize = 32;
type GlobalHandler = unsafe extern "system" fn(*mut Pointers) -> i32;

#[derive(Clone, Copy)]
struct List {
    /// Identificação, zero se livre, e função.
    items: [(usize, Option<GlobalHandler>); MAX_GLOBAL],
    count: usize,
}
static LISTS: Global<[List; 2]> = Global::new([List { items: [(0, None); MAX_GLOBAL], count: 0 }; 2]);
static LISTS_LOCK: Section = Section::new();
static LAST: AtomicUsize = AtomicUsize::new(0);
const BEFORE: usize = 0;
const AFTER: usize = 1;

fn add(list: usize, first: u32, f: Option<GlobalHandler>) -> usize {
    let _guard = LISTS_LOCK.lock();
    // SAFETY: trava presa.
    let l = unsafe { &mut LISTS.get()[list] };
    if l.count == MAX_GLOBAL || f.is_none() {
        return 0;
    }
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let at = if first != 0 { 0 } else { l.count };
    l.items.copy_within(at..l.count, at + 1);
    l.items[at] = (id, f);
    l.count += 1;
    id
}
fn remove(list: usize, id: usize) -> u32 {
    let _guard = LISTS_LOCK.lock();
    // SAFETY: trava presa.
    let l = unsafe { &mut LISTS.get()[list] };
    let Some(at) = l.items[..l.count].iter().position(|i| i.0 == id) else { return 0 };
    l.items.copy_within(at + 1..l.count, at);
    l.count -= 1;
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredExceptionHandler(first: u32, f: Option<GlobalHandler>) -> usize {
    add(BEFORE, first, f)
}
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredExceptionHandler(id: usize) -> u32 {
    remove(BEFORE, id)
}
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredContinueHandler(first: u32, f: Option<GlobalHandler>) -> usize {
    add(AFTER, first, f)
}
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredContinueHandler(id: usize) -> u32 {
    remove(AFTER, id)
}

/// `true` se algum tratador mandou continuar.
unsafe fn call_global(list: usize, r: *mut Record, c: *mut Context) -> bool {
    let copy = {
        let _guard = LISTS_LOCK.lock();
        // SAFETY: trava presa. A cópia permite que um tratador mude a lista.
        unsafe { LISTS.get()[list] }
    };
    let mut p = Pointers { record: r, context: c };
    // SAFETY: funções registradas pelo programa.
    copy.items[..copy.count].iter().any(|i| i.1.is_some_and(|f| unsafe { f(&mut p) } == RESUME))
}

/// Filtro para exceções que ninguém tratou. Zero se não houver.
static FILTER: AtomicUsize = AtomicUsize::new(0);

/// Devolve o anterior.
#[unsafe(no_mangle)]
pub extern "system" fn FusaoSetUnhandledFilter(f: usize) -> usize {
    FILTER.swap(f, Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "system" fn FusaoUnhandledFilter() -> usize {
    FILTER.load(Ordering::Relaxed)
}

// ---- Busca ----

/// O quadro pode ser de verdade: alinhado e dentro da pilha da thread.
fn on_stack(frame: u64) -> bool {
    let (base, limit) = (teb(teb_at::STACK_BASE) as u64, teb(teb_at::STACK_LIMIT) as u64);
    frame.is_multiple_of(8) && (limit..base).contains(&frame)
}

/// Não há mais quadros. O endereço zero sozinho não basta: o programa pode ter chamado um
/// ponteiro nulo, e aí ele é só o primeiro quadro.
fn finished(c: &Context) -> bool {
    let left = (teb(teb_at::STACK_BASE) as u64).wrapping_sub(c.rsp());
    !on_stack(c.rsp()) || c.rip == 0 && left <= 0x28
}

/// Lança outra exceção, sobre o próprio tratamento de `r`.
unsafe fn raise(code: u32, r: *mut Record) -> ! {
    let mut new = Record::new(code, record::NONCONTINUABLE, &[]);
    new.previous = r;
    // SAFETY: registro local válido.
    unsafe { RtlRaiseException(&mut new) };
    apoio::fail_fast()
}

/// Monta o dispatcher do quadro em `at`, cujo chamador fica em `next`.
unsafe fn examine(kind: u32, at: *mut Context, next: *mut Context, target: u64) -> Dispatcher {
    // SAFETY: contextos locais de quem chama. `at` e `next` podem ser o mesmo.
    unsafe {
        let pc = (*at).rip;
        let s = step(kind, &mut *next);
        Dispatcher {
            pc,
            image: s.image,
            function: s.function,
            frame: s.frame,
            target,
            context: at,
            handler: s.handler,
            data: s.data,
            history: 0,
            scope: 0,
            fill: 0,
        }
    }
}

/// Volta a um quadro cujo tratamento foi interrompido: refaz o passo a partir dele.
unsafe fn redo(d: &mut Dispatcher, at: *mut Context, next: *mut Context) {
    // SAFETY: o dispatcher copiado por `collided` aponta para um contexto ainda na pilha.
    unsafe {
        *at = (*d.context).clone();
        if next != at {
            *next = (*at).clone();
        }
        d.context = at;
        let (mut data, mut frame) = (null(), 0);
        RtlVirtualUnwind(0, d.image, d.pc, d.function, next, &mut data, &mut frame, null_mut());
    }
}

/// `true` se alguém mandou continuar com `c`. Quem decide tratar de outro jeito, como
/// `__except` e `catch`, não volta aqui: desfaz a pilha com `RtlUnwindEx`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlDispatchException(r: *mut Record, c: *mut Context) -> u8 {
    // SAFETY: contrato da função.
    unsafe {
        if call_global(BEFORE, r, c) {
            call_global(AFTER, r, c);
            return 1;
        }
        let mut context = (*c).clone();
        let at = &raw mut context;
        let mut nested_frame = 0;
        while !finished(&*at) {
            let mut d = examine(EXCEPTION, at, at, 0);
            if !on_stack(d.frame) {
                (*r).flags |= record::STACK_INVALID;
                break;
            }
            while d.handler.is_some() {
                let result = fusao_call_search(r, d.frame, c, &mut d);
                if nested_frame == d.frame {
                    (*r).flags &= !record::NESTED_CALL;
                    nested_frame = 0;
                }
                match result {
                    answer::CONTINUE_EXECUTION if (*r).flags & record::NONCONTINUABLE != 0 => {
                        raise(status::NONCONTINUABLE_EXCEPTION, r)
                    }
                    answer::CONTINUE_EXECUTION => {
                        call_global(AFTER, r, c);
                        return 1;
                    }
                    answer::CONTINUE_SEARCH => break,
                    answer::NESTED => {
                        (*r).flags |= record::NESTED_CALL;
                        nested_frame = nested_frame.max(d.frame);
                        break;
                    }
                    answer::COLLIDED => redo(&mut d, at, at),
                    _ => raise(status::INVALID_DISPOSITION, r),
                }
            }
        }
        0
    }
}

/// Ninguém tratou: pergunta ao filtro do programa e, sem resposta, encerra o processo.
unsafe fn unhandled(r: *mut Record, c: *mut Context) -> ! {
    static BUSY: AtomicBool = AtomicBool::new(false);
    // SAFETY: ponteiros válidos; função registrada pelo programa.
    unsafe {
        let f = core::mem::transmute::<usize, Option<GlobalHandler>>(FILTER.load(Ordering::Relaxed));
        // Uma falha dentro do próprio filtro não volta a chamá-lo.
        if let Some(f) = f
            && !BUSY.swap(true, Ordering::Relaxed)
        {
            let result = f(&mut Pointers { record: r, context: c });
            BUSY.store(false, Ordering::Relaxed);
            if result == RESUME {
                NtContinue(c, 0);
            }
        }
        locate((*r).address);
        NtRaiseException(r, c, 0);
    }
    apoio::fail_fast()
}
/// Diz em que módulo a falha aconteceu e a que distância do início dele.
fn locate(address: usize) {
    let mut path = [0; 260];
    let mut base = 0;
    // SAFETY: variáveis locais.
    let n = unsafe { loader::FusaoModuleOf(address, &mut base, path.as_mut_ptr(), path.len()) };
    if n == 0 {
        return;
    }
    let mut digits = [b'0'; 8];
    for (i, d) in digits.iter_mut().rev().enumerate() {
        *d = b"0123456789abcdef"[(address - base) >> (4 * i) & 15];
    }
    message(&[b"Falha em ", &path[..n], b"+0x", &digits, b"\r\n"]);
}

/// Recebe do kernel uma falha do processador, ou uma exceção de `NtRaiseException`.
unsafe extern "system" fn deliver(r: *mut Record, c: *mut Context) -> ! {
    // SAFETY: o kernel acabou de montar os dois na pilha.
    unsafe {
        if RtlDispatchException(r, c) != 0 {
            NtContinue(c, 0);
        }
        unhandled(r, c)
    }
}

/// Lança uma exceção a partir de quem chama. Volta se um tratador mandar continuar.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlRaiseException(r: *mut Record) {
    let mut c = Context::zeroed();
    // SAFETY: contrato da função. O passo tira do contexto esta própria função.
    unsafe {
        RtlCaptureContext(&mut c);
        step(0, &mut c);
        (*r).address = c.rip as usize;
        deliver(r, &mut c)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlRaiseStatus(code: u32) -> ! {
    // SAFETY: chamada simples.
    unsafe { raise(code, null_mut()) }
}

// ---- Desfazer a pilha ----

/// Desfaz a pilha até `target`, avisando cada quadro no caminho, e segue em `ip` com
/// `value` em RAX. Com `target` zero, desfaz tudo e encerra a thread.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlUnwindEx(
    target: u64,
    ip: u64,
    r: *mut Record,
    value: u64,
    _context: *mut Context,
    _history: usize,
) {
    let mut current = Context::zeroed();
    let mut next = Context::zeroed();
    let mut own = Record::new(status::UNWIND, 0, &[]);
    let (at, after) = (&raw mut current, &raw mut next);
    // SAFETY: contrato da função.
    unsafe {
        RtlCaptureContext(at);
        step(0, &mut *at);
        let r = if r.is_null() {
            own.address = (*at).rip as usize;
            &raw mut own
        } else {
            r
        };
        (*r).flags |= record::UNWINDING | if target == 0 { record::EXIT_UNWIND } else { 0 };
        loop {
            if finished(&*at) {
                if target == 0 {
                    RtlExitUserThread((*r).code);
                }
                raise(status::INVALID_UNWIND_TARGET, r);
            }
            *after = (*at).clone();
            let mut d = examine(TERMINATION, at, after, ip);
            if !on_stack(d.frame) {
                raise(status::BAD_STACK, r);
            }
            while d.handler.is_some() {
                if target != 0 && d.frame > target {
                    raise(status::INVALID_UNWIND_TARGET, r);
                }
                if d.frame == target {
                    (*r).flags |= record::TARGET_UNWIND;
                }
                (*at).general[RAX] = value;
                let result = fusao_call_unwind(r, d.frame, at, &mut d);
                (*r).flags &= !(record::TARGET_UNWIND | record::COLLIDED_UNWIND);
                match result {
                    answer::CONTINUE_SEARCH => break,
                    answer::COLLIDED => {
                        redo(&mut d, at, after);
                        (*r).flags |= record::COLLIDED_UNWIND;
                    }
                    _ => raise(status::INVALID_DISPOSITION, r),
                }
            }
            if d.frame == target {
                break;
            }
            core::ptr::swap(at, after);
        }
        (*at).general[RAX] = value;
        (*at).rip = ip;
        RtlRestoreContext(at, r)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlUnwind(target: u64, ip: u64, r: *mut Record, value: u64) {
    // SAFETY: repassa o contrato.
    unsafe { RtlUnwindEx(target, ip, r, value, null_mut(), 0) }
}

/// Passa a executar com os registradores de `c`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlRestoreContext(c: *mut Context, r: *mut Record) -> ! {
    // SAFETY: contrato da função.
    unsafe {
        if !r.is_null() && (*r).code == status::UNWIND_CONSOLIDATE && (*r).count > 0 {
            fusao_consolidate(c, r);
        }
        NtContinue(c, 0);
    }
    apoio::fail_fast() // o kernel recusou o contexto
}

// ---- `__try` do C ----

#[repr(C)]
#[derive(Clone, Copy)]
struct Scope {
    begin: u32,
    end: u32,
    /// Filtro ou, se `jump` for zero, o bloco `__finally`. O valor 1 aceita tudo.
    handler: u32,
    jump: u32,
}

/// Tratador das funções com `__try`, cuja tabela lista os trechos protegidos, dos mais
/// internos aos mais externos.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn __C_specific_handler(
    r: *mut Record,
    frame: u64,
    c: *mut Context,
    d: *mut Dispatcher,
) -> i32 {
    // SAFETY: ponteiros da busca; tabela e funções da imagem.
    unsafe {
        let (image, pc) = ((*d).image, ((*d).pc - (*d).image) as u32);
        let scopes = core::slice::from_raw_parts((*d).data.add(1).cast::<Scope>(), (*d).data.read() as usize);
        let unwinding = (*r).flags & record::UNWIND != 0;
        let on_target = (*r).flags & record::TARGET_UNWIND != 0;
        for (i, s) in scopes.iter().enumerate().skip((*d).scope as usize) {
            if !(s.begin..s.end).contains(&pc) {
                continue;
            }
            if !unwinding && s.jump != 0 {
                let result = if s.handler == 1 {
                    1
                } else {
                    let f: unsafe extern "system" fn(*mut Pointers, u64) -> i32 =
                        core::mem::transmute(image + u64::from(s.handler));
                    f(&mut Pointers { record: r, context: c }, frame)
                };
                if result < 0 {
                    return answer::CONTINUE_EXECUTION;
                }
                if result > 0 {
                    RtlUnwindEx(frame, image + u64::from(s.jump), r, (*r).code.into(), (*d).context, (*d).history);
                }
            } else if unwinding {
                let target = (*d).target.wrapping_sub(image);
                // O destino está dentro deste trecho: daqui para fora nada termina.
                let inside = u64::from(s.begin) <= target && target < u64::from(s.end);
                if on_target && (inside && s.jump == 0 || s.jump != 0 && target == s.jump.into()) {
                    break;
                }
                if s.jump == 0 {
                    // Anotado antes: se o bloco falhar, não é executado de novo.
                    (*d).scope = i as u32 + 1;
                    let f: unsafe extern "system" fn(u8, u64) = core::mem::transmute(image + u64::from(s.handler));
                    f(1, frame);
                }
            }
        }
        answer::CONTINUE_SEARCH
    }
}

/// Registra no kernel a função que recebe as exceções.
pub fn start() {
    // SAFETY: função desta DLL.
    unsafe { FusaoSetDispatcher(KiUserExceptionDispatcher as *const () as usize) };
}
