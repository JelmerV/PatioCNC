//! Nest on drawings as people make them: holes and their operations, shapes that stick out of each other or lie on each other, open
//! outlines and live arrays. What is checked is the outcome on the stock: the distance between the shapes as drawn, and on which side
//! of its line each part is cut.
use patiocnc_core::commands::{parts, tools::commit};
use patiocnc_core::document::Document;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{GridArray, Hatch, Layer, LoopData, Operation, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::tools::{nest, ShapeTool, ToolContext};
use patiocnc_core::{expand, generate, shapes, Units};

const INSIDE: i64 = 1;
const OUTSIDE: i64 = 2;
/// The gap and the diameter of the tool.
const GAP: f64 = 6.0;
const TOOL: f64 = 3.0;

/// Stock of `w` by `h` by 6, with an Inside and an Outside profile through it.
fn stock(w: f64, h: f64) -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    (d.stock.w, d.stock.h, d.stock.t) = (w, h, 6.0);
    d.clamps.clear();
    d.loops.clear();
    d.tools.truncate(1);
    (d.tools[0].shape, d.tools[0].dia) = ("flat".into(), TOOL);
    d.ops = [(INSIDE, OpKind::Inside), (OUTSIDE, OpKind::Outside)]
        .map(|(id, kind)| {
            let mut p = shapes::default_op_params(&d.tools[0].id);
            (p.kind, p.depth, p.tabs) = (kind, 6.0, false);
            Operation {
                id: OperationId::from_wire(id).unwrap(),
                name: String::new(),
                p,
            }
        })
        .into();
    d.oid = 2;
    f
}

/// Adds a shape cut by operation `op` (0: none), and gives its id. `group` marks (in `grp`) the shapes that [`nested`] puts in a group.
fn add(f: &mut ProjectFile, mut l: LoopData, op: i64, group: Option<i64>) -> u64 {
    let id = f.data.loops.len() as u64 + 1;
    l.id = ObjectId::from_wire(id);
    l.grp = group;
    l.ops = OperationId::from_wire(op).into_iter().collect();
    f.data.loops.push(l);
    id
}

fn rect(b: [f64; 4]) -> LoopData {
    shapes::new_rect([b[0], b[1]], [b[2], b[3]], 0.0, None)
}

/// Groups the shapes that [`add`] marked, nests `sel` with the group when it has a shape of it, and gives the project and the ids of the
/// notes.
fn nested(mut f: ProjectFile, sel: &[u64], set: &[(&str, FieldValue)]) -> (Document, Vec<String>) {
    let loops = f.data.loops.iter_mut();
    let marked: Selection = loops.filter_map(|l| l.grp.take().map(|_| l.id)).collect();
    let mut d = Document::new(f, String::new());
    let mut sel: Selection = sel.iter().map(|&i| ObjectId::from_wire(i)).collect();
    if !marked.is_empty() {
        let group = parts::make_part(&mut d, &marked).unwrap().value.unwrap();
        if marked.iter().any(|id| sel.remove(id)) {
            sel.retain(|id| !marked.contains(id));
            sel.insert(group);
        }
    }
    d.set_selection(sel);
    let mut v = Values::defaults(nest::DESCRIPTOR.fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    let p = nest::NEST.plan(&ToolContext::of(&d), &v).unwrap();
    let notes = p.note_ids().iter().map(|n| n.to_string()).collect();
    commit(&mut d, &p).unwrap();
    (d, notes)
}

/// The points of the shape that was added as number `k`, as it is placed.
fn points(d: &Document, k: usize) -> Vec<[f64; 2]> {
    let id = ObjectId::from_wire(k as u64 + 1);
    let grouped = patiocnc_core::parts::placed_shapes(d.data(), |_| true);
    let mut all = d.data().loops.iter().chain(grouped.iter().map(|(_, l)| l));
    shapes::points(all.find(|l| l.id == id).unwrap())
}

pub(crate) fn inside(p: [f64; 2], q: &[[f64; 2]]) -> bool {
    let mut c = false;
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
    }
    c
}

