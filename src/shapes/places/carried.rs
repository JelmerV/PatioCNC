//! Places of an edit that knows where each edge went: it cut some of them, or took whole ones along to another outline. Such a place is
//! never looked for, as an outline can pass one spot more than once; only how far along its edge it is, is measured again.
use super::{far, on_piece, Edges, Line, NO_LENGTH_MM, P};
use crate::curve::{Contour, Moves};
use crate::model::{LoopData, Place};
use crate::shapes::lift::same_points;

/// How far (mm) along its edge a place may be beside the share that lengths give: the points drawn for a curve and for its parts are not
/// the same, which makes either a little shorter.
const BESIDE_MM: f64 = 0.05;
/// Two places this near (mm) along an outline are at one spot when they are as near in space.
const TURN_MM: f64 = 0.1;

impl Edges<'_> {
    /// The share along edge `k` where it is nearest to `p`, going from the share `at` for as long as it comes nearer, and no farther than
    /// [`BESIDE_MM`]: on the other side of a tip it can be nearer still, and is not the place.
    fn beside(&self, k: usize, at: f64, p: P) -> f64 {
        let len = self.length(k);
        let pieces: Vec<[P; 2]> = self.pieces(k).collect();
        if pieces.len() < 2 || len < NO_LENGTH_MM {
            return at;
        }
        // where on each piece it is nearest, from the one that `at` is on
        let mut s = 0.0;
        let nearest = pieces.iter().map(|&[a, b]| {
            let (from, own) = (s, far(a, b));
            s += own;
            let (t, q) = on_piece(a, b, p);
            (from + t * own, far(q, p), [from, s])
        });
        let all: Vec<(f64, f64, [f64; 2])> = nearest.collect();
        let on = (all.iter().position(|x| at * len <= x.2[1])).unwrap_or(all.len() - 1);
        let mut best = all[on];
        // (from the end of a piece it goes on along the next)
        let step = if best.0 > at * len { 1 } else { -1 };
        let mut next = on.checked_add_signed(step);
        while let Some(x) = next.and_then(|k| all.get(k)) {
            let end = if step > 0 { best.2[1] } else { best.2[0] };
            if (best.0 - end).abs() > NO_LENGTH_MM || x.1 >= best.1 {
                break;
            }
            best = *x;
            next = next.and_then(|k| k.checked_add_signed(step));
        }
        best.0.clamp(at * len - BESIDE_MM, at * len + BESIDE_MM) / len
    }
}

/// The curve that the polyline `old` is cut or joined as, and the place of it there. What it says it was made with ends with that.
pub(crate) fn as_curve_of(old: &LoopData, place: Place) -> Option<(LoopData, Place)> {
    let curve = curve(old)?;
    let place = on_curve(old, &curve, place)?;
    Some((curve, place))
}

/// The curve of [`as_curve_of`].
pub(super) fn curve(old: &LoopData) -> Option<LoopData> {
    let bare = LoopData {
        fj: None,
        ..old.clone()
    };
    bare.lifted().ok()
}

/// The place of [`as_curve_of`] on that `curve`.
pub(super) fn on_curve(old: &LoopData, curve: &LoopData, place: Place) -> Option<Place> {
    let Some((points, end)) = same_points(old, curve) else {
        // (drawn as a circle or a rectangle, which it is again)
        return super::follow(old, curve, place).place();
    };
    let k = Edges::of(old)?.index(place.node)?;
    // an edge without length is none of the curve: that place is at the node both its ends are, which for a point at the end that
    // repeats the first one is the first
    let (node, at) = if k < end {
        let node = points.partition_point(|p| *p <= k).checked_sub(1)?;
        let next = points.get(node + 1).copied().unwrap_or(end);
        (node, if k + 1 == next { place.at } else { 0.0 })
    } else {
        (0, 0.0)
    };
    // (at the end of an open one no edge begins)
    let (node, at) = match !curve.closed() && node + 1 == points.len() {
        true => (node.checked_sub(1)?, 1.0),
        false => (node, at),
    };
    Some(Place::new(curve.numbers().at(node), at))
}

/// The place of `old` on `new`, which has every edge of it, those in `cuts` cut: which edge, and at which share of its length, in order.
pub(crate) fn cut(
    old: &LoopData,
    new: &LoopData,
    cuts: &[(usize, f64)],
    place: Place,
) -> Option<Place> {
    let (was, now) = (Edges::of(old)?, Edges::of(new)?);
    let k = was.index(place.node)?;
    let before = cuts.iter().filter(|c| c.0 < k).count();
    let own = || cuts.iter().filter(|c| c.0 == k).map(|c| c.1);
    let part = own().filter(|at| *at <= place.at).count();
    let edge = k + before + part;
    if edge >= now.edges() {
        return None;
    }
    if own().next().is_none() {
        return Some(Place::new(now.numbers.at(edge), place.at));
    }
    let from = part
        .checked_sub(1)
        .and_then(|k| own().nth(k))
        .unwrap_or(0.0);
    let to = own().nth(part).unwrap_or(1.0);
    let at = match to > from {
        true => ((place.at - from) / (to - from)).clamp(0.0, 1.0),
        false => 0.0,
    };
    let (p, _) = was.along(k, place.at);
    Some(Place::new(now.numbers.at(edge), now.beside(edge, at, p)))
}

/// Where the place at the share `at` of segment `seg` of `old` is after an edit that moved whole segments: the piece, and the place on it
/// (`piece` says which shape that is). One on a segment that went nowhere is there only when it is at an end of that which another
/// segment has too, but for `near` (mm).
pub(crate) fn moved_to<'a>(
    old: &Contour,
    moves: &Moves,
    (seg, at): (usize, f64),
    near: f64,
    piece: impl Fn(usize) -> Option<&'a LoopData>,
) -> Option<(usize, Place)> {
    if let Some((k, seg, at)) = moves.place(seg, at) {
        let n = piece(k)?.native()?.contour();
        return Some((k, Place::new(n.numbers().at(seg), at)));
    }
    let (k, node) = moves.nodes.get(end_near(old, seg, at, near)?).copied()??;
    let n = piece(k)?.native()?.contour();
    // (the last node of a path has no edge that leaves it)
    let last = !n.closed && node == n.segs.len();
    let edge = node - usize::from(last);
    Some((
        k,
        Place::new(n.numbers().at(edge), f64::from(u8::from(last))),
    ))
}

/// The node at the end of segment `seg` that the share `at` of it is at, but for `near` (mm).
fn end_near(c: &Contour, seg: usize, at: f64, near: f64) -> Option<usize> {
    let long = c.part(seg, 1).ok()?.length(near / 10.0).ok()?;
    match (at * long <= near, (1.0 - at) * long <= near) {
        (true, _) => Some(seg),
        (_, true) if c.closed => Some((seg + 1) % c.segs.len()),
        (_, true) => Some(seg + 1),
        _ => None,
    }
}

/// Whether the places `a` and `b` of `l`, which are at one spot, are on the same pass of the outline there: where it crosses itself, a tab
/// on either pass is one of its own.
pub(crate) fn one_pass(l: &LoopData, a: Place, b: Place) -> bool {
    a == b
        || Line::of(l, false).is_some_and(|line| {
            let along = line.along(a, false).zip(line.along(b, false));
            along.is_some_and(|(s, t)| {
                let by = (s - t).abs();
                by.min(if l.closed() { line.len - by } else { by }) <= TURN_MM
            })
        })
}
