use crate::*;
use std::collections::BTreeMap;

const SIZE: usize = 72 << 20;

fn volume() -> Volume<RamDisk> {
    let mut d = RamDisk(vec![0; SIZE]);
    format(&mut d, b"FUSAO DADOS", 1234, 2048).unwrap();
    let mut v = Volume::mount(d).unwrap();
    v.set_time(1_700_000_000);
    v
}

const NEW: OpenOptions = OpenOptions { create: true, exclusive: true, truncate: false, write: true };
const OLD: OpenOptions = OpenOptions { create: false, exclusive: false, truncate: false, write: true };

fn put(v: &mut Volume<RamDisk>, p: &str, data: &[u8]) {
    let id = v.open(p, OpenOptions { create: true, exclusive: false, truncate: true, write: true }).unwrap();
    v.write_at(id, 0, data).unwrap();
    v.close(id);
}
fn read(v: &mut Volume<RamDisk>, p: &str) -> Vec<u8> {
    let id = v.open(p, OLD).unwrap();
    let mut b = vec![0; v.info(id).unwrap().size as usize];
    assert_eq!(v.read_at(id, 0, &mut b), Ok(b.len()));
    v.close(id);
    b
}
fn list(v: &mut Volume<RamDisk>, p: &str) -> Vec<String> {
    let id = v.open(p, OLD).unwrap();
    let mut at = 0;
    let mut out: Vec<_> = std::iter::from_fn(|| v.next_entry(id, &mut at).unwrap()).map(|e| e.name).collect();
    v.close(id);
    out.sort();
    out
}
fn remount(v: Volume<RamDisk>) -> Volume<RamDisk> {
    Volume::mount(v.into_device()).unwrap()
}

#[test]
fn names_and_case() {
    let mut v = volume();
    let long = "Relatório anual com um nome bem comprido é este aqui.txt";
    for (i, n) in
        [long, "RELATO~1.TXT", "a.b.c", "README", "日本語.md", ".oculto", "x".repeat(255).as_str()].iter().enumerate()
    {
        put(&mut v, &format!("/{n}"), &[i as u8]);
    }
    let mut v = remount(v);
    assert_eq!(read(&mut v, "/RELATÓRIO anual com um nome bem comprido É ESTE aqui.TXT"), [0]);
    assert_eq!(read(&mut v, "/relato~1.txt"), [1]);
    assert_eq!(read(&mut v, "/readme"), [3]);
    assert_eq!(list(&mut v, "/").len(), 7);
    assert_eq!(v.open("/README", NEW), Err(FsError::Exists));
    for bad in ["/a:b", "/fim.", "/fim ", "/a*", "/\u{1}", &format!("/{}", "y".repeat(256))] {
        assert_eq!(v.open(bad, NEW), Err(FsError::InvalidName), "{bad}");
    }
    assert_eq!(v.stat("/README").unwrap().modified, 1_700_000_000);
}

/// `README.TXT` com a marca de minúsculas do Windows aparece como `readme.txt`.
#[test]
fn lowercase_flags() {
    let mut v = volume();
    put(&mut v, "/README.TXT", b"x");
    let mut d = v.into_device();
    let at = d.0.windows(11).position(|w| w == b"README  TXT").unwrap();
    for (flags, name) in [(8, "readme.TXT"), (16, "README.txt"), (24, "readme.txt")] {
        d.0[at + 12] = flags;
        let mut v = Volume::mount(d).unwrap();
        assert_eq!(list(&mut v, "/"), [name]);
        d = v.into_device();
    }
    let mut v = Volume::mount(d).unwrap();
    v.rename("/readme.txt", "/README.TXT", false).unwrap();
    assert_eq!(list(&mut v, "/"), ["README.TXT"]);
}

#[test]
fn directories() {
    let mut v = volume();
    v.create_dir("/a").unwrap();
    v.create_dir("/a/b").unwrap();
    assert_eq!(v.create_dir("/A"), Err(FsError::Exists));
    assert_eq!(v.create_dir("/nada/b"), Err(FsError::NotFound));
    put(&mut v, "/a/b/f", b"oi");
    assert_eq!(v.create_dir("/a/b/f/g"), Err(FsError::NotDirectory));
    assert_eq!(v.remove_dir("/a"), Err(FsError::NotEmpty));
    assert_eq!(v.remove_file("/a", false), Err(FsError::IsDirectory));
    // Mover para dentro de si mesma é impossível; para fora, leva o conteúdo.
    assert_eq!(v.rename("/a", "/a/b/c", false), Err(FsError::Busy));
    v.create_dir("/z").unwrap();
    v.rename("/a/b", "/z/b2", false).unwrap();
    assert_eq!(read(&mut v, "/z/b2/f"), b"oi");
    assert_eq!(v.rename("/z", "/z/b2/x", false), Err(FsError::Busy));
    assert_eq!(list(&mut v, "/a"), [""; 0]);
    v.remove_dir("/a").unwrap();
    // Muitos itens obrigam a pasta a crescer.
    for i in 0..300 {
        put(&mut v, &format!("/z/arquivo número {i}"), &[]);
    }
    assert_eq!(list(&mut v, "/z").len(), 301);
}

