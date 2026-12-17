//! A closed polyline as segments: straight runs and rigid runs.
//!
//! Shapes reach us as integer polylines with every arc already flattened into short chords. Detection needs the drawing's own
//! lines and arcs back: a straight run is a chain of points that stay on one line within the parallel tolerance, and a rigid
//! run is a chain of short chords that turn the same way by similar small angles (a round slot bottom, a stadium end, a
//! rounded corner). A rigid run keeps its sweep and its end tangents, so it can stand where slotfit has an arc.
//!
//! Every contour is stored counter-clockwise from its canonical start (the point nearest its bounding box's lower-left
//! corner), so a segment's id, (shape, index of its first point), does not depend on where or which way the shape was drawn.
use crate::ids::ObjectId;
use crate::model::LoopData;
use crate::shapes::S;

/// A point in millimetres.
pub type P = [f64; 2];

/// Integer rounding of the stored points (1 µm) plus a little: a straight run may wander this far off its line.
const STRAIGHT_ABS_MM: f64 = 0.0015;
/// Chords of a rigid run turn by less than this. Flattened arcs turn less per chord: DXF import at most 0.5 rad, the app's
/// own rounded corners and circles much less.
const RIGID_MAX_TURN_DEG: f64 = 30.0;
/// Neighbouring chords of a rigid run differ in length by at most this ratio: an arc is flattened in even steps, and the
/// wall it meets is usually much longer than one step.
const RIGID_LEN_RATIO: f64 = 2.0;
/// Neighbouring turns of a rigid run differ by at most this ratio. Where a wall meets an arc tangentially the turn is half
/// a step, so the wall stays a line of its own.
const RIGID_TURN_RATIO: f64 = 1.5;
/// A rigid run has at least this many turns (three chords): two chords at an angle are a corner, not an arc.
const RIGID_MIN_TURNS: usize = 2;

/// What a segment is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    /// A straight run.
    Line,
    /// A chain of chords that approximates an arc.
    Rigid,
}

/// Where a segment is: its shape and the index of its first point counted from the contour's canonical start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SegmentId {
    pub shape: ObjectId,
    pub first: usize,
}

/// One segment of a contour, walking counter-clockwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub id: SegmentId,
    pub kind: SegmentKind,
    /// Index of the first point in the contour's points.
    pub first: usize,
    /// How many polyline edges the segment covers (its last point is `first + edges`, wrapping round).
    pub edges: usize,
    /// Start and end point (mm).
    pub a: P,
    pub b: P,
    /// Unit tangents at the start and the end. A line has its direction at both.
    pub start_dir: P,
    pub end_dir: P,
    /// Signed sweep of a rigid run (radians, counter-clockwise positive, walking counter-clockwise); 0 for a line.
    pub sweep_rad: f64,
    /// Length along the polyline (mm).
    pub length_mm: f64,
}

impl Segment {
    pub fn is_line(&self) -> bool {
        self.kind == SegmentKind::Line
    }
    /// Unit direction from start to end.
    pub fn dir(&self) -> P {
        unit(sub(self.b, self.a))
    }
    pub fn midpoint(&self) -> P {
        [(self.a[0] + self.b[0]) / 2.0, (self.a[1] + self.b[1]) / 2.0]
    }
}

/// A closed shape as segments.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    /// The shape's id (none for shapes that are not in a project yet).
    pub shape: ObjectId,
    /// Index of the shape in the slice it was read from.
    pub source: usize,
    /// A hole (or mortise) of its part: the material is outside it.
    pub hole: bool,
    /// The points in µm, counter-clockwise from the canonical start.
    pub pts: Vec<[i64; 2]>,
    pub segs: Vec<Segment>,
    /// Area (mm²), always positive.
    pub area_mm2: f64,
}

impl Contour {
    /// Reads a closed shape; `None` for open paths, drill points and shapes without area.
    pub fn read(l: &LoopData, source: usize, parallel_tolerance_deg: f64) -> Option<Contour> {
        if !l.closed() || l.pt.is_some() {
            return None;
        }
        let o = order(l)?;
        let segs = split(&o.pts, l.id, parallel_tolerance_deg);
        if segs.is_empty() {
            return None;
        }
        Some(Contour {
            shape: l.id,
            source,
            hole: false,
            pts: o.pts,
            segs,
            area_mm2: o.twice_area.unsigned_abs() as f64 / 2.0 / (S * S),
        })
    }

    /// Bounding box (µm): min x, min y, max x, max y.
    pub fn bbox(&self) -> [i64; 4] {
        bbox(&self.pts)
    }

    /// The points in mm.
    pub fn points_mm(&self) -> Vec<P> {
        self.pts.iter().map(|p| mm(*p)).collect()
    }

    /// The end points of a segment in µm.
    pub fn ends(&self, s: &Segment) -> [[i64; 2]; 2] {
        let n = self.pts.len();
        [self.pts[s.first % n], self.pts[(s.first + s.edges) % n]]
    }
}

