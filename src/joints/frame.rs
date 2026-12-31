//! Where a finger set stands (Ext 5e). The Fingers tool cuts an upright rectangle; the person may then turn the set by any
//! angle, or mirror it, as a whole. The file records neither, so the refit finds the frame from the shapes themselves:
//!
//! 1. The turn, modulo a quarter turn: the edges of a fingered rectangle are all parallel or square to it, so the direction of
//!    the long edges, taken four times over (which makes parallel and square edges agree), averages to four times the turn.
//! 2. Of the eight square symmetries on top of that turn (four quarter turns, each mirrored or not), the one under which the
//!    Fingers tool, cut on the set's upright bounding box, gives the set's own shapes back: compared as closed loops (any start,
//!    either direction), first loosely, because the turn is only estimated so far.
//! 3. The exact frame: the turn and the shift that best lay the tool's points onto the set's (least squares over every point,
//!    so the rounding of the points to whole µm averages out), and the rectangle's size measured along it the same way. The
//!    set must then lie within [`FINE`] of the tool's shapes, as an unturned set must today; else it was edited by hand.
//!
//! The fingers for the new thickness are cut in that frame and put back in place: a turned or mirrored set keeps its fingers.
use super::{make_fingers, Refit};
use crate::model::{FingerSpec, LoopData, Points};
use crate::shapes::S;

type P = [f64; 2];

/// How far (µm, each coordinate) a point may lie from its match while the turn is only estimated.
const COARSE: f64 = 50.0;
/// How far (µm, each coordinate) a point may lie from the tool's shapes once the frame is exact: the tolerance an unturned set
/// is checked with (`refit`).
pub(super) const FINE: f64 = 3.0;

/// The rectangle the fingers were cut into, from the bounding box of the set (mm): the tabs stand out of it.
pub(super) fn base_of(bb: [f64; 4], spec: &FingerSpec) -> [f64; 4] {
    let (e, d) = (spec.edges, spec.depth);
    [
        bb[0] + if e[3] == 1 { d } else { 0.0 },
        bb[1] + if e[0] == 1 { d } else { 0.0 },
        bb[2] - if e[1] == 1 { d } else { 0.0 },
        bb[3] - if e[2] == 1 { d } else { 0.0 },
    ]
}

/// A placement of the upright shapes: mirrored left to right (or not), turned by the angle whose cosine and sine are `c`
/// and `s`, then shifted by `t` (µm).
#[derive(Clone, Copy, Debug)]
struct Frame {
    mirror: bool,
    c: f64,
    s: f64,
    t: P,
}

impl Frame {
    fn place(&self, q: P) -> P {
        let x = if self.mirror { -q[0] } else { q[0] };
        [
            self.c * x - self.s * q[1] + self.t[0],
            self.s * x + self.c * q[1] + self.t[1],
        ]
    }
    /// The inverse of `place`.
    fn upright(&self, p: P) -> P {
        let (x, y) = (p[0] - self.t[0], p[1] - self.t[1]);
        let (u, v) = (self.c * x + self.s * y, -self.s * x + self.c * y);
        [if self.mirror { -u } else { u }, v]
    }
}

/// The points of a closed shape (µm), without a closing repeat of the first.
fn points(l: &LoopData) -> Vec<P> {
    let mut v: Vec<P> = l
        .pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64, c[1] as f64])
        .collect();
    if v.len() > 1 && v.first() == v.last() {
        v.pop();
    }
    v
}

/// The set's turn modulo a quarter turn (radians): the edges' directions taken four times over, averaged with the square of
/// their length as weight (the short edges of rounded reliefs hardly count).
fn turn(shapes: &[Vec<P>]) -> f64 {
    let (mut sx, mut sy) = (0.0, 0.0);
    for p in shapes {
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let w = dx * dx + dy * dy;
            let f = 4.0 * dy.atan2(dx);
            sx += w * f.cos();
            sy += w * f.sin();
        }
    }
    sy.atan2(sx) / 4.0
}

