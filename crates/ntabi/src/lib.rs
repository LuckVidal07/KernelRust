//! Fronteira entre a nossa `ntdll.dll` e o kernel: números de chamada, códigos e
//! estruturas. Os nomes, códigos NTSTATUS e deslocamentos do TEB e do PEB são os
//! publicados pela Microsoft e pelo projeto Wine. Os números de chamada são nossos:
//! no Windows eles mudam entre versões, e os programas usam as DLLs, não os números.
#![no_std]

pub mod args;
pub mod net;

/// Convenção: número em RAX; argumentos em R10, RDX, R8, R9 e depois na pilha, a
/// partir de RSP+0x28 no momento de `syscall`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    TerminateProcess = 0,
    WriteFile,
    ReadFile,
    AllocateVirtualMemory,
    FreeVirtualMemory,
    ProtectVirtualMemory,
    QueryVirtualMemory,
    DelayExecution,
    YieldExecution,
    QuerySystemTime,
    QueryPerformanceCounter,
    /// Próprias do Fusao, sem equivalente no Windows.
    MapImage,
    Random,
    ConsoleSize,
    Close,
    CreateFile,
    OpenFile,
    QueryInformationFile,
    SetInformationFile,
    QueryDirectoryFile,
    QueryFullAttributesFile,
    QueryVolumeInformationFile,
    FlushBuffersFile,
    DuplicateObject,
    CreateThread,
    TerminateThread,
    ResumeThread,
    QueryInformationThread,
    WaitForSingleObject,
    WaitForMultipleObjects,
    CreateEvent,
    SetEvent,
    ResetEvent,
    CreateMutant,
    ReleaseMutant,
    CreateSemaphore,
    ReleaseSemaphore,
    /// Próprias do Fusao.
    WaitOnAddress,
    WakeByAddress,
    /// Própria do Fusao: endereço que recebe as exceções do processo.
    SetDispatcher,
    Continue,
    RaiseException,
    /// Próprias do Fusao, daqui em diante: processos, canos e operações em andamento.
    CreateProcess,
    OpenProcess,
    QueryProcess,
    OpenNamed,
    HandleFlags,
    CreatePipe,
    CreateNamedPipe,
    PipeControl,
    WaitPipe,
    CancelIo,
    Affinity,
    Barrier,
    WaitIo,
    CreatePort,
    PostPort,
    RemovePort,
    CreateJob,
    AssignJob,
    SetJob,
    QueryJob,
    TerminateJob,
    QueueApc,
    NextApc,
    ConsoleMode,
    CreateTimer,
    SetTimer,
    /// Próprias do Fusao: criar um soquete e as demais operações de rede, com os argumentos
    /// de `NtDeviceIoControlFile`.
    OpenSocket,
    Network,
    /// Seções, com os argumentos das funções do Windows.
    CreateSection,
    MapView,
    UnmapView,
    FlushView,
    /// Placa de vídeo: operação de `video` e até três argumentos.
    Video,
    /// Janelas: operação de `window` e até três argumentos.
    Window,
    /// Memória do computador: total e livre, em bytes.
    Ram,
    /// Som: operação de `sound` e até três argumentos.
    Sound,
}

