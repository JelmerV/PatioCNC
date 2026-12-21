//! Native curves CV4a, the design tool closeout: every design tool and edit that touches shape geometry, run on curved
//! (native) shapes through the commands the app uses. Each one keeps the curve (exactly, or within a stated bound), or
//! makes a polyline and names it afterwards with Undo as the way back (CVD4 as amended on 19 December 2026), with the
//! polyline's accuracy measured, or refuses with a reason. The table is in docs/devlog/sprint-native-curves/cv4a.md.
use patiocnc_core::commands::{self, curves, tools::commit};
use patiocnc_core::curve::{Affine, Contour, Seg, QUANT_ERR_MM};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::{self, CURVE_EDIT_TOL_MM};
use patiocnc_core::tools::{self, PlanEdit, ShapeTool, ToolContext, Unavailable};

type P = [f64; 2];

/// What a curved shape's derived points may be off its curve: the lowering at the source share and the µm grid.
const DERIVED: f64 = 0.005 + QUANT_ERR_MM;

fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("a slot")
}

/// An open path of a line, a quarter arc and a cubic, ending at (90, 80) heading up and right.
fn path() -> Contour {
    Contour::new([0.0, 60.0])
        .line([30.0, 60.0])
        .arc([50.0, 80.0], (std::f64::consts::PI / 8.0).tan())
        .cubic([60.0, 95.0], [80.0, 65.0], [90.0, 80.0])
}

fn triangle() -> Contour {
    Contour::new([300.0, 0.0])
        .line([340.0, 0.0])
        .line([320.0, 30.0])
        .line([300.0, 0.0])
        .close()
        .expect("a triangle")
}

/// A document holding `contours` as curved shapes, their ids in order, nothing selected and no note pending.
fn doc_with(contours: Vec<Contour>) -> (Document, Vec<ObjectId>) {
    let mut d = Document::new(shapes::blank_project(), String::new());
    let ids = contours
        .into_iter()
        .map(|c| curves::add_contour(&mut d, c).expect("adds").value)
        .collect();
    d.set_selection(Selection::new());
    assert!(d.take_follow_note().is_none());
    (d, ids)
}

fn shape(d: &Document, id: ObjectId) -> &LoopData {
    d.data().loops.iter().find(|l| l.id == id).expect("there")
}

fn contour(d: &Document, id: ObjectId) -> Contour {
    shape(d, id).native().expect("a curve").contour().clone()
}

fn sel(ids: &[ObjectId]) -> Selection {
    ids.iter().copied().collect()
}

fn pts(l: &LoopData) -> Vec<P> {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect()
}

/// The largest |f| over a shape's points and the middles of its edges.
fn worst(l: &LoopData, f: impl Fn(P) -> f64) -> f64 {
    let p = pts(l);
    let n = p.len();
    let edges = if l.closed() { n } else { n - 1 };
    (0..edges)
        .flat_map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            [a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]]
        })
        .chain(p.last().copied())
        .map(|q| f(q).abs())
        .fold(0.0, f64::max)
}

/// Distance from `q` to a contour, sampled at 4096 points a segment (well within a micrometre here).
fn to_contour(c: &Contour, q: P) -> f64 {
    let mut best = f64::INFINITY;
    let mut last = c.start;
    for i in 0..c.segs.len() {
        for k in 1..=4096 {
            let p = c.eval(i, k as f64 / 4096.0).expect("on the curve");
            best = best.min(seg_dist(last, p, q));
            last = p;
        }
    }
    best
}

fn seg_dist(a: P, b: P, q: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (q[0] - a[0] - dx * t).hypot(q[1] - a[1] - dy * t)
}

/// The nodes of `a` are those of `b` (in some order, within 1e-9 mm) and both have the same segment kinds.
fn same_nodes(a: &Contour, b: &Contour) -> bool {
    let kinds = |c: &Contour| {
        let mut k: Vec<u8> = c
            .segs
            .iter()
            .map(|s| match s {
                Seg::Line { .. } => 0,
                Seg::Arc { .. } => 1,
                Seg::Cubic { .. } => 2,
            })
            .collect();
        k.sort();
        k
    };
    let nodes = |c: &Contour| {
        (0..c.node_count())
            .filter_map(|n| c.node(n))
            .collect::<Vec<P>>()
    };
    let (na, nb) = (nodes(a), nodes(b));
    kinds(a) == kinds(b)
        && na.len() == nb.len()
        && na.iter().all(|p| {
            nb.iter()
                .any(|q| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9)
        })
}

fn moved(c: &Contour, m: &Affine) -> Contour {
    c.transformed(m, 1e-6).expect("maps").0.contour
}

fn note(d: &mut Document) -> String {
    d.take_follow_note().unwrap_or_default()
}

