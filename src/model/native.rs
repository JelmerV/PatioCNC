//! Native curve geometry on a shape (native curves CV2a, decision CVD2): the wire form of `LoopData` ([`wire`](mod@wire)), its
//! checks and the derived points.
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
//!
//! **Node types** (curves everywhere AC1b, decision AD5) are saved in `cv` as `n`, one letter per node: `c` corner, `s` smooth,
//! `y` symmetric. A contour without types writes no `n`. They are part of the shape, so changing one is a change to save and to
//! undo, but they are no geometry: neither the derived points nor the key a cut is known by ([`wire::wire`]) reads them.
//!
//! **Primitive record** (curves everywhere AC2a, decision AD3): a shape may keep what it was drawn as ([`record`]). It is no
//! geometry either: the contour it builds is. So does one whose corners were rounded keep what they were rounded with ([`fillet`]).
use super::points::{runs_back, same_places};
use super::LoopData;
use crate::curve::primitive::Primitive;
use crate::curve::{Affine, Contour, LowerError, LowerLimits, Numbers, Route, Seg, Sides};
use crate::i18n;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

mod fillet;
mod record;
mod wire;

pub use fillet::Fillet;
pub use wire::wire;
pub(super) use wire::LoopWire;

/// The tolerance (mm, Hausdorff) a native shape's points are derived at, approved with the CV2a schema: a stage's share of the
/// default 0.02 mm job accuracy. CV0's table charges lowering to the motion stage, and CAM reads a native shape at the job's
/// motion share (`toolpath::accuracy`), which at the default is this, so these points are what it cuts.
pub const DERIVE_TOL_MM: f64 = 0.005;

/// The tolerance (mm) an arc is approximated within when a non-uniform map (a scale with different x and y factors) turns it
/// into cubics. The error made is added to the shape's bound `ce`.
pub const TRANSFORM_TOL_MM: f64 = 0.001;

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
    /// `n` has a letter that is no node type, or not one letter per node.
    NodeTypes,
    /// `ids` are not one number per node, each once.
    NodeNumbers,
    /// `pr` without native geometry, or with values no primitive can have.
    BadRecord,
    /// `pr` is not what the contour beside it was made from.
    RecordMismatch,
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
            NativeError::NodeTypes => {
                i18n::tr("A curved shape's node types do not match its nodes").into()
            }
            NativeError::NodeNumbers => {
                i18n::tr("The numbers of a shape's nodes do not match its nodes").into()
            }
            NativeError::BadRecord => {
                i18n::tr("The values a shape was drawn with are not valid").into()
            }
            NativeError::RecordMismatch => {
                i18n::tr("The values a shape was drawn with do not match its outline").into()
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

/// The points derived from a contour.
#[derive(Clone)]
struct Drawn {
    pts: Vec<i64>,
    /// What they cost against a budget.
    cost: usize,
    /// Which of them each node is at ([`Native::nodes_at`]).
    at: Arc<[usize]>,
}

/// Points already derived on this thread, by the exact contour (its bits): the display expansion of arrays and Part
/// instances asks for the same copies every frame. A hit returns what lowering would, so it changes no result.
#[derive(Default)]
struct Derived {
    map: HashMap<Vec<u64>, Drawn>,
    words: usize,
}

thread_local! {
    static DERIVED: RefCell<Derived> = RefCell::new(Derived::default());
}

/// The exact contour as bits: closure, start, then each segment's kind and numbers. Node types are no geometry and not in it.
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
    derive(c).map(|d| d.pts)
}

/// [`derive_pts`] with what the document keeps besides.
fn derive(c: &Contour) -> Result<Drawn, NativeError> {
    let key = contour_key(c);
    if let Some(drawn) = DERIVED.with(|d| d.borrow().map.get(&key).cloned()) {
        charge(drawn.cost)?;
        return Ok(drawn);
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
    let (pts, _, at) = lowered
        .to_kernel_at()
        .map_err(|e| NativeError::Geometry(e.to_string()))?;
    charge(cost)?;
    let words = key.len() + pts.len() + at.len() + ENTRY_WORDS;
    let at = at.into();
    let drawn = Drawn { pts, cost, at };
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
            d.map.insert(key, drawn.clone());
        });
    }
    Ok(drawn)
}

