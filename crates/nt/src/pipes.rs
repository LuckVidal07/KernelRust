//! Canos simples e com nome.

use crate::files::Target;
use crate::handles::Item;
use crate::io::Action;
use crate::syscall::{Args, NtProcess, Res, code, finish_io};
use abi::io::{Channel, Ends, Kind, Locked, Open, Peek, Position, close};
use abi::{Outcome, Services};
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use ntabi::{info, pipe, status};

const UNLIMITED: u32 = 255;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    /// Um programa já pode se ligar, mesmo antes de `ConnectNamedPipe`.
    Free,
    Connected,
    Disconnected,
}

struct Instance {
    server: Weak<Open>,
    client: Weak<Open>,
    stage: Stage,
    server_pid: u32,
    client_pid: u32,
}

/// Um nome de cano e as pontas que o servidor criou para ele.
pub struct Named {
    instances: Vec<Instance>,
    max: u32,
    messages: bool,
    /// Sentidos: 1 = do cliente para o servidor, 2 = o contrário.
    directions: u32,
}

fn is(weak: &Weak<Open>, open: &Arc<Open>) -> bool {
    core::ptr::eq(weak.as_ptr(), Arc::as_ptr(open))
}

impl NtProcess {
    /// Nome do cano a que uma ponta de servidor pertence.
    pub fn pipe_name(&self, open: &Arc<Open>) -> Option<String> {
        self.world.with(|w| {
            let mine = |n: &Named| n.instances.iter().any(|i| is(&i.server, open));
            w.pipes.iter().find(|(_, n)| mine(n)).map(|(name, _)| name.clone())
        })
    }

    /// Aplica `f` à instância a que uma ponta pertence. `None` em canos simples.
    fn instance<R>(&self, open: &Arc<Open>, f: impl FnOnce(&mut Instance, &About) -> R) -> Option<R> {
        self.world.with(|w| {
            for n in w.pipes.values_mut() {
                let about = About {
                    max: n.max,
                    messages: n.messages,
                    directions: n.directions,
                    count: n.instances.len() as u32,
                };
                if let Some(i) = n.instances.iter_mut().find(|i| is(&i.server, open) || is(&i.client, open)) {
                    return Some(f(i, &about));
                }
            }
            None
        })
    }

    /// `CreatePipe`: (leitura, escrita, herança).
    pub fn create_pipe(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        for at in [a.0.r10, a.0.rdx] {
            sys.memory().write(at, &[0; 8]).map_err(code)?;
        }
        self.table.with(|t| t.room())?;
        for (open, at) in Open::pipe().into_iter().zip([a.0.r10, a.0.rdx]) {
            let h = self.table.with(|t| t.insert(Item::File(open), a.0.r8 != 0));
            sys.memory().write(at, &h.to_le_bytes()).map_err(code)?;
        }
        Ok(())
    }

    /// `CreateNamedPipe`: (saída, atributos, modo de abertura, modo do cano, instâncias), com
    /// as opções da função do Windows.
    pub fn create_named_pipe(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        const FIRST: u32 = 0x8_0000;
        const OVERLAPPED: u32 = 0x4000_0000;
        const NO_WAIT: u32 = 1;
        const READ_MESSAGES: u32 = 2;
        const MESSAGES: u32 = 4;
        let (mode, kind, max) = (a.0.r8 as u32, a.0.r9 as u32, a.stack(0, sys)? as u32);
        let (directions, messages) = (mode & 3, kind & MESSAGES != 0);
        if directions == 0 || max == 0 || max > UNLIMITED || kind & READ_MESSAGES != 0 && !messages {
            return Err(status::INVALID_PARAMETER);
        }
        sys.memory().write(a.0.r10, &[0; 8]).map_err(code)?;
        self.table.with(|t| t.room())?;
        let (_, inherit) = self.object_name(a.0.rdx, sys)?;
        let Target::Pipe(name) = self.target(a.0.rdx, sys)? else { return Err(status::OBJECT_NAME_INVALID) };
        let at = Position {
            overlapped: mode & OVERLAPPED != 0,
            messages: kind & READ_MESSAGES != 0,
            nonblocking: kind & NO_WAIT != 0,
            ..Position::default()
        };
        let pipe = Kind::Pipe(Locked::new(Ends::default()));
        let open = Open::new(pipe, directions & 1 != 0, directions & 2 != 0, at);
        self.world.with(|w| {
            // Um cano sem nome recebe um que nenhum programa consegue pedir.
            let name = if name.is_empty() {
                w.unnamed += 1;
                alloc::format!("\0{}", w.unnamed)
            } else {
                name
            };
            w.pipes.values_mut().for_each(|n| n.instances.retain(|i| i.server.strong_count() > 0));
            w.pipes.retain(|_, n| !n.instances.is_empty());
            let existed = w.pipes.contains_key(&name);
            let n = w.pipes.entry(name).or_insert(Named { instances: Vec::new(), max, messages, directions });
            if existed && (mode & FIRST != 0 || n.messages != messages || n.directions != directions) {
                return Err(status::ACCESS_DENIED);
            }
            if n.max != UNLIMITED && n.instances.len() as u32 >= n.max {
                return Err(status::INSTANCE_NOT_AVAILABLE);
            }
            n.instances.push(Instance {
                server: Arc::downgrade(&open),
                client: Weak::new(),
                stage: Stage::Free,
                server_pid: sys.pid(),
                client_pid: 0,
            });
            Ok(())
        })?;
        sys.notify(); // alguém pode esperar por uma ponta livre
        let h = self.table.with(|t| t.insert(Item::File(open), inherit));
        sys.memory().write(a.0.r10, &h.to_le_bytes()).map_err(code)
    }

