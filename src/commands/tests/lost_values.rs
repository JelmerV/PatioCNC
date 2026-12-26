//! A drawn shape that loses the values it was drawn with, and nothing else, in an edit that did not ask for that: said once, when the
//! edit is done (`document::curves`).
use super::curve_nodes::shape;
use super::*;
use crate::commands::{curves, groups};
use crate::settings::{FieldValue, Values};
use crate::shapes::Drawing;
use crate::tools::{combine, corners, ShapeTool, ToolContext};
use std::collections::BTreeSet;

const VALUES: &str = "the values it was drawn with";
const CURVES: &str = "curved shape";

fn star() -> Drawing {
    Drawing::Polygon {
        centre: [60.0, 60.0],
        radius: 30.0,
        angle: std::f64::consts::FRAC_PI_2,
        corners: 5,
        ratio: Some(0.5),
    }
}

fn rect(radius: f64) -> Drawing {
    let (a, b) = ([20.0, 20.0], [90.0, 65.0]);
    Drawing::Rect { a, b, radius }
}

/// A document with `drawing`, turned by `deg`.
fn with(drawing: &Drawing, deg: f64) -> (Document, ObjectId) {
    let mut d = doc();
    let id = curves::add_drawn(&mut d, drawing).unwrap().value;
    if deg != 0.0 {
        modify::rotate(&mut d, &[id].into(), [60.0, 60.0], deg).unwrap();
    }
    assert_eq!(d.take_follow_note(), None);
    (d, id)
}

fn wider(b: [f64; 4], by: f64) -> [f64; 4] {
    [b[0], b[1], b[2] + by, b[3]]
}

#[test]
fn a_stretch_that_ends_the_values_is_said_when_the_drag_ends() {
    for drawing in [star(), rect(0.0), rect(6.0)] {
        for (deg, lost) in [(0.0, false), (30.0, true)] {
            let (mut d, id) = with(&drawing, deg);
            let one = Selection::from([id]);
            let orig = vec![(id, shape(&d, id).clone())];
            let b = shapes::bbox(&orig[0].1).unwrap();
            let drag = |d: &mut Document, by: f64| {
                modify::resize_drag(d, &one, &orig, b, wider(b, by)).unwrap();
                assert_eq!(d.take_follow_note(), None, "not during the drag");
            };
            drag(&mut d, 5.0);
            drag(&mut d, 9.0);
            d.end_continuous();
            let said = d.take_follow_note();
            assert_eq!(said.is_some(), lost, "{drawing:?} at {deg}: {said:?}");
            assert_eq!(shape(&d, id).primitive().is_none(), lost);
            assert!(said.is_none_or(|s| s.contains(VALUES)));
            assert_eq!(d.take_follow_note(), None, "once");
            // back where it began, or cancelled: nothing is lost
            d.undo(Scope::All).unwrap();
            drag(&mut d, 5.0);
            drag(&mut d, 0.0);
            d.end_continuous();
            assert_eq!(d.take_follow_note(), None);
            drag(&mut d, 5.0);
            d.cancel_continuous();
            assert_eq!(d.take_follow_note(), None);
        }
    }
}

#[test]
fn a_group_that_is_stretched_says_it_too() {
    let (mut d, id) = with(&star(), 30.0);
    let other = curves::add_drawn(&mut d, &rect(0.0)).unwrap().value;
    let both = Selection::from([id, other]);
    assert!(groups::group(&mut d, &both).is_ok());
    let (sel, start) = (d.selection().clone(), d.data().clone());
    let b = crate::parts::regroup::bbox(&start, &sel).unwrap();
    groups::resize_drag(&mut d, &start, &sel, b, wider(b, 20.0)).unwrap();
    assert_eq!(d.take_follow_note(), None);
    d.end_continuous();
    let said = d.take_follow_note().unwrap_or_default();
    assert!(
        said.starts_with("1 drawn shape became a plain path"),
        "{said}"
    );
}

fn commit(d: &mut Document, tool: &dyn ShapeTool, sel: &Selection, v: &Values) -> Option<String> {
    d.set_selection(sel.clone());
    let plan = tool.plan(&ToolContext::of(d), v).unwrap();
    crate::commands::tools::commit(d, &plan).unwrap();
    d.take_follow_note()
}

