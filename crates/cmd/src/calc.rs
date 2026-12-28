use alloc::string::String;
use alloc::string::ToString;

/// Contas de `set /a`, com inteiros de 32 bits.
pub trait Variables {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&mut self, name: &str, value: &str);
}

struct Calc<'a, V: Variables> {
    rest: &'a str,
    variables: &'a mut V,
    depth: u32,
}

/// Resultado da última conta, ou `None` se o texto não for uma. Falhar no meio mantém o que
/// já foi guardado.
pub fn calculate(text: &str, variables: &mut impl Variables) -> Option<i32> {
    let mut c = Calc { rest: text, variables, depth: 0 };
    loop {
        let v = c.assign()?;
        if c.eat(",") {
            continue;
        }
        c.rest = c.rest.trim_start();
        return c.rest.is_empty().then_some(v);
    }
}

fn number(t: &str) -> Option<i32> {
    let (digits, radix) = match t.as_bytes() {
        [b'0', b'x' | b'X', ..] => (&t[2..], 16),
        [b'0', _, ..] => (&t[1..], 8),
        _ => (t, 10),
    };
    u32::from_str_radix(digits, radix).ok().map(|v| v as i32)
}

impl<V: Variables> Calc<'_, V> {
    fn eat(&mut self, op: &str) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(op) {
            Some(r) => {
                self.rest = r;
                true
            }
            None => false,
        }
    }
    fn name(&mut self) -> Option<&str> {
        self.rest = self.rest.trim_start();
        let n = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(self.rest.len());
        let ok = n > 0 && !self.rest.starts_with(|c: char| c.is_ascii_digit());
        ok.then(|| &self.rest[..n])
    }

    fn assign(&mut self) -> Option<i32> {
        const OPS: [&str; 11] = ["=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>="];
        if let Some(name) = self.name().map(String::from) {
            let before = self.rest;
            self.rest = &self.rest[name.len()..];
            if let Some(op) = OPS.into_iter().find(|op| self.eat(op)) {
                let right = self.assign()?;
                let v = match op.strip_suffix('=') {
                    Some("") | None => right,
                    Some(op) => apply(op, self.value(&name), right)?,
                };
                self.variables.set(&name, &v.to_string());
                return Some(v);
            }
            self.rest = before;
        }
        self.binary(0)
    }
    fn value(&self, name: &str) -> i32 {
        self.variables
            .get(name)
            .and_then(|v| match v.trim().strip_prefix('-') {
                Some(v) => number(v).map(i32::wrapping_neg),
                None => number(v.trim()),
            })
            .unwrap_or(0)
    }

    fn binary(&mut self, level: usize) -> Option<i32> {
        const LEVELS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
        let Some(ops) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        while let Some(op) = ops.iter().find(|op| self.eat(op)) {
            left = apply(op, left, self.binary(level + 1)?)?;
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<i32> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let v = if self.eat("-") {
            self.unary()?.wrapping_neg()
        } else if self.eat("+") {
            self.unary()?
        } else if self.eat("~") {
            !self.unary()?
        } else if self.eat("!") {
            i32::from(self.unary()? == 0)
        } else if self.eat("(") {
            let v = self.assign()?;
            if !self.eat(")") {
                return None;
            }
            v
        } else if let Some(name) = self.name().map(String::from) {
            self.rest = &self.rest[name.len()..];
            self.value(&name)
        } else {
            let n = self.rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(self.rest.len());
            let v = number(&self.rest[..n])?;
            self.rest = &self.rest[n..];
            v
        };
        self.depth -= 1;
        Some(v)
    }
}

fn apply(op: &str, a: i32, b: i32) -> Option<i32> {
    Some(match op {
        "+" => a.wrapping_add(b),
        "-" => a.wrapping_sub(b),
        "*" => a.wrapping_mul(b),
        "/" if b != 0 => a.wrapping_div(b),
        "%" if b != 0 => a.wrapping_rem(b),
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        "<<" => a.checked_shl(b as u32).unwrap_or(0),
        ">>" => a.checked_shr(b as u32).unwrap_or(if a < 0 { -1 } else { 0 }),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    impl Variables for BTreeMap<String, String> {
        fn get(&self, name: &str) -> Option<String> {
            BTreeMap::get(self, name).cloned()
        }
        fn set(&mut self, name: &str, value: &str) {
            self.insert(name.into(), value.into());
        }
    }

    #[test]
    fn numbers() {
        let mut v = BTreeMap::new();
        for (text, result) in [
            ("1+2*3", Some(7)),
            ("(1+2)*3 - -1", Some(10)),
            ("x=5, y=x*2, y-=1", Some(9)),
            ("nada+0x10+010", Some(24)),
            ("7/0", None),
            ("7 % 4 << 2", Some(12)),
            ("!0|~0", Some(-1)),
            ("2147483647+1", Some(i32::MIN)),
            ("1 2", None),
            ("", None),
            ("x=y=3", Some(3)),
            ("é", Some(0)),
        ] {
            assert_eq!(calculate(text, &mut v), result, "{text}");
        }
        assert_eq!((v["x"].as_str(), v["y"].as_str()), ("3", "3"));
        assert_eq!(calculate(&"(".repeat(100_000), &mut v), None);
    }
}