/// The distance between two filled shapes (0 when they overlap), edges sampled every 0.25 mm.
pub(crate) fn distance(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let one_way = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        let mut least = f64::INFINITY;
        for i in 0..a.len() {
            let (p, q) = (a[i], a[(i + 1) % a.len()]);
            let n = ((q[0] - p[0]).hypot(q[1] - p[1]) / 0.25).ceil().max(1.0) as usize;
            for s in 0..n {
                let t = s as f64 / n as f64;
                let at = [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])];
                if inside(at, b) {
                    return 0.0;
                }
                for j in 0..b.len() {
                    let (c, e) = (b[j], b[(j + 1) % b.len()]);
                    let (x, y) = (e[0] - c[0], e[1] - c[1]);
                    let l2 = x * x + y * y;
                    let u = if l2 > 0.0 {
                        (((at[0] - c[0]) * x + (at[1] - c[1]) * y) / l2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    least = least.min((at[0] - c[0] - u * x).hypot(at[1] - c[1] - u * y));
                }
            }
        }
        least
    };
    one_way(a, b).min(one_way(b, a))
}

/// An operation cuts all its shapes as one drawing. A part in the hole of a plate may only go there when it is still cut outside its own
/// line: not when its operation cuts the plate and another one cuts the hole.
#[test]
fn a_part_nested_in_a_hole_is_cut_on_its_own_side() {
    for (hole_op, goes_in) in [(OUTSIDE, true), (INSIDE, false)] {
        let mut f = stock(106.0, 66.0);
        let plate = add(&mut f, rect([3.0, 3.0, 103.0, 63.0]), OUTSIDE, Some(1));
        let hole = add(&mut f, rect([20.0, 10.0, 70.0, 50.0]), hole_op, Some(1));
        let small = add(&mut f, rect([200.0, 0.0, 220.0, 20.0]), OUTSIDE, None);
        let (d, _) = nested(f, &[plate, hole, small], &[]);
        let (hole, small) = (points(&d, 1), points(&d, 2));
        let out = generate(d.data(), Units::Metric).unwrap();
        let x = |k: usize| small.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        let (x, y) = (x(0), x(1));
        // the middle of the tool stays half its width off the part on every side
        let least = out
            .moves
            .iter()
            .filter(|m| m.to[2] < 0.0)
            .map(|m| {
                let off = |at: f64, from: f64| ((at - from - 10.0).abs() - 10.0).max(0.0);
                off(m.to[0], x).hypot(off(m.to[1], y))
            })
            .fold(f64::INFINITY, f64::min);
        assert!(
            least > TOOL / 2.0 - 0.01,
            "hole {hole_op}: the tool comes to {least} mm from the part"
        );
        assert_eq!(small.iter().all(|p| inside(*p, &hole)), goes_in);
    }
}

/// The same for a part that goes into a hole of what is not selected.
#[test]
fn a_part_nested_in_the_hole_of_an_unselected_plate_is_cut_on_its_own_side() {
    for (hole_op, goes_in) in [(OUTSIDE, true), (INSIDE, false)] {
        let mut f = stock(106.0, 66.0);
        add(&mut f, rect([3.0, 3.0, 103.0, 63.0]), OUTSIDE, Some(1));
        add(&mut f, rect([20.0, 10.0, 70.0, 50.0]), hole_op, Some(1));
        let small = add(&mut f, rect([200.0, 0.0, 220.0, 20.0]), OUTSIDE, None);
        let (d, _) = nested(f, &[small], &[]);
        let hole = points(&d, 1);
        assert_eq!(points(&d, 2).iter().all(|p| inside(*p, &hole)), goes_in);
    }
}

/// A shape that sticks out of its plate, over the corner the plate begins at: the plate is still the outline, and so is what sticks out.
#[test]
fn a_pocket_over_the_edge_does_not_hide_the_plate() {
    for selected in [true, false] {
        let mut f = stock(300.0, 200.0);
        let plate = add(&mut f, rect([20.0, 20.0, 170.0, 120.0]), OUTSIDE, Some(1));
        let rebate = add(&mut f, rect([12.0, 12.0, 40.0, 130.0]), 0, Some(1));
        let mut sel = if selected {
            vec![plate, rebate]
        } else {
            vec![]
        };
        for k in 0..6 {
            let x = 400.0 + 50.0 * k as f64;
            sel.push(add(&mut f, rect([x, 0.0, x + 40.0, 40.0]), OUTSIDE, None));
        }
        let (d, _) = nested(f, &sel, &[]);
        for k in 2..8 {
            for fixed in [0, 1] {
                let gap = distance(&points(&d, k), &points(&d, fixed));
                assert!(
                    gap > GAP - 0.01,
                    "{k} is {gap} mm from {fixed}, selected {selected}"
                );
            }
        }
    }
}

