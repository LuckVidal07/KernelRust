use crate::*;
use fs::{Files, FsError, OpenOptions, RamDisk, Volume};
use std::cell::RefCell;
use std::sync::Arc;

type Seen = RefCell<Vec<(String, Access)>>;
impl view::Notes for &Seen {
    fn refused(&self, path: &str, access: Access) {
        self.borrow_mut().push((path.into(), access));
    }
}

const READ: OpenOptions = OpenOptions { create: false, exclusive: false, truncate: false, write: false };
const WRITE: OpenOptions = OpenOptions { write: true, ..READ };
const NEW: OpenOptions = OpenOptions { create: true, ..WRITE };

fn disk() -> Volume<RamDisk> {
    let mut d = RamDisk(vec![0; 72 << 20]);
    fs::format(&mut d, b"FUSAO DADOS", 1234, 2048).unwrap();
    let mut v = Volume::mount(d).unwrap();
    let folders = ["/prog", "/prog/sub", "/outro", "/tmp", "/documentos", "/sandbox", "/sistema", "/windows", "/fotos"];
    for f in folders {
        v.create_dir(f).unwrap();
    }
    for p in ["prog.exe", "outro", "sandbox"] {
        v.create_dir(&format!("/sandbox/{p}")).unwrap();
        v.create_dir(&format!("/sandbox/{p}/tmp")).unwrap();
        v.create_dir(&format!("/sandbox/{p}/usuario")).unwrap();
    }
    v.create_dir("/sandbox/prog").unwrap();
    v.create_dir("/sandbox/prog/tmp").unwrap();
    v.create_dir("/sandbox/prog/usuario").unwrap();
    for f in ["/prog/p.exe", "/outro/o.exe", "/tmp/x", "/documentos/carta.txt", "/sistema/permissoes.txt", "/segredo"] {
        let id = v.open(f, NEW).unwrap();
        v.write_at(id, 0, f.as_bytes()).unwrap();
        v.close(id);
    }
    v
}

fn text<F: Files>(v: &mut F, path: &str) -> Result<String, FsError> {
    let id = v.open(path, READ)?;
    let mut b = [0; 100];
    let n = v.read_at(id, 0, &mut b)?;
    v.close(id);
    Ok(String::from_utf8(b[..n].into()).unwrap())
}
fn names<F: Files>(v: &mut F, path: &str) -> Vec<String> {
    let id = v.open(path, READ).unwrap();
    let mut at = 0;
    let mut out: Vec<_> = std::iter::from_fn(|| v.next_entry(id, &mut at).unwrap()).map(|e| e.name).collect();
    v.close(id);
    out.sort();
    out
}
fn view<'a>(app: &str, rules: &str, seen: &'a Seen) -> View<Volume<RamDisk>, &'a Seen> {
    let mut files = disk();
    let space = Space::new(app, &Rules::parse(rules), &mut files);
    View { space: Some(Arc::new(space)), files, notes: seen }
}

#[test]
fn sees_only_its_own() {
    let seen = Seen::default();
    let mut v = view("/prog", "", &seen);
    assert_eq!(names(&mut v, "/"), ["prog", "tmp", "users", "windows"]);
    assert_eq!(names(&mut v, "/USERS"), ["usuario"]);
    assert_eq!(names(&mut v, "/tmp"), [""; 0]);
    assert_eq!(text(&mut v, "/Prog/P.EXE").unwrap(), "/prog/p.exe");
    assert!(seen.borrow().is_empty());
    for hidden in ["/segredo", "/documentos/carta.txt", "/outro/o.exe", "/tmp/x"] {
        assert_eq!(text(&mut v, hidden), Err(FsError::NotFound), "{hidden}");
        assert_eq!(v.stat(hidden), Err(FsError::NotFound));
        assert_eq!(v.remove_file(hidden, false), Err(FsError::NotFound));
        assert_eq!(v.rename(hidden, "/tmp/meu", true), Err(FsError::NotFound));
    }
    // As reservadas nem viram aviso.
    assert!(seen.borrow().iter().all(|s| !s.0.starts_with("/tmp")));
    seen.borrow_mut().clear();
    for reserved in ["/sandbox", "/sandbox/outro/tmp", "/SISTEMA/permissoes.txt"] {
        assert_eq!(v.stat(reserved), Err(FsError::NotFound));
    }
    assert!(seen.borrow().is_empty());
}