/// A closed shape's points as its contour keeps them, and where each of the shape's own points went.
pub(crate) struct Order {
    /// Counter-clockwise from the canonical start, without repeated points.
    pub pts: Vec<[i64; 2]>,
    /// For each point of the shape (`LoopData::pts`), the index in `pts` of the point it became.
    pub of_raw: Vec<usize>,
    /// Twice the shape's signed area as drawn (µm²): negative when it was drawn clockwise.
    pub twice_area: i128,
}

/// The points of a closed shape counter-clockwise from the canonical start, without repeated points; `None` for fewer
/// than three points or no area.
pub(crate) fn order(l: &LoopData) -> Option<Order> {
    let mut pts: Vec<[i64; 2]> = Vec::with_capacity(l.pts.len() / 2);
    let mut of_raw: Vec<usize> = Vec::with_capacity(l.pts.len() / 2);
    for c in l.pts.chunks_exact(2) {
        let p = [c[0], c[1]];
        if pts.last() != Some(&p) {
            pts.push(p);
        }
        of_raw.push(pts.len() - 1);
    }
    while pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
        let gone = pts.len();
        for m in of_raw.iter_mut().filter(|m| **m == gone) {
            *m = 0;
        }
    }
    let n = pts.len();
    if n < 3 {
        return None;
    }
    let twice = twice_area(&pts);
    if twice == 0 {
        return None;
    }
    if twice < 0 {
        pts.reverse();
        for m in &mut of_raw {
            *m = n - 1 - *m;
        }
    }
    let start = canonical_start(&pts);
    pts.rotate_left(start);
    for m in &mut of_raw {
        *m = (*m + n - start) % n;
    }
    Some(Order {
        pts,
        of_raw,
        twice_area: twice,
    })
}

pub(crate) fn mm(p: [i64; 2]) -> P {
    [p[0] as f64 / S, p[1] as f64 / S]
}

pub(crate) fn bbox(pts: &[[i64; 2]]) -> [i64; 4] {
    pts.iter().fold(
        [i64::MAX, i64::MAX, i64::MIN, i64::MIN],
        |[x0, y0, x1, y1], p| [x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])],
    )
}

/// Twice the signed area (µm²), positive counter-clockwise.
fn twice_area(pts: &[[i64; 2]]) -> i128 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            p[0] as i128 * q[1] as i128 - q[0] as i128 * p[1] as i128
        })
        .sum()
}

/// The point nearest the bounding box's lower-left corner; of equally near points the lowest, then the leftmost, so the
/// choice does not depend on where the polyline starts.
fn canonical_start(pts: &[[i64; 2]]) -> usize {
    let [x0, y0, _, _] = bbox(pts);
    (0..pts.len())
        .min_by_key(|&i| {
            let (dx, dy) = ((pts[i][0] - x0) as i128, (pts[i][1] - y0) as i128);
            (dx * dx + dy * dy, pts[i][1], pts[i][0])
        })
        .unwrap_or(0)
}

pub(crate) fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub(crate) fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
pub(crate) fn unit(a: P) -> P {
    let l = len(a);
    if l > 0.0 {
        [a[0] / l, a[1] / l]
    } else {
        [0.0, 0.0]
    }
}
fn rotate(a: P, ang: f64) -> P {
    let (s, c) = ang.sin_cos();
    [a[0] * c - a[1] * s, a[0] * s + a[1] * c]
}
/// Signed angle from direction `a` to direction `b` (radians).
fn turn(a: P, b: P) -> f64 {
    cross(a, b).atan2(dot(a, b))
}

/// A straight piece: its first point and how many edges it covers.
#[derive(Clone, Copy)]
struct Piece {
    first: usize,
    edges: usize,
}

/// Whether point `q` continues the straight run from `a` to `b`: it goes on forward, and the new edge leaves the run's line
/// by no more than the parallel tolerance (or the rounding of the points, for very short edges).
fn continues(a: P, b: P, q: P, sin_tol: f64) -> bool {
    let c = unit(sub(b, a));
    let e = sub(q, b);
    dot(e, c) > 0.0 && cross(c, e).abs() <= (len(e) * sin_tol).max(STRAIGHT_ABS_MM)
}

/// Straight pieces of a closed polyline, the first starting at a real corner.
fn pieces(v: &[P], sin_tol: f64) -> Vec<Piece> {
    let n = v.len();
    let at = |i: usize| v[i % n];
    // start where the polyline really turns, so no straight run is cut in two
    let start = (0..n)
        .find(|&i| !continues(at(i + n - 1), at(i), at(i + 1), sin_tol))
        .unwrap_or(0);
    let mut out = vec![];
    let mut k = 0;
    while k < n {
        let first = start + k;
        let mut edges = 1;
        while k + edges < n
            && continues(at(first), at(first + edges), at(first + edges + 1), sin_tol)
        {
            edges += 1;
        }
        out.push(Piece {
            first: first % n,
            edges,
        });
        k += edges;
    }
    out
}

