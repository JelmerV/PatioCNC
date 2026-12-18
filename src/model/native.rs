//! Native curve geometry on a shape (native curves CV2a, decision CVD2): the wire form of `LoopData`, its checks, the
//! derived points and the project format version a file needs.
//!
//! A native shape stores a [`Contour`] (lines, circular arcs, cubic Béziers in mm) as its authoritative geometry. On disk it
//! is the compact `cv` field, `{"s":[x,y],"g":[["L",x,y],["A",x,y,bulge],["C",x1,y1,x2,y2,x,y]]}`, with open or closed in
//! `c` as for every shape, and **no** `pts`: the points every consumer reads today are derived by certified lowering at
//! [`DERIVE_TOL_MM`] whenever the shape is read or its geometry set. A legacy shape (no `cv`) is read and written exactly as
//! before. Every deserialization path (project file, recovery, clipboard, history) goes through [`LoopWire`], so derived
//! points can never be stale on arrival.
//!
//! A shape whose points were changed by an edit that does not know native geometry is no longer what its contour says:
//! [`LoopData::native`] then answers `None`, and writing it saves its points as a legacy shape. The contour is never saved
//! stale.
use super::{is_false, operation_ids, FingerSpec, LoopData};
use crate::curve::{Contour, LowerLimits, Seg};
use crate::i18n;
use crate::ids::{LayerId, ObjectId, OperationId};
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The tolerance (mm, Hausdorff) a native shape's points are derived at: the source stage's share of the default 0.02 mm job
/// accuracy (CV0's stage budget), approved with the CV2a schema.
pub const DERIVE_TOL_MM: f64 = 0.005;

/// The project format version a file holding native geometry is written in; a file without any stays version 2.
pub const NATIVE_VERSION: u32 = 3;

/// The format version without native geometry.
pub const PLAIN_VERSION: u32 = 2;

/// Why a native shape cannot be read or set.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeError {
    /// The contour is not valid, or its points cannot be derived (too large, too much work, collapsed).
    Geometry(String),
    /// Native geometry together with a drawn-shape hint (`cr`, `el`, `rc` or `pt`).
    Hint(&'static str),
    /// Native geometry together with saved points.
    BothGeometries,
    /// A shape with neither points nor native geometry.
    NoGeometry,
    /// `ce` without native geometry, or not a finite non-negative number.
    BadErrorBound,
    /// `c` disagrees with the contour's closure, or is neither 0 nor 1.
    Closure,
}

impl std::fmt::Display for NativeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            NativeError::Geometry(e) => {
                i18n::tr_f("A curved shape is not valid: {e}.", &[("e", e)])
            }
            NativeError::Hint(h) => i18n::tr_f(
                "A curved shape also carries the drawn-shape mark \"{h}\".",
                &[("h", h)],
            ),
            NativeError::BothGeometries => i18n::tr("A curved shape also has saved points.").into(),
            NativeError::NoGeometry => i18n::tr("A shape has no points.").into(),
            NativeError::BadErrorBound => {
                i18n::tr("A shape's approximation bound is not valid.").into()
            }
            NativeError::Closure => {
                i18n::tr("A curved shape's open or closed mark does not match its outline.").into()
            }
        };
        f.write_str(&s)
    }
}

impl std::error::Error for NativeError {}

/// A 64-bit FNV-1a fingerprint of a point list, to tell whether points still are the ones derived from a contour.
fn fingerprint(pts: &[i64]) -> u64 {
    pts.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| {
        v.to_le_bytes()
            .iter()
            .fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
    })
}

/// The points of `c` at [`DERIVE_TOL_MM`], on the 1/1000 mm grid.
pub fn derive_pts(c: &Contour) -> Result<Vec<i64>, NativeError> {
    let lowered = c
        .lower(DERIVE_TOL_MM, LowerLimits::default(), &|| false)
        .map_err(|e| NativeError::Geometry(e.to_string()))?;
    let (pts, _) = lowered
        .to_kernel()
        .map_err(|e| NativeError::Geometry(e.to_string()))?;
    Ok(pts)
}

/// Native geometry kept on a shape: the contour, the accumulated approximation bound and the fingerprint of the points derived
/// from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Native {
    contour: Contour,
    ce: Option<f64>,
    derived: u64,
}

impl Native {
    pub fn contour(&self) -> &Contour {
        &self.contour
    }
    /// The accumulated bound (mm) of the approximations made since the shape was authored or imported; `None` = exact.
    pub fn error_bound(&self) -> Option<f64> {
        self.ce
    }
}

fn check_bound(ce: Option<f64>) -> Result<(), NativeError> {
    match ce {
        Some(v) if !(v.is_finite() && v >= 0.0) => Err(NativeError::BadErrorBound),
        _ => Ok(()),
    }
}