#[test]
fn own_folders_are_private() {
    let seen = Seen::default();
    let mut v = view("/prog", "", &seen);
    let id = v.open("/tmp/meu", NEW).unwrap();
    v.write_at(id, 0, b"oi").unwrap();
    v.close(id);
    v.create_dir("/users/usuario/pasta").unwrap();
    v.rename("/tmp/meu", "/Users/Usuario/pasta/meu", false).unwrap();
    assert_eq!(text(&mut v, "/users/usuario/pasta/meu").unwrap(), "oi");
    assert_eq!(text(&mut v.files, "/sandbox/prog/usuario/pasta/meu").unwrap(), "oi");
    assert_eq!(v.files.stat("/tmp/meu"), Err(FsError::NotFound));
    // As pastas em si ficam onde estão.
    for own in ["/tmp", "/users/usuario", "/users", "/"] {
        assert_eq!(v.remove_dir(own), Err(FsError::Denied), "{own}");
        assert_eq!(v.rename(own, "/tmp/y", false), Err(FsError::Denied));
        assert_eq!(v.create_dir(own), Err(FsError::Exists));
    }
    assert_eq!(v.rename("/users/usuario/pasta", "/tmp", true), Err(FsError::Denied));
}

#[test]
fn own_program_and_system_are_read_only() {
    let seen = Seen::default();
    let mut v = view("/prog", "gravar\t/prog\t/windows\n", &seen);
    assert_eq!(v.open("/prog/p.exe", WRITE), Err(FsError::Denied));
    assert_eq!(v.open("/prog/p.exe", OpenOptions { truncate: true, ..READ }), Err(FsError::Denied));
    assert_eq!(v.open("/prog/novo", NEW), Err(FsError::Denied));
    assert_eq!(v.open("/prog/nada", WRITE), Err(FsError::NotFound));
    assert_eq!(v.open("/novo", NEW), Err(FsError::Denied));
    assert_eq!(v.open("/windows/novo", NEW), Err(FsError::Denied));
    assert_eq!(v.create_dir("/windows/x"), Err(FsError::Denied));
    assert_eq!(v.remove_file("/prog/p.exe", false), Err(FsError::Denied));
    assert_eq!(v.rename("/prog/p.exe", "/tmp/p.exe", false), Err(FsError::Denied));
    assert_eq!(v.rename("/prog/sub", "/tmp/sub", false), Err(FsError::Denied));
    assert_eq!(v.set_modified("/prog/p.exe", 5), Err(FsError::Denied));
    // Abrir com "criar" algo que já existe, só para ler, é permitido.
    let id = v.open("/prog/p.exe", OpenOptions { create: true, ..READ }).unwrap();
    v.close(id);
    let exclusive = OpenOptions { create: true, exclusive: true, ..READ };
    assert_eq!(v.open("/prog/p.exe", exclusive), Err(FsError::Exists));
    assert!(seen.borrow().contains(&("/novo".into(), Access::Write)));
    assert!(!seen.borrow().iter().any(|s| s.0.starts_with("/windows")));
}

#[test]
fn granted_folders() {
    let seen = Seen::default();
    let rules = "ler\t/PROG\t/documentos\ngravar\t/prog\t/fotos\nlixo\nler\t/outro\t/segredo\ngravar\t/prog\t/some/a/b";
    let mut v = view("/prog", rules, &seen);
    assert_eq!(text(&mut v, "/documentos/carta.txt").unwrap(), "/documentos/carta.txt");
    assert_eq!(v.remove_file("/documentos/carta.txt", false), Err(FsError::Denied));
    assert_eq!(v.rename("/documentos/carta.txt", "/fotos/c", false), Err(FsError::Denied));
    let id = v.open("/fotos/f", NEW).unwrap();
    v.close(id);
    assert_eq!(names(&mut v.files, "/fotos"), ["f"]);
    assert_eq!(v.rename("/fotos", "/tmp/f", false), Err(FsError::Denied));
    assert_eq!(v.stat("/segredo"), Err(FsError::NotFound));
    // O que não existe não aparece, mas o caminho até lá aparece.
    assert_eq!(names(&mut v, "/some/a"), [""; 0]);
    assert_eq!(names(&mut v, "/"), ["documentos", "fotos", "prog", "some", "tmp", "users", "windows"]);
}

#[test]
fn whole_disk_does_not_reach_reserved_folders() {
    let seen = Seen::default();
    let mut v = view("/prog", "gravar\t/prog\t/", &seen);
    assert_eq!(text(&mut v, "/segredo").unwrap(), "/segredo");
    v.remove_file("/segredo", false).unwrap();
    // Continua com a própria pasta temporária, e o sistema continua só de leitura.
    assert_eq!(v.stat("/tmp/x"), Err(FsError::NotFound));
    assert_eq!(v.create_dir("/windows/x"), Err(FsError::Denied));
    for p in ["/sistema", "/Sistema/permissoes.txt", "/sandbox/outro", "/sistema/novo"] {
        assert_eq!(v.stat(p), Err(FsError::NotFound), "{p}");
        assert_eq!(v.rename(p, "/x", false), Err(FsError::NotFound));
        assert_eq!(v.rename("/fotos", p, true), Err(FsError::Denied));
        assert_eq!(v.create_dir(p), Err(FsError::Denied));
        assert!(v.open(p, NEW).is_err());
    }
    // Uma permissão antiga para uma pasta reservada não vale nada.
    let mut v = view("/prog", "gravar\t/prog\t/sandbox\nler\t/prog\t/sistema/permissoes.txt", &seen);
    assert_eq!(v.stat("/sandbox/outro"), Err(FsError::NotFound));
    assert_eq!(v.stat("/sistema/permissoes.txt"), Err(FsError::NotFound));
}

