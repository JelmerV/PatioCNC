//! Edit points on a letter of a text, a plate of a box and a part of a fitted set, and what the settings of that set do afterwards;
//! every reason not to edit or convert a shape names a way that works.
use super::curve_nodes::{one_step, put_tabs, shape, tab_places};
use super::*;
use crate::commands::curves::{self, CurveCommandError};
use crate::commands::fit_joints::{fit_selection, FitParams, SetGroup};
use crate::commands::{generate, groups, project};
use crate::curve::primitive::PrimitiveValue;
use crate::curve::SegType;
use crate::fit_joints::Fit;
use crate::model::{ShapeGroup, TextSpec};
use crate::settings::{FieldContext, FieldValue, Values};
use crate::shapes::LiftError;
use crate::text::{relay_group, shape_path, RelayFont};
use crate::tools::{boxes, fingers, ShapeTool, ToolContext};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Set {
    Text,
    Box,
    Fitted,
    /// A fitted set of curve shapes.
    Curves,
}

const SETS: [Set; 4] = [Set::Text, Set::Box, Set::Fitted, Set::Curves];

/// How far (mm) a node is moved: enough for the generators to see it, and too little for that in a set of polylines.
const MOVES: [f64; 2] = [2.0, 0.002];

fn stock(t: f64) -> Document {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.t = t;
    f.data.stock.w = 900.0;
    f.data.stock.h = 900.0;
    Document::new(f, String::new())
}

fn plates() -> Document {
    let mut d = stock(12.0);
    let mut v = Values::defaults(boxes::FIELDS);
    for (k, mm) in [
        (boxes::WIDTH, 120.0),
        (boxes::DEPTH, 80.0),
        (boxes::HEIGHT, 100.0),
        (boxes::FINGER, 24.0),
    ] {
        v.set(k, FieldValue::Length(mm), &FieldContext::default())
            .unwrap();
    }
    v.set(
        boxes::CUT,
        FieldValue::Bool(false),
        &FieldContext::default(),
    )
    .unwrap();
    let plan = boxes::BOX.plan(&ToolContext::of(&d), &v).unwrap();
    crate::commands::tools::commit(&mut d, &plan).unwrap();
    d
}

/// A set of the kind on the drawing, its second shape cut by an operation with a tab placed on it by hand. For a text the shape it
/// follows comes last.
fn made(kind: Set) -> (Document, ObjectId) {
    let mut d = match kind {
        Set::Text => {
            let mut d = stock(12.0);
            crate::commands::run(&mut d, None, |d| {
                let mut letter = shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, None);
                letter.grp = Some(7);
                let source = shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None);
                d.loops = vec![letter, source];
                crate::ids::normalize(d);
                let source = d.loops[1].id;
                let font = "Inter SemiBold";
                let spec = serde_json::json!({
                    "content": "HELLO", "font": font, "size": 8.0, "spacing": 0.0, "align": "Left", "flow": "Shape",
                    "path": shape_path(&d.loops, &[], source).unwrap(), "path_src": source
                });
                let spec: TextSpec = serde_json::from_value(spec).unwrap();
                d.groups.push(ShapeGroup {
                    id: 7,
                    name: "Text: HELLO".into(),
                    locked: false,
                    text: Some(spec),
                    linked: None,
                    generated: None,
                });
                let (data, index) = font_of(font);
                let font = RelayFont::Outline {
                    data: &data,
                    index,
                    label: font,
                };
                relay_group(d, 7, font, "HELLO", None).unwrap();
            })
            .unwrap();
            d
        }
        Set::Box => plates(),
        Set::Fitted | Set::Curves => {
            let mut d = plates();
            crate::commands::run(&mut d, None, |d| {
                for l in &mut d.loops {
                    l.grp = None;
                    if kind == Set::Curves {
                        l.lift_native().unwrap();
                    }
                }
                d.groups.clear();
            })
            .unwrap();
            let all: Selection = d.data().loops.iter().map(|l| l.id).collect();
            let p = FitParams {
                groups: vec![SetGroup {
                    fit: Fit::Snug,
                    ..SetGroup::default()
                }],
                ..FitParams::default()
            };
            fit_selection(&mut d, &all, &p).unwrap().value.unwrap();
            d
        }
    };
    let id = members(&d)[1].id;
    crate::commands::add_operation(&mut d, &[id].into(), crate::opkind::OpKind::Outside).unwrap();
    let on = shapes::points(shape(&d, id))[3];
    put_tabs(&mut d, 0, id, &[on]);
    (d, id)
}