#[test]
fn a_design_tool_that_ends_the_values_says_it_unless_the_curves_are_said() {
    let mut v = Values::defaults(corners::DESCRIPTOR.fields);
    let ctx = crate::settings::FieldContext::default();
    v.set(corners::RADIUS, FieldValue::Length(2.0), &ctx)
        .unwrap();
    let (mut d, id) = with(&star(), 0.0);
    crate::commands::run(&mut d, None, |d| {
        d.loops.iter_mut().for_each(|l| l.name = "Sun".into())
    })
    .unwrap();
    let said = commit(&mut d, &corners::CORNERS_TOOL, &[id].into(), &v).unwrap_or_default();
    assert_eq!(said.matches(VALUES).count(), 1, "{said}");
    assert!(said.starts_with("\"Sun\" became a plain path"), "{said}");
    // a star and a rounded rectangle combined: the curves of the one, the values of the other
    let v = Values::defaults(combine::DESCRIPTOR.fields);
    for (second, curves, values) in [(rect(6.0), 1, 1), (rect(0.0), 0, 1)] {
        let (mut d, id) = with(&star(), 0.0);
        let second = curves::add_drawn(&mut d, &second).unwrap().value;
        let sel = Selection::from([id, second]);
        let said = commit(&mut d, &combine::COMBINE, &sel, &v).unwrap_or_default();
        let count = (said.matches(CURVES).count(), said.matches(VALUES).count());
        assert_eq!(count, (curves, values), "{said}");
    }
}

#[test]
fn what_the_person_asked_for_is_not_said() {
    type Edit = fn(&mut Document, ObjectId);
    let edits: [Edit; 5] = [
        |d, id| {
            let c = curves::contour_of(d, id).unwrap();
            let c = c.with_node(1, [5.0, 5.0]).unwrap();
            curves::set_contour(d, id, c, true).unwrap();
            d.end_continuous();
        },
        |d, id| {
            curves::delete_nodes(d, id, &BTreeSet::from([1]), false).unwrap();
        },
        |d, id| {
            curves::break_at_node(d, id, 1).unwrap();
        },
        |d, id| {
            curves::convert_to_paths(d, &[id].into()).unwrap();
        },
        |d, id| {
            curves::convert_to_polylines(d, &[id].into()).unwrap();
        },
    ];
    for (k, edit) in edits.into_iter().enumerate() {
        for drawing in [star(), rect(6.0)] {
            let (mut d, id) = with(&drawing, 0.0);
            edit(&mut d, id);
            assert!(shape(&d, id).primitive().is_none());
            assert_eq!(d.take_follow_note(), None, "edit {k}");
        }
    }
    // the conversions of a shape in a group as well
    for convert in [curves::convert_to_paths, curves::convert_to_polylines] {
        let (mut d, id) = with(&star(), 0.0);
        let other = curves::add_drawn(&mut d, &rect(0.0)).unwrap().value;
        assert!(groups::group(&mut d, &[id, other].into()).is_ok());
        let sel = d.selection().clone();
        assert_eq!(convert(&mut d, &sel).unwrap().value, 2);
        assert_eq!(d.take_follow_note(), None);
    }
}

/// What a shape lost while its group was open was asked for or said there. Closing the group says only what closing does.
#[test]
fn closing_a_group_does_not_say_again_what_was_lost_in_it() {
    type Edit = fn(&mut Document, ObjectId);
    let edits: [(Edit, bool); 2] = [
        (
            |d, id| {
                curves::delete_nodes(d, id, &BTreeSet::from([1]), false).unwrap();
            },
            false,
        ),
        (
            |d, id| {
                let orig = vec![(id, shape(d, id).clone())];
                let b = shapes::bbox(&orig[0].1).unwrap();
                modify::resize_drag(d, &[id].into(), &orig, b, wider(b, 9.0)).unwrap();
                d.end_continuous();
            },
            true,
        ),
    ];
    for (edit, said) in edits {
        for nested in [false, true] {
            let (mut d, id) = with(&star(), 30.0);
            let mut sel = Selection::from([id]);
            for k in 0..=usize::from(nested) {
                let x = 200.0 * (k + 1) as f64;
                let (a, b) = ([x, 0.0], [x + 9.0, 9.0]);
                let other = Drawing::Rect { a, b, radius: 0.0 };
                sel.insert(curves::add_drawn(&mut d, &other).unwrap().value);
                assert!(groups::group(&mut d, &sel).is_ok());
                sel = d.selection().clone();
            }
            // opens the group, and the one in it
            let open = |d: &Document, at| {
                let mut file = d.file().clone();
                file.data = crate::parts::edit_session(d.data(), at).unwrap();
                Document::new(file, String::new())
            };
            let at = *sel.first().unwrap();
            let mut outer = open(&d, at);
            if nested {
                let next = outer.data().instances[0].id;
                let mut inner = open(&outer, next);
                edit(&mut inner, id);
                assert_eq!(inner.take_follow_note().is_some(), said);
                super::super::parts::commit_session(&mut outer, next, "In", inner.data()).unwrap();
            } else {
                edit(&mut outer, id);
                assert_eq!(outer.take_follow_note().is_some(), said);
            }
            assert_eq!(outer.take_follow_note(), None, "nested {nested}");
            super::super::parts::commit_session(&mut d, at, "Out", outer.data()).unwrap();
            assert_eq!(d.take_follow_note(), None, "nested {nested}");
            let shapes = d.data().parts.iter().flat_map(|p| &p.loops);
            let mut now = shapes.filter(|l| l.id == id);
            assert!(now.next().unwrap().primitive().is_none());
        }
    }
}
