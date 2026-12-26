//! The drawing tools make curve shapes that know what they were drawn as (curves everywhere AC2a), by mouse and typed; Convert to
//! curve and Convert to path; Edit points on a polyline (decision AD2).
use super::*;
use crate::app::actions::{action, ActionId};
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes::{self, Drawing, DrawnAs};
use patiocnc_core::tools::{corners, to_curve};

const NONE: Modifiers = Modifiers::NONE;

impl Rig {
    fn tool(mode: Mode) -> Self {
        let mut r = Rig::new();
        r.app.canvas.shapes.circle_mode = false;
        r.app.choose_tool(mode);
        r
    }
    #[track_caller]
    fn one(&self) -> &LoopData {
        let l = &self.app.doc.data().loops;
        assert_eq!(l.len(), 1, "one shape");
        &l[0]
    }
    fn undo_steps(&self) -> usize {
        self.app.doc.history().undo_len()
    }
    /// Types each value in its field of the panel.
    fn type_values(&mut self, values: &[&str]) {
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                self.key(Key::Tab);
            }
            self.frame(vec![Event::Text((*v).into())]);
        }
    }
    /// The one shape is `drawing`, selected, made in one step that Undo takes away and Redo brings back.
    fn assert_drew(&mut self, drawing: &Drawing, steps: usize) {
        let l = self.one().clone();
        let mut want = drawing.shape().expect("draws");
        assert!(l.is_native());
        assert_eq!(l.primitive(), want.primitive());
        (want.id, want.lay) = (l.id, l.lay);
        assert_eq!(l, want);
        assert_eq!(self.app.doc.selection(), &Selection::from([l.id]));
        assert_eq!(self.undo_steps(), steps + 1, "one step");
        self.app.do_undo();
        assert!(self.app.doc.data().loops.is_empty());
        self.app.do_redo();
        assert_eq!(self.one(), &l);
    }
    fn act_on(&mut self, id: ObjectId, action: ActionId) {
        self.app.doc.set_selection(Selection::from([id]));
        let ctx = self.ctx.clone();
        self.app.run_action(&ctx, action);
    }
    fn said(&self) -> String {
        self.app.ui.error.clone().unwrap_or_default()
    }
}

fn rounded(radius: f64) -> Drawing {
    let (a, b) = ([20.0, 30.0], [80.0, 70.0]);
    Drawing::Rect { a, b, radius }
}

#[test]
fn a_dragged_shape_is_the_curve_shape_the_preview_showed() {
    let polygon = |ratio| Drawing::Polygon {
        centre: [20.0, 30.0],
        radius: 40.0,
        angle: 0.0,
        corners: 5,
        ratio,
    };
    let ellipse = Drawing::Ellipse {
        a: [20.0, 30.0],
        b: [80.0, 70.0],
    };
    for (mode, drawing) in [
        (Mode::Rect, rounded(0.0)),
        (Mode::Rect, rounded(6.0)),
        (Mode::Ellipse, ellipse),
        (Mode::Polygon, polygon(None)),
        (Mode::Polygon, polygon(Some(0.4))),
    ] {
        let mut r = Rig::tool(mode);
        let o = &mut r.app.canvas.shapes;
        if let Drawing::Rect { radius, .. } = &drawing {
            (o.rounded_rectangles, o.rect_radius) = (*radius > 0.0, *radius);
        }
        if let Drawing::Polygon { ratio, .. } = &drawing {
            (o.poly_sides, o.poly_star) = (5.0, ratio.is_some());
            o.poly_inner = 40.0;
        }
        let steps = r.undo_steps();
        let to = if mode == Mode::Polygon {
            [60.0, 30.0]
        } else {
            [80.0, 70.0]
        };
        let kind = crate::canvas::draw::draw_kind(&r.app).expect("drags");
        let keys = crate::canvas::snap::Keys::default();
        let shown = crate::canvas::draw::evaluate(&r.app, kind, [20.0, 30.0], to, keys);
        assert_eq!(shown.drawing, Some(drawing.clone()));
        r.drag_with(at(20.0, 30.0), at(to[0], to[1]), NONE);
        assert_eq!(r.app.canvas.mode, Mode::Select);
        r.assert_drew(&drawing, steps);
    }
}