impl Call {
    pub const ALL: [Self; 78] = [
        Self::TerminateProcess,
        Self::WriteFile,
        Self::ReadFile,
        Self::AllocateVirtualMemory,
        Self::FreeVirtualMemory,
        Self::ProtectVirtualMemory,
        Self::QueryVirtualMemory,
        Self::DelayExecution,
        Self::YieldExecution,
        Self::QuerySystemTime,
        Self::QueryPerformanceCounter,
        Self::MapImage,
        Self::Random,
        Self::ConsoleSize,
        Self::Close,
        Self::CreateFile,
        Self::OpenFile,
        Self::QueryInformationFile,
        Self::SetInformationFile,
        Self::QueryDirectoryFile,
        Self::QueryFullAttributesFile,
        Self::QueryVolumeInformationFile,
        Self::FlushBuffersFile,
        Self::DuplicateObject,
        Self::CreateThread,
        Self::TerminateThread,
        Self::ResumeThread,
        Self::QueryInformationThread,
        Self::WaitForSingleObject,
        Self::WaitForMultipleObjects,
        Self::CreateEvent,
        Self::SetEvent,
        Self::ResetEvent,
        Self::CreateMutant,
        Self::ReleaseMutant,
        Self::CreateSemaphore,
        Self::ReleaseSemaphore,
        Self::WaitOnAddress,
        Self::WakeByAddress,
        Self::SetDispatcher,
        Self::Continue,
        Self::RaiseException,
        Self::CreateProcess,
        Self::OpenProcess,
        Self::QueryProcess,
        Self::OpenNamed,
        Self::HandleFlags,
        Self::CreatePipe,
        Self::CreateNamedPipe,
        Self::PipeControl,
        Self::WaitPipe,
        Self::CancelIo,
        Self::Affinity,
        Self::Barrier,
        Self::WaitIo,
        Self::CreatePort,
        Self::PostPort,
        Self::RemovePort,
        Self::CreateJob,
        Self::AssignJob,
        Self::SetJob,
        Self::QueryJob,
        Self::TerminateJob,
        Self::QueueApc,
        Self::NextApc,
        Self::ConsoleMode,
        Self::CreateTimer,
        Self::SetTimer,
        Self::OpenSocket,
        Self::Network,
        Self::CreateSection,
        Self::MapView,
        Self::UnmapView,
        Self::FlushView,
        Self::Video,
        Self::Window,
        Self::Ram,
        Self::Sound,
    ];
}

