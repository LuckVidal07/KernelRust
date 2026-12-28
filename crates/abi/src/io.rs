//! Arquivos abertos e canos, que passam de um processo a outro. As duas camadas usam os
//! mesmos, e por isso um programa Linux pode escrever para um de Windows e vice-versa.

use crate::Common;
use crate::local::{Label, Local};
use crate::net::SocketId;
use crate::section::Section;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
/// O mesmo em um soquete local, como no Linux.
pub const LOCAL_CAPACITY: usize = 212_992;
/// Mensagens, mesmo vazias, que cabem na fila.
const MAX_MESSAGES: usize = 1024;

struct Message {
    len: usize,
    /// Quem escreve já entregou tudo.
    complete: bool,
    extras: Extras,
}

/// O que acompanha os dados em um soquete local.
#[derive(Clone, Default)]
pub struct Extras {
    /// Arquivos abertos que passam a quem ler.
    pub files: Vec<Arc<Open>>,
    /// Processo, usuário e grupo de quem enviou.
    pub sender: [u32; 3],
    /// Nome do soquete que enviou, que pode mudar até a leitura.
    pub from: Option<Label>,
    /// Conta os arquivos que ainda não chegaram.
    pub flight: Option<Arc<Flight>>,
}

/// Arquivos de uma mensagem que está na fila, descontados quando ela sai.
pub struct Flight {
    pub total: Arc<AtomicUsize>,
    pub count: usize,
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.total.fetch_sub(self.count, Ordering::Relaxed);
    }
}

/// Extras de um trecho de um fluxo, em posições contadas desde o começo dele.
struct Mark {
    start: u64,
    end: u64,
    extras: Extras,
}

struct Flow {
    data: VecDeque<u8>,
    limit: usize,
    /// Limites das mensagens, em canos que os preservam.
    messages: Option<VecDeque<Message>>,
    /// Extras, nos canos sem mensagens.
    marks: VecDeque<Mark>,
    /// Bytes já retirados desde o começo.
    taken: u64,
    reader: bool,
    writer: bool,
    /// O outro lado fechou sem ler o que recebeu, e ninguém foi avisado ainda.
    reset: bool,
    changes: u64,
}

impl Flow {
    fn room(&self) -> usize {
        let count = self.messages.as_ref().map_or(self.marks.len(), VecDeque::len);
        if count >= MAX_MESSAGES { 0 } else { self.limit.saturating_sub(self.data.len()) }
    }
    fn copy(&self, from: usize, out: &mut [u8]) {
        let (a, b) = self.data.as_slices();
        let first = a.len().saturating_sub(from).min(out.len());
        let (x, y) = out.split_at_mut(first);
        x.copy_from_slice(&a[from.min(a.len())..][..first]);
        let start = from.saturating_sub(a.len());
        y.copy_from_slice(&b[start..][..y.len()]);
    }
    fn take_files(&mut self) -> Vec<Arc<Open>> {
        let mut files = Vec::new();
        for m in self.messages.iter_mut().flatten() {
            files.append(&mut m.extras.files);
            m.extras.flight = None;
        }
        for m in &mut self.marks {
            files.append(&mut m.extras.files);
            m.extras.flight = None;
        }
        if !self.reader {
            self.marks.clear();
            if let Some(list) = &mut self.messages {
                list.clear();
            }
        }
        files
    }
    fn drain(&mut self, len: usize) {
        self.changes += 1;
        self.data.drain(..len);
        self.taken += len as u64;
    }
}