/// How the points of `a` (the tool's) lie on `b` (the set's): `b[(o + k) % n]` matches `a[k]`, or `b[(o + n - k) % n]` when
/// the loop runs the other way (`true`). `None` when they do not match within `tol` (µm, each coordinate).
fn match_loop(a: &[P], b: &[P], tol: f64) -> Option<(usize, bool)> {
    let n = a.len();
    if n == 0 || b.len() != n {
        return None;
    }
    let near = |p: P, q: P| (p[0] - q[0]).abs() <= tol && (p[1] - q[1]).abs() <= tol;
    for o in 0..n {
        if !near(a[0], b[o]) {
            continue;
        }
        for back in [false, true] {
            if (0..n).all(|k| near(a[k], b[if back { (o + n - k) % n } else { (o + k) % n }])) {
                return Some((o, back));
            }
        }
    }
    None
}

/// For each of the tool's shapes, the set's shape it matches and how (`match_loop`); each of the set's shapes once.
type Matches = Vec<(usize, usize, bool)>;

fn match_all(tool: &[Vec<P>], set: &[Vec<P>], tol: f64) -> Option<Matches> {
    if tool.len() != set.len() {
        return None;
    }
    let mut used = vec![false; set.len()];
    let mut out = Vec::with_capacity(tool.len());
    for a in tool {
        let (j, (o, back)) = set
            .iter()
            .enumerate()
            .filter(|(j, _)| !used[*j])
            .find_map(|(j, b)| match_loop(a, b, tol).map(|m| (j, m)))?;
        used[j] = true;
        out.push((j, o, back));
    }
    Some(out)
}

/// The pairs (tool's point, set's point) of a match.
fn pairs<'a>(
    tool: &'a [Vec<P>],
    set: &'a [Vec<P>],
    m: &'a Matches,
) -> impl Iterator<Item = (P, P)> + 'a {
    tool.iter().zip(m).flat_map(move |(a, &(j, o, back))| {
        let b = &set[j];
        let n = a.len();
        (0..n).map(move |k| (a[k], b[if back { (o + n - k) % n } else { (o + k) % n }]))
    })
}

/// The turn and shift that best lay the tool's points onto the set's (least squares), mirrored as `mirror` says.
fn fit(tool: &[Vec<P>], set: &[Vec<P>], m: &Matches, mirror: bool) -> Option<Frame> {
    let flip = |q: P| if mirror { [-q[0], q[1]] } else { q };
    let (mut ma, mut mb, mut n) = ([0.0; 2], [0.0; 2], 0.0);
    for (a, b) in pairs(tool, set, m) {
        let a = flip(a);
        ma = [ma[0] + a[0], ma[1] + a[1]];
        mb = [mb[0] + b[0], mb[1] + b[1]];
        n += 1.0;
    }
    if n < 2.0 {
        return None;
    }
    let (ma, mb) = ([ma[0] / n, ma[1] / n], [mb[0] / n, mb[1] / n]);
    let (mut dot, mut cross) = (0.0, 0.0);
    for (a, b) in pairs(tool, set, m) {
        let a = flip(a);
        let (a, b) = ([a[0] - ma[0], a[1] - ma[1]], [b[0] - mb[0], b[1] - mb[1]]);
        dot += a[0] * b[0] + a[1] * b[1];
        cross += a[0] * b[1] - a[1] * b[0];
    }
    let h = dot.hypot(cross);
    if !(h > 0.0) {
        return None;
    }
    let (c, s) = (dot / h, cross / h);
    let t = [
        mb[0] - (c * ma[0] - s * ma[1]),
        mb[1] - (s * ma[0] + c * ma[1]),
    ];
    Some(Frame { mirror, c, s, t })
}

/// The bounding box (mm) of the set measured in frame `f`: each side is the mean of the set's points that match the tool's
/// points on that side, so the rounding of single points does not move it.
fn measured_box(tool: &[Vec<P>], set: &[Vec<P>], m: &Matches, f: &Frame) -> Option<[f64; 4]> {
    let all = || tool.iter().flatten();
    let lo = [
        all().map(|p| p[0]).fold(f64::INFINITY, f64::min),
        all().map(|p| p[1]).fold(f64::INFINITY, f64::min),
    ];
    let hi = [
        all().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max),
        all().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max),
    ];
    let mut sum = [0.0; 4];
    let mut count = [0.0; 4];
    for (a, b) in pairs(tool, set, m) {
        let u = f.upright(b);
        for (side, axis, edge) in [(0, 0, lo[0]), (1, 1, lo[1]), (2, 0, hi[0]), (3, 1, hi[1])] {
            if a[axis] == edge {
                sum[side] += u[axis];
                count[side] += 1.0;
            }
        }
    }
    if count.contains(&0.0) {
        return None;
    }
    Some(std::array::from_fn(|i| sum[i] / count[i] / S))
}