pub mod status {
    pub const SUCCESS: u32 = 0;
    pub const WAIT_0: u32 = 0;
    pub const ABANDONED_WAIT_0: u32 = 0x80;
    pub const TIMEOUT: u32 = 0x102;
    pub const PENDING: u32 = 0x103;
    /// Uma rotina assíncrona interrompeu a espera.
    pub const USER_APC: u32 = 0xc0;
    /// Criar um objeto com o nome de um que já existe o abre, com este aviso.
    pub const OBJECT_NAME_EXISTS: u32 = 0x4000_0000;
    pub const BREAKPOINT: u32 = 0x8000_0003;
    pub const SINGLE_STEP: u32 = 0x8000_0004;
    pub const LONGJUMP: u32 = 0x8000_0026;
    pub const UNWIND_CONSOLIDATE: u32 = 0x8000_0029;
    pub const DATATYPE_MISALIGNMENT: u32 = 0x8000_0002;
    pub const BUFFER_OVERFLOW: u32 = 0x8000_0005;
    pub const NO_MORE_FILES: u32 = 0x8000_0006;
    pub const NOT_IMPLEMENTED: u32 = 0xc000_0002;
    pub const INVALID_INFO_CLASS: u32 = 0xc000_0003;
    pub const INFO_LENGTH_MISMATCH: u32 = 0xc000_0004;
    pub const ACCESS_VIOLATION: u32 = 0xc000_0005;
    pub const NOT_MAPPED_VIEW: u32 = 0xc000_0019;
    pub const INVALID_VIEW_SIZE: u32 = 0xc000_001f;
    pub const INVALID_FILE_FOR_SECTION: u32 = 0xc000_0020;
    pub const SECTION_TOO_BIG: u32 = 0xc000_0040;
    pub const MAPPED_FILE_SIZE_ZERO: u32 = 0xc000_011e;
    pub const MAPPED_ALIGNMENT: u32 = 0xc000_0220;
    pub const INVALID_HANDLE: u32 = 0xc000_0008;
    pub const INVALID_PARAMETER: u32 = 0xc000_000d;
    pub const NO_SUCH_DEVICE: u32 = 0xc000_000e;
    pub const NO_SUCH_FILE: u32 = 0xc000_000f;
    pub const INVALID_DEVICE_REQUEST: u32 = 0xc000_0010;
    pub const END_OF_FILE: u32 = 0xc000_0011;
    pub const NO_MEMORY: u32 = 0xc000_0017;
    pub const CONFLICTING_ADDRESSES: u32 = 0xc000_0018;
    pub const ILLEGAL_INSTRUCTION: u32 = 0xc000_001d;
    pub const ACCESS_DENIED: u32 = 0xc000_0022;
    pub const NONCONTINUABLE_EXCEPTION: u32 = 0xc000_0025;
    pub const INVALID_DISPOSITION: u32 = 0xc000_0026;
    pub const UNWIND: u32 = 0xc000_0027;
    pub const BAD_STACK: u32 = 0xc000_0028;
    pub const INVALID_UNWIND_TARGET: u32 = 0xc000_0029;
    pub const DISK_CORRUPT_ERROR: u32 = 0xc000_0032;
    pub const OBJECT_TYPE_MISMATCH: u32 = 0xc000_0024;
    pub const MUTANT_NOT_OWNED: u32 = 0xc000_0046;
    pub const SEMAPHORE_LIMIT_EXCEEDED: u32 = 0xc000_0047;
    pub const OBJECT_NAME_INVALID: u32 = 0xc000_0033;
    pub const OBJECT_NAME_NOT_FOUND: u32 = 0xc000_0034;
    pub const OBJECT_NAME_COLLISION: u32 = 0xc000_0035;
    pub const OBJECT_PATH_NOT_FOUND: u32 = 0xc000_003a;
    pub const SHARING_VIOLATION: u32 = 0xc000_0043;
    pub const INVALID_IMAGE_FORMAT: u32 = 0xc000_007b;
    pub const DISK_FULL: u32 = 0xc000_007f;
    pub const INSTANCE_NOT_AVAILABLE: u32 = 0xc000_00ab;
    pub const PIPE_NOT_AVAILABLE: u32 = 0xc000_00ac;
    pub const DEVICE_NOT_READY: u32 = 0xc000_00a3;
    pub const INSUFFICIENT_RESOURCES: u32 = 0xc000_009a;
    pub const INVALID_PIPE_STATE: u32 = 0xc000_00ad;
    pub const PIPE_BUSY: u32 = 0xc000_00ae;
    pub const PIPE_DISCONNECTED: u32 = 0xc000_00b0;
    pub const PIPE_CLOSING: u32 = 0xc000_00b1;
    pub const PIPE_CONNECTED: u32 = 0xc000_00b2;
    pub const PIPE_LISTENING: u32 = 0xc000_00b3;
    pub const IO_TIMEOUT: u32 = 0xc000_00b5;
    pub const PIPE_EMPTY: u32 = 0xc000_00d9;
    pub const PIPE_BROKEN: u32 = 0xc000_014b;
    pub const DEVICE_REMOVED: u32 = 0xc000_02b6;
    pub const QUOTA_EXCEEDED: u32 = 0xc000_0044;
    pub const CANCELLED: u32 = 0xc000_0120;
    pub const PROCESS_IS_TERMINATING: u32 = 0xc000_010a;
    pub const ABANDONED: u32 = 0xc000_0098;
    pub const FLOAT_INVALID_OPERATION: u32 = 0xc000_0090;
    pub const INTEGER_DIVIDE_BY_ZERO: u32 = 0xc000_0094;
    pub const FILE_IS_A_DIRECTORY: u32 = 0xc000_00ba;
    pub const NOT_SUPPORTED: u32 = 0xc000_00bb;
    pub const DIRECTORY_NOT_EMPTY: u32 = 0xc000_0101;
    pub const NOT_A_DIRECTORY: u32 = 0xc000_0103;
    pub const TOO_MANY_OPENED_FILES: u32 = 0xc000_011f;
    pub const DLL_NOT_FOUND: u32 = 0xc000_0135;
    pub const ENTRYPOINT_NOT_FOUND: u32 = 0xc000_0139;
    pub const IO_DEVICE_ERROR: u32 = 0xc000_0185;
    pub const LOCAL_DISCONNECT: u32 = 0xc000_013b;
    pub const INVALID_ADDRESS: u32 = 0xc000_0141;
    pub const INVALID_BUFFER_SIZE: u32 = 0xc000_0206;
    pub const INVALID_ADDRESS_COMPONENT: u32 = 0xc000_0207;
    pub const ADDRESS_ALREADY_EXISTS: u32 = 0xc000_020a;
    pub const CONNECTION_RESET: u32 = 0xc000_020d;
    pub const NOT_FOUND: u32 = 0xc000_0225;
    pub const CONNECTION_REFUSED: u32 = 0xc000_0236;
    pub const ADDRESS_ALREADY_ASSOCIATED: u32 = 0xc000_0238;
    pub const ADDRESS_NOT_ASSOCIATED: u32 = 0xc000_0239;
    pub const CONNECTION_INVALID: u32 = 0xc000_023a;
    pub const CONNECTION_ACTIVE: u32 = 0xc000_023b;
    pub const NETWORK_UNREACHABLE: u32 = 0xc000_023c;
    pub const STACK_BUFFER_OVERRUN: u32 = 0xc000_0409;
    pub const FILE_TOO_LARGE: u32 = 0xc000_0904;
}