fn font_of(name: &str) -> (Vec<u8>, u32) {
    use crate::generators::{Assets, FontData, Fonts};
    match Fonts.font(name).expect("a font") {
        FontData::Outline { bytes, index } => (bytes.to_vec(), index),
        FontData::Line(_) => panic!("an outline font"),
    }
}

fn members(d: &Document) -> Vec<LoopData> {
    let d = d.data();
    let key = d.groups[0].id;
    let own = d.loops.iter().filter(|l| l.grp == Some(key));
    own.cloned().collect()
}

/// Changes what the set follows: the thickness of the stock, or the shape the text goes along. What it had to say.
fn change_settings(d: &mut Document, kind: Set) -> Option<String> {
    if kind == Set::Text {
        let source = d.data().loops.last().unwrap().id;
        crate::commands::translate_selection(d, &[source].into(), 0.0, 9.0).unwrap();
        return d.take_follow_note();
    }
    let mut s = d.data().stock.clone();
    s.t = if s.t == 12.0 { 9.0 } else { 12.0 };
    project::set_stock(d, s, false).unwrap().value
}

fn move_node(d: &mut Document, id: ObjectId, by: f64) {
    let l = curves::shape_to_edit(d, id).unwrap();
    let c = l.native().unwrap().contour();
    let [x, y] = c.node(1).unwrap();
    let c = c.with_node(1, [x + by, y + by]).unwrap();
    curves::set_contour(d, id, c, false).unwrap();
}

/// The member as the settings must leave it: its outline, its curve, its operations and its tabs.
fn kept(d: &Document, id: ObjectId) -> (LoopData, Vec<[f64; 2]>) {
    let l = shape(d, id).clone();
    (LoopData { grp: None, ..l }, tab_places(d, 0, id))
}

#[test]
fn a_member_that_nobody_changed_follows_its_settings() {
    for kind in SETS {
        let (mut d, id) = made(kind);
        assert_eq!(why::edit_points(d.data(), shape(&d, id)), None, "{kind:?}");
        // looking changes nothing
        let (before, steps) = (d.data().clone(), d.history().undo_len());
        let l = curves::shape_to_edit(&d, id).unwrap();
        assert_eq!(why::curve_segments(d.data(), Some(id), 1), None);
        let c = l.native().unwrap().contour().clone();
        curves::set_contour(&mut d, id, c, false).unwrap();
        assert_eq!((d.data(), d.history().undo_len()), (&before, steps));
        let was = members(&d);
        assert_eq!(change_settings(&mut d, kind), None, "{kind:?}");
        let is = members(&d);
        assert_eq!(was.len(), is.len());
        let others = was.iter().zip(&is).filter(|(a, b)| a.pts != b.pts);
        let n = others.count();
        assert!(
            n > 1 && is[1].pts != was[1].pts,
            "{kind:?}: {n} of {}",
            is.len()
        );
    }
}

#[test]
fn a_member_whose_points_were_edited_stays_as_it_is_when_the_settings_change() {
    for kind in SETS {
        for by in MOVES {
            if matches!(kind, Set::Fitted | Set::Curves) && by < 0.01 {
                continue; // less than the rounding of a set that was turned: see the next test
            }
            let (mut d, id) = made(kind);
            let before = shape(&d, id).clone();
            one_step(&mut d, |d| move_node(d, id, by));
            assert!(shape(&d, id).is_native());
            assert_eq!(
                shape(&d, id).grp,
                before.grp,
                "{kind:?}: in its set until then"
            );
            assert_eq!(
                (shape(&d, id).ops.len(), tab_places(&d, 0, id).len()),
                (1, 1)
            );
            changed_by_hand(&mut d, id, kind);
        }
    }
}

