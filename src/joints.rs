//! Joints for CNC parts: dogbone corner reliefs (and, below, finger joints).
//!
//! A round cutter cannot reach into a sharp inside corner: it leaves a radius, and a square corner of a mating part will not go
//! in. A dogbone cuts a little further into the walls at the corner, with the cutter's centre going out to a point one radius
//! from the corner, so the corner itself is reached.
use crate::clip::{self, BoolKind, Path};
use crate::curve::Pt;
use crate::i18n::{tr, tr_f};
use crate::ids::OperationId;
use crate::model::{FingerSpec, LoopData, Points};
use crate::shapes::S;

/// Which corners get a relief.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    /// The cutter works inside the shapes (pockets, slots, holes for square parts): their sharp corners are the inside corners.
    Inside,
    /// The cutter works around the shapes (the outline of a part with notches): the notches' corners are the inside corners.
    Outside,
}

/// Corners opener than this (the angle between the two walls, degrees) are left alone: the cutter nearly reaches them, and the
/// vertices of a flattened curve are never touched. Not 140, the angle of every corner of a polygon of 9 sides: the last digit would
/// choose among them (as in `curve::corners`).
const MAX_ANGLE: f64 = 140.123;
/// Corners sharper than this are spikes, not corners.
const MIN_ANGLE: f64 = 5.0;

/// Whether two walls at `psi` degrees make a corner that needs a relief.
fn is_corner(psi: f64) -> bool {
    (MIN_ANGLE..=MAX_ANGLE).contains(&psi)
}

/// How much wider than the cutter (mm) a relief is: at exactly the cutter's width an offset by the cutter radius collapses to nothing and
/// the toolpath never enters the relief.
const HAIR_MM: f64 = 0.03;

/// The straight line the centre of a cutter of radius `r` runs along to cut the relief of the corner `p`. `walls`: the directions of its
/// two walls from there, and how long they are; `u`: the bisector between them, and `psi` their angle (degrees).
#[expect(clippy::too_many_arguments, reason = "one formula for two callers")]
fn relief_at(
    p: [f64; 2],
    [ua, ub]: [[f64; 2]; 2],
    [da, db]: [f64; 2],
    u: [f64; 2],
    psi: f64,
    r: f64,
    style: Relief,
    undercut: f64,
) -> ([f64; 2], [f64; 2]) {
    // the cutter's centre runs along the bisector as far as r/sin(angle/2) from the corner; going on to a distance r reaches it
    let far = r / (psi.to_radians() / 2.0).sin();
    // an undercut leaves the cutter that much short of the corner; it never goes past where the plain toolpath already stops
    // (with a small bit left over, so the relief is still a notch the toolpath enters)
    let short = undercut.min((far - r) * 0.8);
    let cf = [p[0] + u[0] * far, p[1] + u[1] * far];
    if style == Relief::TBone && (70.0..=110.0).contains(&psi) {
        // the cutter backs out along the shorter wall, so the relief goes into the longer one: its centre ends a radius from the corner
        let e = if da >= db { ub } else { ua };
        let reach = (r - undercut).max(r * 0.2);
        return (cf, [cf[0] - e[0] * reach, cf[1] - e[1] * reach]);
    }
    let c0 = [p[0] + u[0] * (r + short), p[1] + u[1] * (r + short)];
    (c0, cf)
}

/// The polygon of two discs of radius `r` at `a` and `b` and everything between them (a slot with round ends).
fn capsule(a: [f64; 2], b: [f64; 2], r: f64) -> Path {
    let steps = ((std::f64::consts::PI / (1.0 - 0.01 / r.max(0.02)).clamp(-1.0, 1.0).acos()).ceil()
        as usize)
        .clamp(12, 72);
    let dir = [b[0] - a[0], b[1] - a[1]];
    let ang = dir[1].atan2(dir[0]);
    let mut pts: Vec<[f64; 2]> = Vec::new();
    // half a circle round `b`, from the left of the direction to the right of it, then half round `a`
    for k in 0..=steps {
        let t = ang + std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * k as f64 / steps as f64;
        pts.push([b[0] + r * t.cos(), b[1] + r * t.sin()]);
    }
    for k in 0..=steps {
        let t = ang - std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * k as f64 / steps as f64;
        pts.push([a[0] + r * t.cos(), a[1] + r * t.sin()]);
    }
    // the walk above goes clockwise: turn it round so the capsule is counter-clockwise like a region
    pts.reverse();
    pts.iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect()
}