/// Move, rotate, mirror, mirror copy, duplicate, align, uniform and non-uniform resize, arrays and Parts keep a curve:
/// the mapped contour, arcs still arcs under a similarity, and no note.
#[test]
fn transforms_keep_curves() {
    let (mut d, ids) = doc_with(vec![slot(), path()]);
    let (s, p) = (ids[0], ids[1]);
    let all = sel(&ids);
    let shift = |dx: f64, dy: f64| Affine {
        e: dx,
        f: dy,
        ..Affine::IDENTITY
    };

    commands::translate_selection(&mut d, &all, 5.0, -2.0).expect("moves");
    assert_eq!(contour(&d, s), moved(&slot(), &shift(5.0, -2.0)));

    let before = contour(&d, s);
    commands::modify::rotate(&mut d, &sel(&[s]), [0.0, 0.0], 90.0).expect("turns");
    let turn = Affine {
        a: 0.0,
        b: 1.0,
        c: -1.0,
        d: 0.0,
        ..Affine::IDENTITY
    };
    assert!(same_nodes(&contour(&d, s), &moved(&before, &turn)));

    let before = contour(&d, s);
    commands::modify::mirror(&mut d, &sel(&[s]), true).expect("mirrors");
    let after = contour(&d, s);
    let b = before.bounds();
    let flip = Affine {
        a: -1.0,
        e: b[0] + b[2],
        ..Affine::IDENTITY
    };
    assert!(same_nodes(&after, &moved(&before, &flip)));
    assert_eq!(
        after.signed_area().signum(),
        before.signed_area().signum(),
        "direction kept"
    );

    let n = d.data().loops.len();
    commands::modify::mirror_copy(&mut d, &sel(&[p]), true, 2.0).expect("copies");
    commands::modify::duplicate(&mut d, &sel(&[p])).expect("duplicates");
    assert_eq!(d.data().loops.len(), n + 2);
    assert!(
        d.data().loops.iter().all(LoopData::is_native),
        "copies are curves"
    );

    // Align (left edges) only moves
    let v = Values::defaults(tools::align::DESCRIPTOR.fields);
    d.set_selection(sel(&[s, p]));
    let plan = tools::align::ALIGN
        .plan(&ToolContext::of(&d), &v)
        .expect("plans");
    commit(&mut d, &plan).expect("aligns");
    assert!(shape(&d, s).is_native() && shape(&d, p).is_native());

    // uniform resize keeps arcs; a non-uniform one makes them cubics and spends at most 0.001 mm of the bound
    let orig: Vec<(ObjectId, LoopData)> = vec![(s, shape(&d, s).clone())];
    let b = shapes::bbox(shape(&d, s)).expect("a box");
    commands::modify::resize_drag(
        &mut d,
        &sel(&[s]),
        &orig,
        b,
        [
            b[0],
            b[1],
            b[0] + (b[2] - b[0]) * 2.0,
            b[1] + (b[3] - b[1]) * 2.0,
        ],
    )
    .expect("scales");
    let c = contour(&d, s);
    assert_eq!(
        c.segs
            .iter()
            .filter(|g| matches!(g, Seg::Arc { .. }))
            .count(),
        2
    );
    assert_eq!(shape(&d, s).native().and_then(|n| n.error_bound()), None);
    let orig: Vec<(ObjectId, LoopData)> = vec![(s, shape(&d, s).clone())];
    let b = shapes::bbox(shape(&d, s)).expect("a box");
    commands::modify::resize_drag(
        &mut d,
        &sel(&[s]),
        &orig,
        b,
        [b[0], b[1], b[2], b[1] + (b[3] - b[1]) * 0.5],
    )
    .expect("squashes");
    let n = shape(&d, s).native().expect("still a curve");
    assert!(n
        .contour()
        .segs
        .iter()
        .all(|g| !matches!(g, Seg::Arc { .. })));
    assert!(n.error_bound().is_some_and(|e| e > 0.0 && e <= 0.001));

    // a grid array's copies and its flattening, a Part made and broken again
    let (mut d, ids) = doc_with(vec![slot()]);
    let pos = vec![0];
    let g = patiocnc_core::model::GridArray {
        cols: 3,
        rows: 2,
        sx: 5.0,
        sy: 5.0,
        ..Default::default()
    };
    commands::arrays::create(&mut d, &pos, g).expect("an array");
    let arr = d.data().arrays[0].id;
    let copies = commands::arrays::flatten(&mut d, arr)
        .expect("flattens")
        .value;
    assert_eq!(copies.len(), 5);
    assert!(d.data().loops.iter().all(LoopData::is_native));
    let inst = commands::parts::make_part(&mut d, &sel(&ids))
        .expect("a part")
        .value
        .expect("made");
    assert!(d.data().parts[0].loops.iter().all(LoopData::is_native));
    let back = commands::parts::break_into_shapes(&mut d, &sel(&[inst]))
        .expect("breaks")
        .value;
    let l = d
        .data()
        .loops
        .iter()
        .find(|l| back.contains(&l.id))
        .expect("back");
    assert!(same_nodes(l.native().expect("a curve").contour(), &slot()));
    assert_eq!(note(&mut d), "", "nothing became a polyline");
}

fn offset_values(mm: f64, keep: bool) -> Values {
    let ctx = FieldContext::default();
    let mut v = Values::defaults(tools::offset::DESCRIPTOR.fields);
    v.set(tools::offset::DISTANCE, FieldValue::Length(mm.abs()), &ctx)
        .expect("a distance");
    let dir = if mm < 0.0 {
        tools::offset::INWARD
    } else {
        tools::offset::OUTWARD
    };
    v.set(tools::offset::DIRECTION, FieldValue::Choice(dir), &ctx)
        .expect("a direction");
    v.set(tools::offset::KEEP, FieldValue::Bool(keep), &ctx)
        .expect("keep");
    v
}

fn offset(d: &mut Document, ids: &[ObjectId], mm: f64, keep: bool) {
    d.set_selection(sel(ids));
    let plan = tools::offset::OFFSET
        .plan(&ToolContext::of(d), &offset_values(mm, keep))
        .expect("plans");
    commit(d, &plan).expect("offsets");
}

