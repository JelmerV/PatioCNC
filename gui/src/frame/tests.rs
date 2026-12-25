use super::*;
#[test]
fn inspector_docks_first_at_each_width_and_scale() {
    for scale in [1.0, 1.5] {
        for (right, both, inspector) in [(360., 1184., 920.), (400., 1224., 960.)] {
            for step in [Step::Design, Step::Operations, Step::Export] {
                let offset = if step == Step::Export { 40. } else { 0. };
                let fit = |w: f32| {
                    fit_panels(
                        (w - offset) * scale,
                        scale,
                        step,
                        264. * scale,
                        right * scale,
                        true,
                    )
                };
                assert_eq!(fit(both), (true, true));
                assert_eq!(fit(both - 1.), (false, true));
                assert_eq!(fit(inspector), (false, true));
                assert_eq!(fit(inspector - 1.), (false, false));
                assert_eq!(fit(680.), (false, false));
            }
        }
    }
    assert_eq!(
        fit_panels(
            960.,
            1.,
            Step::Operations,
            crate::LEFT_W,
            crate::RIGHT_W,
            false
        ),
        (true, true)
    );
}

struct Rig {
    app: App,
    ctx: egui::Context,
    width: f32,
    time: f64,
    labels: Vec<(String, egui::Pos2)>,
}

impl Rig {
    fn new(width: f32, scale: f32) -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.ui.show_left = true;
        app.ui.show_right = true;
        app.ui.step = Step::Operations;
        app.regenerate();
        app.finish_checks();
        let mut rig = Self {
            app,
            ctx: crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE),
            width,
            time: 0.,
            labels: vec![],
        };
        rig.settle();
        rig
    }
    fn frame_out(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.width, 640.),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        crate::csd::tab_hook(&self.ctx, &mut input);
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.labels.clear();
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                self.labels
                    .push((t.galley.text().into(), t.pos + t.galley.size() * 0.5));
            }
        }
        out
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        let _ = self.frame_out(events);
    }
    fn label(&self, key: &'static str) -> Option<egui::Pos2> {
        self.labels
            .iter()
            .find(|(text, _)| text == patiocnc_core::i18n::tr(key))
            .map(|(_, pos)| *pos)
    }
    fn escape(&mut self) {
        self.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.settle();
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
    fn click(&mut self, pos: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        self.settle();
    }
    fn header(&self) -> crate::csd::HeaderLayout {
        self.ctx
            .data(|d| d.get_temp(egui::Id::unique("header_layout")))
            .unwrap()
    }
    fn visible(&self) -> (bool, bool) {
        (
            self.app.ui.panel_visible(Side::Left),
            self.app.ui.panel_visible(Side::Right),
        )
    }
}

#[test]
fn fitted_design_keeps_the_bed_above_the_footer_and_respects_manual_zoom() {
    let mut rig = Rig::new(1354., 1.5);
    rig.app.ui.step = Step::Design;
    rig.app.canvas.fit_pending = true;
    rig.settle();
    for width in [1354., 680., 1354.] {
        rig.width = width;
        rig.settle();
        let rect = crate::canvas::central_rect(&rig.ctx);
        let c = &rig.app.canvas;
        let (scale, offset) = crate::canvas::fit_view(&rig.app, rect);
        assert_eq!((c.scale, c.offset), (scale, offset));
        assert!(c.offset.y < rect.height() - 10.);
        assert!(c.offset.y > rig.app.doc.data().stock.h as f32 * c.scale);
    }
    let rect = crate::canvas::central_rect(&rig.ctx);
    crate::canvas::zoom_centre(&mut rig.app.canvas, rect, 1.25);
    let manual = (rig.app.canvas.scale, rig.app.canvas.offset);
    rig.width = 960.;
    rig.settle();
    assert_eq!((rig.app.canvas.scale, rig.app.canvas.offset), manual);
}

#[test]
fn header_toggles_switch_without_clicking_through_or_losing_dock_preferences() {
    let mut rig = Rig::new(680., 1.);
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    let header = rig.header();
    assert_eq!(rig.visible(), (false, false));
    rig.click(header.left.unwrap().center());
    assert_eq!(rig.visible(), (true, false));
    rig.click(header.right.unwrap().center());
    assert_eq!(rig.visible(), (false, true));
    rig.click(egui::pos2(150., 300.));
    assert_eq!(rig.visible(), (false, false));
    assert!(rig.app.doc.selection().contains(&first));
    rig.click(header.right.unwrap().center());
    assert_eq!(rig.visible(), (false, true));
    rig.escape();
    assert_eq!(rig.visible(), (false, false));
    assert!(rig.app.doc.selection().contains(&first));
    rig.width = 960.;
    rig.settle();
    assert_eq!(rig.visible(), (false, true));
    rig.click(rig.header().left.unwrap().center());
    assert_eq!(rig.visible(), (true, true));
    rig.width = 1354.;
    rig.settle();
    assert_eq!(rig.visible(), (true, true));
    assert_eq!(rig.app.ui.overlay(), None);
    rig.width = 680.;
    rig.settle();
    assert_eq!(rig.visible(), (false, false));
}