/// The settings change, twice: the member `id` stays, with a note once. The other plates of a box follow; the other letters and parts
/// stay with it.
#[track_caller]
fn changed_by_hand(d: &mut Document, id: ObjectId, kind: Set) {
    let (mine, others) = (kept(d, id), members(d));
    let said = change_settings(d, kind).unwrap_or_default();
    let want = match kind {
        Set::Text => "no longer follows the shape",
        Set::Box => "1 plate of the box was changed by hand",
        Set::Fitted | Set::Curves => "was changed since it was fitted",
    };
    assert!(said.contains(want), "{kind:?}: {said}");
    assert_eq!(kept(d, id), mine, "{kind:?}");
    for l in others.iter().filter(|l| l.id != id) {
        assert_eq!(shape(d, l.id).pts != l.pts, kind == Set::Box, "{kind:?}");
    }
    assert_eq!(change_settings(d, kind), None, "{kind:?}: said once");
    assert_eq!(kept(d, id), mine, "{kind:?}");
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    assert_eq!(kept(d, id), mine);
    assert_eq!(members(d), others);
}

/// A change of a node or a segment that moves no point, or only opens the outline, is a change by hand as well.
#[test]
fn a_change_that_moves_no_point_is_not_overwritten() {
    let one = BTreeSet::from([1]);
    for kind in SETS {
        let (mut d, id) = made(kind);
        one_step(&mut d, |d| {
            let l = curves::shape_to_edit(d, id).unwrap();
            let c = l.native().unwrap().contour().with_closed(false).unwrap();
            curves::set_contour(d, id, c, false).unwrap();
        });
        changed_by_hand(&mut d, id, kind);
        if matches!(kind, Set::Fitted | Set::Curves) {
            continue;
        }
        let (mut d, id) = made(kind);
        one_step(&mut d, |d| {
            curves::set_seg_kinds(d, id, &one, SegType::Cubic).unwrap()
        });
        changed_by_hand(&mut d, id, kind);
    }
    // a fitted set takes a change smaller than the rounding of its moves for no change, of points and of curves alike
    let (mut d, id) = made(Set::Fitted);
    move_node(&mut d, id, 0.002);
    assert_eq!(change_settings(&mut d, Set::Fitted), None);
    let (mut d, id) = made(Set::Fitted);
    crate::commands::drawing::edit_points(&mut d, id, false, |l| l.pts.moving()[2] += 2).unwrap();
    assert_eq!(change_settings(&mut d, Set::Fitted), None);
}

/// Without its last side a part has every point it had, and is open: only that says that it was changed.
#[test]
fn a_fitted_part_without_its_last_side_is_changed_by_hand() {
    for kind in [Set::Fitted, Set::Curves] {
        let (mut d, id) = made(kind);
        let points = shape(&d, id).pts.clone();
        let last = curves::shape_to_edit(&d, id).unwrap();
        let last = last.native().unwrap().contour().segs.len() - 1;
        curves::delete_segment(&mut d, id, last).unwrap();
        let l = shape(&d, id);
        assert!(
            l.pts == points && !l.closed() && l.grp.is_some(),
            "{kind:?}"
        );
        changed_by_hand(&mut d, id, kind);
    }
}

/// A plate cut in two leaves the box with both pieces, and the other plates follow.
#[test]
fn a_plate_cut_in_two_leaves_the_box() {
    let (mut d, id) = made(Set::Box);
    curves::break_at_node(&mut d, id, 0).unwrap();
    let pieces = curves::break_at_node(&mut d, id, 5).unwrap().value;
    assert_eq!(pieces.len(), 2);
    changed_by_hand(&mut d, id, Set::Box);
    assert!(change_settings(&mut d, Set::Box).is_some());
    assert!(pieces.iter().all(|p| shape(&d, *p).grp.is_none()));
}

/// Edit text on letters that were edited takes them for outlines, however small the edit was (`text::fit_affine`).
#[test]
fn edited_letters_are_not_taken_for_the_text_as_it_was_set() {
    let (mut d, id) = made(Set::Text);
    let as_set = members(&d);
    let now = |d: &Document| {
        let now = members(d);
        crate::text::fit_affine(&as_set, &now.iter().collect::<Vec<_>>()).is_some()
    };
    assert!(now(&d));
    move_node(&mut d, id, 0.002);
    assert!(!now(&d));
}

