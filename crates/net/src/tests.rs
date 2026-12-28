use super::*;
use std::cell::Cell;

thread_local!(static SEED: Cell<u64> = const { Cell::new(1) });

fn random() -> u64 {
    SEED.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        x
    })
}

fn at(s: &str) -> SocketAddr {
    s.parse().unwrap()
}

/// Dois computadores ligados por um cabo que perde e atrasa quadros.
struct Pair {
    a: Stack,
    b: Stack,
    now: u64,
    /// De cada mil quadros, quantos se perdem ou chegam depois do seguinte.
    lost: u64,
    late: u64,
}

impl Pair {
    fn new(seed: u64, lost: u64, late: u64) -> Self {
        SEED.with(|s| s.set(seed));
        let one = |n: u8| {
            let mut s = Stack::new(random);
            s.attach([2, 0, 0, 0, 0, n]);
            s.configure(Settings {
                address: Some((Ipv4Addr::new(10, 0, 0, n), 24)),
                router: Some(Ipv4Addr::new(10, 0, 0, 1)),
                servers: vec![],
            });
            s
        };
        Self { a: one(1), b: one(2), now: 0, lost, late }
    }
    fn step(&mut self) {
        self.now += 10_000_000;
        self.a.poll(self.now);
        self.b.poll(self.now);
        let (lost, late) = (self.lost, self.late);
        let carry = |from: &mut Stack, to: &mut Stack| {
            let mut frames = vec![];
            from.transmit(|f| {
                if random() % 1000 >= lost {
                    frames.push(f.to_vec());
                }
                true
            });
            for i in 1..frames.len() {
                if random() % 1000 < late {
                    frames.swap(i - 1, i);
                }
            }
            frames.iter().for_each(|f| to.receive(f));
        };
        carry(&mut self.a, &mut self.b);
        carry(&mut self.b, &mut self.a);
        self.a.poll(self.now);
        self.b.poll(self.now);
    }
    fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
        for _ in 0..200_000 {
            if done(self) {
                return;
            }
            self.step();
        }
        panic!("não terminou");
    }
}

fn local() -> Stack {
    SEED.with(|s| s.set(7));
    Stack::new(random)
}

/// Par de conexões ligadas dentro do mesmo computador.
fn joined(s: &mut Stack, space: u32) -> (SocketId, SocketId, SocketId) {
    let l = s.open(space, true, false).unwrap();
    s.bind(l, at("127.0.0.1:0")).unwrap();
    s.listen(l, 5).unwrap();
    let to = s.local(l).unwrap();
    let c = s.open(space, true, false).unwrap();
    assert_eq!(s.connect(c, Some(to)), Err(InProgress));
    assert_eq!(s.connect(c, Some(to)), Err(Already));
    assert_eq!(s.accept(l), Err(Again));
    assert!(s.poll(1));
    assert_eq!(s.connect(c, Some(to)), Ok(()));
    assert_eq!(s.connect(c, Some(to)), Err(Connected));
    let (d, from) = s.accept(l).unwrap();
    assert_eq!(Some(from), s.local(c));
    assert_eq!(s.peer(d), s.local(c));
    assert_eq!(s.peer(c), Some(to));
    (l, c, d)
}

#[test]
fn a_connection_inside_the_computer() {
    let mut s = local();
    let (l, c, d) = joined(&mut s, 0);
    let mut b = [0; 16];
    assert_eq!(s.receive_from(d, &mut b, false), Err(Again));
    assert_eq!(s.send(c, b"ola mundo", None), Ok(9));
    let before = s.status(d);
    assert!(!before.read && before.write);
    assert!(s.poll(2));
    let after = s.status(d);
    assert!(after.read && after.waiting == 9 && after.changes > before.changes);
    assert_eq!(s.receive_from(d, &mut b[..3], true).unwrap().len, 3);
    assert_eq!(s.receive_from(d, &mut b, false).unwrap().len, 9);
    assert_eq!(&b[..9], b"ola mundo");
    // Um lado termina, e o outro ainda responde.
    s.shutdown(c, false, true).unwrap();
    assert_eq!(s.send(c, b"x", None), Err(Closed));
    s.poll(3);
    assert!(s.status(d).ended && !s.status(d).closed);
    assert_eq!(s.receive_from(d, &mut b, false).unwrap().len, 0);
    assert_eq!(s.send(d, b"tchau", None), Ok(5));
    s.poll(4);
    assert_eq!(s.receive_from(c, &mut b, false).unwrap().len, 5);
    s.close(d);
    s.poll(5);
    assert_eq!(s.receive_from(c, &mut b, false).unwrap().len, 0);
    assert!(s.status(c).closed && s.status(c).error.is_none());
    s.close(c);
    s.close(l);
    for t in 6..20 {
        s.poll(t);
    }
    assert!(s.entries.is_empty() && s.leaving.is_empty(), "{:?}", s.leaving);
}