#[test]
fn programs_and_private_names() {
    for (path, app) in [
        ("/py/python.exe", "/py"),
        ("/py/DLLs/x.exe", "/py/DLLs"),
        ("/cmake/bin/cmake.exe", "/cmake"),
        ("/a/b/Bin/x", "/a/b"),
        ("/solto.exe", "/solto.exe"),
        ("/documentos/x.exe", "/documentos/x.exe"),
        ("/Documentos/bin/x", "/Documentos/bin"),
        ("/tmp/x", "/tmp/x"),
        ("/bin/ola", "/bin/ola"),
        ("/windows/system32/ola.exe", "/windows/system32/ola.exe"),
    ] {
        assert_eq!(app_of(path), app);
    }
    let n = |a| private_name(a).unwrap();
    assert_eq!(n("/A/b"), "a%2fb");
    assert_ne!(n("/a/b"), n("/a%2fb"));
    assert_ne!(n("/a/.b"), n("/a/b"));
    assert_eq!(private_name(&format!("/{}", "x".repeat(300))), None);
    assert_eq!(inside("/a/b/c", "/A/B"), Some("c"));
    assert_eq!(inside("/ab", "/a"), None);
    assert_eq!(inside("/a", "/a/b"), None);
}

#[test]
fn rules_round_trip() {
    let mut r = Rules::default();
    assert!(r.allow("/py", Access::Read, "/a pasta"));
    assert!(r.allow("/py", Access::Write, "/A Pasta"));
    assert!(r.allow("/x", Access::Read, "/"));
    assert!(!r.allow("/x", Access::Read, "/a\nler\t/x\t/b"));
    assert!(!r.allow("py", Access::Read, "/b"));
    assert!(r.allow_video("/py") && !r.allow_video("x\ty"));
    assert!(r.allow_network("/py") && !r.allow_network("py"));
    assert_eq!(Rules::parse(&r.text()), r);
    assert!(r.network("/PY") && !r.network("/x") && r.block_network("/py") && !r.network("/py"));
    assert!(r.video("/PY") && !r.video("/x") && r.block_video("/py") && !r.video("/py"));
    assert_eq!(r.of("/PY").count(), 1);
    assert_eq!(r.paths[0].access, Access::Write);
    assert!(r.block("/py", "/a pasta") && !r.block("/py", "/a pasta"));
    assert_eq!(Rules::parse("tudo\t/a\t/b\nler\t/a\nler\t/a\t/b\tx\ngravar\ta\t/b"), Rules::default());
}

#[test]
fn random_paths_never_escape() {
    // Um programa que tenta nomes e operações ao acaso não muda nada fora do que é dele.
    let seen = Seen::default();
    let mut v = view("/prog", "ler\t/prog\t/documentos\ngravar\t/prog\t/fotos", &seen);
    let names = [
        "tmp",
        "users",
        "usuario",
        "sandbox",
        "prog",
        "outro",
        "sistema",
        "fotos",
        "..",
        ".",
        "x",
        "Fotos",
        "documentos",
        "p.exe",
        "segredo",
        "windows",
        "bin",
        "o.exe",
        "carta.txt",
        "permissoes.txt",
    ];
    let mut seed = 88_172_645_463_325_252u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 9) as usize % n
    };
    for _ in 0..20_000 {
        let mut path = || (0..1 + next(4)).fold(String::from("/"), |p, _| fs::path::join(&p, names[next(names.len())]));
        let (a, b) = (path(), path());
        match next(7) {
            0 => {
                if let Ok(id) = v.open(&a, NEW) {
                    let _ = v.write_at(id, 0, b"mudou");
                    v.close(id);
                }
            }
            1 => _ = v.create_dir(&a),
            2 => _ = v.remove_dir(&a),
            3 => _ = v.remove_file(&a, false),
            4 => _ = v.rename(&a, &b, true),
            5 => _ = v.set_modified(&a, 1),
            _ => {
                if let Ok(t) = text(&mut v, &a) {
                    assert!(["mudou", "/prog/p.exe", "/documentos/carta.txt", ""].contains(&t.as_str()), "{a}: {t}");
                }
            }
        }
    }
    let mut d = v.files;
    for f in ["/prog/p.exe", "/outro/o.exe", "/tmp/x", "/documentos/carta.txt", "/sistema/permissoes.txt", "/segredo"] {
        assert_eq!(text(&mut d, f).unwrap(), f);
    }
    let mut root = names_of(&mut d);
    root.sort();
    let expected = ["documentos", "fotos", "outro", "prog", "sandbox", "segredo", "sistema", "tmp", "windows"];
    assert_eq!(root, expected);
}
fn names_of(d: &mut Volume<RamDisk>) -> Vec<String> {
    names(d, "/")
}
