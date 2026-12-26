//! CV2a increment 3: commands on native curve shapes, their undo, the edit-time point budget and the note on curves that
//! became polylines.
use super::*;
use crate::commands::curves;
use crate::curve::{Contour, Handle, SegType};
use crate::model::native::MAX_LOAD_POINTS;
use std::collections::BTreeSet;

fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes")
}

fn with_curve() -> (Document, ObjectId) {
    let mut d = doc();
    let id = curves::add_contour(&mut d, slot()).expect("adds").value;
    let _ = d.take_follow_note();
    (d, id)
}

fn shape(d: &Document, id: ObjectId) -> &LoopData {
    d.data().loops.iter().find(|l| l.id == id).expect("there")
}

#[test]
fn an_added_contour_is_a_native_selected_shape_and_undo_takes_it_away() {
    let (mut d, id) = with_curve();
    assert!(shape(&d, id).is_native());
    assert!(d.selection().contains(&id));
    d.undo(Scope::All).expect("undo");
    assert!(d.data().loops.iter().all(|l| l.id != id));
    d.redo(Scope::All).expect("redo");
    assert_eq!(curves::contour_of(&d, id), Some(&slot()));
}

/// The Circle tool's command (CV2d increment 4): the exact circle of two half arcs, a "Circle", one step.
#[test]
fn an_added_circle_is_an_exact_native_circle_in_one_step() {
    let mut d = doc();
    let before = d.history().undo_len();
    let circle = |centre, radius| crate::shapes::Drawing::Circle { centre, radius };
    let id = (curves::add_drawn(&mut d, &circle([10.0, 20.0], 5.0)).unwrap()).value;
    let l = shape(&d, id);
    assert!(l.is_native() && l.cr.is_none() && crate::shapes::is_circle(l));
    assert_eq!(
        curves::contour_of(&d, id),
        Contour::circle_of([10.0, 20.0], 5.0).ok().as_ref()
    );
    assert_eq!(crate::objects::shape_kind(l), "Circle");
    assert_eq!(d.history().undo_len(), before + 1);
    assert_eq!(
        d.history().undo_step(before).map(|s| s.0),
        Some("Add circle")
    );
    assert!(matches!(
        curves::add_drawn(&mut d, &circle([0.0, 0.0], 0.0)),
        Err(curves::CurveCommandError::Geometry(_))
    ));
}

/// A native shape goes on the layer every drawn shape goes on: none on the first layer, else the active one.
#[test]
fn an_added_contour_goes_on_the_layer_new_shapes_go_on() {
    let (d, id) = with_curve();
    assert_eq!(shape(&d, id).lay, None);
    let mut d = d;
    crate::commands::panel::apply(&mut d, &crate::commands::panel::Intent::AddLayer)
        .expect("a layer");
    let active = d.data().active_layer;
    let id = curves::add_contour(&mut d, slot()).expect("adds").value;
    assert_eq!(shape(&d, id).lay, Some(active));
}

#[test]
fn a_node_drag_is_one_step_and_undo_brings_the_exact_curve_back() {
    let (mut d, id) = with_curve();
    for x in [41.0, 42.0, 43.5] {
        let c = slot().with_node(1, [x, -1.0]).expect("moves");
        curves::set_contour(&mut d, id, c, true).expect("frame");
    }
    d.end_continuous();
    let moved = slot().with_node(1, [43.5, -1.0]).expect("moves");
    assert_eq!(curves::contour_of(&d, id), Some(&moved));
    assert!(d.take_follow_note().is_none(), "the shape is still a curve");
    d.undo(Scope::All).expect("one step");
    assert_eq!(curves::contour_of(&d, id), Some(&slot()));
    assert!(shape(&d, id).is_native());
    d.redo(Scope::All).expect("redo");
    assert_eq!(curves::contour_of(&d, id), Some(&moved));
}

#[test]
fn a_locked_shape_or_one_that_is_not_there_is_refused() {
    let (mut d, id) = with_curve();
    let c = slot().with_node(1, [41.0, 0.0]).expect("moves");
    assert!(matches!(
        curves::set_contour(&mut d, ObjectId::from_wire(999), c.clone(), false),
        Err(curves::CurveCommandError::NotEditable(_))
    ));
    // a polyline becomes the curve it is given (decision AD2)
    curves::convert_to_polylines(&mut d, &[id].into_iter().collect()).expect("converts");
    curves::set_contour(&mut d, id, c.clone(), false).expect("lifts");
    assert_eq!(curves::contour_of(&d, id), Some(&c));
    let (mut d, id) = with_curve();
    edit_shapes(&mut d, None, &[id].into_iter().collect(), false, |l| {
        l.lock = true
    })
    .expect("locks");
    assert!(matches!(
        curves::set_contour(&mut d, id, c, false),
        Err(curves::CurveCommandError::NotEditable(_))
    ));
}

