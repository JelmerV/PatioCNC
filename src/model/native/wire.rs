//! A shape as a project file and a recovery copy hold it: every read and write of a [`LoopData`] goes through here, so the
//! checks are made in one place. What each field means: the [module above](super).
use super::super::{is_false, operation_ids, Fillet, FingerSpec, LoopData, Place, Points};
use super::record::WireRecord;
use super::{Native, NativeError};
use crate::curve::{Contour, NodeType, Numbers, Seg};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::text::Letter;
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A segment on the wire: `["L",x,y]`, `["A",x,y,bulge]` or `["C",x1,y1,x2,y2,x,y]`.
struct WireSeg(Seg);

fn serialize_seg<S: Serializer>(seg: &Seg, s: S) -> Result<S::Ok, S::Error> {
    let (tag, nums): (&str, &[f64]) = match seg {
        Seg::Line { to } => ("L", &[to[0], to[1]]),
        Seg::Arc { to, bulge } => ("A", &[to[0], to[1], *bulge]),
        Seg::Cubic { c1, c2, to } => ("C", &[c1[0], c1[1], c2[0], c2[1], to[0], to[1]]),
    };
    let mut seq = s.serialize_seq(Some(nums.len() + 1))?;
    seq.serialize_element(tag)?;
    for n in nums {
        seq.serialize_element(n)?;
    }
    seq.end()
}

fn serialize_segs<S: Serializer>(segs: &[Seg], s: S) -> Result<S::Ok, S::Error> {
    struct One<'a>(&'a Seg);
    impl Serialize for One<'_> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            serialize_seg(self.0, s)
        }
    }
    s.collect_seq(segs.iter().map(One))
}

impl<'de> Deserialize<'de> for WireSeg {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = WireSeg;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(r#"a curve segment such as ["L",x,y], ["A",x,y,bulge] or ["C",x1,y1,x2,y2,x,y]"#)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<WireSeg, A::Error> {
                let tag: String = a
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let want = match tag.as_str() {
                    "L" => 2,
                    "A" => 3,
                    "C" => 6,
                    _ => {
                        return Err(de::Error::invalid_value(
                            de::Unexpected::Str(&tag),
                            &"\"L\", \"A\" or \"C\"",
                        ))
                    }
                };
                let mut n = [0.0f64; 6];
                for (i, slot) in n.iter_mut().take(want).enumerate() {
                    *slot = a
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(i + 1, &self))?;
                }
                if a.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(want + 2, &self));
                }
                Ok(WireSeg(match tag.as_str() {
                    "L" => Seg::Line { to: [n[0], n[1]] },
                    "A" => Seg::Arc {
                        to: [n[0], n[1]],
                        bulge: n[2],
                    },
                    _ => Seg::Cubic {
                        c1: [n[0], n[1]],
                        c2: [n[2], n[3]],
                        to: [n[4], n[5]],
                    },
                }))
            }
        }
        d.deserialize_seq(V)
    }
}

/// The letter of a node type in `n`.
fn letter(t: NodeType) -> char {
    match t {
        NodeType::Corner => 'c',
        NodeType::Smooth => 's',
        NodeType::Symmetric => 'y',
    }
}

/// The node types that the letters `n` name; `None` for any other letter.
fn node_types(n: &str) -> Option<Vec<NodeType>> {
    n.chars()
        .map(|c| match c {
            'c' => Some(NodeType::Corner),
            's' => Some(NodeType::Smooth),
            'y' => Some(NodeType::Symmetric),
            _ => None,
        })
        .collect()
}

/// A contour on the wire: start `s`, segments `g` and, when it has them, node types `n`. Closure is the shape's `c`.
#[derive(Deserialize)]
struct WireContour {
    s: [f64; 2],
    g: Vec<WireSeg>,
    #[serde(default)]
    n: Option<String>,
}

/// [`WireContour`] as it is written, borrowed from the shape.
#[derive(Serialize)]
struct WireContourRef<'a> {
    s: [f64; 2],
    #[serde(serialize_with = "serialize_segs")]
    g: &'a [Seg],
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<String>,
}

