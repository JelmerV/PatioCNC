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
    overflow: Option<Pos2>,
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
            overflow: None,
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
                crate::toolhost::dialog(root.ctx(), &mut self.app);
            },
        );
        // The shared overflow is painted as three dots, without a text glyph.
        self.overflow = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.radius == 1.6 && c.center.y < self.drawing.top() => {
                Some(c.center)
            }
            _ => None,
        });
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
    r.settle(); // Let the canvas register this selection before entering Rotate.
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

#[test]
fn point_conversion_is_announced_before_editing_without_opening_a_menu() {
    for (width, scale) in [(680., 1.5), (730., 1.), (1200., 1.5)] {
        let mut r = Rig::new(width, scale);
        let before = r.drawing;
        r.app
            .add_loop(shapes::new_rect([20., 20.], [120., 80.], 0., None));
        let id = r.app.doc.data().loops[0].id;
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.choose_tool(Mode::Node);
        r.settle();
        assert_eq!(r.drawing, before);
        assert!(r
            .labels
            .iter()
            .any(|(s, p)| s.contains(tr("Plain path")) && p.y < before.top()));
        assert!(r.label("Simplify within").is_none());
        assert_ne!(r.app.canvas.ghost.owner, "simplify");
    }
}

#[test]
fn simplify_only_previews_while_open_and_leaves_fillets_visible_to_the_canvas() {
    use patiocnc_core::tools::corners;
    let mut r = Rig::new(730., 1.);
    let mut shape = shapes::new_rect([20., 20.], [120., 80.], 0., None);
    shape.rc = None;
    r.app.add_loop(shape);
    let id = r.app.doc.data().loops[0].id;
    r.app.doc.set_selection([id].into_iter().collect());
    r.app.choose_tool(Mode::Node);
    r.app.canvas.node_sel = [0].into_iter().collect();
    r.settle();
    let snapshot = r.app.doc.file().clone();
    r.click(r.overflow.expect("point options"));
    assert_eq!(r.app.canvas.ghost.owner, "simplify");
    assert!(r.label("Apply").is_some());
    assert!(r.label("Done").is_some());
    r.click(r.overflow.expect("point options"));
    assert!(r.app.canvas.ghost.owner.is_empty());
    r.click(r.label("Fillet").expect("point action"));
    assert!(r.app.tools.host.is_open(corners::ID));
    // The host runs after canvas paint. Its result has to survive the next dock pass.
    r.app.shape_tool_preview(&corners::CORNERS_TOOL);
    assert!(!r.app.canvas.ghost.loops.is_empty());
    r.settle();
    assert_eq!(r.app.canvas.ghost.owner, corners::ID.0);
    assert_eq!(r.app.doc.file(), &snapshot);
}

#[test]
fn modify_actions_keep_words_in_the_row_and_the_overflow_menu() {
    let mut r = Rig::new(1200., 1.);
    for label in [
        "Combine shapes",
        "Align",
        "Fillet",
        "Offset",
        "Array and copy",
    ] {
        assert!(
            r.label(label).is_some_and(|p| p.y < r.drawing.top()),
            "{label}"
        );
    }
    assert!(r.overflow.is_none());
    r.app
        .add_loop(shapes::new_rect([20., 20.], [120., 80.], 0., None));
    let id = r.app.doc.data().loops[0].id;
    r.app.doc.set_selection([id].into_iter().collect());
    r.width = 560.;
    r.settle();
    let before = r.drawing;
    r.click(r.overflow.expect("narrow window has an overflow button"));
    r.click(
        r.label("Array and copy…")
            .expect("labelled overflow action"),
    );
    assert!(r.app.tool_window_open(crate::app::ToolWin::Array));
    assert_eq!(r.drawing, before);
}

#[test]
fn align_opens_where_the_context_row_has_no_align_button() {
    let mut r = Rig::new(1200., 1.);
    r.app.add_loop(patiocnc_core::shapes::new_rect(
        [0., 0.],
        [40., 30.],
        0.0,
        None,
    ));
    let id = r.app.doc.data().loops.last().expect("added").id;
    r.app.doc.set_selection([id].into_iter().collect());
    // Operations: the context row holds the operation's actions, never Align; the menus and the palette still open it
    r.app.ui.step = Step::Operations;
    r.app
        .open_tool_window(crate::app::ToolWin::Shape(patiocnc_core::tools::align::ID));
    r.settle();
    assert!(r.app.tools.host.is_open(patiocnc_core::tools::align::ID));
    let pop = r
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("align_pop")))
        .expect("the Align popover is drawn");
    assert!(
        pop.top() >= r.drawing.top(),
        "{pop:?} under {:?}",
        r.drawing
    );
}

#[test]
fn a_row_narrower_than_its_fixed_controls_lays_out_without_negative_widths() {
    // below the window's minimum (680): the remaining widths clamp at zero instead of going negative
    let mut r = Rig::new(160., 2.);
    r.app
        .add_loop(shapes::new_rect([20., 20.], [120., 80.], 0., None));
    let id = r.app.doc.data().loops[0].id;
    r.app.doc.set_selection([id].into_iter().collect());
    for mode in [Mode::Select, Mode::Node, Mode::Rect] {
        r.app.choose_tool(mode);
        r.settle();
        assert!(r.drawing.width() >= 0., "{mode:?}");
    }
}