fn closed_paths(loops: &[&LoopData]) -> Vec<Path> {
    loops
        .iter()
        .filter(|l| l.closed() && l.pts.len() >= 6)
        .map(|l| {
            let mut p: Path = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
            if p.len() > 1 && p[0] == p[p.len() - 1] {
                p.pop();
            }
            p
        })
        .collect()
}

/// Whether `cap` adds anything to `region`, or takes anything out of it (`add` not set).
fn takes(cap: &Path, region: &[Path], add: bool) -> bool {
    let what = if add {
        BoolKind::Difference
    } else {
        BoolKind::Intersect
    };
    !clip::boolean(what, std::slice::from_ref(cap), region).is_empty()
}

/// The shapes with a dogbone relief at each inside corner, for a cutter of diameter `tool_dia` (mm). The shapes are joined as one
/// region first (a shape inside another is a hole, as everywhere in the app), so a result may have fewer or more shapes than the
/// input; all take operation `op`. Returns the new shapes and the number of reliefs made, or `None` when there is none to make.
pub fn dogbones(
    loops: &[&LoopData],
    tool_dia: f64,
    cut: Cut,
    op: Option<OperationId>,
) -> Option<(Vec<LoopData>, usize)> {
    reliefs(loops, tool_dia, cut, op, Relief::Dogbone)
}

/// The shape of a corner relief.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Relief {
    /// Along the bisector of the corner, into both walls.
    #[default]
    Dogbone,
    /// Straight out into one wall (the longer one, so the short wall keeps its length and the joint keeps its look); corners far from a right angle get a dogbone.
    TBone,
}

/// Like [`dogbones`], with a choice of relief.
pub fn reliefs(
    loops: &[&LoopData],
    tool_dia: f64,
    cut: Cut,
    op: Option<OperationId>,
    style: Relief,
) -> Option<(Vec<LoopData>, usize)> {
    reliefs_with_undercut(loops, tool_dia, cut, op, style, 0.0)
}

/// The most a relief may stop short of its corner (mm): more and the cutter hardly enters the relief.
pub fn max_undercut(tool_dia: f64) -> f64 {
    (0.8 * tool_dia / 2.0 * (std::f64::consts::SQRT_2 - 1.0)).max(0.0)
}