/// A shape that was drawn twice is still there.
#[test]
fn a_shape_drawn_twice_is_nested_and_stays_in_the_way() {
    let twice = |f: &mut ProjectFile| {
        [0, 1].map(|_| add(f, rect([3.0, 3.0, 63.0, 63.0]), OUTSIDE, Some(1)))
    };
    let mut f = stock(150.0, 80.0);
    twice(&mut f);
    let small = add(&mut f, rect([200.0, 0.0, 240.0, 40.0]), OUTSIDE, None);
    let (d, _) = nested(f, &[small], &[]);
    let gap = distance(&points(&d, 0), &points(&d, 2));
    assert!(gap > GAP - 0.01, "{gap} mm from what is not selected");
    let mut f = stock(150.0, 80.0);
    let mut sel = twice(&mut f).to_vec();
    f.data
        .loops
        .iter_mut()
        .for_each(|l| l.pts.moving().iter_mut().for_each(|v| *v += 500_000));
    sel.push(add(&mut f, rect([200.0, 0.0, 240.0, 40.0]), OUTSIDE, None));
    let (d, notes) = nested(f, &sel, &[]);
    assert!(notes.is_empty(), "both fit: {notes:?}");
    assert!(distance(&points(&d, 0), &points(&d, 2)) > GAP - 0.01);
}

/// Outlines that are not closed, as many drawings from elsewhere have them, too long for the stock unless they turn by 45 degrees.
#[test]
fn open_outlines_keep_the_gap_when_they_turn() {
    let mut worst = f64::INFINITY;
    for step in [nest::STEP_45, nest::STEP_15] {
        // the corner of its box that the outline leaves empty
        for empty in 0..4 {
            let mut f = stock(130.0, 130.0);
            let mut sel = vec![];
            for k in 0..2 {
                let x = 300.0 + 200.0 * k as f64;
                let mut l = vec![[x, 0.0], [x + 132.0, 0.0], [x + 132.0, 24.0], [x, 24.0]];
                l.remove(empty);
                l.push([l[0][0], l[0][1] + 0.5]);
                let l = shapes::new_poly(&l, false, None).unwrap();
                sel.push(add(&mut f, l, 0, None));
            }
            for k in 0..8 {
                let x = 800.0 + 50.0 * k as f64;
                sel.push(add(&mut f, rect([x, 0.0, x + 20.0, 20.0]), 0, None));
            }
            let (d, notes) = nested(f, &sel, &[(nest::STEP, FieldValue::Choice(step))]);
            let on: Vec<_> = (0..sel.len())
                .map(|k| points(&d, k))
                .filter(|p| p.iter().all(|q| q[0] < 140.0))
                .collect();
            assert!(on.len() >= 6, "{} on the stock, {notes:?}", on.len());
            for (i, a) in on.iter().enumerate() {
                assert!(
                    a.iter().flatten().all(|v| (2.98..=127.02).contains(v)),
                    "in the margin: {a:?}"
                );
                for b in &on[..i] {
                    worst = worst.min(distance(a, b));
                }
            }
        }
    }
    assert!(worst > GAP - 0.02, "{worst} mm between two parts");
}

/// The copies of a live array go where the array puts them: Nest says so.
#[test]
fn nesting_a_live_array_says_that_the_copies_are_not_kept_clear() {
    for (cols, says) in [(3, true), (1, false)] {
        let mut f = stock(300.0, 200.0);
        let a = add(&mut f, rect([100.0, 100.0, 120.0, 120.0]), OUTSIDE, None);
        let b = add(&mut f, rect([200.0, 100.0, 230.0, 130.0]), OUTSIDE, None);
        f.data.arrays.push(GridArray {
            id: 1,
            cols,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            ..GridArray::default()
        });
        f.data.loops[0].arr = Some(1);
        assert_eq!(
            expand::for_cutting(&f.data).data.loops.len(),
            cols as usize + 1
        );
        let (_, notes) = nested(f, &[a, b], &[]);
        assert_eq!(notes.iter().any(|n| n == nest::COPIES), says, "{notes:?}");
    }
}

