//! Processos: criar, abrir, encerrar, e os grupos deles (*job objects*).

use crate::files::wide;
use crate::handles::{Item, Table, clear};
use crate::syscall::{Args, NtProcess, Res, code};
use crate::world::Object;
use abi::fs::path;
use abi::io::{Kind, Locked, Open, close};
use abi::{Launch, LaunchError, Life, LoadError, Outcome, Personality, Services};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use ntabi::{CURRENT_PROCESS, STILL_ACTIVE, new_process, status};

/// Unidades UTF-16 aceitas em uma linha de comando e no bloco de variáveis.
const MAX_LINE: u64 = 32767;
const MAX_ENVIRONMENT: u64 = 256 * 1024;

/// O que um programa novo recebe de quem o criou, quando os dois são de Windows.
pub struct Inherited {
    pub table: Arc<Locked<Table>>,
    pub streams: [u64; 3],
}

fn status_of(e: LaunchError) -> u32 {
    match e {
        LaunchError::NotFound => status::OBJECT_NAME_NOT_FOUND,
        LaunchError::Format => status::INVALID_IMAGE_FORMAT,
        LaunchError::NoMemory | LaunchError::Limit => status::NO_MEMORY,
        LaunchError::Disk => status::IO_DEVICE_ERROR,
        LaunchError::Load(e) => match e {
            LoadError::Memory(e) => code(e),
            LoadError::Unsupported | LoadError::Malformed => status::INVALID_IMAGE_FORMAT,
            LoadError::MissingSystemFile => status::DLL_NOT_FOUND,
            LoadError::MissingLoader(_) | LoadError::Graphical => status::NOT_SUPPORTED,
        },
    }
}

/// `C:\pasta` no formato interno.
fn internal(name: &str) -> Result<String, u32> {
    match name.split_at_checked(2) {
        Some(("C:" | "c:", rest)) => Ok(path::join("/", &rest.replace('\\', "/"))),
        _ => Err(status::OBJECT_PATH_NOT_FOUND),
    }
}