impl LoopData {
    /// The shape's native contour, if it has one and its points are still the ones derived from it.
    pub fn native(&self) -> Option<&Native> {
        self.cv
            .as_ref()
            .filter(|n| n.derived == fingerprint(&self.pts))
    }

    /// Whether the shape holds native geometry that is current (see [`LoopData::native`]).
    pub fn is_native(&self) -> bool {
        self.native().is_some()
    }

    /// Make this a native shape: `c` becomes its authoritative geometry, its points are derived from it, its closure follows
    /// it and its drawn-shape hints are cleared. `ce` is the approximation bound already spent (`None` = exact). Nothing
    /// changes on an error.
    pub fn set_native(&mut self, c: Contour, ce: Option<f64>) -> Result<(), NativeError> {
        check_bound(ce)?;
        let pts = derive_pts(&c)?;
        self.c = u8::from(c.closed);
        self.rc = None;
        self.cr = None;
        self.el = None;
        self.pt = None;
        self.cv = Some(Native {
            derived: fingerprint(&pts),
            contour: c,
            ce,
        });
        self.pts = pts;
        Ok(())
    }

    /// Drop native geometry, keeping the current points as a legacy shape: the deliberate conversion to a polyline.
    pub fn drop_native(&mut self) {
        self.cv = None;
    }
}

/// A segment on the wire: `["L",x,y]`, `["A",x,y,bulge]` or `["C",x1,y1,x2,y2,x,y]`.
struct WireSeg(Seg);

impl Serialize for WireSeg {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (tag, nums): (&str, Vec<f64>) = match self.0 {
            Seg::Line { to } => ("L", vec![to[0], to[1]]),
            Seg::Arc { to, bulge } => ("A", vec![to[0], to[1], bulge]),
            Seg::Cubic { c1, c2, to } => ("C", vec![c1[0], c1[1], c2[0], c2[1], to[0], to[1]]),
        };
        let mut seq = s.serialize_seq(Some(nums.len() + 1))?;
        seq.serialize_element(tag)?;
        for n in nums {
            seq.serialize_element(&n)?;
        }
        seq.end()
    }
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

/// A contour on the wire: start `s` and segments `g`. Closure is the shape's `c`.
#[derive(Serialize, Deserialize)]
pub(super) struct WireContour {
    s: [f64; 2],
    g: Vec<WireSeg>,
}

/// `LoopData` as it is written and read. The field order is `LoopData`'s, so a legacy shape's bytes do not change. (A
/// serializer that marks skipped fields, `fingerprint::Fp`, sees the two new optional ones: its in-memory values changed.)
#[derive(Serialize, Deserialize)]
pub(super) struct LoopWire {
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
    ug: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lay: Option<LayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fj: Option<FingerSpec>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    hide: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    lock: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arr: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cv: Option<WireContour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ce: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pts: Option<Vec<i64>>,
}

impl From<LoopData> for LoopWire {
    fn from(l: LoopData) -> Self {
        // a contour whose points were since changed by a legacy edit is not saved: the points are
        let current = l.native().is_some();
        let (cv, ce, pts) = match l.cv {
            Some(n) if current => (
                Some(WireContour {
                    s: n.contour.start,
                    g: n.contour.segs.into_iter().map(WireSeg).collect(),
                }),
                n.ce,
                None,
            ),
            _ => (None, None, Some(l.pts)),
        };
        LoopWire {
            id: l.id,
            c: l.c,
            ops: l.ops,
            rc: l.rc,
            cr: l.cr,
            el: l.el,
            pt: l.pt,
            grp: l.grp,
            ug: l.ug,
            lay: l.lay,
            fj: l.fj,
            name: l.name,
            hide: l.hide,
            lock: l.lock,
            start: l.start,
            arr: l.arr,
            cv,
            ce,
            pts,
        }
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
            ug: w.ug,
            lay: w.lay,
            fj: w.fj,
            name: w.name,
            hide: w.hide,
            lock: w.lock,
            start: w.start,
            arr: w.arr,
            pts: Vec::new(),
            cv: None,
        };
        let Some(cv) = w.cv else {
            if w.ce.is_some() {
                return Err(NativeError::BadErrorBound);
            }
            l.pts = w.pts.ok_or(NativeError::NoGeometry)?;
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
        l.set_native(contour, w.ce)?;
        Ok(l)
    }
}

/// Whether `d` holds a shape with current native geometry anywhere it keeps shapes (the drawing and its Parts).
pub fn has_native(d: &super::ProjectData) -> bool {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .any(LoopData::is_native)
}

/// The format version a file holding `d` is written in: [`NATIVE_VERSION`] with native geometry, otherwise
/// [`PLAIN_VERSION`].
pub fn format_version(d: &super::ProjectData) -> u32 {
    if has_native(d) {
        NATIVE_VERSION
    } else {
        PLAIN_VERSION
    }
}

#[cfg(test)]
mod tests;