#[test]
fn refusals_and_resets() {
    let mut s = local();
    let c = s.open(0, true, false).unwrap();
    assert_eq!(s.receive_from(c, &mut [0], false), Err(NotConnected));
    assert_eq!(s.connect(c, Some(at("127.0.0.1:9"))), Err(InProgress));
    s.poll(1);
    assert!(s.status(c).error.is_some());
    assert_eq!(s.connect(c, Some(at("127.0.0.1:9"))), Err(Refused));
    assert_eq!(s.connect(c, Some(at("10.1.2.3:80"))), Err(Unreachable));
    assert_eq!(s.connect(c, Some(at("[::1]:80"))), Err(WrongFamily));
    // Fechar sem ler o que chegou derruba a conexão.
    let (_, c, d) = joined(&mut s, 0);
    s.send(c, b"abc", None).unwrap();
    s.poll(2);
    s.close(d);
    s.poll(3);
    let st = s.status(c);
    assert!(st.error.is_some() && st.read && st.write && st.closed, "{st:?}");
    assert_eq!(s.receive_from(c, &mut [0; 4], false), Err(Reset));
    assert_eq!(s.receive_from(c, &mut [0; 4], false).unwrap().len, 0);
    assert_eq!(s.send(c, b"x", None), Err(Closed));
}

#[test]
fn ports_and_addresses() {
    let mut s = local();
    let (a, b) = (s.open(0, true, false).unwrap(), s.open(0, true, false).unwrap());
    s.bind(a, at("127.0.0.1:80")).unwrap();
    assert_eq!(s.bind(a, at("127.0.0.1:81")), Err(Invalid));
    assert_eq!(s.bind(b, at("0.0.0.0:80")), Err(InUse));
    assert_eq!(s.bind(b, at("192.168.0.9:80")), Err(NotLocal));
    // Outro tipo e outro grupo têm portas próprias.
    let u = s.open(0, false, false).unwrap();
    s.bind(u, at("127.0.0.1:80")).unwrap();
    let other = s.open(3, true, false).unwrap();
    s.bind(other, at("127.0.0.1:80")).unwrap();
    s.close(a);
    s.bind(b, at("0.0.0.0:80")).unwrap();
    assert_eq!(s.local(b), Some(at("0.0.0.0:80")));
    // Reutilizar vale para portas de conexões, nunca para tomar a de quem escuta.
    s.listen(b, 1).unwrap();
    let c = s.open(0, true, false).unwrap();
    s.set(c, Setting::Reuse, true);
    s.set(b, Setting::Reuse, true);
    assert_eq!(s.bind(c, at("127.0.0.1:80")), Err(InUse));
}

#[test]
fn without_permission_a_program_only_reaches_itself() {
    let mut p = Pair::new(3, 0, 0);
    let (l, _, _) = joined(&mut p.a, 5);
    let to = p.a.local(l).unwrap();
    for (space, expected) in [(0, Refused), (6, Refused)] {
        let c = p.a.open(space, true, false).unwrap();
        assert_eq!(p.a.connect(c, Some(to)), Err(InProgress));
        p.a.poll(5);
        assert_eq!(p.a.connect(c, Some(to)), Err(expected));
    }
    let c = p.a.open(5, true, false).unwrap();
    for far in ["10.0.0.2:80", "10.0.0.1:80", "8.8.8.8:53", "224.0.0.1:9"] {
        assert_eq!(p.a.connect(c, Some(at(far))), Err(Denied), "{far}");
        let u = p.a.open(5, false, false).unwrap();
        p.a.set(u, Setting::Broadcast, true);
        assert_eq!(p.a.send(u, b"x", Some(at(far))), Err(Denied));
        assert_eq!(p.a.send(u, b"x", Some(at("255.255.255.255:9"))), Err(Denied));
        p.a.close(u);
    }
    assert_eq!(p.a.bind(c, at("10.0.0.1:80")), Err(Denied));
    assert_eq!(p.a.resolve(5, "exemplo.com", false), Err(Denied));
    // Escutar em qualquer endereço não abre nada para fora.
    let l = p.a.open(5, true, false).unwrap();
    p.a.bind(l, at("0.0.0.0:7000")).unwrap();
    p.a.listen(l, 1).unwrap();
    let b = p.b.open(0, true, false).unwrap();
    assert_eq!(p.b.connect(b, Some(at("10.0.0.1:7000"))), Err(InProgress));
    p.until(|p| p.b.connect(b, None) == Err(Refused));
}