/// Classes de informação de arquivos e volumes.
pub mod info {
    pub const BASIC: u32 = 4;
    pub const STANDARD: u32 = 5;
    pub const INTERNAL: u32 = 6;
    pub const ACCESS: u32 = 8;
    pub const NAME: u32 = 9;
    pub const RENAME: u32 = 10;
    pub const DISPOSITION: u32 = 13;
    pub const POSITION: u32 = 14;
    pub const MODE: u32 = 16;
    pub const ALLOCATION: u32 = 19;
    pub const END_OF_FILE: u32 = 20;
    pub const PIPE: u32 = 23;
    pub const PIPE_LOCAL: u32 = 24;
    /// Associa uma porta de conclusão.
    pub const COMPLETION: u32 = 30;
    pub const NETWORK_OPEN: u32 = 34;
    pub const ATTRIBUTE_TAG: u32 = 35;
    pub const COMPLETION_MODE: u32 = 41;
    pub const DISPOSITION_EX: u32 = 64;
    pub const RENAME_EX: u32 = 65;

    pub const FS_SIZE: u32 = 3;
    pub const FS_DEVICE: u32 = 4;
}

pub mod mem {
    pub const COMMIT: u32 = 0x1000;
    pub const RESERVE: u32 = 0x2000;
    pub const DECOMMIT: u32 = 0x4000;
    pub const RELEASE: u32 = 0x8000;
    pub const FREE: u32 = 0x1_0000;
    pub const PRIVATE: u32 = 0x2_0000;
    pub const MAPPED: u32 = 0x4_0000;
    /// Endereços de reserva são múltiplos deste valor.
    pub const GRANULARITY: u64 = 0x1_0000;

    pub const NOACCESS: u32 = 0x01;
    pub const READONLY: u32 = 0x02;
    pub const READWRITE: u32 = 0x04;
    pub const WRITECOPY: u32 = 0x08;
    pub const EXECUTE: u32 = 0x10;
    pub const EXECUTE_READ: u32 = 0x20;
    pub const EXECUTE_READWRITE: u32 = 0x40;
    pub const EXECUTE_WRITECOPY: u32 = 0x80;
}

pub const CURRENT_PROCESS: u64 = u64::MAX;
pub const CURRENT_THREAD: u64 = u64::MAX - 1;
/// Código de saída de uma thread que ainda não terminou.
pub const STILL_ACTIVE: u32 = 259;
pub const STDIN: u64 = 4;
pub const STDOUT: u64 = 8;
pub const STDERR: u64 = 12;