/// Offset: a circle's offset is the concentric circle, a curve (exact); any other curve's is a polyline within the
/// lowering and the edit's tolerance of the exact offset, named when it replaces or splits the curve, which Undo brings
/// back.
#[test]
fn offset_keeps_circles_and_names_the_curves_it_converts() {
    let circle = Contour::circle_of([100.0, 10.0], 10.0).expect("a circle");
    let (mut d, ids) = doc_with(vec![slot(), circle.clone()]);
    let (s, c) = (ids[0], ids[1]);

    // a copy of the circle 3 mm out is the circle of radius 13
    offset(&mut d, &[c], 3.0, true);
    let new = *d.selection().iter().next().expect("selected");
    assert_eq!(contour(&d, new).circle(), Some(([100.0, 10.0], 13.0)));
    assert_eq!(contour(&d, c), circle);
    // in place, and inward
    offset(&mut d, &[c], -4.0, false);
    assert_eq!(contour(&d, c).circle(), Some(([100.0, 10.0], 6.0)));
    assert_eq!(note(&mut d), "");

    // the slot 3 mm out: every point 13 mm from its middle line
    offset(&mut d, &[s], 3.0, false);
    let l = shape(&d, s);
    assert!(!l.is_native());
    let w = worst(l, |q| seg_dist([0.0, 10.0], [40.0, 10.0], q) - 13.0);
    assert!(w <= DERIVED + 2.0 * CURVE_EDIT_TOL_MM + QUANT_ERR_MM, "{w}");
    assert!(note(&mut d).contains("became a polyline"), "named");
    d.undo(Scope::All).expect("undo");
    assert_eq!(contour(&d, s), slot());

    // a shape that splits: removed for its pieces, still named
    let neck = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 4.0])
        .line([20.0, 4.0])
        .line([20.0, 0.0])
        .line([30.0, 0.0])
        .line([30.0, 10.0])
        .line([20.0, 10.0])
        .line([20.0, 6.0])
        .line([10.0, 6.0])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .expect("two squares and a neck");
    let (mut d, ids) = doc_with(vec![neck.clone()]);
    offset(&mut d, &ids, -1.5, false);
    assert_eq!(d.data().loops.len(), 2, "two pieces");
    let said = note(&mut d);
    assert!(said.contains("became a polyline"), "{said}");
    d.undo(Scope::All).expect("undo");
    assert_eq!(contour(&d, ids[0]), neck);

    // with the original kept nothing became a polyline
    let (mut d, ids) = doc_with(vec![slot()]);
    offset(&mut d, &ids, 3.0, true);
    assert!(shape(&d, ids[0]).is_native());
    assert_eq!(note(&mut d), "");
}

/// Combine: the result is a polyline within the derived points' bound of the exact union; the curves it was made of are
/// named, and Undo brings them back.
#[test]
fn combine_names_the_curves_it_makes_a_polyline_of() {
    let (a, b) = (
        Contour::circle_of([0.0, 0.0], 10.0).expect("a"),
        Contour::circle_of([12.0, 0.0], 10.0).expect("b"),
    );
    let (mut d, ids) = doc_with(vec![a.clone(), b.clone()]);
    d.set_selection(sel(&ids));
    let v = Values::defaults(tools::combine::DESCRIPTOR.fields);
    let plan = tools::combine::COMBINE
        .plan(&ToolContext::of(&d), &v)
        .expect("plans");
    commit(&mut d, &plan).expect("combines");
    assert_eq!(d.data().loops.len(), 1);
    let union = &d.data().loops[0];
    assert!(!union.is_native());
    let w = worst(union, |q| {
        (q[0].hypot(q[1]) - 10.0).min((q[0] - 12.0).hypot(q[1]) - 10.0)
    });
    assert!(w <= DERIVED, "{w}");
    let said = note(&mut d);
    assert!(said.contains("2 curved shapes became polylines"), "{said}");
    d.undo(Scope::All).expect("undo");
    assert_eq!((contour(&d, ids[0]), contour(&d, ids[1])), (a, b));
}

/// Corners: a circle has none (refused with the reason); a curve's corners are rounded into a polyline, named, with its
/// fillet arcs within the edit's tolerance and its other points on the curve.
#[test]
fn corners_round_a_curve_into_a_named_polyline() {
    let circle = Contour::circle_of([100.0, 10.0], 10.0).expect("a circle");
    let (mut d, ids) = doc_with(vec![circle, triangle()]);
    d.set_selection(sel(&ids[..1]));
    assert!(matches!(
        tools::corners::CORNERS_TOOL.available(&ToolContext::of(&d)),
        Err(Unavailable::Needs(_) | Unavailable::Refused(_))
    ));

    d.set_selection(sel(&ids[1..]));
    let v = Values::defaults(tools::corners::DESCRIPTOR.fields);
    let plan = tools::corners::CORNERS_TOOL
        .plan(&ToolContext::of(&d), &v)
        .expect("plans");
    commit(&mut d, &plan).expect("rounds");
    let l = shape(&d, ids[1]);
    assert!(!l.is_native());
    // the fillets of radius 2: centres on each corner's bisector, 2 / sin(half the corner's angle) from it
    let t = triangle();
    let corners: Vec<P> = (0..3).filter_map(|n| t.node(n)).collect();
    let centres: Vec<P> = (0..3)
        .map(|i| {
            let (v, a, b) = (corners[i], corners[(i + 2) % 3], corners[(i + 1) % 3]);
            let unit = |p: P| {
                let l = (p[0] - v[0]).hypot(p[1] - v[1]);
                [(p[0] - v[0]) / l, (p[1] - v[1]) / l]
            };
            let (ua, ub) = (unit(a), unit(b));
            let half = (ua[0] * ub[0] + ua[1] * ub[1]).acos() / 2.0;
            let bis = [ua[0] + ub[0], ua[1] + ub[1]];
            let bl = bis[0].hypot(bis[1]);
            let k = 2.0 / half.sin() / bl;
            [v[0] + bis[0] * k, v[1] + bis[1] * k]
        })
        .collect();
    let w = worst(l, |q| {
        let edge = (0..3)
            .map(|i| seg_dist(corners[i], corners[(i + 1) % 3], q))
            .fold(f64::INFINITY, f64::min);
        let arc = centres
            .iter()
            .map(|c| ((q[0] - c[0]).hypot(q[1] - c[1]) - 2.0).abs())
            .fold(f64::INFINITY, f64::min);
        edge.min(arc)
    });
    assert!(w <= CURVE_EDIT_TOL_MM + QUANT_ERR_MM, "{w}");
    assert!(note(&mut d).contains("became a polyline"));
    d.undo(Scope::All).expect("undo");
    assert_eq!(contour(&d, ids[1]), triangle());
}

