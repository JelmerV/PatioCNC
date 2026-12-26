//! The values a drawn shape keeps, in the inspector (curves everywhere AC2a, decision AD3): the corner radius of a rectangle, the
//! corners of a polygon, the points and the ratio of a star, and the width and height of a turned shape along its own sides. What they
//! are is the core's answer (`shapes::drawn_values`), and a typed one goes to it as a frame of one undo step.
use crate::app::{App, Level, NoteUntil};
use crate::fields::{number::len_kind as len, row::Section};
use eframe::egui::Ui;
use patiocnc_core::commands::curves::set_primitive_value;
use patiocnc_core::curve::primitive::{PrimitiveValue, CORNERS, RATIO};
use patiocnc_core::i18n::{tr, tr_f, tr_nf};
use patiocnc_core::model::ProjectData;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldKind;
use patiocnc_core::shapes::{drawn_values, radius_held, DrawnKind, OfAll};

/// The rows for the selected shapes. The value typed in one of them.
pub(super) fn fields(ui: &mut Ui, data: &ProjectData, sel: &Selection) -> Option<PrimitiveValue> {
    let v = drawn_values(data, sel)?;
    let kind = match v.kind {
        DrawnKind::Path => {
            if v.off.is_none() {
                ui.weak(tr("Plain path")).on_hover_text(tr("An outline that keeps no width, height or corners of its own. Change it with Edit points (N)."));
            }
            return None;
        }
        DrawnKind::Rect => tr("Rectangle"),
        DrawnKind::Round => tr("Ellipse"),
        DrawnKind::Polygon => tr("Polygon"),
        DrawnKind::Star => tr("Star"),
    };
    let ([mut w, mut h], [mut radius, mut corners, mut ratio]) = (
        v.size.unwrap_or_default(),
        [
            v.radius.map_or(0.0, |r| r.first),
            v.corners.map_or(0.0, |n| f64::from(n.first)),
            v.ratio.map_or(0.0, |q| q.first * 100.0),
        ],
    );
    let off = v.off.map(tr);
    let mixed = |on: bool| if on { tr("Mixed") } else { "" };
    let mut rows = Section::new(("shape_drawn", sel));
    let mut any = false;
    if v.size.is_some() {
        let tip = tr(
            "Along the shape's own sides: it is turned, so its box on the drawing has another size",
        );
        rows = rows
            .number("drawn_w", tr("Own width"), len(0.01, 100000.), &mut w)
            .off(off)
            .tip(tip)
            .number("drawn_h", tr("Own height"), len(0.01, 100000.), &mut h)
            .beside()
            .off(off)
            .tip(tip);
        any = true;
    }
    if let Some(OfAll { mixed: m, .. }) = v.radius {
        rows = rows
            .number(
                "drawn_radius",
                tr("Corner radius"),
                len(0.0, 100000.),
                &mut radius,
            )
            .off(off)
            .note(mixed(m));
        any = true;
    }
    if let Some(OfAll { mixed: m, .. }) = v.corners {
        let label = if v.kind == DrawnKind::Star {
            tr("Points")
        } else {
            tr("Sides")
        };
        let count = FieldKind::Count {
            min: *CORNERS.start() as i64,
            max: *CORNERS.end() as i64,
        };
        rows = rows
            .number("drawn_corners", label, count, &mut corners)
            .off(off)
            .note(mixed(m));
        any = true;
    }
    if let Some(OfAll { mixed: m, .. }) = v.ratio {
        let percent = FieldKind::Percent {
            min: RATIO.start() * 100.0,
            max: RATIO.end() * 100.0,
        };
        rows = rows
            .number("drawn_ratio", tr("Inner"), percent, &mut ratio)
            .off(off)
            .note(mixed(m))
            .tip(tr(
                "How far in the inner corners are, as a part of the distance to the points",
            ));
        any = true;
    }
    if !any {
        return None;
    }
    // one upright shape is named above already
    match v.turned {
        // to a tenth: a turn by hand has no round number
        Some(t) => {
            let deg = (t * 10.0).round() / 10.0 + 0.0;
            let turned = [("shape", &kind as &dyn std::fmt::Display), ("deg", &deg)];
            ui.strong(tr_f("{shape}, turned {deg}\u{b0}", &turned));
        }
        None if sel.len() > 1 => {
            ui.strong(kind);
        }
        None => {}
    }
    let done = rows.show(ui);
    let (width, height) = if v.swapped {
        (PrimitiveValue::Height(w), PrimitiveValue::Width(h))
    } else {
        (PrimitiveValue::Width(w), PrimitiveValue::Height(h))
    };
    [
        ("drawn_w", width),
        ("drawn_h", height),
        ("drawn_radius", PrimitiveValue::Radius(radius)),
        (
            "drawn_corners",
            PrimitiveValue::Corners(corners.round() as u32),
        ),
        ("drawn_ratio", PrimitiveValue::Ratio(Some(ratio / 100.0))),
    ]
    .into_iter()
    .find_map(|(key, value)| done.changed(key).then_some(value))
}

