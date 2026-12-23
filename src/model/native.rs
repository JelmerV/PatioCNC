//! Native curve geometry on a shape (native curves CV2a, decision CVD2): the wire form of `LoopData`, its checks, the
//! derived points and the project format version a file needs.
//!
//! A native shape stores a [`Contour`] (lines, circular arcs, cubic Béziers in mm) as its authoritative geometry. On disk it
//! is the compact `cv` field, `{"s":[x,y],"g":[["L",x,y],["A",x,y,bulge],["C",x1,y1,x2,y2,x,y]]}`, with open or closed in
//! `c` as for every shape, and **no** `pts`: the points every consumer reads today are derived by certified lowering at
//! [`DERIVE_TOL_MM`] whenever the shape is read or its geometry set. A legacy shape (no `cv`) is read and written exactly as
//! before. Every deserialization of a shape (a project file, a recovery copy) goes through [`LoopWire`], so derived points
//! can never be stale on arrival.
//!
//! A shape whose points were changed by an edit that does not know native geometry is no longer what its contour says:
//! [`LoopData::native`] then answers `None`, and writing it saves its points as a legacy shape. The contour is never saved
//! stale.
use super::{is_false, operation_ids, Fillet, FingerSpec, LoopData};
use crate::curve::{Affine, Contour, LowerError, LowerLimits, Seg};
use crate::i18n;
use crate::ids::{LayerId, ObjectId, OperationId};
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// The tolerance (mm, Hausdorff) a native shape's points are derived at, approved with the CV2a schema: a stage's share of the
/// default 0.02 mm job accuracy. CV0's table charges lowering to the motion stage, and CAM reads a native shape at the job's
/// motion share (`toolpath::accuracy`), which at the default is this, so these points are what it cuts.
pub const DERIVE_TOL_MM: f64 = 0.005;

/// The tolerance (mm) an arc is approximated within when a non-uniform map (a scale with different x and y factors) turns it
/// into cubics. The error made is added to the shape's bound `ce`.
pub const TRANSFORM_TOL_MM: f64 = 0.001;

/// The project format version a file holding native geometry is written in; a file without any stays version 2.
pub const NATIVE_VERSION: u32 = 3;

/// The project format version a file holding groups inside groups (`PartDef::children`) is written in, with or without native
/// geometry: an older build would drop them on its next save, so it must refuse the file.
pub const NESTED_VERSION: u32 = 4;

/// The project format version a file with more than one sheet (`ProjectData::sheets`) is written in: an older build would drop the
/// other sheets and cut everything from the first.
pub const SHEETS_VERSION: u32 = 5;

/// The format version without native geometry and nested groups.
pub const PLAIN_VERSION: u32 = 2;

/// Most points derived for one native shape. At [`DERIVE_TOL_MM`] a full circle of 10 m radius takes a few thousand points, so
/// this only refuses shapes no machine could cut; it bounds the work a few bytes of `cv` can ask for.
pub const MAX_SHAPE_POINTS: usize = 250_000;

/// Most points derived for all native shapes of one loaded file or recovery copy (see [`with_point_budget`]): about 80 MB of
/// points. A file whose curves need more is refused, never read coarser.
pub const MAX_LOAD_POINTS: usize = 5_000_000;

thread_local! {
    /// Points still allowed in the current [`with_point_budget`] scope on this thread; `None` = no scope.
    static BUDGET: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Run `f` with at most `max` derived points for all the native shapes it reads or sets on this thread, as a load of a whole
/// file does. Scopes nest: an inner one gets no more than the outer has left, and what it spends is spent for the outer too.
pub fn with_point_budget<T>(max: usize, f: impl FnOnce() -> T) -> T {
    struct Restore {
        outer: Option<usize>,
        start: usize,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            let left = BUDGET.with(Cell::get).unwrap_or(0);
            let spent = self.start.saturating_sub(left);
            BUDGET.with(|b| b.set(self.outer.map(|o| o.saturating_sub(spent))));
        }
    }
    let outer = BUDGET.with(Cell::get);
    let start = outer.map_or(max, |o| o.min(max));
    BUDGET.with(|b| b.set(Some(start)));
    let _restore = Restore { outer, start };
    f()
}

