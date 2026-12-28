//! Soquetes entre programas da mesma máquina (`AF_UNIX`). Aqui ficam o estado e as filas; as
//! chamadas e os nomes são da camada Linux.

use crate::io::{Channel, Ends, LOCAL_CAPACITY, Locked, Open};
use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Bytes em sequência, sem limites entre as escritas.
    Stream,
    /// Uma ligação que preserva cada mensagem.
    Packets,
    /// Mensagens soltas, sem ligação.
    Datagrams,
}

/// O nome como os programas o veem: um caminho, ou bytes que começam com zero.
pub type Name = Arc<[u8]>;
/// O nome atual de um soquete, visto também por quem recebeu algo dele.
pub type Label = Arc<Locked<Option<Name>>>;

/// Ligações que ninguém aceitou ainda.
pub struct Backlog {
    pub limit: usize,
    pub queue: VecDeque<Arc<Local>>,
}

#[derive(Default)]
pub struct State {
    /// Em soquetes de mensagens soltas, só a entrada existe, e está sempre lá.
    pub ends: Ends,
    pub name: Label,
    pub peer_name: Option<Label>,
    /// Processo, usuário e grupo do outro lado quando a ligação foi feita.
    pub peer: Option<[u32; 3]>,
    /// Destino das mensagens soltas sem endereço.
    pub target: Option<Weak<Local>>,
    pub backlog: Option<Backlog>,
    /// Quem atende, desde o `listen`.
    pub owner: [u32; 3],
    /// Mostra quem enviou cada mensagem.
    pub credentials: bool,
    /// `shutdown` antes da ligação: leitura e escrita.
    pub shut: [bool; 2],
    /// Já se ligou alguma vez a outro.
    pub connected: bool,
    pub changes: u64,
}

pub struct Local {
    pub style: Style,
    pub sandbox: u32,
    pub state: Locked<State>,
    /// Prazo de uma leitura e de uma escrita, em nanossegundos. Zero espera para sempre.
    pub timeouts: Locked<[u64; 2]>,
}

impl Local {
    pub fn new(style: Style, sandbox: u32) -> Arc<Self> {
        let inbox = || Channel::with_limit(true, LOCAL_CAPACITY);
        let ends = Ends { input: (style == Style::Datagrams).then(inbox), output: None };
        let state = Locked::new(State { ends, ..State::default() });
        Arc::new(Self { style, sandbox, state, timeouts: Locked::default() })
    }

    /// Liga dois soquetes entre si.
    pub fn join(a: &Arc<Self>, b: &Arc<Self>) {
        if a.style == Style::Datagrams {
            for (x, y) in [(a, b), (b, a)] {
                let name = y.state.with(|s| s.name.clone());
                x.state.with(|s| (s.target, s.peer_name, s.connected) = (Some(Arc::downgrade(y)), Some(name), true));
            }
            return;
        }
        for (x, ends) in [a, b].into_iter().zip(Ends::pair(a.style == Style::Packets, LOCAL_CAPACITY)) {
            x.state.with(|s| (s.ends, s.connected) = (ends, true));
            // O outro lado não fica sabendo de um fim de escrita anterior à ligação.
            let reads = x.state.with(|s| !s.shut[0]);
            x.shutdown(!reads, false);
        }
        let [n, m] = [a, b].map(|x| x.state.with(|s| s.name.clone()));
        a.state.with(|s| s.peer_name = Some(m));
        b.state.with(|s| s.peer_name = Some(n));
    }

    /// Para de ler, de escrever ou os dois.
    pub fn shutdown(&self, read: bool, write: bool) {
        self.state.with(|s| {
            s.shut = [s.shut[0] || read, s.shut[1] || write];
            s.changes += 1;
            if read && let Some(c) = &s.ends.input {
                c.refuse();
            }
            if write && let Some(c) = &s.ends.output {
                c.close_writer();
            }
        });
    }

    pub fn is_listening(&self) -> bool {
        self.state.with(|s| s.backlog.is_some())
    }

    /// Desfaz o soquete. Os arquivos que estavam na fila vão para `files`, para serem fechados.
    pub fn close(&self, files: &mut Vec<Arc<Open>>) {
        let old = self.state.with(core::mem::take);
        // Quem ainda não foi atendido vê a ligação cair.
        let waiting = old.backlog.into_iter().flat_map(|b| b.queue);
        for embryo in waiting {
            let ends = embryo.state.with(core::mem::take).ends;
            Self::hang_up(ends, true, files);
        }
        Self::hang_up(old.ends, false, files);
    }

    fn hang_up(ends: Ends, abrupt: bool, files: &mut Vec<Arc<Open>>) {
        let unread = ends.input.as_ref().is_some_and(|c| c.available().0 > 0 || c.has_message());
        if let Some(c) = &ends.output
            && (abrupt || unread)
        {
            c.reset();
        }
        files.extend(ends.close());
    }
}
