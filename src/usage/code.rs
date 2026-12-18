//! [`Code`]: a name written in the source, the only kind of text an event may hold.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The longest code a reader accepts: action, job and diagnostic names are short, a panic location is a source path.
pub const MAX_LEN: usize = 96;

/// The most distinct codes a reader keeps (a process reading many bundles meets a few hundred). Past it a new name reads as
/// [`Code::OVERFLOW`], so a hostile file cannot make the reader grow without end.
const MAX_NAMES: usize = 8192;

/// A name from the source: an `ActionId` variant, a job name, a diagnostic code, a source file of a panic. It holds a
/// `&'static str`, so the recorder can only ever store a literal (or a name built once from one); it never holds a file
/// name, a path or anything the user typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Code(&'static str);

impl Code {
    /// What a reader returns for a name past its limit of distinct names.
    pub const OVERFLOW: Code = Code("?");

    pub const fn new(name: &'static str) -> Code {
        Code(name)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// Whether `s` has the shape of a code: 1 to [`MAX_LEN`] bytes of ASCII letters, digits and `_ - . / :`. Spaces, other
    /// punctuation and anything outside ASCII are refused, which rules out sentences, most file names and typed text.
    pub fn is_valid(s: &str) -> bool {
        !s.is_empty()
            && s.len() <= MAX_LEN
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':'))
    }

    /// The code for a name read back from a journal, kept once per distinct name for the life of the process. `None` for a
    /// name without the shape of a code.
    pub fn intern(s: &str) -> Option<Code> {
        if !Code::is_valid(s) {
            return None;
        }
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = names.get(s) {
            return Some(Code(n));
        }
        if names.len() >= MAX_NAMES {
            return Some(Code::OVERFLOW);
        }
        let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
        names.insert(leaked);
        Some(Code(leaked))
    }
}

impl Code {
    /// The code of a panic's source location (`Location::file`): `\\` read as `/`, and only the part from the last `src/`
    /// on (`gui/src/main.rs` becomes `src/main.rs`), so a path to a home folder or a registry checkout (which names the
    /// user) never comes through. `None` when what is left is not a code. Kept once per distinct location, like
    /// [`Code::intern`].
    pub fn source_location(file: &str) -> Option<Code> {
        let b = file.as_bytes();
        let sep = |c: u8| c == b'/' || c == b'\\';
        // the start of the last `src` followed by a separator, else the file name alone
        let from = (0..b.len().saturating_sub(3))
            .rev()
            .find(|&i| &b[i..i + 3] == b"src" && sep(b[i + 3]) && (i == 0 || sep(b[i - 1])))
            .or_else(|| b.iter().rposition(|c| sep(*c)).map(|i| i + 1))
            .unwrap_or(0);
        let tail = &b[from..];
        if tail.len() > MAX_LEN {
            return None;
        }
        let mut buf = [0u8; MAX_LEN];
        for (d, s) in buf.iter_mut().zip(tail) {
            *d = if *s == b'\\' { b'/' } else { *s };
        }
        Code::intern(std::str::from_utf8(&buf[..tail.len()]).ok()?)
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Code {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Code;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a code name")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Code, E> {
                Code::intern(v).ok_or_else(|| E::custom("a name that is not a code"))
            }
        }
        d.deserialize_str(V)
    }
}