impl App {
    /// A value typed for the selected shapes: a frame of one undo step.
    pub(crate) fn type_drawn_value(&mut self, sel: &Selection, value: PrimitiveValue) {
        let curve = self.edited_curve();
        let r = set_primitive_value(&mut self.doc, sel, value, true);
        let done = self.curve_command(r).is_some();
        if let (true, PrimitiveValue::Radius(typed)) = (done, value) {
            self.ui.radius_typed = Some((sel.clone(), typed));
        }
        // the same corners have the same numbers, until there are more or fewer of them
        let count = |c: &Option<(_, std::rc::Rc<patiocnc_core::curve::Contour>)>| {
            c.as_ref().map(|(_, c)| c.node_count())
        };
        if count(&curve) != count(&self.edited_curve()) {
            self.follow_nodes(curve, |p| p);
        }
    }

    /// Once the last value of a corner radius typed for several rectangles is there: how many are too small for it. What was said about
    /// the radius before goes.
    pub(crate) fn say_radius_held(&mut self) {
        if self.doc.in_continuous() {
            return;
        }
        let Some((sel, typed)) = self.ui.radius_typed.take() else {
            return;
        };
        let old = |n: &&(NoteUntil, String)| matches!(n.0, NoteUntil::Radius(..));
        let old: Vec<String> = (self.ui.notes.iter().filter(old))
            .map(|n| n.1.clone())
            .collect();
        self.drop_notes(&old);
        // of one shape the field shows the radius it has
        let held = radius_held(self.doc.data(), &sel, typed);
        if sel.len() < 2 || held == 0 {
            return;
        }
        // the message bar shows it in the unit of the app
        let r = format!("{} mm", (typed * 1e4).round() / 1e4);
        let msg = tr_nf(
            held as u64,
            "A corner radius of {r} does not fit {n} rectangle: it has the largest that fits.",
            "A corner radius of {r} does not fit {n} rectangles: they have the largest that fits.",
            &[("r", &r), ("n", &held)],
        );
        self.say(Level::Info, msg.clone());
        self.ui.notes.push((NoteUntil::Radius(sel, typed), msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
    use patiocnc_core::shapes::{self, Drawing, DrawnAs};

    struct Rig {
        app: App,
        ctx: egui::Context,
        n: u32,
        texts: Vec<String>,
    }

    impl Rig {
        /// The inspector with all of `drawings` selected.
        fn new(drawings: &[Drawing]) -> Self {
            let mut app = App::new(None);
            app.edit(None, |d| d.loops.clear());
            for d in drawings {
                assert!(app.add_drawn(d));
            }
            let all = app.doc.data().loops.iter().map(|l| l.id).collect();
            app.doc.set_selection(all);
            Self::of(app)
        }
        fn of(app: App) -> Self {
            let mut r = Self {
                app,
                ctx: egui::Context::default(),
                n: 0,
                texts: vec![],
            };
            for _ in 0..3 {
                r.frame(vec![]);
            }
            r
        }
        fn frame(&mut self, events: Vec<Event>) {
            self.n += 1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                time: Some(f64::from(self.n) * 0.1),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let out = crate::headless::run_ui(&self.ctx, input, |ui| {
                ui.set_width(crate::RIGHT_W - 16.);
                app.shape_inspector(ui);
            });
            // as the main frame does
            let down = self.ctx.input(|i| i.pointer.any_down());
            if !down && !self.ctx.egui_wants_keyboard_input() {
                self.app.end_gesture();
            }
            self.app.report_refusal();
            let text = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            };
            self.texts = out.shapes.iter().filter_map(text).collect();
        }
        fn says(&self, text: &str) -> bool {
            self.texts.iter().any(|t| t == text)
        }
        fn field(&self, key: &str) -> Option<Pos2> {
            let id = crate::fields::row::drawn_at(egui::Id::unique(key));
            let at = |d: &egui::util::IdTypeMap| d.get_temp::<(Rect, Option<Rect>)>(id);
            self.ctx.data(at).map(|r| r.0.center())
        }
        /// Clicks the field, types `value` over what is in it and presses Enter.
        fn type_in(&mut self, key: &str, value: &str) {
            self.click(key);
            self.write(value);
            self.press(Key::Enter);
        }
        fn write(&mut self, value: &str) {
            for c in value.chars() {
                self.frame(vec![Event::Text(c.into())]);
            }
        }
        /// Presses the key and lets three frames pass.
        fn press(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..3 {
                self.frame(vec![]);
            }
        }
        /// Types `value` over what is in the field with the keyboard and goes on with Tab.
        fn tab(&mut self, value: &str) {
            self.write(value);
            self.press(Key::Tab);
        }
        fn click(&mut self, key: &str) {
            let pos = self.field(key).expect("the field is shown");
            for pressed in [true, false] {
                let button = PointerButton::Primary;
                let modifiers = Modifiers::NONE;
                self.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    },
                ]);
            }
            for _ in 0..3 {
                self.frame(vec![]);
            }
        }
        fn steps(&self) -> usize {
            self.app.doc.history().undo_len()
        }
    }

    fn rect(x: f64, radius: f64) -> Drawing {
        let (a, b) = ([x, 20.0], [x + 60.0, 60.0]);
        Drawing::Rect { a, b, radius }
    }

    fn polygon(ratio: Option<f64>) -> Drawing {
        Drawing::Polygon {
            centre: [60.0, 60.0],
            radius: 25.0,
            angle: std::f64::consts::FRAC_PI_2,
            corners: 6,
            ratio,
        }
    }

    #[test]
    fn a_typed_corner_radius_is_one_step() {
        let mut r = Rig::new(&[rect(20.0, 4.0)]);
        assert!(r.says("Corner radius") && !r.says("Rectangle"));
        let (was, steps) = (r.app.doc.data().loops.clone(), r.steps());
        r.type_in("drawn_radius", "12.5");
        let l = &r.app.doc.data().loops[0];
        assert_eq!(shapes::corner_radius(l), Some(12.5));
        assert_eq!(shapes::bbox(l), Some([20.0, 20.0, 80.0, 60.0]));
        assert_eq!(r.steps(), steps + 1, "one step for all that was typed");
        r.app.do_undo();
        assert_eq!(r.app.doc.data().loops, was);
        r.app.do_redo();
        let radius = shapes::corner_radius(&r.app.doc.data().loops[0]);
        assert_eq!(radius, Some(12.5));
    }

    #[test]
    fn a_star_has_points_and_an_inner_size() {
        let mut r = Rig::new(&[polygon(Some(0.5))]);
        assert!(r.says("Points") && r.says("Inner"), "{:?}", r.texts);
        r.type_in("drawn_corners", "7");
        r.type_in("drawn_ratio", "40");
        let is = shapes::drawn_as(&r.app.doc.data().loops[0]);
        let want = DrawnAs::Polygon {
            corners: 7,
            ratio: Some(0.4),
        };
        assert_eq!(is, Some(want));
        // a polygon has sides, and no inner size
        let r = Rig::new(&[polygon(None)]);
        assert!(r.says("Sides"));
        assert_eq!(r.field("drawn_ratio"), None);
    }

    #[test]
    fn several_rectangles_take_one_radius_and_different_kinds_show_none() {
        let mut r = Rig::new(&[rect(20.0, 4.0), rect(100.0, 9.0)]);
        assert!(r.says("Mixed") && r.says("Rectangle"));
        let steps = r.steps();
        r.type_in("drawn_radius", "6");
        let radius = |a: &App| -> Vec<_> {
            let l = &a.doc.data().loops;
            l.iter().filter_map(shapes::corner_radius).collect()
        };
        assert_eq!(radius(&r.app), [6.0, 6.0]);
        assert_eq!(r.steps(), steps + 1);
        assert!(!r.says("Mixed"));
        let r = Rig::new(&[rect(20.0, 4.0), polygon(None)]);
        assert_eq!(r.field("drawn_radius"), None);
        assert_eq!(r.field("drawn_corners"), None);
    }

    /// The box of a turned rectangle is not its size: its own width and height are asked for, and it stays turned.
    #[test]
    fn a_turned_rectangle_has_its_own_width_and_height() {
        let r = Rig::new(&[rect(20.0, 0.0)]);
        assert_eq!(r.field("drawn_w"), None, "the box above has them");
        let mut app = r.app;
        app.edit(None, |d| {
            shapes::rotate_about(&mut d.loops[0], 50.0, 40.0, 30.0)
        });
        let mut r = Rig::of(app);
        assert!(r.says("Rectangle, turned 30\u{b0}"), "{:?}", r.texts);
        r.type_in("drawn_w", "90");
        let p = r.app.doc.data().loops[0].primitive().copied();
        let p = p.expect("still a rectangle");
        assert_eq!(p.extent(), [90.0, 40.0]);
        assert!((p.turn_deg() - 30.0).abs() < 1e-6);
    }

    /// A turned star has the box on the drawing and its own size, by different names; its own width stays across its points.
    #[test]
    fn a_turned_star_names_its_own_size_and_smallest_turn() {
        let mut app = Rig::new(&[polygon(Some(0.5))]).app;
        app.edit(None, |d| {
            shapes::rotate_about(&mut d.loops[0], 60.0, 60.0, 30.0)
        });
        let mut r = Rig::of(app);
        assert!(r.says("Star, turned 30\u{b0}"), "{:?}", r.texts);
        for one in ["Width", "Height", "Own width", "Own height"] {
            let n = r.texts.iter().filter(|t| *t == one).count();
            assert_eq!(n, 1, "{one}: {:?}", r.texts);
        }
        r.type_in("drawn_h", "80");
        let p = *r.app.doc.data().loops[0].primitive().expect("a star");
        // the record's first axis goes through a point, as the height does of a star with a point up
        assert!((p.extent()[0] - 80.0).abs() < 1e-9, "{p:?}");
        assert!((p.extent()[1] - 25.0 * 3f64.sqrt()).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn a_radius_that_does_not_fit_every_rectangle_is_said() {
        let low = Drawing::Rect {
            a: [100.0, 20.0],
            b: [160.0, 30.0],
            radius: 0.0,
        };
        let mut r = Rig::new(&[rect(20.0, 4.0), low]);
        r.type_in("drawn_radius", "4");
        assert_eq!(r.app.ui.error, None, "it fits both");
        r.type_in("drawn_radius", "12");
        let said = r.app.ui.error.clone().unwrap_or_default();
        assert!(said.contains("12 mm does not fit 1 rectangle:"), "{said}");
        assert!(r.says("Mixed"));
        // said once, for the last value: a step past the largest one waits until the field is left
        r.app.ui.error = None;
        r.type_in("drawn_radius", "5");
        assert_eq!(r.app.ui.error, None, "5 fits a height of 10");
        r.click("drawn_radius");
        for _ in 0..3 {
            r.press(Key::ArrowUp);
            assert_eq!(r.app.ui.error, None, "not while the field has the keyboard");
        }
        assert!(r.app.doc.in_continuous());
        r.press(Key::Enter);
        assert!(r.app.ui.error.is_some());
        // and it goes with a value that fits, or with the step that made it
        r.type_in("drawn_radius", "5");
        assert_eq!(r.app.ui.error, None, "it fits both again");
        r.type_in("drawn_radius", "4");
        r.type_in("drawn_radius", "12");
        assert!(r.app.ui.error.is_some());
        r.app.do_undo();
        assert_eq!(r.app.ui.error, None, "undone");
    }

    #[test]
    fn a_legacy_rectangle_takes_a_radius_and_a_plain_path_says_what_it_is() {
        let mut app = App::new(None);
        app.edit(None, |d| {
            d.loops = vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, None)];
            patiocnc_core::ids::normalize(d);
        });
        let id = app.doc.data().loops[0].id;
        app.doc.set_selection(Selection::from([id]));
        let mut r = Rig::of(app);
        r.type_in("drawn_radius", "5");
        let l = &r.app.doc.data().loops[0];
        assert_eq!(shapes::corner_radius(l), Some(5.0));
        assert_eq!(shapes::bbox(l), Some([20.0, 20.0, 80.0, 60.0]));
        let points = vec![[10.0, 10.0], [60.0, 15.0], [40.0, 50.0]];
        let closed = true;
        let r = Rig::new(&[Drawing::Line { points, closed }]);
        assert!(r.says("Plain path"), "{:?}", r.texts);
    }

    /// The box (mm) and corner radius of the drawn shapes, those of groups included.
    fn sizes(a: &App) -> Vec<([f64; 4], Option<f64>)> {
        let d = a.doc.data();
        let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
        let round = |b: [f64; 4]| b.map(|v| (v * 1000.0).round() / 1000.0);
        let size = |l| Some((round(shapes::bbox(l)?), shapes::corner_radius(l)));
        all.filter_map(size).collect()
    }

    /// Goes through the fields with Tab from the first of `typed`, typing each in turn (`None`: past it), ends with Enter, and looks at
    /// the undo steps: one, which takes back all of it, as with X, Y and the size of any shape.
    fn typed_through(r: &mut Rig, first: &str, typed: &[Option<&str>]) {
        let (was, steps) = (sizes(&r.app), r.steps());
        r.click(first);
        let (last, rest) = typed.split_last().expect("something typed");
        for value in rest {
            r.tab(value.unwrap_or_default());
        }
        r.write(last.expect("typed"));
        r.press(Key::Enter);
        let is = sizes(&r.app);
        assert_eq!(r.steps(), steps + 1);
        r.app.do_undo();
        assert_eq!(sizes(&r.app), was);
        r.app.do_redo();
        assert_eq!(sizes(&r.app), is);
    }

    /// Tab keeps the keyboard in the window, so all that is typed before Enter is one gesture: a field took back what was typed in the
    /// ones before it.
    #[test]
    fn values_typed_with_tab_between_them_all_count() {
        let mut r = Rig::new(&[rect(20.0, 4.0)]);
        // a stop between the two sections
        let all = [Some("30"), None, Some("90"), Some("50"), None, Some("7")];
        typed_through(&mut r, "shape_x", &all);
        assert_eq!(sizes(&r.app), [([30.0, 20.0, 120.0, 70.0], Some(7.0))]);

        let mut app = Rig::new(&[rect(20.0, 4.0)]).app;
        app.edit(None, |d| {
            shapes::rotate_about(&mut d.loops[0], 50.0, 40.0, 30.0)
        });
        let mut r = Rig::of(app);
        typed_through(&mut r, "drawn_w", &[Some("90"), Some("50"), Some("7")]);
        let l = &r.app.doc.data().loops[0];
        assert_eq!(l.primitive().expect("drawn").extent(), [90.0, 50.0]);
        assert_eq!(shapes::corner_radius(l), Some(7.0));

        let mut r = Rig::new(&[polygon(Some(0.5))]);
        typed_through(&mut r, "drawn_corners", &[Some("8"), Some("30")]);
        let is = shapes::drawn_as(&r.app.doc.data().loops[0]);
        let ratio = Some(0.3);
        assert_eq!(is, Some(DrawnAs::Polygon { corners: 8, ratio }));

        let mut r = Rig::new(&[polygon(None)]);
        typed_through(&mut r, "shape_w", &[Some("80"), None, None, Some("8")]);
        let l = &r.app.doc.data().loops[0];
        let (corners, ratio) = (8, None);
        let is = shapes::drawn_as(l);
        assert_eq!(is, Some(DrawnAs::Polygon { corners, ratio }));
        // drawn with a corner up: its width is across its own axis
        let wide = l.primitive().expect("drawn").extent()[1];
        assert!(wide > 70.0, "{wide} mm: the width typed first is gone");
    }

    /// Two loose rectangles, the group of them, whose rows are the box and the name, and that group opened.
    #[test]
    fn values_typed_with_tab_for_several_shapes_and_for_a_group_all_count() {
        for case in ["loose", "group", "opened group"] {
            let mut app = Rig::new(&[rect(20.0, 4.0), rect(120.0, 9.0)]).app;
            if case != "loose" {
                app.group_selection();
                assert_eq!(app.doc.data().loops.len(), 0);
            }
            if case == "opened group" {
                app.edit_group();
                let all: Selection = app.doc.data().loops.iter().map(|l| l.id).collect();
                assert_eq!(all.len(), 2, "it is open");
                app.doc.set_selection(all);
            }
            let mut r = Rig::of(app);
            // the box is 160 x 40: twice as wide, then half as high again
            let mut all = vec![Some("30"), None, Some("320"), Some("60")];
            let radii = match case {
                "group" => [Some(4.0), Some(9.0)],
                _ => {
                    all.extend([None, Some("7")]);
                    [Some(7.0); 2]
                }
            };
            typed_through(&mut r, "shape_x", &all);
            let is = sizes(&r.app);
            let size = |b: [f64; 4]| [b[2] - b[0], b[3] - b[1]];
            for ((b, radius), want) in is.iter().zip(radii) {
                assert_eq!((size(*b), *radius), ([120.0, 60.0], want), "{case}");
            }
            let d = r.app.doc.data();
            let b = patiocnc_core::parts::selection_bbox(d, r.app.doc.selection());
            let b = b.expect("a box").map(f64::round);
            assert_eq!(b, [30.0, 20.0, 350.0, 80.0], "{case}");
        }
    }

    #[test]
    fn a_locked_shape_keeps_its_values() {
        let mut r = Rig::new(&[rect(20.0, 4.0)]);
        r.app.edit(None, |d| d.loops[0].lock = true);
        let was = r.app.doc.data().loops.clone();
        r.frame(vec![]);
        r.type_in("drawn_radius", "9");
        assert_eq!(r.app.doc.data().loops, was);
    }
}
