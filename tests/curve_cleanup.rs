//! Native curves CV4b: Clean up drawing joins curve shapes (the maintainer's decision of 21 December 2026). Curves whose
//! ends meet become one curve, exactly; a curve meeting a polyline becomes part of a polyline, named afterwards, and
//! Undo brings it back (CVD4). With that, a drawing exported as separate pieces closes after an import that keeps its
//! curves as it did after one that made polylines, and Fit joints is offered again.
use patiocnc_core::cleanup;
use patiocnc_core::commands::{self, curves, join, tools::commit};
use patiocnc_core::curve::Contour;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::imports::{self, passes, Kind, Options};
use patiocnc_core::model::{GridArray, Layer, LoopData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::Values;
use patiocnc_core::shapes;
use patiocnc_core::tools::{self, ShapeTool, ToolContext};

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/fit_joints/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The Clean up tool's defaults: drawn-twice pieces dropped, ends within 0.05 mm joined.
fn clean(loops: &[LoopData]) -> Vec<LoopData> {
    let o = cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    cleanup::clean(loops, None, o).0
}

/// A polyline's area (mm²).
fn area(l: &LoopData) -> f64 {
    let v: Vec<[f64; 2]> = l
        .pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
        .collect();
    let n = v.len();
    (0..n)
        .map(|i| {
            let (a, b) = (v[i], v[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn import(name: &str, keep_curves: bool) -> imports::Artifact {
    imports::load_with(&fixture(name), Kind::Drawing, &Options { keep_curves }).expect("imports")
}

/// slotfit's box (219 separate lines with gaps of 0.02 and 0.04 mm and three lines drawn twice) and egg-crate: imported
/// with curves kept, the app's default, Clean up closes them into the same parts as the polyline import, as curves, and
/// the box is offered Fit joints with the same thickness.
#[test]
fn slotfit_samples_close_as_curves_and_offer_fit_joints() {
    for (name, parts) in [("box-3mm.svg", 6), ("egg-crate-3mm.dxf", 7)] {
        let kept = imports::drawing(import(name, true)).expect("a drawing");
        assert!(kept.loops.iter().all(LoopData::is_native), "{name}");
        let plain = imports::drawing(import(name, false)).expect("a drawing");
        let (k, p) = (clean(&kept.loops), clean(&plain.loops));
        assert_eq!(k.len(), parts, "{name}");
        assert_eq!(p.len(), parts, "{name}");
        assert_eq!(cleanup::open_count(&k), 0, "{name}");
        assert!(k.iter().all(|l| l.is_native() && l.closed()), "{name}");
        // the same outlines: each part's area within what the gaps change (a gap of at most 0.04 mm is bridged by a line
        // in the curve and closed by moving a point in the polyline, a sliver at most 0.04 mm wide along one edge)
        let mut ka: Vec<f64> = k
            .iter()
            .filter_map(|l| Some(l.native()?.contour().signed_area().abs()))
            .collect();
        let mut pa: Vec<f64> = p.iter().map(area).collect();
        ka.sort_by(f64::total_cmp);
        pa.sort_by(f64::total_cmp);
        for (a, b) in ka.iter().zip(&pa) {
            assert!((a - b).abs() < 0.04 * 200.0, "{name}: {a} {b}");
        }
        let mut d = kept;
        d.loops = k;
        let offers: Vec<_> = passes::inspect(passes::PASSES, &d)
            .into_iter()
            .map(|r| (r.offer, r.finding))
            .collect();
        if name.ends_with(".svg") {
            assert!(
                offers
                    .iter()
                    .any(|(o, f)| *o == Some(passes::Preview::FitJoints)
                        && matches!(f, passes::Finding::Joints { thickness_mm, .. }
                        if (thickness_mm[0] - 3.0).abs() < 0.1)),
                "{offers:?}"
            );
        }
        assert!(
            !offers
                .iter()
                .any(|(o, _)| *o == Some(passes::Preview::Clean)),
            "{name}: nothing left to clean"
        );
    }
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

fn run_clean(d: &mut Document) {
    let v = Values::defaults(tools::clean::DESCRIPTOR.fields);
    let plan = tools::clean::CLEAN
        .plan(&ToolContext::of(d), &v)
        .expect("plans");
    commit(d, &plan).expect("cleans");
}

fn pieces() -> Vec<Contour> {
    vec![
        Contour::new([0.0, 0.0]).line([40.0, 0.0]),
        Contour::new([40.0, 0.0]).arc([40.0, 20.0], 1.0),
        // drawn the other way, and 0.03 mm short of the arc's end
        Contour::new([0.0, 20.0]).line([40.0, 19.97]),
        Contour::new([0.0, 20.0]).arc([0.0, 0.0], 1.0),
    ]
}

/// Curves joined to curves: one closed curve, exact, with no note; Undo brings the pieces back.
#[test]
fn clean_up_joins_curves_into_one_exact_curve() {
    let (mut d, ids) = doc_with(pieces());
    run_clean(&mut d);
    assert_eq!(d.data().loops.len(), 1);
    let l = &d.data().loops[0];
    assert_eq!(l.id, ids[0]);
    let n = l.native().expect("still a curve");
    assert!(n.contour().closed && n.error_bound().is_none());
    // the four pieces' segments and the line across the gap
    assert_eq!(n.contour().segs.len(), 5, "{:?}", n.contour());
    let said = d.take_follow_note().unwrap_or_default();
    assert!(!said.contains("polyline"), "{said}");
    d.undo(Scope::All).expect("undo");
    let back: Vec<Contour> = d
        .data()
        .loops
        .iter()
        .map(|l| l.native().expect("a curve").contour().clone())
        .collect();
    assert_eq!(back, pieces());
}

/// A curve meeting a polyline: the joined path is a polyline, the curves in it are named (not the piece that is a straight line), and
/// Undo brings them back.
#[test]
fn clean_up_names_the_curves_it_joins_to_a_polyline() {
    // the polyline first (the curves are removed into it), then a curve first (replaced by it)
    for first in [true, false] {
        let mut p = pieces();
        p.remove(0);
        let (mut d, ids) = doc_with(if first { vec![] } else { p.clone() });
        let poly = shapes::new_poly(&[[0.0, 0.0], [40.0, 0.0]], false, None).expect("a line");
        commands::add_shapes(&mut d, None, vec![poly]).expect("adds");
        let ids = if first {
            p.iter()
                .map(|c| curves::add_contour(&mut d, c.clone()).expect("adds").value)
                .collect()
        } else {
            ids
        };
        d.set_selection(Selection::new());
        let _ = d.take_follow_note();
        run_clean(&mut d);
        assert_eq!(d.data().loops.len(), 1, "first {first}");
        let l = &d.data().loops[0];
        assert!(!l.is_native() && l.closed());
        let said = d.take_follow_note().unwrap_or_default();
        assert!(
            said.contains("2 curved shapes became polylines"),
            "first {first}: {said}"
        );
        d.undo(Scope::All).expect("undo");
        for (id, c) in ids.iter().zip(&p) {
            let l = d.data().loops.iter().find(|l| l.id == *id).expect("back");
            assert_eq!(l.native().expect("a curve again").contour(), c);
        }
    }
}

/// Two mirrored curves that both end at the same point, as Mirror-copy leaves them: a flute from each side to the middle.
fn mirrored() -> Vec<Contour> {
    let half = |s: f64| {
        Contour::new([50.0 - 40.0 * s, 0.0])
            .line([50.0 - 30.0 * s, 10.0])
            .cubic(
                [50.0 - 20.0 * s, 20.0],
                [50.0 - 10.0 * s, 5.0],
                [50.0, 30.0],
            )
    };
    vec![half(1.0), half(-1.0)]
}

fn select(d: &mut Document, ids: &[ObjectId]) {
    d.set_selection(ids.iter().copied().collect());
}

fn why_not(d: &Document) -> Option<&'static str> {
    patiocnc_core::why::join(d.data(), d.selection(), join::TOLERANCE)
}

/// Join paths makes one exact curve of two that end at the same point (one is turned round), keeps the operation and the
/// selection, leaves what is not selected alone, and is one undo step.
#[test]
fn join_paths_makes_one_curve_of_two_mirrored_ones() {
    let mut all = mirrored();
    // meets the first half's start, but is not selected
    all.push(Contour::new([10.0, 0.0]).line([10.0, -20.0]));
    let (mut d, ids) = doc_with(all.clone());
    select(&mut d, &ids[..2]);
    assert_eq!(why_not(&d), None);
    let said = join::join_paths(&mut d).expect("joins").value;
    assert_eq!(said.as_deref(), Some("Joined 1 piece."));
    assert_eq!(d.data().loops.len(), 2);
    let n = d.data().loops[0].native().expect("still a curve");
    assert!(!n.contour().closed && n.error_bound().is_none());
    assert_eq!(n.contour().segs.len(), 4);
    assert_eq!(
        (n.contour().start, n.contour().end()),
        ([10.0, 0.0], [90.0, 0.0])
    );
    assert_eq!(d.selection().iter().copied().collect::<Vec<_>>(), [ids[0]]);
    assert!(d.take_follow_note().is_none(), "nothing became a polyline");
    d.undo(Scope::All).expect("undo");
    let back: Vec<Contour> = (d.data().loops.iter())
        .map(|l| l.native().expect("a curve").contour().clone())
        .collect();
    assert_eq!(back, all);
}

/// Join paths does only that: of a circle drawn twice, selected too, both stay, where Clean up would drop one.
#[test]
fn join_paths_leaves_duplicates_alone() {
    let mut all = mirrored();
    let c = Contour::circle_of([200.0, 0.0], 5.0).expect("a circle");
    all.extend([c.clone(), c]);
    let (mut d, ids) = doc_with(all);
    select(&mut d, &ids);
    join::join_paths(&mut d).expect("joins");
    assert_eq!(d.data().loops.len(), 3);
}

/// Every reason Join paths is greyed out, and the command refuses with the same one and changes nothing.
#[test]
fn join_paths_says_why_it_cannot() {
    let refused = |d: &mut Document, part: &str| {
        let why = why_not(d).unwrap_or_default();
        assert!(why.contains(part), "{part}: {why}");
        let before = d.data().loops.clone();
        assert_eq!(
            join::join_paths(d).err(),
            Some(join::JoinError::Refused(why))
        );
        assert_eq!(d.data().loops, before);
    };
    let (mut d, ids) = doc_with(mirrored());
    refused(&mut d, "Select one or more shapes");
    select(&mut d, &ids[..1]);
    refused(&mut d, "The ends do not meet");
    // in different operations: only the first half is in one
    select(&mut d, &ids[..1]);
    commands::add_operation(&mut d, &ids[..1].iter().copied().collect(), OpKind::Online)
        .expect("adds");
    select(&mut d, &ids);
    refused(&mut d, "different operations");
    // closed shapes only
    let (mut d, ids) = doc_with(vec![Contour::circle_of([0.0, 0.0], 5.0).expect("a circle")]);
    select(&mut d, &ids);
    refused(&mut d, "Select open paths");
    // a gap over the tolerance, then one under it
    for (gap, ok) in [(0.06, false), (0.04, true)] {
        let (mut d, ids) = doc_with(vec![
            Contour::new([0.0, 0.0]).line([10.0, 0.0]),
            Contour::new([10.0 + gap, 0.0]).line([20.0, 8.0]),
        ]);
        select(&mut d, &ids);
        assert_eq!(why_not(&d).is_none(), ok, "{gap}");
        assert_eq!(join::join_paths(&mut d).is_ok(), ok, "{gap}");
        assert_eq!(d.data().loops.len(), if ok { 1 } else { 2 });
    }
    // hidden or locked
    for hide in [true, false] {
        let (mut d, ids) = doc_with(mirrored());
        select(&mut d, &ids);
        commands::scripted::run(&mut d, None, |p| {
            p.loops[0].hide = hide;
            p.loops[0].lock = !hide;
        })
        .expect("edits");
        refused(
            &mut d,
            if hide {
                "The ends do not meet"
            } else {
                "locked"
            },
        );
    }
}

/// One open path whose own ends meet is closed.
#[test]
fn join_paths_closes_a_path_that_comes_round() {
    let c = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.0, 0.02]);
    let (mut d, ids) = doc_with(vec![c]);
    select(&mut d, &ids);
    assert_eq!(why_not(&d), None);
    let said = join::join_paths(&mut d).expect("closes").value;
    assert_eq!(said.as_deref(), Some("Closed 1 outline."));
    assert!(d.data().loops[0].closed());
}

/// Two shapes only become one when they are cut alike, by layer too. A flute that cuts the first layer cut only the first half; as one path
/// on that layer it would cut both. Of two equal shapes on different layers Clean up keeps both, as only one of them may be cut.
#[test]
fn shapes_that_a_layer_operation_cuts_apart_stay_apart() {
    let second = LayerId::from_wire(2);
    let two_layers = |all: Vec<Contour>, cut: bool| {
        let (mut d, ids) = doc_with(all);
        commands::add_operation(&mut d, &Selection::default(), OpKind::Online).expect("adds");
        commands::scripted::run(&mut d, None, |p| {
            p.layers.push(Layer {
                id: second,
                name: "Second".into(),
                color: String::new(),
                hidden: false,
                locked: false,
            });
            p.loops.iter_mut().for_each(|l| l.ops.clear());
            p.loops[1].lay = Some(second);
            if cut {
                p.ops[0].p.layers = vec![LayerId::FIRST];
            }
        })
        .expect("edits");
        select(&mut d, &ids);
        d
    };
    let mut d = two_layers(mirrored(), true);
    assert!(why_not(&d).is_some_and(|w| w.contains("different operations")));
    assert!(join::join_paths(&mut d).is_err());
    assert_eq!(cleaned(&mut d), 2);
    // cut alike, the layers do not matter
    let mut d = two_layers(mirrored(), false);
    join::join_paths(&mut d).expect("joins");
    assert_eq!(d.data().loops.len(), 1);

    let c = Contour::circle_of([200.0, 0.0], 5.0).expect("a circle");
    for (cut, left) in [(true, 2), (false, 1)] {
        assert_eq!(
            cleaned(&mut two_layers(vec![c.clone(), c.clone()], cut)),
            left
        );
    }
}

/// Runs Clean up drawing with its defaults, and counts the shapes left.
fn cleaned(d: &mut Document) -> usize {
    let v = Values::defaults(tools::clean::DESCRIPTOR.fields);
    let plan = tools::clean::CLEAN
        .plan(&ToolContext::of(d), &v)
        .expect("plans");
    commit(d, &plan).expect("cleans");
    d.data().loops.len()
}

/// A path of a live array and one outside it stay two: as one path either the copies of the first would gain the second, or those of the
/// second would be gone.
#[test]
fn paths_of_a_live_array_do_not_join_what_is_outside_it() {
    for inside in [0, 1] {
        let (mut d, ids) = doc_with(mirrored());
        commands::scripted::run(&mut d, None, |p| {
            p.arrays.push(GridArray {
                id: 1,
                cols: 1,
                rows: 3,
                sy: 60.0,
                ..Default::default()
            });
            p.loops[inside].arr = Some(1);
        })
        .expect("edits");
        select(&mut d, &ids);
        assert!(why_not(&d).is_some_and(|w| w.contains("live array")));
        assert!(join::join_paths(&mut d).is_err());
        assert_eq!(cleaned(&mut d), 2);
        // both in it: one path, copied as before
        commands::scripted::run(&mut d, None, |p| p.loops[1 - inside].arr = Some(1))
            .expect("edits");
        select(&mut d, &ids);
        join::join_paths(&mut d).expect("joins");
        assert_eq!(d.data().loops.len(), 1);
        assert_eq!(d.data().loops[0].arr, Some(1));
    }
}