#[test]
fn a_port_is_not_used_again_soon() {
    let mut s = local();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..1000 {
        let id = s.open(0, true, false).unwrap();
        s.bind(id, at("127.0.0.1:0")).unwrap();
        assert!(seen.insert(s.local(id).unwrap().port()));
        s.close(id);
    }
}

#[test]
fn messages() {
    let mut s = local();
    let (a, b) = (s.open(0, false, false).unwrap(), s.open(0, false, true).unwrap());
    s.bind(b, at("[::]:0")).unwrap();
    let port = s.local(b).unwrap().port();
    let to = SocketAddr::new("127.0.0.1".parse().unwrap(), port);
    assert_eq!(s.send(a, b"x", None), Err(NoDestination));
    assert_eq!(s.send(a, b"primeira", Some(to)), Ok(8));
    assert_eq!(s.send(a, b"", Some(to)), Ok(0));
    assert_eq!(s.send(a, &vec![7; 60000], Some(to)), Ok(60000));
    assert_eq!(s.send(a, &vec![7; 65508], Some(to)), Err(TooLong));
    s.poll(1);
    let mut buf = [0; 5];
    let got = s.receive_from(b, &mut buf, false).unwrap();
    assert_eq!((got.len, got.full, &buf), (5, 8, b"prime"));
    let from = got.from.unwrap();
    assert!(from.to_string().starts_with("[::ffff:127.0.0.1]:"), "{from}");
    assert_eq!(s.receive_from(b, &mut buf, false).unwrap().full, 0);
    assert_eq!(s.receive_from(b, &mut buf, false).unwrap().full, 60000);
    assert_eq!(s.receive_from(b, &mut buf, false), Err(Again));
    // Ligado a um destino, só ouve dele.
    s.connect(b, Some(from)).unwrap();
    let c = s.open(0, false, false).unwrap();
    s.send(c, b"estranho", Some(to)).unwrap();
    s.poll(2);
    assert!(!s.status(b).read);
    s.send(b, b"volta", None).unwrap();
    s.poll(3);
    assert_eq!(s.receive_from(a, &mut buf, false).unwrap().len, 5);
}

fn transfer(seed: u64, lost: u64, late: u64, total: usize) -> u64 {
    let mut p = Pair::new(seed, lost, late);
    let l = p.b.open(0, true, true).unwrap();
    p.b.bind(l, at("[::]:80")).unwrap();
    p.b.listen(l, 3).unwrap();
    let c = p.a.open(0, true, false).unwrap();
    assert_eq!(p.a.connect(c, Some(at("10.0.0.2:80"))), Err(InProgress));
    p.until(|p| p.a.connect(c, None) == Ok(()));
    let mut d = None;
    p.until(|p| {
        d = p.b.accept(l).ok();
        d.is_some()
    });
    let (d, from) = d.unwrap();
    assert!(from.to_string().starts_with("[::ffff:10.0.0.1]:"));
    let byte = |i: usize| (i * 31 + i / 251) as u8;
    let (mut sent, mut got) = (0, 0);
    let mut buf = vec![0; 20_000];
    p.until(|p| {
        while sent < total {
            let n = (total - sent).min(9000);
            let part: Vec<u8> = (sent..sent + n).map(byte).collect();
            match p.a.send(c, &part, None) {
                Ok(n) => sent += n,
                Err(e) => {
                    assert_eq!(e, Again);
                    break;
                }
            }
            if sent == total {
                p.a.close(c);
            }
        }
        loop {
            match p.b.receive_from(d, &mut buf, false) {
                Ok(r) if r.len == 0 => {
                    assert_eq!(got, total);
                    return true;
                }
                Ok(r) => {
                    assert!(buf[..r.len].iter().enumerate().all(|(i, &b)| b == byte(got + i)));
                    got += r.len;
                }
                Err(e) => {
                    assert_eq!(e, Again);
                    return false;
                }
            }
        }
    });
    let time = p.now;
    p.b.close(d);
    p.b.close(l);
    p.until(|p| p.a.leaving.is_empty() && p.b.leaving.is_empty());
    assert!(p.a.entries.is_empty() && p.b.entries.is_empty());
    time
}

