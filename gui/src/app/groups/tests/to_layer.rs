//! From a click on a layer to another layer, for shapes in groups: through the menu of the canvas and the properties.
use super::shown::shelf;
use super::*;
use eframe::egui::{vec2, PointerButton, Pos2, Rect, Shape};

struct Window {
    a: App,
    ctx: egui::Context,
    time: f64,
    texts: Vec<(String, Pos2)>,
}

impl Window {
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.a.ui_frame(ui));
        let texts = out.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) => Some((t.galley.text().to_string(), t.pos + t.galley.size() * 0.5)),
            _ => None,
        });
        self.texts = texts.collect();
    }

    /// The window with `a`, and the shape at 30, 15 mm in the middle of the canvas.
    fn new(a: App) -> Self {
        let ctx = egui::Context::default();
        crate::theme::apply_style(&ctx, &a.ui.theme);
        crate::theme::apply_fonts(&ctx, false);
        crate::panels::show_objects(&ctx, a.ui.step);
        let mut w = Window {
            a,
            ctx,
            time: 0.0,
            texts: vec![],
        };
        for _ in 0..4 {
            w.frame(vec![]);
        }
        let c = &mut w.a.canvas;
        (c.fit_pending, c.view_touched, c.scale) = (false, true, 4.0);
        c.offset = Pos2::new(480.0, 560.0) - c.view_origin;
        w.frame(vec![]);
        w
    }

    /// Where `p` (mm) is in the window.
    fn at(&self, p: [f64; 2]) -> Pos2 {
        let c = &self.a.canvas;
        let view = crate::app::View {
            scale: c.scale,
            offset: c.offset,
            origin: c.view_origin,
        };
        view.w2s(p)
    }

    /// Clicks the layer "Other" in the list: everything on it is selected, also what is in groups.
    fn click_layer(&mut self) -> Selection {
        self.click(self.find("Other", 0.0, 400.0));
        let d = self.a.doc.data();
        let other = d.layers.iter().find(|l| l.name == "Other").unwrap().id;
        let sel = patiocnc_core::objects::select_layer(d, other);
        assert_eq!(self.a.doc.selection(), &sel);
        sel
    }

    fn click(&mut self, pos: Pos2) {
        self.press(pos, PointerButton::Primary);
    }

    fn right_click(&mut self, p: [f64; 2]) {
        self.press(self.at(p), PointerButton::Secondary);
    }

    fn press(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        // past the time of a double click
        self.time += 1.0;
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    /// Where `text` is, between `from` and `to` across the window: the last one drawn, which is on top.
    fn find(&self, text: &str, from: f32, to: f32) -> Pos2 {
        let here = |p: &Pos2| (from..to).contains(&p.x);
        let mut all = self.texts.iter().rev();
        let found = all.find(|(t, p)| t == text && here(p));
        found
            .unwrap_or_else(|| panic!("{text}: {:?}", self.texts))
            .1
    }
}

/// Two squares in a group, the second on "Other": alone, with a linked copy, or three linked copies in another group. Loose shapes are
/// on "Other" with `loose`. With how far up each copy is.
fn scene(kind: &str, loose: bool) -> (App, Vec<f64>) {
    let (mut a, up) = if kind == "nested" {
        (shelf().0, vec![0.0, 30.0, 60.0])
    } else {
        let mut a = app();
        let all = ids(&a);
        group(&mut a, &all[..2]);
        let mut up = vec![0.0];
        if kind == "linked" {
            press(&mut a, Key::D, ctrl_shift());
            a.nudge(0.0, 30.0);
            up.push(30.0);
        }
        (a, up)
    };
    if !loose {
        a.edit(None, |d| d.loops.iter_mut().for_each(|l| l.lay = None));
    }
    a.doc.set_selection(Selection::new());
    (a, up)
}

/// The layers of what is cut are all `first`; one undo brings `before` back.
fn moved_and_back(w: &mut Window, first: &patiocnc_core::model::Layer, before: &ProjectData) {
    let now = w.a.doc.data();
    let cut = expand::cutting(now);
    assert!(cut.loops.iter().all(|l| now.layer_of(l) == first.id));
    w.a.do_undo();
    assert_eq!(w.a.doc.data(), before);
}

/// A right click on a selected shape in a group, on its outline or inside it, opens the menu for the selection as it is.
#[test]
fn a_right_click_keeps_the_shapes_of_a_clicked_layer_for_the_menu() {
    for kind in ["grouped", "linked", "nested"] {
        for loose in [false, true] {
            let (a, up) = scene(kind, loose);
            let mut w = Window::new(a);
            let d = w.a.doc.data().clone();
            let first = d.all_layers()[0].clone();
            let mut places: Vec<_> = (up.iter())
                .flat_map(|y| [[30.0, y + 13.0], [35.0, y + 15.0]])
                .collect();
            if loose {
                places.extend([[70.0, 13.0], [75.0, 15.0]]);
            }
            for p in places {
                let case = format!("{kind}, loose {loose}, at {p:?}");
                let sel = w.click_layer();
                let steps = w.a.doc.history().undo_len();
                w.right_click(p);
                assert_eq!(w.a.doc.selection(), &sel, "{case}");
                let x = w.at(p).x;
                let entry = w.find("Move to layer", x, 1100.0);
                w.click(entry);
                // the layer they are on is not offered
                let offered = |t: &str| {
                    let mut all = w.texts.iter();
                    all.any(|(s, q)| s == t && (entry.x..1100.0).contains(&q.x))
                };
                assert!(offered(&first.name) && !offered("Other"), "{case}");
                w.click(w.find(&first.name, entry.x, 1100.0));
                assert_eq!(w.a.doc.history().undo_len(), steps + 1, "{case}");
                let said = w.a.ui.error.take().unwrap_or_default();
                let linked = said.contains("in every linked copy");
                assert_eq!(linked, kind != "grouped", "{case}: {said}");
                moved_and_back(&mut w, &first, &d);
            }
        }
    }
}

/// A right click on a shape that is not selected takes its whole group, and one on a group that is selected keeps it.
#[test]
fn a_right_click_on_another_shape_of_the_group_takes_the_group() {
    for kind in ["grouped", "nested"] {
        let (a, _) = scene(kind, true);
        let mut w = Window::new(a);
        let group = Selection::from([w.a.doc.data().instances[0].id]);
        w.click_layer();
        for p in [[10.0, 13.0], [30.0, 13.0], [35.0, 15.0]] {
            w.right_click(p);
            assert_eq!(w.a.doc.selection(), &group, "{kind} {p:?}");
            assert!(w.a.canvas.ctx_menu.is_some());
        }
        // where nothing is, beside the open menu, it is Esc as before
        w.right_click([5.0, 15.0]);
        assert!(w.a.canvas.ctx_menu.is_none());
    }
}

#[test]
fn shapes_in_groups_go_to_another_layer_in_the_properties() {
    // nothing loose on the layer: only shapes in groups are selected
    let (a, _) = scene("nested", false);
    let mut w = Window::new(a);
    let d = w.a.doc.data().clone();
    let first = d.all_layers()[0].clone();
    w.click_layer();
    let steps = w.a.doc.history().undo_len();
    w.click(w.find("Other", 1100.0, 1500.0));
    w.click(w.find(&first.name, 1100.0, 1500.0));
    assert_eq!(w.a.doc.history().undo_len(), steps + 1);
    let said = w.a.ui.error.clone().unwrap_or_default();
    assert!(said.contains("in every linked copy"), "{said}");
    moved_and_back(&mut w, &first, &d);
}
