//! Arquivos abertos e canos, que passam de um processo a outro. As duas camadas usam os
//! mesmos, e por isso um programa Linux pode escrever para um de Windows e vice-versa.

use crate::Common;
use crate::net::SocketId;
use crate::section::Section;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};
use fs::FileId;

/// Valor dividido entre processos. O kernel não troca de tarefa durante `with`, então
/// encontrar o valor em uso é um erro de programação, não uma espera.
#[derive(Default)]
pub struct Locked<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: `busy` garante um acesso por vez.
unsafe impl<T: Send> Sync for Locked<T> {}

impl<T> Locked<T> {
    pub const fn new(value: T) -> Self {
        Self { busy: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }
    /// `f` não pode ceder a vez nem usar este mesmo valor.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        assert!(!self.busy.swap(true, Ordering::Acquire), "valor dividido usado dentro do próprio uso");
        // SAFETY: `busy` era falso e agora é nosso.
        let result = f(unsafe { &mut *self.value.get() });
        self.busy.store(false, Ordering::Release);
        result
    }
}

/// Bytes que um cano guarda antes de fazer quem escreve esperar.
pub const CAPACITY: usize = 64 * 1024;

struct Message {
    len: usize,
    /// Quem escreve já entregou tudo.
    complete: bool,
}

struct Flow {
    data: VecDeque<u8>,
    /// Limites das mensagens, em canos que os preservam.
    messages: Option<VecDeque<Message>>,
    reader: bool,
    writer: bool,
    changes: u64,
}