impl<'a> WireContourRef<'a> {
    fn of(c: &'a Contour) -> Self {
        let types = c.types();
        WireContourRef {
            s: c.start,
            g: &c.segs,
            n: (!types.is_empty()).then(|| types.iter().map(|&t| letter(t)).collect()),
        }
    }
}

/// The geometry of a contour in its wire form (`{"s":[x,y],"g":[…]}`), for keys that hash what a cut reads: without the node
/// types, which no cut reads.
pub fn wire(c: &Contour) -> impl Serialize + '_ {
    #[derive(Serialize)]
    struct Geometry<'a> {
        s: [f64; 2],
        #[serde(serialize_with = "serialize_segs")]
        g: &'a [Seg],
    }
    Geometry {
        s: c.start,
        g: &c.segs,
    }
}

/// A [`Fillet`] as it is read and written: its points with the runs of their numbers.
#[derive(Clone, Serialize, Deserialize)]
pub(in crate::model) struct FilletWire {
    source: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ids: Option<Vec<u32>>,
    radius: f64,
    corners: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "is_false")]
    curve: bool,
}

impl From<Fillet> for FilletWire {
    fn from(f: Fillet) -> Self {
        let ids = f.source.numbers().runs();
        FilletWire {
            source: f.source.to_vec(),
            ids: (!ids.is_empty()).then_some(ids),
            radius: f.radius,
            corners: f.corners,
            curve: f.curve,
        }
    }
}

impl TryFrom<FilletWire> for Fillet {
    type Error = NativeError;
    fn try_from(w: FilletWire) -> Result<Self, NativeError> {
        let mut source = crate::model::Points::new(w.source);
        source.renumber(read_numbers(w.ids, source.count())?);
        Ok(Fillet {
            source,
            radius: w.radius,
            corners: w.corners,
            curve: w.curve,
        })
    }
}

/// The chosen start. A PutiaCNC file has the part of the way round the outline, which is kept as a place on no node until the loader
/// puts it on one (`persistence::compat`).
fn start<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Place>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Start {
        Round(f64),
        Place(Place),
    }
    Ok(Option::deserialize(d)?.map(|s| match s {
        Start::Round(at) => Place { node: 0, at },
        Start::Place(p) => p,
    }))
}

/// `LoopData` as it is read. The field order is the one it was always written in, so a legacy shape's bytes do not change.
#[derive(Deserialize)]
pub(in crate::model) struct LoopWire {
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    id: ObjectId,
    #[serde(default)]
    c: u8,
    // compat(L-PROJ-04): see docs/legacy.md. `"ops"` is read as `"op"` and written back as `"op"`.
    #[serde(default, rename = "op", alias = "ops", with = "operation_ids")]
    ops: Vec<OperationId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rc: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    el: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lay: Option<LayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fj: Option<FingerSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fillet: Option<Box<Fillet>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    hide: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    lock: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "start"
    )]
    start: Option<Place>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arr: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    letter: Option<Letter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cv: Option<WireContour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ce: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pr: Option<WireRecord>,
    /// The numbers of the nodes, as runs ([`Numbers::runs`]); none for 1, 2, 3….
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ids: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pts: Option<Vec<i64>>,
}

/// `LoopData` as it is written, borrowed: [`LoopWire`]'s fields in its order. (A serializer that marks skipped fields,
/// `fingerprint::Fp`, sees the optional ones too: its in-memory values change when one is added.)
#[derive(Serialize)]
struct LoopWireRef<'a> {
    #[serde(skip_serializing_if = "ObjectId::is_none")]
    id: ObjectId,
    c: u8,
    #[serde(rename = "op", serialize_with = "operation_ids::serialize")]
    ops: &'a [OperationId],
    #[serde(skip_serializing_if = "Option::is_none")]
    rc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    el: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pt: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lay: Option<LayerId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fj: Option<&'a FingerSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fillet: Option<&'a Fillet>,
    #[serde(skip_serializing_if = "str::is_empty")]
    name: &'a str,
    #[serde(skip_serializing_if = "is_false")]
    hide: bool,
    #[serde(skip_serializing_if = "is_false")]
    lock: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arr: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    letter: Option<Letter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cv: Option<WireContourRef<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ce: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pr: Option<WireRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ids: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pts: Option<&'a [i64]>,
}