#[test]
fn part_done_cannot_be_seen_or_pressed_through_the_navigator() {
    let mut rig = Rig::new(680., 1.5);
    rig.app.doc.replace(
        patiocnc_core::load_project(include_str!("../../../tests/data/parts.project.json"))
            .unwrap(),
        String::new(),
    );
    let instance = rig.app.doc.data().instances[0].id;
    rig.app.enter_part_edit(instance);
    rig.settle();
    let done = rig
        .label("Done")
        .expect("the group editor has a Done button");
    // A 264-point navigator no longer reaches Done. The inspector still
    // covers it, so exercise both overlay placements and the original click.
    rig.click(rig.header().left.unwrap().center());
    assert_eq!(rig.visible(), (true, false));
    assert_eq!(rig.label("Done"), None);
    rig.click(rig.header().right.unwrap().center());
    assert_eq!(rig.visible(), (false, true));
    assert_eq!(rig.label("Done"), None);
    assert!(done.x > rig.width - crate::right_w(&rig.ctx));
    rig.click(done);
    assert!(rig.app.part_editing());
    assert_eq!(rig.visible(), (false, true));
    // The covered point may focus a numeric field, which reserves Escape.
    rig.click(rig.header().right.unwrap().center());
    assert_eq!(rig.visible(), (false, false));
    assert!(rig.app.part_editing());
    rig.click(rig.label("Done").expect("Done returns with the drawing"));
    assert!(!rig.app.part_editing());
}

#[test]
fn design_geometry_and_tab_order_stay_inside_the_inspector() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.ui.step = Step::Design;
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.settle();
    assert_eq!(rig.visible(), (true, true));
    let left = rig.width - crate::right_w(&rig.ctx);
    for label in ["Position", "Layer", "Used by"] {
        assert!(rig.label(label).expect(label).x >= left, "{label}");
    }
    let field = |ctx: &egui::Context, key: &str| {
        let id = crate::fields::row::drawn_at(egui::Id::unique(key));
        ctx.data(|d| d.get_temp::<(Rect, Option<Rect>)>(id))
            .expect(key)
            .0
    };
    let x = field(&rig.ctx, "shape_x");
    assert!(x.left() >= left);
    rig.click(x.center());
    for (next, shift) in [
        ("shape_y", false),
        ("shape_w", false),
        ("shape_h", false),
        ("shape_w", true),
    ] {
        let modifiers = if shift {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        rig.frame(vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
        ]);
        rig.settle();
        let id = rig.ctx.memory(|m| m.focused()).expect(next);
        let focus = rig.ctx.read_response(id).expect(next).rect.center();
        let expected = field(&rig.ctx, next);
        assert!(
            expected.left() >= left && expected.contains(focus),
            "{next} {expected:?} {focus:?}"
        );
    }
    assert!(rig.app.doc.selection().contains(&first));
}

#[test]
fn inspector_keeps_spaces_between_words_typed_in_different_frames() {
    for kind in ["shape", "group", "instance"] {
        let mut rig = Rig::new(1354., 1.);
        rig.app.ui.step = Step::Design;
        let source = if kind == "instance" {
            include_str!("../../../tests/data/parts.project.json")
        } else {
            include_str!("../../../tests/data/two_ops_toolchange.project.json")
        };
        let mut project = patiocnc_core::load_project(source).unwrap();
        let d = &mut project.data;
        let sel = match kind {
            "instance" => [d.instances[0].id].into_iter().collect(),
            "group" => {
                let all = d.loops.iter().map(|l| l.id).collect();
                let id = patiocnc_core::parts::make_part(d, &all, "Group 1").unwrap();
                [id].into_iter().collect()
            }
            _ => [d.loops[0].id].into_iter().collect(),
        };
        rig.app.doc.replace(project, String::new());
        rig.app.doc.set_selection(sel);
        rig.settle();
        rig.click(rig.label("Name").expect(kind) + egui::vec2(70., 0.));
        for word in ["Outer", " ", "edge"] {
            rig.frame(vec![egui::Event::Text(word.into())]);
            rig.settle();
        }
        let d = rig.app.doc.data();
        let name = if kind != "shape" {
            &d.instances[0].name
        } else {
            &d.loops[0].name
        };
        assert_eq!(name, "Outer edge", "{kind}");
    }
}