/// The nodes of `c` as points of its shape.
fn contour_nodes(c: &Contour) -> Vec<[i64; 2]> {
    (0..c.node_count())
        .map(|k| c.seg_from(k).map(crate::shapes::to_i))
        .collect()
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
    /// See [`Native::nodes_at`].
    at: Arc<[usize]>,
    /// What the contour was built from ([`LoopData::set_primitive`]); every other way to set a contour leaves none.
    pr: Option<Primitive>,
    /// What its corners were rounded with ([`LoopData::set_fillet`]); every other way to set a contour leaves none.
    fillet: Option<Box<Fillet>>,
    /// What an edit just made it of ([`LoopData::set_cut`]).
    came: Came,
}

/// What an edit made an outline of and where each part of that went, for the places on it. It is there until the document has the edit,
/// says nothing of the shape itself and is neither saved nor compared.
#[derive(Clone, Default)]
struct Came(Option<Arc<Of>>);

/// See [`Came`].
#[derive(Clone)]
enum Of {
    /// That outline with parts of it cut away ([`LoopData::set_cut`]).
    Cut(Route),
    /// Outlines it was made beside or along ([`LoopData::set_beside`]).
    Beside(Sides),
}

impl PartialEq for Came {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("-")
    }
}

impl Native {
    pub fn contour(&self) -> &Contour {
        &self.contour
    }
    /// What the shape's derived points cost against the budget of a load ([`MAX_LOAD_POINTS`]).
    pub fn cost(&self) -> usize {
        self.cost
    }
    /// Which of the shape's points each node is at, in order. Two nodes can be at one point, and a node at the end of a closed outline can
    /// be at the first again: that is the count of the points.
    pub(crate) fn nodes_at(&self) -> &[usize] {
        &self.at
    }
    /// The accumulated bound (mm) of the approximations made since the shape was authored or imported; `None` = exact.
    pub fn error_bound(&self) -> Option<f64> {
        self.ce
    }
    /// What an edit just cut it out of.
    pub(crate) fn route(&self) -> Option<&Route> {
        match self.came.0.as_deref() {
            Some(Of::Cut(route)) => Some(route),
            _ => None,
        }
    }
    /// What an edit just made it beside or along.
    pub(crate) fn sides(&self) -> Option<&Sides> {
        match self.came.0.as_deref() {
            Some(Of::Beside(sides)) => Some(sides),
            _ => None,
        }
    }
    /// The primitive this shape is: the contour is what the record builds. `None` = a plain path.
    pub fn primitive(&self) -> Option<&Primitive> {
        self.pr.as_ref()
    }