/// Clean up: Simplify and Join leave a curve as it was drawn, even with a polyline's end on its end.
#[test]
fn clean_up_leaves_curves_as_drawn() {
    let (mut d, ids) = doc_with(vec![path(), slot()]);
    let line = shapes::new_poly(&[[90.0, 80.0], [120.0, 80.0]], false, None).expect("a line");
    commands::add_shapes(&mut d, None, vec![line]).expect("adds");
    d.set_selection(Selection::new());
    let ctx = FieldContext::default();
    let mut v = Values::defaults(tools::clean::DESCRIPTOR.fields);
    v.set(tools::clean::SIMPLIFY, FieldValue::Bool(true), &ctx)
        .expect("simplify");
    v.set(
        tools::clean::SIMPLIFY_TOLERANCE,
        FieldValue::Length(0.5),
        &ctx,
    )
    .expect("a tolerance");
    let plan = tools::clean::CLEAN
        .plan(&ToolContext::of(&d), &v)
        .expect("plans");
    let touched = |e: &PlanEdit| match e {
        PlanEdit::Replace { id, .. } | PlanEdit::Remove { id } => ids.contains(id),
        _ => false,
    };
    assert!(!plan.edits.iter().any(touched), "{:?}", plan.edits);
    assert_eq!((contour(&d, ids[0]), contour(&d, ids[1])), (path(), slot()));
}

/// Trim: the pieces of a trimmed curve are polylines of its points, named, and Undo brings the curve back.
#[test]
fn trim_makes_named_polyline_pieces() {
    let (mut d, ids) = doc_with(vec![path()]);
    let cross = shapes::new_poly(&[[40.0, 50.0], [40.0, 100.0]], false, None).expect("a line");
    commands::add_shapes(&mut d, None, vec![cross]).expect("adds");
    // click on the line part of the path, left of the crossing
    let plan = patiocnc_core::trim::plan_trim(&d.data().loops, 0, [10.0, 60.0]).expect("a plan");
    let pieces = patiocnc_core::trim::trimmed_shapes(&d.data().loops[0], &plan);
    commands::trim::trim(&mut d, ids[0], pieces).expect("trims");
    let l = shape(&d, ids[0]);
    assert!(!l.is_native());
    let w = worst(l, |q| to_contour(&path(), q));
    assert!(w <= DERIVED, "{w}");
    assert!(note(&mut d).contains("became a polyline"));
    d.undo(Scope::All).expect("undo");
    assert_eq!(contour(&d, ids[0]), path());
}

/// Extend: a curve stays a curve; its end goes on along its exact tangent (a line after the cubic) to the shape it
/// meets, and a line at its start just gets longer.
#[test]
fn extend_keeps_a_curve() {
    let (mut d, ids) = doc_with(vec![path()]);
    let wall = shapes::new_poly(&[[0.0, 100.0], [200.0, 100.0]], false, None).expect("a line");
    let left = shapes::new_poly(&[[-10.0, 0.0], [-10.0, 200.0]], false, None).expect("a line");
    commands::add_shapes(&mut d, None, vec![wall, left]).expect("adds");
    let ext = patiocnc_core::trim::plan_extend(&d.data().loops, 0, [90.0, 80.0]).expect("a plan");
    let r = patiocnc_core::trim::extended_shape(&d.data().loops[0], &ext);
    commands::trim::extend(&mut d, ids[0], r).expect("extends");
    let c = contour(&d, ids[0]);
    assert_eq!(c.segs.len(), 4);
    let end = c.end();
    assert!((end[1] - 100.0).abs() < 1e-9, "{end:?}");
    // along the cubic's end tangent, from (80, 65) through (90, 80)
    let k = (end[0] - 90.0) / (end[1] - 80.0);
    assert!((k - 10.0 / 15.0).abs() < 1e-9, "{k}");

    let ext = patiocnc_core::trim::plan_extend(&d.data().loops, 0, [0.0, 60.0]).expect("a plan");
    let r = patiocnc_core::trim::extended_shape(&d.data().loops[0], &ext);
    commands::trim::extend(&mut d, ids[0], r).expect("extends");
    let c = contour(&d, ids[0]);
    assert_eq!((c.start, c.segs.len()), ([-10.0, 60.0], 4));
    assert_eq!(note(&mut d), "");
}

/// A point edit (the point editor, Move points) makes a polyline of a curve's points and names it.
#[test]
fn a_point_edit_names_the_curve_it_converts() {
    let (mut d, ids) = doc_with(vec![slot()]);
    commands::edit_shapes(&mut d, None, &sel(&ids), false, |l| {
        shapes::move_points(l, &[0].into_iter().collect(), 1.0, 0.0)
    })
    .expect("moves a point");
    assert!(!shape(&d, ids[0]).is_native());
    assert!(note(&mut d).contains("became a polyline"));
    d.undo(Scope::All).expect("undo");
    assert_eq!(contour(&d, ids[0]), slot());
}

