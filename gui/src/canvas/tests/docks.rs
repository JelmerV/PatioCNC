//! Drive the actual docked controls without other panels taking space.
use crate::app::Step;
use crate::canvas::*;
use patiocnc_core::i18n::tr;

struct Rig {
    app: App,
    ctx: egui::Context,
    width: f32,
    time: f64,
    drawing: Rect,
    labels: Vec<(String, Pos2)>,
}

impl Rig {
    fn new(width: f32, scale: f32) -> Self {
        let mut app = App::new(None);
        app.new_project();
        app.ui.step = Step::Design;
        let mut r = Self {
            app,
            ctx: crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE),
            width,
            time: 0.,
            drawing: Rect::NOTHING,
            labels: vec![],
        };
        r.settle();
        r
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 0.1;
        let out = crate::headless::run_ui(
            &self.ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 480.))),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |root| {
                self.app.drawing_docks(root);
                self.drawing = root.available_rect_before_wrap();
                set_central_rect(root.ctx(), self.drawing);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(root, |ui| canvas(ui, &mut self.app));
            },
        );
        self.labels.clear();
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                self.labels
                    .push((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5));
            }
        }
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    fn click(&mut self, pos: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }
    fn label(&self, key: &'static str) -> Option<Pos2> {
        self.labels
            .iter()
            .find(|(t, _)| t == tr(key))
            .map(|(_, pos)| *pos)
    }
}

#[test]
fn empty_stock_draw_menu_and_operations_tool_column_use_the_action_registry() {
    let mut r = Rig::new(730., 1.);
    for key in ["Draw", "Import", "Sample projects"] {
        assert!(r.drawing.contains(r.label(key).unwrap()));
    }
    r.click(r.label("Draw").unwrap());
    r.click(r.label("Rectangle").expect("drawing actions open"));
    assert_eq!(r.app.canvas.mode, Mode::Rect);
    assert!(r.label("Sample projects").is_none());
    r.app.choose_tool(Mode::Select);
    r.app.ui.step = Step::Operations;
    r.settle();
    let before = r.drawing;
    r.click(Pos2::new(
        20.,
        r.drawing.top() + 6. + 2.5 * crate::theme::button::LARGE,
    ));
    assert_eq!(r.app.ui.step, Step::Design);
    assert_eq!(r.app.canvas.mode, Mode::Line);
    assert_eq!(r.drawing, before);
}

#[test]
fn tool_options_and_zoom_never_wrap_or_cover_the_stock() {
    for (width, scale) in [(560., 1.), (730., 1.), (680., 1.5), (1200., 1.5)] {
        let mut r = Rig::new(width, scale);
        let before = r.drawing;
        assert_eq!(before.left(), 40.);
        assert!(before.top() <= 48.);
        r.app.canvas.shapes.circle_mode = true;
        r.app.canvas.shapes.point_ring = true;
        r.app.canvas.shapes.poly_star = true;
        for t in tools::TOOLS {
            r.app.choose_tool(t.mode);
            r.settle();
            assert_eq!(before, r.drawing, "{}", t.id);
            let (_, pos) = r
                .labels
                .iter()
                .find(|(s, p)| s.ends_with('%') && p.y < before.top() && p.x > width - 160.)
                .unwrap_or_else(|| panic!("no zoom level: {width} {}", t.id));
            assert!(pos.x < width - 50., "zoom clipped: {width} {pos:?}");
        }
        let old = r.app.canvas.scale;
        r.click(Pos2::new(width - 48., before.top() / 2.));
        assert!(r.app.canvas.scale > old);
    }
}

#[test]
fn placing_tabs_and_finding_the_start_marker_do_not_change_machining_settings() {
    let mut r = Rig::new(730., 1.);
    r.app
        .add_loop(shapes::new_rect([20., 20.], [120., 80.], 0., None));
    let id = r.app.doc.data().loops[0].id;
    let selected = [id].into_iter().collect();
    let result = patiocnc_core::commands::add_operation(
        &mut r.app.doc,
        &selected,
        patiocnc_core::opkind::OpKind::Outside,
    );
    r.app.command(result);
    let op = r.app.doc.data().ops[0].id;
    r.app.edit(None, |d| {
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_pts = Some(vec![]);
    });
    r.app.doc.set_selection(selected);
    r.app.doc.set_active_op(Some(op));
    r.app.ui.step = Step::Operations;
    r.settle();
    let snapshot = r.app.doc.file().clone();
    r.click(r.label("Place tabs").unwrap());
    assert_eq!(r.app.canvas.tab_edit, Some(op));
    r.click(r.label("Done").unwrap());
    assert!(r.app.canvas.tab_edit.is_none());
    r.click(r.label("Start point").unwrap());
    let p = crate::startpt::position(&r.app, id).unwrap();
    let view = View {
        scale: r.app.canvas.scale,
        offset: r.app.canvas.offset,
        origin: r.drawing.min,
    };
    assert!(view.w2s(p).distance(r.drawing.center()) < 1.);
    assert_eq!(r.app.doc.file(), &snapshot);
}

#[test]
fn operations_without_arrange_never_offers_a_rotation_field() {
    let mut r = Rig::new(730., 1.);
    r.app
        .add_loop(shapes::new_rect([20., 20.], [120., 80.], 0., None));
    let id = r.app.doc.data().loops[0].id;
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.canvas.rotate_mode = true;
    r.settle();
    assert!(r.label("Rotate").is_some());
    r.app.ui.step = Step::Operations;
    r.app.ui.arrange = false;
    r.settle();
    assert!(r.label("Rotate").is_none());
    assert!(r.label("Place tabs").is_some());
    assert!(r.label("Start point").is_some());
}
