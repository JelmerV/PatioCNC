//! A 64-bit fingerprint of any `Serialize` value, worked out without allocating: a `serde::Serializer` that feeds every primitive it
//! is given straight into an FNV-1a style hash (floats by their bits). `history::part_fingerprints` uses it so a continuous edit (a
//! drag) can tell, frame by frame, whether the drawing or the rest of the project changed without cloning the project.
use serde::ser::{self, Serialize};
use std::fmt;

const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// The running hash. Its values are saved in project files (a relief recipe's `inputs`, the keys of fitted joints), so a change
/// to how it mixes makes every saved one stale: `generators::relief::tests::inputs_are_pinned` fails when it does.
///
/// Four lanes that take the words in turn, so the multiplies of neighbouring words do not wait on each other
/// (a 5,000-shape drawing is about a million words, hashed every frame of a panel's continuous edit).
#[derive(Clone, Copy)]
pub struct Fp([u64; 4]);

impl Default for Fp {
    fn default() -> Self {
        Fp([OFFSET, OFFSET ^ 1, OFFSET ^ 2, OFFSET ^ 3])
    }
}

#[inline(always)]
fn mix(h: u64, v: u64) -> u64 {
    let h = (h ^ v).wrapping_mul(PRIME);
    h ^ (h >> 29)
}

impl Fp {
    #[inline(always)]
    pub fn u64(&mut self, v: u64) {
        // the word goes into the oldest lane, which then becomes the newest: the lanes rotate, so the order of words still counts
        let [a, b, c, d] = self.0;
        self.0 = [b, c, d, mix(a, v)];
    }
    pub fn bytes(&mut self, b: &[u8]) {
        self.u64(b.len() as u64);
        let mut it = b.chunks_exact(8);
        for c in &mut it {
            let mut w = [0u8; 8];
            w.copy_from_slice(c);
            self.u64(u64::from_le_bytes(w));
        }
        let mut w = [0u8; 8];
        let r = it.remainder();
        w[..r.len()].copy_from_slice(r);
        self.u64(u64::from_le_bytes(w));
    }
    pub fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }
    pub fn value<T: Serialize + ?Sized>(&mut self, v: &T) {
        // the serializer never fails: every `Error` path below is unreachable, so the result can be dropped
        let _ = v.serialize(&mut *self);
    }
    pub fn finish(self) -> u64 {
        self.0.iter().fold(OFFSET, |h, &l| mix(h, l))
    }
}

/// The fingerprint of one value.
pub fn of<T: Serialize + ?Sized>(v: &T) -> u64 {
    let mut f = Fp::default();
    f.value(v);
    f.finish()
}

#[derive(Debug)]
pub struct Never;
impl fmt::Display for Never {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("fingerprint")
    }
}
impl std::error::Error for Never {}
impl ser::Error for Never {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Never
    }
}

// Tags keep `None` apart from `Some(0)`, an empty list apart from a missing field, and so on.
const T_NONE: u64 = 1;
const T_SOME: u64 = 2;
const T_UNIT: u64 = 3;
const T_SEQ: u64 = 4;
const T_MAP: u64 = 5;
const T_END: u64 = 6;
const T_VARIANT: u64 = 7;