/// The segments of a closed polyline (points counter-clockwise from the canonical start), ordered by their first point.
fn split(pts: &[[i64; 2]], shape: ObjectId, parallel_tolerance_deg: f64) -> Vec<Segment> {
    let v: Vec<P> = pts.iter().map(|p| mm(*p)).collect();
    let n = v.len();
    let sin_tol = parallel_tolerance_deg.to_radians().sin();
    let ps = pieces(&v, sin_tol);
    let m = ps.len();
    let end = |p: &Piece| v[(p.first + p.edges) % n];
    let start = |p: &Piece| v[p.first];
    let dirs: Vec<P> = ps.iter().map(|p| unit(sub(end(p), start(p)))).collect();
    let lens: Vec<f64> = ps.iter().map(|p| len(sub(end(p), start(p)))).collect();
    // turn at vertex j: from piece j to piece j + 1
    let turns: Vec<f64> = (0..m).map(|j| turn(dirs[j], dirs[(j + 1) % m])).collect();
    let max_turn = RIGID_MAX_TURN_DEG.to_radians();
    let arc_like: Vec<bool> = (0..m)
        .map(|j| {
            let (l0, l1) = (lens[j], lens[(j + 1) % m]);
            m >= 3
                && turns[j].abs() > 1e-9
                && turns[j].abs() < max_turn
                && l0.max(l1) <= RIGID_LEN_RATIO * l0.min(l1)
        })
        .collect();
    // vertices j and j + 1 belong to one rigid run
    let linked = |j: usize| {
        let k = (j + 1) % m;
        let (a, b) = (turns[j], turns[k]);
        arc_like[j]
            && arc_like[k]
            && a.signum() == b.signum()
            && a.abs().max(b.abs()) <= RIGID_TURN_RATIO * a.abs().min(b.abs())
    };
    // chains of linked vertices, as (first vertex, number of vertices)
    let mut chains: Vec<(usize, usize)> = vec![];
    if m >= 3 && (0..m).all(linked) {
        chains.push((0, m)); // a ring of chords: one rigid run all the way round
    } else if let Some(s) = (0..m).find(|&j| !linked((j + m - 1) % m)) {
        let mut k = 0;
        while k < m {
            let j = (s + k) % m;
            if !arc_like[j] {
                k += 1;
                continue;
            }
            let mut c = 1;
            while k + c < m && linked((j + c - 1) % m) {
                c += 1;
            }
            if c >= RIGID_MIN_TURNS {
                chains.push((j, c));
            }
            k += c;
        }
    }
    // which pieces each rigid run covers: vertices j..j+c-1 join pieces j..=j+c. Two runs that meet (arcs of different
    // radius) would share the piece between them: the later run gives it up.
    let mut owner: Vec<bool> = vec![false; m];
    let mut runs: Vec<(usize, usize)> = vec![];
    for &(j, c) in &chains {
        let (mut j, mut c) = (j, c);
        if c < m {
            if owner[j] {
                (j, c) = ((j + 1) % m, c - 1);
            }
            if owner[(j + c) % m] {
                c -= 1;
            }
            if c < RIGID_MIN_TURNS {
                continue;
            }
        }
        let count = if c >= m { m } else { c + 1 };
        for k in 0..count {
            owner[(j + k) % m] = true;
        }
        runs.push((j, c));
    }
    let mut segs: Vec<Segment> = vec![];
    for &(j, c) in &runs {
        let full = c >= m;
        let count = if full { m } else { c + 1 };
        let interior: f64 = (0..if full { m } else { c })
            .map(|k| turns[(j + k) % m])
            .sum();
        let steps = if full { m } else { c };
        let avg = interior / steps as f64;
        // a ring's turns already add up to the whole sweep; an open run has one step more than it has turns
        let sweep = if full { interior } else { interior + avg };
        let first_piece = ps[j];
        let last_piece = ps[(j + count - 1) % m];
        let edges: usize = (0..count).map(|k| ps[(j + k) % m].edges).sum();
        segs.push(Segment {
            id: SegmentId {
                shape,
                first: first_piece.first,
            },
            kind: SegmentKind::Rigid,
            first: first_piece.first,
            edges,
            a: start(&first_piece),
            b: end(&last_piece),
            start_dir: rotate(dirs[j], -avg / 2.0),
            end_dir: rotate(dirs[(j + count - 1) % m], avg / 2.0),
            sweep_rad: sweep,
            length_mm: (0..count).map(|k| lens[(j + k) % m]).sum(),
        });
    }
    for (k, p) in ps.iter().enumerate() {
        if owner[k] {
            continue;
        }
        segs.push(Segment {
            id: SegmentId {
                shape,
                first: p.first,
            },
            kind: SegmentKind::Line,
            first: p.first,
            edges: p.edges,
            a: start(p),
            b: end(p),
            start_dir: dirs[k],
            end_dir: dirs[k],
            sweep_rad: 0.0,
            length_mm: lens[k],
        });
    }
    segs.sort_by_key(|s| s.first);
    segs
}