/// Finger joints need a rectangle: a curve is refused with the reason.
#[test]
fn finger_joints_refuse_a_curve() {
    let (mut d, ids) = doc_with(vec![slot()]);
    d.set_selection(sel(&ids));
    assert!(matches!(
        tools::fingers::FINGERS.available(&ToolContext::of(&d)),
        Err(Unavailable::Needs(_))
    ));
}

/// Linked offset and fillet read a curve and leave it: the offset of a circle is within the derived points' bound and
/// the edit's tolerance; a circle has no corner to fillet, which is refused with a reason.
#[test]
fn linked_features_leave_curves_as_they_are() {
    use patiocnc_core::shapes::linked::Feature;
    use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
    let circle = Contour::circle_of([0.0, 0.0], 10.0).expect("a circle");
    let (mut d, ids) = doc_with(vec![circle.clone(), triangle()]);
    let f = Feature::Offset {
        offset: LinkedOffset {
            source: ids[0],
            distance_mm: 3.0,
            side: OffsetSide::Outside,
        },
    };
    commands::linked::put(&mut d, None, f, None).expect("a linked offset");
    assert_eq!(contour(&d, ids[0]), circle);
    let result = d
        .data()
        .loops
        .iter()
        .find(|l| l.id != ids[0] && l.id != ids[1])
        .expect("a result");
    let w = worst(result, |q| q[0].hypot(q[1]) - 13.0);
    assert!(w <= DERIVED + CURVE_EDIT_TOL_MM + QUANT_ERR_MM, "{w}");

    let fillet = |source| Feature::Fillet {
        source,
        radius_mm: 2.0,
        corners: None,
        point_count: None,
    };
    let refused = commands::linked::put(&mut d, None, fillet(ids[0]), None).expect("runs");
    assert!(refused.value.is_err() && !refused.changed.drawing);
    commands::linked::put(&mut d, None, fillet(ids[1]), None).expect("a linked fillet");
    assert_eq!(contour(&d, ids[1]), triangle());
    assert_eq!(note(&mut d), "");
}

/// Fit joints makes the selected shapes a fitted set: a curve in it comes back a curve.
#[test]
fn fit_joints_keeps_a_curve() {
    let (mut d, ids) = doc_with(vec![slot()]);
    d.set_selection(sel(&ids));
    let v = Values::defaults(tools::fit_joints::DESCRIPTOR.fields);
    match tools::fit_joints::FIT_JOINTS.plan(&ToolContext::of(&d), &v) {
        Ok(plan) => {
            commit(&mut d, &plan).expect("fits");
            let said = note(&mut d);
            let l = d
                .data()
                .loops
                .iter()
                .find(|l| l.closed())
                .expect("the slot");
            assert!(l.is_native(), "{said}");
        }
        Err(e) => panic!("{e:?}"),
    }
}

/// The Offset form with main's modes (#263): `dir` (outward, inward, both), `copies`, `corners` (round, sharp, bevel).
fn offset_modes(
    d: &mut Document,
    ids: &[ObjectId],
    dir: &'static str,
    mm: f64,
    copies: i64,
    corners: &'static str,
    keep: bool,
) {
    use tools::offset::{COPIES, CORNERS, DIRECTION};
    let ctx = FieldContext::default();
    let mut v = offset_values(mm, keep);
    v.set(DIRECTION, FieldValue::Choice(dir), &ctx)
        .expect("a direction");
    v.set(COPIES, FieldValue::Count(copies), &ctx)
        .expect("copies");
    v.set(CORNERS, FieldValue::Choice(corners), &ctx)
        .expect("corners");
    d.set_selection(sel(ids));
    let plan = tools::offset::OFFSET
        .plan(&ToolContext::of(d), &v)
        .expect("plans");
    commit(d, &plan).expect("offsets");
}

/// Offset's directions, copies and corner styles on a circle (merged with main's #263): a circle has no corner, so round,
/// sharp and bevel all give the exact concentric circles, curves, both ways and in every copy, and nothing is named.
#[test]
fn offset_modes_keep_a_circle_a_circle() {
    use tools::offset::{BEVEL, BOTH, ROUND, SHARP};
    let same = |a: &[f64], b: &[f64]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    };
    let circle = Contour::circle_of([100.0, 10.0], 10.0).expect("a circle");
    for corners in [ROUND, SHARP, BEVEL] {
        // three copies 2 mm apart, both ways: 12, 14, 16 out and 8, 6, 4 in
        let (mut d, ids) = doc_with(vec![circle.clone()]);
        offset_modes(&mut d, &ids, BOTH, 2.0, 3, corners, true);
        let mut radii: Vec<f64> = d
            .selection()
            .iter()
            .map(|&id| {
                let (c, r) = contour(&d, id).circle().expect("a circle");
                assert!((c[0] - 100.0).hypot(c[1] - 10.0) < 1e-9, "{corners}: {c:?}");
                r
            })
            .collect();
        radii.sort_by(f64::total_cmp);
        assert!(
            same(&radii, &[4.0, 6.0, 8.0, 12.0, 14.0, 16.0]),
            "{corners}: {radii:?}"
        );
        assert_eq!(contour(&d, ids[0]), circle);
        assert_eq!(note(&mut d), "", "{corners}");

        // in place, 4 mm apart: 14, 18, 22 out, and 6, 2 in (the third inward copy vanishes); the circle is replaced by
        // circles, so nothing became a polyline, and Undo brings the original back
        let (mut d, ids) = doc_with(vec![circle.clone()]);
        offset_modes(&mut d, &ids, BOTH, 4.0, 3, corners, false);
        let mut radii: Vec<f64> = d
            .data()
            .loops
            .iter()
            .map(|l| {
                let c = l.native().expect("a curve").contour();
                c.circle().expect("a circle").1
            })
            .collect();
        radii.sort_by(f64::total_cmp);
        assert!(
            same(&radii, &[2.0, 6.0, 14.0, 18.0, 22.0]),
            "{corners}: {radii:?}"
        );
        assert_eq!(note(&mut d), "", "{corners}");
        d.undo(Scope::All).expect("undo");
        assert_eq!(d.data().loops.len(), 1);
        assert_eq!(contour(&d, ids[0]), circle);
    }
}

