//! The point numbers of an outline that something else keeps: the corners a linked fillet was picked on, the joints of a fitted set.
//! What a number becomes when the outline is listed otherwise is worked out here and nowhere else. The two kinds of shape list a
//! mirrored outline otherwise, so a rule for one of them points at another corner of the other, and nothing says so.
//!
//! A manual tab and the chosen start are places, not numbers: [`super::keep`].
use super::linked::Feature;
use crate::curve::{Contour, Pt};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;
use std::collections::BTreeSet;

/// The number that point `i` of the `n` of a closed outline has in `now`, the same outline turned round. A mirrored closed outline is
/// turned round to keep its direction: a polyline lists its points from the last back to the first, a curve keeps its first node.
pub(crate) fn turned_round(now: &LoopData, n: usize, i: usize) -> usize {
    match now.is_native() {
        true => (n - i) % n,
        false => n - 1 - i,
    }
}

/// Whether `g` is a linked fillet of picked corners of a shape that `of` says yes to.
pub(crate) fn reads(g: &ShapeGroup, of: impl Fn(ObjectId) -> bool) -> bool {
    matches!(&g.linked, Some(Feature::Fillet { source, corners: Some(_), .. }) if of(*source))
}

/// Whether `g` is a linked fillet of picked corners of a shape that an edit made list a mirrored outline otherwise: `was` and `now` are
/// the shapes before and after it. In a mirrored group the corners then have other numbers, though they have the same ones on the
/// drawing: the group does not keep its own.
pub(crate) fn relisted(g: &ShapeGroup, was: &[LoopData], now: &[LoopData]) -> bool {
    let order = |l: &LoopData| (l.is_native(), l.closed());
    let find = |v: &[LoopData], id| v.iter().find(|l| l.id == id).map(order);
    reads(g, |id| {
        let both = find(was, id).zip(find(now, id));
        both.is_some_and(|(a, b)| a != b)
    })
}

/// The picked corners of the linked fillets in `groups` that follow shape `id`, and how many points it had when they were picked.
fn picked(
    groups: &mut [ShapeGroup],
    id: ObjectId,
) -> impl Iterator<Item = (&mut BTreeSet<usize>, &mut Option<usize>)> {
    groups.iter_mut().filter_map(move |g| match &mut g.linked {
        Some(Feature::Fillet {
            source,
            corners: Some(corners),
            point_count,
            ..
        }) if *source == id => Some((corners, point_count)),
        _ => None,
    })
}

/// The point count of a fillet whose corners cannot be told any more. No outline has it, and the next refresh unlinks the fillet.
pub(super) const LOST: usize = 0;

/// `now` is a mirrored shape, listed as its kind is: the corners picked on it are the same ones.
pub(crate) fn mirrored(groups: &mut [ShapeGroup], now: &LoopData) {
    let n = now.pts.len() / 2;
    if !now.closed() || n < 3 {
        return;
    }
    for (corners, count) in picked(groups, now.id) {
        // while a typed value has changed the number of points, the corners are still those of the count they were picked at
        let n = count.unwrap_or(n);
        let own = corners.iter().filter(|&&i| i < n);
        *corners = own.map(|&i| turned_round(now, n, i)).collect();
    }
}

/// An edit put `now` in the place of `was`, which has the same id: the corners picked on it are the same ones. `along`: it moved points
/// and kept their order. A fillet whose corners cannot be told is unlinked at the next refresh.
pub(crate) fn edited(groups: &mut [ShapeGroup], was: &LoopData, now: &LoopData, along: bool) {
    if was.pts == now.pts || picked(groups, now.id).next().is_none() {
        return;
    }
    // as in `keep`: the edit made a curve of a polyline first, and that has numbers of its own
    let lifted = (now.is_native() && !was.is_native()).then(|| was.lifted().ok());
    match lifted.flatten() {
        Some(curve) => {
            step(groups, was, &curve, false);
            step(groups, &curve, now, along);
        }
        None => step(groups, was, now, along),
    }
}