/// Convert to curve, Convert to path and a typed value are refused on a member; what the reason says gives a shape that takes them.
#[test]
fn the_reason_on_a_member_names_a_way_that_works() {
    for kind in SETS {
        let (mut d, id) = made(kind);
        let why = why::made_from_settings(d.data(), shape(&d, id)).unwrap();
        d.set_selection([id].into());
        let ctx = ToolContext::of(&d);
        assert_eq!(
            (why::to_curve(&ctx), why::to_path(&ctx)),
            (Some(why), Some(why))
        );
        let wider = PrimitiveValue::Width(20.0);
        let typed = curves::set_primitive_value(&mut d, &[id].into(), wider, false);
        assert_eq!(typed.err(), Some(CurveCommandError::NotEditable(why)));
        let refused = curves::convert_to_curves(&mut d, &[id].into(), None).unwrap();
        let of: Vec<_> = refused.value.refused.iter().map(|r| r.why).collect();
        // (one that is a curve already has nothing to convert)
        let converts = kind != Set::Curves;
        assert_eq!((refused.value.shapes, of), (0, vec![why; converts.into()]));
        let editable = if kind == Set::Text {
            assert!(why.contains("use To outlines on the text"), "{why}");
            let key = shape(&d, id).grp.unwrap();
            generate::text_to_outlines(&mut d, key).unwrap();
            id
        } else {
            assert!(why.contains("duplicate it and change the copy"), "{why}");
            let done = groups::duplicate_independent(&mut d, &[id].into(), [0.0; 2]);
            assert!(done.is_ok());
            *d.selection().iter().next().unwrap()
        };
        assert_eq!(why::made_from_settings(d.data(), shape(&d, editable)), None);
        let done = curves::convert_to_curves(&mut d, &[editable].into(), None);
        assert_eq!(
            done.unwrap().value.shapes,
            usize::from(converts),
            "{kind:?}"
        );
        move_node(&mut d, editable, 2.0);
    }
}

/// Convert to path makes an ordinary outline of a shape whose finger joint can still be changed, as the reasons say, and of one whose
/// fillet can, which is a curve to edit without that.
#[test]
fn a_live_fillet_or_finger_joint_becomes_an_ordinary_outline() {
    let mut d = stock(6.0);
    let rect = shapes::new_rect([0.0, 0.0], [90.0, 60.0], 0.0, None);
    let fingered = modify::add_shape(&mut d, rect).unwrap().value;
    d.set_selection([fingered].into());
    let v = Values::defaults(fingers::DESCRIPTOR.fields);
    let plan = fingers::FINGERS.plan(&ToolContext::of(&d), &v).unwrap();
    crate::commands::tools::commit(&mut d, &plan).unwrap();
    let fingered = *d.selection().iter().next().unwrap();
    let l = shapes::new_poly(&[[0.0, 80.0], [40.0, 83.0], [37.0, 110.0]], true, None).unwrap();
    let filleted = modify::add_shape(&mut d, l).unwrap().value;
    d.set_selection([filleted].into());
    let corners = &crate::tools::corners::CORNERS_TOOL;
    let v = Values::defaults(crate::tools::corners::DESCRIPTOR.fields);
    let plan = corners.plan(&ToolContext::of(&d), &v).unwrap();
    crate::commands::tools::commit(&mut d, &plan).unwrap();
    for (id, e) in [(fingered, Some(LiftError::Fingers)), (filleted, None)] {
        assert_eq!(shape(&d, id).keeps_polyline(), e);
        let why = e.as_ref().map(LiftError::why);
        assert!(why.is_none_or(|w| w.contains("use Convert to path first")));
        let one = Selection::from([id]);
        assert_eq!(why::curve_close(d.data(), &one), why);
        d.set_selection(one.clone());
        assert_eq!(why::to_path(&ToolContext::of(&d)), None);
        let pts = shape(&d, id).pts.clone();
        one_step(&mut d, |d| curves::convert_to_paths(d, &one).unwrap());
        assert_eq!(shape(&d, id).pts, pts);
        assert_eq!(why::curve_close(d.data(), &one), None);
        let done = curves::convert_to_curves(&mut d, &one, None).unwrap();
        assert_eq!(done.value.shapes, usize::from(e.is_some()));
        assert!(shape(&d, id).fillet().is_none());
    }
}
