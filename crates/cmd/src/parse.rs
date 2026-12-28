use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Texto de um comando, sem os `^` e com as aspas.
    Simple(String),
    /// `a & b`, ou um grupo entre parênteses.
    Sequence(Vec<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    /// Textos originais, um por programa: cada um roda em outro interpretador.
    Pipe(Vec<String>),
    If {
        not: bool,
        condition: Condition,
        then: Box<Node>,
        other: Option<Box<Node>>,
    },
    For {
        variable: char,
        items: Items,
        body: Box<Node>,
    },
    Redirected(Box<Node>, Vec<Redirect>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    Exist(String),
    Defined(String),
    /// O último código é maior ou igual.
    ErrorLevel(String),
    /// Operador em maiúsculas (`==`, `EQU`…) e se ignora maiúsculas.
    Compare {
        left: String,
        op: String,
        right: String,
        fold: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Items {
    /// Nomes, com `*` e `?`; `folders` escolhe pastas em vez de arquivos.
    Names { list: String, folders: bool },
    /// Início, passo e fim.
    Steps(String),
    /// Opções e origem das linhas.
    Lines { options: String, source: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Redirect {
    /// 0, 1 ou 2.
    pub stream: u32,
    pub target: Target,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Read(String),
    Write(String),
    Append(String),
    /// `2>&1`
    Same(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    /// Falta o resto: outra linha pode completar.
    Incomplete,
    /// Algo inesperado nesta posição.
    Unexpected(usize),
    /// Grupos demais, uns dentro dos outros.
    TooDeep,
}

const MAX_DEPTH: usize = 64;

struct Parser {
    text: Vec<char>,
    at: usize,
    depth: usize,
    /// Parênteses abertos: só dentro deles `)` termina um comando.
    groups: usize,
}

/// Lê uma linha, já com as variáveis trocadas, ou várias ligadas por parênteses.
pub fn parse(text: &str) -> Result<Node, Error> {
    let mut p = Parser { text: text.chars().collect(), at: 0, depth: 0, groups: 0 };
    let node = p.sequence()?;
    if p.at < p.text.len() { Err(Error::Unexpected(p.at)) } else { Ok(node) }
}

/// Separa por espaços, vírgulas, ponto e vírgula e `=`, respeitando aspas, que continuam.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut now, mut quoted) = (String::new(), false);
    for c in text.chars() {
        quoted ^= c == '"';
        if !quoted && matches!(c, ' ' | '\t' | ',' | ';' | '=' | '\n' | '\r') {
            if !now.is_empty() {
                out.push(core::mem::take(&mut now));
            }
        } else {
            now.push(c);
        }
    }
    if !now.is_empty() {
        out.push(now);
    }
    out
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r')
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }
    fn blanks(&mut self) {
        while self.peek().is_some_and(blank) {
            self.at += 1;
        }
    }
    fn lines(&mut self) {
        while self.peek().is_some_and(|c| blank(c) || c == '\n') {
            self.at += 1;
        }
    }
    fn next_is(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.text.get(self.at + i) == Some(&c))
    }
    fn eat(&mut self, s: &str) -> bool {
        let found = self.next_is(s);
        self.at += if found { s.chars().count() } else { 0 };
        found
    }
    /// Palavra reservada, seguida de algo que não a continue.
    fn keyword(&mut self, word: &str) -> bool {
        let n = word.len();
        let same = word
            .chars()
            .enumerate()
            .all(|(i, c)| self.text.get(self.at + i).is_some_and(|t| t.eq_ignore_ascii_case(&c)));
        let ends = self.text.get(self.at + n).is_none_or(|&c| c.is_whitespace() || c == '(' || c == '"' || c == '/');
        if same && ends {
            self.at += n;
        }
        same && ends
    }

    fn sequence(&mut self) -> Result<Node, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        let mut all = Vec::new();
        loop {
            self.lines();
            match self.peek() {
                None => break,
                Some(')') if self.groups > 0 => break,
                _ => all.push(self.or()?),
            }
            self.blanks();
            match self.peek() {
                Some('&') if !self.next_is("&&") => self.at += 1,
                Some('\n') => self.at += 1,
                _ => break,
            }
        }
        self.depth -= 1;
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Sequence(all) })
    }

    fn or(&mut self) -> Result<Node, Error> {
        let mut left = self.and()?;
        while self.eat("||") {
            left = Node::Or(Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Node, Error> {
        let mut left = self.pipe()?;
        while self.eat("&&") {
            left = Node::And(Box::new(left), Box::new(self.pipe()?));
        }
        Ok(left)
    }

    fn pipe(&mut self) -> Result<Node, Error> {
        let mut sides = Vec::new();
        loop {
            let from = self.at;
            let node = self.command()?;
            self.blanks();
            sides.push(self.text[from..self.at].iter().collect::<String>());
            if self.next_is("||") || !self.eat("|") {
                return Ok(if sides.len() == 1 { node } else { Node::Pipe(sides) });
            }
            self.lines();
        }
    }

    fn command(&mut self) -> Result<Node, Error> {
        self.blanks();
        while self.eat("@") {
            self.blanks();
        }
        // Um desvio pode vir antes do comando.
        let mut redirects = Vec::new();
        while let Some(r) = self.redirect(true)? {
            redirects.push(r);
            self.blanks();
        }
        let node = match self.peek() {
            None => return Err(Error::Incomplete),
            Some('&' | '|') => return Err(Error::Unexpected(self.at)),
            Some(')') if self.groups > 0 => return Err(Error::Unexpected(self.at)),
            Some('(') => {
                self.at += 1;
                self.groups += 1;
                let inner = self.sequence()?;
                self.lines();
                if !self.eat(")") {
                    return Err(if self.peek().is_none() { Error::Incomplete } else { Error::Unexpected(self.at) });
                }
                self.groups -= 1;
                self.blanks();
                while let Some(r) = self.redirect(true)? {
                    redirects.push(r);
                    self.blanks();
                }
                inner
            }
            _ if self.keyword("if") => self.condition()?,
            _ if self.keyword("for") => self.repeat()?,
            _ if self.keyword("rem") => {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.at += 1;
                }
                Node::Sequence(Vec::new())
            }
            _ => Node::Simple(self.simple(&mut redirects)?),
        };
        Ok(if redirects.is_empty() { node } else { Node::Redirected(Box::new(node), redirects) })
    }

    /// `fresh`: a posição é o começo de uma palavra, onde um número pode escolher a saída.
    fn redirect(&mut self, fresh: bool) -> Result<Option<Redirect>, Error> {
        let digit = self.peek().filter(|c| fresh && matches!(c, '0'..='2')).and_then(|c| c.to_digit(10));
        let from = self.at;
        self.at += usize::from(digit.is_some());
        let input = self.peek() == Some('<');
        if !input && self.peek() != Some('>') {
            self.at = from;
            return Ok(None);
        }
        self.at += 1;
        let append = !input && self.eat(">");
        let stream = digit.unwrap_or(if input { 0 } else { 1 });
        if self.eat("&") {
            let n = self.peek().and_then(|c| c.to_digit(3)).ok_or(Error::Unexpected(self.at))?;
            self.at += 1;
            return Ok(Some(Redirect { stream, target: Target::Same(n) }));
        }
        let name = self.word()?;
        let target = match (input, append) {
            (true, _) => Target::Read(name),
            (_, true) => Target::Append(name),
            _ => Target::Write(name),
        };
        Ok(Some(Redirect { stream, target }))
    }

    /// Próximo item, com as aspas.
    fn word(&mut self) -> Result<String, Error> {
        self.blanks();
        let (mut out, mut quoted) = (String::new(), false);
        while let Some(c) = self.peek() {
            if c == '\n' || !quoted && (blank(c) || matches!(c, '&' | '|' | '<' | '>' | '(' | ')' | ',' | ';')) {
                break;
            }
            self.at += 1;
            if c == '^' && !quoted {
                out.push(self.peek().ok_or(Error::Incomplete)?);
                self.at += 1;
                continue;
            }
            quoted ^= c == '"';
            out.push(c);
        }
        if out.is_empty() { Err(self.missing()) } else { Ok(out) }
    }
    fn missing(&self) -> Error {
        if self.peek().is_none() { Error::Incomplete } else { Error::Unexpected(self.at) }
    }

    fn simple(&mut self, redirects: &mut Vec<Redirect>) -> Result<String, Error> {
        let (mut out, mut quoted, mut fresh) = (String::new(), false, true);
        while let Some(c) = self.peek() {
            if c == '\n' {
                break;
            }
            if !quoted {
                if matches!(c, '&' | '|') || c == ')' && self.groups > 0 {
                    break;
                }
                if let Some(r) = self.redirect(fresh)? {
                    redirects.push(r);
                    continue;
                }
                if c == '^' {
                    self.at += 1;
                    // `^` no fim da linha junta a próxima.
                    let next = self.peek().ok_or(Error::Incomplete)?;
                    self.at += 1;
                    if next == '\n' {
                        continue;
                    }
                    out.push(next);
                    fresh = false;
                    continue;
                }
            }
            quoted ^= c == '"';
            fresh = blank(c);
            out.push(c);
            self.at += 1;
        }
        Ok(out)
    }

    fn condition(&mut self) -> Result<Node, Error> {
        let (mut fold, mut not) = (false, false);
        loop {
            self.blanks();
            if self.keyword("/i") {
                fold = true;
            } else if self.keyword("not") {
                not ^= true;
            } else {
                break;
            }
        }
        let condition = if self.keyword("exist") {
            Condition::Exist(self.word()?)
        } else if self.keyword("defined") {
            Condition::Defined(self.word()?)
        } else if self.keyword("errorlevel") {
            Condition::ErrorLevel(self.word()?)
        } else {
            let left = self.side()?;
            self.blanks();
            let op = if self.eat("==") { "==".into() } else { self.word()?.to_ascii_uppercase() };
            if !matches!(op.as_str(), "==" | "EQU" | "NEQ" | "LSS" | "LEQ" | "GTR" | "GEQ") {
                return Err(Error::Unexpected(self.at));
            }
            self.blanks();
            Condition::Compare { left, op, right: self.word()?, fold }
        };
        let then = Box::new(self.and_pipe()?);
        self.blanks();
        let group = self.text[..self.at].iter().rev().find(|c| !blank(**c)) == Some(&')');
        let other = if group && self.keyword("else") { Some(Box::new(self.and_pipe()?)) } else { None };
        Ok(Node::If { not, condition, then, other })
    }
    /// Lado esquerdo de uma comparação, que `==` também termina.
    fn side(&mut self) -> Result<String, Error> {
        let (mut out, mut quoted) = (String::new(), false);
        while let Some(c) = self.peek() {
            if c == '\n' || !quoted && (blank(c) || self.next_is("==")) {
                break;
            }
            quoted ^= c == '"';
            out.push(c);
            self.at += 1;
        }
        if out.is_empty() { Err(self.missing()) } else { Ok(out) }
    }
    /// O comando de `if` e `for` vai até o fim da linha, com `&` e tudo, a não ser que seja
    /// um grupo.
    fn and_pipe(&mut self) -> Result<Node, Error> {
        self.blanks();
        if self.peek() == Some('(') {
            return self.command();
        }
        let first = self.or()?;
        let mut all = alloc::vec![first];
        while self.peek() == Some('&') && !self.next_is("&&") {
            self.at += 1;
            self.blanks();
            if matches!(self.peek(), None | Some('\n' | ')')) {
                break;
            }
            all.push(self.or()?);
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Sequence(all) })
    }

    fn repeat(&mut self) -> Result<Node, Error> {
        self.blanks();
        let kind = if self.peek() == Some('/') { self.word()?.to_ascii_lowercase() } else { String::new() };
        self.blanks();
        let mut options = String::new();
        if kind == "/f" && self.peek() != Some('%') {
            options = self.word()?;
            self.blanks();
        }
        if !self.eat("%") {
            return Err(self.missing());
        }
        let variable = self.peek().ok_or(Error::Incomplete)?;
        self.at += 1;
        self.blanks();
        if !self.keyword("in") {
            return Err(self.missing());
        }
        self.blanks();
        if !self.eat("(") {
            return Err(self.missing());
        }
        let (mut list, mut quoted) = (String::new(), None);
        loop {
            let c = self.peek().ok_or(Error::Incomplete)?;
            self.at += 1;
            match (c, quoted) {
                (')', None) => break,
                ('^', None) => {
                    list.push(self.peek().ok_or(Error::Incomplete)?);
                    self.at += 1;
                    continue;
                }
                ('"' | '\'' | '`', None) if c == '"' || kind == "/f" => quoted = Some(c),
                (c, Some(q)) if c == q => quoted = None,
                _ => {}
            }
            list.push(c);
        }
        self.blanks();
        if !self.keyword("do") {
            return Err(self.missing());
        }
        let body = Box::new(self.and_pipe()?);
        let items = match kind.as_str() {
            "" => Items::Names { list, folders: false },
            "/d" => Items::Names { list, folders: true },
            "/l" => Items::Steps(list),
            "/f" => Items::Lines { options, source: list },
            _ => return Err(Error::Unexpected(self.at)),
        };
        Ok(Node::For { variable, items, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn s(t: &str) -> Node {
        Node::Simple(t.into())
    }
    fn b(n: Node) -> Box<Node> {
        Box::new(n)
    }

    #[test]
    fn operators() {
        assert_eq!(parse("a b & c").unwrap(), Node::Sequence(vec![s("a b "), s("c")]));
        assert_eq!(
            parse("cd . && x -o \"a & b\" || y").unwrap(),
            Node::Or(b(Node::And(b(s("cd . ")), b(s("x -o \"a & b\" ")))), b(s("y")))
        );
        assert_eq!(
            parse("a ^& b|c 'x|y'|d").unwrap(),
            Node::Pipe(vec!["a ^& b".into(), "c 'x".into(), "y'".into(), "d".into()])
        );
        assert_eq!(parse("echo a^&b").unwrap(), s("echo a&b"));
        assert_eq!(parse("echo ok)").unwrap(), s("echo ok)"));
        assert_eq!(parse("").unwrap(), Node::Sequence(vec![]));
        assert_eq!(parse("a &&"), Err(Error::Incomplete));
        assert_eq!(parse("& a"), Err(Error::Unexpected(0)));
        assert_eq!(parse("(a\nb"), Err(Error::Incomplete));
        assert_eq!(parse("(a\nb\n)").unwrap(), Node::Sequence(vec![s("a"), s("b")]));
        assert_eq!(parse(&"(".repeat(10_000)), Err(Error::TooDeep));
    }

    #[test]
    fn redirects() {
        let to = |stream, target| Redirect { stream, target };
        let w = |t: &str| Target::Write(t.into());
        assert_eq!(
            parse("a 1>x 2>&1 <\"y z\" b2>>w").unwrap(),
            Node::Redirected(
                b(s("a    b2")),
                vec![
                    to(1, w("x")),
                    to(2, Target::Same(1)),
                    to(0, Target::Read("\"y z\"".into())),
                    to(1, Target::Append("w".into()))
                ]
            )
        );
        assert_eq!(parse(">n (a&b) 2>e").unwrap(), {
            Node::Redirected(b(Node::Sequence(vec![s("a"), s("b")])), vec![to(1, w("n")), to(2, w("e"))])
        });
        assert_eq!(parse("a >"), Err(Error::Incomplete));
    }

    #[test]
    fn conditions_and_loops() {
        assert_eq!(
            parse("if not exist \"a b\" (x) else y & z").unwrap(),
            Node::If {
                not: true,
                condition: Condition::Exist("\"a b\"".into()),
                then: b(s("x")),
                other: Some(b(Node::Sequence(vec![s("y "), s("z")])))
            }
        );
        let Node::If { condition, .. } = parse("if /I \"a\"==\"B c\" exit /b 1").unwrap() else { panic!() };
        let compare = |left: &str, op: &str, right: &str, fold| Condition::Compare {
            left: left.into(),
            op: op.into(),
            right: right.into(),
            fold,
        };
        assert_eq!(condition, compare("\"a\"", "==", "\"B c\"", true));
        let Node::If { condition, then, .. } = parse("if 1 geq 2 echo").unwrap() else { panic!() };
        assert_eq!((condition, *then), (compare("1", "GEQ", "2", false), s("echo")));
        assert_eq!(
            parse("for %i in (*.c \"a)b\") do (echo %i)").unwrap(),
            Node::For {
                variable: 'i',
                items: Items::Names { list: "*.c \"a)b\"".into(), folders: false },
                body: b(s("echo %i"))
            }
        );
        let Node::For { items, .. } = parse("for /f \"tokens=1,2\" %a in ('dir (x)') do echo").unwrap() else {
            panic!()
        };
        assert_eq!(items, Items::Lines { options: "\"tokens=1,2\"".into(), source: "'dir (x)'".into() });
        assert_eq!(parse("if 1"), Err(Error::Incomplete));
        assert_eq!(parse("rem a & b | (\necho").unwrap(), Node::Sequence(vec![Node::Sequence(vec![]), s("echo")]));
        assert_eq!(words("a,b;\"c d\"=e"), ["a", "b", "\"c d\"", "e"]);
    }

    /// Nenhum texto pode derrubar o interpretador.
    #[test]
    fn any_text() {
        let pieces = [
            "(", ")", "&", "&&", "|", "||", "\"", "^", " ", "\n", "if ", "for ", "%a", " in ", "do ", ">", "<", "2",
            "x", "else ", "not ", "==", "/f ",
        ];
        let mut seed = 1u64;
        for _ in 0..200_000 {
            let mut t = String::new();
            for _ in 0..seed % 12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t.push_str(pieces[(seed >> 40) as usize % pieces.len()]);
            }
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let _ = parse(&t);
        }
    }
}
