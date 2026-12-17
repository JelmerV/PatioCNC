//! A 64-bit fingerprint or key in a saved record, written as 16 lowercase hex digits (`"00c0ffee00000001"`): a JSON
//! number of the full 64-bit range is read as a double by many tools, which changes it. Use with
//! `#[serde(with = "hex64")]` on a `u64` field. A number is still read, for the records written before the text form.
use serde::{Deserialize, Deserializer, Serializer};

pub(crate) fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("{v:016x}"))
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Form {
        Number(u64),
        Text(String),
    }
    match Form::deserialize(d)? {
        Form::Number(v) => Ok(v),
        Form::Text(s) => u64::from_str_radix(&s, 16)
            .ok()
            .filter(|_| !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| serde::de::Error::custom("not a 64-bit number in hex digits")),
    }
}