/// Why a native shape cannot be read or set.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeError {
    /// The contour is not valid, or its points cannot be derived (collapsed).
    Geometry(String),
    /// Deriving the points would take more than [`MAX_SHAPE_POINTS`] for the shape or more than the load's budget left.
    TooManyPoints,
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
                i18n::tr_f("A curved shape is not valid: {e}", &[("e", e)])
            }
            NativeError::TooManyPoints => i18n::tr(
                "A curved shape needs more points than PatioCNC can keep for it, or the file's curves together do",
            )
            .into(),
            NativeError::Hint(h) => i18n::tr_f(
                "A curved shape also carries the drawn-shape mark \"{h}\"",
                &[("h", h)],
            ),
            NativeError::BothGeometries => i18n::tr("A curved shape also has saved points").into(),
            NativeError::NoGeometry => i18n::tr("A shape has no points").into(),
            NativeError::BadErrorBound => {
                i18n::tr("A shape's approximation bound is not valid").into()
            }
            NativeError::Closure => {
                i18n::tr("A curved shape's open or closed mark does not match its outline").into()
            }
        };
        f.write_str(&s)
    }
}

impl std::error::Error for NativeError {}

/// A 64-bit fingerprint of a point list, to tell whether points still are the ones derived from a contour: FNV-1a over whole
/// coordinates (one step per number, not per byte, as it runs on every transform), with a final mix.
fn fingerprint(pts: &[i64]) -> u64 {
    let h = pts.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
        (h ^ (*v as u64))
            .wrapping_mul(0x0100_0000_01b3)
            .rotate_left(29)
    });
    (h ^ pts.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Most numbers (derived coordinates, key words and [`ENTRY_WORDS`] per entry together) [`derive_pts`] keeps per thread
/// for contours it has already lowered: 16 MB.
const CACHE_WORDS: usize = 2_000_000;

/// What one cache entry costs besides its key and points, in 8-byte words: two vector headers, the cost and the hash
/// table's slot, rounded up.
const ENTRY_WORDS: usize = 10;

/// Points already derived on this thread, by the exact contour (its bits): the display expansion of arrays and Part
/// instances asks for the same copies every frame. A hit returns what lowering would, so it changes no result.
#[derive(Default)]
struct Derived {
    map: HashMap<Vec<u64>, (usize, Vec<i64>)>,
    words: usize,
}

thread_local! {
    static DERIVED: RefCell<Derived> = RefCell::new(Derived::default());
}

/// The exact contour as bits: closure, start, then each segment's kind and numbers.
fn contour_key(c: &Contour) -> Vec<u64> {
    let mut k = Vec::with_capacity(3 + 7 * c.segs.len());
    k.push(u64::from(c.closed));
    k.extend(c.start.map(f64::to_bits));
    for s in &c.segs {
        let (tag, nums): (u64, &[f64]) = match s {
            Seg::Line { to } => (0, to),
            Seg::Arc { to, bulge } => (1, &[to[0], to[1], *bulge]),
            Seg::Cubic { c1, c2, to } => (2, &[c1[0], c1[1], c2[0], c2[1], to[0], to[1]]),
        };
        k.push(tag);
        k.extend(nums.iter().map(|v| v.to_bits()));
    }
    k
}

/// Take `cost` lowered points from the [`with_point_budget`] scope, if there is one: refused when it has fewer left.
fn charge(cost: usize) -> Result<(), NativeError> {
    match BUDGET.with(Cell::get) {
        Some(b) if cost > b => Err(NativeError::TooManyPoints),
        Some(b) => {
            BUDGET.with(|c| c.set(Some(b - cost)));
            Ok(())
        }
        None => Ok(()),
    }
}

/// The points of `c` at [`DERIVE_TOL_MM`], on the 1/1000 mm grid: at most [`MAX_SHAPE_POINTS`], and inside a
/// [`with_point_budget`] scope at most what it has left, which they are taken from. They are counted as `LowerLimits`
/// counts them: the points lowered before rounding merges any, and a closed contour's closing point.
pub fn derive_pts(c: &Contour) -> Result<Vec<i64>, NativeError> {
    derive(c).map(|(pts, _)| pts)
}

/// [`derive_pts`] with what the points cost against a budget.
fn derive(c: &Contour) -> Result<(Vec<i64>, usize), NativeError> {
    let key = contour_key(c);
    if let Some((cost, pts)) = DERIVED.with(|d| d.borrow().map.get(&key).cloned()) {
        charge(cost)?;
        return Ok((pts, cost));
    }
    let left = BUDGET.with(Cell::get);
    let max_points = left.map_or(MAX_SHAPE_POINTS, |b| b.min(MAX_SHAPE_POINTS));
    let lowered = c
        .lower(DERIVE_TOL_MM, LowerLimits { max_points }, &|| false)
        .map_err(|e| match e {
            LowerError::TooMuchWork => NativeError::TooManyPoints,
            e => NativeError::Geometry(e.to_string()),
        })?;
    let cost = lowered.pts.len() + usize::from(c.closed);
    let (pts, _) = lowered
        .to_kernel()
        .map_err(|e| NativeError::Geometry(e.to_string()))?;
    charge(cost)?;
    let words = key.len() + pts.len() + ENTRY_WORDS;
    if words <= CACHE_WORDS / 8 {
        // the key was sized for cubics: keep only what it holds, so the count above is what the entry takes
        let mut key = key;
        key.shrink_to_fit();
        DERIVED.with(|d| {
            let mut d = d.borrow_mut();
            if d.words + words > CACHE_WORDS {
                d.map.clear();
                d.words = 0;
            }
            d.words += words;
            d.map.insert(key, (cost, pts.clone()));
        });
    }
    Ok((pts, cost))
}

/// The affine map `x' = a x + c y + e`, `y' = b x + d y + f` (mm), for [`LoopData::transform_native`].
pub fn affine(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Affine {
    Affine { a, b, c, d, e, f }
}

/// Native geometry kept on a shape: the contour, the accumulated approximation bound and the fingerprint of the points derived
/// from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Native {
    contour: Contour,
    ce: Option<f64>,
    derived: u64,
    /// What its points cost against a load's budget ([`with_point_budget`]).
    cost: usize,
}

impl Native {
    pub fn contour(&self) -> &Contour {
        &self.contour
    }
    /// What the shape's derived points cost against the budget of a load ([`MAX_LOAD_POINTS`]).
    pub fn cost(&self) -> usize {
        self.cost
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
    /// The shape's native contour, if it has one and the shape is still what it says: its points are the ones derived from
    /// it, `c` is its closure and no drawn-shape hint was set since. These are the rules a file is read by, so a shape that
    /// fails them is written as its points (a legacy shape), never as a contour that would be refused on load.
    pub fn native(&self) -> Option<&Native> {
        self.cv.as_ref().filter(|n| {
            self.c == u8::from(n.contour.closed)
                && self.rc.is_none()
                && self.cr.is_none()
                && self.el.is_none()
                && self.pt.is_none()
                && n.derived == fingerprint(&self.pts)
        })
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
        let (pts, cost) = derive(&c)?;
        self.c = u8::from(c.closed);
        self.rc = None;
        self.cr = None;
        self.el = None;
        self.pt = None;
        self.fillet = None;
        self.cv = Some(Native {
            derived: fingerprint(&pts),
            contour: c,
            ce,
            cost,
        });
        self.pts = pts;
        Ok(())
    }

    /// Map a native shape by `m` (mm), keeping it native: its contour is transformed (CV1b's `Contour::transformed`), its
    /// points are derived again, and an arc a non-uniform map turns into cubics adds its error to the bound `ce`. With
    /// `keep_direction`, a closed contour that a reflection turned round is reversed, as a mirror keeps a polyline's direction.
    /// Returns false, changing nothing, when the shape is not native or the map cannot keep it so (singular, out of range,
    /// too many points): the caller then maps its points, which makes it a polyline.
    pub fn transform_native(&mut self, m: &Affine, keep_direction: bool) -> bool {
        let Some(n) = self.native() else {
            return false;
        };
        let Ok((t, _)) = n.contour.transformed(m, TRANSFORM_TOL_MM) else {
            return false;
        };
        let mut c = t.contour;
        if keep_direction && c.closed && m.det() < 0.0 {
            c = c.reversed().0;
        }
        // what was spent before is stretched with the shape; a conversion made now adds its own error
        let before = n.ce.map(|e| e * m.max_scale());
        let ce = match (before, t.converted_arcs) {
            (ce, 0) => ce,
            (ce, _) => Some(ce.unwrap_or(0.0) + t.max_err_mm),
        };
        self.set_native(c, ce).is_ok()
    }

    /// Drop native geometry, keeping the current points as a legacy shape: the deliberate conversion to a polyline.
    pub fn drop_native(&mut self) {
        self.cv = None;
    }
}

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

/// A contour on the wire: start `s` and segments `g`. Closure is the shape's `c`.
#[derive(Deserialize)]
pub(super) struct WireContour {
    s: [f64; 2],
    g: Vec<WireSeg>,
}

/// [`WireContour`] as it is written, borrowed from the shape.
#[derive(Serialize)]
struct WireContourRef<'a> {
    s: [f64; 2],
    #[serde(serialize_with = "serialize_segs")]
    g: &'a [Seg],
}

/// A contour in its wire form (`{"s":[x,y],"g":[…]}`), for keys that hash what a cut reads.
pub fn wire(c: &Contour) -> impl Serialize + '_ {
    WireContourRef {
        s: c.start,
        g: &c.segs,
    }
}

