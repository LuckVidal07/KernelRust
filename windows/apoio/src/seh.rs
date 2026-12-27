//! Estruturas do tratamento de exceções do Windows x64, conforme a documentação pública
//! da Microsoft ("x64 exception handling").

use ntabi::record;

/// CONTEXT: os registradores de uma thread.
#[repr(C, align(16))]
#[derive(Clone)]
pub struct Context {
    pub home: [u64; 6],
    pub flags: u32,
    pub mxcsr: u32,
    pub segments: [u16; 6],
    pub eflags: u32,
    pub debug: [u64; 6],
    /// RAX a R15, na numeração do processador.
    pub general: [u64; 16],
    pub rip: u64,
    /// Área de `fxsave64`; XMM0 é o item 10.
    pub float: [u128; 32],
    rest: [u8; ntabi::context::SIZE - 0x300],
}
const _: () = assert!(size_of::<Context>() == ntabi::context::SIZE);
const _: () = assert!(core::mem::offset_of!(Context, rip) == ntabi::context::RIP);

pub const RAX: usize = 0;
pub const RSP: usize = 4;
pub const XMM: usize = 10;

impl Context {
    pub const fn zeroed() -> Self {
        Self {
            home: [0; 6],
            flags: 0,
            mxcsr: 0,
            segments: [0; 6],
            eflags: 0,
            debug: [0; 6],
            general: [0; 16],
            rip: 0,
            float: [0; 32],
            rest: [0; ntabi::context::SIZE - 0x300],
        }
    }
    pub fn rsp(&self) -> u64 {
        self.general[RSP]
    }
}

/// EXCEPTION_RECORD.
#[repr(C)]
#[derive(Clone)]
pub struct Record {
    pub code: u32,
    pub flags: u32,
    pub previous: *mut Record,
    pub address: usize,
    pub count: u32,
    pub parameters: [usize; record::MAX_PARAMETERS],
}
const _: () = assert!(size_of::<Record>() == record::SIZE);

impl Record {
    pub fn new(code: u32, flags: u32, parameters: &[usize]) -> Self {
        let mut r = Self { code, flags, previous: core::ptr::null_mut(), address: 0, count: 0, parameters: [0; _] };
        for (to, &v) in r.parameters.iter_mut().zip(parameters) {
            *to = v;
            r.count += 1;
        }
        r
    }
}

/// EXCEPTION_POINTERS.
#[repr(C)]
pub struct Pointers {
    pub record: *mut Record,
    pub context: *mut Context,
}

/// RUNTIME_FUNCTION. Posições relativas ao início da imagem.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Function {
    pub begin: u32,
    pub end: u32,
    pub unwind: u32,
}

pub type Handler = unsafe extern "system" fn(*mut Record, u64, *mut Context, *mut Dispatcher) -> i32;

/// DISPATCHER_CONTEXT: o quadro que está sendo examinado.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Dispatcher {
    pub pc: u64,
    pub image: u64,
    pub function: *const Function,
    pub frame: u64,
    pub target: u64,
    pub context: *mut Context,
    pub handler: Option<Handler>,
    pub data: *const u32,
    pub history: usize,
    pub scope: u32,
    pub fill: u32,
}

/// Respostas de um tratador de quadro.
pub mod answer {
    pub const CONTINUE_EXECUTION: i32 = 0;
    pub const CONTINUE_SEARCH: i32 = 1;
    pub const NESTED: i32 = 2;
    pub const COLLIDED: i32 = 3;
}

/// Respostas de um filtro ou de um tratador global: continuar de onde parou.
pub const RESUME: i32 = -1;