/// Um sentido de um cano: uma ponta escreve e a outra lê.
pub struct Channel(Locked<Flow>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peek {
    /// Bytes copiados. `more`: há mais desta mesma mensagem.
    Data { len: usize, more: bool },
    /// Nada ainda, mas pode chegar.
    Empty,
    /// Nada, e ninguém mais vai escrever.
    Closed,
}

impl Channel {
    pub fn new(messages: bool) -> Arc<Self> {
        let messages = messages.then(VecDeque::new);
        Arc::new(Self(Locked::new(Flow { data: VecDeque::new(), messages, reader: true, writer: true, changes: 0 })))
    }

    /// Copia o começo do que está na fila, sem retirar.
    pub fn peek(&self, buf: &mut [u8]) -> Peek {
        self.0.with(|f| {
            let (limit, complete) = match &f.messages {
                None if f.data.is_empty() => return if f.writer { Peek::Empty } else { Peek::Closed },
                None => (f.data.len(), true),
                Some(m) => match m.front() {
                    Some(m) if m.len > 0 || m.complete => (m.len, m.complete),
                    _ if f.writer => return Peek::Empty,
                    _ => return Peek::Closed,
                },
            };
            let len = limit.min(buf.len());
            let (a, b) = f.data.as_slices();
            let first = a.len().min(len);
            buf[..first].copy_from_slice(&a[..first]);
            buf[first..len].copy_from_slice(&b[..len - first]);
            Peek::Data { len, more: f.messages.is_some() && (len < limit || !complete) }
        })
    }

    /// Retira o que `peek` mostrou.
    pub fn consume(&self, len: usize) {
        self.0.with(|f| {
            f.changes += 1;
            f.data.drain(..len);
            if let Some(list) = &mut f.messages
                && let Some(m) = list.front_mut()
            {
                m.len -= len;
                if m.len == 0 && m.complete {
                    list.pop_front();
                }
            }
        });
    }

    /// Guarda o que couber e devolve quanto. `last`: `data` termina a mensagem. `None` se
    /// não há mais quem leia.
    pub fn write(&self, data: &[u8], first: bool, last: bool) -> Option<usize> {
        self.0.with(|f| {
            if !f.reader {
                return None;
            }
            let n = data.len().min(CAPACITY.saturating_sub(f.data.len()));
            f.changes += 1;
            f.data.extend(&data[..n]);
            if let Some(list) = &mut f.messages
                && (n > 0 || data.is_empty())
            {
                if first {
                    list.push_back(Message { len: 0, complete: false });
                }
                if let Some(m) = list.back_mut() {
                    m.len += n;
                    m.complete = last && n == data.len();
                }
            }
            Some(n)
        })
    }

    /// Aumenta a cada escrita, leitura ou fechamento.
    pub fn changes(&self) -> u64 {
        self.0.with(|f| f.changes)
    }

    pub fn room(&self) -> usize {
        self.0.with(|f| CAPACITY.saturating_sub(f.data.len()))
    }
    /// Total na fila e quanto falta da primeira mensagem.
    pub fn available(&self) -> (usize, usize) {
        self.0.with(|f| {
            let first = f.messages.as_ref().map_or(0, |m| m.front().map_or(0, |m| m.len));
            (f.data.len(), first)
        })
    }
    pub fn has_reader(&self) -> bool {
        self.0.with(|f| f.reader)
    }
    pub fn has_writer(&self) -> bool {
        self.0.with(|f| f.writer)
    }
    /// Quem lê foi embora: o que restava não serve a ninguém.
    pub fn close_reader(&self) {
        self.0.with(|f| {
            f.changes += 1;
            f.reader = false;
            f.data = VecDeque::new();
        });
    }
    pub fn close_writer(&self) {
        self.0.with(|f| {
            f.changes += 1;
            f.writer = false;
        });
    }
}

/// O que uma ponta de um cano lê e escreve.
#[derive(Clone, Default)]
pub struct Ends {
    pub input: Option<Arc<Channel>>,
    pub output: Option<Arc<Channel>>,
}

impl Ends {
    pub fn close(self) {
        if let Some(c) = self.input {
            c.close_reader();
        }
        if let Some(c) = self.output {
            c.close_writer();
        }
    }
    /// Par de pontas ligadas, com os dois sentidos.
    pub fn pair(messages: bool) -> [Self; 2] {
        let (a, b) = (Channel::new(messages), Channel::new(messages));
        [Self { input: Some(a.clone()), output: Some(b.clone()) }, Self { input: Some(b), output: Some(a) }]
    }
}

/// Um contador que se pode esperar. Só programas Linux o criam.
#[derive(Default)]
pub struct Counter {
    pub value: u64,
    /// Cada leitura tira só um.
    pub one_by_one: bool,
    /// Conta os vencimentos de um relógio em vez de `value`.
    pub timer: bool,
    /// O relógio é o de data e hora.
    pub real: bool,
    /// Próximo vencimento ainda não lido, em `uptime_ns`, e o intervalo entre eles.
    pub next: Option<u64>,
    pub every: u64,
    /// Aumenta a cada mudança.
    pub changes: u64,
}

pub struct Watch {
    pub fd: u32,
    /// Não mantém o arquivo aberto.
    pub open: Weak<Open>,
    pub wanted: u32,
    pub data: u64,
    /// Último acontecimento relatado.
    pub seen: Option<(u32, u64)>,
}

/// Um soquete de internet.
pub struct Socket {
    pub id: SocketId,
    /// TCP; senão, UDP.
    pub stream: bool,
    pub v6: bool,
    /// Prazo de uma leitura e de uma escrita, em nanossegundos. Zero espera para sempre.
    pub timeouts: Locked<[u64; 2]>,
}

impl Socket {
    pub fn new(id: SocketId, stream: bool, v6: bool) -> Self {
        Self { id, stream, v6, timeouts: Locked::default() }
    }
}

pub enum Kind {
    Console,
    Null,
    Zero,
    Random,
    File(FileId),
    Directory(FileId),
    /// `eventfd` ou `timerfd`.
    Counter(Locked<Counter>),
    /// `epoll`: os arquivos que ele acompanha.
    Watch(Locked<Vec<Watch>>),
    /// Um cano com nome pode trocar de par ao atender outro programa.
    Pipe(Locked<Ends>),
    Socket(Socket),
    /// Memória com jeito de arquivo.
    Memory(Arc<Section>),
}

/// Parte que muda de um arquivo aberto.
#[derive(Default)]
pub struct Position {
    pub offset: u64,
    /// Caminho interno, se veio do disco.
    pub path: String,
    /// Toda escrita vai para o fim.
    pub append: bool,
    /// Devolve "tente de novo" em vez de esperar.
    pub nonblocking: bool,
    /// Leitura que respeita os limites das mensagens (só canos do Windows).
    pub messages: bool,
    /// Apagar ao fechar.
    pub delete: bool,
    /// Filtro escolhido na primeira leitura da pasta.
    pub pattern: Option<String>,
    /// Operações que não terminam na hora continuam enquanto o programa segue (Windows).
    pub overlapped: bool,
    /// Porta de conclusão e chave (Windows).
    pub port: Option<(u32, u64)>,
    /// Não avisa a porta quando a operação termina na hora.
    pub quiet: bool,
}

/// Um arquivo aberto. Todos os descritores e handles copiados dele, inclusive os
/// herdados por outros processos, dividem a mesma posição.
///
/// Cada cópia termina em `close`; descartá-la de outro modo deixaria o arquivo aberto.
pub struct Open {
    pub kind: Kind,
    pub read: bool,
    pub write: bool,
    pub at: Locked<Position>,
}

impl Open {
    pub fn new(kind: Kind, read: bool, write: bool, at: Position) -> Arc<Self> {
        Arc::new(Self { kind, read, write, at: Locked::new(at) })
    }
    pub fn device(kind: Kind, read: bool, write: bool) -> Arc<Self> {
        Self::new(kind, read, write, Position::default())
    }
    /// Pontas de leitura e de escrita de um cano simples.
    pub fn pipe() -> [Arc<Self>; 2] {
        let c = Channel::new(false);
        let end = |ends: Ends, read| Self::device(Kind::Pipe(Locked::new(ends)), read, !read);
        [end(Ends { input: Some(c.clone()), output: None }, true), end(Ends { input: None, output: Some(c) }, false)]
    }
    pub fn is_console(&self) -> bool {
        matches!(self.kind, Kind::Console)
    }
    /// Pontas de um cano, se for um.
    pub fn ends(&self) -> Option<Ends> {
        match &self.kind {
            Kind::Pipe(e) => Some(e.with(|e| e.clone())),
            _ => None,
        }
    }
}

/// Desfaz uma cópia. A última fecha o arquivo de fato.
pub fn close(open: Arc<Open>, sys: &mut dyn Common) {
    let Some(open) = Arc::into_inner(open) else { return };
    match open.kind {
        Kind::File(id) | Kind::Directory(id) => {
            let at = open.at.with(core::mem::take);
            let files = sys.files();
            // Outro programa pode ter renomeado o arquivo e posto outro no lugar.
            let same = at.delete && files.info(id).is_ok_and(|a| files.stat(&at.path).is_ok_and(|b| a.id == b.id));
            if same {
                let _ = match open.kind {
                    Kind::File(_) => files.remove_file(&at.path, false),
                    _ => files.remove_dir(&at.path),
                };
            }
            files.close(id);
        }
        Kind::Pipe(ends) => {
            ends.with(core::mem::take).close();
            sys.notify();
        }
        Kind::Socket(s) => sys.net().close(s.id),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_flow_and_end() {
        let c = Channel::new(false);
        let mut b = [0; 8];
        assert_eq!(c.peek(&mut b), Peek::Empty);
        assert_eq!(c.write(b"abcdefghij", true, true), Some(10));
        assert_eq!(c.peek(&mut b), Peek::Data { len: 8, more: false });
        c.consume(8);
        assert_eq!(c.write(&[7; CAPACITY], true, true), Some(CAPACITY - 2));
        assert_eq!(c.room(), 0);
        assert_eq!(c.write(b"x", true, true), Some(0));
        c.close_writer();
        let mut all = vec![0; CAPACITY + 1];
        assert_eq!(c.peek(&mut all), Peek::Data { len: CAPACITY, more: false });
        assert_eq!(&all[..3], b"ij\x07");
        c.consume(CAPACITY);
        assert_eq!(c.peek(&mut b), Peek::Closed);
        c.close_reader();
        assert_eq!(c.write(b"x", true, true), None);
    }

    #[test]
    fn messages_keep_their_limits() {
        let c = Channel::new(true);
        let mut b = [0; 4];
        c.write(b"abcdef", true, true);
        c.write(b"", true, true);
        c.write(b"xy", true, false);
        assert_eq!(c.peek(&mut b), Peek::Data { len: 4, more: true });
        c.consume(4);
        assert_eq!(c.peek(&mut b), Peek::Data { len: 2, more: false });
        assert_eq!(c.available(), (4, 2));
        c.consume(2);
        assert_eq!(c.peek(&mut b), Peek::Data { len: 0, more: false });
        c.consume(0);
        // Ainda incompleta: entrega o que há e espera o resto.
        assert_eq!(c.peek(&mut b), Peek::Data { len: 2, more: true });
        c.consume(2);
        assert_eq!(c.peek(&mut b), Peek::Empty);
        c.write(b"z", false, true);
        assert_eq!(c.peek(&mut b), Peek::Data { len: 1, more: false });
        c.consume(1);
        assert_eq!(c.peek(&mut b), Peek::Empty);
    }
}
