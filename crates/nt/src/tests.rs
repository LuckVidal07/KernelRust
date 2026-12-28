//! Canos, operações em andamento e processos, entre programas de Windows.

use crate::syscall::tests::*;
use crate::syscall::{NtProcess, read_u64};
use abi::fs::Files as _;
use abi::testing::Fake;
use abi::{Memory, Outcome, Process, Prot, Services};
use alloc::sync::Arc;
use base::layout::PAGE;
use ntabi::{CURRENT_PROCESS, Call, info, new_process, pipe, status};

const BLOCKED: Outcome = Outcome::Wait { until: None, input: false, shared: true };
const BLOCK: u64 = AREA + 32;

fn ret(v: u32) -> Outcome {
    Outcome::Return(v.into())
}
fn io(h: u64, event: u64, context: u64, at: u64, n: u64) -> [u64; 9] {
    [h, event, 0, context, BLOCK, AREA + at, n, 0, 0]
}
fn handle(s: &mut Fake) -> u64 {
    val(s, 0)
}

#[test]
fn simple_pipes() {
    let (mut p, mut s) = setup();
    assert_eq!(go(&mut p, &mut s, Call::CreatePipe, &[AREA, AREA + 8, 1]), 0);
    let (r, w) = (val(&mut s, 0), val(&mut s, 8));
    assert_eq!(run(&mut p, &mut s, Call::ReadFile, &io(r, 0, 0, 100, 10)), BLOCKED);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(w, 0, 0, 100, 10)), status::ACCESS_DENIED);
    s.write(AREA + 100, b"abcdef").unwrap();
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(w, 0, 0, 100, 6)), 0);
    let peek = [r, 0, 0, 0, BLOCK, pipe::PEEK.into(), 0, 0, AREA + 200, 19];
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &peek), 0);
    assert_eq!((val(&mut s, 200) >> 32, val(&mut s, 216) & 0xff_ffff), (6, 0x63_6261));
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(r, 0, 0, 300, 100)), 0);
    assert_eq!((val(&mut s, 40), val(&mut s, 300) as u32), (6, 0x6463_6261));
    // A herança é por handle.
    assert_eq!(go(&mut p, &mut s, Call::HandleFlags, &[r, 1, 0, AREA + 16]), 0);
    assert_eq!(val(&mut s, 16) as u32, 1);
    assert_eq!(go(&mut p, &mut s, Call::HandleFlags, &[r, 0, 0, AREA + 16]), 0);
    assert_eq!(val(&mut s, 16) as u32, 0);
    assert_eq!(go(&mut p, &mut s, Call::Close, &[w]), 0);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(r, 0, 0, 300, 100)), status::PIPE_BROKEN);
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &peek), status::PIPE_BROKEN);
}

fn server(p: &mut NtProcess, s: &mut Fake, open: u64, mode: u64, max: u64) -> (u32, u64) {
    let o = object(s, 0, r"\??\pipe\Teste\um");
    let r = go(p, s, Call::CreateNamedPipe, &[AREA, o, open, mode, max]);
    (r, handle(s))
}
fn client(p: &mut NtProcess, s: &mut Fake) -> (u32, u64) {
    let o = object(s, 0, r"\??\PIPE\teste\UM");
    let r = go(p, s, Call::CreateFile, &[AREA, 0xc010_0000, o, BLOCK, 0, 0x80, 7, 1, 0x20, 0, 0]);
    (r, handle(s))
}