    /// Whether the corners of both were rounded with the same radius, or not that is known.
    pub(crate) fn rounded_as(&self, other: &Native) -> bool {
        let radius = |n: &Native| n.fillet.as_ref().map(|f| f.radius());
        radius(self).zip(radius(other)).is_none_or(|(a, b)| a == b)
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
    /// it and its drawn-shape hints are cleared. `ce` is the approximation bound already spent (`None` = exact). A stored node
    /// type the geometry contradicts becomes a corner. A record the shape had is gone: this is an edit of the outline
    /// itself. Nothing changes on an error.
    pub fn set_native(&mut self, mut c: Contour, ce: Option<f64>) -> Result<(), NativeError> {
        check_bound(ce)?;
        let Drawn { pts, cost, at } = derive(&c)?;
        c.settle_types();
        self.c = u8::from(c.closed);
        self.rc = None;
        self.cr = None;
        self.el = None;
        self.pt = None;
        self.cv = Some(Native {
            derived: fingerprint(&pts),
            contour: c,
            ce,
            cost,
            at,
            pr: None,
            fillet: None,
            came: Came::default(),
        });
        self.pts = crate::model::Points::new(pts);
        Ok(())
    }

    /// [`LoopData::set_native`] for an edit that cut parts of the outline away, which `route` says.
    pub(crate) fn set_cut(
        &mut self,
        c: Contour,
        ce: Option<f64>,
        route: Route,
    ) -> Result<(), NativeError> {
        self.set_native(c, ce)?;
        self.keep_came(Some(Arc::new(Of::Cut(route))));
        Ok(())
    }

    /// Say of this curve shape, which an edit just made beside or along others, which part of them each segment is from.
    pub(crate) fn set_beside(&mut self, sides: Sides) {
        self.keep_came(Some(Arc::new(Of::Beside(sides))));
    }

    fn keep_came(&mut self, of: Option<Arc<Of>>) {
        if let Some(n) = &mut self.cv {
            n.came = Came(of);
        }
    }

    /// Forget what the edit said that made the outline: the places on it are where they belong.
    pub(crate) fn arrived(&mut self) {
        self.keep_came(None);
    }

    /// What made the outline, when that is mapped by `m` now and turned round after that or not. A share of a length is not the same on
    /// a shape that is stretched, which has none.
    fn came_moved(&self, m: &Affine, reverse: bool) -> Option<Arc<Of>> {
        let n = self.native()?;
        let of = match n.came.0.as_deref().filter(|_| m.is_similarity())? {
            Of::Cut(route) => {
                let (source, _) = route.source.transformed(m, TRANSFORM_TOL_MM).ok()?;
                let route = Route {
                    source: source.contour,
                    ..route.clone()
                };
                Of::Cut(match reverse {
                    true => route.turned(&n.contour),
                    false => route,
                })
            }
            Of::Beside(sides) => Of::Beside(sides.moved(m, TRANSFORM_TOL_MM, reverse).ok()?),
        };
        Some(Arc::new(of))
    }

    /// Map a native shape by `m` (mm), keeping it native. A primitive stays one when its own axes stay square to each other, and its
    /// contour is then built again from the mapped record ([`Primitive::transformed`]); any other map makes a plain path of it. A
    /// plain path's contour is transformed, and with it the one its corners were rounded from as long as arcs stay arcs (CV1b's `Contour::transformed`), its
    /// points are derived again, and an arc a non-uniform map turns into cubics adds its error to the bound `ce`. With
    /// `keep_direction`, a closed contour that a reflection turned round is reversed, as a mirror keeps a polyline's direction.
    /// Returns false, changing nothing, when the shape is not native or the map cannot keep it so (singular, out of range,
    /// too many points): the caller then maps its points, which makes it a polyline.
    pub fn transform_native(&mut self, m: &Affine, keep_direction: bool) -> bool {
        let Some(n) = self.native() else {
            return false;
        };
        if let Some(p) = n.pr.and_then(|p| p.transformed(m, keep_direction)) {
            let was = n.contour.clone();
            if self.set_primitive(p).is_ok() {
                self.number_axes_anew(&was, m);
                return true;
            }
        }
        let Some(n) = self.native() else {
            return false;
        };
        let Ok((t, _)) = n.contour.transformed(m, TRANSFORM_TOL_MM) else {
            return false;
        };
        let mut c = t.contour;
        let reverse = keep_direction && c.closed && m.det() < 0.0;
        if reverse {
            c = c.reversed().0;
        }
        // what was spent before is stretched with the shape; a conversion made now adds its own error
        let before = n.ce.map(|e| e * m.max_scale());
        let ce = match (before, t.converted_arcs) {
            (ce, 0) => ce,
            (ce, _) => Some(ce.unwrap_or(0.0) + t.max_err_mm),
        };
        let fillet = self.fillet_moved(m, reverse);
        let came = self.came_moved(m, reverse);
        let done = self.set_with_fillet(c, ce, fillet).is_ok();
        if done {
            self.keep_came(came);
        }
        done
    }

    /// A turned circle that is stretched gets the axes of its ellipse, and so other nodes than `was` had where `m` puts them.
    fn number_axes_anew(&mut self, was: &Contour, m: &Affine) {
        let Some(n) = self.cv.as_mut().filter(|n| {
            (n.pr).is_some_and(|p| matches!(p.form(), crate::curve::primitive::Form::Ellipse))
        }) else {
            return;
        };
        let (old, new) = (was.node_count(), n.contour.node_count());
        let stays = |k: usize| {
            let to = n.contour.numbers().find(was.numbers().at(k), new)?;
            let (p, q) = (m.apply(was.node(k)?), n.contour.node(to)?);
            Some((p[0] - q[0]).hypot(p[1] - q[1]) < 0.01)
        };
        if !(0..old).all(|k| stays(k) == Some(true)) {
            let numbers = was.numbers().resized(old, new);
            n.contour.renumber(numbers);
        }
    }

    /// Turn the way a native shape runs round, from the same first node; a primitive stays one. Nothing happens to another shape.
    pub fn reverse_native(&mut self) -> Result<(), NativeError> {
        let Some(n) = self.native() else {
            return Ok(());
        };
        match n.pr {
            Some(p) => self.set_primitive(p.turned_round()),
            None => {
                let (c, ce) = (n.contour.reversed().0, n.ce);
                let fillet = self.fillet_moved(&Affine::IDENTITY, true);
                let came = self.came_moved(&Affine::IDENTITY, true);
                self.set_with_fillet(c, ce, fillet)?;
                self.keep_came(came);
                Ok(())
            }
        }
    }

    /// Forget what a native shape keeps besides its geometry: the types of its nodes and its records.
    pub(crate) fn keep_geometry_only(&mut self) {
        if let Some(n) = &mut self.cv {
            n.contour.forget_types();
            n.pr = None;
            n.fillet = None;
        }
    }

    /// Drop native geometry, keeping the current points as a legacy shape: the deliberate conversion to a polyline. The points at the
    /// nodes keep the numbers of those.
    pub fn drop_native(&mut self) {
        let Some(n) = self.cv.take() else {
            return;
        };
        let c = &n.contour;
        let points = self.pts.count();
        let nodes = match n.derived == fingerprint(&self.pts) {
            // (of two nodes at one point the first is it)
            true => n.at.iter().map(|k| k % points).enumerate().collect(),
            false => same_places(&contour_nodes(c), self.pts.as_chunks::<2>().0, false),
        };
        let numbers = (c.numbers()).carried(c.node_count(), points, nodes);
        self.pts.renumber(numbers);
    }

    /// The permanent numbers of the nodes: those of the contour of a curve shape, of the points of a polyline.
    pub fn numbers(&self) -> &Numbers {
        match self.native() {
            Some(n) => n.contour.numbers(),
            None => self.pts.numbers(),
        }
    }

    /// The nodes in 1/1000 mm, in the order of [`LoopData::numbers`].
    pub(crate) fn nodes(&self) -> Vec<[i64; 2]> {
        match self.native() {
            Some(n) => contour_nodes(&n.contour),
            None => self.pts.as_chunks::<2>().0.to_vec(),
        }
    }

    /// Give the nodes that lie where `was` has one the numbers of those, and new ones to the others: for a shape that was made
    /// again from its outline instead of edited node by node.
    pub(crate) fn number_as(&mut self, was: &LoopData) {
        let (old, new) = (was.nodes(), self.nodes());
        let around = |l: &LoopData| crate::shapes::twice_area(l) > 0.0;
        let closed = self.closed() && was.closed();
        let turned = closed && around(self) != around(was);
        // the two ends of a path that is closed are one node now, the first
        let near = |a: [i64; 2], b: [i64; 2]| (0..2).all(|k| (a[k] - b[k]).abs() <= 1);
        let ends_meet = self.closed() && !was.closed() && old.len() > 2;
        let left = match (old.first(), old.last()) {
            (Some(a), Some(b)) if ends_meet && near(*a, *b) => &old[..old.len() - 1],
            _ => &old[..],
        };
        let nodes = same_places(left, &new, turned);
        // (the area of an outline that crosses itself does not say it)
        let there: Vec<usize> = nodes.iter().map(|x| x.1).collect();
        let turned = runs_back(&there, new.len()).unwrap_or_else(|| match closed {
            true => turned,
            false => there.first() > there.last(),
        });
        let mut numbers = was.numbers().carried(old.len(), new.len(), nodes);
        if turned {
            numbers = numbers.turned();
        }
        self.renumber(numbers);
    }

    /// Put `numbers`, one per node, on the nodes.
    pub(crate) fn renumber(&mut self, numbers: Numbers) {
        match self.cv.as_mut() {
            Some(n) => n.contour.renumber(numbers),
            None => self.pts.renumber(numbers),
        }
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

#[cfg(test)]
mod tests;
