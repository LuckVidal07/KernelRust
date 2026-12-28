//! Desfaz quadros de pilha com as tabelas `.pdata` e `.xdata` das imagens, no formato
//! publicado pela Microsoft em "x64 exception handling".

use crate::loader;
use apoio::Global;
use apoio::lock::Section;
use apoio::seh::{Context, Function, Handler, RSP, XMM};
use core::arch::naked_asm;
use core::ptr::{null, null_mut};

/// Tipos de tratador, também os bits do cabeçalho de `.xdata`.
pub const EXCEPTION: u32 = 1;
pub const TERMINATION: u32 = 2;
const CHAINED: u8 = 4;

/// Guarda os registradores de quem chama.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlCaptureContext(_out: *mut Context) {
    naked_asm!(
        "mov [rcx + 0x78], rax",
        "mov [rcx + 0x80], rcx",
        "mov [rcx + 0x88], rdx",
        "mov [rcx + 0x90], rbx",
        "lea rax, [rsp + 8]",
        "mov [rcx + 0x98], rax",
        "mov [rcx + 0xa0], rbp",
        "mov [rcx + 0xa8], rsi",
        "mov [rcx + 0xb0], rdi",
        "mov [rcx + 0xb8], r8",
        "mov [rcx + 0xc0], r9",
        "mov [rcx + 0xc8], r10",
        "mov [rcx + 0xd0], r11",
        "mov [rcx + 0xd8], r12",
        "mov [rcx + 0xe0], r13",
        "mov [rcx + 0xe8], r14",
        "mov [rcx + 0xf0], r15",
        "mov rax, [rsp]",
        "mov [rcx + 0xf8], rax",
        "pushfq",
        "pop rax",
        "mov [rcx + 0x44], eax",
        "mov word ptr [rcx + 0x38], cs",
        "mov word ptr [rcx + 0x3a], ds",
        "mov word ptr [rcx + 0x3c], es",
        "mov word ptr [rcx + 0x3e], fs",
        "mov word ptr [rcx + 0x40], gs",
        "mov word ptr [rcx + 0x42], ss",
        "stmxcsr [rcx + 0x34]",
        "fxsave64 [rcx + 0x100]",
        "mov dword ptr [rcx + 0x30], {full}",
        "ret",
        full = const ntabi::context::FULL,
    )
}

/// Tabelas registradas por programas que geram código enquanto rodam: início, tabela e
/// quantas entradas ela tem.
static DYNAMIC: Global<[(u64, usize, usize); 1024]> = Global::new([(0, 0, 0); 1024]);
static LOCK: Section = Section::new();

