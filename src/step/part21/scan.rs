//! Reads the text of a Part 21 file into a [`Table`]: sections, entities, values. The grammar is checked in full for the DATA
//! sections; the header and the sections of later editions (ANCHOR, REFERENCE) are only passed over.
use super::{Node, Slot, Span, Table};
use crate::step::{MAX_DEPTH, MAX_ENTITIES, MAX_VALUES};

const START: &str = "ISO-10303-21";
const END: &str = "END-ISO-10303-21";
/// The most characters a number may have. The longest a program writes is about 25.
const MAX_NUMBER: usize = 400;
/// The most characters of a type name or a word. The longest in the standard has about 80.
const MAX_NAME: usize = 128;
/// The most types of a complex entity; real ones have about 10. An entity may be looked at once for each reference to it, so
/// looking has to stay cheap.
const MAX_TYPES: u32 = 64;

pub(super) fn read(src: &str) -> Result<Table<'_>, String> {
    let mut s = Scan {
        src,
        b: src.as_bytes(),
        at: 0,
        nodes: vec![],
        slots: vec![],
    };
    if src.starts_with('\u{feff}') {
        s.at = '\u{feff}'.len_utf8();
    }
    s.file()?;
    let mut by_id: Vec<u32> = (0..s.slots.len() as u32).collect();
    // unstable, but the ids are compared with their places, so the order is one only
    by_id.sort_unstable_by_key(|&k| (s.slots[k as usize].id, k));
    if let Some(w) = by_id
        .windows(2)
        .find(|w| s.slots[w[0] as usize].id == s.slots[w[1] as usize].id)
    {
        let id = s.slots[w[1] as usize].id;
        return Err(format!("#{id} is in the file twice"));
    }
    Ok(Table {
        src,
        nodes: s.nodes,
        slots: s.slots,
        by_id,
    })
}

struct Scan<'t> {
    src: &'t str,
    b: &'t [u8],
    at: usize,
    nodes: Vec<Node>,
    slots: Vec<Slot>,
}

type R<T> = Result<T, String>;

fn is_name(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'
}

impl<'t> Scan<'t> {
    fn file(&mut self) -> R<()> {
        self.space()?;
        if !self.take(START) {
            return Err(format!("not a STEP file: it does not start with {START}"));
        }
        self.want(b';')?;
        let mut data = false;
        loop {
            self.space()?;
            if self.take(END) {
                self.want(b';')?;
                break;
            }
            // what follows the end (a signature) is not read
            match self.name()? {
                "DATA" => {
                    self.data()?;
                    data = true;
                }
                "HEADER" | "ANCHOR" | "REFERENCE" => self.pass_section()?,
                other => {
                    return Err(
                        self.error_at(self.at - other.len(), &format!("unknown section {other}"))
                    )
                }
            }
        }
        if !data {
            return Err("the file has no DATA section".into());
        }
        Ok(())
    }

    /// `DATA;` or `DATA('name',('SCHEMA'));`, the entities, `ENDSEC;`
    fn data(&mut self) -> R<()> {
        self.space()?;
        if self.peek() == Some(b'(') {
            let keep = self.nodes.len();
            self.list(1)?;
            self.nodes.truncate(keep);
        }
        self.want(b';')?;
        loop {
            self.space()?;
            match self.peek() {
                Some(b'#') => self.entity()?,
                _ => {
                    let at = self.at;
                    if self.name()? != "ENDSEC" {
                        return Err(self.error_at(at, "expected an entity (#…) or ENDSEC"));
                    }
                    return self.want(b';');
                }
            }
        }
    }

    /// Everything up to and including `ENDSEC;`. Texts and comments may hold that word.
    fn pass_section(&mut self) -> R<()> {
        loop {
            self.space()?;
            match self.peek() {
                None => return Err(self.cut_off()),
                Some(b'\'') => {
                    self.quoted(b'\'')?;
                }
                Some(c) if c.is_ascii_uppercase() => {
                    if self.name()? == "ENDSEC" {
                        return self.want(b';');
                    }
                }
                Some(_) => self.at += 1,
            }
        }
    }

