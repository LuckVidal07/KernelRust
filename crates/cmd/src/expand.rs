use alloc::string::String;
use alloc::vec::Vec;

/// Um trecho ou uma troca em um valor: `:~início,tamanho` ou `:de=para`.
fn modify(value: &str, how: &str) -> Option<String> {
    let Some(range) = how.strip_prefix('~') else {
        let (from, to) = how.split_once('=')?;
        // `*de` leva junto tudo o que vem antes.
        let (from, before) = from.strip_prefix('*').map_or((from, false), |f| (f, true));
        if from.is_empty() {
            return None;
        }
        let (mut out, mut rest) = (String::new(), value);
        let lower = |s: &str| s.to_ascii_lowercase();
        while let Some(i) = lower(rest).find(&lower(from)) {
            if !before {
                out.push_str(&rest[..i]);
            }
            out.push_str(to);
            rest = &rest[i + from.len()..];
            if before {
                break;
            }
        }
        out.push_str(rest);
        return Some(out);
    };
    let chars: Vec<char> = value.chars().collect();
    let n = chars.len() as i64;
    let place = |v: i64| if v < 0 { (n + v).max(0) } else { v.min(n) };
    let (start, len) = range.split_once(',').map_or((range, None), |(a, b)| (a, Some(b)));
    let start = place(start.trim().parse().ok()?);
    let end = match len {
        None => n,
        Some(l) => match l.trim().parse::<i64>().ok()? {
            l if l < 0 => place(l),
            l => start.saturating_add(l).min(n),
        },
    };
    Some(chars.get(start as usize..end.max(start) as usize)?.iter().collect())
}

fn value(name: &str, get: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    match name.split_once(':') {
        Some((name, how)) => modify(&get(name)?, how),
        None => get(name),
    }
}

/// Partes de um caminho pedidas por letras: `%~dp0`.
fn parts(value: &str, letters: &str, full: &dyn Fn(&str) -> String) -> String {
    let plain: String = value.chars().filter(|c| *c != '"').collect();
    if letters.is_empty() {
        return plain;
    }
    let path = full(&plain);
    if letters.contains('f') {
        return path;
    }
    let cut = path.rfind('\\').map_or(0, |i| i + 1);
    let (folder, name) = path.split_at(cut);
    let (drive, folder) = folder.split_at_checked(2).unwrap_or(("", folder));
    let dot = name.rfind('.').unwrap_or(name.len());
    let mut out = String::new();
    for (letter, part) in [('d', drive), ('p', folder), ('n', &name[..dot]), ('x', &name[dot..])] {
        if letters.contains(letter) {
            out.push_str(part);
        }
    }
    out
}

/// Lê `~letras` se o que vem depois delas for aceito por `last`. Devolve as letras e
/// quantos bytes elas ocupam.
fn letters(rest: &str, last: impl Fn(char) -> bool) -> Option<(&str, usize)> {
    let Some(t) = rest.strip_prefix('~') else {
        return rest.starts_with(&last).then_some(("", 0));
    };
    // A última letra possível pode ser a própria variável.
    let n = t.find(|c: char| !matches!(c, 'd' | 'p' | 'n' | 'x' | 'f')).unwrap_or(t.len());
    (0..=n).rev().find(|&i| t[i..].starts_with(&last)).map(|i| (&t[..i], i + 1))
}