#[test]
fn esc_ends_a_drag_and_a_typed_shape_without_drawing() {
    for mode in [Mode::Rect, Mode::Ellipse, Mode::Polygon] {
        let mut r = Rig::tool(mode);
        let steps = r.undo_steps();
        r.drag_to(at(20.0, 30.0), at(80.0, 70.0));
        r.esc();
        r.release(at(80.0, 70.0));
        assert!(r.app.doc.data().loops.is_empty(), "{mode:?}");
        let mut r = Rig::tool(mode);
        r.frame(vec![Event::PointerMoved(at(10.0, 10.0))]);
        r.type_values(&["20", "30", "40", "40"]);
        assert!(r.app.canvas.dyn_in.is_some());
        r.esc();
        assert!(r.app.canvas.dyn_in.is_none());
        assert!(r.app.doc.data().loops.is_empty(), "{mode:?}");
        assert_eq!(r.undo_steps(), steps);
    }
}

#[test]
fn typed_values_draw_the_same_curve_shapes() {
    let half = std::f64::consts::FRAC_PI_2;
    let star = Drawing::Polygon {
        centre: [50.0, 50.0],
        radius: 20.0,
        angle: half,
        corners: 5,
        ratio: Some(0.5),
    };
    for (mode, values, drawing) in [
        (Mode::Rect, ["20", "30", "60", "40"], rounded(6.0)),
        (
            Mode::Ellipse,
            ["20", "30", "60", "40"],
            Drawing::Ellipse {
                a: [20.0, 30.0],
                b: [80.0, 70.0],
            },
        ),
        (Mode::Polygon, ["50", "50", "20", "90"], star),
    ] {
        let mut r = Rig::tool(mode);
        let o = &mut r.app.canvas.shapes;
        (o.rounded_rectangles, o.rect_radius) = (true, 6.0);
        (o.poly_star, o.poly_sides, o.poly_inner) = (true, 5.0, 50.0);
        let steps = r.undo_steps();
        r.frame(vec![Event::PointerMoved(at(10.0, 10.0))]);
        r.type_values(&values);
        // what is shown while typing is the shape Enter makes
        let zero = r.app.doc.data().stock.work_zero_xy();
        let shown = crate::dynin::preview(&r.app, [10.0, 10.0], zero).expect("shown");
        let mut made = shapes::points(&drawing.shape().expect("draws"));
        made.push(made[0]);
        assert_eq!(shown, vec![made], "{mode:?}");
        r.key(Key::Enter);
        r.assert_drew(&drawing, steps);
    }
}

#[test]
fn the_line_tool_draws_a_curve_shape_of_straight_lines() {
    let mut r = Rig::tool(Mode::Line);
    let steps = r.undo_steps();
    for p in [at(10.0, 20.0), at(40.0, 20.0), at(40.0, 60.0)] {
        r.click(p);
    }
    r.key(Key::Enter);
    let points = vec![[10.0, 20.0], [40.0, 20.0], [40.0, 60.0]];
    let line = Drawing::Line {
        points,
        closed: false,
    };
    r.assert_drew(&line, steps);
    assert_eq!(shapes::points(r.one()).len(), 3);
    // typed: the first point, then a length and an angle
    let mut r = Rig::tool(Mode::Line);
    r.frame(vec![Event::PointerMoved(at(10.0, 10.0))]);
    r.type_values(&["10", "20"]);
    r.key(Key::Enter);
    r.frame(vec![]);
    r.type_values(&["30", "0"]);
    r.key(Key::Enter);
    r.frame(vec![]);
    r.key(Key::Enter);
    let b = shapes::bbox(r.one()).expect("a line");
    assert_eq!(b, [10.0, 20.0, 40.0, 20.0]);
    let row = &patiocnc_core::objects::rows(r.app.doc.data())[0];
    assert_eq!(row.label, "Line 1");
}