impl NtProcess {
    /// Texto de `NewProcess`: endereço e unidades.
    fn units(&self, [at, len]: [u64; 2], max: u64, sys: &mut dyn Services) -> Result<Vec<u16>, u32> {
        if len > max {
            return Err(status::INVALID_PARAMETER);
        }
        let mut b = alloc::vec![0; len as usize * 2];
        sys.memory().read(at, &mut b).map_err(code)?;
        Ok(b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    }

    /// Tabela de um processo novo: os handles que podem ser herdados, com os mesmos números,
    /// e a entrada e as saídas.
    fn inherit(&mut self, new: &[u64; 14], sys: &mut dyn Services) -> Result<Table, u32> {
        let [streams, list, flags] = [&new[8..11], &new[11..13], &new[13..]];
        let flags = flags[0];
        let mut chosen = Vec::new();
        if list[0] != 0 {
            for i in 0..list[1].min(4096) {
                chosen.push(crate::syscall::read_u64(sys.memory(), list[0].wrapping_add(i * 8))?);
            }
        }
        let mut child = Table::default();
        self.world.with(|w| {
            self.table.with(|t| {
                if flags & new_process::INHERIT != 0 {
                    for (h, s) in t.iter().filter(|(h, s)| s.inherit && (list[0] == 0 || chosen.contains(h))) {
                        child.place(h, w.copy(&s.item), true);
                    }
                }
                // Sem uma escolha, o programa novo usa a mesma entrada e as mesmas saídas.
                if flags & new_process::STREAMS == 0 {
                    for &h in streams {
                        if let Ok(s) = t.get(h)
                            && child.get(h).is_err()
                        {
                            child.place(h, w.copy(&s.item), s.inherit);
                        }
                    }
                }
            });
        });
        Ok(child)
    }

    /// (saída: handles do processo e da thread, e os números deles; `NewProcess`)
    pub fn create_process(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let mut raw = [0; size_of::<ntabi::NewProcess>()];
        sys.memory().read(a.0.rdx, &mut raw).map_err(code)?;
        let new: [u64; 14] = core::array::from_fn(|i| u64::from_le_bytes(core::array::from_fn(|k| raw[i * 8 + k])));
        let flags = new[13];
        sys.memory().write(a.0.r10, &[0; 24]).map_err(code)?;
        self.table.with(|t| t.room())?;

        let image = wide(new[0], (new[1] as usize).saturating_mul(2), sys)?;
        let folder = wide(new[6], (new[7] as usize).saturating_mul(2), sys)?;
        let line = self.units([new[2], new[3]], MAX_LINE, sys)?;
        let block = self.units([new[4], new[5]], MAX_ENVIRONMENT, sys)?;
        let env = block.split(|&c| c == 0).take_while(|v| !v.is_empty());
        let env = (new[4] != 0).then(|| env.map(|v| String::from_utf16_lossy(v).into_bytes()).collect());

        let mut args = Vec::new();
        let mut current = Vec::new();
        ntabi::args::split(&line, |c| match c {
            Some(c) => current.push(c),
            None => args.push(String::from_utf16_lossy(&core::mem::take(&mut current)).into_bytes()),
        });
        let mut child = self.inherit(&new, sys)?;
        let handles = [new[8], new[9], new[10]];
        let streams = handles.map(|h| match child.get(h).map(|s| &s.item) {
            Ok(Item::File(o)) => Some(o.clone()),
            _ => None,
        });
        let table = Arc::new(Locked::new(child));
        let mut launch = Launch {
            program: internal(&image).unwrap_or_default(),
            args,
            line: Some(line),
            env,
            from: Personality::Nt,
            cwd: internal(&folder).unwrap_or_else(|_| String::from("/")),
            streams,
            own: Some(Box::new(Inherited { table: table.clone(), streams: handles })),
            suspended: flags & new_process::SUSPENDED != 0,
        };
        let result = sys.launch(&mut launch);
        for s in launch.streams.into_iter().flatten() {
            close(s, sys);
        }
        // Um programa Linux só fica com a entrada e as saídas.
        if launch.own.is_some() {
            clear(&table, self.world, sys);
        } else if let Ok(life) = &result {
            self.world.with(|w| w.tables.insert(life.pid, table));
        }
        let life = result.map_err(status_of)?;
        let (process, thread) = self.world.with(|w| {
            const BREAKAWAY: u32 = 0x800;
            const SILENT: u32 = 0x1000;
            let leaves = flags & new_process::BREAKAWAY != 0;
            for (members, limits) in w.jobs(sys.pid()) {
                if limits & SILENT == 0 && !(leaves && limits & BREAKAWAY != 0) {
                    members.push(life.clone());
                }
            }
            let thread = Object::Thread { id: life.pid, teb: 0, code: None, life: life.clone() };
            (w.process(&life), w.add(thread, None))
        });
        let process = self.give(process, flags & new_process::PROCESS_INHERITABLE != 0);
        let thread = self.give(thread, flags & new_process::THREAD_INHERITABLE != 0);
        let mut b = [0; 24];
        for (i, v) in [process, thread, u64::from(life.pid) | u64::from(life.pid) << 32].into_iter().enumerate() {
            b[i * 8..][..8].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(a.0.r10, &b).map_err(code)
    }

    fn process(&self, h: u64, sys: &dyn Services) -> Result<Arc<Life>, u32> {
        if h == CURRENT_PROCESS {
            return Ok(sys.life());
        }
        let id = self.object(h, sys)?;
        self.world.with(|w| match w.get(id)? {
            Object::Process(life) => Ok(life.clone()),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })
    }

    /// Tabela de handles de um processo de Windows.
    pub fn table_of(&self, h: u64, sys: &dyn Services) -> Result<Arc<Locked<Table>>, u32> {
        let life = self.process(h, sys)?;
        if life.pid == sys.pid() {
            return Ok(self.table.clone());
        }
        self.world.with(|w| w.tables.get(&life.pid).cloned()).ok_or(status::PROCESS_IS_TERMINATING)
    }

    /// `OpenProcess`: (saída, número, herança). Vale também para programas Linux.
    pub fn open_process(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        self.table.with(|t| t.room())?;
        sys.memory().write(a.0.r10, &[0; 8]).map_err(code)?;
        let life = sys.lives().into_iter().find(|l| u64::from(l.pid) == a.0.rdx).ok_or(status::INVALID_PARAMETER)?;
        let id = self.world.with(|w| w.process(&life));
        let h = self.give(id, a.0.r8 != 0);
        sys.memory().write(a.0.r10, &h.to_le_bytes()).map_err(code)
    }

    /// Código de saída, número e número de quem o criou, de um handle.
    pub fn query_process(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let life = self.process(a.0.r10, sys)?;
        let parent = life.parent.load(core::sync::atomic::Ordering::Relaxed);
        let mut b = [0; 12];
        for (i, v) in [life.code().map_or(STILL_ACTIVE, |c| c as u32), life.pid, parent].into_iter().enumerate() {
            b[i * 4..][..4].copy_from_slice(&v.to_le_bytes());
        }
        sys.memory().write(a.0.rdx, &b).map_err(code)
    }

    pub fn terminate_process(&mut self, a: &Args, sys: &mut dyn Services) -> Result<Outcome, u32> {
        let exit = a.0.rdx as i32;
        if a.0.r10 == 0 {
            return Ok(Outcome::Exit(exit));
        }
        let life = self.process(a.0.r10, sys)?;
        if life.pid == sys.pid() {
            return Ok(Outcome::Exit(exit));
        }
        if life.code().is_some() {
            return Err(status::ACCESS_DENIED);
        }
        sys.kill(&life, exit);
        Ok(Outcome::Return(status::SUCCESS.into()))
    }

    /// `Get`/`SetHandleInformation`: (handle, quais, valores, saída).
    pub fn handle_flags(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        const INHERIT: u32 = 1;
        const PROTECT: u32 = 2;
        let (mask, value) = (a.0.rdx as u32, a.0.r8 as u32);
        let old = self.table.with(|t| {
            let s = t.get(a.0.r10)?;
            let old = u32::from(s.inherit) * INHERIT | u32::from(s.protect) * PROTECT;
            let new = old & !mask | value & mask;
            (s.inherit, s.protect) = (new & INHERIT != 0, new & PROTECT != 0);
            Ok::<_, u32>(old)
        })?;
        if a.0.r9 != 0 { sys.memory().write(a.0.r9, &old.to_le_bytes()).map_err(code) } else { Ok(()) }
    }

    // ---- grupos ----

    fn job<R>(&self, h: u64, sys: &dyn Services, f: impl FnOnce(&mut Vec<Arc<Life>>, &mut u32) -> R) -> Result<R, u32> {
        let id = self.object(h, sys)?;
        self.world.with(|w| match w.get(id)? {
            Object::Job { members, limits } => Ok(f(members, limits)),
            _ => Err(status::OBJECT_TYPE_MISMATCH),
        })
    }

    /// (grupo, processo, só perguntar). Sem grupo, pergunta se está em algum.
    pub fn assign_job(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let life = self.process(a.0.rdx, sys)?;
        let inside = |m: &Vec<Arc<Life>>| m.iter().any(|m| m.pid == life.pid);
        if a.0.r8 != 0 {
            let found = match a.0.r10 {
                0 => self.world.with(|w| w.jobs(life.pid).next().is_some()),
                h => self.job(h, sys, |m, _| inside(m))?,
            };
            return if found { Ok(()) } else { Err(status::OBJECT_NAME_NOT_FOUND) };
        }
        if life.code().is_some() {
            return Err(status::ACCESS_DENIED);
        }
        self.job(a.0.r10, sys, |m, _| {
            if !inside(m) {
                m.push(life.clone());
            }
        })
    }

    /// Só os limites que dizem respeito ao fim do grupo existem.
    pub fn set_job(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        const KNOWN: u32 = 0x2000 | 0x1000 | 0x800 | 0x400;
        let need = match a.0.rdx as u32 {
            2 => 64,
            9 => 144,
            _ => return Err(status::NOT_SUPPORTED),
        };
        if a.0.r9 as u32 != need {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        let mut b = [0; 4];
        sys.memory().read(a.0.r8.wrapping_add(16), &mut b).map_err(code)?;
        let wanted = u32::from_le_bytes(b);
        if wanted & !KNOWN != 0 {
            return Err(status::NOT_SUPPORTED);
        }
        self.job(a.0.r10, sys, |_, limits| *limits = wanted)
    }

    pub fn query_job(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let (class, out, len) = (a.0.rdx as u32, a.0.r8, a.0.r9 as u32 as usize);
        let own;
        let handle = match a.0.r10 {
            0 => {
                // O grupo do próprio processo.
                own = self.world.with(|w| w.jobs(sys.pid()).next().map(|(m, l)| (m.clone(), l)));
                None
            }
            h => {
                own = None;
                Some(h)
            }
        };
        let (members, limits) = match (handle, own) {
            (Some(h), _) => self.job(h, sys, |m, l| (m.clone(), *l))?,
            (None, Some(found)) => found,
            _ => return Err(status::ACCESS_DENIED),
        };
        let alive: Vec<u32> = members.iter().filter(|m| m.code().is_none()).map(|m| m.pid).collect();
        let put = |b: &mut [u8], at: usize, v: usize| b[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
        let mut b = alloc::vec![0; match class {
            1 => 48,
            2 => 64,
            3 => 8 + 8 * alive.len(),
            9 => 144,
            _ => return Err(status::NOT_SUPPORTED),
        }];
        match class {
            1 => {
                put(&mut b, 36, members.len());
                put(&mut b, 40, alive.len());
            }
            3 => {
                put(&mut b, 0, alive.len());
                put(&mut b, 4, alive.len());
                alive.iter().enumerate().for_each(|(i, pid)| put(&mut b, 8 + i * 8, *pid as usize));
            }
            _ => put(&mut b, 16, limits as usize),
        }
        if len < b.len() {
            return Err(status::INFO_LENGTH_MISMATCH);
        }
        sys.memory().write(out, &b).map_err(code)?;
        let done = a.stack(0, sys)?;
        if done != 0 { sys.memory().write(done, &(b.len() as u32).to_le_bytes()).map_err(code) } else { Ok(()) }
    }

    pub fn terminate_job(&mut self, a: &Args, sys: &mut dyn Services) -> Res {
        let members = self.job(a.0.r10, sys, |m, _| m.clone())?;
        members.iter().filter(|m| m.code().is_none()).for_each(|m| sys.kill(m, a.0.rdx as i32));
        Ok(())
    }
}

/// Entrada e saídas de um programa que não foi criado por um de Windows, nos números de
/// costume.
pub fn standard(streams: [Option<Arc<Open>>; 3]) -> (Table, [u64; 3]) {
    let mut table = Table::default();
    let mut i = 0;
    let handles = streams.map(|s| {
        i += 1;
        let Some(open) = s else { return 0 };
        // O console do Windows tem um lado que só lê e outro que só escreve.
        let open = if open.is_console() { Open::device(Kind::Console, i == 1, i > 1) } else { open };
        table.place(i * 4, Item::File(open), true);
        i * 4
    });
    (table, handles)
}