/// Deslocamentos no bloco da thread (TEB), apontado por GS.
pub mod teb {
    pub const STACK_BASE: usize = 0x08;
    pub const STACK_LIMIT: usize = 0x10;
    /// Fibra em execução.
    pub const FIBER: usize = 0x20;
    pub const SELF: usize = 0x30;
    pub const PROCESS_ID: usize = 0x40;
    pub const THREAD_ID: usize = 0x48;
    pub const TLS_VECTOR: usize = 0x58;
    pub const PEB: usize = 0x60;
    pub const LAST_ERROR: usize = 0x68;
    pub const TLS_SLOTS: usize = 0x1480;
    /// Depois do fim do TEB do Windows, dados por thread das nossas DLLs: `errno`,
    /// semente de `rand` e posição de `strtok`, da `msvcrt`, e valores FLS.
    pub const ERRNO: usize = 0x1900;
    pub const SEED: usize = 0x1908;
    pub const STRTOK: usize = 0x1910;
    /// Tratamento de C++ da `msvcrt`: blocos `catch` em execução e estado pendente.
    pub const CATCHES: usize = 0x1918;
    pub const PENDING_FRAME: usize = 0x1920;
    pub const PENDING_STATE: usize = 0x1928;
    /// `struct tm` e texto devolvidos por `gmtime` e `asctime`.
    pub const TIME: usize = 0x1930;
    pub const TIME_TEXT: usize = 0x1958;
    /// Posições de `wcstok` e do texto de `strerror`.
    pub const WCSTOK: usize = 0x1980;
    pub const ERROR_TEXT: usize = 0x1988;
    /// Exceção de C++ em tratamento, seus registradores e quantas ainda não foram pegas.
    pub const CURRENT: usize = 0x19e8;
    pub const CURRENT_CONTEXT: usize = 0x19f0;
    pub const UNCAUGHT: usize = 0x19f8;
    pub const FLS: usize = 0x1a00;
    pub const FLS_SLOTS: usize = 128;
    pub const SIZE: usize = 0x2000;
}

/// Deslocamentos em CONTEXT, os registradores de uma thread.
pub mod context {
    pub const FLAGS: usize = 0x30;
    pub const MXCSR: usize = 0x34;
    /// CS, DS, ES, FS, GS e SS, de 16 bits.
    pub const SEGMENTS: usize = 0x38;
    pub const EFLAGS: usize = 0x44;
    /// RAX a R15, na numeração do processador.
    pub const GENERAL: usize = 0x78;
    pub const RIP: usize = 0xf8;
    /// Área no formato de `fxsave64`.
    pub const FLOAT: usize = 0x100;
    pub const SIZE: usize = 0x4d0;

    pub const AMD64: u32 = 0x10_0000;
    pub const CONTROL: u32 = 1;
    pub const INTEGER: u32 = 2;
    pub const FLOATING_POINT: u32 = 8;
    /// Controle, inteiros, segmentos e ponto flutuante.
    pub const FULL: u32 = AMD64 | 0xf;
}

/// EXCEPTION_RECORD.
pub mod record {
    pub const SIZE: usize = 152;
    pub const MAX_PARAMETERS: usize = 15;
    pub const NONCONTINUABLE: u32 = 1;
    pub const UNWINDING: u32 = 2;
    pub const EXIT_UNWIND: u32 = 4;
    pub const STACK_INVALID: u32 = 8;
    pub const NESTED_CALL: u32 = 0x10;
    pub const TARGET_UNWIND: u32 = 0x20;
    pub const COLLIDED_UNWIND: u32 = 0x40;
    /// Algum bit que só aparece ao desfazer a pilha.
    pub const UNWIND: u32 = 0x66;
}

/// O kernel entrega uma exceção com o CONTEXT no topo da pilha e o EXCEPTION_RECORD
/// nesta distância dele, como no Windows.
pub const RECORD_AT: usize = 0x4f0;
/// Depois dele vem RIP, CS, EFLAGS, RSP e SS do código interrompido, como em uma
/// interrupção, para quem percorrer a pilha.
pub const MACHINE_FRAME_AT: usize = 0x590;

/// Deslocamentos no bloco do processo (PEB).
pub mod peb {
    pub const IMAGE_BASE: usize = 0x10;
    pub const PARAMETERS: usize = 0x20;
    pub const HEAP: usize = 0x30;
    pub const PROCESSORS: usize = 0xb8;
    pub const OS_MAJOR: usize = 0x118;
    pub const OS_MINOR: usize = 0x11c;
    pub const OS_BUILD: usize = 0x120;
    pub const OS_PLATFORM: usize = 0x124;
}