    /// Liga um programa a uma ponta livre: `CreateFile` com o nome de um cano.
    pub fn connect(
        &mut self,
        name: &str,
        read: bool,
        write: bool,
        at: Position,
        sys: &mut dyn Services,
    ) -> Result<Arc<Open>, u32> {
        let pid = sys.pid();
        let open = self.world.with(|w| {
            let n = w.pipes.get_mut(name).ok_or(status::OBJECT_NAME_NOT_FOUND)?;
            n.instances.retain(|i| i.server.strong_count() > 0);
            if n.instances.is_empty() {
                return Err(status::OBJECT_NAME_NOT_FOUND);
            }
            if write && n.directions & 1 == 0 || read && n.directions & 2 == 0 {
                return Err(status::ACCESS_DENIED);
            }
            let free = n.instances.iter_mut().find(|i| i.stage == Stage::Free);
            let i = free.ok_or(status::PIPE_NOT_AVAILABLE)?;
            let [to_server, to_client] = [1, 2].map(|d| (n.directions & d != 0).then(|| Channel::new(n.messages)));
            let server = i.server.upgrade().ok_or(status::OBJECT_NAME_NOT_FOUND)?;
            if let Kind::Pipe(e) = &server.kind {
                e.with(|e| *e = Ends { input: to_server.clone(), output: to_client.clone() });
            }
            let ends = Ends { input: to_client, output: to_server };
            let open = Open::new(Kind::Pipe(Locked::new(ends)), read, write, at);
            (i.stage, i.client, i.client_pid) = (Stage::Connected, Arc::downgrade(&open), pid);
            // O original está na tabela do servidor.
            drop(server);
            Ok(open)
        })?;
        sys.notify();
        Ok(open)
    }

    /// Resultado de uma espera por ligação, se já houver.
    pub fn connected(&self, open: &Arc<Open>) -> Option<u32> {
        self.instance(open, |i, _| match i.stage {
            Stage::Free => None,
            Stage::Connected => Some(status::SUCCESS),
            Stage::Disconnected => Some(status::PIPE_DISCONNECTED),
        })
        .unwrap_or(Some(status::INVALID_PIPE_STATE))
    }

    /// Por que uma ponta não tem como ler ou escrever.
    pub fn unconnected(&self, open: &Arc<Open>) -> u32 {
        let stage = self.instance(open, |i, _| i.stage);
        match stage {
            Some(Stage::Free) => status::PIPE_LISTENING,
            Some(Stage::Disconnected) => status::PIPE_DISCONNECTED,
            _ => status::INVALID_PIPE_STATE,
        }
    }