fn dist2(a: P, b: P) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn shapes_of(ls: &[LoopData]) -> Vec<Vec<P>> {
    ls.iter().map(points).collect()
}

fn same_layout(a: &[Vec<P>], b: &[Vec<P>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len())
}

/// The refit of a set that is not upright, or not as the tool left it (turned, mirrored, its loops reversed): `None` when no
/// frame gives its shapes back (it was edited by hand).
pub(super) fn refit_placed(group: &[&LoopData], spec: &FingerSpec, depth: f64) -> Option<Refit> {
    let set: Vec<Vec<P>> = group.iter().map(|l| points(l)).collect();
    let op = group.first()?.first_operation();
    let all = || set.iter().flatten();
    let n = all().count() as f64;
    if n < 3.0 {
        return None;
    }
    let centre = all().fold([0.0; 2], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
    let turn0 = turn(&set);
    for k in 0..4 {
        let a = turn0 + k as f64 * std::f64::consts::FRAC_PI_2;
        for mirror in [false, true] {
            let rough = Frame {
                mirror,
                c: a.cos(),
                s: a.sin(),
                t: centre,
            };
            if let Some(r) = try_frame(group, &set, spec, depth, op, rough) {
                return Some(r);
            }
        }
    }
    None
}

fn bbox(shapes: &[Vec<P>]) -> [f64; 4] {
    shapes.iter().flatten().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    )
}

fn try_frame(
    group: &[&LoopData],
    set: &[Vec<P>],
    spec: &FingerSpec,
    depth: f64,
    op: Option<crate::ids::OperationId>,
    rough: Frame,
) -> Option<Refit> {
    // the set stood upright by the estimated frame, and the tool's shapes on its bounding box
    let upright: Vec<Vec<P>> = set
        .iter()
        .map(|p| p.iter().map(|&q| rough.upright(q)).collect())
        .collect();
    let bb = bbox(&upright).map(|v| v / S);
    let (tool, _) = make_fingers(base_of(bb, spec), spec, op)?;
    let mut tool = shapes_of(&tool);
    let m = match_all(&tool, &upright, COARSE)?;
    // the exact frame, then the rectangle measured in it, then the frame again for the tool's shapes on that rectangle
    let mut f = fit(&tool, set, &m, rough.mirror)?;
    let mut base = base_of(bbox(&tool).map(|v| v / S), spec);
    if let Some(bb) = measured_box(&tool, set, &m, &f) {
        let measured = base_of(bb, spec);
        if let Some((ls, _)) = make_fingers(measured, spec, op) {
            let again = shapes_of(&ls);
            if same_layout(&again, &tool) {
                if let Some(g) = fit(&again, set, &m, rough.mirror) {
                    (tool, f, base) = (again, g, measured);
                }
            }
        }
    }
    let fine = pairs(&tool, set, &m).all(|(a, b)| {
        let p = f.place(a);
        (p[0] - b[0]).abs() <= FINE && (p[1] - b[1]).abs() <= FINE
    });
    if !fine {
        return None;
    }
    let new_spec = FingerSpec {
        depth,
        ..spec.clone()
    };
    let Some((cut, _)) = make_fingers(base, &new_spec, op) else {
        return Some(Refit::Unfit);
    };
    if cut.len() != m.len() {
        // another number of pieces: the caller cannot say which shape is which, and detaches the set
        return Some(Refit::Done(cut));
    }
    // each new shape takes the place, the direction and the start of the shape it replaces
    let mut out: Vec<Option<LoopData>> = vec![None; group.len()];
    for ((mut l, a), &(j, o, back)) in cut.into_iter().zip(&tool).zip(&m) {
        l.pts = Points::new(put(&f, a, o, back, &points(&l)));
        let g = group[j];
        (l.grp, l.lay, l.ops) = (g.grp, g.lay, g.ops.clone());
        out[j] = Some(l);
    }
    Some(Refit::Done(out.into_iter().collect::<Option<Vec<_>>>()?))
}

