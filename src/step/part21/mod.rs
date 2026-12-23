//! A Part 21 file (ISO 10303-21 clear text) as a table of numbered entities.
//!
//! [`Table::read`] checks the whole DATA section once and keeps every value in one flat array, so an accessor never parses again
//! and a file cannot make the table larger than [`MAX_VALUES`](super::MAX_VALUES) allows. The accessors of [`Record`] return the
//! value of the type the caller asks for, or an error that names the entity (`#12 CIRCLE: value 3 should be a number, but is a
//! text`). Values are counted from 0 in the code and from 1 in the messages.
mod depth;
mod scan;
mod text;

pub use depth::Depths;

/// The most characters of the types of a complex entity in a message.
const MAX_LABEL: usize = 100;

/// One value of an entity, as it is kept: 16 bytes, texts and names as places in the file. A list is followed by its values and
/// knows where they end; a typed value is followed by the list of its own values.
#[derive(Clone, Copy, Debug)]
enum Node {
    Omitted,
    Derived,
    Integer(i64),
    Real(f64),
    Text(Span),
    Word(Span),
    Binary(Span),
    Reference(u64),
    List { count: u32, end: u32 },
    Typed(Span),
}

#[derive(Clone, Copy, Debug)]
struct Span {
    at: u32,
    len: u32,
}

/// An entity: where its records are. A simple entity is one `Typed` node, a complex one a list of them.
#[derive(Clone, Copy, Debug)]
struct Slot {
    id: u64,
    node: u32,
}

/// The entities of a file, in the order of the file.
pub struct Table<'t> {
    src: &'t str,
    nodes: Vec<Node>,
    slots: Vec<Slot>,
    /// Places in `slots`, sorted by id.
    by_id: Vec<u32>,
}

impl<'t> Table<'t> {
    /// Reads the DATA sections of a file. The header and other sections are passed over.
    pub fn read(bytes: &'t [u8]) -> Result<Table<'t>, String> {
        if bytes.len() > super::MAX_BYTES {
            return Err(format!(
                "the file is {} MB; at most {} MB can be read",
                bytes.len().div_ceil(1 << 20),
                super::MAX_BYTES >> 20
            ));
        }
        let src = std::str::from_utf8(bytes).map_err(|e| {
            format!(
                "not a STEP text file: byte {} is not valid text (UTF-8)",
                e.valid_up_to() + 1
            )
        })?;
        scan::read(src)
    }

    /// How many entities the file holds.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Every entity, in the order of the file.
    pub fn entities(&self) -> impl Iterator<Item = Entity<'_>> {
        (0..self.slots.len()).map(|slot| Entity { table: self, slot })
    }

    /// The entity `#id`.
    pub fn get(&self, id: u64) -> Option<Entity<'_>> {
        let k = self
            .by_id
            .binary_search_by_key(&id, |&s| self.slots[s as usize].id)
            .ok()?;
        Some(Entity {
            table: self,
            slot: self.by_id[k] as usize,
        })
    }

    fn text_at(&self, s: Span) -> &str {
        &self.src[s.at as usize..(s.at + s.len) as usize]
    }

    /// The node after the value at `n` and everything inside it.
    fn after(&self, n: usize) -> usize {
        match self.nodes[n] {
            Node::List { end, .. } => end as usize,
            Node::Typed(_) => self.after_list(n + 1),
            _ => n + 1,
        }
    }

    // the node behind a `Typed` is always its list
    fn after_list(&self, n: usize) -> usize {
        match self.nodes.get(n) {
            Some(Node::List { end, .. }) => *end as usize,
            _ => n,
        }
    }

    fn value(&self, n: usize, id: u64) -> Value<'_> {
        match self.nodes[n] {
            Node::Omitted => Value::Omitted,
            Node::Derived => Value::Derived,
            Node::Integer(v) => Value::Integer(v),
            Node::Real(v) => Value::Real(v),
            Node::Text(s) => Value::Text(self.text_at(s)),
            Node::Word(s) => Value::Word(self.text_at(s)),
            Node::Binary(s) => Value::Binary(self.text_at(s)),
            Node::Reference(id) => Value::Reference(id),
            Node::List { count, .. } => Value::List(Values {
                table: self,
                id,
                next: n + 1,
                left: count as usize,
            }),
            Node::Typed(name) => Value::Typed(self.record(n, name, id)),
        }
    }

    fn record(&self, n: usize, name: Span, id: u64) -> Record<'_> {
        let count = match self.nodes.get(n + 1) {
            Some(Node::List { count, .. }) => *count as usize,
            _ => 0,
        };
        Record {
            name: self.text_at(name),
            values: Values {
                table: self,
                id,
                next: n + 2,
                left: count,
            },
        }
    }
}

