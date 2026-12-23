//! Nest on drawings as people make them: holes and their operations, shapes that stick out of each other or lie on each other, open
//! outlines and live arrays. What is checked is the outcome on the stock: the distance between the shapes as drawn, and on which side
//! of its line each part is cut.
use patiocnc_core::commands::tools::commit;
use patiocnc_core::document::Document;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{GridArray, LoopData, Operation, ProjectFile};
use patiocnc_core::opkind::OpKind;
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

/// Adds a shape cut by operation `op` (0: none) to group `group`, and gives its id.
fn add(f: &mut ProjectFile, mut l: LoopData, op: i64, group: Option<i64>) -> u64 {
    let id = f.data.loops.len() as u64 + 1;
    l.id = ObjectId::from_wire(id);
    l.ug = group;
    l.ops = OperationId::from_wire(op).into_iter().collect();
    f.data.loops.push(l);
    id
}

fn rect(b: [f64; 4]) -> LoopData {
    shapes::new_rect([b[0], b[1]], [b[2], b[3]], 0.0, None)
}

/// Nests the shapes `sel`, and gives the project and the ids of the notes.
fn nested(f: ProjectFile, sel: &[u64], set: &[(&str, FieldValue)]) -> (Document, Vec<String>) {
    let mut d = Document::new(f, String::new());
    d.set_selection(sel.iter().map(|&i| ObjectId::from_wire(i)).collect());
    let mut v = Values::defaults(nest::DESCRIPTOR.fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    let p = nest::NEST.plan(&ToolContext::of(&d), &v).unwrap();
    let notes = p.note_ids().iter().map(|n| n.to_string()).collect();
    commit(&mut d, &p).unwrap();
    (d, notes)
}

fn points(d: &Document, k: usize) -> Vec<[f64; 2]> {
    shapes::points(&d.data().loops[k])
}

fn inside(p: [f64; 2], q: &[[f64; 2]]) -> bool {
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
fn distance(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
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
        .for_each(|l| l.pts.iter_mut().for_each(|v| *v += 500_000));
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