    /// `NtFsControlFile` nos canos.
    pub fn pipe_control(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let open = self.file(a.0.r10)?;
        let Kind::Pipe(ends) = &open.kind else { return Err(status::INVALID_DEVICE_REQUEST) };
        let server = self.instance(&open, |i, _| is(&i.server, &open));
        match a.stack(1, sys)? as u32 {
            pipe::LISTEN if server == Some(true) => {
                // Só na primeira tentativa: depois, estar ligado é o resultado esperado.
                if !self.tries.contains_key(&sys.thread()) {
                    let old = self.instance(&open, |i, _| {
                        let old = i.stage;
                        if old == Stage::Disconnected {
                            i.stage = Stage::Free;
                        }
                        old
                    });
                    if old == Some(Stage::Connected) {
                        let alive = ends.with(|e| match e {
                            Ends { input: Some(c), .. } => c.has_writer(),
                            Ends { output: Some(c), .. } => c.has_reader(),
                            _ => false,
                        });
                        return Err(if alive { status::PIPE_CONNECTED } else { status::PIPE_CLOSING });
                    }
                    sys.notify();
                    if open.at.with(|p| p.nonblocking) {
                        return Err(status::PIPE_LISTENING);
                    }
                }
                self.operate(&open, Action::Listen, (0, 0), a, sys)
            }
            pipe::DISCONNECT if server == Some(true) => {
                let was = self.instance(&open, |i, _| core::mem::replace(&mut i.stage, Stage::Disconnected));
                if was == Some(Stage::Disconnected) {
                    return Err(status::PIPE_DISCONNECTED);
                }
                let files = ends.with(core::mem::take).close();
                files.into_iter().for_each(|f| close(f, sys));
                sys.notify();
                Ok(Outcome::Return(status::SUCCESS.into()))
            }
            pipe::PEEK => {
                let (out, len) = (a.stack(4, sys)?, a.stack(5, sys)? as u32 as usize);
                if !open.read {
                    return Err(status::ACCESS_DENIED);
                }
                if len < 16 {
                    return Err(status::INFO_LENGTH_MISMATCH);
                }
                let Some(input) = ends.with(|e| e.input.clone()) else { return Err(self.unconnected(&open)) };
                let (total, first) = input.available();
                let mut data = alloc::vec![0; (len - 16).min(total)];
                let n = match input.peek(&mut data) {
                    Peek::Data { len, .. } => len,
                    Peek::Empty => 0,
                    Peek::Closed => return Err(status::PIPE_BROKEN),
                };
                let mut b = [0; 16];
                for (i, v) in [3, total as u32, u32::from(first > 0), first as u32].into_iter().enumerate() {
                    b[i * 4..][..4].copy_from_slice(&v.to_le_bytes());
                }
                sys.memory().write(out, &b).map_err(code)?;
                sys.memory().write(out.wrapping_add(16), &data[..n]).map_err(code)?;
                let block = a.stack(0, sys)?;
                finish_io(block, 16 + n as u32, sys)?;
                Ok(Outcome::Return(status::SUCCESS.into()))
            }
            pipe::LISTEN | pipe::DISCONNECT => Err(status::INVALID_PIPE_STATE),
            _ => Err(status::INVALID_DEVICE_REQUEST),
        }
    }

    /// `WaitNamedPipe`: (atributos, prazo).
    pub fn wait_pipe(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let Target::Pipe(name) = self.target(a.0.r10, sys)? else { return Err(status::OBJECT_NAME_INVALID) };
        let free = self.world.with(|w| {
            let n = w.pipes.get(&name)?;
            let mut live = n.instances.iter().filter(|i| i.server.strong_count() > 0).peekable();
            live.peek()?;
            Some(live.any(|i| i.stage == Stage::Free))
        });
        let until = self.until(a.0.rdx, sys)?;
        let result = match free {
            None => status::OBJECT_NAME_NOT_FOUND,
            Some(true) => status::SUCCESS,
            Some(false) if until.is_some_and(|t| sys.uptime_ns() >= t) => status::IO_TIMEOUT,
            Some(false) => return Ok(Outcome::Wait { until, input: false, shared: true }),
        };
        self.tries.remove(&sys.thread());
        Ok(Outcome::Return(result.into()))
    }

    /// FILE_PIPE_INFORMATION, ou FILE_PIPE_LOCAL_INFORMATION seguida dos números dos
    /// processos do servidor e do cliente.
    pub fn pipe_info(&self, open: &Arc<Open>, class: u32) -> Vec<u8> {
        const SIZE: u32 = abi::io::CAPACITY as u32;
        let words = if class == info::PIPE {
            open.at.with(|p| alloc::vec![p.messages.into(), p.nonblocking.into()])
        } else {
            let ends = open.ends().unwrap_or_default();
            let (ready, room) =
                (ends.input.map_or(0, |c| c.available().0 as u32), ends.output.map_or(0, |c| c.room() as u32));
            let about = self.instance(open, |i, n| {
                let server = is(&i.server, open);
                let state = match i.stage {
                    Stage::Disconnected => 1,
                    Stage::Free => 2,
                    Stage::Connected => 3,
                };
                [
                    n.messages.into(),
                    n.directions - 1,
                    if n.max == UNLIMITED { u32::MAX } else { n.max },
                    n.count,
                    state,
                    server.into(),
                    i.server_pid,
                    i.client_pid,
                ]
            });
            let [kind, config, max, count, state, end, server, client] =
                about.unwrap_or([0, 0, 1, 1, 3, u32::from(open.read), 0, 0]);
            alloc::vec![kind, config, max, count, SIZE, ready, SIZE, room, state, end, server, client]
        };
        words.into_iter().flat_map(u32::to_le_bytes).collect()
    }

    /// `SetNamedPipeHandleState`: leitura por mensagens e "não esperar".
    pub fn set_pipe(&mut self, open: &Arc<Open>, messages: bool, nonblocking: bool) -> Res {
        if !matches!(open.kind, Kind::Pipe(_)) {
            return Err(status::INVALID_DEVICE_REQUEST);
        }
        if messages && self.instance(open, |_, n| n.messages) != Some(true) {
            return Err(status::INVALID_PARAMETER);
        }
        open.at.with(|p| (p.messages, p.nonblocking) = (messages, nonblocking));
        Ok(())
    }
}

/// Dados de um nome, sem as pontas.
struct About {
    max: u32,
    messages: bool,
    directions: u32,
    count: u32,
}
