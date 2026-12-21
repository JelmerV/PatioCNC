//! Native curves CV4b: Clean up drawing joins curve shapes (the maintainer's decision of 21 December 2026). Curves whose
//! ends meet become one curve, exactly; a curve meeting a polyline becomes part of a polyline, named afterwards, and
//! Undo brings it back (CVD4). With that, a drawing exported as separate pieces closes after an import that keeps its
//! curves as it did after one that made polylines, and Fit joints is offered again.
use patiocnc_core::cleanup;
use patiocnc_core::commands::{self, curves, tools::commit};
use patiocnc_core::curve::Contour;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::imports::{self, passes, Kind, Options};
use patiocnc_core::model::LoopData;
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

/// A curve meeting a polyline: the joined path is a polyline, the curves in it are named, and Undo brings them back.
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
            said.contains("3 curved shapes became polylines"),
            "first {first}: {said}"
        );
        d.undo(Scope::All).expect("undo");
        for (id, c) in ids.iter().zip(&p) {
            let l = d.data().loops.iter().find(|l| l.id == *id).expect("back");
            assert_eq!(l.native().expect("a curve again").contour(), c);
        }
    }
}