/// A closed curve with two right-angled corners at (0, 0) and (0, 6) and a tight cubic U-turn (radius about 2 mm) on
/// the right, tangent to its two lines.
fn hairpin() -> Contour {
    Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .cubic([24.0, 0.0], [24.0, 6.0], [20.0, 6.0])
        .line([0.0, 6.0])
        .line([0.0, 0.0])
        .close()
        .expect("a hairpin")
}

/// Distance from `q` to the edges of a closed polyline.
fn to_outline(l: &LoopData, q: P) -> f64 {
    let p = pts(l);
    (0..p.len())
        .map(|i| seg_dist(p[i], p[(i + 1) % p.len()], q))
        .fold(f64::INFINITY, f64::min)
}

/// Offset's corner styles on a curve with corners (merged with main's #263): each makes a polyline, named, that Undo
/// turns back into the curve. Along the curve the result stays the round offset within the lowering and the edit's
/// tolerance (a mitre at every chord of the derived points missed it by 0.0136 mm on the U-turn, offset by
/// 10 mm); only at the curve's two corners does it take the asked style: the mitre's point, the bevel's chord, the arc.
#[test]
fn offset_corner_styles_on_a_curve_make_named_polylines() {
    use tools::offset::{BEVEL, BOTH, INWARD, OUTWARD, ROUND, SHARP};
    let bound = DERIVED + 2.0 * CURVE_EDIT_TOL_MM + QUANT_ERR_MM;
    let corners: [P; 2] = [[0.0, 0.0], [0.0, 6.0]];
    let near_corner = |q: P, r: f64| {
        corners
            .iter()
            .any(|c| (q[0] - c[0]).hypot(q[1] - c[1]) <= r)
    };
    for style in [ROUND, SHARP, BEVEL] {
        let (mut d, ids) = doc_with(vec![hairpin()]);
        offset_modes(&mut d, &ids, OUTWARD, 10.0, 1, style, false);
        let l = shape(&d, ids[0]).clone();
        assert!(!l.is_native(), "{style}");
        let said = note(&mut d);
        assert!(said.contains("became a polyline"), "{style}: {said}");
        // away from the corners: the round offset of the curve
        let w = worst(&l, |q| {
            if near_corner(q, 10.0 * std::f64::consts::SQRT_2 + 0.01) && q[0] < 0.0 {
                0.0
            } else {
                to_contour(&hairpin(), q) - 10.0
            }
        });
        assert!(w <= bound, "{style}: {w}");
        // at the corners: the mitre's points, the bevel's chords through their middles, the round join's arcs
        let at = |q: P| to_outline(&l, q);
        let r = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
        let probes: [P; 2] = match style {
            SHARP => [[-10.0, -10.0], [-10.0, 16.0]],
            BEVEL => [[-5.0, -5.0], [-5.0, 11.0]],
            _ => [[-r, -r], [-r, 6.0 + r]],
        };
        for p in probes {
            assert!(at(p) <= bound, "{style}: {p:?} {}", at(p));
        }
        if style == SHARP {
            let p = pts(&l);
            assert!(
                p.iter().any(|q| (q[0] + 10.0).hypot(q[1] + 10.0) <= 0.002),
                "the mitre's point is a vertex"
            );
        }
        d.undo(Scope::All).expect("undo");
        assert_eq!(contour(&d, ids[0]), hairpin(), "{style}");
    }

    // inward at an inside corner: an L of lines, its corner at (10, 10), shrunk by 2 mm meets there at (8, 8) when sharp,
    // cuts across through (9, 9) when bevelled and turns round (10, 10) when round
    let ell = Contour::new([0.0, 0.0])
        .line([30.0, 0.0])
        .line([30.0, 10.0])
        .line([10.0, 10.0])
        .line([10.0, 30.0])
        .line([0.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .expect("an L");
    let r = 10.0 - std::f64::consts::SQRT_2;
    for (style, probe) in [(SHARP, [8.0, 8.0]), (BEVEL, [9.0, 9.0]), (ROUND, [r, r])] {
        let (mut d, ids) = doc_with(vec![ell.clone()]);
        offset_modes(&mut d, &ids, INWARD, 2.0, 1, style, false);
        let l = shape(&d, ids[0]).clone();
        assert!(!l.is_native());
        assert!(
            to_outline(&l, probe) <= bound,
            "{style}: {}",
            to_outline(&l, probe)
        );
        assert!(note(&mut d).contains("became a polyline"), "{style}");
    }

    // both ways in two copies, replacing the curve: four polylines, the curve named, and Undo brings it back alone
    for style in [ROUND, SHARP, BEVEL] {
        let (mut d, ids) = doc_with(vec![hairpin()]);
        offset_modes(&mut d, &ids, BOTH, 1.0, 2, style, false);
        // inward: 1 mm leaves a strip 4 mm wide; 2 mm a strip 2 mm wide
        assert_eq!(d.data().loops.len(), 4, "{style}");
        assert!(d.data().loops.iter().all(|l| !l.is_native()), "{style}");
        let said = note(&mut d);
        assert!(said.contains("became a polyline"), "{style}: {said}");
        d.undo(Scope::All).expect("undo");
        assert_eq!(d.data().loops.len(), 1);
        assert_eq!(contour(&d, ids[0]), hairpin(), "{style}");
    }
}

fn ring_area(l: &LoopData) -> f64 {
    let p = pts(l);
    let n = p.len();
    (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            p[i][0] * p[j][1] - p[j][0] * p[i][1]
        })
        .sum::<f64>()
        / 2.0
}

/// Corners beside an arc and on a curve that crosses itself (#266 review). Where a line meets an arc, every join gives one
/// shape and the bevel lies on the chord between the corner's exact offset points (the kernel's bevel of the derived
/// points missed it and left a sliver shape); a bow tie's lobes wind opposite ways, yet all four corners get their join;
/// a cap reaching over another part keeps that part's offset; a near-reversal off the grid still reads as convex.
#[test]
fn offset_corners_beside_an_arc_and_on_a_crossing_curve() {
    use patiocnc_core::clip::OffsetJoin;
    let bound = DERIVED + 2.0 * CURVE_EDIT_TOL_MM + QUANT_ERR_MM;
    let (s, c) = 10f64.to_radians().sin_cos();
    let tip = [50.0 * c, 50.0 * s];
    let needle = Contour::new([0.0, 0.0])
        .line(tip)
        .arc([50.0, 0.0], 0.1)
        .line([0.0, 0.0])
        .close()
        .expect("a needle");
    let (d, ids) = doc_with(vec![needle.clone()]);
    let l = shape(&d, ids[0]).clone();
    let (u_in, u_out) = (
        needle.tangent(0, 1.0).expect("a tangent"),
        needle.tangent(1, 0.0).expect("a tangent"),
    );
    // outward: to the right of a counter-clockwise curve
    let o = needle.signed_area().signum();
    let normal = |u: [f64; 2]| [o * u[1], -o * u[0]];
    let (n_in, n_out) = (normal(u_in), normal(u_out));
    for dist in [0.5, 1.0, 2.0, 4.0] {
        for join in [OffsetJoin::Round, OffsetJoin::Miter, OffsetJoin::Bevel] {
            let out = shapes::offset_loop_with_join(&l, dist, join);
            assert_eq!(out.len(), 1, "{join:?} at {dist} mm");
        }
        let out = shapes::offset_loop_with_join(&l, dist, OffsetJoin::Bevel);
        let a = [tip[0] + n_in[0] * dist, tip[1] + n_in[1] * dist];
        let b = [tip[0] + n_out[0] * dist, tip[1] + n_out[1] * dist];
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let off = to_outline(&out[0], q);
            assert!(off <= bound, "bevel at {dist} mm, {t}: {off}");
        }
    }

    // a bow tie: each corner turns 135°; outward by 1 mm a mitre adds tan(67.5°) − 67.5° rad, a bevel takes away
    // (135° rad − sin 135°) / 2 against the round join, at every one of the four corners (to 0.1 mm²: the round join's
    // chords; two corners joined would be 2.5 and 1.6 mm² short)
    let bow = Contour::new([0.0, 0.0])
        .line([20.0, 20.0])
        .line([20.0, 0.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("a bow tie");
    let (d, ids) = doc_with(vec![bow]);
    let l = shape(&d, ids[0]).clone();
    let area = |join| {
        shapes::offset_loop_with_join(&l, 1.0, join)
            .iter()
            .map(|r| ring_area(r).abs())
            .sum::<f64>()
    };
    let (round, miter, bevel) = (
        area(OffsetJoin::Round),
        area(OffsetJoin::Miter),
        area(OffsetJoin::Bevel),
    );
    let phi = 135f64.to_radians();
    let gain = (phi / 2.0).tan() - phi / 2.0;
    let loss = (phi - phi.sin()) / 2.0;
    assert!((miter - round - 4.0 * gain).abs() <= 0.1, "{miter} {round}");
    assert!((round - bevel - 4.0 * loss).abs() <= 0.1, "{round} {bevel}");

    // a 0.2 mm slot in a U, offset 2 mm with bevels: each mouth corner's cap reaches over the other side, whose top edge's
    // strip still covers it (the first fix took the shape near every corner out and left a hollow there)
    let u = Contour::new([-10.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.1, 10.0])
        .line([0.1, 2.0])
        .line([-0.1, 2.0])
        .line([-0.1, 10.0])
        .line([-10.0, 10.0])
        .line([-10.0, 0.0])
        .close()
        .expect("a U");
    let (d, ids) = doc_with(vec![u]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 2.0, OffsetJoin::Bevel);
    assert_eq!(out.len(), 1);
    for q in [[0.4, 11.9], [-0.4, 11.9], [0.3, 11.95]] {
        assert!(inside(&out[0], q), "{q:?} lost");
    }
    // over the slot itself: each mouth corner's bevel triangle reaches into the other one's cap
    for q in [[0.09, 11.95], [-0.09, 11.95], [0.05, 11.9]] {
        assert!(inside(&out[0], q), "{q:?} lost");
    }

    // a comb offset 4 mm: the triangle of one tooth's corner lies in the cap of the next one's
    let comb = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 5.0])
        .line([9.8, 5.0])
        .line([9.8, 1.0])
        .line([5.2, 1.0])
        .line([5.2, 5.0])
        .line([5.0, 5.0])
        .line([5.0, 1.0])
        .line([0.0, 1.0])
        .line([0.0, 0.0])
        .close()
        .expect("a comb");
    let (d, ids) = doc_with(vec![comb]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 4.0, OffsetJoin::Bevel);
    for q in [[6.513, 6.249], [8.487, 6.249]] {
        assert!(out.iter().any(|r| inside(r, q)), "{q:?} lost");
    }

    // two blocks joined by a 0.2 mm neck, shrunk 2 mm: the neck's corner triangles stay cut away
    let neck = Contour::new([0.0, -10.0])
        .line([10.0, -10.0])
        .line([10.0, -0.1])
        .line([20.0, -0.1])
        .line([20.0, -10.0])
        .line([30.0, -10.0])
        .line([30.0, 10.0])
        .line([20.0, 10.0])
        .line([20.0, 0.1])
        .line([10.0, 0.1])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([0.0, -10.0])
        .close()
        .expect("a neck");
    let (d, ids) = doc_with(vec![neck]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), -2.0, OffsetJoin::Bevel);
    assert!(
        out.iter().all(|r| !inside(r, [8.1, 0.05])),
        "a spike in the neck"
    );

    // a spike turning about 173° at an apex off the µm grid: read as convex, so the mitre (cut at four times the
    // distance) reaches past the apex
    let spike = Contour::new([0.0004, 0.0004])
        .line([50.0, 0.0004])
        .line([50.0, 6.0])
        .line([0.0004, 0.0004])
        .close()
        .expect("a spike");
    let (d, ids) = doc_with(vec![spike]);
    let out = shapes::offset_loop_with_join(shape(&d, ids[0]), 1.0, OffsetJoin::Miter);
    assert_eq!(out.len(), 1);
    assert!(inside(&out[0], [-2.0, 0.0]), "the mitre at the apex");
}