#[test]
fn job_card_flags_an_obsolete_machine() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.doc.replace(
        patiocnc_core::load_project(include_str!(
            "../../../tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json"
        ))
        .unwrap(),
        String::new(),
    );
    rig.settle();
    let wanted = patiocnc_core::i18n::tr("Choose a machine");
    assert!(rig
        .labels
        .iter()
        .any(|(label, p)| p.x < crate::left_w(&rig.ctx) && label.contains(wanted)));
}

#[test]
fn job_setup_opens_in_place_even_with_both_panels_on_demand() {
    for width in [680., 1354.] {
        let mut rig = Rig::new(width, 1.);
        for step in [Step::Design, Step::Operations, Step::Export] {
            rig.app.ui.step = step;
            rig.settle();
            let first = rig.app.doc.data().loops[0].id;
            rig.app.doc.set_selection([first].into_iter().collect());
            let tab = rig.app.ui.export_tab;
            rig.app
                .run_action(&rig.ctx, crate::app::actions::ActionId::Stock);
            rig.settle();
            assert_eq!(rig.app.ui.step, step);
            assert!(rig.visible().1);
            assert!(rig.label("Job setup").is_some());
            if step != Step::Export {
                assert!(rig.app.doc.selection().is_empty());
            }
            rig.escape();
            assert_eq!(rig.app.ui.inspector, None);
            assert_eq!(rig.app.ui.export_tab, tab);
            assert_eq!(rig.app.ui.step, step);
        }
    }
}

#[test]
fn precision_input_waits_for_the_panel_to_close() {
    let mut rig = Rig::new(680., 1.5);
    rig.app.ui.step = Step::Design;
    rig.app.choose_tool(crate::app::Mode::Rect);
    rig.app.canvas.dyn_in = Some(crate::dynin::DynIn {
        kind: crate::dynin::Kind::Box,
        vals: vec!["5".into(), "8".into(), "12".into(), "15".into()],
        active: 2,
        focus: true,
        diam: false,
        inch: false,
        pos: egui::pos2(150., 260.),
    });
    rig.settle();
    let hint = "Enter confirms · Tab next · Esc cancels";
    assert!(rig.label(hint).is_some());
    rig.click(rig.header().left.unwrap().center());
    assert!(rig.label(hint).is_none());
    rig.escape();
    assert_eq!(rig.visible(), (false, false));
    assert!(rig.label(hint).is_some());
    let input = rig.app.canvas.dyn_in.as_ref().unwrap();
    assert_eq!(input.vals[2], "12");
    assert_eq!(input.active, 2);
}

/// Esc first leaves a drawing session (here, placing tabs) and only then closes the inspector the selection opened.
#[test]
fn escape_leaves_a_canvas_session_before_the_inspector() {
    let mut rig = Rig::new(1354., 1.);
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    let op = rig.app.doc.data().ops[0].id;
    rig.app.edit(None, |d| {
        let p = &mut d.ops[0].p;
        p.tabs = true;
        p.tab_pts = Some(vec![]);
    });
    rig.app.ui.inspector = Some((Step::Operations, crate::panels::Subject::Shapes));
    rig.app.doc.set_active_op(Some(op));
    rig.app.canvas.tab_edit = Some(op);
    rig.settle();
    assert_eq!(rig.app.canvas.tab_edit, Some(op));
    rig.escape();
    assert_eq!(rig.app.canvas.tab_edit, None);
    assert!(rig.app.ui.inspector.is_some());
    rig.escape();
    assert!(rig.app.ui.inspector.is_none());
    assert!(rig.app.doc.selection().contains(&first));
}

#[test]
fn escape_reaches_a_dialog_above_an_overlay_first() {
    let mut rig = Rig::new(680., 1.);
    rig.click(rig.header().left.unwrap().center());
    rig.app.ui.win.checks = true;
    rig.settle();
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    assert_eq!(rig.visible(), (true, false));
}

/// With the inspector docked and the project panel floating, the inspector stays live: the floating panel's dismissal layer
/// covers only the drawing, so a click or a scroll there reaches the inspector and the floating panel stays open.
#[test]
fn the_docked_inspector_stays_live_beside_a_floating_panel() {
    for (width, scale) in [(960., 1.), (1354., 1.25)] {
        let mut rig = Rig::new(width, scale);
        rig.click(rig.header().left.unwrap().center());
        assert_eq!(rig.visible(), (true, true), "{width} at {scale}");
        assert!(
            rig.app.ui.overlay().is_some(),
            "the project panel floats at {width}"
        );
        let inspector = egui::pos2(width - crate::right_w(&rig.ctx) / 2.0, 320.);
        let overlay = egui::Id::unique("panel_overlay");
        assert_ne!(
            rig.ctx.layer_id_at(inspector).map(|l| l.id),
            Some(overlay),
            "the floating panel's layer covers the docked inspector at {width}"
        );
        rig.click(inspector);
        assert_eq!(
            rig.visible(),
            (true, true),
            "a click in the inspector keeps the floating panel"
        );
        // the drawing still closes it
        rig.click(egui::pos2(width * 0.5, 320.));
        assert_eq!(rig.visible(), (false, true));
    }
}