#[test]
fn named_pipes() {
    const DUPLEX: u64 = 0x4000_0003;
    let (mut p, mut s) = setup();
    assert_eq!(client(&mut p, &mut s).0, status::OBJECT_NAME_NOT_FOUND);
    let (r, a) = server(&mut p, &mut s, DUPLEX, 6, 1);
    assert_eq!(r, 0);
    assert_eq!(server(&mut p, &mut s, DUPLEX, 6, 1).0, status::INSTANCE_NOT_AVAILABLE);
    assert_eq!(server(&mut p, &mut s, 1, 0, 1).0, status::ACCESS_DENIED);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0, 100, 4)), status::PIPE_LISTENING);
    // A espera por um cliente segue em segundo plano e avisa um evento.
    assert_eq!(go(&mut p, &mut s, Call::CreateEvent, &[AREA, 0, 0, 0, 0]), 0);
    let event = handle(&mut s);
    let listen = [a, event, 0, 0, BLOCK, pipe::LISTEN.into(), 0, 0, 0, 0];
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &listen), status::PENDING);
    assert_eq!(val(&mut s, 32), status::PENDING.into());
    assert_eq!(run(&mut p, &mut s, Call::WaitForSingleObject, &[event, 0, 0]), BLOCKED);
    s.thread = 1;
    let (r, c) = client(&mut p, &mut s);
    assert_eq!(r, 0);
    assert_eq!(client(&mut p, &mut s).0, status::PIPE_NOT_AVAILABLE);
    s.thread = 7;
    assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &[event, 0, 0]), ret(0));
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &listen), status::PIPE_CONNECTED);
    // As mensagens chegam uma por vez, e uma cortada avisa.
    s.write(AREA + 100, b"umdois").unwrap();
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(c, 0, 0, 100, 2)), 0);
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(c, 0, 0, 102, 4)), 0);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0, 200, 100)), 0);
    assert_eq!(val(&mut s, 40), 2);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0, 200, 3)), status::BUFFER_OVERFLOW);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0, 200, 3)), 0);
    assert_eq!(val(&mut s, 40), 1);
    // Desligar solta o cliente, e a ponta pode atender outro.
    let mut control = listen;
    control[5] = pipe::DISCONNECT.into();
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &control), 0);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(c, 0, 0, 200, 3)), status::PIPE_BROKEN);
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(a, 0, 0, 200, 3)), status::PIPE_DISCONNECTED);
    let o = object(&mut s, 0, r"\??\pipe\teste\um");
    let wait = [o, 0];
    assert_eq!(run(&mut p, &mut s, Call::WaitPipe, &wait), BLOCKED);
    assert_eq!(go(&mut p, &mut s, Call::PipeControl, &listen), status::PENDING);
    assert_eq!(go(&mut p, &mut s, Call::WaitPipe, &wait), 0);
    // Sem handles, a operação é cancelada e o nome some.
    assert_eq!(go(&mut p, &mut s, Call::Close, &[a]), 0);
    assert_eq!(val(&mut s, 32), status::CANCELLED.into());
    assert_eq!(go(&mut p, &mut s, Call::WaitPipe, &wait), status::OBJECT_NAME_NOT_FOUND);
    p.finish(&mut s);
    assert_eq!(p.world.with(|w| w.objects().count()), 0);
}

#[test]
fn ports_and_routines() {
    let (mut p, mut s) = setup();
    let (_, a) = server(&mut p, &mut s, 0x4000_0003, 0, 1);
    let (_, c) = client(&mut p, &mut s);
    assert_eq!(go(&mut p, &mut s, Call::CreatePort, &[AREA]), 0);
    let port = handle(&mut s);
    put(&mut s, 300, port);
    put(&mut s, 308, 55);
    let bind = [a, BLOCK, AREA + 300, 16, info::COMPLETION.into()];
    assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &bind), 0);
    assert_eq!(go(&mut p, &mut s, Call::SetInformationFile, &bind), status::INVALID_PARAMETER);
    let take = [port, AREA + 400, 4, AREA + 390, 0, 0];
    assert_eq!(run(&mut p, &mut s, Call::RemovePort, &take), BLOCKED);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0x99, 100, 10)), status::PENDING);
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(c, 0, 0, 200, 5)), 0);
    assert_eq!(go(&mut p, &mut s, Call::PostPort, &[port, 1, 2, 3, 4]), 0);
    // A leitura termina na próxima entrada no kernel, e o aviso dela vem primeiro.
    assert_eq!(go(&mut p, &mut s, Call::RemovePort, &take), 0);
    assert_eq!(val(&mut s, 390) as u32, 2);
    assert_eq!([0, 8, 16, 24, 32, 56].map(|o| val(&mut s, 400 + o)), [55, 0x99, 0, 5, 1, 4]);
    // Cancelada, também avisa.
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(a, 0, 0x99, 100, 10)), status::PENDING);
    assert_eq!(go(&mut p, &mut s, Call::CancelIo, &[a, 1, 0]), status::OBJECT_NAME_NOT_FOUND);
    assert_eq!(go(&mut p, &mut s, Call::CancelIo, &[a, 0, 0]), 0);
    assert_eq!(go(&mut p, &mut s, Call::RemovePort, &take), 0);
    assert_eq!(val(&mut s, 416), status::CANCELLED.into());
    // Uma rotina interrompe só esperas que a aceitem.
    let mut read = io(a, 0, 0x77, 100, 10);
    read[2] = 0x5555;
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &read), status::PENDING);
    let sleep = |alertable| [alertable, put_time(-10_000_000)];
    fn put_time(_: i64) -> u64 {
        AREA + 64
    }
    s.write(AREA + 64, &(-10_000_000i64).to_le_bytes()).unwrap();
    let Outcome::Wait { shared: true, until: Some(_), .. } = run(&mut p, &mut s, Call::DelayExecution, &sleep(1))
    else {
        panic!()
    };
    s.thread = 1;
    assert_eq!(go(&mut p, &mut s, Call::WriteFile, &io(c, 0, 0, 200, 5)), 0);
    s.thread = 7;
    assert_eq!(again(&mut p, &mut s, Call::DelayExecution, &sleep(1)), ret(status::USER_APC));
    assert_eq!(go(&mut p, &mut s, Call::NextApc, &[AREA + 300]), 0);
    assert_eq!([300, 308, 316].map(|o| val(&mut s, o)), [0x5555, 0x77, BLOCK]);
    assert_eq!(go(&mut p, &mut s, Call::NextApc, &[AREA + 300]), status::NO_MORE_FILES);
    // Sem operações, nada fica para trás.
    p.finish(&mut s);
    assert_eq!(p.world.with(|w| w.objects().count()), 0);
}

