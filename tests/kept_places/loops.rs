//! Outlines that cross themselves, with tabs on every part of them: a place on one is not known by where it lies alone. And those that say
//! a point again.
use super::drawing;
use super::seen::{far, P};
use super::Stage;
use patiocnc_core::commands::{self, modify, scripted};
use patiocnc_core::curve::Contour;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, PartDef, Place, Points, TabPt};
use patiocnc_core::selection::Selection;

/// Adds one cubic with a loop in it or two that cross as a figure of eight, closed or not, as a curve or as a polyline, loose or in a
/// group that was turned and mirrored. It has tabs on the loop and on the legs, and a start when it is closed.
pub fn crossing_itself(s: &mut Stage) -> Option<ObjectId> {
    let ops = s.r.of(&s.doc.data().loops)?.ops.clone();
    let at = [s.r.from(-200.0, 400.0), s.r.from(-200.0, 400.0)];
    let (w, h) = (s.r.from(30.0, 200.0), s.r.from(30.0, 200.0));
    let to = |x: f64, y: f64| [at[0] + x * w, at[1] + y * h];
    let closed = s.r.chance(2);
    let from = Contour::new(to(0.0, 0.0));
    let c = if s.r.chance(3) {
        // (two that cross near the middle; open, the second one ends beside the start)
        let (a, b) = (s.r.from(0.5, 1.2), s.r.from(0.5, 1.2));
        let end = if closed { to(0.0, 0.0) } else { to(0.0, 0.3) };
        from.cubic(to(0.25, a), to(0.75, -b), to(1.0, 0.0))
            .cubic(to(0.75, b), to(0.25, -a), end)
    } else {
        let (a, b) = (s.r.from(1.15, 2.0), s.r.from(-1.0, -0.15));
        let c = from.cubic(
            to(a, s.r.from(0.7, 1.2)),
            to(b, s.r.from(0.7, 1.2)),
            to(1.0, 0.0),
        );
        match closed {
            true => c.line(to(0.0, 0.0)),
            false => c,
        }
    };
    let c = if closed { c.close().ok()? } else { c };
    let mut new = LoopData::default();
    new.set_native(c, None).ok()?;
    if s.r.chance(4) {
        new.drop_native();
    }
    new.ops = ops;
    add(s, new, at)
}

/// Adds a closed polyline that says its first point one to three times more at its end, or once more at its start, with tabs and a
/// start, loose or in such a group.
pub fn closing_twice(s: &mut Stage) -> Option<ObjectId> {
    let ops = s.r.of(&s.doc.data().loops)?.ops.clone();
    let at = [s.r.from(-200.0, 400.0), s.r.from(-200.0, 400.0)];
    let (n, turn) = (3 + s.r.below(5), s.r.from(0.0, 360.0));
    let way = if s.r.chance(2) { 1.0 } else { -1.0 };
    let corner = |k: usize| {
        let a = (turn + way * 360.0 * k as f64 / n as f64).to_radians();
        let far = s.r.from(30.0, 120.0);
        [at[0] + far * a.cos(), at[1] + far * a.sin()]
    };
    let mut pts: Vec<P> = (0..n).map(corner).collect();
    let mut new = patiocnc_core::shapes::new_poly(&pts, true, None)?;
    pts.extend(vec![pts[0]; 1 + s.r.below(3)]);
    if s.r.chance(3) {
        pts.insert(0, pts[0]);
    }
    // (drawing one leaves them out; a file can have them)
    let all = pts.iter().flatten().map(|v| (v * 1000.0).round() as i64);
    new.pts = Points::new(all.collect());
    new.ops = ops;
    add(s, new, at)
}

/// Adds `new` with tabs and a start, loose or in a group that is mirrored and turned about `at`.
fn add(s: &mut Stage, new: LoopData, at: P) -> Option<ObjectId> {
    let id = commands::add_shapes(&mut s.doc, None, vec![new])
        .ok()?
        .value[0];
    tabs(s, id);
    if s.r.chance(3) {
        let one = [id].into_iter().collect();
        let made = commands::parts::make_part(&mut s.doc, &one).ok()?.value;
        let made = made.into_iter().collect();
        modify::mirror(&mut s.doc, &made, true).ok()?;
        let by = s.r.from(0.0, 360.0);
        modify::rotate(&mut s.doc, &made, at, by).ok()?;
    }
    Some(id)
}

/// Puts three to six tabs of each operation that has them, and a start, all along shape `id`, none within 1 mm of another.
fn tabs(s: &mut Stage, id: ObjectId) {
    let holding = drawing::holding(s.doc.data());
    let Some(l) = s.doc.data().loops.iter().find(|l| l.id == id).cloned() else {
        return;
    };
    let edges = drawing::nodes(s.doc.data(), id).len() - usize::from(!l.closed());
    let mut there: Vec<(Place, P)> = vec![];
    for _ in 0..3 + s.r.below(4) {
        let place = Place::new(l.numbers().at(s.r.below(edges)), s.r.from(0.02, 0.98));
        let p = patiocnc_core::shapes::places::point_at(&l, &place);
        let p = p.expect("on the outline").0;
        if there.iter().all(|x| far(x.1, p) > 1.0) {
            there.push((place, p));
        }
    }
    let start = s.r.of(&there).map(|x| x.0).filter(|_| l.closed());
    scripted::run(&mut s.doc, None, |d| {
        for o in d.ops.iter_mut().filter(|o| holding.contains(&o.id)) {
            if l.uses_operation(o.id) {
                let tabs = there.iter().map(|x| TabPt { s: id, place: x.0 });
                o.p.tab_pts.get_or_insert_default().extend(tabs);
            }
        }
        if let Some(l) = d.loops.iter_mut().find(|l| l.id == id) {
            l.start = start;
        }
    })
    .expect("tabs");
}

/// What is selected for shape `id`: itself, or the group it is in.
pub fn holder(s: &Stage, id: ObjectId) -> Selection {
    let d = s.doc.data();
    let within = |p: &&PartDef| p.loops.iter().any(|l| l.id == id);
    let part = d.parts.iter().find(within).map(|p| p.id);
    let group = part.and_then(|part| d.instances.iter().find(|i| i.part == part));
    [group.map_or(id, |i| i.id)].into()
}