/// Like [`reliefs`], with the relief stopping `undercut` mm short of the corner: the cutter does not quite reach the corner, and
/// leaves a sliver there that the square corner of the mating part presses into. A press fit, and a smaller notch beside the joint than a
/// full relief leaves. 0 is the full relief; the value is kept between 0 and [`max_undercut`] (for a right angle; sharper corners
/// allow more, opener ones less, see below).
pub fn reliefs_with_undercut(
    loops: &[&LoopData],
    tool_dia: f64,
    cut: Cut,
    op: Option<OperationId>,
    style: Relief,
    undercut: f64,
) -> Option<(Vec<LoopData>, usize)> {
    if !(tool_dia > 1e-3) {
        return None;
    }
    let r = tool_dia / 2.0;
    let undercut = if undercut.is_finite() {
        undercut.max(0.0)
    } else {
        0.0
    };
    let region = clip::simplify_even_odd(&closed_paths(loops));
    if region.is_empty() {
        return None;
    }
    // which side of its path the region lies on: the largest path is an outer one
    let big =
        region
            .iter()
            .map(|p| clip::area(p))
            .fold(0.0_f64, |m, a| if a.abs() > m.abs() { a } else { m });
    let left_is_region = big > 0.0;
    let mut caps: Vec<Path> = Vec::new();
    let mut count = 0;
    for path in &region {
        let n = path.len();
        if n < 3 {
            continue;
        }
        let pt = |i: usize| {
            let q = path[i % n];
            [q[0] as f64 / S, q[1] as f64 / S]
        };
        for i in 0..n {
            let (a, p, b) = (pt(i + n - 1), pt(i), pt(i + 1));
            let (va, vb) = ([a[0] - p[0], a[1] - p[1]], [b[0] - p[0], b[1] - p[1]]);
            let (da, db) = (va[0].hypot(va[1]), vb[0].hypot(vb[1]));
            if da < 0.05 || db < 0.05 {
                continue;
            }
            let (ua, ub) = ([va[0] / da, va[1] / da], [vb[0] / db, vb[1] / db]);
            let psi = (ua[0] * ub[0] + ua[1] * ub[1])
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            if !is_corner(psi) {
                continue;
            }
            // a turn towards the region's side is a corner of the region itself (an inside corner for a cutter working inside it)
            let turn = (p[0] - a[0]) * (b[1] - p[1]) - (p[1] - a[1]) * (b[0] - p[0]);
            let towards_region = (turn > 0.0) == left_is_region;
            if (cut == Cut::Inside) != towards_region {
                continue;
            }
            // the bisector of the two walls points into the narrow side, where the cutter is
            let bis = [ua[0] + ub[0], ua[1] + ub[1]];
            let bl = bis[0].hypot(bis[1]);
            if bl < 1e-9 {
                continue;
            }
            let u = [bis[0] / bl, bis[1] / bl];
            let (from, to) = relief_at(p, [ua, ub], [da, db], u, psi, r, style, undercut);
            let cap = capsule(from, to, r + HAIR_MM);
            // one that stops short of the corner may touch neither wall where they bend away: that one is not counted
            let into = |(u, d): (Pt, f64)| {
                [from, to].into_iter().any(|q| {
                    let v = [q[0] - p[0], q[1] - p[1]];
                    let along = u[0] * v[0] + u[1] * v[1];
                    let off = (u[0] * v[1] - u[1] * v[0]).abs();
                    along > 0.0 && along < d && off < r + HAIR_MM / 2.0
                })
            };
            count += usize::from(
                into((ua, da)) || into((ub, db)) || takes(&cap, &region, cut == Cut::Inside),
            );
            caps.push(cap);
        }
    }
    if count == 0 {
        return None;
    }
    let caps = clip::simplify_even_odd(&caps.to_vec());
    // the capsules were joined with the even-odd rule only to merge overlaps: orient them as regions again
    let caps: Vec<Path> = caps.into_iter().collect();
    let res = clip::boolean(
        if cut == Cut::Inside {
            BoolKind::Union
        } else {
            BoolKind::Difference
        },
        &region,
        &caps,
    );
    let memberships = loops
        .first()
        .filter(|l| op.is_some_and(|id| l.uses_operation(id)))
        .map(|l| l.ops.clone())
        .unwrap_or_else(|| op.into_iter().collect());
    let out: Vec<LoopData> = res
        .into_iter()
        .filter(|p| p.len() >= 3)
        .map(|p| LoopData {
            c: 1,
            ops: memberships.clone(),
            rc: None,
            cr: None,
            el: None,
            pt: None,
            grp: None,
            lay: None,
            fj: None,
            pts: Points::new(p.iter().flat_map(|q| [q[0], q[1]]).collect()),
            ..Default::default()
        })
        .collect();
    if out.is_empty() {
        None
    } else {
        Some((out, count))
    }
}

/// What an edge of a plate does at a finger joint.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    /// Left straight.
    #[default]
    Flat,
    /// Fingers stand out of the edge (the first and last are at the corners).
    Tabs,
    /// Notches go into the edge, in the places where the other plate's tabs are.
    Slots,
}

/// How the fingers are cut.
#[derive(Clone, Copy, Debug)]
pub struct Fingers {
    /// Wanted width of a finger, mm. The edge gets an odd number of equal fingers as close to this as fits.
    pub width: f64,
    /// How far tabs stand out and slots go in: the thickness of the material, mm.
    pub depth: f64,
    /// Extra room in the slots, mm: each slot is this much wider than its tab.
    pub clearance: f64,
}

/// The number of fingers an edge of `len` mm gets for a wanted width: odd, at least 3, and the fingers as close to `width` as possible.
pub fn finger_count(len: f64, width: f64) -> usize {
    let n = (len / width.max(1e-6)).round().max(1.0) as usize;
    let n = if n.is_multiple_of(2) { n + 1 } else { n };
    // of the two odd counts either side of the ideal, the one that gives the width nearer to the wanted
    let alt = n.saturating_sub(2).max(3);
    let best = if (len / alt as f64 - width).abs() < (len / n as f64 - width).abs() {
        alt
    } else {
        n
    };
    best.max(3)
}