#[test]
fn reversing_keeps_the_start_in_place_and_converting_is_undone() {
    let (mut d, id) = with_curve();
    edit_shapes(&mut d, None, &[id].into_iter().collect(), false, |l| {
        l.start = Some(0.25)
    })
    .expect("starts");
    let before = shapes::point_at_fraction(shape(&d, id), 0.25).expect("point");
    let area = slot().signed_area();
    let n = curves::reverse_curves(&mut d, &[id].into_iter().collect())
        .expect("reverses")
        .value;
    assert_eq!(n, 1);
    let l = shape(&d, id);
    assert!(l.native().expect("curve").contour().signed_area() * area < 0.0);
    let after = shapes::point_at_fraction(l, l.start.expect("start")).expect("point");
    assert!((after[0] - before[0]).abs() < 0.01 && (after[1] - before[1]).abs() < 0.01);

    let n = curves::convert_to_polylines(&mut d, &[id].into_iter().collect())
        .expect("converts")
        .value;
    assert_eq!(n, 1);
    assert!(!shape(&d, id).is_native());
    assert!(d.take_follow_note().is_none(), "asked for: no note");
    d.undo(Scope::All).expect("undo");
    assert!(shape(&d, id).is_native());
}

#[test]
fn an_edit_that_loses_a_curve_says_so_and_undo_brings_it_back() {
    let (mut d, id) = with_curve();
    edit_shapes(&mut d, None, &[id].into_iter().collect(), false, |l| {
        l.name = "Slot".into()
    })
    .expect("names");
    let _ = d.take_follow_note();
    // a point edit, which knows no curves
    edit_shapes(&mut d, None, &[id].into_iter().collect(), false, |l| {
        shapes::make_polygon(l);
        l.pts[0] += 500;
    })
    .expect("edits");
    let note = d.take_follow_note().expect("a note");
    assert!(note.contains("Slot") && note.contains("polyline"), "{note}");
    assert!(d.take_follow_note().is_none(), "once");
    d.undo(Scope::All).expect("undo");
    assert_eq!(curves::contour_of(&d, id), Some(&slot()));
}

#[test]
fn an_edit_past_the_point_budget_is_refused_and_changes_nothing() {
    // one shape of about 240,000 points: a circle of 100 m radius turned 24 times (derived once, then cached)
    let mut coil = Contour::new([0.0, 0.0]);
    for _ in 0..24 {
        coil = coil.arc([200_000.0, 0.0], 1.0).arc([0.0, 0.0], 1.0);
    }
    let coil = coil.close().expect("closes");
    let mut d = doc();
    let mut added = 0;
    let refused = loop {
        match curves::add_contour(&mut d, coil.clone()) {
            Ok(_) => added += 1,
            Err(e) => break e,
        }
        assert!(added < 30, "the budget never refused");
    };
    assert_eq!(
        refused,
        curves::CurveCommandError::Edit(EditError::TooManyCurvePoints)
    );
    let total = crate::model::native::points_cost(d.data());
    assert!(
        total <= MAX_LOAD_POINTS && total + 240_000 > MAX_LOAD_POINTS,
        "{total}"
    );
    // and so the project opens again
    let text = crate::save_project(d.file()).expect("saves");
    crate::load_project(&text).expect("opens");
    // at the limit, an edit that brings curves but lowers the total still passes: a coil made a slot
    let first = d
        .data()
        .loops
        .iter()
        .find(|l| l.is_native())
        .expect("one")
        .id;
    curves::set_contour(&mut d, first, slot(), false).expect("fewer points pass");
    curves::convert_to_polylines(&mut d, &[first].into_iter().collect()).expect("converts");
}

#[test]
fn a_lossy_drag_is_noted_once_at_its_end_and_a_cancelled_one_not_at_all() {
    let (mut d, id) = with_curve();
    let sel: Selection = [id].into_iter().collect();
    for dx in [100, 200, 300] {
        edit_shapes(&mut d, None, &sel, true, |l| {
            shapes::make_polygon(l);
            l.pts[0] += dx;
        })
        .expect("frame");
    }
    d.end_continuous();
    let note = d.take_follow_note().expect("a note");
    assert!(note.contains("polyline"), "{note}");
    assert!(d.take_follow_note().is_none(), "one shape, noted once");
    d.undo(Scope::All).expect("undo");
    assert!(shape(&d, id).is_native());

    for dx in [100, 200] {
        edit_shapes(&mut d, None, &sel, true, |l| {
            shapes::make_polygon(l);
            l.pts[0] += dx;
        })
        .expect("frame");
    }
    d.cancel_continuous();
    assert!(shape(&d, id).is_native(), "cancelled: still a curve");
    assert!(d.take_follow_note().is_none(), "nothing became a polyline");
}