#[test]
fn rename_and_unlink_while_open() {
    let mut v = volume();
    put(&mut v, "/um", b"1");
    put(&mut v, "/dois", b"22");
    let free = v.space().unwrap().1;
    assert_eq!(v.rename("/um", "/dois", false), Err(FsError::Exists));
    let open = v.open("/dois", OLD).unwrap();
    v.rename("/um", "/dois", true).unwrap();
    assert_eq!(read(&mut v, "/dois"), b"1");
    // Quem tinha o antigo aberto continua com ele, até fechar.
    assert_ne!(v.info(open).unwrap().id, v.stat("/dois").unwrap().id);
    let mut b = [0; 2];
    v.read_at(open, 0, &mut b).unwrap();
    assert_eq!(&b, b"22");
    v.write_at(open, 2, b"3").unwrap();
    v.close(open);
    assert_eq!(v.space().unwrap().1, free + 1024);
    v.rename("/dois", "/DOIS", false).unwrap();
    assert_eq!(list(&mut v, "/"), ["DOIS"]);
    let open = v.open("/dois", OLD).unwrap();
    assert_eq!(v.remove_file("/dois", true), Err(FsError::Busy));
    v.close(open);
    v.remove_file("/dois", true).unwrap();
    assert_eq!(v.stat("/dois"), Err(FsError::NotFound));
}

#[test]
fn fills_up_and_recovers() {
    let mut v = volume();
    let (_, free) = v.space().unwrap();
    let id = v.open("/cheio", NEW).unwrap();
    assert_eq!(v.set_len(id, free + 1), Err(FsError::NoSpace));
    v.set_len(id, free).unwrap();
    assert_eq!(v.space().unwrap().1, 0);
    assert_eq!(v.write_at(id, free, &[1]), Err(FsError::NoSpace));
    assert_eq!(v.create_dir("/x"), Err(FsError::NoSpace));
    v.set_len(id, 0).unwrap();
    assert_eq!(v.space().unwrap().1, free);
    assert_eq!(v.write_at(id, u64::from(u32::MAX), &[1]), Err(FsError::TooLarge));
}

/// Milhares de operações ao acaso, comparadas com um modelo em memória. Com
/// `FUSAO_IMG`, grava o volume final para conferência por ferramentas externas.
#[test]
fn matches_model() {
    let mut v = volume();
    let start = v.space().unwrap().1;
    for d in ["/d0", "/d1", "/d2"] {
        v.create_dir(d).unwrap();
    }
    let mut model: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut seed = 42u64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    for step in 0..6000 {
        let p = format!("/d{}/arquivo longo {}.dat", rnd(3), rnd(12));
        let q = format!("/d{}/arquivo longo {}.dat", rnd(3), rnd(12));
        match rnd(8) {
            0..=3 => {
                let old = model.entry(p.clone()).or_default();
                let at = rnd(old.len() + 3000);
                let data: Vec<u8> = (0..rnd(9000)).map(|i| (i + step) as u8).collect();
                let id = v.open(&p, OpenOptions { create: true, ..OLD }).unwrap();
                v.write_at(id, at as u64, &data).unwrap();
                v.close(id);
                if !data.is_empty() {
                    old.resize(old.len().max(at + data.len()), 0);
                    old[at..at + data.len()].copy_from_slice(&data);
                }
            }
            4 => {
                if let Some(old) = model.get_mut(&p) {
                    let len = rnd(old.len() + 5000);
                    let id = v.open(&p, OLD).unwrap();
                    v.set_len(id, len as u64).unwrap();
                    v.close(id);
                    old.resize(len, 0);
                }
            }
            5 => assert_eq!(v.remove_file(&p, false).is_ok(), model.remove(&p).is_some()),
            6 => {
                let ok = v.rename(&p, &q, true).is_ok();
                assert_eq!(ok, model.contains_key(&p));
                if ok {
                    let data = model.remove(&p).unwrap();
                    model.insert(q, data);
                }
            }
            _ => {
                if let Some(old) = model.get(&p) {
                    assert_eq!(read(&mut v, &p), *old);
                }
            }
        }
    }
    v.sync().unwrap();
    let mut v = remount(v);
    for (p, data) in &model {
        assert_eq!(read(&mut v, p), *data);
    }
    if let Ok(path) = std::env::var("FUSAO_IMG") {
        let d = v.into_device();
        std::fs::write(path, &d.0).unwrap();
        v = Volume::mount(d).unwrap();
    }
    for p in model.keys() {
        v.remove_file(p, true).unwrap();
    }
    for d in ["/d0", "/d1", "/d2"] {
        v.remove_dir(d).unwrap();
    }
    assert_eq!(v.space().unwrap().1, start, "blocos perdidos");
}