/// One numbered entity: a simple one (`#1=LINE(…)`) has one record, a complex one (`#1=(A(…)B(…))`) one for each of its types.
#[derive(Clone, Copy)]
pub struct Entity<'a> {
    table: &'a Table<'a>,
    slot: usize,
}

impl<'a> Entity<'a> {
    pub fn id(&self) -> u64 {
        self.table.slots[self.slot].id
    }

    /// Its place in the file: 0 for the first entity.
    pub fn place(&self) -> usize {
        self.slot
    }

    /// Whether it is written as a complex entity.
    pub fn is_complex(&self) -> bool {
        let n = self.table.slots[self.slot].node as usize;
        matches!(self.table.nodes[n], Node::List { .. })
    }

    pub fn records(&self) -> impl Iterator<Item = Record<'a>> {
        let (table, id) = (self.table, self.id());
        let n = table.slots[self.slot].node as usize;
        let (next, left) = match table.nodes[n] {
            Node::List { count, .. } => (n + 1, count as usize),
            _ => (n, 1),
        };
        Values {
            table,
            id,
            next,
            left,
        }
        .filter_map(|v| match v {
            Value::Typed(r) => Some(r),
            _ => None,
        })
    }

    /// Its record of type `name`, when it has one.
    pub fn record(&self, name: &str) -> Option<Record<'a>> {
        self.records().find(|r| r.name == name)
    }

    /// The record of a simple entity. `None` for a complex one.
    pub fn simple(&self) -> Option<Record<'a>> {
        if self.is_complex() {
            return None;
        }
        self.records().next()
    }

    /// The record of a simple entity that has to be a `name`.
    pub fn must_be(&self, name: &str) -> Result<Record<'a>, String> {
        self.simple()
            .filter(|r| r.name == name)
            .ok_or_else(|| format!("{}: should be a {name}", self.label()))
    }

    pub fn is(&self, name: &str) -> bool {
        self.record(name).is_some()
    }

    /// Its type, or the types of a complex entity joined by `+`: as many as fit in a message, which a file may cause a hundred
    /// thousand times.
    pub fn type_name(&self) -> String {
        let mut out = String::new();
        for r in self.records() {
            if !out.is_empty() {
                out.push('+');
            }
            if out.len() + r.name.len() > MAX_LABEL && !out.is_empty() {
                out.push('…');
                break;
            }
            out += r.name;
        }
        out
    }

    /// `#12 LINE`, for messages.
    pub fn label(&self) -> String {
        format!("#{} {}", self.id(), self.type_name())
    }
}

/// A type name with its values: a simple entity, one part of a complex one, or a typed value such as `LENGTH_MEASURE(25.4)`.
#[derive(Clone, Copy)]
pub struct Record<'a> {
    name: &'a str,
    values: Values<'a>,
}