fn wide(s: &mut Fake, at: u64, t: &str) -> [u64; 2] {
    let b: Vec<u8> = t.encode_utf16().flat_map(u16::to_le_bytes).collect();
    s.write(AREA + at, &b).unwrap();
    [AREA + at, b.len() as u64 / 2]
}

#[test]
fn creates_and_waits_for_processes() {
    let (mut p, mut s) = setup();
    s.map(0x60_0000, PAGE, Prot::RW).unwrap();
    let id = s.volume.open("/x.exe", abi::fs::OpenOptions { create: true, ..Default::default() }).unwrap();
    s.volume.close(id);
    assert_eq!(go(&mut p, &mut s, Call::CreatePipe, &[AREA, AREA + 8, 0]), 0);
    let (r, w) = (val(&mut s, 0), val(&mut s, 8));
    assert_eq!(go(&mut p, &mut s, Call::HandleFlags, &[w, 1, 1, 0]), 0);
    let image = wide(&mut s, 0x800, r"C:\x.exe");
    let line = wide(&mut s, 0x840, "x.exe \"a b\" c");
    let env = wide(&mut s, 0x880, "A=1\0B=2\0\0");
    let folder = wide(&mut s, 0x8c0, r"C:\");
    let flags = new_process::INHERIT | new_process::STREAMS;
    let words = [image, line, env, folder].concat();
    for (i, v) in words.iter().chain(&[0, w, w, 0, 0, flags]).enumerate() {
        s.write(0x60_0000 + i as u64 * 8, &v.to_le_bytes()).unwrap();
    }
    assert_eq!(go(&mut p, &mut s, Call::CreateJob, &[AREA, 0]), 0);
    let job = handle(&mut s);
    assert_eq!(go(&mut p, &mut s, Call::AssignJob, &[job, CURRENT_PROCESS, 0]), 0);
    assert_eq!(go(&mut p, &mut s, Call::CreateProcess, &[AREA, 0x60_0000]), 0);
    let (process, thread, ids) = (val(&mut s, 0), val(&mut s, 8), val(&mut s, 16));
    assert_eq!(ids, 200 | 200 << 32);
    assert_eq!(s.launched[0].1, ["x.exe", "a b", "c"].map(|a| a.as_bytes().to_vec()));
    // O programa de mentira não ficou com a herança: as cópias foram desfeitas.
    assert_eq!(go(&mut p, &mut s, Call::Close, &[w]), 0);
    assert_eq!(go(&mut p, &mut s, Call::ReadFile, &io(r, 0, 0, 100, 1)), status::PIPE_BROKEN);
    assert_eq!(run(&mut p, &mut s, Call::WaitForSingleObject, &[process, 0, 0]), BLOCKED);
    assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &[process, 0, 0]), BLOCKED);
    s.children[0].end(3);
    assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &[process, 0, 0]), ret(0));
    assert_eq!(go(&mut p, &mut s, Call::WaitForSingleObject, &[thread, 0, 0]), 0);
    assert_eq!(go(&mut p, &mut s, Call::QueryProcess, &[process, AREA + 300]), 0);
    assert_eq!((val(&mut s, 300), val(&mut s, 308) as u32), (3 | 200 << 32, 7));
    assert_eq!(go(&mut p, &mut s, Call::TerminateProcess, &[process, 0]), status::ACCESS_DENIED);
    // Um grupo que fecha com o último handle encerra quem está nele.
    assert_eq!(go(&mut p, &mut s, Call::CreateProcess, &[AREA, 0x60_0000]), 0);
    assert_eq!(go(&mut p, &mut s, Call::QueryJob, &[job, 3, AREA + 300, 100, 0]), 0);
    assert_eq!((val(&mut s, 300), val(&mut s, 308), val(&mut s, 316)), (2 | 2 << 32, 7, 201));
    let life = s.life.clone();
    s.life = abi::Life::new(7, 0, None);
    put(&mut s, 316, 0x2000);
    s.map(0x70_0000, PAGE, Prot::RW).unwrap();
    s.write(0x70_0010, &0x2000u32.to_le_bytes()).unwrap();
    assert_eq!(go(&mut p, &mut s, Call::SetJob, &[job, 9, 0x70_0000, 144]), 0);
    assert_eq!(go(&mut p, &mut s, Call::Close, &[job]), 0);
    assert_eq!((s.children[1].code(), life.code()), (Some(0), Some(0)));
    p.finish(&mut s);
    assert_eq!(p.world.with(|w| w.objects().count()), 0);
    assert!(Arc::strong_count(&s.life()) <= 2);
}

