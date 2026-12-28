//! Sandbox por programa, no estilo do Flatpak: o que cada programa enxerga do disco.
//!
//! Tudo o que não foi liberado não existe para o programa. O kernel troca o disco de
//! cada processo por uma `View`, e nenhuma camada de compatibilidade chega ao disco por
//! outro caminho. Aqui não há nada que dependa do kernel, para poder testar à parte.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod rules;
mod view;

pub use rules::{Rule, Rules};
pub use view::{Notes, Space, View};

use alloc::string::String;
pub use fs::same_name;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

/// Onde ficam as pastas de cada programa e as permissões. Nenhuma sandbox chega nelas
/// pelo nome verdadeiro, nem com acesso ao disco inteiro.
pub const PRIVATE: &str = "/sandbox";
pub const SYSTEM: &str = "/sistema";
pub const RULES: &str = "/sistema/permissoes.txt";
/// Pastas do sistema, que todos leem e ninguém altera.
pub const SHARED: [&str; 6] = ["/bin", "/windows", "/lib", "/lib64", "/usr", "/etc"];
/// Pastas de uso geral: o programa que estiver em uma delas não a recebe.
const LOOSE: [&str; 3] = ["/documentos", "/tmp", "/users/usuario"];
/// Pastas que cada programa tem só para si, com o nome delas em `PRIVATE`.
pub const OWN: [(&str, &str); 2] = [("/tmp", "tmp"), ("/users/usuario", "usuario")];

/// Partes de um caminho interno.
fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|p| !p.is_empty())
}

/// O que resta de `path` dentro de `folder`, comparando os nomes como o disco compara.
pub fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let mut rest = path.trim_start_matches('/');
    for f in parts(folder) {
        let (first, next) = rest.split_once('/').unwrap_or((rest, ""));
        if !same_name(first, f) {
            return None;
        }
        rest = next;
    }
    Some(rest)
}

pub fn same_path(a: &str, b: &str) -> bool {
    inside(a, b) == Some("")
}

/// A que sandbox pertence o programa que está em `path`: a da pasta dele, com tudo o que
/// ela tem, ou a que contém a `bin` em que ele está. Um programa solto na raiz, entre os
/// documentos ou nas pastas do sistema tem uma só para ele e não vê o que está ao lado.
pub fn app_of(path: &str) -> &str {
    let split = |p| str::rsplit_once(p, '/').unwrap_or(("", p));
    let loose = |f: &str| {
        inside("/", f).is_some()
            || LOOSE.iter().any(|l| same_path(f, l))
            || SHARED.iter().any(|s| inside(f, s).is_some())
    };
    let folder = split(path).0;
    let (above, last) = split(folder);
    match folder {
        f if loose(f) => path,
        _ if same_name(last, "bin") && !loose(above) => above,
        f => f,
    }
}

/// Nome da pasta de um programa em `PRIVATE`. Programas diferentes têm nomes diferentes.
/// `None` se o caminho for longo demais.
pub fn private_name(app: &str) -> Option<String> {
    let mut out = String::new();
    for c in app.trim_start_matches('/').chars().flat_map(char::to_lowercase) {
        match c {
            '/' => out.push_str("%2f"),
            '%' => out.push_str("%25"),
            // Seriam descartados do fim do nome.
            '.' if out.is_empty() => out.push_str("%2e"),
            c => out.push(c),
        }
    }
    (!out.is_empty() && out.encode_utf16().count() <= 200).then_some(out)
}

#[cfg(test)]
mod tests;