/// A value of a [`Record`] or of a list in it.
#[derive(Clone, Copy)]
pub enum Value<'a> {
    /// `$`
    Omitted,
    /// `*`
    Derived,
    Integer(i64),
    Real(f64),
    /// `'text'` as written, without its quotes; [`Record::text`] decodes it.
    Text(&'a str),
    /// `.WORD.` without its dots.
    Word(&'a str),
    /// `"0F"` without its quotes.
    Binary(&'a str),
    Reference(u64),
    List(Values<'a>),
    Typed(Record<'a>),
}

impl<'a> Value<'a> {
    fn kind(&self) -> &'static str {
        match self {
            Value::Omitted => "omitted ($)",
            Value::Derived => "derived (*)",
            Value::Integer(_) | Value::Real(_) => "a number",
            Value::Text(_) => "a text",
            Value::Word(_) => "a word",
            Value::Binary(_) => "binary data",
            Value::Reference(_) => "a reference",
            Value::List(_) => "a list",
            Value::Typed(_) => "a typed value",
        }
    }

    /// An integer or a real number.
    pub fn number(&self) -> Option<f64> {
        match *self {
            Value::Integer(v) => Some(v as f64),
            Value::Real(v) => Some(v),
            _ => None,
        }
    }
}

/// The values of a list or a record, in order.
#[derive(Clone, Copy)]
pub struct Values<'a> {
    table: &'a Table<'a>,
    id: u64,
    next: usize,
    left: usize,
}

impl<'a> Iterator for Values<'a> {
    type Item = Value<'a>;

    fn next(&mut self) -> Option<Value<'a>> {
        self.left = self.left.checked_sub(1)?;
        let v = self.table.value(self.next, self.id);
        self.next = self.table.after(self.next);
        Some(v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for Values<'_> {}

impl<'a> Record<'a> {
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// How many values it has.
    pub fn len(&self) -> usize {
        self.values.left
    }

    pub fn is_empty(&self) -> bool {
        self.values.left == 0
    }

    pub fn values(&self) -> Values<'a> {
        self.values
    }

    /// An error about this record, with the entity's number and type in front.
    pub fn error(&self, what: impl std::fmt::Display) -> String {
        format!("#{} {}: {what}", self.values.id, self.name)
    }

    /// Value `i`, whatever it is.
    pub fn value(&self, i: usize) -> Result<Value<'a>, String> {
        let mut v = self.values;
        v.nth(i).ok_or_else(|| {
            self.error(format!(
                "value {} is missing (it has {})",
                i + 1,
                self.values.left
            ))
        })
    }

    fn wrong(&self, i: usize, want: &str, v: &Value) -> String {
        self.error(format!(
            "value {} should be {want}, but is {}",
            i + 1,
            v.kind()
        ))
    }

    fn typed<T>(
        &self,
        i: usize,
        want: &str,
        f: impl Fn(&Value<'a>) -> Option<T>,
    ) -> Result<T, String> {
        let v = self.value(i)?;
        f(&v).ok_or_else(|| self.wrong(i, want, &v))
    }

    fn all<T>(
        &self,
        i: usize,
        want: &str,
        f: impl Fn(&Value<'a>) -> Option<T>,
    ) -> Result<Vec<T>, String> {
        self.list(i)?
            .map(|v| f(&v).ok_or_else(|| self.wrong(i, want, &v)))
            .collect()
    }

    /// Whether value `i` is `$`.
    pub fn is_omitted(&self, i: usize) -> Result<bool, String> {
        Ok(matches!(self.value(i)?, Value::Omitted))
    }

    /// A number, written as an integer or a real.
    pub fn number(&self, i: usize) -> Result<f64, String> {
        self.typed(i, "a number", Value::number)
    }

    pub fn integer(&self, i: usize) -> Result<i64, String> {
        self.typed(i, "a whole number", |v| match v {
            Value::Integer(n) => Some(*n),
            _ => None,
        })
    }

    /// The word of `.WORD.`
    pub fn word(&self, i: usize) -> Result<&'a str, String> {
        self.typed(i, "a word", |v| match v {
            Value::Word(w) => Some(*w),
            _ => None,
        })
    }

    /// `.T.` or `.F.`
    pub fn flag(&self, i: usize) -> Result<bool, String> {
        self.typed(i, ".T. or .F.", |v| match v {
            Value::Word("T") => Some(true),
            Value::Word("F") => Some(false),
            _ => None,
        })
    }

    /// A text, decoded: at most its first 200 characters.
    pub fn text(&self, i: usize) -> Result<String, String> {
        self.typed(i, "a text", |v| match v {
            Value::Text(t) => Some(text::decode(t)),
            _ => None,
        })
    }

    /// A typed value such as `LENGTH_MEASURE(25.4)`.
    pub fn record(&self, i: usize) -> Result<Record<'a>, String> {
        self.typed(i, "a typed value", |v| match v {
            Value::Typed(r) => Some(*r),
            _ => None,
        })
    }

    pub fn list(&self, i: usize) -> Result<Values<'a>, String> {
        self.typed(i, "a list", |v| match v {
            Value::List(l) => Some(*l),
            _ => None,
        })
    }

    /// A list of numbers.
    pub fn numbers(&self, i: usize) -> Result<Vec<f64>, String> {
        self.all(i, "a list of numbers", Value::number)
    }

    /// A list of whole numbers.
    pub fn integers(&self, i: usize) -> Result<Vec<i64>, String> {
        self.all(i, "a list of whole numbers", |v| match v {
            Value::Integer(n) => Some(*n),
            _ => None,
        })
    }

    /// The entity value `i` refers to.
    pub fn entity(&self, i: usize) -> Result<Entity<'a>, String> {
        let id = self.typed(i, "a reference", |v| match v {
            Value::Reference(id) => Some(*id),
            _ => None,
        })?;
        self.follow(id)
    }

    /// The entities a list refers to.
    pub fn entities(&self, i: usize) -> Result<Vec<Entity<'a>>, String> {
        self.all(i, "a list of references", |v| match v {
            Value::Reference(id) => Some(*id),
            _ => None,
        })?
        .into_iter()
        .map(|id| self.follow(id))
        .collect()
    }

    fn follow(&self, id: u64) -> Result<Entity<'a>, String> {
        self.values
            .table
            .get(id)
            .ok_or_else(|| self.error(format!("refers to #{id}, which the file does not have")))
    }
}