/// Deslocamentos nos parâmetros do processo. Textos são `UNICODE_STRING`: tamanho e
/// capacidade em bytes (u16 cada) e, oito bytes depois, o ponteiro.
pub mod params {
    pub const STDIN: usize = 0x20;
    pub const STDOUT: usize = 0x28;
    pub const STDERR: usize = 0x30;
    pub const CURRENT_DIR: usize = 0x38;
    pub const IMAGE_PATH: usize = 0x60;
    pub const COMMAND_LINE: usize = 0x70;
    pub const ENVIRONMENT: usize = 0x80;
    pub const HEADER: usize = 0x400;
}

/// Pedido de `Call::CreateProcess`, montado pela `kernel32`. Os textos são UTF-16, com o
/// tamanho em unidades; um ponteiro nulo pede o que o próprio processo usa.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NewProcess {
    pub image: [u64; 2],
    pub line: [u64; 2],
    /// Bloco de variáveis, com o zero final.
    pub environment: [u64; 2],
    pub folder: [u64; 2],
    /// Entrada, saída e saída de erros do programa novo.
    pub streams: [u64; 3],
    /// Únicos handles herdados, se o endereço não for nulo.
    pub list: [u64; 2],
    pub flags: u64,
}

pub mod new_process {
    pub const INHERIT: u64 = 1;
    pub const SUSPENDED: u64 = 2;
    /// Os handles de herança do processo e da thread devolvidos.
    pub const PROCESS_INHERITABLE: u64 = 4;
    pub const THREAD_INHERITABLE: u64 = 8;
    /// `streams` foi escolhido por quem pediu, e não copiado do próprio processo.
    pub const STREAMS: u64 = 16;
    /// Não entra nos grupos de quem o cria.
    pub const BREAKAWAY: u64 = 32;
}

/// Operações de `Call::Video`.
pub mod video {
    pub const OPEN: u32 = 0;
    pub const CLOSE: u32 = 1;
    /// Endereço e tamanho dos comandos.
    pub const SUBMIT: u32 = 2;
    /// Identificador da memória do Vulkan, ou zero, tamanho, e onde gravar o endereço e o
    /// número do recurso, de 64 bits cada.
    pub const SHARE: u32 = 3;
    /// Endereço devolvido por `SHARE`.
    pub const UNSHARE: u32 = 4;
}

/// Operações de `Call::Sound`.
pub mod sound {
    /// Lugar para quantas amostras, e onde gravar o número da fila (32 bits).
    pub const OPEN: u32 = 0;
    pub const CLOSE: u32 = 1;
    /// Fila (metade baixa) e quantas amostras (metade alta), o endereço delas e onde gravar
    /// quantas couberam (32 bits). Cada amostra são dois números de 16 bits, a 48 kHz.
    pub const WRITE: u32 = 2;
    /// Fila e onde gravar dois números de 64 bits: amostras à espera e já tocadas.
    pub const STATE: u32 = 3;
    /// Fila, o que fazer e um valor.
    pub const CONTROL: u32 = 4;

    pub const PLAY: u64 = 0;
    pub const PAUSE: u64 = 1;
    pub const CLEAR: u64 = 2;
    /// Esquerdo na metade baixa e direito na alta, até 256.
    pub const VOLUME: u64 = 3;

    /// Maior escrita de uma vez.
    pub const MAX_WRITE: u32 = 4800;
}