/// `LoopData` as it is read. The field order is the one it was always written in, so a legacy shape's bytes do not change.
#[derive(Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fillet: Option<Box<Fillet>>,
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

/// `LoopData` as it is written, borrowed: [`LoopWire`]'s fields in its order. (A serializer that marks skipped fields,
/// `fingerprint::Fp`, sees the two new optional ones: its in-memory values changed with CV2a.)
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
    ug: Option<i64>,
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
    start: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arr: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cv: Option<WireContourRef<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ce: Option<f64>,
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
            ug,
            lay,
            fj,
            fillet,
            name,
            hide,
            lock,
            start,
            arr,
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
            ug: *ug,
            lay: *lay,
            fj: fj.as_ref(),
            fillet: fillet.as_deref(),
            name,
            hide: *hide,
            lock: *lock,
            start: *start,
            arr: *arr,
            cv: native.map(|n| WireContourRef {
                s: n.contour.start,
                g: &n.contour.segs,
            }),
            ce: native.and_then(|n| n.ce),
            pts: native.is_none().then_some(pts.as_slice()),
        }
        .serialize(s)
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
            fillet: w.fillet,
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

/// The format version a file holding `d` is written in when it was read as (or last stamped) `v`: the lowest that holds it
/// ([`format_version`]) when `v` is lower than that or stands for something it no longer holds, otherwise `v` unchanged. Every
/// writer (save, recovery, export) stamps the file with this.
pub fn written_version(d: &super::ProjectData, v: u32) -> u32 {
    let needed = format_version(d);
    if v >= NATIVE_VERSION || needed >= NATIVE_VERSION {
        needed
    } else {
        v
    }
}

/// What the current native shapes of `d` (the drawing and its Parts) cost against a load's budget: a project above
/// [`MAX_LOAD_POINTS`] could be saved but not opened again.
pub fn points_cost(d: &super::ProjectData) -> usize {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .filter_map(LoopData::native)
        .map(Native::cost)
        .sum()
}

/// Whether `d` holds a shape with current native geometry anywhere it keeps shapes (the drawing and its Parts).
pub fn has_native(d: &super::ProjectData) -> bool {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .any(LoopData::is_native)
}

/// The lowest format version that holds `d`: [`SHEETS_VERSION`] with a second sheet, else [`NESTED_VERSION`] with groups inside groups, else [`NATIVE_VERSION`] with native
/// geometry, else [`PLAIN_VERSION`].
pub fn format_version(d: &super::ProjectData) -> u32 {
    if !d.sheets.is_empty() {
        SHEETS_VERSION
    } else if crate::nesting::is_nested(d) {
        NESTED_VERSION
    } else if has_native(d) {
        NATIVE_VERSION
    } else {
        PLAIN_VERSION
    }
}

#[cfg(test)]
mod tests;