impl Serialize for LoopData {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // a contour that is no longer what the shape says (`native`) is not saved: the points are
        let native = self.native();
        // every field named, so a new one cannot be left out of the file unnoticed
        let LoopData {
            id,
            c,
            ops,
            rc,
            cr,
            el,
            pt,
            grp,
            lay,
            fj,
            fillet,
            name,
            hide,
            lock,
            start,
            arr,
            letter,
            pts,
            cv: _,
        } = self;
        LoopWireRef {
            id: *id,
            c: *c,
            ops,
            rc: *rc,
            cr: *cr,
            el: *el,
            pt: *pt,
            grp: *grp,
            lay: *lay,
            fj: fj.as_ref(),
            fillet: fillet.as_deref(),
            name,
            hide: *hide,
            lock: *lock,
            start: *start,
            arr: *arr,
            letter: *letter,
            cv: native.map(|n| WireContourRef::of(n.contour())),
            ce: native.and_then(Native::error_bound),
            pr: native.and_then(Native::primitive).map(WireRecord::of),
            ids: native
                .map_or(pts.numbers(), |n| n.contour().numbers())
                .runs(),
            pts: native.is_none().then_some(pts),
        }
        .serialize(s)
    }
}

/// The numbers of `count` nodes from the runs `ids` of a file.
fn read_numbers(ids: Option<Vec<u32>>, count: usize) -> Result<Numbers, NativeError> {
    match ids {
        Some(runs) if runs.is_empty() => Err(NativeError::NodeNumbers),
        Some(runs) => Numbers::from_runs(&runs, count).ok_or(NativeError::NodeNumbers),
        None => Ok(Numbers::default()),
    }
}

impl TryFrom<LoopWire> for LoopData {
    type Error = NativeError;
    fn try_from(w: LoopWire) -> Result<Self, NativeError> {
        let mut l = LoopData {
            id: w.id,
            c: w.c,
            ops: w.ops,
            rc: w.rc,
            cr: w.cr,
            el: w.el,
            pt: w.pt,
            grp: w.grp,
            lay: w.lay,
            fj: w.fj,
            fillet: w.fillet,
            name: w.name,
            hide: w.hide,
            lock: w.lock,
            start: w.start,
            arr: w.arr,
            letter: w.letter,
            pts: Points::default(),
            cv: None,
        };
        let Some(cv) = w.cv else {
            if w.ce.is_some() {
                return Err(NativeError::BadErrorBound);
            }
            if w.pr.is_some() {
                return Err(NativeError::BadRecord);
            }
            l.pts = crate::model::Points::new(w.pts.ok_or(NativeError::NoGeometry)?);
            l.pts.renumber(read_numbers(w.ids, l.pts.count())?);
            return Ok(l);
        };
        if w.pts.is_some() {
            return Err(NativeError::BothGeometries);
        }
        for (name, set) in [
            ("cr", w.cr.is_some()),
            ("el", w.el.is_some()),
            ("rc", w.rc.is_some()),
            ("pt", w.pt.is_some()),
        ] {
            if set {
                return Err(NativeError::Hint(name));
            }
        }
        let closed = match w.c {
            0 => false,
            1 => true,
            _ => return Err(NativeError::Closure),
        };
        let mut contour = Contour::new(cv.s);
        contour.segs = cv.g.into_iter().map(|s| s.0).collect();
        if closed {
            // a closed contour ends exactly at its start: anything else is not the contour that was saved
            if contour.end() != contour.start {
                return Err(NativeError::Closure);
            }
            contour.closed = true;
        }
        contour
            .validate()
            .map_err(|e| NativeError::Geometry(e.to_string()))?;
        if let Some(n) = &cv.n {
            contour = node_types(n)
                .filter(|t| t.len() == contour.node_count())
                .and_then(|t| contour.with_types(t).ok())
                .ok_or(NativeError::NodeTypes)?;
        }
        contour.renumber(read_numbers(w.ids, contour.node_count())?);
        l.set_native(contour, w.ce)?;
        if let Some(pr) = w.pr {
            l.attach_primitive(pr.read()?)?;
        }
        Ok(l)
    }
}