#[test]
fn a_transfer_survives_a_bad_cable() {
    let clean = transfer(11, 0, 0, 4_000_000);
    assert!(clean < 3_000_000_000, "{clean}");
    for seed in 1..12 {
        transfer(seed * 977, 20, 30, 300_000);
        transfer(seed * 31, 100, 100, 60_000);
    }
}

#[test]
fn many_arrive_at_once() {
    let mut p = Pair::new(5, 0, 0);
    let l = p.b.open(0, true, false).unwrap();
    p.b.bind(l, at("0.0.0.0:80")).unwrap();
    p.b.listen(l, 50).unwrap();
    let all: Vec<_> = (0..40)
        .map(|_| {
            let c = p.a.open(0, true, false).unwrap();
            assert_eq!(p.a.connect(c, Some(at("10.0.0.2:80"))), Err(InProgress));
            c
        })
        .collect();
    p.until(|p| all.iter().all(|&c| p.a.status(c).connected));
    let mut n = 0;
    p.until(|p| {
        while p.b.accept(l).is_ok() {
            n += 1;
        }
        n == 40
    });
    // Sem ninguém do outro lado, a tentativa termina.
    let c = p.a.open(0, true, false).unwrap();
    assert_eq!(p.a.connect(c, Some(at("10.0.0.77:80"))), Err(InProgress));
    p.until(|p| p.a.status(c).error.is_some());
    assert_eq!(p.a.connect(c, None), Err(TimedOut));
}

#[test]
fn resources_have_limits() {
    let mut s = local();
    let mut n = 0;
    while s.open(9, true, false).is_ok() {
        n += 1;
    }
    assert_eq!(n, MOST_PER_SPACE);
    // Outro grupo ainda consegue.
    s.open(8, true, false).unwrap();
}

#[test]
fn a_ping() {
    let mut p = Pair::new(9, 0, 0);
    let ping = p.a.ping("10.0.0.2".parse().unwrap()).unwrap();
    p.until(|p| p.a.pong(&ping));
    p.a.end_ping(ping);
}

/// Nada do que vem do cabo pode derrubar o kernel.
#[test]
fn garbage_from_the_cable_is_harmless() {
    for seed in 1..60u64 {
        let mut p = Pair::new(seed * 7919, 0, 0);
        let l = p.b.open(0, true, true).unwrap();
        p.b.bind(l, at("[::]:80")).unwrap();
        p.b.listen(l, 3).unwrap();
        let u = p.b.open(0, false, true).unwrap();
        p.b.bind(u, at("[::]:53")).unwrap();
        p.b.configure(Settings { servers: vec![Ipv4Addr::new(10, 0, 0, 1)], ..p.b.settings().unwrap().clone() });
        let mut known: Vec<Vec<u8>> = vec![];
        let mut open = vec![];
        for round in 0..1500 {
            p.now += 10_000_000;
            if round % 40 == 0 {
                let c = p.a.open(0, true, false).unwrap();
                let _ = p.a.connect(c, Some(at("10.0.0.2:80")));
                open.push(c);
                let m = p.a.open(0, false, false).unwrap();
                let _ = p.a.send(m, &[round as u8; 700], Some(at("10.0.0.2:53")));
                open.push(m);
                let _ = p.b.resolve(0, "exemplo.com", round % 80 == 0);
                if open.len() > 8 {
                    open.drain(..4).for_each(|o| p.a.close(o));
                }
            }
            for &o in &open {
                let _ = p.a.send(o, &[1; 300], None);
            }
            p.a.poll(p.now);
            p.a.transmit(|f| {
                known.push(f.to_vec());
                true
            });
            p.b.transmit(|f| {
                known.push(f.to_vec());
                p.a.receive(f);
                true
            });
            if known.len() > 200 {
                known.drain(..100);
            }
            for _ in 0..4 {
                let Some(mut f) = known.get(random() as usize % known.len().max(1)).cloned() else { break };
                for _ in 0..random() % 4 {
                    let i = random() as usize % f.len();
                    f[i] = random() as u8;
                }
                if random() % 8 == 0 {
                    f.truncate(random() as usize % f.len() + 1);
                }
                fix(&mut f);
                p.b.receive(&f);
            }
            p.b.poll(p.now);
            if let Ok((d, _)) = p.b.accept(l) {
                let _ = p.b.send(d, &[2; 100], None);
                if random() % 2 == 0 {
                    p.b.close(d);
                }
            }
            let _ = p.b.receive_from(u, &mut [0; 100], false);
        }
    }
}

