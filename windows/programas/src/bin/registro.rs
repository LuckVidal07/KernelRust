//! Confere o registro, e serve para olhar e mudar o dele: `registro teste`, ou
//! `registro contar`, que soma um a um número guardado e o mostra.

#![no_std]
#![no_main]
#[macro_use]
extern crate alloc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ptr::{null, null_mut};
use programas_windows::*;

fn quit() -> ! {
    // SAFETY: não retorna.
    unsafe { ExitProcess(1) }
}
/// Encerra com erro, dizendo a linha, se a condição não valer.
macro_rules! check {
    ($ok:expr) => {
        if !$ok {
            println!("registro.exe: falhou na linha {}", line!());
            quit();
        }
    };
    ($a:expr, $b:expr) => {
        let (a, b) = ($a, $b);
        if a != b {
            println!("registro.exe: linha {}: veio {a:?}, e não {b:?}", line!());
            quit();
        }
    };
}

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        key: usize,
        sub: *const u16,
        reserved: u32,
        class: usize,
        options: u32,
        access: u32,
        security: usize,
        out: *mut usize,
        new: *mut u32,
    ) -> u32;
    fn RegOpenKeyExW(key: usize, sub: *const u16, options: u32, access: u32, out: *mut usize) -> u32;
    fn RegOpenKeyExA(key: usize, sub: *const u8, options: u32, access: u32, out: *mut usize) -> u32;
    fn RegCloseKey(key: usize) -> u32;
    fn RegSetValueExW(key: usize, name: *const u16, reserved: u32, kind: u32, data: *const u8, len: u32) -> u32;
    fn RegSetValueExA(key: usize, name: *const u8, reserved: u32, kind: u32, data: *const u8, len: u32) -> u32;
    fn RegQueryValueExW(
        key: usize,
        name: *const u16,
        reserved: usize,
        kind: *mut u32,
        out: *mut u8,
        cap: *mut u32,
    ) -> u32;
    fn RegQueryValueExA(
        key: usize,
        name: *const u8,
        reserved: usize,
        kind: *mut u32,
        out: *mut u8,
        cap: *mut u32,
    ) -> u32;
    fn RegGetValueW(
        key: usize,
        sub: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        out: *mut u8,
        cap: *mut u32,
    ) -> u32;
    fn RegEnumKeyExW(
        key: usize,
        i: u32,
        out: *mut u16,
        cap: *mut u32,
        reserved: usize,
        class: usize,
        class_cap: usize,
        time: *mut u64,
    ) -> u32;
    fn RegDeleteValueW(key: usize, name: *const u16) -> u32;
    fn RegDeleteKeyW(key: usize, sub: *const u16) -> u32;
    fn RegCopyTreeW(from: usize, sub: *const u16, to: usize) -> u32;
    fn RegDeleteTreeW(key: usize, sub: *const u16) -> u32;
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetDateFormatW(id: u32, flags: u32, t: *const [u16; 8], model: *const u16, out: *mut u16, cap: i32) -> i32;
    fn GetTimeFormatW(id: u32, flags: u32, t: *const [u16; 8], model: *const u16, out: *mut u16, cap: i32) -> i32;
    fn GetNumberFormatW(id: u32, flags: u32, n: *const u16, f: usize, out: *mut u16, cap: i32) -> i32;
    fn GetCurrencyFormatW(id: u32, flags: u32, n: *const u16, f: usize, out: *mut u16, cap: i32) -> i32;
}

const USER: usize = 0xffff_ffff_8000_0001;
const MACHINE: usize = 0x8000_0002;
const ALL: u32 = 0xf003f;
const NOT_FOUND: u32 = 2;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Key(usize);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: chave aberta por nós.
        check!(unsafe { RegCloseKey(self.0) }, 0);
    }
}
impl Key {
    fn create(root: usize, sub: &str) -> (Self, bool) {
        let (mut k, mut new) = (0, 0);
        // SAFETY: áreas locais, aqui e nas funções abaixo.
        let r = unsafe { RegCreateKeyExW(root, w(sub).as_ptr(), 0, 0, 0, ALL, 0, &mut k, &mut new) };
        check!(r, 0);
        (Self(k), new == 1)
    }
    fn open(root: usize, sub: &str) -> Result<Self, u32> {
        let mut k = 0;
        match unsafe { RegOpenKeyExW(root, w(sub).as_ptr(), 0, ALL, &mut k) } {
            0 => Ok(Self(k)),
            e => Err(e),
        }
    }
    fn set(&self, name: &str, kind: u32, data: &[u8]) {
        let r = unsafe { RegSetValueExW(self.0, w(name).as_ptr(), 0, kind, data.as_ptr(), data.len() as u32) };
        check!(r, 0);
    }
    fn get(&self, name: &str) -> Result<(u32, Vec<u8>), u32> {
        let (mut kind, mut len, mut out) = (0, 300, vec![0; 300]);
        match unsafe { RegQueryValueExW(self.0, w(name).as_ptr(), 0, &mut kind, out.as_mut_ptr(), &mut len) } {
            0 => {
                out.truncate(len as usize);
                Ok((kind, out))
            }
            e => Err(e),
        }
    }
    fn names(&self) -> Vec<String> {
        let mut all = vec![];
        loop {
            let (mut name, mut len) = ([0; 256], 256);
            match unsafe { RegEnumKeyExW(self.0, all.len() as u32, name.as_mut_ptr(), &mut len, 0, 0, 0, null_mut()) } {
                0 => all.push(String::from_utf16_lossy(&name[..len as usize])),
                259 => return all,
                e => {
                    check!(e, 0);
                }
            }
        }
    }
}
fn data(s: &str) -> Vec<u8> {
    w(s).into_iter().flat_map(u16::to_le_bytes).collect()
}