/// Um disco estragado pode dar erro, mas nunca travar nem causar pânico.
#[test]
fn corrupted_volume_never_panics() {
    let mut v = volume();
    v.create_dir("/d").unwrap();
    for i in 0..20 {
        put(&mut v, &format!("/d/nome longo {i}"), &vec![i; 5000]);
    }
    let good = v.into_device().0;
    let fat = 32 * SECTOR;
    let fat_size = u32::from_le_bytes(good[36..40].try_into().unwrap()) as usize * SECTOR;
    let data = fat + 2 * fat_size;
    let mut seed = 7u64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    let mut disk = RamDisk(good.clone());
    for _ in 0..400 {
        let mut touched = vec![];
        for _ in 0..1 + rnd(6) {
            let at = match rnd(3) {
                0 => rnd(90),
                1 => fat + rnd(600),
                _ => data + rnd(6000),
            };
            disk.0[at] = rnd(256) as u8;
            touched.push(at);
        }
        if let Ok(mut v) = Volume::mount(disk) {
            if let Ok(id) = v.open("/d", OLD) {
                let mut at = 0;
                while let Ok(Some(e)) = v.next_entry(id, &mut at) {
                    if let Ok(f) = v.open(&format!("/d/{}", e.name), OLD) {
                        let _ = v.read_at(f, 0, &mut [0; 6000]);
                        v.close(f);
                    }
                }
                v.close(id);
            }
            let _ = v.remove_file("/d/nome longo 3", false);
            let _ = v.create_dir("/d/nova");
            let _ = v.rename("/d", "/e", false);
            disk = v.into_device();
        } else {
            disk = RamDisk(vec![]);
        }
        // Restaura só a parte com metadados; o resto quase não muda.
        disk.0.resize(good.len(), 0);
        let end = data + (1 << 20);
        disk.0[..end].copy_from_slice(&good[..end]);
    }
}

/// Disco que anota cada escrita, para refazer o estado em qualquer ponto.
struct Journal(RamDisk, Vec<(u64, Vec<u8>)>);
impl Device for Journal {
    fn sectors(&self) -> u64 {
        self.0.sectors()
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), FsError> {
        self.0.read(sector, buf)
    }
    fn write(&mut self, sector: u64, data: &[u8]) -> Result<(), FsError> {
        self.1.extend(data.chunks(SECTOR).zip(sector..).map(|(d, s)| (s, d.to_vec())));
        self.0.write(sector, data)
    }
    fn flush(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}

/// Desligar depois de qualquer setor gravado não estraga os outros arquivos, nem na
/// hora nem depois que o espaço livre volta a ser usado.
#[test]
fn power_loss_at_any_write() {
    let mut v = volume();
    v.create_dir("/d").unwrap();
    // Blocos livres espalhados, para as correntes saltarem.
    for i in 0..300 {
        put(&mut v, &format!("/d/{i}"), &[1; 700]);
    }
    for i in (0..300).step_by(2) {
        v.remove_file(&format!("/d/{i}"), false).unwrap();
    }
    let safe: Vec<u8> = (0..150_000u32).map(|i| (i / 7) as u8).collect();
    put(&mut v, "/seguro", &safe);
    let mut now = v.into_device();
    let mut v = Volume::mount(Journal(RamDisk(now.0.clone()), Vec::new())).unwrap();
    let id = v.open("/novo", NEW).unwrap();
    v.write_at(id, 0, &[2; 250_000]).unwrap();
    v.set_len(id, 100_000).unwrap();
    v.set_len(id, 160_000).unwrap();
    v.close(id);
    v.create_dir("/e").unwrap();
    v.rename("/novo", "/e/novo", false).unwrap();
    v.remove_file("/e/novo", false).unwrap();
    let log = v.into_device().1;
    assert!(log.len() < 2000, "{} setores", log.len());
    for (step, (sector, data)) in log.iter().enumerate() {
        now.write(*sector, data).unwrap();
        if step % 7 != 0 {
            continue;
        }
        let mut v = Volume::mount(RamDisk(now.0.clone())).unwrap();
        put(&mut v, "/outro", &[9; 900_000]);
        assert_eq!(read(&mut v, "/outro"), [9; 900_000], "setor {step}");
        assert_eq!(read(&mut v, "/seguro"), safe, "setor {step}");
        assert_eq!(list(&mut v, "/d").len(), 150);
        assert_eq!(read(&mut v, "/d/299"), [1; 700]);
        for p in ["/novo", "/e/novo"] {
            if v.stat(p).is_ok() {
                read(&mut v, p);
            }
        }
    }
}