/// A plate of 100 by 60 with a hole of 50 by 40 and a part of 20 by 20 that only has room in the hole, all cut by the Outside profile,
/// changed by `edit`: whether the part goes into the hole, and the notes. A shape that `edit` adds to group 1 belongs to the plate.
fn goes_into_the_hole(edit: impl FnOnce(&mut ProjectFile)) -> (bool, Vec<String>) {
    let mut f = stock(106.0, 66.0);
    add(&mut f, rect([3.0, 3.0, 103.0, 63.0]), OUTSIDE, Some(1));
    add(&mut f, rect([20.0, 10.0, 70.0, 50.0]), OUTSIDE, Some(1));
    let small = add(&mut f, rect([200.0, 0.0, 220.0, 20.0]), OUTSIDE, None);
    edit(&mut f);
    let sel: Vec<u64> = std::iter::once(small)
        .chain(
            (4..=f.data.loops.len() as u64).filter(|&k| f.data.loops[k as usize - 1].grp.is_none()),
        )
        .collect();
    let (d, notes) = nested(f, &sel, &[]);
    let hole = points(&d, 1);
    (points(&d, 2).iter().all(|p| inside(*p, &hole)), notes)
}

/// Adds operation `id`, a copy of the Outside profile that `edit` changes.
fn operation(f: &mut ProjectFile, id: i64, edit: impl FnOnce(&mut Operation)) {
    let mut o = f.data.ops[1].clone();
    o.id = OperationId::from_wire(id).unwrap();
    edit(&mut o);
    f.data.ops.push(o);
    f.data.oid = id;
}

fn cut_with(l: &mut LoopData, op: i64) {
    l.ops.extend(OperationId::from_wire(op));
}

/// What else is cut in a hole, or drawn in it, keeps parts out of it.
#[test]
fn a_hole_that_is_not_free_takes_no_part() {
    assert!(goes_into_the_hole(|_| {}).0);
    // a pocket in the hole, a pocket in the plate round it, a hole that is bored away
    for (kind, shape) in [(OpKind::Pocket, 1), (OpKind::Pocket, 0), (OpKind::Bore, 1)] {
        let (goes, _) = goes_into_the_hole(|f| {
            operation(f, 3, |o| (o.p.kind, o.p.depth) = (kind, 2.0));
            cut_with(&mut f.data.loops[shape], 3);
        });
        assert!(!goes, "{kind:?} on shape {shape}");
    }
    // a pocket in the plate that goes round the hole is no trouble
    let (goes, _) = goes_into_the_hole(|f| {
        operation(f, 3, |o| (o.p.kind, o.p.depth) = (OpKind::Pocket, 2.0));
        cut_with(&mut f.data.loops[0], 3);
        cut_with(&mut f.data.loops[1], 3);
    });
    assert!(goes);
    // a pen that fills the plate draws over the part as well; one that draws the outline does not
    for fill in [true, false] {
        let (goes, _) = goes_into_the_hole(|f| {
            operation(f, 3, |o| {
                (o.p.kind, o.p.depth) = (OpKind::Draw, 0.0);
                o.p.hatch = fill.then_some(Hatch {
                    angle: 45.0,
                    gap: Some(1.0),
                    cross: false,
                    outline: true,
                });
            });
            cut_with(&mut f.data.loops[0], 3);
        });
        assert_eq!(goes, !fill);
    }
    // an air cut cuts nothing out
    assert!(!goes_into_the_hole(|f| f.data.ops[1].p.air = true).0);
    // a line across the hole, open or there and back, is cut there; one that goes round the hole is not in it
    let line = |ps: &[[f64; 2]], closed| shapes::new_poly(ps, closed, None).unwrap();
    let flat = line(&[[21.0, 30.0], [69.0, 30.0], [40.0, 30.0]], true);
    let open = line(&[[10.0, 30.0], [80.0, 30.0]], false);
    let round = [[75.0, 5.0], [10.0, 5.0], [10.0, 55.0], [75.0, 55.0]];
    for (l, free) in [(flat, false), (open, false), (line(&round, false), true)] {
        let (goes, _) = goes_into_the_hole(|f| {
            add(f, l, 0, Some(1));
        });
        assert_eq!(goes, free);
    }
}