/// Troca `%NOME%` e, em um roteiro, `%1`, `%*` e `%%`. `args` é `None` fora de roteiros, onde
/// um nome desconhecido fica como está.
pub fn percent(
    line: &str,
    args: Option<&[String]>,
    get: &dyn Fn(&str) -> Option<String>,
    full: &dyn Fn(&str) -> String,
) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        if let Some(args) = args {
            if let Some(r) = rest.strip_prefix('%') {
                out.push('%');
                rest = r;
                continue;
            }
            if let Some(r) = rest.strip_prefix('*') {
                out.push_str(&args.get(1..).unwrap_or(&[]).join(" "));
                rest = r;
                continue;
            }
            if let Some((l, n)) = letters(rest, |c| c.is_ascii_digit()) {
                let k = usize::from(rest.as_bytes()[n] - b'0');
                let arg = args.get(k).map_or("", |a| a.as_str());
                if n == 0 {
                    out.push_str(arg);
                } else if !arg.is_empty() {
                    out.push_str(&parts(arg, l, full));
                }
                rest = &rest[n + 1..];
                continue;
            }
        }
        match rest.find('%') {
            Some(end) if end > 0 && !rest[..end].contains('\n') => {
                let name = &rest[..end];
                match value(name, get) {
                    Some(v) => out.push_str(&v),
                    None if args.is_some() => {}
                    None => {
                        // Só o primeiro `%` fica para trás: o outro pode começar um nome.
                        out.push('%');
                        out.push_str(name);
                        rest = &rest[end..];
                        continue;
                    }
                }
                rest = &rest[end + 1..];
            }
            _ if args.is_none() => out.push('%'),
            _ => {}
        }
    }
    out.push_str(rest);
    out
}

/// Troca `!NOME!`, na hora de executar.
pub fn delayed(line: &str, get: &dyn Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find('!') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        if let Some(end) = rest.find('!') {
            out.push_str(&value(&rest[..end], get).unwrap_or_default());
            rest = &rest[end + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// Troca as variáveis de `for`: `%i`, `%~nxi`.
pub fn loops(line: &str, variables: &[(char, String)], full: &dyn Fn(&str) -> String) -> String {
    if variables.is_empty() {
        return line.into();
    }
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let find = |c: char| variables.iter().rev().find(|v| v.0 == c);
        match letters(rest, |c| find(c).is_some()) {
            Some((l, n)) => {
                let Some(c) = rest[n..].chars().next() else { continue };
                if let Some(v) = find(c) {
                    if n == 0 {
                        out.push_str(&v.1);
                    } else {
                        out.push_str(&parts(&v.1, l, full));
                    }
                }
                rest = &rest[n + c.len_utf8()..];
            }
            None => out.push('%'),
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::ToString;

    fn get(n: &str) -> Option<String> {
        match n.to_ascii_uppercase().as_str() {
            "A" => Some("valor é um".into()),
            "D" => Some("C:\\x".into()),
            _ => None,
        }
    }
    fn full(p: &str) -> String {
        format!("C:\\b\\{p}")
    }

    #[test]
    fn variables() {
        let line = |t| percent(t, None, &get, &full);
        assert_eq!(line("x %a% %D%\\y %nada% 100% %i"), "x valor é um C:\\x\\y %nada% 100% %i");
        assert_eq!(
            line("%a:~0,5%|%a:~-2%|%a:~2,-3%|%a:UM=dois%|%a:*r=%|%a:~9,99%"),
            "valor|um|lor é|valor é dois| é um|m"
        );
        assert_eq!(line("%nada%a%"), "%nadavalor é um");
        let args = ["r.bat", "\"a b.txt\"", "c"].map(String::from);
        let script = |t| percent(t, Some(&args), &get, &full);
        assert_eq!(
            script("%1 %~1 %~nx1 %~dp0 %* %3. %%i %nada%."),
            "\"a b.txt\" a b.txt a b.txt C:\\b\\ \"a b.txt\" c . %i ."
        );
        assert_eq!(delayed("a!A!b!x!c", &get), "avalor é umbc");
        let v = [('i', "p\\q.c".to_string()), ('n', "z".to_string())];
        assert_eq!(loops("%i %~ni %~xi %n %~fn %z%", &v, &full), "p\\q.c q .c z C:\\b\\z %z%");
    }

    #[test]
    fn any_text() {
        let pieces = ["%", "!", "~", ":", "é", "a", "=", ",", "-", "9", "*", "i", "f", "\""];
        let v = [('i', "é.é".to_string())];
        let mut seed = 7u64;
        for _ in 0..200_000 {
            let mut t = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t.push_str(pieces[(seed >> 40) as usize % pieces.len()]);
            }
            let args = ["é.é", "9\"é"].map(String::from);
            percent(&t, None, &get, &full);
            percent(&t, Some(&args), &get, &full);
            delayed(&t, &get);
            loops(&t, &v, &full);
        }
    }
}