#[test]
fn converting_keeps_an_earlier_note_and_reversing_without_a_start_leaves_none() {
    let (mut d, a) = with_curve();
    let b = curves::add_contour(&mut d, slot()).expect("adds").value;
    edit_shapes(&mut d, None, &[a].into_iter().collect(), false, |l| {
        shapes::make_polygon(l);
        l.pts[0] += 100;
    })
    .expect("lossy");
    curves::convert_to_polylines(&mut d, &[b].into_iter().collect()).expect("converts");
    let note = d
        .take_follow_note()
        .expect("the earlier edit is still reported");
    assert!(
        note.starts_with("A curved shape"),
        "one shape, the lossy one: {note}"
    );

    let (mut d, id) = with_curve();
    assert_eq!(shape(&d, id).start, None);
    curves::reverse_curves(&mut d, &[id].into_iter().collect()).expect("reverses");
    assert_eq!(shape(&d, id).start, None);
}

#[test]
fn node_handle_kind_and_closure_edits_commit_through_set_contour() {
    let (mut d, id) = with_curve();
    let c = slot()
        .with_kind(0, crate::curve::SegKind::Cubic, 0.001)
        .and_then(|c| c.with_handle(0, Handle::Start, [10.0, -5.0]))
        .and_then(|c| c.with_closed(false))
        .expect("edits");
    curves::set_contour(&mut d, id, c.clone(), false).expect("sets");
    let l = shape(&d, id);
    assert_eq!(l.native().expect("curve").contour(), &c);
    assert!(!l.closed());
}

#[test]
fn an_edit_that_moves_points_without_the_curve_drops_it_and_a_passing_loss_says_nothing() {
    let (mut d, id) = with_curve();
    let sel: Selection = [id].into_iter().collect();
    // a writer that knows no curves and does not drop the contour: the document drops the stale one
    edit_shapes(&mut d, None, &sel, false, |l| l.pts[0] += 500).expect("edits");
    assert!(shape(&d, id).cv.is_none(), "no stale contour kept");
    assert_eq!(crate::model::native::points_cost(d.data()), 0);
    let _ = d.take_follow_note();
    d.undo(Scope::All).expect("undo");
    assert!(shape(&d, id).is_native());

    // a drag frame that loses the curve, then frames that bring it back: nothing to say
    let orig = shape(&d, id).clone();
    edit_shapes(&mut d, None, &sel, true, |l| l.pts[0] += 500).expect("frame");
    for _ in 0..2 {
        edit_shapes(&mut d, None, &sel, true, |l| *l = orig.clone()).expect("frame");
    }
    d.end_continuous();
    assert!(shape(&d, id).is_native());
    assert!(d.take_follow_note().is_none());
}

/// Segment kinds through the command: an arc becomes cubics within the source share of the project's job accuracy, the
/// deviation is returned to be said, the bound `ce` stays as it was, and a refusal carries its reason.
#[test]
fn an_arc_becomes_cubics_within_the_source_share_of_the_job_accuracy() {
    // a slot with ends of radius 100 mm: three pieces per half circle within 0.005 mm, four within 0.00125 mm
    let big = || {
        Contour::new([0.0, 0.0])
            .line([400.0, 0.0])
            .arc([400.0, 200.0], 1.0)
            .line([0.0, 200.0])
            .arc([0.0, 0.0], 1.0)
            .close()
            .expect("closes")
    };
    let with_big = || {
        let mut d = doc();
        let id = curves::add_contour(&mut d, big()).expect("adds").value;
        (d, id)
    };
    let (mut d, id) = with_big();
    assert_eq!(curves::arc_to_cubic_tolerance(d.data()), 0.005);
    let one: BTreeSet<usize> = [1].into_iter().collect();
    let r = curves::set_seg_kinds(&mut d, id, &one, SegType::Cubic).expect("converts");
    let err = r.value.arc_err.expect("the half circle was approximated");
    assert!(err > 0.0 && err <= 0.005, "{err}");
    assert_eq!(r.value.arcs, 1, "one arc, counted for the message");
    let coarse = curves::contour_of(&d, id)
        .expect("still a curve")
        .segs
        .len();
    assert_eq!(shape(&d, id).native().and_then(|n| n.error_bound()), None);
    // the finest job accuracy: a quarter of 0.005 mm, more pieces
    let (mut d, id) = with_big();
    crate::commands::scripted::run(&mut d, None, |p| p.job.acc = Some(0.005)).expect("sets");
    assert_eq!(curves::arc_to_cubic_tolerance(d.data()), 0.00125);
    let r = curves::set_seg_kinds(&mut d, id, &one, SegType::Cubic).expect("converts");
    assert!(r.value.arc_err.is_some_and(|e| e <= 0.00125));
    assert!(curves::contour_of(&d, id).expect("a curve").segs.len() > coarse);
    // an accuracy out of range: the default's share
    crate::commands::scripted::run(&mut d, None, |p| p.job.acc = Some(5.0)).expect("sets");
    assert_eq!(curves::arc_to_cubic_tolerance(d.data()), 0.005);
    // lines to lines approximate nothing; a refused edit says why and changes nothing
    let (mut d, id) = with_curve();
    let r = curves::set_seg_kinds(&mut d, id, &[0].into_iter().collect(), SegType::Line)
        .expect("lines");
    assert_eq!(r.value.arc_err, None);
    assert_eq!(r.value.arcs, 0);
    let lens = Contour::new([0.0, 0.0])
        .arc([10.0, 0.0], 0.5)
        .arc([0.0, 0.0], 0.5)
        .close()
        .expect("closes");
    let lid = curves::add_contour(&mut d, lens.clone())
        .expect("adds")
        .value;
    let e = curves::set_seg_kinds(&mut d, lid, &one, SegType::Line).expect_err("no area");
    assert_eq!(
        e,
        curves::CurveCommandError::Curve(crate::curve::CurveError::NoArea)
    );
    assert_eq!(curves::contour_of(&d, lid), Some(&lens));
}