    fn entity(&mut self) -> R<()> {
        let id = self.reference()?;
        if self.slots.len() == MAX_ENTITIES {
            return Err(format!("the file has more than {MAX_ENTITIES} entities"));
        }
        self.want(b'=')?;
        self.space()?;
        let node = self.nodes.len() as u32;
        if self.peek() == Some(b'(') {
            // complex: the records follow each other without commas
            self.at += 1;
            let list = self.open_list()?;
            let mut count = 0;
            loop {
                self.space()?;
                if self.take(")") {
                    break;
                }
                if count == MAX_TYPES {
                    return Err(self.error(&format!("an entity with more than {MAX_TYPES} types")));
                }
                self.typed(1)?;
                count += 1;
            }
            if count == 0 {
                return Err(self.error("an entity without a type"));
            }
            self.close_list(list, count);
        } else {
            self.typed(0)?;
        }
        self.slots.push(Slot { id, node });
        self.want(b';')
    }

    /// `NAME(…)`
    fn typed(&mut self, depth: usize) -> R<()> {
        let at = self.at;
        // a user-defined type has a ! in front, which stays part of its name
        self.take("!");
        self.name()?;
        self.push(Node::Typed(self.span(at)))?;
        self.space()?;
        self.list(depth + 1)
    }

    fn open_list(&mut self) -> R<usize> {
        self.push(Node::List { count: 0, end: 0 })?;
        Ok(self.nodes.len() - 1)
    }

    fn close_list(&mut self, list: usize, count: u32) {
        let end = self.nodes.len() as u32;
        self.nodes[list] = Node::List { count, end };
    }

    /// `(value, value, …)`, at the bracket.
    fn list(&mut self, depth: usize) -> R<()> {
        if depth > MAX_DEPTH {
            return Err(self.error(&format!("lists nest deeper than {MAX_DEPTH}")));
        }
        self.want(b'(')?;
        let list = self.open_list()?;
        self.space()?;
        let mut count = 0;
        if !self.take(")") {
            loop {
                self.space()?;
                self.value(depth)?;
                count += 1;
                self.space()?;
                if self.take(")") {
                    break;
                }
                self.want(b',')?;
            }
        }
        self.close_list(list, count);
        Ok(())
    }

    fn value(&mut self, depth: usize) -> R<()> {
        let Some(c) = self.peek() else {
            return Err(self.cut_off());
        };
        let node = match c {
            b'$' => {
                self.at += 1;
                Node::Omitted
            }
            b'*' => {
                self.at += 1;
                Node::Derived
            }
            b'#' => Node::Reference(self.reference()?),
            b'\'' => Node::Text(self.quoted(b'\'')?),
            b'"' => Node::Binary(self.binary()?),
            b'.' => Node::Word(self.word()?),
            b'(' => return self.list(depth + 1),
            b'0'..=b'9' | b'+' | b'-' => self.number()?,
            b'!' | b'A'..=b'Z' | b'_' => return self.typed(depth),
            _ => return Err(self.error("expected a value")),
        };
        self.push(node)
    }

    fn push(&mut self, n: Node) -> R<()> {
        if self.nodes.len() == MAX_VALUES {
            return Err(format!("the file has more than {MAX_VALUES} values"));
        }
        self.nodes.push(n);
        Ok(())
    }

    /// `#123`
    fn reference(&mut self) -> R<u64> {
        let at = self.at;
        self.at += 1;
        let digits = self.while_(|c| c.is_ascii_digit());
        if digits.is_empty() {
            return Err(self.error_at(at, "expected a number after #"));
        }
        digits
            .parse()
            .map_err(|_| self.error_at(at, "an entity number is too large"))
    }

    fn number(&mut self) -> R<Node> {
        let at = self.at;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let whole = !self.while_(|c| c.is_ascii_digit()).is_empty();
        let mut real = false;
        if self.peek() == Some(b'.') {
            real = true;
            self.at += 1;
            self.while_(|c| c.is_ascii_digit());
        }
        let mut good = whole;
        // the standard asks for a point before the exponent; some programs leave it out
        if matches!(self.peek(), Some(b'E' | b'e')) {
            real = true;
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            good &= !self.while_(|c| c.is_ascii_digit()).is_empty();
        }
        let t = &self.src[at..self.at];
        if !good || t.len() > MAX_NUMBER {
            return Err(self.error_at(at, "not a number"));
        }
        let node = if real {
            t.parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .map(Node::Real)
        } else {
            t.parse().ok().map(Node::Integer)
        };
        node.ok_or_else(|| self.error_at(at, "a number is too large"))
    }

