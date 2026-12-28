extern crate std;
use super::*;
use std::vec;

fn path(s: &str) -> Path {
    split(&text(s))
}
/// Grava como a DLL: aplica pelo diário e guarda os bytes.
fn write(h: &mut Hive, file: &mut Vec<u8>, p: &str, c: Change) {
    let r = encode(&path(p), 7, c);
    file.truncate(h.len());
    file.extend(&r);
    h.replay(&r);
    assert_eq!(h.len(), file.len());
}
fn load(file: &[u8]) -> Hive {
    let mut h = Hive::open(&file[..HEADER]).unwrap();
    h.replay(&file[HEADER..]);
    h
}
fn get(h: &Hive, p: &str, v: &str) -> Option<Vec<u8>> {
    h.root().find(&path(p))?.value(&text(v)).map(|v| v.data.clone())
}
fn set<'a>(name: &'a [u16], data: &'a [u8]) -> Change<'a> {
    Change::Set { name, kind: BINARY, data }
}
fn sample() -> (Hive, Vec<u8>) {
    let mut file = header(1);
    let mut h = load(&file);
    let (a, b) = (text("Ação"), text("b"));
    write(&mut h, &mut file, r"User\x\Um", set(&a, &[1, 2]));
    write(&mut h, &mut file, r"User\x\um\Dois", set(&b, &[3]));
    write(&mut h, &mut file, r"User\x\UM", set(&text("AÇÃO"), &[9; 40]));
    (h, file)
}

#[test]
fn names_ignore_case_and_keep_the_first_spelling() {
    let (h, _) = sample();
    assert_eq!(get(&h, r"USER\X\\um\", "ação"), Some(vec![9; 40]));
    let um = h.root().find(&path(r"user\x\um")).unwrap();
    assert_eq!((um.values.len(), um.name.clone(), um.values[0].name.clone()), (1, text("Um"), text("Ação")));
}

#[test]
fn reading_the_file_gives_the_same_tree() {
    let (_, file) = sample();
    let h = load(&file);
    assert_eq!(h.len(), file.len());
    assert_eq!(get(&h, r"user\x\um\dois", "B"), Some(vec![3]));
}

#[test]
fn delete_and_unset() {
    let (mut h, mut file) = sample();
    write(&mut h, &mut file, r"user\x\um", Change::Unset { name: &text("ação") });
    assert_eq!(get(&h, r"user\x\um", "ação"), None);
    write(&mut h, &mut file, r"user\x\um", Change::Delete);
    // Apagar o que não existe não muda nada.
    write(&mut h, &mut file, r"user\x\um", Change::Delete);
    write(&mut h, &mut file, r"user\nada", Change::Unset { name: &[] });
    for h in [h, load(&file)] {
        assert!(h.root().find(&path(r"user\x\um")).is_none() && h.root().find(&path(r"user\x")).is_some());
    }
}

#[test]
fn interrupted_write_loses_only_the_last_change() {
    let (_, file) = sample();
    let whole = load(&file).len();
    let mut previous = HEADER;
    for cut in HEADER..whole {
        let h = load(&file[..cut]);
        assert!(h.len() <= cut && h.len() >= previous);
        previous = h.len();
    }
    // Um byte trocado em qualquer lugar não passa pela conferência nem derruba a leitura.
    for at in HEADER..whole {
        let mut bad = file.clone();
        bad[at] ^= 0x55;
        assert!(load(&bad).len() <= at);
    }
    // A gravação seguinte entra no lugar do resto.
    let mut cut = file[..whole - 1].to_vec();
    let mut h = load(&cut);
    write(&mut h, &mut cut, r"User\depois", Change::Create);
    assert!(load(&cut).root().find(&path(r"user\depois")).is_some());
}

#[test]
fn another_program_sees_only_what_was_added() {
    let (mut h, mut file) = sample();
    let mut other = load(&file);
    write(&mut h, &mut file, r"User\x\novo", set(&[], b"oi"));
    assert!(other.same(&file[..HEADER]));
    let from = other.len();
    other.replay(&file[from..]);
    assert_eq!(get(&other, r"user\x\novo", ""), Some(b"oi".to_vec()));
}

#[test]
fn rewriting_keeps_everything() {
    let (mut h, mut file) = sample();
    write(&mut h, &mut file, r"Machine\Software\Policies", Change::Delete);
    for i in 0..60_000u32 {
        write(&mut h, &mut file, r"user\x\conta", set(&text("n"), &i.to_le_bytes()));
    }
    assert!(h.bloated());
    let new = h.rewrite(2);
    assert!(new.len() < file.len() / 4 && !h.bloated() && !h.same(&file[..HEADER]) && h.same(&new[..HEADER]));
    let again = load(&new);
    assert_eq!(again.len(), h.len());
    assert_eq!(get(&again, r"user\x\conta", "N"), Some(59_999u32.to_le_bytes().to_vec()));
    assert_eq!(get(&again, r"user\x\um", "ação"), Some(vec![9; 40]));
    // O que já vinha com o sistema continua, menos o que foi apagado.
    assert!(again.root().find(&path(r"machine\software\policies")).is_none());
    assert!(get(&again, r"machine\software\microsoft\windows nt\currentversion", "ProductName").is_some());
}

#[test]
fn other_files_are_refused() {
    assert!(Hive::open(b"").is_none() && Hive::open(&[0; HEADER]).is_none());
    let mut h = header(1);
    h[8] = 99;
    assert!(Hive::open(&h).is_none());
}

#[test]
fn user_classes_come_before_the_machine_ones() {
    let mut file = header(1);
    let mut h = load(&file);
    let txt = path(r"Machine\Software\Classes\.txt");
    assert_eq!(h.resolve(txt.clone()), txt);
    write(&mut h, &mut file, &std::format!(r"User\{USER}\Software\Classes\.TXT"), Change::Create);
    assert_eq!(h.resolve(txt)[0], text("User"));
    let other = path(r"Machine\Software\Policies");
    assert_eq!(h.resolve(other.clone()), other);
}