/// Whether `q` lies inside the outline of `l` (even-odd).
fn inside(l: &LoopData, q: P) -> bool {
    let p = pts(l);
    let n = p.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            c = !c;
        }
    }
    c
}

/// On shapes of straight lines the kernel's own bevel and mitre are exact, so a curve shape of lines must offset like the
/// same polygon does (#266 review): random stars and combs with narrow gaps, in and out, every point of a grid farther than 0.03 mm from both
/// outlines on the same side of both.
#[test]
fn straight_curve_shapes_offset_as_their_polygons_do() {
    use patiocnc_core::clip::{self, OffsetJoin};
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let to_pts = |r: &[[i64; 2]]| -> Vec<P> {
        r.iter()
            .map(|p| [p[0] as f64 / 1000.0, p[1] as f64 / 1000.0])
            .collect()
    };
    let near = |rings: &[Vec<P>], q: P| {
        rings
            .iter()
            .any(|r| (0..r.len()).any(|i| seg_dist(r[i], r[(i + 1) % r.len()], q) <= 0.03))
    };
    let odd = |rings: &[Vec<P>], q: P| {
        let mut c = false;
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a[1] > q[1]) != (b[1] > q[1])
                    && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    c = !c;
                }
            }
        }
        c
    };
    for star in 0..24 {
        let tips: Vec<P> = if star % 2 == 0 {
            let n = 5 + star % 6;
            (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * (i as f64 + 0.3 * rnd()) / n as f64;
                    let r = 2.0 + 10.0 * rnd();
                    [r * a.cos(), r * a.sin()]
                })
                .collect()
        } else {
            // a comb: teeth up from a bar, the gaps between them 0.1 to 0.8 mm, their tops slanted
            let mut v = vec![[-12.0, -4.0], [12.0, -4.0]];
            let mut x = 12.0;
            while x > -10.0 {
                let w = 0.5 + 3.0 * rnd();
                let (h0, h1) = (2.0 + 8.0 * rnd(), 2.0 + 8.0 * rnd());
                v.push([x, h0]);
                v.push([(x - w).max(-12.0), h1]);
                x -= w;
                if x <= -10.0 {
                    break;
                }
                v.push([x, -2.0]);
                x -= 0.1 + 0.7 * rnd();
                v.push([x, -2.0]);
            }
            v.push([-12.0, 3.0]);
            v
        };
        let mut c = Contour::new(tips[0]);
        for p in &tips[1..] {
            c = c.line(*p);
        }
        let c = c.line(tips[0]).close().expect("a star");
        let (d, ids) = doc_with(vec![c]);
        let l = shape(&d, ids[0]).clone();
        let path: Vec<[i64; 2]> = l.pts.chunks(2).map(|q| [q[0], q[1]]).collect();
        let region = clip::simplify_even_odd(&[path]);
        for dist in [0.5, 2.0, 5.0, -0.5, -1.5] {
            for join in [OffsetJoin::Bevel, OffsetJoin::Miter] {
                let ours: Vec<Vec<P>> = shapes::offset_loop_with_join(&l, dist, join)
                    .iter()
                    .map(pts)
                    .collect();
                let theirs: Vec<Vec<P>> = clip::offset_with_join(&region, dist * 1000.0, 2.0, join)
                    .iter()
                    .map(|r| to_pts(r))
                    .collect();
                for gx in 0..90 {
                    for gy in 0..90 {
                        let q = [-18.0 + 0.4 * gx as f64, -18.0 + 0.4 * gy as f64];
                        if near(&ours, q) || near(&theirs, q) {
                            continue;
                        }
                        assert_eq!(
                            odd(&ours, q),
                            odd(&theirs, q),
                            "star {star}, {join:?} {dist}: {q:?}"
                        );
                    }
                }
            }
        }
    }
}
