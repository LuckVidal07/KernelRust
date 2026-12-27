//! Caminhos absolutos no formato interno: `/pasta/arquivo`.

use alloc::string::String;

/// Junta `path` a `base` e resolve `.` e `..`. Um caminho que começa com `/` ignora a
/// base. `..` na raiz continua na raiz, então nada escapa do volume.
pub fn join(base: &str, path: &str) -> String {
    let mut out = String::new();
    let start = if path.starts_with('/') { "" } else { base };
    for part in start.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => out.truncate(out.rfind('/').unwrap_or(0)),
            p => {
                out.push('/');
                out.push_str(p);
            }
        }
    }
    if out.is_empty() {
        out.push('/');
    }
    out
}

/// Separa a pasta do último nome. A raiz não tem nome.
pub fn split(path: &str) -> Option<(&str, &str)> {
    let (dir, name) = path.rsplit_once('/')?;
    (!name.is_empty()).then_some((dir, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins() {
        assert_eq!(join("/a/b", "c"), "/a/b/c");
        assert_eq!(join("/a/b", "../c/./d/"), "/a/c/d");
        assert_eq!(join("/a", "/x//y"), "/x/y");
        assert_eq!(join("/a", "../../../.."), "/");
        assert_eq!(join("/", "ção"), "/ção");
        assert_eq!(split("/a/b"), Some(("/a", "b")));
        assert_eq!(split("/a"), Some(("", "a")));
        assert_eq!(split("/"), None);
    }
}