/// O que `Channel::receive` encontrou.
pub enum Received {
    Data {
        data: Vec<u8>,
        /// Tamanho da mensagem inteira; em um fluxo, o dos dados.
        full: usize,
        extras: Extras,
        /// Uma leitura maior não pode juntar o que vem depois.
        last: bool,
    },
    Empty,
    Closed,
    /// O outro lado fechou sem ler tudo. Só é dito uma vez.
    Reset,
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
        Self::with_limit(messages, CAPACITY)
    }
    pub fn with_limit(messages: bool, limit: usize) -> Arc<Self> {
        Arc::new(Self(Locked::new(Flow {
            data: VecDeque::new(),
            limit,
            messages: messages.then(VecDeque::new),
            marks: VecDeque::new(),
            taken: 0,
            reader: true,
            writer: true,
            reset: false,
            changes: 0,
        })))
    }

    /// Copia o começo do que está na fila, sem retirar.
    pub fn peek(&self, buf: &mut [u8]) -> Peek {
        self.0.with(|f| {
            let (limit, complete) = match &f.messages {
                None if f.data.is_empty() => return if f.writer && f.reader { Peek::Empty } else { Peek::Closed },
                None => (f.data.len(), true),
                Some(m) => match m.front() {
                    Some(m) if m.len > 0 || m.complete => (m.len, m.complete),
                    _ if f.writer && f.reader => return Peek::Empty,
                    _ => return Peek::Closed,
                },
            };
            let len = limit.min(buf.len());
            f.copy(0, &mut buf[..len]);
            Peek::Data { len, more: f.messages.is_some() && (len < limit || !complete) }
        })
    }

    /// Retira o que `peek` mostrou. Quem chama precisa fechar os arquivos que vinham junto.
    #[must_use]
    pub fn consume(&self, len: usize) -> Vec<Arc<Open>> {
        self.0.with(|f| {
            f.drain(len);
            let mut files = Vec::new();
            if let Some(list) = &mut f.messages
                && let Some(m) = list.front_mut()
            {
                m.len -= len;
                if m.len == 0 && m.complete {
                    files = list.pop_front().map(|m| m.extras.files).unwrap_or_default();
                }
            }
            while let Some(m) = f.marks.pop_front_if(|m| m.end <= f.taken) {
                files.extend(m.extras.files);
            }
            files
        })
    }

    /// Lê até `len` bytes com o que os acompanha: uma mensagem ou, em um fluxo, até onde os
    /// extras permitem juntar. `keep` deixa tudo na fila. Com `by_sender`, dados de quem não
    /// enviou os primeiros ficam para depois.
    pub fn receive(&self, len: usize, skip: usize, keep: bool, by_sender: bool) -> Received {
        self.0.with(|f| {
            if let Some(list) = &mut f.messages
                && let Some(m) = list.front()
            {
                let mut data = alloc::vec![0; m.len.min(len)];
                let full = m.len;
                if keep {
                    let extras = m.extras.clone();
                    f.copy(0, &mut data);
                    return Received::Data { data, full, extras, last: true };
                }
                let extras = list.pop_front().map(|m| m.extras).unwrap_or_default();
                f.copy(0, &mut data);
                f.drain(full);
                return Received::Data { data, full, extras, last: true };
            }
            if f.data.len() <= skip {
                return match () {
                    _ if core::mem::take(&mut f.reset) => Received::Reset,
                    _ if f.writer && f.reader => Received::Empty,
                    _ => Received::Closed,
                };
            }
            let start = f.taken + skip as u64;
            let mut end = start + (f.data.len() - skip).min(len) as u64;
            let mut extras = Extras::default();
            let mut last = false;
            let mut sender = None;
            for m in f.marks.iter_mut().filter(|m| m.end > start) {
                if m.start >= end {
                    break;
                }
                if by_sender && sender.is_some_and(|s| s != m.extras.sender) {
                    (end, last) = (m.start, true);
                    break;
                }
                if sender.is_none() {
                    sender = Some(m.extras.sender);
                    (extras.sender, extras.from) = (m.extras.sender, m.extras.from.clone());
                }
                if !m.extras.files.is_empty() {
                    (extras.files, extras.flight) = if keep {
                        (m.extras.files.clone(), m.extras.flight.clone())
                    } else {
                        (core::mem::take(&mut m.extras.files), m.extras.flight.take())
                    };
                    (end, last) = (end.min(m.end), true);
                    break;
                }
            }
            let mut data = alloc::vec![0; (end - start) as usize];
            f.copy(skip, &mut data);
            if !keep {
                f.drain(data.len());
                while f.marks.pop_front_if(|m| m.end <= f.taken).is_some() {}
            }
            Received::Data { full: data.len(), data, extras, last }
        })
    }

    /// Guarda o que couber de um fluxo, ou uma mensagem inteira, com o que a acompanha.
    /// Devolve quanto guardou; `None` se não há mais quem leia. `extras` só é levado se algo
    /// for guardado.
    pub fn send(&self, data: &[u8], extras: &mut Extras) -> Option<usize> {
        self.0.with(|f| {
            if !f.reader || !f.writer {
                return None;
            }
            let whole = f.messages.is_some();
            let n = data.len().min(f.room());
            // Uma mensagem vazia também precisa de lugar.
            if n == 0 && (!data.is_empty() || !whole || f.room() == 0) || whole && n < data.len() {
                return Some(0);
            }
            f.changes += 1;
            let start = f.taken + f.data.len() as u64;
            f.data.extend(&data[..n]);
            let extras = core::mem::take(extras);
            if let Some(list) = &mut f.messages {
                list.push_back(Message { len: n, complete: true, extras });
                return Some(n);
            }
            let end = start + n as u64;
            match f.marks.back_mut() {
                Some(m) if extras.files.is_empty() && m.extras.files.is_empty() && m.extras.sender == extras.sender => {
                    m.end = end;
                }
                _ => f.marks.push_back(Mark { start, end, extras }),
            }
            Some(n)
        })
    }

    /// Guarda o que couber e devolve quanto. `last`: `data` termina a mensagem. `None` se
    /// não há mais quem leia.
    pub fn write(&self, data: &[u8], first: bool, last: bool) -> Option<usize> {
        self.0.with(|f| {
            if !f.reader {
                return None;
            }
            let n = data.len().min(f.room());
            f.changes += 1;
            f.data.extend(&data[..n]);
            if let Some(list) = &mut f.messages
                && (n > 0 || data.is_empty() && (!first || list.len() < MAX_MESSAGES))
            {
                if first {
                    list.push_back(Message { len: 0, complete: false, extras: Extras::default() });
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

    /// Há alguma mensagem, mesmo vazia.
    pub fn has_message(&self) -> bool {
        self.0.with(|f| f.messages.as_ref().is_some_and(|m| !m.is_empty()))
    }
    /// Não cabe mais nenhuma mensagem, nem vazia.
    pub fn is_crowded(&self) -> bool {
        self.0.with(|f| f.messages.as_ref().is_some_and(|m| m.len() >= MAX_MESSAGES))
    }
    pub fn room(&self) -> usize {
        self.0.with(|f| f.room())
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
    /// Quem lê foi embora: o que restava não serve a ninguém. Quem chama precisa fechar os
    /// arquivos que estavam na fila.
    #[must_use]
    pub fn close_reader(&self) -> Vec<Arc<Open>> {
        self.0.with(|f| {
            f.changes += 1;
            f.reader = false;
            f.taken += f.data.len() as u64;
            f.data = VecDeque::new();
            f.take_files()
        })
    }
    /// Joga fora o que está na fila. Quem chama precisa fechar os arquivos.
    #[must_use]
    pub fn clear(&self) -> Vec<Arc<Open>> {
        self.0.with(|f| {
            let files = f.take_files();
            f.drain(f.data.len());
            f.marks.clear();
            if let Some(list) = &mut f.messages {
                list.clear();
            }
            files
        })
    }
    /// Tira da fila só os arquivos.
    #[must_use]
    pub fn take_files(&self) -> Vec<Arc<Open>> {
        self.0.with(Flow::take_files)
    }
    /// Nada mais entra, mas o que já chegou ainda pode ser lido.
    pub fn refuse(&self) {
        self.0.with(|f| {
            f.changes += 1;
            f.reader = false;
        });
    }
    /// Quem escrevia fechou sem ler o que tinha recebido.
    pub fn reset(&self) {
        self.0.with(|f| {
            f.changes += 1;
            f.reset = true;
        });
    }
    pub fn is_reset(&self) -> bool {
        self.0.with(|f| f.reset)
    }
    pub fn take_reset(&self) -> bool {
        self.0.with(|f| core::mem::take(&mut f.reset))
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
    /// Quem chama precisa fechar os arquivos que estavam na fila.
    #[must_use]
    pub fn close(self) -> Vec<Arc<Open>> {
        let files = self.input.map(|c| c.close_reader()).unwrap_or_default();
        if let Some(c) = self.output {
            c.close_writer();
        }
        files
    }
    /// Par de pontas ligadas, com os dois sentidos.
    pub fn pair(messages: bool, limit: usize) -> [Self; 2] {
        let (a, b) = (Channel::with_limit(messages, limit), Channel::with_limit(messages, limit));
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
    /// Soquete entre programas da mesma máquina.
    Local(Arc<Local>),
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
    /// Pontas de um cano ou de um soquete local, se for um.
    pub fn ends(&self) -> Option<Ends> {
        match &self.kind {
            Kind::Pipe(e) => Some(e.with(|e| e.clone())),
            Kind::Local(l) => Some(l.state.with(|s| s.ends.clone())),
            _ => None,
        }
    }
}

/// Desfaz uma cópia. A última fecha o arquivo de fato.
pub fn close(open: Arc<Open>, sys: &mut dyn Common) {
    // Um soquete fechado pode guardar outros na fila, em qualquer profundidade.
    let mut list = alloc::vec![open];
    while let Some(open) = list.pop() {
        if let Some(open) = Arc::into_inner(open) {
            close_last(open, &mut list, sys);
        }
    }
}

fn close_last(open: Open, more: &mut Vec<Arc<Open>>, sys: &mut dyn Common) {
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
            more.extend(ends.with(core::mem::take).close());
            sys.notify();
        }
        Kind::Local(l) => {
            l.close(more);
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
        drop(c.consume(8));
        assert_eq!(c.write(&[7; CAPACITY], true, true), Some(CAPACITY - 2));
        assert_eq!(c.room(), 0);
        assert_eq!(c.write(b"x", true, true), Some(0));
        c.close_writer();
        let mut all = vec![0; CAPACITY + 1];
        assert_eq!(c.peek(&mut all), Peek::Data { len: CAPACITY, more: false });
        assert_eq!(&all[..3], b"ij\x07");
        drop(c.consume(CAPACITY));
        assert_eq!(c.peek(&mut b), Peek::Closed);
        drop(c.close_reader());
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
        drop(c.consume(4));
        assert_eq!(c.peek(&mut b), Peek::Data { len: 2, more: false });
        assert_eq!(c.available(), (4, 2));
        drop(c.consume(2));
        assert_eq!(c.peek(&mut b), Peek::Data { len: 0, more: false });
        drop(c.consume(0));
        // Ainda incompleta: entrega o que há e espera o resto.
        assert_eq!(c.peek(&mut b), Peek::Data { len: 2, more: true });
        drop(c.consume(2));
        assert_eq!(c.peek(&mut b), Peek::Empty);
        c.write(b"z", false, true);
        assert_eq!(c.peek(&mut b), Peek::Data { len: 1, more: false });
        drop(c.consume(1));
        assert_eq!(c.peek(&mut b), Peek::Empty);
    }

    fn with_files(sender: u32, files: usize) -> Extras {
        let [end, _] = Open::pipe();
        Extras { files: vec![end; files], sender: [sender; 3], ..Extras::default() }
    }
    fn took(r: Received) -> (Vec<u8>, usize, usize) {
        let Received::Data { data, full, extras, .. } = r else { panic!("sem dados") };
        (data, full, extras.files.len())
    }

    #[test]
    fn files_travel_with_their_bytes() {
        let c = Channel::with_limit(false, LOCAL_CAPACITY);
        assert_eq!(c.send(b"abc", &mut with_files(1, 0)), Some(3));
        assert_eq!(c.send(b"def", &mut with_files(1, 2)), Some(3));
        assert_eq!(c.send(b"ghi", &mut with_files(1, 1)), Some(3));
        // Espiar não tira nada, e a leitura não passa do trecho que trouxe arquivos.
        assert_eq!(took(c.receive(9, 0, true, false)), (b"abcdef".to_vec(), 6, 2));
        assert_eq!(took(c.receive(4, 0, false, false)), (b"abcd".to_vec(), 4, 2));
        assert_eq!(took(c.receive(1, 0, false, false)), (b"e".to_vec(), 1, 0));
        assert_eq!(took(c.receive(9, 0, false, false)), (b"fghi".to_vec(), 4, 1));
        assert!(matches!(c.receive(9, 0, false, false), Received::Empty));
    }

    #[test]
    fn senders_are_kept_apart() {
        let c = Channel::with_limit(false, LOCAL_CAPACITY);
        c.send(b"ab", &mut with_files(1, 0));
        c.send(b"cd", &mut with_files(2, 0));
        assert_eq!(took(c.receive(9, 0, true, false)).0, b"abcd");
        assert_eq!(took(c.receive(9, 0, false, true)).0, b"ab");
        assert_eq!(took(c.receive(9, 0, false, true)).0, b"cd");
    }

    #[test]
    fn messages_are_whole_and_files_are_returned() {
        let c = Channel::with_limit(true, 10);
        assert_eq!(c.send(b"abcdef", &mut with_files(1, 1)), Some(6));
        // O que não cabe inteiro não entra, e os arquivos ficam com quem envia.
        let mut kept = with_files(1, 1);
        assert_eq!((c.send(b"ghijk", &mut kept), kept.files.len()), (Some(0), 1));
        assert_eq!(took(c.receive(2, 0, false, false)), (b"ab".to_vec(), 6, 1));
        assert_eq!(c.send(b"", &mut with_files(1, 3)), Some(0));
        assert_eq!((c.available().0, c.has_message()), (0, true));
        assert_eq!((c.clear().len(), c.has_message()), (3, false));
        c.reset();
        assert!(matches!(c.receive(1, 0, false, false), Received::Reset));
        assert!(matches!(c.receive(1, 0, false, false), Received::Empty | Received::Closed));
        assert_eq!(c.close_reader().len(), 0);
        assert_eq!(c.send(b"x", &mut with_files(1, 0)), None);
    }
}