/// A generator made `now` again in the place of `was`: an outline with as many points and the same corners in and out has them in the
/// same order, as it is built the same way.
pub(crate) fn remade(groups: &mut [ShapeGroup], was: &LoopData, now: &LoopData) {
    let turns = |l: &LoopData| {
        let p = l.pts.as_chunks::<2>().0;
        let n = p.len();
        let side = |i: usize| {
            let [a, b, c] = [p[i], p[(i + 1) % n], p[(i + 2) % n]].map(|q| q.map(i128::from));
            ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])).signum()
        };
        (0..n).map(side).collect::<Vec<_>>()
    };
    edited(groups, was, now, turns(was) == turns(now));
}

/// [`edited`] from one outline straight to the other.
fn step(groups: &mut [ShapeGroup], was: &LoopData, now: &LoopData, along: bool) {
    if was.pts == now.pts {
        return;
    }
    let (p, q) = (was.pts.as_chunks::<2>().0, now.pts.as_chunks::<2>().0);
    if along && p.len() == q.len() && was.closed() == now.closed() {
        return;
    }
    // a value of a drawn shape: one with another number of points for now, as with round corners, waits for the count it was picked at
    let drawn = was.primitive().zip(now.primitive());
    if drawn.is_some_and(|(a, b)| a.lists_as(b)) {
        for (_, count) in picked(groups, now.id) {
            count.get_or_insert(p.len());
        }
        return;
    }
    // the points of an arc or a curve come and go with its size
    let nodes = |l: &LoopData| (l.native()).is_none_or(|n| n.contour().only_lines());
    let known = nodes(was) && nodes(now);
    let beside = |v: &[[i64; 2]], i: usize| [v[(i + v.len() - 1) % v.len()], v[(i + 1) % v.len()]];
    // the point at the same place; of two there, the one between the same neighbours
    let place = |i: usize| {
        let at = p.get(i)?;
        let next = beside(p, i);
        let same = |j: &usize| beside(q, *j).iter().filter(|b| next.contains(b)).count();
        let there = (0..q.len()).filter(|&j| q[j] == *at);
        there.rev().max_by_key(same)
    };
    for (corners, count) in picked(groups, now.id) {
        let fits = known && count.is_none_or(|n| n == p.len());
        let to = fits.then(|| corners.iter().map(|&i| place(i)).collect());
        match to.flatten() {
            Some(to) => (*corners, *count) = (to, Some(q.len())),
            None => *count = Some(LOST),
        }
    }
}

/// A linked result `was` is made again as `now`, which has the same id: the corners picked on it are the same ones. Nothing says how the
/// new outline came about, so they are followed only when it leaves no doubt: it has the sides of `was`, each in its own direction,
/// from whatever point it is listed (moved, or resized along its sides), or all corners but one are where they were. A turned or
/// mirrored outline can pass for another one, so what turns or mirrors a source takes its results along ([`with_results`]). Else the
/// next refresh unlinks the fillet.
pub(crate) fn made_again(groups: &mut [ShapeGroup], was: &LoopData, now: &LoopData) {
    if was.pts == now.pts || picked(groups, now.id).next().is_none() {
        return;
    }
    // as the fillet counts them: a point that repeats the one before it has no number
    let (p, q) = (super::query::pts_mm(was), super::query::pts_mm(now));
    let n = p.len();
    let sides = |v: &[Pt]| -> Vec<Pt> {
        let next = v.iter().cycle().skip(1);
        let side = |(a, b): (&Pt, &Pt)| [b[0] - a[0], b[1] - a[1]];
        v.iter().zip(next).map(side).collect()
    };
    let (a, b) = (sides(&p), sides(&q));
    // the end of the shorter side lies this near the longer one: both are rounded
    let along = |a: Pt, b: Pt| {
        let across = (a[0] * b[1] - a[1] * b[0]).abs();
        let longer = a[0].hypot(a[1]).max(b[0].hypot(b[1]));
        a[0] * b[0] + a[1] * b[1] > 0.0 && across <= 0.004 * longer
    };
    let from = |k: &usize| (0..n).all(|i| along(a[i], b[(i + k) % n]));
    let mut firsts = (0..n).filter(|k| n == q.len() && from(k));
    let shift = firsts.next().filter(|_| firsts.next().is_none());
    // the one point at the place of point `i`, up to the rounding of a result (`linked::kept`)
    let place = |i: usize| {
        let mut there =
            (0..q.len()).filter(|&j| (0..2).all(|k| (p[i][k] - q[j][k]).abs() < 0.0105));
        there.next().filter(|_| there.next().is_none())
    };
    let corner = |i: &usize| super::query::corner_at(&p, *i, true).is_some();
    let stays = shift.is_none() && {
        let (there, gone): (Vec<_>, Vec<_>) =
            ((0..n).filter(corner)).partition(|&i| place(i).is_some());
        gone.is_empty() || (gone.len() == 1 && there.len() > 1)
    };
    for (corners, count) in picked(groups, now.id) {
        let to = |&i: &usize| match shift {
            Some(k) => (i < n).then(|| (i + k) % n),
            None => (stays && i < n).then(|| place(i)).flatten(),
        };
        let fits = count.is_none_or(|c| c == was.pts.len() / 2);
        match fits.then(|| corners.iter().map(to).collect()).flatten() {
            Some(to) => (*corners, *count) = (to, Some(now.pts.len() / 2)),
            None => *count = Some(LOST),
        }
    }
}