/// Janelas, em `Call::Window`. Todos os valores nas estruturas têm 32 bits; endereços e os
/// valores dos recados ocupam dois, primeiro a metade baixa.
pub mod window {
    /// Onde gravar: largura, altura, x, y, botões, teclas de combinação, janela com o teclado e
    /// altura sem a barra de tarefas.
    pub const DESK: u32 = 0;
    /// Pedido (área, opções, estado, endereço e tamanho do título) e onde gravar o número.
    pub const CREATE: u32 = 1;
    pub const DESTROY: u32 = 2;
    /// Janela, o que mudar e quatro valores.
    pub const CHANGE: u32 = 3;
    /// Janela e onde gravar: conteúdo, área com moldura, estado e se tem o teclado.
    pub const INFO: u32 = 4;
    /// Janela e pedido: área, endereço dos pontos e pontos por linha.
    pub const PRESENT: u32 = 5;
    /// Onde gravar o próximo evento: janela, tipo e valores. `NO_MORE_FILES` se não houver.
    pub const NEXT: u32 = 6;
    /// Thread e recado: janela, mensagem e dois valores de 64 bits.
    pub const POST: u32 = 7;
    /// Abre um programa como o menu do sistema faria: linha e pasta, cada uma com endereço e
    /// tamanho. Só para as ferramentas do sistema.
    pub const OPEN: u32 = 8;

    /// Opções de uma janela.
    pub const FRAME: i32 = 1;
    pub const RESIZABLE: i32 = 2;
    pub const ABOVE: i32 = 4;
    pub const ACTIVATE: i32 = 8;
    pub const ANYWHERE: i32 = 16;
    /// Só na criação: nunca recebe o teclado, como os menus.
    pub const PASSIVE: i32 = 32;

    pub const HIDDEN: i32 = 0;
    pub const NORMAL: i32 = 1;
    pub const MINIMIZED: i32 = 2;
    pub const MAXIMIZED: i32 = 3;

    pub const SET_AREA: i32 = 0;
    /// Endereço e tamanho.
    pub const SET_TITLE: i32 = 1;
    /// Estado e se pede o teclado.
    pub const SET_SHOW: i32 = 2;
    pub const SET_ACTIVE: i32 = 3;
    pub const SET_STYLE: i32 = 4;
    /// Forma do ponteiro: número de `abi::window::Pointer`.
    pub const SET_POINTER: i32 = 5;
    /// Lugar do ponteiro na tela.
    pub const SET_PLACE: i32 = 6;

    /// Valores em um evento.
    pub const EVENT: usize = 9;
    pub const CLOSE: i32 = 1;
    pub const AREA: i32 = 2;
    pub const SHOW: i32 = 3;
    pub const FOCUS: i32 = 4;
    /// Código, apertada, repetida, caractere e teclas de combinação.
    pub const KEY: i32 = 5;
    /// x, y, dx, dy, roda, botões e teclas de combinação.
    pub const MOUSE: i32 = 6;
    pub const LEAVE: i32 = 7;
    /// Mensagem e dois valores de 64 bits.
    pub const POSTED: i32 = 8;

    pub const MAX_TITLE: usize = 512;
    pub const MAX_LINE: usize = 2048;
    /// Onde gravar os quatro controles de jogo, com `PAD` números cada: se existe, fabricante e
    /// produto, botões e gatilhos, as duas alavancas, quantas vezes mudou e quando. Os botões e
    /// eixos são os do XInput.
    pub const PADS: u32 = 9;
    pub const PAD: usize = 8;
    /// Em uma espera por objetos: a fila de eventos desta thread.
    pub const EVENTS: u64 = 0xffff_ffff_ffff_ff00;
}

/// Tipos de objeto de `Call::OpenNamed`.
pub mod kind {
    pub const EVENT: u32 = 0;
    pub const MUTEX: u32 = 1;
    pub const SEMAPHORE: u32 = 2;
    pub const JOB: u32 = 3;
    pub const TIMER: u32 = 4;
    pub const SECTION: u32 = 5;
}

/// Operações de `Call::PipeControl`, com os números de `FSCTL_PIPE_*`.
pub mod pipe {
    pub const DISCONNECT: u32 = 0x11_0004;
    pub const LISTEN: u32 = 0x11_0008;
    pub const PEEK: u32 = 0x11_400c;
}

/// Bytes que um cano guarda.
pub const PIPE_CAPACITY: u32 = 64 * 1024;

/// Atributo de OBJECT_ATTRIBUTES: processos novos recebem o handle.
pub const OBJ_INHERIT: u32 = 2;

/// Versão do Windows informada aos programas.
pub const VERSION: (u32, u32, u16) = (10, 0, 19045);