    /// `'text'`, in which a quote is written twice. The span is what stands between the quotes.
    fn quoted(&mut self, q: u8) -> R<Span> {
        self.at += 1;
        let at = self.at;
        loop {
            self.while_(|c| c != q);
            if self.at >= self.b.len() {
                return Err(self.error_at(at - 1, "a text does not end"));
            }
            self.at += 1;
            if q == b'\'' && self.peek() == Some(q) {
                self.at += 1;
                continue;
            }
            let mut s = self.span(at);
            s.len -= 1;
            return Ok(s);
        }
    }

    fn binary(&mut self) -> R<Span> {
        let at = self.at;
        let s = self.quoted(b'"')?;
        let digits = &self.b[s.at as usize..(s.at + s.len) as usize];
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(self.error_at(at, "not binary data"));
        }
        Ok(s)
    }

    /// `.WORD.`
    fn word(&mut self) -> R<Span> {
        let dot = self.at;
        self.at += 1;
        let at = self.at;
        self.while_(is_name);
        let s = self.span(at);
        if s.len == 0 || s.len as usize > MAX_NAME || !self.take(".") {
            return Err(self.error_at(dot, "expected a word between dots"));
        }
        Ok(s)
    }

    fn name(&mut self) -> R<&'t str> {
        let at = self.at;
        let n = self.while_(is_name);
        if n.is_empty() || n.as_bytes()[0].is_ascii_digit() {
            if at >= self.b.len() {
                return Err(self.cut_off());
            }
            return Err(self.error_at(at, "expected a name in capitals"));
        }
        if n.len() > MAX_NAME {
            return Err(self.error_at(at, &format!("a name longer than {MAX_NAME} characters")));
        }
        Ok(n)
    }

    /// Spaces, line breaks, comments and the print control directives `\N\` and `\F\`.
    fn space(&mut self) -> R<()> {
        loop {
            self.while_(|c| c.is_ascii_whitespace() || c == 0);
            let rest = &self.b[self.at..];
            if rest.starts_with(b"/*") {
                let end = self.src[self.at + 2..]
                    .find("*/")
                    .ok_or_else(|| self.error("a comment does not end"))?;
                self.at += end + 4;
            } else if rest.starts_with(b"\\N\\") || rest.starts_with(b"\\F\\") {
                self.at += 3;
            } else {
                return Ok(());
            }
        }
    }

    fn while_(&mut self, f: impl Fn(u8) -> bool) -> &'t str {
        let at = self.at;
        while self.at < self.b.len() && f(self.b[self.at]) {
            self.at += 1;
        }
        // callers stop at an ASCII character or at the end, so this is a character boundary; `get` keeps a slip from panicking
        self.src.get(at..self.at).unwrap_or("")
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.at).copied()
    }

    fn take(&mut self, s: &str) -> bool {
        let yes = self.b[self.at..].starts_with(s.as_bytes());
        if yes {
            self.at += s.len();
        }
        yes
    }

    /// The character `c`, after any space.
    fn want(&mut self, c: u8) -> R<()> {
        self.space()?;
        match self.peek() {
            Some(x) if x == c => {
                self.at += 1;
                Ok(())
            }
            None => Err(self.cut_off()),
            Some(_) => Err(self.error(&format!("expected {}", c as char))),
        }
    }

    // the file is at most MAX_BYTES long, so its places fit in 32 bits
    fn span(&self, at: usize) -> Span {
        Span {
            at: at as u32,
            len: (self.at - at) as u32,
        }
    }

    fn cut_off(&self) -> String {
        "the file is cut off: it ends before END-ISO-10303-21".into()
    }

    fn error(&self, what: &str) -> String {
        self.error_at(self.at, what)
    }

    fn error_at(&self, at: usize, what: &str) -> String {
        let line = 1 + self.b[..at.min(self.b.len())]
            .iter()
            .filter(|&&c| c == b'\n')
            .count();
        format!("line {line}: {what}")
    }
}

const _: () = assert!(super::super::MAX_BYTES < u32::MAX as usize);