/// The message of a refused curve command is translated as a whole: the reason of `NotEditable` and `Curve` is looked up,
/// not written as its English key. Run in a child process in the pseudo-language (the language is the whole process's).
#[test]
fn a_refused_curve_command_says_its_reason_in_the_language_in_use() {
    use crate::i18n;
    if std::env::var("PATIOCNC_CURVE_LANG").is_ok() {
        i18n::set_language("pseudo");
        let why = crate::why::LOCKED;
        let e = curves::CurveCommandError::NotEditable(why);
        assert_eq!(e.to_string(), i18n::tr(why));
        assert_ne!(e.to_string(), why, "translated");
        let c = curves::CurveCommandError::Curve(crate::curve::CurveError::TooFewNodes);
        assert_eq!(c.to_string(), i18n::tr("A curve keeps at least two nodes"));
        assert_ne!(c.to_string(), "A curve keeps at least two nodes");
        return;
    }
    let exe = std::env::current_exe().expect("the test binary");
    let out = std::process::Command::new(&exe)
        .args([
            "--exact",
            "commands::tests::curve_commands::a_refused_curve_command_says_its_reason_in_the_language_in_use",
            "--nocapture",
        ])
        .env("PATIOCNC_CURVE_LANG", "pseudo")
        .output()
        .expect("the child ran");
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success() && log.contains("1 passed"), "{log}");
}

/// Make smooth on several nodes: one step for all of them, what cannot be smooth left alone, and no step for nothing.
#[test]
fn making_several_nodes_smooth_is_one_step() {
    // two curves with corners at nodes 1 and 2, open: an end has nothing to line up with
    let c = Contour::new([0.0, 0.0])
        .cubic([5.0, 5.0], [15.0, 5.0], [20.0, 0.0])
        .cubic([22.0, 8.0], [38.0, 8.0], [40.0, 0.0])
        .cubic([45.0, 6.0], [55.0, 6.0], [60.0, 0.0]);
    let mut d = doc();
    let id = curves::add_contour(&mut d, c).expect("adds").value;
    let steps = d.history().undo_len();
    let all: BTreeSet<usize> = (0..4).collect();
    let o = curves::make_smooth(&mut d, id, &all).expect("smooths");
    let now = curves::contour_of(&d, id).expect("a curve").clone();
    assert!(o.changed.any() && now.is_smooth(1) && now.is_smooth(2));
    assert_eq!(d.history().undo_len(), steps + 1);
    // they are smooth already: no step
    let o = curves::make_smooth(&mut d, id, &[1, 2].into_iter().collect()).expect("nothing to do");
    assert!(!o.changed.any() && o.value == 2);
    assert_eq!(d.history().undo_len(), steps + 1);
    // a locked shape is refused before anything is looked at
    edit_shapes(&mut d, None, &[id].into_iter().collect(), false, |l| {
        l.lock = true
    })
    .expect("locks");
    assert!(matches!(
        curves::make_smooth(&mut d, id, &all),
        Err(curves::CurveCommandError::NotEditable(_))
    ));
}