impl ser::Serializer for &mut Fp {
    type Ok = ();
    type Error = Never;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn serialize_bool(self, v: bool) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_i16(self, v: i16) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_i32(self, v: i32) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_i64(self, v: i64) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), Never> {
        self.u64(v);
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), Never> {
        self.f64(v as f64);
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> Result<(), Never> {
        self.f64(v);
        Ok(())
    }
    fn serialize_char(self, v: char) -> Result<(), Never> {
        self.u64(v as u64);
        Ok(())
    }
    fn serialize_str(self, v: &str) -> Result<(), Never> {
        self.bytes(v.as_bytes());
        Ok(())
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<(), Never> {
        self.bytes(v);
        Ok(())
    }
    fn serialize_none(self) -> Result<(), Never> {
        self.u64(T_NONE);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<(), Never> {
        self.u64(T_SOME);
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Never> {
        self.u64(T_UNIT);
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Never> {
        self.u64(T_UNIT);
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, i: u32, _: &'static str) -> Result<(), Never> {
        self.u64(T_VARIANT);
        self.u64(i as u64);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), Never> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        v: &T,
    ) -> Result<(), Never> {
        self.u64(T_VARIANT);
        self.u64(i as u64);
        v.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self, Never> {
        self.u64(T_SEQ);
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, Never> {
        self.u64(T_SEQ);
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        self.u64(T_SEQ);
        Ok(self)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Never> {
        self.u64(T_VARIANT);
        self.u64(i as u64);
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self, Never> {
        self.u64(T_MAP);
        Ok(self)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        self.u64(T_MAP);
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Never> {
        self.u64(T_VARIANT);
        self.u64(i as u64);
        Ok(self)
    }
}

macro_rules! seq_like {
    ($tr:ident, $f:ident) => {
        impl<'a> ser::$tr for &'a mut Fp {
            type Ok = ();
            type Error = Never;
            fn $f<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Never> {
                v.serialize(&mut **self)
            }
            fn end(self) -> Result<(), Never> {
                self.u64(T_END);
                Ok(())
            }
        }
    };
}
seq_like!(SerializeSeq, serialize_element);
seq_like!(SerializeTuple, serialize_element);
seq_like!(SerializeTupleStruct, serialize_field);
seq_like!(SerializeTupleVariant, serialize_field);

impl ser::SerializeMap for &mut Fp {
    type Ok = ();
    type Error = Never;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Result<(), Never> {
        k.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Never> {
        v.serialize(&mut **self)
    }
    fn end(self) -> Result<(), Never> {
        self.u64(T_END);
        Ok(())
    }
}

macro_rules! struct_like {
    ($tr:ident) => {
        impl<'a> ser::$tr for &'a mut Fp {
            type Ok = ();
            type Error = Never;
            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                k: &'static str,
                v: &T,
            ) -> Result<(), Never> {
                self.bytes(k.as_bytes());
                v.serialize(&mut **self)
            }
            // a skipped field (`skip_serializing_if`) still leaves a mark, so moving a value between two optional fields is seen
            fn skip_field(&mut self, k: &'static str) -> Result<(), Never> {
                self.u64(T_NONE);
                self.bytes(k.as_bytes());
                Ok(())
            }
            fn end(self) -> Result<(), Never> {
                self.u64(T_END);
                Ok(())
            }
        }
    };
}
struct_like!(SerializeStruct);
struct_like!(SerializeStructVariant);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_values_agree_and_any_change_shows() {
        let a = (vec![1.0f64, 2.0], Some("x".to_string()), 3i64);
        assert_eq!(of(&a), of(&a.clone()));
        assert_ne!(
            of(&a),
            of(&(vec![1.0f64, 2.5], Some("x".to_string()), 3i64))
        );
        assert_ne!(of(&a), of(&(vec![1.0f64, 2.0], None::<String>, 3i64)));
        assert_ne!(
            of(&a),
            of(&(vec![1.0f64, 2.0, 0.0], Some("x".to_string()), 3i64))
        );
        // -0.0 and 0.0 are different bits: a value typed back to the other zero is a change (rare, and harmless)
        assert_ne!(of(&0.0f64), of(&-0.0f64));
    }

    #[test]
    fn the_order_of_words_counts_in_every_lane() {
        let a = [1i64, 2, 3, 4, 5, 6, 7, 8, 9];
        let mut seen = std::collections::BTreeSet::new();
        assert!(seen.insert(of(&a)));
        // swaps between the same lane (four apart) and between neighbouring lanes
        for (i, j) in [(0, 4), (4, 8), (0, 1), (2, 3), (7, 8)] {
            let mut b = a;
            b.swap(i, j);
            assert!(
                seen.insert(of(&b)),
                "swapping words {i} and {j} must change the fingerprint"
            );
        }
        assert_ne!(of(&[0i64; 4]), of(&[0i64; 8]));
        assert_ne!(of(&vec![0i64; 3]), of(&vec![0i64; 7]));
    }

    #[test]
    fn nesting_is_not_ambiguous() {
        assert_ne!(of(&vec![vec![1u64], vec![]]), of(&vec![vec![], vec![1u64]]));
        assert_ne!(of(&("ab", "c")), of(&("a", "bc")));
    }
}