/// Refaz as somas de verificação, para que o estrago passe delas.
fn fix(f: &mut [u8]) {
    if f.len() < 34 || f[12..14] != [8, 0] || random() % 8 == 0 {
        return;
    }
    let sum = |parts: &[&[u8]]| {
        let all: Vec<u8> = parts.concat();
        let mut t: u32 = all.chunks(2).map(|c| u32::from(c[0]) << 8 | c.get(1).map_or(0, |&b| u32::from(b))).sum();
        while t > 0xffff {
            t = (t & 0xffff) + (t >> 16);
        }
        (!(t as u16)).to_be_bytes()
    };
    let head = 14 + usize::from(f[14] & 15) * 4;
    if head < 34 || head > f.len() {
        return;
    }
    f[24..26].fill(0);
    let c = sum(&[&f[14..head]]);
    f[24..26].copy_from_slice(&c);
    let place = head
        + match f[23] {
            6 => 16,
            17 => 6,
            1 => 2,
            _ => return,
        };
    if place + 2 > f.len() {
        return;
    }
    f[place..place + 2].fill(0);
    let len = (f.len() - head) as u16;
    let false_head = if f[23] == 1 { vec![] } else { [&f[26..34], &[0, f[23]], &len.to_be_bytes()].concat() };
    let c = sum(&[&false_head, &f[head..]]);
    f[place..place + 2].copy_from_slice(&c);
}

/// Nenhuma sequência de chamadas de um programa pode derrubar o kernel.
#[test]
fn any_call_in_any_order_is_harmless() {
    const PLACES: [&str; 14] = [
        "127.0.0.1",
        "127.0.0.9",
        "0.0.0.0",
        "10.0.0.1",
        "10.0.0.2",
        "10.0.0.77",
        "255.255.255.255",
        "224.0.0.1",
        "::1",
        "::",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.2",
        "fe80::ff:fe00:2",
        "ff02::1",
    ];
    const SETTINGS: [Setting; 5] =
        [Setting::Reuse, Setting::Broadcast, Setting::NoDelay, Setting::KeepAlive, Setting::OnlyV6];
    let place = || {
        let ip: IpAddr = PLACES[random() as usize % PLACES.len()].parse().unwrap();
        SocketAddr::new(ip, [0, 7, 53, 53, 80, 80, 80, 65535][random() as usize % 8])
    };
    for round in 1..=100 {
        let mut p = Pair::new(round * 77, 50, 50);
        let mut open: [Vec<SocketId>; 2] = [vec![], vec![]];
        for _ in 0..600 {
            let side = random() as usize % 2;
            let s = if side == 0 { &mut p.a } else { &mut p.b };
            let all = &mut open[side];
            let id = if all.is_empty() { SocketId(random() as u32) } else { all[random() as usize % all.len()] };
            let mut buf = [0; 3000];
            let n = random() as usize % buf.len();
            match random() % 16 {
                0 | 1 if all.len() < 12 => {
                    let space = (random() % 3) as u32;
                    all.extend(s.open(space, random() % 2 == 0, random() % 2 == 0));
                }
                0 => {
                    all.retain(|&o| o != id);
                    s.close(id);
                }
                1 | 2 => drop(s.bind(id, place())),
                3 | 4 => drop(s.connect(id, (random() % 9 != 0).then(place))),
                5 => drop(s.listen(id, random() as usize % 9)),
                6 => all.extend(s.accept(id).map(|a| a.0)),
                7 | 8 => drop(s.send(id, &buf[..n], (random() % 2 == 0).then(place))),
                9 | 10 => drop(s.receive_from(id, &mut buf[..n], random() % 4 == 0)),
                11 => drop(s.shutdown(id, random() % 2 == 0, random() % 2 == 0)),
                12 => s.set(id, SETTINGS[random() as usize % 5], random() % 2 == 0),
                13 => {
                    let _ = (s.status(id), s.local(id), s.peer(id), s.take_error(id));
                }
                14 => drop(s.resolve((random() % 2) as u32, ["localhost", "a.b", "", "10.0.0.2"][n % 4], n % 5 == 0)),
                _ => p.step(),
            }
        }
        for (s, all) in [(&mut p.a, &open[0]), (&mut p.b, &open[1])] {
            all.iter().for_each(|&id| s.close(id));
        }
    }
}
