//! Rede: o que a nossa `ws2_32.dll` pede ao kernel. Só `POLL` é do Windows, e alguns
//! programas o usam diretamente; o número, as marcas e o formato são os do Wine.

use crate::status::*;

/// Espera por vários soquetes: `Poll` seguido de `PollItem`.
pub const POLL: u32 = 0x1_2024;

/// Os demais são nossos. A entrada dos que movem dados é um `Request`.
pub const BIND: u32 = 0x1_2f00;
pub const LISTEN: u32 = 0x1_2f04;
/// Devolve o handle novo, ou usa o soquete de `Request::socket`.
pub const ACCEPT: u32 = 0x1_2f08;
pub const CONNECT: u32 = 0x1_2f0c;
pub const SEND: u32 = 0x1_2f10;
pub const RECEIVE: u32 = 0x1_2f14;
/// Entrada: o que encerrar, como em `shutdown`.
pub const SHUTDOWN: u32 = 0x1_2f18;
/// Entrada: 0 para o endereço local, 1 para o do outro lado.
pub const NAME: u32 = 0x1_2f1c;
/// Entrada: opção e valor, de 32 bits cada.
pub const SET: u32 = 0x1_2f20;
/// Entrada: opção. Saída: valor de 32 bits.
pub const GET: u32 = 0x1_2f24;
/// Entrada: handle do evento, ou zero, e quais acontecimentos, em 64 bits cada.
pub const WATCH: u32 = 0x1_2f28;
/// Entrada: evento a apagar, ou zero. Saída: quais acontecimentos e dez NTSTATUS.
pub const EVENTS: u32 = 0x1_2f2c;
/// Entrada: 1 para IPv6 ou 0, em um byte, e o nome. Saída: 16 bytes por endereço.
pub const RESOLVE: u32 = 0x1_2f30;

/// Opções de `SET` e `GET`.
pub mod option {
    pub const NONBLOCKING: u32 = 0;
    pub const REUSE: u32 = 1;
    pub const BROADCAST: u32 = 2;
    pub const KEEP_ALIVE: u32 = 3;
    pub const NO_DELAY: u32 = 4;
    pub const ONLY_V6: u32 = 5;
    /// Prazos, em milissegundos.
    pub const RECEIVE_TIME: u32 = 6;
    pub const SEND_TIME: u32 = 7;
    // Só leitura.
    /// NTSTATUS, que passa a valer como contado.
    pub const ERROR: u32 = 8;
    pub const STREAM: u32 = 9;
    pub const V6: u32 = 10;
    pub const LISTENING: u32 = 11;
    pub const WAITING: u32 = 12;
    pub const CONNECTED: u32 = 13;
}

/// Pedido de `ACCEPT`, `CONNECT`, `SEND` e `RECEIVE`. Campos sem uso são zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Request {
    /// `WSABUF`: tamanho de 32 bits e, oito bytes depois, o endereço.
    pub buffers: u64,
    pub count: u32,
    pub flags: u32,
    /// Endereço do outro lado. Em `RECEIVE` e `ACCEPT`, onde escrevê-lo, e `name_len` é onde
    /// está e fica o tamanho dele.
    pub name: u64,
    pub name_len: u64,
    /// Onde escrever as marcas da mensagem recebida.
    pub flags_out: u64,
    /// Em `ACCEPT`: soquete que recebe a conexão, onde escrever o endereço local dela e, no
    /// lugar de `name_len`, espaço para o outro.
    pub socket: u64,
    pub local: u64,
}
impl Request {
    pub const SIZE: usize = size_of::<Self>();
}

/// Marcas de `Request::flags`. As três primeiras são as de `recv`.
pub const PEEK: u32 = 2;
pub const WAIT_ALL: u32 = 8;
pub const PARTIAL: u32 = 0x8000;
/// Se não terminar na hora, continua depois que a chamada volta.
pub const LATER: u32 = 1 << 31;

/// `AFD_POLL_INFO`: prazo, como o de `NtWaitForSingleObject`, quantidade e exclusividade.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Poll {
    pub time: i64,
    pub count: u32,
    pub exclusive: u32,
}
/// `AFD_POLL_HANDLE_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PollItem {
    pub socket: u64,
    pub events: u32,
    pub status: u32,
}
pub mod poll {
    pub const RECEIVE: u32 = 1;
    pub const SEND: u32 = 4;
    /// O outro lado não vai mais enviar.
    pub const DISCONNECT: u32 = 8;
    pub const ABORT: u32 = 0x10;
    /// O próprio programa fechou o soquete.
    pub const CLOSED: u32 = 0x20;
    pub const CONNECT: u32 = 0x40;
    pub const ACCEPT: u32 = 0x80;
    pub const CONNECT_FAIL: u32 = 0x100;
}

/// Acontecimentos de `WSAEventSelect`.
pub mod event {
    pub const READ: u32 = 1;
    pub const WRITE: u32 = 2;
    pub const ACCEPT: u32 = 8;
    pub const CONNECT: u32 = 0x10;
    pub const CLOSE: u32 = 0x20;
}

/// Cada NTSTATUS da rede, com o código correspondente da `ws2_32` e o da `kernel32`.
pub const ERRORS: [(u32, u32, u32); 28] = [
    (DEVICE_NOT_READY, 10035, 21),
    (ADDRESS_ALREADY_ASSOCIATED, 10037, 1227),
    (CONNECTION_ACTIVE, 10056, 1230),
    (CONNECTION_INVALID, 10057, 1229),
    (CONNECTION_REFUSED, 10061, 1225),
    (CONNECTION_RESET, 10054, 64),
    (IO_TIMEOUT, 10060, 121),
    (NETWORK_UNREACHABLE, 10051, 1231),
    (ACCESS_DENIED, 10013, 5),
    (ADDRESS_ALREADY_EXISTS, 10048, 1227),
    (INVALID_ADDRESS_COMPONENT, 10049, 1214),
    (INVALID_ADDRESS, 10047, 487),
    (INVALID_PARAMETER, 10022, 87),
    (NOT_SUPPORTED, 10045, 50),
    (PIPE_DISCONNECTED, 10058, 233),
    (INVALID_BUFFER_SIZE, 10040, 1784),
    (BUFFER_OVERFLOW, 10040, 234),
    (ADDRESS_NOT_ASSOCIATED, 10039, 1228),
    (INSUFFICIENT_RESOURCES, 10055, 1450),
    (NO_MEMORY, 10055, 8),
    (NOT_FOUND, 11001, 1168),
    (ACCESS_VIOLATION, 10014, 998),
    (INVALID_HANDLE, 10038, 6),
    (OBJECT_TYPE_MISMATCH, 10038, 6),
    (INVALID_DEVICE_REQUEST, 10038, 1),
    (TOO_MANY_OPENED_FILES, 10024, 4),
    (LOCAL_DISCONNECT, 10053, 1236),
    (CANCELLED, 995, 995),
];
