//! From a click on a layer to another layer, for shapes in groups: through the menu of the canvas and the properties.
use super::shown::shelf;
use super::*;
use eframe::egui::{pos2, vec2, PointerButton, Pos2, Rect, Shape};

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

    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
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

#[test]
fn shapes_in_groups_go_from_a_clicked_layer_to_another() {
    for menu in [true, false] {
        let (mut a, _, _) = shelf();
        // nothing loose on the layer: only shapes in groups are selected
        a.edit(None, |d| d.loops.iter_mut().for_each(|l| l.lay = None));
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
        let d = w.a.doc.data().clone();
        let other = d.layers.iter().find(|l| l.name == "Other").unwrap().id;
        let first = d.all_layers()[0].clone();
        w.click(w.find("Other", 0.0, 400.0));
        let sel = patiocnc_core::objects::select_layer(&d, other);
        assert_eq!(w.a.doc.selection(), &sel);
        assert!(d
            .parts
            .iter()
            .any(|p| p.loops.iter().any(|l| sel.contains(&l.id))));
        let steps = w.a.doc.history().undo_len();
        if menu {
            w.a.canvas.ctx_menu = Some(pos2(600.0, 200.0));
            w.frame(vec![]);
            w.frame(vec![]);
            let entry = w.find("Move to layer", 600.0, 900.0);
            w.click(entry);
            w.click(w.find(&first.name, entry.x, 1100.0));
        } else {
            w.click(w.find("Other", 1100.0, 1500.0));
            w.click(w.find(&first.name, 1100.0, 1500.0));
        }
        let now = w.a.doc.data();
        assert!(expand::cutting(now)
            .loops
            .iter()
            .all(|l| now.layer_of(l) == first.id));
        assert_eq!(w.a.doc.history().undo_len(), steps + 1, "menu {menu}");
        let said = w.a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("in every linked copy"), "{said}");
        w.a.do_undo();
        assert_eq!(w.a.doc.data(), &d);
    }
}