/// A shape resized by its handle on the drawing stays what it was drawn as: a rounded rectangle keeps its corner radius.
#[test]
fn a_handle_resizes_a_drawn_shape_and_keeps_its_values() {
    let mut r = Rig::tool(Mode::Rect);
    let o = &mut r.app.canvas.shapes;
    (o.rounded_rectangles, o.rect_radius) = (true, 6.0);
    r.drag_with(at(20.0, 30.0), at(80.0, 70.0), NONE);
    let steps = r.undo_steps();
    r.drag_with(at(80.0, 50.0), at(110.0, 50.0), NONE);
    r.app.doc.end_continuous();
    let b = shapes::bbox(r.one()).expect("a box");
    assert!((b[2] - b[0] - 90.0).abs() < 0.6, "{b:?}");
    let rect = shapes::drawn_as(r.one());
    assert!(matches!(rect, Some(DrawnAs::Rect { radius, upright: true }) if radius == 6.0));
    assert_eq!(r.undo_steps(), steps + 1);
}

#[test]
fn convert_to_curve_and_to_path_say_what_they_did() {
    let mut r = Rig::new();
    let id = r.rect([20.0, 30.0], [80.0, 70.0]);
    let why = |r: &Rig, id: ActionId| (action(id).why)(&r.app);
    r.app.doc.sel_mut().clear();
    assert!(why(&r, ActionId::CurveFromPolyline).is_some());
    assert!(why(&r, ActionId::CurveToPath).is_some());
    r.app.doc.set_selection(Selection::from([id]));
    assert_eq!(why(&r, ActionId::CurveFromPolyline), None);
    // its values go one way only: a legacy rectangle has them, and is no curve
    let points = r.points(id);
    let steps = r.undo_steps();
    assert!(r.app.apply_shape_tool(to_curve::DESCRIPTOR.id));
    assert_eq!(r.undo_steps(), steps + 1);
    assert!(r.one().is_native());
    assert_eq!(r.points(id), points, "no point moved");
    // done: the reason it is grey now
    assert!(why(&r, ActionId::CurveFromPolyline).is_some());
    // a drawn one becomes a plain path, with the same outline
    let mut r = Rig::tool(Mode::Rect);
    let o = &mut r.app.canvas.shapes;
    (o.rounded_rectangles, o.rect_radius) = (true, 6.0);
    r.drag_with(at(20.0, 30.0), at(80.0, 70.0), NONE);
    let l = r.one().clone();
    assert_eq!(why(&r, ActionId::CurveToPath), None);
    r.act_on(l.id, ActionId::CurveToPath);
    assert_eq!(shapes::drawn_as(r.one()), None);
    assert_eq!(r.one().pts, l.pts);
    assert!(r.said().starts_with("1 shape is a plain path"));
    assert!(why(&r, ActionId::CurveToPath).is_some());
    r.app.do_undo();
    assert_eq!(r.one(), &l);
}

/// Recognising finds the circle in a polyline, and says how far the new outline may be from the old one.
#[test]
fn convert_to_curve_recognises_a_circle_when_asked() {
    let mut r = Rig::new();
    let round = shapes::points(&shapes::new_circle([50.0, 50.0], 20.0, None));
    let polyline = shapes::new_poly(&round, true, None).expect("a polyline");
    r.app.add_loop(polyline);
    let id = r.one().id;
    r.app.doc.set_selection(Selection::from([id]));
    let set = [
        (to_curve::RECOGNISE, FieldValue::Bool(true)),
        (to_curve::TOLERANCE, FieldValue::Length(0.05)),
    ];
    assert!(r.app.apply_shape_tool_with(to_curve::DESCRIPTOR.id, &set));
    let c = contour_of(&r.app.doc, id).expect("a curve");
    assert!(c.segs.len() <= 4, "{c:?}");
    assert!(!c.only_lines());
    let bound = r.one().native().and_then(|n| n.error_bound());
    assert!(bound.is_some_and(|b| b > 0.0 && b <= 0.06), "{bound:?}");
}