/// The points of `upright` (a new shape that replaces tool shape `a`, matched at offset `o`, backwards or not) placed by
/// `f`: running the way the replaced shape runs and starting at the new point nearest to where it started.
fn put(f: &Frame, a: &[P], o: usize, back: bool, upright: &[P]) -> Vec<i64> {
    let n = upright.len();
    if n == 0 || a.is_empty() {
        return Vec::new();
    }
    // the tool's point that the shape's first point matches, and the new point nearest to it
    let first = a[if back { o } else { (a.len() - o) % a.len() }];
    let start = (0..n)
        .min_by(|&x, &y| dist2(upright[x], first).total_cmp(&dist2(upright[y], first)))
        .unwrap_or(0);
    (0..n)
        .flat_map(|k| {
            let i = if back {
                (start + n - k) % n
            } else {
                (start + k) % n
            };
            let p = f.place(upright[i]);
            [p[0].round() as i64, p[1].round() as i64]
        })
        .collect()
}

/// Where a set of upright shapes stands in a drawing: the turn, mirror and shift that lay them onto the placed shapes,
/// and which placed shape each one is (Ext 5h: a box plate moved or turned on its own).
pub(crate) struct Located {
    frame: Frame,
    tool: Vec<Vec<P>>,
    matches: Matches,
}

/// Finds `tool` (upright shapes, made the way the set was made) in `set` (the shapes as they stand), moved, turned by any
/// angle or mirrored: every point within 3 µm once the frame is fitted. `None`: the set is not the tool's shapes any more
/// (edited by hand).
pub(crate) fn locate(tool: &[LoopData], set: &[&LoopData]) -> Option<Located> {
    let tool = shapes_of(tool);
    let placed: Vec<Vec<P>> = set.iter().map(|l| points(l)).collect();
    let n = placed.iter().flatten().count() as f64;
    if n < 3.0 || tool.iter().flatten().count() as f64 != n {
        return None;
    }
    let mean = |v: &[Vec<P>]| {
        v.iter()
            .flatten()
            .fold([0.0; 2], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n])
    };
    let (c_set, c_tool) = (mean(&placed), mean(&tool));
    let turn0 = turn(&placed);
    for k in 0..4 {
        let a = turn0 + k as f64 * std::f64::consts::FRAC_PI_2;
        for mirror in [false, true] {
            let mut rough = Frame {
                mirror,
                c: a.cos(),
                s: a.sin(),
                t: [0.0; 2],
            };
            let at = rough.place(c_tool);
            rough.t = [c_set[0] - at[0], c_set[1] - at[1]];
            let upright: Vec<Vec<P>> = placed
                .iter()
                .map(|p| p.iter().map(|&q| rough.upright(q)).collect())
                .collect();
            let Some(m) = match_all(&tool, &upright, COARSE) else {
                continue;
            };
            let Some(f) = fit(&tool, &placed, &m, mirror) else {
                continue;
            };
            let fine = pairs(&tool, &placed, &m).all(|(a, b)| {
                let p = f.place(a);
                (p[0] - b[0]).abs() <= FINE && (p[1] - b[1]).abs() <= FINE
            });
            if fine {
                return Some(Located {
                    frame: f,
                    tool,
                    matches: m,
                });
            }
        }
    }
    None
}

impl Located {
    /// Which placed shape each tool shape is (an index into the `set` given to [`locate`]).
    pub(crate) fn placed_index(&self, tool_shape: usize) -> Option<usize> {
        self.matches.get(tool_shape).map(|m| m.0)
    }

    /// `new` (upright shapes; new shape `k` replaces tool shape `k` when there is one) put where the set stands. A replacing
    /// shape runs the way the replaced one runs and starts near where it started; a shape with no counterpart keeps its own
    /// order (mirrored ones turned round, so they run the same way as the others).
    pub(crate) fn place(&self, new: &[LoopData]) -> Vec<LoopData> {
        new.iter()
            .enumerate()
            .map(|(k, l)| {
                let mut l = l.clone();
                let upright = points(&l);
                let pts = match (self.tool.get(k), self.matches.get(k)) {
                    (Some(a), Some(&(_, o, back))) => put(&self.frame, a, o, back, &upright),
                    _ => put(&self.frame, &upright, 0, self.frame.mirror, &upright),
                };
                l.pts = Points::new(pts);
                l
            })
            .collect()
    }
}