/// `sel` with the linked offsets and fillets of what is in it, when a linked fillet of picked corners follows one of these: what turns or
/// mirrors `sel` takes them along. Made again from a turned or mirrored square they would look as they did, and nothing would tell
/// which corner is which ([`made_again`]).
pub(crate) fn with_results(d: &ProjectData, sel: &Selection) -> Selection {
    let mut all = sel.clone();
    loop {
        let own = |g: &&ShapeGroup| match &g.linked {
            Some(f @ (Feature::Offset { .. } | Feature::Fillet { .. })) => {
                f.sources().all(|s| all.contains(&s))
            }
            _ => false,
        };
        let made: BTreeSet<i64> = d.groups.iter().filter(own).map(|g| g.id).collect();
        let of = |l: &&LoopData| l.grp.is_some_and(|g| made.contains(&g)) && !all.contains(&l.id);
        let more: Vec<_> = d.loops.iter().filter(of).map(|l| l.id).collect();
        if more.is_empty() {
            break;
        }
        all.extend(more);
    }
    let picked = |g: &ShapeGroup| reads(g, |s| all.contains(&s) && !sel.contains(&s));
    match d.groups.iter().any(picked) {
        true => all,
        false => sel.clone(),
    }
}

/// Picked corners and the number of points they were picked at.
type Picks = (BTreeSet<usize>, Option<usize>);

/// What [`keep_up`] saw last.
#[derive(Clone, Debug)]
pub struct Seen {
    source: ObjectId,
    pts: Vec<i64>,
    own: Picks,
    saved: Option<Picks>,
}

/// Has the fillet `feature`, which a window holds while the project can change, keep up with it: called whenever the window is drawn,
/// with `seen` kept for it. The corners go where those of the saved feature `editing` went, when they are the same ones. Corners that
/// are only in the window are picked again when the outline changed otherwise than by a move: until then the fillet says that its point
/// count changed.
pub fn keep_up(
    d: &ProjectData,
    editing: Option<i64>,
    feature: &mut Feature,
    seen: &mut Option<Seen>,
) {
    let was = seen.take();
    let Feature::Fillet {
        source,
        corners: Some(corners),
        point_count,
        ..
    } = feature
    else {
        return;
    };
    let saved = d.groups.iter().find(|g| Some(g.id) == editing);
    let saved = saved.and_then(|g| match &g.linked {
        Some(Feature::Fillet {
            source: s,
            corners: Some(c),
            point_count: n,
            ..
        }) if s == source => Some((c.clone(), *n)),
        _ => None,
    });
    let l = d.loops.iter().find(|l| l.id == *source);
    let pts = l.map_or_else(Vec::new, |l| l.pts.clone());
    let own = (corners.clone(), *point_count);
    if let Some(was) = was.filter(|w| (w.source, &w.own) == (*source, &own) && w.pts != pts) {
        match saved.clone().filter(|_| was.saved.as_ref() == Some(&own)) {
            Some(now) => (*corners, *point_count) = now,
            None if moved(&was.pts, &pts) => {}
            None => *point_count = Some(LOST),
        }
    }
    let own = (corners.clone(), *point_count);
    *seen = Some(Seen {
        source: *source,
        pts,
        own,
        saved,
    });
}

