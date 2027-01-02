//! Fillet, Chamfer and Dogbone on polylines that say a point again, mostly their first at the end, as a drawing of another program or an older project
//! can (curves everywhere AC3b): all is as on the same outline without.
use crate::corners_crossing_itself::{corner, far, DERIVED};
use patiocnc_core::commands::{self, linked, modify, parts::make_part, scripted};
use patiocnc_core::curve::Pt;
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place, Points, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, new_poly, places};
use patiocnc_core::tools::corners;

type Step = (&'static str, f64, bool);

/// What is done with the outline.
#[derive(Clone, Copy, Debug)]
enum Edit {
    /// These settings of Corners, one after the other.
    Corners(&'static [Step]),
    /// A Linked Fillet of all corners or of the first two, changed after that, and the outline moved.
    Linked(bool),
}

/// Of each shape whether it is closed, how many nodes it has, its box, its start and its tabs.
type Shape = (bool, usize, [f64; 4], Option<Pt>, Vec<Pt>);

/// The polyline through `pts`, those that say a point again too, which a drawing tool leaves out.
fn polyline(pts: &[Pt], closed: bool) -> LoopData {
    let mut l = new_poly(pts, closed, None).expect("an outline");
    let all = pts.iter().flatten().map(|v| (v * 1000.0).round() as i64);
    l.pts = Points::new(all.collect());
    l
}

fn shape_of(doc: &Document, id: ObjectId) -> &LoopData {
    let l = doc.data().loops.iter().find(|l| l.id == id);
    l.expect("there")
}

/// Puts a tab of either operation at each of `tabs`, by edge and share, on shape `id`, and the start at one of them.
fn mark(doc: &mut Document, id: ObjectId, tabs: &[(usize, f64)], start: usize) {
    scripted::run(doc, None, |d| {
        let ops: Vec<_> = d.ops.iter().map(|o| o.id).collect();
        for l in &mut d.loops {
            l.ops = if l.id == id { ops.clone() } else { vec![] };
        }
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        let at = |t: &(usize, f64)| Place::new(l.numbers().at(t.0), t.1);
        let all: Vec<Place> = tabs.iter().map(at).collect();
        l.start = l.closed().then(|| all[start]);
        for o in &mut d.ops {
            o.p.tabs = true;
            let tabs = all.iter().map(|place| TabPt {
                s: id,
                place: *place,
            });
            o.p.tab_pts = Some(tabs.collect());
        }
    })
    .expect("marked");
    doc.take_follow_note();
}

fn nodes_of(l: &LoopData) -> usize {
    let curve = l.lifted().expect("a curve");
    curve.native().expect("a curve").contour().node_count()
}

fn seen(doc: &Document) -> Vec<Shape> {
    let x = patiocnc_core::expand::cutting(doc.data());
    let one = |l: &LoopData| {
        let own = (x.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten())).filter(|t| t.s == l.id);
        let tabs = own.map(|t| places::point_at(l, &t.place).expect("on it").0);
        // (as a curve, for a shape that had no such corner and stayed)
        let count = nodes_of(l);
        let bounds = shapes::bbox(l).expect("a box");
        let start = places::start_point(l);
        (l.closed(), count, bounds, start, tabs.collect())
    };
    x.loops.iter().map(one).collect()
}

/// What `edit` makes of `l` with these tabs, with `beside` next to it or over it, and what was said.
fn after(
    l: &LoopData,
    (tabs, start): (&[(usize, f64)], usize),
    beside: Option<&LoopData>,
    edit: Edit,
    grouped: bool,
) -> (Vec<Shape>, Vec<String>) {
    let mut file = shapes::blank_project();
    (file.data.stock.w, file.data.stock.h) = (400.0, 300.0);
    file.data.loops.clear();
    file.data.ops.clear();
    let mut doc = Document::new(file, String::new());
    let all = std::iter::once(l).chain(beside).cloned().collect();
    let ids = commands::add_shapes(&mut doc, None, all)
        .expect("added")
        .value;
    let (id, both) = (ids[0], ids.iter().copied().collect());
    for kind in [OpKind::Online, OpKind::Outside] {
        commands::add_operation(&mut doc, &both, kind).expect("an operation");
    }
    mark(&mut doc, id, tabs, start);
    let mut sel = both;
    if grouped {
        let made = make_part(&mut doc, &sel).expect("a group").value;
        sel = made.into_iter().collect();
        modify::mirror(&mut doc, &sel, true).expect("mirrored");
        modify::rotate(&mut doc, &sel, [30.0, 20.0], 33.0).expect("turned");
    }
    doc.take_follow_note();
    let mut said = vec![];
    match edit {
        Edit::Corners(steps) => {
            for (how, size, around) in steps {
                doc.set_selection(sel.clone());
                if !corner(&mut doc, how, *size, *around) {
                    return (vec![], vec![format!("no {how} {size}")]);
                }
                said.extend(doc.take_follow_note());
                sel = doc.selection().clone();
            }
        }
        Edit::Linked(picked) => {
            // (the corners Edit points shows first, of which one is the point that is said again)
            let nodes = l.numbers_of_nodes(&[0, 1].into());
            let feature = |radius_mm| Feature::Fillet {
                source: id,
                radius_mm,
                corners: picked.then(|| nodes.clone()),
            };
            let made = linked::put(&mut doc, None, feature(4.0), None).expect("put");
            let made = match made.value {
                Ok(made) => made,
                Err(e) => return (vec![], vec![format!("{e:?}")]),
            };
            let made = *made.first().expect("an outline");
            let result = shape_of(&doc, made);
            let (count, group) = (
                result.native().expect("a curve").contour().node_count(),
                result.grp,
            );
            let tabs: Vec<_> = (0..count).flat_map(|k| [(k, 0.3), (k, 0.7)]).collect();
            mark(&mut doc, made, &tabs, 3);
            for radius in [7.0, 2.0] {
                linked::put(&mut doc, group, feature(radius), None).expect("put");
                said.extend(doc.take_follow_note());
            }
            commands::translate_selection(&mut doc, &[id].into(), 3.0, 4.0).expect("moved");
            said.extend(doc.take_follow_note());
        }
    }
    (seen(&doc), said)
}

fn alike(a: &[Shape], b: &[Shape]) -> bool {
    let near = |a: &[Pt], b: &[Pt]| {
        a.len() == b.len() && a.iter().zip(b).all(|(p, q)| far(*p, *q) < DERIVED)
    };
    let boxes = |a: &[f64; 4], b: &[f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.005);
    let shape = |(a, b): (&Shape, &Shape)| {
        (a.0, a.1) == (b.0, b.1)
            && boxes(&a.2, &b.2)
            && near(a.3.as_slice(), b.3.as_slice())
            && near(&a.4, &b.4)
    };
    a.len() == b.len() && a.iter().zip(b).all(shape)
}

/// Whether the tabs and the start of `b` are where those of `a` are, but for the last tab of either operation and a start that is there
/// (`corner`): these are at the corner that `b` has as two a step of the grid apart, which the tools cut less or not at all.
fn sides_alike(a: &[Shape], b: &[Shape], corner: bool) -> bool {
    let near = |p: Pt, q: Pt, last: bool| far(p, q) < if last { 4.0 } else { DERIVED };
    let tabs = |a: &[Pt], b: &[Pt]| {
        let last = |k: usize| (k + 1).is_multiple_of((a.len() / 2).max(1));
        let all = a.iter().zip(b).enumerate();
        a.len() == b.len() && { all }.all(|(k, (p, q))| near(*p, *q, last(k)))
    };
    let start = |a: Option<Pt>, b: Option<Pt>| match (a, b) {
        (Some(p), Some(q)) => near(p, q, corner),
        _ => a == b,
    };
    let shape = |(a, b): (&Shape, &Shape)| a.0 == b.0 && start(a.3, b.3) && tabs(&a.4, &b.4);
    a.len() == b.len() && a.iter().zip(b).all(shape)
}

/// How an outline says its points again.
struct Again {
    /// How many times it says the point `k`, one after the other, for the first of them on; the others once.
    times: &'static [usize],
    /// How many times it ends with one more that is `off` (mm) beside the first.
    behind: usize,
    off: f64,
    closed: bool,
}

/// Each edit of the outline through `pts` that says them `again`, against the same of the one that does not.
fn as_without(pts: &[Pt], again: &Again, out: &mut Vec<String>) {
    const R: Step = (corners::FILLET, 4.0, false);
    const EDITS: [Edit; 7] = [
        Edit::Corners(&[R]),
        Edit::Corners(&[(corners::CHAMFER, 4.0, false)]),
        Edit::Corners(&[
            R,
            (corners::FILLET, 7.0, false),
            (corners::FILLET, 2.0, false),
        ]),
        Edit::Corners(&[(corners::DOGBONE, 6.0, false)]),
        Edit::Corners(&[(corners::DOGBONE, 6.0, true)]),
        Edit::Linked(false),
        Edit::Linked(true),
    ];
    let Again {
        behind,
        off,
        closed,
        ..
    } = *again;
    let n = pts.len();
    let times = |k: usize| again.times.get(k).copied().unwrap_or(1);
    // (the side after a point is that after the last time it is said)
    let side = |k: usize| (0..=k).map(times).sum::<usize>() - 1;
    let more = pts.iter().enumerate().flat_map(|(k, p)| vec![*p; times(k)]);
    let more: Vec<Pt> = more
        .chain(vec![[pts[0][0] + off, pts[0][1]]; behind])
        .collect();
    let (all, sides) = (more.len(), if closed { n } else { n - 1 });
    let (plain, more) = (polyline(pts, closed), polyline(&more, closed));
    // (in the other way round it has the reliefs of the area, which make one outline of the two)
    let over = polyline(
        &[[-20.0, 40.0], [10.0, 40.0], [10.0, 60.0], [-20.0, 60.0]],
        true,
    );
    let two = |k: usize, edge: usize| [(k, (edge, 0.3)), (k, (edge, 0.7))];
    let (own, there): (Vec<_>, Vec<_>) = ((0..sides).flat_map(|k| two(k, k)).map(|t| t.1))
        .zip((0..sides).flat_map(|k| two(k, side(k))).map(|t| t.1))
        .unzip();
    // a tab and the start on each side without length, and where that is on the outline without it
    let edges = if closed { all } else { all - 1 };
    let spots = (0..edges).filter(|e| !(0..sides).any(|k| side(k) == *e));
    let node = |e: usize| (0..n).find(|k| e <= side(*k)).unwrap_or(0);
    let spots = spots
        .map(|e| ((e, 0.5), node(e)))
        .chain([((side(0), 0.0), 0)]);
    let spots = spots.map(|(spot, k)| {
        let plain = if k < sides { (k, 0.0) } else { (k - 1, 1.0) };
        (spot, plain)
    });
    let spots: Vec<_> = spots.collect();
    for (spot, plain_spot) in spots {
        let tabs: Vec<_> = own.iter().copied().chain([plain_spot]).collect();
        let there: Vec<_> = there.iter().copied().chain([spot]).collect();
        for edit in EDITS {
            if n == TONGUE.len() && matches!(edit, Edit::Linked(false)) {
                // (a linked radius has to fit everywhere)
                continue;
            }
            if off > 0.0 && n != TONGUE.len() && matches!(edit, Edit::Linked(_)) {
                // (so it is refused between two corners as near as that)
                let made = after(&more, (&there, 1), None, edit, false);
                assert!(made.0.is_empty() && made.1.len() == 1, "{made:?}");
                continue;
            }
            let dogbone = matches!(edit, Edit::Corners([(corners::DOGBONE, ..)]));
            if dogbone && !closed {
                continue;
            }
            for beside in [None, Some(&over)]
                .into_iter()
                .filter(|b| b.is_none() || dogbone)
            {
                for grouped in [false, true] {
                    if grouped && matches!(edit, Edit::Linked(_)) {
                        continue;
                    }
                    for start in [2 * sides - 1, 2 * sides, 1] {
                        let a = after(&plain, (&tabs, start), beside, edit, grouped);
                        let b = after(&more, (&there, start), beside, edit, grouped);
                        let same = if off == 0.0 {
                            alike(&a.0, &b.0) && a.1 == b.1
                        } else {
                            // (what is said to have gone really has)
                            let went = |said: &[String]| -> Vec<String> {
                                let all = said.iter().filter(|s| s.contains("went"));
                                all.cloned().collect()
                            };
                            sides_alike(&a.0, &b.0, start == 2 * sides) && went(&a.1) == went(&b.1)
                        };
                        if !same {
                            out.push(format!(
                                "{n} points, {times:?} times, {behind} behind, {off} off, closed {closed}, a tab on {spot:?}, {edit:?}, over {}, group {grouped}, start {start}:\n  {a:.3?}\n  {b:.3?}",
                                beside.is_some(),
                                times = again.times,
                            ));
                        }
                    }
                }
            }
        }
    }
}

const RECTANGLE: [Pt; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 80.0], [0.0, 80.0]];
/// With a tongue so narrow that its two reliefs meet, which only the area can make.
const TONGUE: [Pt; 8] = [
    [0.0, 80.0],
    [0.0, 0.0],
    [60.0, 0.0],
    [60.0, 30.0],
    [90.0, 30.0],
    [90.0, 34.0],
    [60.0, 34.0],
    [60.0, 80.0],
];