/// The operations count that really cut the hole and the parts: those by layer too, and a hole drawn twice as often as it is cut.
#[test]
fn a_hole_counts_as_it_is_cut() {
    // all by layer, and then the hole with its own Inside profile: the part would be cut on its inside
    for (hole_op, goes_in) in [(None, true), (Some(INSIDE), false)] {
        let (goes, notes) = goes_into_the_hole(|f| {
            f.data.ops[1].p.layers = vec![patiocnc_core::ids::LayerId::FIRST];
            if hole_op.is_some() {
                let id = patiocnc_core::ids::LayerId::from_wire(2);
                f.data.layers.push(Layer {
                    id,
                    name: "Holes".into(),
                    color: "#4aa3ff".into(),
                    hidden: false,
                    locked: false,
                });
                f.data.loops[1].lay = Some(id);
            }
            f.data.loops.iter_mut().for_each(|l| l.ops.clear());
            f.data.loops[1].ops = hole_op
                .and_then(OperationId::from_wire)
                .into_iter()
                .collect();
        });
        assert_eq!(goes, goes_in, "{hole_op:?}");
        let says = notes.iter().any(|n| n == nest::HOLES_NOT_USED);
        assert_eq!(says, !goes_in, "{notes:?}");
    }
    // equal points are cut once; from another corner the two cancel out, and the tool runs through the hole
    for (from, goes_in) in [(0, true), (1, false)] {
        let (goes, _) = goes_into_the_hole(|f| {
            let mut again = f.data.loops[1].clone();
            again.pts.start_at(from);
            add(f, again, OUTSIDE, Some(1));
        });
        assert_eq!(goes, goes_in, "from corner {from}");
    }
}

/// Once a hole is cut out without tabs, what lies in it is loose: a part in it has to be cut before that.
#[test]
fn a_part_is_not_cut_from_a_piece_that_has_come_loose() {
    for (first, tabs, goes_in) in [
        (true, false, false),
        (true, true, true),
        (false, false, true),
    ] {
        let (goes, notes) = goes_into_the_hole(|f| {
            operation(f, 3, |_| {});
            f.data.loops[2].ops = OperationId::from_wire(3).into_iter().collect();
            f.data.ops[1].p.tabs = tabs;
            if !first {
                f.data.ops.swap(1, 2);
            }
        });
        assert_eq!(goes, goes_in, "hole first {first}, tabs {tabs}");
        let says = notes.iter().any(|n| n == nest::HOLES_NOT_USED);
        assert_eq!(says, !goes_in, "{notes:?}");
    }
}

/// A part that is too large for the hole anyway does not close it for the others.
#[test]
fn a_large_part_does_not_close_the_hole_for_a_small_one() {
    let (goes, notes) = goes_into_the_hole(|f| {
        f.data.stock.w = 260.0;
        operation(f, 3, |_| {});
        add(f, rect([300.0, 0.0, 440.0, 60.0]), 3, None);
        // the hole by the first operation comes loose before the large part is cut
        f.data.ops[1].p.tabs = false;
    });
    assert!(goes, "{notes:?}");
}

/// Outlines that cross themselves keep the gap with all of their pieces, also those that go round the other way.
#[test]
fn outlines_that_cross_themselves_keep_the_gap() {
    // two equal lobes (their signed areas cancel out), and a large and a small one
    for right in [30.0, 80.0] {
        let bow = |x: f64| {
            let ps = [
                [x, 0.0],
                [x + 30.0 + right, 40.0],
                [x + 30.0 + right, 0.0],
                [x, 40.0],
            ];
            shapes::new_poly(&ps, true, None).unwrap()
        };
        let mut f = stock(260.0, 130.0);
        let mut sel: Vec<u64> = (0..3)
            .map(|k| add(&mut f, bow(300.0 + 200.0 * k as f64), 0, None))
            .collect();
        for k in 0..10 {
            let x = 1000.0 + 50.0 * k as f64;
            sel.push(add(&mut f, rect([x, 0.0, x + 20.0, 20.0]), 0, None));
        }
        let (d, notes) = nested(f, &sel, &[]);
        let on: Vec<_> = (0..sel.len())
            .map(|k| points(&d, k))
            .filter(|p| p.iter().all(|q| q[0] < 260.0))
            .collect();
        assert!(on.len() >= 8, "{} on the stock, {notes:?}", on.len());
        for (i, a) in on.iter().enumerate() {
            for b in &on[..i] {
                let gap = distance(a, b);
                assert!(gap > GAP - 0.02, "{gap} mm between two parts, lobe {right}");
            }
        }
    }
}