/// Quem cria um programa costuma fechar logo o handle da thread. Se o filho é de Linux, ou
/// termina antes da primeira chamada, nenhuma camada vem retirar o objeto dela depois.
#[test]
fn forgets_threads_nobody_registered() {
    let (mut p, mut s) = setup();
    s.map(0x60_0000, PAGE, Prot::RW).unwrap();
    let id = s.volume.open("/x.exe", abi::fs::OpenOptions { create: true, ..Default::default() }).unwrap();
    s.volume.close(id);
    let words = [wide(&mut s, 0x800, r"C:\x.exe"), wide(&mut s, 0x840, "x.exe"), [0; 2], wide(&mut s, 0x8c0, r"C:\")];
    for (i, v) in words.concat().iter().enumerate() {
        s.write(0x60_0000 + i as u64 * 8, &v.to_le_bytes()).unwrap();
    }
    for i in 0..3 {
        assert_eq!(go(&mut p, &mut s, Call::CreateProcess, &[AREA, 0x60_0000]), 0);
        let (process, thread) = (val(&mut s, 0), val(&mut s, 8));
        assert_eq!(go(&mut p, &mut s, Call::Close, &[thread]), 0);
        s.children[i].end(0);
        assert_eq!(go(&mut p, &mut s, Call::Close, &[process]), 0);
    }
    p.finish(&mut s);
    assert_eq!(p.world.with(|w| w.objects().count()), 0);
    assert!(s.children.iter().all(|life| Arc::strong_count(life) == 1));
}

#[test]
fn names_are_shared_between_processes() {
    let (mut p, mut s) = setup();
    let mut q = process(AREA + 2 * PAGE, 0x7000);
    q.world = p.world;
    let o = object(&mut s, 0, r"Global\evento");
    assert_eq!(go(&mut p, &mut s, Call::OpenNamed, &[AREA, o, 0]), status::OBJECT_NAME_NOT_FOUND);
    assert_eq!(go(&mut p, &mut s, Call::CreateEvent, &[AREA, 0, o, 1, 0]), 0);
    let a = handle(&mut s);
    s.thread = 1;
    assert_eq!(go(&mut q, &mut s, Call::CreateEvent, &[AREA, 0, o, 1, 0]), status::OBJECT_NAME_EXISTS);
    let b = handle(&mut s);
    assert_eq!(go(&mut q, &mut s, Call::CreateSemaphore, &[AREA, 0, o, 1, 1]), status::OBJECT_TYPE_MISMATCH);
    assert_eq!(run(&mut q, &mut s, Call::WaitForSingleObject, &[b, 0, 0]), Outcome::wait(None));
    s.thread = 7;
    assert_eq!(go(&mut p, &mut s, Call::SetEvent, &[a]), 0);
    assert_eq!(s.woken, [1]);
    p.finish(&mut s);
    s.thread = 1;
    assert_eq!(again(&mut q, &mut s, Call::WaitForSingleObject, &[b, 0, 0]), ret(0));
    q.finish(&mut s);
    assert_eq!(p.world.with(|w| w.objects().count()), 0);
    assert!(read_u64(&mut s, AREA).is_ok());
}

#[test]
fn timers() {
    let (mut p, mut s) = setup();
    let until = |ns| Outcome::Wait { until: Some(ns), input: false, shared: false };
    assert_eq!(go(&mut p, &mut s, Call::CreateTimer, &[AREA, 1, 0]), 0);
    let t = handle(&mut s);
    let due = s.after(1_000_000);
    // 1 ms a partir de agora, e depois a cada 2 ms.
    s.write(AREA + 64, &(-10_000i64).to_le_bytes()).unwrap();
    assert_eq!(go(&mut p, &mut s, Call::SetTimer, &[t, AREA + 64, 2, 0]), 0);
    let wait = [t, 0, 0];
    assert_eq!(run(&mut p, &mut s, Call::WaitForSingleObject, &wait), until(due));
    s.now = due + 500_000;
    assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &wait), ret(0));
    assert_eq!(run(&mut p, &mut s, Call::WaitForSingleObject, &wait), until(due + 2_000_000));
    // Desligado durante a espera, não acorda mais ninguém.
    s.thread = 1;
    assert_eq!(go(&mut p, &mut s, Call::SetTimer, &[t, 0, 0, 0]), 0);
    assert_eq!(s.woken, [7]);
    s.thread = 7;
    assert_eq!(again(&mut p, &mut s, Call::WaitForSingleObject, &wait), Outcome::wait(None));
}