/// Procura em todas porque a tabela não precisa estar em ordem.
fn dynamic(pc: u64) -> Option<(u64, &'static Function)> {
    let _guard = LOCK.lock();
    // SAFETY: a trava protege a lista, e quem registrou mantém a tabela enquanto ela valer.
    let list = unsafe { DYNAMIC.get() };
    list.iter().filter(|t| t.1 != 0 && pc >= t.0 && pc - t.0 <= u32::MAX.into()).find_map(|&(base, table, len)| {
        // SAFETY: idem.
        let table = unsafe { core::slice::from_raw_parts(table as *const Function, len) };
        let rva = (pc - base) as u32;
        table.iter().find(|f| f.begin <= rva && rva < f.end).map(|f| (base, f))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddFunctionTable(table: usize, len: u32, base: u64) -> u8 {
    let _guard = LOCK.lock();
    // SAFETY: a trava protege a lista.
    let free = unsafe { DYNAMIC.get() }.iter_mut().find(|t| t.1 == 0);
    match free {
        Some(t) if table != 0 => {
            *t = (base, table, len as usize);
            1
        }
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteFunctionTable(table: usize) -> u8 {
    let _guard = LOCK.lock();
    // SAFETY: idem.
    match unsafe { DYNAMIC.get() }.iter_mut().find(|t| table != 0 && t.1 == table) {
        Some(t) => {
            *t = (0, 0, 0);
            1
        }
        None => 0,
    }
}

/// Entrada da tabela de funções que cobre `pc`, com o início da imagem. Função sem
/// entrada é "folha": não mexe na pilha nem nos registradores preservados.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlLookupFunctionEntry(pc: u64, image: *mut u64, _history: usize) -> *const Function {
    let Some((base, table)) = loader::function_table(pc) else {
        let Some((base, f)) = dynamic(pc) else { return null() };
        // SAFETY: contrato da função.
        unsafe { image.write(base) };
        return f;
    };
    // SAFETY: contrato da função; a tabela pertence a uma imagem mapeada.
    unsafe {
        image.write(base);
        let rva = (pc - base) as u32;
        let i = table.partition_point(|f| f.end <= rva);
        match table.get(i) {
            Some(f) if f.begin <= rva => match f.unwind {
                // O bit 0 indica uma entrada que só aponta para outra.
                u if u & 1 != 0 => (base + u64::from(u & !1)) as *const Function,
                _ => f,
            },
            _ => null(),
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlPcToFileHeader(pc: u64, image: *mut u64) -> u64 {
    let base = loader::image_of(pc).unwrap_or(0);
    // SAFETY: contrato da função.
    unsafe { image.write(base) };
    base
}

unsafe fn load(at: u64) -> u64 {
    // SAFETY: quem chama segue uma pilha; se ela estiver corrompida, a falha encerra só
    // este programa.
    unsafe { (at as *const u64).read_unaligned() }
}

fn pop(c: &mut Context) -> u64 {
    // SAFETY: idem.
    let v = unsafe { load(c.rsp()) };
    c.general[RSP] += 8;
    v
}

/// Se `pc` estiver no fim de uma função, onde a pilha já está sendo desmontada, executa
/// o resto em `c`. O formato dessas instruções é fixo por contrato.
unsafe fn finish_epilogue(f: &Function, image: u64, frame_register: u8, c: &mut Context) -> bool {
    let mut p = c.rip as *const u8;
    let mut to = c.clone();
    // SAFETY: código do programa, que é legível; o contrato limita quanto se lê.
    unsafe {
        let byte = |i: usize| p.add(i).read();
        let (disp8, disp32) =
            (|p: *const u8| p.cast::<i8>().read() as i64, |p: *const u8| p.cast::<i32>().read_unaligned() as i64);
        match (byte(0), byte(1), byte(2)) {
            (0x48, 0x83, 0xc4) => {
                to.general[RSP] = to.general[RSP].wrapping_add_signed(disp8(p.add(3)));
                p = p.add(4);
            }
            (0x48, 0x81, 0xc4) => {
                to.general[RSP] = to.general[RSP].wrapping_add_signed(disp32(p.add(3)));
                p = p.add(7);
            }
            // lea rsp, [registrador do quadro + deslocamento]
            (rex @ (0x48 | 0x49), 0x8d, modrm)
                if frame_register != 0
                    && modrm & 0x38 == 0x20
                    && modrm & 7 != 4
                    && (rex & 1) << 3 | modrm & 7 == frame_register =>
            {
                let base = to.general[usize::from(frame_register)];
                let (disp, len) = match modrm >> 6 {
                    1 => (disp8(p.add(3)), 4),
                    2 => (disp32(p.add(3)), 7),
                    _ => return false,
                };
                to.general[RSP] = base.wrapping_add_signed(disp);
                p = p.add(len);
            }
            _ => {}
        }
        loop {
            let (high, op) = if p.read() == 0x41 { (8, p.add(1).read()) } else { (0, p.read()) };
            if !(0x58..=0x5f).contains(&op) || (high == 0 && op == 0x5c) {
                break;
            }
            let v = pop(&mut to);
            to.general[usize::from(op - 0x58) + high] = v;
            p = p.add(1 + high / 8);
        }
        let outside = |target: u64| {
            let rva = target.wrapping_sub(image);
            rva < f.begin.into() || rva >= f.end.into()
        };
        let extra = match (p.read(), p.add(1).read()) {
            (0xc3, _) | (0xf3, 0xc3) => 0,
            (0xc2, _) => p.add(1).cast::<u16>().read_unaligned().into(),
            // Salto para outra função no lugar de chamada e retorno.
            (0xeb, _) if outside((p as u64 + 2).wrapping_add_signed(disp8(p.add(1)))) => 0,
            (0xe9, _) if outside((p as u64 + 5).wrapping_add_signed(disp32(p.add(1)))) => 0,
            (0xff, 0x25) => 0,
            (0x48, 0xff) if matches!(p.add(2).read(), 0x25 | 0xe0..=0xe7) => 0,
            _ => return false,
        };
        to.rip = pop(&mut to);
        to.general[RSP] += extra;
    }
    *c = to;
    true
}

/// Desfaz um quadro: `c` passa a ter os registradores de quem chamou. Devolve o tratador
/// da função, se ela tiver um do tipo pedido e `pc` estiver no corpo dela.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlVirtualUnwind(
    kind: u32,
    image: u64,
    pc: u64,
    function: *const Function,
    c: *mut Context,
    data: *mut *const u32,
    frame_out: *mut u64,
    // KNONVOLATILE_CONTEXT_POINTERS: de onde cada registrador foi lido.
    pointers: *mut [u64; 32],
) -> Option<Handler> {
    // SAFETY: contrato da função; as tabelas vêm da imagem.
    unsafe {
        let c = &mut *c;
        c.rip = pc;
        let mut f = *function;
        let mut offset = pc - image - u64::from(f.begin);
        let mut info = (image + u64::from(f.unwind)) as *const u8;
        let header = |info: *const u8| [0, 1, 2, 3].map(|i| info.add(i).read());

        let [_, prologue, codes, frame_info] = header(info);
        let in_body = offset >= prologue.into();
        let register = frame_info & 15;
        let base = |c: &Context, info: u8| c.general[usize::from(info & 15)].wrapping_sub(u64::from(info >> 4) * 16);
        let slot = |info: *const u8, i: usize| info.add(4 + i * 2).cast::<u16>().read_unaligned();
        // O registrador do quadro só vale depois da instrução que o define.
        let defined = register != 0
            && (in_body
                || (0..codes.into()).any(|i| {
                    let code = slot(info, i);
                    code >> 8 & 15 == 3 && u64::from(code & 0xff) <= offset
                }));
        let mut frame = if defined { base(c, frame_info) } else { c.rsp() };
        frame_out.write(frame);
        if in_body && finish_epilogue(&f, image, register, c) {
            return None;
        }
        let note = |i: usize, at: u64| {
            if !pointers.is_null() {
                (*pointers)[i] = at;
            }
        };
        loop {
            let [flags, _, codes, frame_info] = header(info);
            let flags = flags >> 3;
            let mut machine_frame = false;
            let mut i = 0;
            while i < codes.into() {
                let code = slot(info, i);
                let (at, op, arg) = (u64::from(code & 0xff), code >> 8 & 15, usize::from(code >> 12));
                let near = || u64::from(slot(info, i + 1));
                let far = || near() | u64::from(slot(info, i + 2)) << 16;
                let done = at <= offset;
                let size = match (op, arg) {
                    (1, 0) | (4 | 8, _) => 2,
                    (1, _) | (5 | 9, _) => 3,
                    _ => 1,
                };
                if done {
                    match op {
                        0 => {
                            note(16 + arg, c.rsp());
                            let v = pop(c);
                            c.general[arg] = v;
                        }
                        1 => c.general[RSP] += if arg == 0 { near() * 8 } else { far() },
                        2 => c.general[RSP] += arg as u64 * 8 + 8,
                        3 => c.general[RSP] = base(c, frame_info),
                        4 | 5 => {
                            let from = frame + if op == 4 { near() * 8 } else { far() };
                            note(16 + arg, from);
                            c.general[arg] = load(from);
                        }
                        8 | 9 => {
                            let from = frame + if op == 8 { near() * 16 } else { far() };
                            note(arg, from);
                            c.float[XMM + arg] = (from as *const u128).read_unaligned();
                        }
                        10 => {
                            let at = c.rsp() + arg as u64 * 8;
                            c.rip = load(at);
                            c.general[RSP] = load(at + 24);
                            machine_frame = true;
                        }
                        _ => {} // descrições de fim de função, da versão 2
                    }
                }
                i += size;
            }
            let after = info.add(4 + usize::from(codes).next_multiple_of(2) * 2);
            if flags & CHAINED != 0 {
                // Continuação de outra função, cujo início já terminou.
                f = after.cast::<Function>().read();
                info = (image + u64::from(f.unwind)) as *const u8;
                offset = u64::MAX;
                frame = if header(info)[3] & 15 != 0 { base(c, header(info)[3]) } else { c.rsp() };
                continue;
            }
            if !machine_frame {
                c.rip = pop(c);
            }
            if !in_body || u32::from(flags) & kind == 0 {
                return None;
            }
            data.write(after.add(4).cast());
            return core::mem::transmute::<u64, Option<Handler>>(image + u64::from(after.cast::<u32>().read()));
        }
    }
}

/// Um passo: desfaz o quadro de `c`, com ou sem entrada na tabela.
pub struct Step {
    pub image: u64,
    pub function: *const Function,
    pub frame: u64,
    pub handler: Option<Handler>,
    pub data: *const u32,
}

pub unsafe fn step(kind: u32, c: &mut Context) -> Step {
    let mut s = Step { image: 0, function: null(), frame: c.rsp(), handler: None, data: null() };
    // SAFETY: variáveis locais; tabelas das imagens carregadas.
    unsafe {
        s.function = RtlLookupFunctionEntry(c.rip, &mut s.image, 0);
        if s.function.is_null() {
            c.rip = pop(c);
        } else {
            let (data, frame) = (&mut s.data, &mut s.frame);
            s.handler = RtlVirtualUnwind(kind, s.image, c.rip, s.function, c, data, frame, null_mut());
        }
    }
    s
}