/// Outline of the rectangle `bx` = [min x, min y, max x, max y] with finger joint edges, counter-clockwise from the bottom left corner
/// (edges in the order bottom, right, top, left). `None` when the rectangle or the fingers are degenerate.
pub fn finger_outline(bx: [f64; 4], edges: [Edge; 4], f: Fingers) -> Option<Vec<[f64; 2]>> {
    let (w, h) = (bx[2] - bx[0], bx[3] - bx[1]);
    if !(w > 0.0 && h > 0.0 && f.width > 0.0 && f.depth > 0.0 && f.clearance >= 0.0) {
        return None;
    }
    let corners = [
        [bx[0], bx[1]],
        [bx[2], bx[1]],
        [bx[2], bx[3]],
        [bx[0], bx[3]],
    ];
    let elen = |e: usize| {
        let (p, q) = (corners[e], corners[(e + 1) % 4]);
        (q[0] - p[0]).hypot(q[1] - p[1])
    };
    // Two slots meet at a corner where both edges are Slots: the notches overlap in the corner square, so the outline goes round
    // their union (an L) instead of crossing itself. Only when the fingers are wider than the depth, which keeps the L simple.
    let merged = |e: usize| {
        edges[e] == Edge::Slots
            && edges[(e + 1) % 4] == Edge::Slots
            && elen(e) / finger_count(elen(e), f.width) as f64 > f.depth
            && elen((e + 1) % 4) / finger_count(elen((e + 1) % 4), f.width) as f64 > f.depth
    };
    let mut out: Vec<[f64; 2]> = Vec::new();
    for e in 0..4 {
        let (p, q) = (corners[e], corners[(e + 1) % 4]);
        let len = (q[0] - p[0]).hypot(q[1] - p[1]);
        let (ux, uy) = ((q[0] - p[0]) / len, (q[1] - p[1]) / len);
        // outward is to the right of the direction of travel for a counter-clockwise outline
        let (nx, ny) = (uy, -ux);
        let at = |s: f64, o: f64| [p[0] + ux * s + nx * o, p[1] + uy * s + ny * o];
        if !merged((e + 3) % 4) {
            out.push(p);
        }
        if edges[e] == Edge::Flat {
            continue;
        }
        if f.depth * 2.0 >= (if e % 2 == 0 { h } else { w }) {
            return None;
        }
        let n = finger_count(len, f.width);
        let fw = len / n as f64;
        let (merge_start, merge_end) = (merged((e + 3) % 4), merged(e));
        for k in (0..n).step_by(2) {
            let (a, b) = (fw * k as f64, fw * (k + 1) as f64);
            match edges[e] {
                Edge::Tabs => {
                    out.push(at(a, 0.0));
                    out.push(at(a, f.depth));
                    out.push(at(b, f.depth));
                    out.push(at(b, 0.0));
                }
                _ => {
                    let (a, b) = (
                        (a - f.clearance / 2.0).max(0.0),
                        (b + f.clearance / 2.0).min(len),
                    );
                    if k == 0 && merge_start {
                        out.push(at(b, -f.depth));
                        out.push(at(b, 0.0));
                        continue;
                    }
                    out.push(at(a, 0.0));
                    out.push(at(a, -f.depth));
                    if k + 1 == n && merge_end {
                        out.push(at(len - f.depth, -f.depth));
                        continue;
                    }
                    out.push(at(b, -f.depth));
                    out.push(at(b, 0.0));
                }
            }
        }
    }
    // a corner that lies in a slot or at the foot of a tab is repeated
    out.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if out.len() > 1
        && (out[0][0] - out[out.len() - 1][0]).abs() < 1e-9
        && (out[0][1] - out[out.len() - 1][1]).abs() < 1e-9
    {
        out.pop();
    }
    Some(out)
}

impl Edge {
    pub fn code(self) -> u8 {
        match self {
            Edge::Flat => 0,
            Edge::Tabs => 1,
            Edge::Slots => 2,
        }
    }
    fn from_code(c: u8) -> Edge {
        match c {
            1 => Edge::Tabs,
            2 => Edge::Slots,
            _ => Edge::Flat,
        }
    }
}

/// The shapes of the rectangle `bx` with fingers cut as `spec` says (and dogbones if it asks): the outline, or the pieces the dogbones
/// leave of it, each remembering `spec` so that `refit` can cut them again. `None` when the fingers do not fit. The second value is the
/// number of dogbones.
pub fn make_fingers(
    bx: [f64; 4],
    spec: &FingerSpec,
    op: Option<OperationId>,
) -> Option<(Vec<LoopData>, usize)> {
    let edges = spec.edges.map(Edge::from_code);
    let pts = finger_outline(
        bx,
        edges,
        Fingers {
            width: spec.width,
            depth: spec.depth,
            clearance: spec.clearance,
        },
    )?;
    let poly = crate::shapes::new_poly(&pts, true, op)?;
    let (mut ls, n) = match spec.dog.and_then(|d| {
        reliefs_with_undercut(
            &[&poly],
            d,
            Cut::Outside,
            op,
            Relief::Dogbone,
            spec.undercut.unwrap_or(0.0),
        )
    }) {
        Some(r) => r,
        None => (vec![poly], 0),
    };
    for l in ls.iter_mut() {
        l.fj = Some(spec.clone());
    }
    Some((ls, n))
}

