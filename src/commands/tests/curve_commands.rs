//! CV2a increment 3: commands on native curve shapes, their undo, the edit-time point budget and the note on curves that
//! became polylines.
use super::*;
use crate::commands::curves;
use crate::curve::{Contour, Handle};
use crate::model::native::MAX_LOAD_POINTS;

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
fn a_locked_shape_or_a_polyline_is_refused() {
    let (mut d, id) = with_curve();
    curves::convert_to_polylines(&mut d, &[id].into_iter().collect()).expect("converts");
    let c = slot().with_node(1, [41.0, 0.0]).expect("moves");
    assert_eq!(
        curves::set_contour(&mut d, id, c.clone(), false),
        Err(curves::CurveCommandError::NotCurved)
    );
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