#[test]
fn tab_enters_the_on_demand_panel_instead_of_the_docked_inspector() {
    let mut rig = Rig::new(960., 1.);
    rig.click(rig.header().left.unwrap().center());
    rig.frame(vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.settle();
    let id = rig
        .ctx
        .memory(|m| m.focused())
        .expect("Tab reaches a control");
    let focused = rig.ctx.read_response(id).unwrap();
    assert_eq!(focused.layer_id.id, egui::Id::unique("panel_overlay"));
    assert!(focused.rect.is_positive());
}

#[test]
fn header_overflow_changes_step_and_keeps_checks_and_export_visible() {
    // Force the last fold independently of the test machine's language.
    let mut rig = Rig::new(520., 1.5);
    let header = rig.header();
    let menu = header.overflow.expect("numbered tabs do not fit");
    assert!(menu.right() <= header.checks.left());
    assert!(header.checks.right() <= header.export.left());
    assert!(header.export.right() <= header.controls.left());
    rig.click(menu.center());
    let design = rig.label("Design").expect("Design in overflow");
    rig.click(design);
    assert_eq!(rig.app.ui.step, Step::Design);
}

#[test]
fn narrow_header_opens_the_existing_warnings_and_export_review() {
    for scale in [1., 1.5] {
        let mut rig = Rig::new(680., scale);
        rig.click(rig.header().checks.center());
        assert!(rig.app.ui.win.checks);
        rig.app.ui.win.checks = false;
        rig.settle();
        rig.click(rig.header().export.center());
        assert!(rig.app.ui.win.export || rig.app.ui.win.export_warn);
    }
}

/// A panel toggle run from a step without that panel (View menu, palette) goes to the step that has it and opens it,
/// rather than flipping a preference nobody can see.
#[test]
fn panel_toggles_switch_to_the_step_that_has_the_panel() {
    let mut rig = Rig::new(680., 1.);
    rig.app.ui.step = Step::Export;
    rig.settle();
    rig.app
        .run_action(&rig.ctx, crate::app::actions::ActionId::ShowLeft);
    rig.settle();
    assert_eq!(rig.app.ui.step, Step::Design);
    assert_eq!(rig.visible(), (true, false));
    rig.app
        .run_action(&rig.ctx, crate::app::actions::ActionId::ShowRight);
    rig.settle();
    // Design has its own inspector. Opening it replaces the floating navigator in place.
    assert_eq!(rig.app.ui.step, Step::Design);
    assert_eq!(rig.visible(), (false, true));
}

#[test]
fn a_click_on_the_status_bar_closes_the_overlay_and_keeps_the_selection() {
    let mut rig = Rig::new(680., 1.);
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.click(rig.header().left.unwrap().center());
    assert_eq!(rig.visible(), (true, false));
    rig.click(egui::pos2(rig.width * 0.5, 636.));
    assert_eq!(rig.visible(), (false, false));
    assert!(rig.app.doc.selection().contains(&first));
}

#[test]
fn opening_a_header_menu_keeps_the_overlay() {
    let mut rig = Rig::new(680., 1.);
    rig.click(rig.header().left.unwrap().center());
    assert_eq!(rig.visible(), (true, false));
    let header = rig.header();
    let menu = header
        .burger
        .or(header.menus)
        .expect("the menus or their ☰ button are in the header");
    rig.click(menu.center());
    assert_eq!(rig.visible(), (true, false));
}

#[test]
fn checks_require_the_current_generation_and_completed_checks() {
    let mut rig = Rig::new(680., 1.);
    let action = crate::app::actions::action(crate::app::actions::ActionId::Checks);
    assert_eq!((action.why)(&rig.app), None);
    rig.app.tp.state.gen_pending = true;
    assert!((action.why)(&rig.app).is_some());
    rig.app.tp.state.gen_pending = false;
    rig.app.tp.state.out_ver += 1;
    assert!((action.why)(&rig.app).is_some());
}

#[test]
fn picking_geometry_keeps_the_operation_until_escape_then_preserves_the_shape() {
    let mut rig = Rig::new(1354., 1.);
    let op = rig.app.doc.data().ops[0].id;
    rig.app.inspect_operation(&rig.ctx, op);
    rig.app.doc.sel_mut().clear();
    rig.settle();
    let shape = &rig.app.doc.data().loops[0];
    let id = shape.id;
    let [x, y] = patiocnc_core::shapes::points(shape)[1];
    let c = &rig.app.canvas;
    let position = crate::canvas::central_rect(&rig.ctx).min
        + c.offset
        + egui::vec2(x as f32, -(y as f32)) * c.scale;
    rig.click(position);
    assert!(rig.app.doc.selection().contains(&id));
    assert_eq!(rig.app.doc.data().act, Some(op));
    rig.escape();
    assert_eq!(rig.app.doc.data().act, None);
    assert!(rig.app.doc.selection().contains(&id));
}

#[test]
fn navigation_opens_an_on_demand_panel_and_step_changes_dismiss_it() {
    let mut rig = Rig::new(1354., 1.5);
    assert_eq!(rig.visible(), (false, false));
    rig.app.ui.show_operations();
    rig.settle();
    assert_eq!(rig.visible(), (false, true));
    rig.app.ui.step = Step::Design;
    rig.settle();
    assert_eq!(rig.app.ui.overlay(), None);
    rig.app
        .run_action(&rig.ctx, crate::app::actions::ActionId::Stock);
    rig.settle();
    assert_eq!(rig.visible(), (false, true));
}

fn drag(rig: &mut Rig, from: egui::Pos2, to: egui::Pos2) {
    rig.frame(vec![egui::Event::PointerMoved(from)]);
    rig.frame(vec![egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.frame(vec![egui::Event::PointerMoved(to)]);
    rig.frame(vec![egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.settle();
}

fn double_click(rig: &mut Rig, pos: egui::Pos2) {
    rig.frame(vec![egui::Event::PointerMoved(pos)]);
    for _ in 0..2 {
        for pressed in [true, false] {
            rig.time -= 0.05;
            rig.frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    }
    rig.settle();
}

#[test]
fn dragging_docked_side_panel_edges_resizes_clamps_and_resets() {
    let mut rig = Rig::new(1440., 1.);
    assert_eq!(rig.visible(), (true, true));
    let y = 320.;
    // Drag left panel edge wider, then past min, then double-click to reset.
    drag(&mut rig, egui::pos2(crate::LEFT_W, y), egui::pos2(340., y));
    assert!(
        (rig.app.ui.left_width - 340.).abs() < 1.0,
        "got {}",
        rig.app.ui.left_width
    );
    drag(&mut rig, egui::pos2(340., y), egui::pos2(80., y));
    assert!((rig.app.ui.left_width - crate::LEFT_MIN_W).abs() < 1.0);
    // Double-click the edge to restore the default width.
    let edge = egui::pos2(rig.app.ui.left_width, y);
    double_click(&mut rig, edge);
    assert!(
        (rig.app.ui.left_width - crate::LEFT_W).abs() < 1.0,
        "got {}",
        rig.app.ui.left_width
    );

    // Drag right panel edge wider, then past canvas budget (1440 - 560 - 264 = 616).
    let w = rig.width;
    let right_edge = w - crate::RIGHT_W;
    drag(&mut rig, egui::pos2(right_edge, y), egui::pos2(w - 450., y));
    assert!(
        (rig.app.ui.right_width - 450.).abs() < 1.0,
        "got {}",
        rig.app.ui.right_width
    );
    drag(&mut rig, egui::pos2(w - 450., y), egui::pos2(100., y));
    assert!(
        (rig.app.ui.right_width - 616.).abs() < 1.0,
        "got {}",
        rig.app.ui.right_width
    );
    assert_eq!(
        rig.visible(),
        (true, true),
        "dragging must not undock the other panel"
    );
    // Double-click resets right panel width.
    let r_edge = egui::pos2(w - rig.app.ui.right_width, y);
    double_click(&mut rig, r_edge);
    assert!(
        (rig.app.ui.right_width - crate::RIGHT_W).abs() < 1.0,
        "got {}",
        rig.app.ui.right_width
    );
}

#[test]
fn dragging_floating_overlay_panel_edge_resizes_without_dismissing() {
    let mut rig = Rig::new(1000., 1.);
    // At 1000px, right docks and left is on demand.
    rig.app.ui.toggle_panel(Side::Left);
    rig.settle();
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    drag(
        &mut rig,
        egui::pos2(crate::LEFT_W, 320.),
        egui::pos2(330., 320.),
    );
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    assert!(
        (rig.app.ui.left_width - 330.).abs() < 1.0,
        "got {}",
        rig.app.ui.left_width
    );
}

#[test]
fn tab_from_the_canvas_reveals_the_navigator_and_escape_restores_the_drawing() {
    for step in [Step::Design, Step::Operations] {
        let mut rig = Rig::new(680., 1.5);
        rig.app.ui.step = step;
        rig.settle();
        assert_eq!(rig.visible(), (false, false));
        rig.frame(vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        rig.settle();
        assert_eq!(rig.visible(), (true, false));
        let id = rig.ctx.memory(|m| m.focused()).expect("keyboard entry");
        let focused = rig.ctx.read_response(id).unwrap();
        assert_eq!(focused.layer_id.id, overlay_id());
        assert!(focused.interact_rect.is_positive());
        rig.escape();
        rig.settle();
        assert_eq!(rig.visible(), (false, false));
    }
}

#[test]
fn hiding_the_layer_picker_owner_releases_escape_and_tab() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.ui.step = Step::Design;
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.settle();
    let swatch = egui::pos2(24., rig.label("Layer 1").unwrap().y);
    rig.click(swatch);
    assert!(crate::widgets::any_popup_open(&rig.ctx));
    rig.escape();
    assert!(rig.app.doc.selection().contains(&first));
    rig.click(swatch);
    assert!(crate::widgets::any_popup_open(&rig.ctx));
    rig.click(rig.header().left.unwrap().center());
    assert!(!crate::widgets::any_popup_open(&rig.ctx));
    rig.escape();
    assert!(rig.app.doc.selection().is_empty());
    rig.frame(vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.settle();
    assert!(rig.visible().0);
}

#[test]
fn compact_guides_keeps_both_path_toggles_clickable() {
    // The German labels fill the bar at the minimum width. Isolate the global language.
    if std::env::var_os("PATIOCNC_TEST_COMPACT_GUIDES").is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "frame::tests::compact_guides_keeps_both_path_toggles_clickable",
                "--nocapture",
            ])
            .env("PATIOCNC_TEST_COMPACT_GUIDES", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let mut rig = Rig::new(680., 1.5);
    patiocnc_core::i18n::set_language("de");
    rig.app.ui.theme.size = 22.;
    crate::theme::apply_style(&rig.ctx, &rig.app.ui.theme);
    crate::theme::apply_fonts(&rig.ctx, false);
    rig.app.ui.step = Step::Design;
    rig.settle();
    assert!(
        rig.label("Rapids").is_none(),
        "{:?}",
        rig.labels
            .iter()
            .filter(|(_, p)| p.y > 485.)
            .collect::<Vec<_>>()
    );
    rig.click(rig.label("Guides").or_else(|| rig.label("…")).unwrap());
    let before = rig.app.canvas.overlays;
    rig.click(rig.label("Rapids").unwrap());
    rig.click(rig.label("Toolpaths").unwrap());
    assert_ne!(rig.app.canvas.overlays.rapids, before.rapids);
    assert_ne!(rig.app.canvas.overlays.toolpath, before.toolpath);
    rig.escape();
    assert!(!crate::widgets::any_popup_open(&rig.ctx));
}

#[test]
fn guides_and_snap_dismiss_before_the_selection_or_operation() {
    for (step, menu) in [(Step::Operations, "Guides"), (Step::Design, "Snap")] {
        let mut rig = Rig::new(1354., 1.);
        rig.app.ui.step = step;
        let id = rig.app.doc.data().ops[0].id;
        let first = rig.app.doc.data().loops[0].id;
        rig.app.doc.set_selection([first].into_iter().collect());
        rig.app.doc.set_active_op(Some(id));
        rig.settle();
        rig.click(rig.label(menu).unwrap());
        assert!(crate::widgets::any_popup_open(&rig.ctx));
        rig.escape();
        assert!(!crate::widgets::any_popup_open(&rig.ctx));
        assert_eq!(rig.app.doc.data().act, Some(id));
        assert!(rig.app.doc.selection().contains(&first));
        rig.escape();
        if step == Step::Operations {
            assert!(rig.app.doc.data().act.is_none());
        } else {
            assert!(rig.app.doc.selection().is_empty());
        }
    }
}

#[test]
fn dismissing_help_and_checks_preserves_multi_edit_and_geometry() {
    let mut rig = Rig::new(1354., 1.);
    let app = &mut rig.app;
    let selected: std::collections::BTreeSet<_> =
        app.doc.data().ops.iter().map(|op| op.id).collect();
    app.ui.op_sel = selected.clone();
    let shapes: patiocnc_core::selection::Selection =
        app.doc.data().loops.iter().map(|l| l.id).collect();
    app.doc.set_selection(shapes.clone());
    app.ui.win.checks = true;
    rig.settle();
    rig.app.ui.win.shortcuts = true;
    rig.settle();
    rig.escape();
    assert!(!rig.app.ui.win.shortcuts);
    assert!(rig.app.ui.win.checks);
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    assert_eq!(rig.app.ui.op_sel, selected);
    assert_eq!(rig.app.doc.selection(), &shapes);
    rig.escape();
    assert!(rig.app.ui.op_sel.is_empty());
    assert_eq!(rig.app.doc.selection(), &shapes);
}

fn drag_with(rig: &mut Rig, button: egui::PointerButton, from: egui::Pos2, to: egui::Pos2) {
    rig.frame(vec![egui::Event::PointerMoved(from)]);
    rig.frame(vec![egui::Event::PointerButton {
        pos: from,
        button,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.frame(vec![egui::Event::PointerMoved(to)]);
    rig.frame(vec![egui::Event::PointerButton {
        pos: to,
        button,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.settle();
}

#[test]
fn hover_divider_highlight_is_visible_in_brand_theme() {
    let mut rig = Rig::new(1440., 1.);
    let k = crate::theme::tokens(&rig.ctx);
    let edge = egui::pos2(LEFT_W, 320.);
    rig.frame(vec![egui::Event::PointerMoved(edge)]);
    let out = rig.frame_out(vec![egui::Event::PointerMoved(edge)]);
    let has_hover_vline = out.shapes.iter().any(|cs| match &cs.shape {
        egui::Shape::LineSegment { points, stroke } => {
            (points[0].x - LEFT_W).abs() < 0.5
                && (points[1].x - LEFT_W).abs() < 0.5
                && (points[1].y - points[0].y).abs() > 100.0
                && stroke.width > 0.0
                && stroke.color == k.line_strong
        }
        _ => false,
    });
    assert!(
        has_hover_vline,
        "hovering the left divider in Brand theme must paint a visible line_strong stroke"
    );
}

#[test]
fn clicking_and_double_clicking_outer_grab_strip_does_not_dismiss_floating_or_click_canvas() {
    // Floating left overlay: outer half of grab strip sits over the dismissal backdrop.
    let mut rig = Rig::new(1000., 1.);
    rig.app.ui.toggle_panel(Side::Left);
    rig.settle();
    drag(&mut rig, egui::pos2(LEFT_W, 320.), egui::pos2(330., 320.));
    assert_eq!(rig.app.ui.left_width, 330.);
    // Single-click 3 pt outside the floating panel edge: stays open and width does not jump.
    rig.click(egui::pos2(333., 320.));
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    assert_eq!(rig.app.ui.left_width, 330.);
    // Double-click 3 pt outside the floating panel edge: stays open and resets to default.
    double_click(&mut rig, egui::pos2(333., 320.));
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    assert_eq!(rig.app.ui.left_width, LEFT_W);

    // Docked right panel in Design: outer half of grab strip sits over the 2D canvas.
    let mut rig = Rig::new(1440., 1.);
    rig.app.ui.step = Step::Design;
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.settle();
    let w = rig.width;
    drag(
        &mut rig,
        egui::pos2(w - RIGHT_W, 320.),
        egui::pos2(w - 450., 320.),
    );
    assert_eq!(rig.app.ui.right_width, 450.);
    // Click and double-click 3 pt into the canvas side of the grab handle: keeps selection and resets.
    rig.click(egui::pos2(w - 453., 320.));
    assert!(
        rig.app.doc.selection().contains(&first),
        "clicking outer grab strip must not click through to canvas"
    );
    assert_eq!(rig.app.ui.right_width, 450.);
    double_click(&mut rig, egui::pos2(w - 453., 320.));
    assert!(
        rig.app.doc.selection().contains(&first),
        "double-clicking outer grab strip must not click through to canvas"
    );
    assert_eq!(rig.app.ui.right_width, RIGHT_W);
}

#[test]
fn secondary_and_middle_drag_on_divider_do_not_resize_panel() {
    let mut rig = Rig::new(1440., 1.);
    let w = rig.width;
    for btn in [egui::PointerButton::Secondary, egui::PointerButton::Middle] {
        drag_with(
            &mut rig,
            btn,
            egui::pos2(LEFT_W, 320.),
            egui::pos2(380., 320.),
        );
        drag_with(
            &mut rig,
            btn,
            egui::pos2(w - RIGHT_W, 320.),
            egui::pos2(w - 480., 320.),
        );
    }
    assert_eq!(rig.app.ui.left_width, LEFT_W);
    assert_eq!(rig.app.ui.right_width, RIGHT_W);
}

#[test]
fn non_integer_scale_and_save_roundtrip_never_undock_opposite_panel() {
    // Non-integer desktop font scale (17 px -> scale = 51/44 ≈ 1.1591): budget at 1354 is 704.9091.
    let mut rig = Rig::new(1354., 17.0 / crate::theme::DEFAULT_FONT_SIZE);
    rig.app.ui.left_width = 200.0;
    rig.settle();
    assert_eq!(rig.visible(), (true, true));
    let scale = crate::theme::text_scale(&rig.ctx);
    let r_edge = rig.width - rig.app.ui.panel_width_scaled(Side::Right, scale);
    drag(&mut rig, egui::pos2(r_edge, 320.), egui::pos2(100., 320.));
    assert_eq!(
        rig.visible(),
        (true, true),
        "dragging right past fractional budget must not undock left"
    );
    let saved = rig.app.current_settings(&rig.ctx);
    rig.app.apply_settings(saved);
    rig.settle();
    assert_eq!(
        rig.visible(),
        (true, true),
        "reloading saved widths must not undock left"
    );

    // Exact integer budget at scale 1.5 (1780 - 560*1.5 = 940, left = 396, remaining = 544 -> 544/1.5 = 362.67).
    let mut rig = Rig::new(1780., 1.5);
    assert_eq!(rig.visible(), (true, true));
    let r_edge = rig.width - rig.app.ui.panel_width_scaled(Side::Right, 1.5);
    drag(&mut rig, egui::pos2(r_edge, 320.), egui::pos2(100., 320.));
    assert_eq!(rig.visible(), (true, true));
    let saved = rig.app.current_settings(&rig.ctx);
    rig.app.apply_settings(saved);
    rig.settle();
    assert_eq!(
        rig.visible(),
        (true, true),
        "saving and reloading at scale 1.5 must not round past budget and undock left"
    );
}

#[test]
fn shrinking_floating_panel_when_dock_pref_is_false_docks_without_vanishing() {
    let mut rig = Rig::new(1150., 1.);
    rig.app.ui.show_left = false;
    rig.settle();
    rig.app.ui.toggle_panel(Side::Left);
    rig.settle();
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    // Shrinking left from 264 to 210 makes 210 + 360 = 570 <= 590 (fits docked).
    drag(&mut rig, egui::pos2(LEFT_W, 320.), egui::pos2(210., 320.));
    assert_eq!(rig.app.ui.overlay(), None);
    assert_eq!(
        rig.visible(),
        (true, true),
        "panel must stay visible as docked instead of vanishing mid-drag"
    );
    assert!(rig.app.ui.show_left);
}

#[test]
fn floating_wide_panel_on_narrow_scaled_window_keeps_dismiss_strip_clear_of_window_edges() {
    let mut rig = Rig::new(680., 1.5);
    rig.app.ui.right_width = RIGHT_MAX_W;
    rig.app.ui.left_width = LEFT_MAX_W;
    rig.settle();
    rig.app.ui.toggle_panel(Side::Right);
    rig.settle();
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Right)));
    // Left dismiss strip (60 px at scale 1.5) stays clear of the window's West resize edge.
    rig.click(egui::pos2(20., 320.));
    assert_eq!(rig.app.ui.overlay(), None);

    rig.app.ui.toggle_panel(Side::Left);
    rig.settle();
    assert_eq!(rig.app.ui.overlay(), Some((Step::Operations, Side::Left)));
    // Right dismiss strip (60 px at scale 1.5) stays clear of the window's East resize edge.
    rig.click(egui::pos2(660., 320.));
    assert_eq!(rig.app.ui.overlay(), None);
}

#[test]
fn off_center_click_preserves_width_and_drag_preserves_grab_offset_and_repaints() {
    let mut rig = Rig::new(1440., 1.);
    // Stationary click 3 pt off-center must not jump width.
    rig.click(egui::pos2(LEFT_W + 3., 320.));
    assert_eq!(rig.app.ui.left_width, LEFT_W);
    // Dragging +40 pt from 3 pt off-center must move width by +40 pt (not +43 pt).
    let from = egui::pos2(LEFT_W + 3., 320.);
    let to = egui::pos2(LEFT_W + 43., 320.);
    rig.frame(vec![egui::Event::PointerMoved(from)]);
    rig.frame(vec![egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    let out = rig.frame_out(vec![egui::Event::PointerMoved(to)]);
    assert_eq!(rig.app.ui.left_width, LEFT_W + 40.);
    assert_eq!(
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        std::time::Duration::ZERO,
        "width change must request an immediate repaint"
    );
    rig.frame(vec![egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    rig.settle();
}

#[test]
fn double_click_reset_clamps_to_docked_budget_and_action_resets_both() {
    let mut rig = Rig::new(1440., 1.);
    // Budget at 1440 is 880. Shrink left to 180 and widen right to 640 (both docked: 820 <= 880).
    rig.app.ui.left_width = LEFT_MIN_W;
    rig.app.ui.right_width = RIGHT_MAX_W;
    rig.settle();
    assert_eq!(rig.visible(), (true, true));
    // Double-clicking left resets as close to LEFT_W (264) as fits without undocking (880 - 640 = 240).
    double_click(&mut rig, egui::pos2(LEFT_MIN_W, 320.));
    assert_eq!(rig.app.ui.left_width, 240.);
    assert_eq!(rig.visible(), (true, true));

    // Action resets both widths to defaults and reports disabled reason once at defaults.
    let act = crate::app::actions::action(crate::app::actions::ActionId::ResetPanelWidths);
    assert_eq!((act.why)(&rig.app), None);
    rig.app
        .run_action(&rig.ctx, crate::app::actions::ActionId::ResetPanelWidths);
    assert_eq!(rig.app.ui.left_width, LEFT_W);
    assert_eq!(rig.app.ui.right_width, RIGHT_W);
    assert!((act.why)(&rig.app).is_some());
}
mod preset;