/// What `refit` found.
#[derive(Debug, PartialEq)]
pub enum Refit {
    /// The shapes cut again for the new thickness.
    Done(Vec<LoopData>),
    /// The shapes are no longer what the fingers made (resized, turned, edited): leave them alone.
    Stale,
    /// The fingers do not fit the new thickness.
    Unfit,
}

/// Cuts the fingers of `group` (all the shapes that share one `FingerSpec`) again for a material `depth` mm thick. The shapes are only
/// touched when they are still what the first cut made, wherever the set stands: moved, turned by any angle or mirrored as a whole
/// (`frame`). Each shape keeps its group, layer and operations, and the numbers of the points it still has (`sides`).
pub fn refit(group: &[&LoopData], depth: f64) -> Refit {
    let Some(spec) = group.first().and_then(|l| l.fj.clone()) else {
        return Refit::Stale;
    };
    let Some(bb) = crate::shapes::bbox_many(group.iter().copied()) else {
        return Refit::Stale;
    };
    // the rectangle the fingers were cut into: the tabs stand out of it
    let base = frame::base_of(bb, &spec);
    let op = group[0].first_operation();
    // upright and as cut: the shapes are compared point by point, and the new ones take their places in order
    let near = |(a, b): (&i64, &i64)| (a - b).abs() as f64 <= frame::FINE;
    let as_cut = |o: &LoopData, g: &LoopData| {
        g.pts.len() == o.pts.len() && g.pts.iter().zip(&o.pts).all(near)
    };
    let upright = make_fingers(base, &spec, op).is_some_and(|(old, _)| {
        old.len() == group.len() && old.iter().zip(group).all(|(o, g)| as_cut(o, g))
    });
    if !upright {
        return frame::refit_placed(group, &spec, depth).unwrap_or(Refit::Stale);
    }
    let new_spec = FingerSpec {
        depth,
        ..spec.clone()
    };
    match make_fingers(base, &new_spec, op) {
        Some((mut ls, _)) => {
            for (l, g) in ls.iter_mut().zip(group.iter()) {
                l.grp = g.grp;
                l.lay = g.lay;
                l.ops = g.ops.clone();
                number_plate(l, g, base, [spec.depth, depth]);
            }
            Refit::Done(ls)
        }
        None => Refit::Unfit,
    }
}

/// Gives the closed outline `new`, made in the place of `old` with both upright, the numbers of the nodes it still has. Both are cut from
/// the rectangle `bx`, with fingers as deep as `deep` says (mm; nothing for a plain rectangle).
pub(crate) fn number_plate(new: &mut LoopData, old: &LoopData, bx: [f64; 4], deep: [f64; 2]) {
    let of = |l: &LoopData| -> Vec<[f64; 2]> {
        let nodes = l.nodes();
        nodes.iter().map(|p| p.map(|v| v as f64)).collect()
    };
    let (was, now) = (of(old), of(new));
    let plates = deep.map(|deep| sides::Plate {
        rect: bx.map(|v| v * S),
        deep: deep * S,
    });
    let (pairs, turned) = sides::kept(&was, &now, plates);
    new.renumber((old.numbers()).made_again(was.len(), now.len(), pairs, turned));
}

/// The six plates of a box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Bottom,
    Top,
    Front,
    Back,
    Left,
    Right,
    Divider,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Bottom => "Bottom",
            Side::Top => "Top",
            Side::Front => "Front",
            Side::Back => "Back",
            Side::Left => "Left",
            Side::Right => "Right",
            Side::Divider => "Divider",
        }
    }
    /// The plate that keeps a contested place wins: bottom and top over front and back over left and right.
    fn rank(self) -> u8 {
        match self {
            Side::Bottom | Side::Top => 0,
            Side::Front | Side::Back => 1,
            _ => 2,
        }
    }
}

/// A box made of finger-jointed plates. Sizes are outside sizes in mm.
#[derive(Clone, Copy, Debug)]
pub struct BoxSpec {
    pub w: f64,
    pub d: f64,
    pub h: f64,
    /// Thickness of the material.
    pub t: f64,
    pub finger: f64,
    pub clearance: f64,
    /// A top plate as well; without it the box is open.
    pub lid: bool,
    /// Plates standing inside the box, parallel to the left and right plates (splitting the width), evenly spaced, held in slots of the plates they meet.
    pub div_w: usize,
    /// Plates parallel to the front and back, splitting the depth. Where they cross the others each is slotted halfway (a half-lap).
    pub div_d: usize,
}