#[test]
fn edit_points_on_a_polyline_changes_it_with_the_first_edit_only() {
    let mut r = Rig::new();
    let id = r.rect([20.0, 30.0], [80.0, 70.0]);
    let (was, steps) = (r.one().clone(), r.undo_steps());
    r.app.doc.set_selection(Selection::from([id]));
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.canvas.node_edit, Some(id));
    // looking and picking: nothing changes
    r.click(at(80.0, 70.0));
    assert_eq!(r.app.canvas.node_sel.len(), 1);
    r.frame(vec![]);
    assert_eq!((r.one(), r.undo_steps()), (&was, steps));
    // the first edit makes it a curve and moves the corner, in one step
    r.drag_with(at(80.0, 70.0), at(90.0, 75.0), NONE);
    r.app.doc.end_continuous();
    assert_eq!(r.undo_steps(), steps + 1);
    let c = contour_of(&r.app.doc, id).expect("a curve");
    assert!(c.only_lines() && c.node_count() == 4);
    let node = |p: [f64; 2]| (0..4).filter_map(|n| c.node(n)).any(|q| q == p);
    assert!(node([90.0, 75.0]) && node([20.0, 30.0]), "{c:?}");
    assert_eq!(r.one().rc, None);
    r.app.do_undo();
    assert_eq!(r.one(), &was);
    // and Esc, without an edit, leaves it as it was
    r.esc();
    assert_eq!((r.one(), r.undo_steps()), (&was, steps));
}

/// A letter is made from the text: its points stay closed, with the reason, and the drawing as it was.
#[test]
fn edit_points_refuses_a_shape_made_from_settings() {
    let mut r = Rig::new();
    let id = r.rect([20.0, 30.0], [80.0, 70.0]);
    r.app.edit(None, |d| {
        let text = serde_json::json!({"content": "I", "font": "Inter", "size": 9.0, "spacing": 0.0, "align": "Left"});
        d.loops[0].grp = Some(77);
        d.groups.push(patiocnc_core::model::ShapeGroup {
            id: 77,
            name: "Sign".into(),
            locked: false,
            text: Some(serde_json::from_value(text).expect("a text")),
            linked: None,
            generated: None,
        });
    });
    let was = r.app.doc.data().clone();
    r.app.doc.set_selection(Selection::from([id]));
    r.app.choose_tool(Mode::Node);
    assert_eq!(r.app.canvas.node_edit, None);
    assert!(r.said().starts_with("It is made from the settings"));
    assert!((action(ActionId::CurveFromPolyline).why)(&r.app).is_some());
    assert_eq!(r.app.doc.data(), &was);
}

/// Fillet on the corner picked in Edit points rounds that corner of a drawn rectangle, and no other.
#[test]
fn fillet_rounds_the_corner_picked_on_a_drawn_rectangle() {
    let mut r = Rig::tool(Mode::Rect);
    r.drag_with(at(20.0, 30.0), at(80.0, 70.0), NONE);
    let id = r.one().id;
    r.app.choose_tool(Mode::Node);
    r.click(at(80.0, 70.0));
    assert_eq!(r.app.canvas.node_sel.len(), 1);
    let size = [(corners::RADIUS, FieldValue::Length(8.0))];
    assert!(r.app.apply_shape_tool_with(corners::DESCRIPTOR.id, &size));
    let p = r.points(id);
    assert!(!p.contains(&[80.0, 70.0]), "rounded");
    for corner in [[20.0, 30.0], [80.0, 30.0], [20.0, 70.0]] {
        assert!(p.contains(&corner), "{corner:?} stays");
    }
}