fn no_faults(all: &[(&'static [usize], usize, f64, bool)]) {
    let mut out = vec![];
    for (times, behind, off, closed) in all {
        let again = Again {
            times,
            behind: *behind,
            off: *off,
            closed: *closed,
        };
        as_without(&RECTANGLE, &again, &mut out);
        as_without(&TONGUE, &again, &mut out);
        as_without(&[[70.0, 75.0], [110.0, 0.0], [0.0, 10.0]], &again, &mut out);
    }
    assert!(out.is_empty(), "{} faults:\n{}", out.len(), out.join("\n"));
}

#[test]
fn a_first_point_said_again_at_the_end_changes_nothing() {
    no_faults(&[
        (&[], 1, 0.0, true),
        (&[], 2, 0.0, true),
        (&[], 3, 0.0, true),
    ]);
}

#[test]
fn nor_does_one_at_the_start() {
    no_faults(&[(&[2], 0, 0.0, true), (&[3], 1, 0.0, true)]);
}

#[test]
fn nor_does_any_other_point() {
    no_faults(&[
        (&[1, 2], 0, 0.0, true),
        (&[1, 1, 3], 1, 0.0, true),
        (&[2, 2, 2], 0, 0.0, true),
        (&[2], 0, 0.0, false),
        (&[1, 3], 0, 0.0, false),
        (&[2, 1, 2], 0, 0.0, false),
    ]);
}

/// One step of the grid beside the first point it is a point of its own, and the side after it is as short as that. That corner has no
/// room for the cut, as it always was, but nothing on the other sides is different.
#[test]
fn a_last_point_beside_it_changes_no_other_side() {
    no_faults(&[(&[], 1, 0.001, true), (&[], 2, 0.001, true)]);
}