/// One plate: its size and its outline in its own frame, counter-clockwise, with the lower left corner of its box at (0, 0).
#[derive(Clone, Debug)]
pub struct Panel {
    pub side: Side,
    pub w: f64,
    pub h: f64,
    pub outline: Vec<[f64; 2]>,
    /// Slots cut right through the plate, for the tabs of dividers.
    pub holes: Vec<Vec<[f64; 2]>>,
    /// For a divider: (true when it splits the width, where it starts along that axis in mm from the outside).
    pub pos: Option<(bool, f64)>,
}

fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> Path {
    poly_path(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}
fn poly_path(p: &[[f64; 2]]) -> Path {
    p.iter()
        .map(|q| [(q[0] * S).round() as i64, (q[1] * S).round() as i64])
        .collect()
}

/// Where each of `n` dividers starts along an axis of outside length `span`, mm from the outside.
pub fn divider_positions(span: f64, n: usize, t: f64) -> Vec<f64> {
    let nf = n as f64;
    let cw = (span - 2.0 * t - nf * t) / (nf + 1.0);
    (1..=n)
        .map(|j| t + j as f64 * cw + (j as f64 - 1.0) * t)
        .collect()
}

/// `spans` without the parts that lie in the `cut` intervals (leftovers under half a millimetre are dropped).
fn spans_minus(spans: Vec<(f64, f64)>, cut: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for sp in spans {
        let mut cur = vec![sp];
        for &(e0, e1) in cut {
            cur = cur
                .into_iter()
                .flat_map(|(a, b)| {
                    if e1 <= a || e0 >= b {
                        vec![(a, b)]
                    } else {
                        let mut v = Vec::new();
                        if e0 > a {
                            v.push((a, e0));
                        }
                        if e1 < b {
                            v.push((e1, b));
                        }
                        v
                    }
                })
                .collect();
        }
        out.extend(cur.into_iter().filter(|(a, b)| b - a > 0.5));
    }
    out
}

/// The even-numbered finger spans (start, end) of an odd number of equal fingers fitted into [from, to].
fn even_spans(from: f64, to: f64, width: f64) -> Vec<(f64, f64)> {
    let n = finger_count(to - from, width);
    let fw = (to - from) / n as f64;
    (0..n)
        .step_by(2)
        .map(|k| (from + fw * k as f64, from + fw * (k + 1) as f64))
        .collect()
}

fn rect_pts(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The plates of a box that fit together. Every joint along a box edge alternates between the two plates that meet there, an odd
/// number of fingers from one end to the other, and each of the eight corners belongs to one plate only, so that nothing
/// overlaps and nothing is missing (except the clearance).
pub fn box_panels(b: BoxSpec) -> Result<Vec<Panel>, String> {
    let t = b.t;
    if !(t > 0.0 && b.finger > 0.0 && b.clearance >= 0.0) {
        return Err(tr("The thickness and the finger width must be above zero.").into());
    }
    if b.w < 4.0 * t || b.d < 4.0 * t || b.h < 4.0 * t {
        return Err(tr_f(
            "The box must be at least {v} mm in every direction for {t} mm material.",
            &[("v", &(4.0 * t)), ("t", &t)],
        ));
    }
    for (n, la, lb) in [(b.div_w, b.d, b.w), (b.div_d, b.w, b.d)] {
        if n == 0 {
            continue;
        }
        if b.h < 6.0 * t {
            return Err(tr_f(
                "Dividers need a box at least {v} mm high for {t} mm material.",
                &[("v", &(6.0 * t)), ("t", &t)],
            ));
        }
        if la < 6.0 * t {
            return Err(tr("The box is too short for dividers.").into());
        }
        let cw = (lb - 2.0 * t - n as f64 * t) / (n as f64 + 1.0);
        if cw < 2.0 * t {
            return Err(tr("The dividers are too close together: the compartments must be at least twice the material thickness.").into());
        }
    }
    let (xs_list, ys_list) = (
        divider_positions(b.w, b.div_w, t),
        divider_positions(b.d, b.div_d, t),
    );
    let sides: Vec<Side> = if b.lid {
        vec![
            Side::Bottom,
            Side::Top,
            Side::Front,
            Side::Back,
            Side::Left,
            Side::Right,
        ]
    } else {
        vec![
            Side::Bottom,
            Side::Front,
            Side::Back,
            Side::Left,
            Side::Right,
        ]
    };
    // the plate that owns the corner cube where three plates (one of each pair of axes) would meet
    let corner_owner = |z: Option<Side>, y: Side, x: Side| -> Side {
        [z, Some(y), Some(x)]
            .into_iter()
            .flatten()
            .min_by_key(|s| s.rank())
            .unwrap_or(x)
    };
    let mut out = Vec::new();
    for &side in &sides {
        // size, and for each local edge (bottom, right, top, left) the neighbouring plate, and for each local corner
        // (lower left, lower right, upper right, upper left) the owner of the corner cube
        let (w, h, nb, owners): (f64, f64, [Option<Side>; 4], [Side; 4]) = {
            let has = |s: Side| sides.contains(&s);
            let zs = |bottom: bool| {
                if bottom {
                    Some(Side::Bottom)
                } else if has(Side::Top) {
                    Some(Side::Top)
                } else {
                    None
                }
            };
            match side {
                Side::Front | Side::Back => {
                    let (l, r) = (Side::Left, Side::Right);
                    (
                        b.w,
                        b.h,
                        [
                            Some(Side::Bottom),
                            Some(r),
                            has(Side::Top).then_some(Side::Top),
                            Some(l),
                        ],
                        [
                            corner_owner(zs(true), side, l),
                            corner_owner(zs(true), side, r),
                            corner_owner(zs(false), side, r),
                            corner_owner(zs(false), side, l),
                        ],
                    )
                }
                Side::Left | Side::Right => {
                    let (f, k) = (Side::Front, Side::Back);
                    (
                        b.d,
                        b.h,
                        [
                            Some(Side::Bottom),
                            Some(k),
                            has(Side::Top).then_some(Side::Top),
                            Some(f),
                        ],
                        [
                            corner_owner(zs(true), f, side),
                            corner_owner(zs(true), k, side),
                            corner_owner(zs(false), k, side),
                            corner_owner(zs(false), f, side),
                        ],
                    )
                }
                Side::Bottom | Side::Top | Side::Divider => {
                    let z = Some(side);
                    (
                        b.w,
                        b.d,
                        [
                            Some(Side::Front),
                            Some(Side::Right),
                            Some(Side::Back),
                            Some(Side::Left),
                        ],
                        [
                            corner_owner(z, Side::Front, Side::Left),
                            corner_owner(z, Side::Front, Side::Right),
                            corner_owner(z, Side::Back, Side::Right),
                            corner_owner(z, Side::Back, Side::Left),
                        ],
                    )
                }
            }
        };
        let mut notches: Vec<Path> = Vec::new();
        // corner cubes that belong to another plate
        let cs = [(0.0, 0.0), (w - t, 0.0), (w - t, h - t), (0.0, h - t)];
        for (k, (x, y)) in cs.iter().enumerate() {
            if owners[k] != side {
                notches.push(rect_path(*x, *y, x + t, y + t));
            }
        }
        for e in 0..4 {
            let Some(n) = nb[e] else { continue };
            let len = if e % 2 == 0 { w } else { h };
            let inner = len - 2.0 * t;
            if inner <= 0.0 {
                return Err(tr("The box is too small for this material.").into());
            }
            let cnt = finger_count(inner, b.finger);
            let fw = inner / cnt as f64;
            let owns_even = side.rank() < n.rank();
            for k in 0..cnt {
                if (k % 2 == 0) == owns_even {
                    continue;
                }
                let a = (t + fw * k as f64 - b.clearance / 4.0).max(t * 0.0);
                let z = (t + fw * (k + 1) as f64 + b.clearance / 4.0).min(len);
                notches.push(match e {
                    0 => rect_path(a, 0.0, z, t),
                    1 => rect_path(w - t, a, w, z),
                    2 => rect_path(a, h - t, z, h),
                    _ => rect_path(0.0, a, t, z),
                });
            }
        }
        let base = vec![rect_path(0.0, 0.0, w, h)];
        let cut = if notches.is_empty() {
            base
        } else {
            // all the notches run the same way round, so where they overlap (clearance) they add up rather than cancel
            clip::boolean(BoolKind::Difference, &base, &notches)
        };
        if cut.len() != 1 {
            return Err(tr("A plate came out in pieces: try a different finger width.").into());
        }
        let pts = cut[0]
            .iter()
            .map(|q| [q[0] as f64 / S, q[1] as f64 / S])
            .collect();
        // slots for the tabs of the dividers
        let mut holes = Vec::new();
        let c = b.clearance / 2.0;
        let zs = even_spans(2.0 * t, b.h - 2.0 * t, b.finger);
        let x_foot: Vec<(f64, f64)> = xs_list
            .iter()
            .map(|x| (x - 2.0 * c, x + t + 2.0 * c))
            .collect();
        for &xs in &xs_list {
            match side {
                Side::Front | Side::Back => {
                    for (z0, z1) in &zs {
                        holes.push(rect_pts(xs - c, z0 - c, xs + t + c, z1 + c));
                    }
                }
                Side::Bottom => {
                    for (y0, y1) in even_spans(2.0 * t, b.d - 2.0 * t, b.finger) {
                        holes.push(rect_pts(xs - c, y0 - c, xs + t + c, y1 + c));
                    }
                }
                _ => {}
            }
        }
        for &ys in &ys_list {
            match side {
                Side::Left | Side::Right => {
                    for (z0, z1) in &zs {
                        holes.push(rect_pts(ys - c, z0 - c, ys + t + c, z1 + c));
                    }
                }
                // the tabs of these dividers stop short of the ones they cross
                Side::Bottom => {
                    for (x0, x1) in
                        spans_minus(even_spans(2.0 * t, b.w - 2.0 * t, b.finger), &x_foot)
                    {
                        holes.push(rect_pts(x0 - c, ys - c, x1 + c, ys + t + c));
                    }
                }
                _ => {}
            }
        }
        out.push(Panel {
            side,
            w,
            h,
            outline: pts,
            holes,
            pos: None,
        });
    }
    // the dividers: a body between the plates it meets, with tabs into their slots, and half-lap slots where they cross
    let hd = b.h - t;
    let zmid = t + (hd - t) / 2.0;
    let c = b.clearance / 2.0;
    let empty: Vec<Path> = Vec::new();
    for (split_w, la, here, across) in [
        (true, b.d, &xs_list, &ys_list),
        (false, b.w, &ys_list, &xs_list),
    ] {
        let tabs = if split_w {
            even_spans(2.0 * t, la - 2.0 * t, b.finger)
        } else {
            let foot: Vec<(f64, f64)> = across
                .iter()
                .map(|x| (x - 2.0 * c, x + t + 2.0 * c))
                .collect();
            spans_minus(even_spans(2.0 * t, la - 2.0 * t, b.finger), &foot)
        };
        let mut parts: Vec<Path> = vec![rect_path(t, t, la - t, hd)];
        for (y0, y1) in tabs {
            parts.push(rect_path(y0, 0.0, y1, t));
        }
        for (z0, z1) in even_spans(2.0 * t, b.h - 2.0 * t, b.finger) {
            parts.push(rect_path(0.0, z0, t, z1));
            parts.push(rect_path(la - t, z0, la, z1));
        }
        let mut body = clip::boolean(BoolKind::Union, &parts, &empty);
        if !across.is_empty() {
            // the dividers splitting the width keep the lower half where they cross, the others the upper half
            let slots: Vec<Path> = across
                .iter()
                .map(|&a| {
                    if split_w {
                        rect_path(a - c, zmid - c / 2.0, a + t + c, hd + 1.0)
                    } else {
                        rect_path(a - c, t - 1.0, a + t + c, zmid + c / 2.0)
                    }
                })
                .collect();
            body = clip::boolean(BoolKind::Difference, &body, &slots);
        }
        if body.len() != 1 {
            return Err(tr("A divider came out in pieces: try a different finger width.").into());
        }
        let pts: Vec<[f64; 2]> = body[0]
            .iter()
            .map(|q| [q[0] as f64 / S, q[1] as f64 / S])
            .collect();
        for &st in here.iter() {
            out.push(Panel {
                side: Side::Divider,
                w: la,
                h: hd,
                outline: pts.clone(),
                holes: Vec::new(),
                pos: Some((split_w, st)),
            });
        }
    }
    Ok(out)
}

/// Places plates in rows no wider than `max_w`, `gap` apart: the lower left corner of each, relative to the first row's start.
pub fn layout(panels: &[Panel], gap: f64, max_w: f64) -> Vec<[f64; 2]> {
    let (mut x, mut y, mut row_h) = (0.0, 0.0, 0.0_f64);
    let mut out = Vec::new();
    for p in panels {
        if x > 0.0 && x + p.w > max_w {
            x = 0.0;
            y += row_h + gap;
            row_h = 0.0;
        }
        out.push([x, y]);
        x += p.w + gap;
        row_h = row_h.max(p.h);
    }
    out
}

pub(crate) mod exact;
pub(crate) mod frame;
pub(crate) mod sides;

#[cfg(test)]
mod tests;
