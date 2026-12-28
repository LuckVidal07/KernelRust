//! Contrato entre o kernel e as duas camadas de compatibilidade.
//!
//! O kernel oferece serviços neutros (`Memory` e `Services`), e cada camada traduz
//! a sua interface para eles. Nenhuma das duas é construída sobre a outra, e
//! nenhuma toca o hardware, o que permite testá-las fora do kernel.
#![cfg_attr(not(any(test, feature = "testing")), no_std)]

extern crate alloc;

pub mod io;
mod life;
pub mod local;
pub mod net;
pub mod section;
pub mod sound;
#[cfg(feature = "testing")]
pub mod testing;
pub mod transfer;
mod video;
pub mod window;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
pub use fs;
use fs::{Files, FsError};
pub use life::{Launch, LaunchError, Life, lethal};
pub use video::{MAX_SUBMIT, Shared, Video, VideoError};

/// A quem um processo pertence. Definida ao carregar o executável e imutável.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Personality {
    Nt,
    Linux,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    X86,
    X86_64,
    Other(u16),
}

/// Registradores no momento da instrução `syscall`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyscallRegs {
    pub rax: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub r10: u64,
    pub r8: u64,
    pub r9: u64,
    pub rsp: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prot {
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

impl Prot {
    pub const NONE: Self = Self { read: false, write: false, exec: false };
    pub const RW: Self = Self { read: true, write: true, exec: false };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemError {
    /// Endereço fora da área de usuário, desalinhado ou sem mapeamento.
    BadAddress,
    Overlap,
    OutOfMemory,
    /// Gravável e executável ao mesmo tempo.
    WritableCode,
    /// Quem abriu o arquivo não pode gravar nele.
    ReadOnly,
    /// O disco falhou.
    Disk,
}

/// Todos os registradores de uma thread que o programa pode ver e mudar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    /// RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI e R8 a R15, a numeração do processador.
    pub general: [u64; 16],
    pub rip: u64,
    pub flags: u64,
    /// Ponto flutuante e SSE, no formato de `fxsave64`.
    pub float: [u8; 512],
}

/// Posições em `Context::general`.
pub mod reg {
    pub const RCX: usize = 1;
    pub const RSP: usize = 4;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Read,
    Write,
    Execute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    IllegalInstruction,
    Divide,
    Float,
    Breakpoint,
    /// Uma instrução executada com a depuração passo a passo ligada.
    Step,
    Alignment,
    /// O próprio programa detectou corrupção e pediu para parar (`int 0x29`).
    FailFast,
    /// Endereço proibido. `u64::MAX` quando o processador não o informa.
    Access {
        attempt: Attempt,
        addr: u64,
    },
}

/// Um pedido para mostrar uma `Section` na memória de um programa.
pub struct Mapping {
    pub view: section::View,
    /// Onde começa dentro dela, em bytes. Múltiplo do tamanho de uma página.
    pub offset: u64,
    /// O que o programa mudar fica só com ele. Cada página é copiada no primeiro uso.
    pub private: bool,
    /// Pode vir a aceitar escrita, se não for `private`.
    pub writable: bool,
}

/// Espaço de endereços de um processo. Endereços e tamanhos vêm do programa e
/// não são confiáveis: a implementação confere todos.
pub trait Memory {
    /// Mapeia páginas zeradas em um endereço exato, sem substituir nada.
    fn map(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError>;
    /// Escolhe uma faixa livre, que não será oferecida de novo, sem mapeá-la.
    fn reserve(&mut self, len: u64) -> Result<u64, MemError>;
    /// Mapeia páginas zeradas onde houver espaço.
    fn map_anywhere(&mut self, len: u64, prot: Prot) -> Result<u64, MemError> {
        let at = self.reserve(len)?;
        self.map(at, len, prot)?;
        Ok(at)
    }
    /// Nenhuma página da faixa está mapeada?
    fn is_free(&mut self, addr: u64, len: u64) -> bool;
    /// Permissões da página que contém `addr`, se estiver mapeada.
    fn query(&mut self, addr: u64) -> Option<Prot>;
    /// Mostra uma `Section` em um endereço exato, sem substituir nada. Usar uma página depois
    /// do fim dela é uma falha.
    fn show(&mut self, addr: u64, len: u64, prot: Prot, mapping: Mapping) -> Result<(), MemError>;
    /// Grava nos arquivos o que foi mudado pela memória nesta faixa. Pode ceder a vez.
    fn flush(&mut self, addr: u64, len: u64) -> Result<(), FsError>;
    /// Esquece o conteúdo da faixa: a memória volta a ser zero, e a de uma `Section`, o que
    /// ela tem. Continua mapeada.
    fn discard(&mut self, addr: u64, len: u64) -> Result<(), MemError>;
    /// Se `addr` está em memória dividida, o número da `Section` e a posição nela.
    fn shared(&mut self, addr: u64) -> Option<(u64, u64)>;
    /// Traz do disco o que faltar na faixa. Depois disso, e até o fim da chamada, usá-la não
    /// cede a vez; sem isso, qualquer acesso à memória do programa pode ceder.
    fn prepare(&mut self, _addr: u64, _len: u64) {}
    fn unmap(&mut self, addr: u64, len: u64) -> Result<(), MemError>;
    fn protect(&mut self, addr: u64, len: u64, prot: Prot) -> Result<(), MemError>;
    /// Lê com as permissões do programa.
    fn read(&mut self, addr: u64, buf: &mut [u8]) -> Result<(), MemError>;
    /// Grava com as permissões do programa.
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), MemError>;
}

/// O que o kernel oferece tanto ao carregar um programa quanto depois.
pub trait Host {
    /// Bytes imprevisíveis; `false` se o processador não tiver fonte adequada.
    fn random(&mut self, buf: &mut [u8]) -> bool;
    /// Arquivo do disco de boot, pelo nome, sem diferenciar maiúsculas.
    fn file(&self, name: &str) -> Option<&'static [u8]>;
    /// Núcleos do processador em uso, no máximo 64.
    fn cores(&self) -> u32;
}

/// O que continua disponível enquanto um processo termina.
pub trait Common {
    /// Disco de dados. Sem disco, toda operação devolve `NoVolume`.
    fn files(&mut self) -> &mut dyn Files;
    /// Rede, até onde a sandbox do processo permite.
    fn net(&mut self) -> &mut dyn net::Network;
    /// Acorda uma thread que esteja em `Outcome::Wait` ou suspensa.
    fn wake(&mut self, thread: u32);
    /// Algo dividido entre processos mudou: quem espera com `shared` deve olhar de novo.
    fn notify(&mut self);
    /// Encerra outro processo.
    fn kill(&mut self, life: &Life, code: i32);
}

/// O que o kernel oferece a um processo durante uma chamada de sistema.
pub trait Services: Host + Common {
    fn memory(&mut self) -> &mut dyn Memory;
    /// Placa de vídeo, para quem tiver permissão.
    fn video(&mut self) -> &mut dyn Video;
    fn windows(&mut self) -> &mut dyn window::Windows;
    fn sound(&mut self) -> &mut dyn sound::Sound;
    /// De onde vem a memória de uma `Section`.
    fn backing(&self) -> &'static dyn section::Backing;
    fn pid(&self) -> u32;
    /// O processo atual.
    fn life(&self) -> Arc<Life>;
    /// Todos os processos que ainda não terminaram.
    fn lives(&self) -> Vec<Arc<Life>>;
    /// Entrega um sinal a um processo Linux; um de Windows é encerrado se o sinal faria
    /// isso.
    fn signal(&mut self, life: &Life, signal: u32);
    /// Executa um programa em um processo novo.
    fn launch(&mut self, launch: &mut Launch) -> Result<Arc<Life>, LaunchError>;
    /// Prepara a troca do programa deste processo por outro. Se der certo, a chamada deve
    /// devolver `Outcome::Replace`.
    fn replace(&mut self, launch: &mut Launch) -> Result<(), LaunchError>;
    /// Cria um processo que continua do mesmo ponto, com zero como resultado da chamada.
    /// `None` se não houver recursos: `process` é então descartado sem `finish`.
    fn fork(&mut self, process: Box<dyn Process>, how: &Fork) -> Option<Arc<Life>>;
    fn console_write(&mut self, data: &[u8]);
    /// Copia uma linha digitada. `None` se ainda não há uma completa: a camada deve
    /// devolver `Outcome::Wait` com `input` e tentar de novo em `resume`.
    fn console_read(&mut self, buf: &mut [u8]) -> Option<usize>;
    /// Há uma linha para `console_read`?
    fn console_ready(&mut self) -> bool;
    /// Modo do teclado. O console o devolve ao normal quando o programa termina.
    fn console_mode(&mut self) -> &'static io::Locked<ConsoleMode>;
    /// (linhas, colunas)
    fn console_size(&self) -> (u16, u16);
    /// Memória do computador e quanto está livre, em bytes. Uma sandbox não a esconde.
    fn ram(&self) -> (u64, u64);
    /// Tempo desde o início do kernel.
    fn uptime_ns(&self) -> u64;
    /// Segundos desde 1970 no início do kernel.
    fn boot_time(&self) -> u64;
    /// Prazo para uma espera de `ns`, em `uptime_ns`. Leva em conta que o tique atual
    /// já começou, para que nunca se espere menos que o pedido.
    fn after(&self, ns: u64) -> u64 {
        self.uptime_ns().saturating_add(ns).saturating_add(if ns > 0 { TICK_NS } else { 0 })
    }
    /// Passa a vez assim que esta chamada terminar.
    fn yield_now(&mut self);
    /// Número da thread que fez a chamada. O da primeira é igual a `pid`.
    fn thread(&self) -> u32;
    /// Número do núcleo em que esta chamada está, a partir de zero.
    fn core(&self) -> u32;
    /// Em que núcleos uma thread deste processo pode rodar, um bit para cada. `None` se ela
    /// não existe.
    fn affinity(&self, thread: u32) -> Option<u64>;
    /// Escolhe os núcleos em que uma thread deste processo pode rodar; os que não existem
    /// são ignorados. `false` se não restar nenhum ou se ela não existir.
    fn set_affinity(&mut self, thread: u32, mask: u64) -> bool;
    /// Ao voltar, tudo o que este processo gravou antes já é visto pelas threads dele que
    /// rodam em outros núcleos, e o que elas gravaram, por esta.
    fn barrier(&mut self);
    /// Cria uma thread neste processo. Ela só começa depois desta chamada.
    fn spawn(&mut self, start: Start) -> Option<u32>;
    /// Base do segmento FS, usada para dados locais de thread.
    fn set_tls(&mut self, addr: u64) -> bool;
    fn log_unknown(&mut self, number: u64);
    /// Registra uma exceção que o programa não tratou.
    fn log_exception(&mut self, code: u32, addr: u64);
    /// Registradores da thread atual, como estavam no programa.
    fn context(&mut self) -> Context;
    /// Troca os registradores com que a thread volta ao programa. `false` se não forem
    /// aceitáveis. Uma chamada de sistema deve então devolver `Outcome::Jump`.
    fn set_context(&mut self, context: &Context) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleMode {
    /// Entrega linhas inteiras, com edição.
    pub lines: bool,
    /// Mostra o que é digitado.
    pub echo: bool,
}

impl ConsoleMode {
    pub const NORMAL: Self = Self { lines: true, echo: true };
}

/// Opções de `Services::fork`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fork {
    pub stack: Option<u64>,
    pub tls: Option<u64>,
    /// Onde gravar, na memória do processo novo, o número dele.
    pub number_at: Option<u64>,
    /// Usa a mesma memória, em vez de uma cópia, até executar outro programa.
    pub share: bool,
}

/// Resolução do relógio do kernel.
pub const TICK_NS: u64 = 10_000_000;

/// Estado inicial de uma thread nova.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Cópia de quem chama, que volta da mesma chamada com zero, em outra pilha.
    Copy { stack: u64, tls: Option<u64> },
    /// Começa em `entry`, com `args` em RCX e RDX.
    At { entry: u64, stack: u64, args: [u64; 2], gs_base: u64, suspended: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Valor a devolver em RAX, já no formato da camada (NTSTATUS ou -errno).
    Return(u64),
    /// Volta com os registradores dados a `Services::set_context`.
    Jump,
    /// Encerra o processo, com todas as threads.
    Exit(i32),
    /// Encerra só esta thread. Se for a última, o processo termina com este código.
    ExitThread(i32),
    /// Passa ao programa preparado por `Services::replace`.
    Replace,
    /// Suspende a thread até `Common::wake`, até o instante `until` (em `uptime_ns`), até
    /// chegar algo do teclado, com `input`, ou até o próximo `Common::notify`, com
    /// `shared`. Depois o kernel chama `resume`.
    Wait { until: Option<u64>, input: bool, shared: bool },
}

impl Outcome {
    /// Espera só por `Common::wake` ou pelo prazo.
    pub const fn wait(until: Option<u64>) -> Self {
        Self::Wait { until, input: false, shared: false }
    }
}

/// Estado que a camada guarda para cada processo. O kernel atende uma chamada por vez
/// em cada processo, então as threads nunca o alteram ao mesmo tempo.
pub trait Process: Send {
    fn syscall(&mut self, regs: &SyscallRegs, sys: &mut dyn Services) -> Outcome;
    /// Continua a chamada que devolveu `Outcome::Wait`, com os mesmos registradores.
    /// Pode ser chamada antes da hora, e então deve devolver `Wait` de novo.
    fn resume(&mut self, regs: &SyscallRegs, sys: &mut dyn Services) -> Outcome;
    /// A thread atual causou uma falha. `true` se a camada a desviou, com
    /// `Services::set_context`, para um tratador do programa; senão ele é encerrado.
    fn fault(&mut self, _fault: Fault, _sys: &mut dyn Services) -> bool {
        false
    }
    /// Chamada antes de voltar ao programa quando `Life::attention` está ligado. Pode
    /// desviar a thread, com `Services::set_context`, ou encerrar o processo.
    fn attend(&mut self, _sys: &mut dyn Services) -> Option<Outcome> {
        None
    }
    /// Código de saída de um programa encerrado por uma falha.
    fn fault_code(&self, fault: Fault) -> i32;
    /// Chamado uma vez quando o processo termina, por qualquer motivo, para fechar o
    /// que ele deixou aberto.
    fn finish(&mut self, sys: &mut dyn Common);
}

pub struct Program {
    pub entry: u64,
    pub stack: u64,
    /// Base inicial do segmento GS (bloco da thread, no Windows).
    pub gs_base: u64,
    pub process: Box<dyn Process>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    Unsupported,
    /// Falta o carregador de bibliotecas que o programa pede.
    MissingLoader(String),
    Malformed,
    /// Falta um arquivo do sistema no disco de boot.
    MissingSystemFile,
    Memory(MemError),
}

impl From<MemError> for LoadError {
    fn from(e: MemError) -> Self {
        Self::Memory(e)
    }
}

/// Implementado por cada camada.
pub trait Subsystem: Sync {
    fn personality(&self) -> Personality;
    fn name(&self) -> &'static str;
    /// Já consegue executar programas?
    fn ready(&self) -> bool;
    /// O último programa da sandbox `number` terminou: o que só eles dividiam pode sumir.
    fn emptied(&self, _number: u32, _sys: &mut dyn Common) {}
    /// Caminho de outro executável que precisa ser carregado junto com `image`.
    fn interpreter(&self, _image: &[u8]) -> Result<Option<String>, LoadError> {
        Ok(None)
    }
    /// Prepara `memory`, um espaço vazio, para executar `image` como pedido.
    /// `interpreter` é o conteúdo do arquivo pedido pela função de mesmo nome.
    fn load(
        &self,
        image: &[u8],
        interpreter: Option<&[u8]>,
        launch: &mut Launch,
        memory: &mut dyn Memory,
        host: &mut dyn Host,
    ) -> Result<Program, LoadError>;
}

/// Descobre, pelo cabeçalho, qual camada deve receber um executável.
pub fn identify(image: &[u8]) -> Option<(Personality, Machine)> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(*image.get(o..)?.first_chunk()?));
    if image.starts_with(b"\x7fELF") {
        return Some((
            Personality::Linux,
            match u16_at(18)? {
                3 => Machine::X86,
                62 => Machine::X86_64,
                m => Machine::Other(m),
            },
        ));
    }
    if image.starts_with(b"MZ") {
        let pe = u32::from_le_bytes(*image.get(0x3c..)?.first_chunk()?) as usize;
        let header = image.get(pe..)?;
        if !header.starts_with(b"PE\0\0") {
            return None; // programa DOS puro
        }
        return Some((
            Personality::Nt,
            match u16::from_le_bytes(*header.get(4..)?.first_chunk()?) {
                0x014c => Machine::X86,
                0x8664 => Machine::X86_64,
                m => Machine::Other(m),
            },
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies() {
        let mut elf = [0u8; 64];
        elf[..4].copy_from_slice(b"\x7fELF");
        elf[18] = 62;
        assert_eq!(identify(&elf), Some((Personality::Linux, Machine::X86_64)));
        let mut pe = [0u8; 0x50];
        pe[..2].copy_from_slice(b"MZ");
        assert_eq!(identify(&pe), None);
        pe[0x3c] = 0x40;
        pe[0x40..0x46].copy_from_slice(b"PE\0\0\x4c\x01");
        assert_eq!(identify(&pe), Some((Personality::Nt, Machine::X86)));
        pe[0x3c..0x40].fill(0xff);
        assert_eq!(identify(&pe), None);
        assert_eq!(identify(b"MZ"), None);
        assert_eq!(identify(b""), None);
    }
}