fn count() -> u32 {
    let (key, _) = Key::create(USER, r"Software\Fusao\Contador");
    let n = key.get("n").map_or(0, |(_, d)| u32::from_le_bytes(d.try_into().unwrap())) + 1;
    key.set("n", 4, &n.to_le_bytes());
    n
}

fn test() {
    const HOME: &str = r"Software\Fusao\Teste";
    // SAFETY: textos terminados em zero.
    _ = unsafe { RegDeleteTreeW(USER, w(HOME).as_ptr()) };
    let (key, new) = Key::create(USER, HOME);
    check!(new && !Key::create(USER, &HOME.to_uppercase()).1);

    // Tipos, valor padrão, nomes sem diferença de maiúsculas e tamanho insuficiente.
    key.set("Número", 4, &7u32.to_le_bytes());
    key.set("", 1, &data("padrão"));
    key.set("Pasta", 2, &data(r"%SystemRoot%\x"));
    check!(key.get("NÚMERO"), Ok((4, vec![7, 0, 0, 0])));
    check!(key.get(""), Ok((1, data("padrão"))));
    check!(key.get("nada"), Err(NOT_FOUND));
    let (mut small, mut len) = ([0u8; 2], 2);
    let r = unsafe { RegQueryValueExW(key.0, w("número").as_ptr(), 0, null_mut(), small.as_mut_ptr(), &mut len) };
    check!((r, len), (234, 4));

    // RegGetValue troca as variáveis e confere o tipo.
    let (mut out, mut len, mut kind) = ([0u8; 200], 200, 0);
    let get = |flags, out: &mut [u8; 200], len: &mut u32, kind: &mut u32| unsafe {
        RegGetValueW(USER, w(HOME).as_ptr(), w("Pasta").as_ptr(), flags, kind, out.as_mut_ptr(), len)
    };
    check!(get(0x10, &mut out, &mut len, &mut kind), 1630);
    len = 200;
    check!(get(2 | 4, &mut out, &mut len, &mut kind), 0);
    check!((kind, out[..len as usize].to_ascii_lowercase()), (1, data(r"c:\windows\x")));

    // As funções A gravam e leem os mesmos textos.
    // SAFETY: textos e áreas locais.
    unsafe {
        let text = "ação\0";
        check!(RegSetValueExA(key.0, c"a".as_ptr().cast(), 0, 1, text.as_ptr(), text.len() as u32), 0);
        check!(key.get("A"), Ok((1, data("ação"))));
        let (mut out, mut len) = ([0u8; 20], 20);
        check!(RegQueryValueExA(key.0, c"a".as_ptr().cast(), 0, null_mut(), out.as_mut_ptr(), &mut len), 0);
        check!(&out[..len as usize], text.as_bytes());
        let mut k = 0;
        check!(RegOpenKeyExA(USER, c"software\\fusao\\teste".as_ptr().cast(), 0, ALL, &mut k), 0);
        drop(Key(k));
    }

    // Chaves de dentro: em ordem, e só apagadas à força se não estiverem vazias.
    for name in ["b", "a", r"c\d"] {
        Key::create(key.0, name);
    }
    check!(key.names(), ["a", "b", "c"]);
    // Uma cópia, mesmo para dentro da própria chave, leva só o que havia antes dela.
    let (copied, _) = Key::create(key.0, r"b\cópia");
    // SAFETY: idem.
    unsafe {
        check!(RegCopyTreeW(USER, w(HOME).as_ptr(), copied.0), 0);
        check!((copied.names().len(), copied.get("número")), (3, key.get("número")));
        check!(RegDeleteTreeW(key.0, w(r"b\cópia").as_ptr()), 0);
    }
    drop(copied);
    // SAFETY: idem.
    unsafe {
        check!(RegDeleteKeyW(key.0, w("c").as_ptr()), 5);
        check!(RegDeleteTreeW(key.0, w("c").as_ptr()), 0);
        check!(RegDeleteKeyW(key.0, w("c").as_ptr()), NOT_FOUND);
        let (gone, _) = Key::create(key.0, "b");
        check!(RegDeleteKeyW(key.0, w("b").as_ptr()), 0);
        check!(gone.get("x"), Err(1018));
        check!(RegDeleteValueW(key.0, w("número").as_ptr()), 0);
        check!(RegDeleteValueW(key.0, null()), 0);
    }
    check!((key.get("número"), key.get("")), (Err(NOT_FOUND), Err(NOT_FOUND)));

    // O que já vem com o sistema.
    let version = Key::open(MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").unwrap();
    check!(version.get("CurrentBuildNumber"), Ok((1, data("19045"))));
    check!(matches!(Key::open(MACHINE, r"Software\Nada"), Err(NOT_FOUND)));
    let id = Key::open(MACHINE, r"Software\Microsoft\Cryptography").unwrap().get("MachineGuid").unwrap();
    check!(id.1.len(), 74);

    // Vários processos somando ao mesmo tempo: o que um grava o outro vê, sem perder nada.
    let mut children = [0; 3];
    for (i, c) in children.iter_mut().enumerate() {
        let line = w(&format!("registro.exe filho {i}"));
        let (mut startup, mut info) = ([0usize; 13], [0usize; 3]);
        startup[0] = size_of_val(&startup);
        // SAFETY: áreas locais nos formatos documentados.
        check!(unsafe { CreateProcessW(null(), line.as_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut info) } != 0);
        *c = info[0];
    }
    for c in children {
        let mut exit = 1;
        // SAFETY: processo iniciado por nós.
        unsafe {
            WaitForSingleObject(c, u32::MAX);
            GetExitCodeProcess(c, &mut exit);
        }
        check!(exit, 0);
    }
    for i in 0..3 {
        let shared = Key::open(key.0, &format!("filho{i}")).unwrap();
        for n in 0..50u32 {
            check!(shared.get(&n.to_string()), Ok((4, n.to_le_bytes().to_vec())));
        }
    }
    drop(key);
    // SAFETY: idem.
    check!(unsafe { RegDeleteTreeW(USER, w(HOME).as_ptr()) }, 0);
}

/// Datas e números no formato do Brasil e, para quem pede, no dos Estados Unidos.
fn formats() {
    const DEFAULT: u32 = 0x400;
    const ENGLISH: u32 = 0x409;
    let call = |f: &dyn Fn(*mut u16, i32) -> i32| {
        let mut out = [0u16; 100];
        let n = f(out.as_mut_ptr(), 100);
        check!(n > 0);
        String::from_utf16_lossy(&out[..n as usize - 1])
    };
    // Terça-feira, 3 de março de 2026, 14:05:09.
    let t = [2026, 3, 2, 3, 14, 5, 9, 0];
    // SAFETY: áreas e textos locais, aqui e abaixo.
    let date = |id, flags| call(&|o, c| unsafe { GetDateFormatW(id, flags, &t, null(), o, c) });
    let time = |id, flags| call(&|o, c| unsafe { GetTimeFormatW(id, flags, &t, null(), o, c) });
    let number = |id, n: &str| call(&|o, c| unsafe { GetNumberFormatW(id, 0, w(n).as_ptr(), 0, o, c) });
    let money = |id, n: &str| call(&|o, c| unsafe { GetCurrencyFormatW(id, 0, w(n).as_ptr(), 0, o, c) });
    check!(date(DEFAULT, 0), "03/03/2026");
    check!(date(DEFAULT, 2), "terça-feira, 3 de março de 2026");
    check!(date(ENGLISH, 0), "3/3/2026");
    check!(date(ENGLISH, 2), "Tuesday, March 3, 2026");
    check!(time(DEFAULT, 0), "14:05:09");
    check!(time(DEFAULT, 2), "14:05");
    check!(time(ENGLISH, 0), "2:05:09 PM");
    check!(number(DEFAULT, "-1234567.895"), "-1.234.567,90");
    check!(number(DEFAULT, "999.999"), "1.000,00");
    check!(number(ENGLISH, "0.5"), "0.50");
    check!(money(DEFAULT, "1234.5"), "R$ 1.234,50");
    check!(money(DEFAULT, "-0.001"), "R$ 0,00");
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = String::from_utf16_lossy(arguments());
    match a.split_once(' ').unwrap_or((&a, "")) {
        ("teste", _) => {
            test();
            formats();
        }
        ("filho", i) => {
            for n in 0..50u32 {
                let (key, _) = Key::create(USER, &format!(r"Software\Fusao\Teste\filho{i}"));
                key.set(&n.to_string(), 4, &n.to_le_bytes());
            }
        }
        ("contar", _) => println!("{}", count()),
        _ => {
            println!("uso: registro <teste|contar>");
            return 1;
        }
    }
    0
}