/// Whether `b` is `a` at another place.
fn moved(a: &[i64], b: &[i64]) -> bool {
    let by = |k: usize| Some(b.get(k)? - a.get(k)?);
    a.len() == b.len() && (0..a.len()).all(|k| by(k) == by(k % 2))
}

/// The numbers of the nodes `selected` of `was` in `now`, the same shape after a step that is no edit of its nodes: undone, mirrored,
/// or another number of corners. `place` is where a place of `was` is now. One that cannot be told is not selected any more.
pub fn nodes_after(
    was: &Contour,
    now: &Contour,
    selected: &BTreeSet<usize>,
    place: impl Fn(Pt) -> Pt,
) -> BTreeSet<usize> {
    let nodes = |c: &Contour| (0..c.node_count()).filter_map(|n| c.node(n)).collect();
    let (a, b): (Vec<Pt>, Vec<Pt>) = (nodes(was), nodes(now));
    let a: Vec<Pt> = a.into_iter().map(place).collect();
    let near = |p: Pt, q: Pt| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.002;
    // the others are where they were: the selected ones were moved
    let stay = |k: usize| selected.contains(&k) || near(a[k], b[k]);
    if a.len() == b.len() && was.closed == now.closed && (0..a.len()).all(stay) {
        return selected.clone();
    }
    let to = |k: &usize| (0..b.len()).find(|&j| near(a[*k], b[j]));
    let there = selected.iter().filter(|&&k| k < a.len());
    there.filter_map(to).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{blank_project, new_poly, rotate_about, translate};

    fn outline(at: &[Pt]) -> LoopData {
        let mut l = new_poly(at, true, None).expect("an outline");
        l.id = ObjectId::from_wire(1);
        l
    }

    fn fillet(corner: usize, count: usize) -> Feature {
        Feature::Fillet {
            source: ObjectId::from_wire(1),
            radius_mm: 1.0,
            corners: Some([corner].into()),
            point_count: Some(count),
        }
    }

    fn group(f: Feature) -> ShapeGroup {
        ShapeGroup {
            id: 7,
            name: String::new(),
            locked: false,
            text: None,
            linked: Some(f),
            generated: None,
        }
    }

    const L: [Pt; 6] = [
        [0.0, 0.0],
        [30.0, 0.0],
        [30.0, 10.0],
        [10.0, 10.0],
        [10.0, 40.0],
        [0.0, 40.0],
    ];

    /// A generator builds its outline again in the same order; another letter with as many points is no L any more.
    #[test]
    fn an_outline_made_again_keeps_its_corners_and_another_one_has_none() {
        let was = outline(&L);
        let wider = outline(&L.map(|p| [p[0] * 1.5, p[1] + 3.0]));
        let mut plain = L;
        (plain[2], plain[3]) = ([30.0, 30.0], [20.0, 38.0]);
        let gone = outline(&L[..5]);
        let left = |now: &LoopData| {
            let mut g = [group(fillet(3, 6))];
            remade(&mut g, &was, now);
            g[0].linked.clone()
        };
        assert_eq!(left(&wider), Some(fillet(3, 6)));
        assert_eq!(left(&outline(&plain)), Some(fillet(3, LOST)));
        assert_eq!(left(&gone), Some(fillet(3, 5)), "at the same place");
        assert!(reads(&group(fillet(3, 6)), |id| id == was.id));
    }

    /// Twice as wide, a corner of these steps lies where another one was: only a whole outline says which is which.
    #[test]
    fn a_result_made_again_keeps_its_corners_or_has_none() {
        let steps = [
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 10.0],
            [20.0, 10.0],
            [20.0, 20.0],
            [0.0, 20.0],
        ];
        let made = |at: &[Pt], corner| {
            let mut g = [group(fillet(corner, 6))];
            made_again(&mut g, &outline(&steps), &outline(at));
            g[0].linked.clone()
        };
        let mut wide = steps.map(|p| [2.0 * p[0], p[1]]);
        // [40, 10] is the fourth one now; listed from the second one, too
        assert_eq!(made(&wide, 2), Some(fillet(2, 6)));
        wide.rotate_left(1);
        assert_eq!(made(&wide, 2), Some(fillet(1, 6)));
        wide.rotate_right(1);
        // with one side at another angle the sides do not tell
        wide[5][0] = 3.0;
        assert_eq!(made(&wide, 2), Some(fillet(2, LOST)));
        // one corner moved, one point more
        let mut one = steps.to_vec();
        one[4] = [22.0, 23.0];
        one.insert(1, [15.0, 0.0]);
        assert_eq!(made(&one, 2), Some(fillet(3, 7)));
        assert_eq!(made(&one, 4), Some(fillet(4, LOST)));
        one[0] = [-3.0, 0.0];
        assert_eq!(made(&one, 2), Some(fillet(2, LOST)));
        // a point twice counts once, as for the fillet itself
        let (once, mut twice) = (outline(&steps), outline(&steps));
        twice.pts.splice(2..2, [0, 0]);
        for (was, now, a, b) in [(&once, &twice, 6, 7), (&twice, &once, 7, 6)] {
            let mut g = [group(fillet(5, a))];
            made_again(&mut g, was, now);
            assert_eq!(g[0].linked, Some(fillet(5, b)));
        }
    }

    /// The Linked Fillet window is open while its source changes.
    #[test]
    fn corners_held_by_a_window_keep_up_or_are_picked_again() {
        let mut d = blank_project().data;
        d.loops = vec![outline(&L)];
        d.groups = vec![group(fillet(3, 6))];
        let run = |d: &mut ProjectData, editing, f: Feature, edit: &dyn Fn(&mut ProjectData)| {
            let (mut f, mut seen) = (f, None);
            keep_up(d, editing, &mut f, &mut seen);
            edit(d);
            keep_up(d, editing, &mut f, &mut seen);
            keep_up(d, editing, &mut f, &mut seen);
            f
        };
        let turned = |d: &mut ProjectData| {
            rotate_about(&mut d.loops[0], 5.0, 5.0, 20.0);
            d.groups[0].linked = Some(fillet(2, 6));
        };
        // the saved one was followed
        let now = run(&mut d.clone(), Some(7), fillet(3, 6), &turned);
        assert_eq!(now, fillet(2, 6));
        // others than the saved ones, or not saved yet
        let now = run(&mut d.clone(), Some(7), fillet(4, 6), &turned);
        assert_eq!(now, fillet(4, LOST));
        let now = run(&mut d.clone(), None, fillet(3, 6), &turned);
        assert_eq!(now, fillet(3, LOST));
        let now = run(&mut d, None, fillet(3, 6), &|d| {
            translate(&mut d.loops[0], 4.0, 1.0)
        });
        assert_eq!(now, fillet(3, 6));
    }

    #[test]
    fn selected_nodes_stay_on_their_points() {
        let square = |at: [Pt; 4]| {
            let c = at[1..].iter().fold(Contour::new(at[0]), |c, p| c.line(*p));
            c.line(at[0]).close().expect("closes")
        };
        let at = [[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0]];
        let (was, one) = (square(at), BTreeSet::from([1]));
        let reversed = was.reversed().0;
        let same = |p: Pt| p;
        assert_eq!(nodes_after(&was, &reversed, &one, same), [3].into());
        // mirrored left to right, it runs on from the image of its first node
        let mirrored = square([[9.0, 0.0], [9.0, 9.0], [0.0, 9.0], [0.0, 0.0]]);
        let to = |p: Pt| [9.0 - p[0], p[1]];
        assert_eq!(nodes_after(&was, &mirrored, &one, to), [3].into());
        // moved itself, and gone
        let drag = was.with_nodes_moved(&one, [1.0, 2.0]).expect("moves");
        assert_eq!(nodes_after(&was, &drag, &one, same), one);
        let without = was.without_nodes(&one).expect("three corners");
        assert_eq!(nodes_after(&was, &without, &one, same), BTreeSet::new());
        assert_eq!(nodes_after(&was, &without, &[2].into(), same), [1].into());
    }
}
