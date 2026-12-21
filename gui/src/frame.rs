//! Side panels share their contents and widget identities across docked and on-demand placements.
use crate::app::{App, Chrome, Step};
use eframe::egui::{self, Rect};
use patiocnc_core::workflow::panels;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Right,
}

pub struct Placement {
    /// Which of this step's two toggles would open over the drawing.
    on_demand: (bool, bool),
    /// Route operation keys before canvas gestures, even when both panels are on demand.
    operation_active: bool,
    operation_key: Option<egui::Key>,
    /// Temporary and specific to the current step. This never goes to preferences.
    open: Option<(Step, Side)>,
}

impl Placement {
    /// Until the first layout pass, assume the preferred panels dock and none overlays the drawing.
    pub fn docked() -> Self {
        Self {
            on_demand: (false, false),
            operation_active: false,
            operation_key: None,
            open: None,
        }
    }
}

pub(crate) fn overlay_id() -> egui::Id {
    egui::Id::unique("panel_overlay")
}

impl Chrome {
    pub fn panel_visible(&self, side: Side) -> bool {
        let (l, r) = panels(self.step);
        let (available, wanted, overlay) = match side {
            Side::Left => (l, self.show_left, self.placement.on_demand.0),
            Side::Right => (r, self.show_right, self.placement.on_demand.1),
        };
        available
            && if overlay {
                self.placement.open == Some((self.step, side))
            } else {
                wanted
            }
    }

    /// An explicit navigation request (e.g. Rename) must also reveal a collapsed panel.
    pub fn reveal_panel(&mut self, side: Side) {
        match side {
            Side::Left => self.show_left = true,
            Side::Right => self.show_right = true,
        }
        self.placement.open = Some((self.step, side));
    }

    pub fn toggle_panel(&mut self, side: Side) {
        let (l, r) = panels(self.step);
        match side {
            Side::Left if !l => self.step = Step::Design,
            Side::Right if !r => self.step = Step::Operations,
            _ => {
                let overlay = match side {
                    Side::Left => self.placement.on_demand.0,
                    Side::Right => self.placement.on_demand.1,
                };
                if overlay {
                    self.placement.open = (!self.panel_visible(side)).then_some((self.step, side));
                } else {
                    self.placement.open = None;
                    match side {
                        Side::Left => self.show_left = !self.show_left,
                        Side::Right => self.show_right = !self.show_right,
                    }
                }
                return;
            }
        }
        self.reveal_panel(side);
    }

    pub fn place_panels(&mut self, ctx: &egui::Context, width: f32) -> (bool, bool) {
        let (l, r) = panels(self.step);
        let (left, right) = fit_panels(
            width,
            crate::theme::text_scale(ctx),
            self.step,
            crate::left_w(ctx),
            crate::right_w(ctx),
            r && self.show_right,
        );
        self.placement.on_demand = (l && !left, r && !right);
        self.inspector = self.inspector.filter(|(step, _)| *step == self.step);
        self.placement.open = self.placement.open.filter(|&(s, side)| {
            s == self.step
                && match side {
                    Side::Left => self.placement.on_demand.0,
                    Side::Right => self.placement.on_demand.1,
                }
        });
        (l && left && self.show_left, r && right && self.show_right)
    }

    pub fn overlay(&self) -> Option<(Step, Side)> {
        self.placement.open
    }

    pub fn dismiss_from_bars(
        &mut self,
        ctx: &egui::Context,
        workspace: Rect,
        before: Option<(Step, Side)>,
    ) {
        if before.is_some()
            && self.placement.open == before
            && !crate::widgets::any_popup_open(ctx)
            && ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !workspace.contains(p))
            })
        {
            self.placement.open = None;
        }
    }

    pub fn close_overlay(&mut self) {
        self.placement.open = None;
    }

    pub fn dismiss_panel(&mut self, ctx: &egui::Context) {
        // A pending drop owns Escape and blocks keyboard reordering.
        if crate::opdrag::active(ctx) {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                crate::opdrag::cancel(ctx);
            }
            return;
        }
        let panel = self.placement.open.is_some() || self.inspector.is_some();
        let operation = self.step == Step::Operations && self.placement.operation_active;
        if (panel || operation)
            && crate::csd::dialog_layer(ctx).is_none_or(|id| id == overlay_id())
            && !self.commands.open
            && !self.tour.open
            && !crate::widgets::any_popup_open(ctx)
            && !ctx.text_edit_focused()
            && !crate::widgets::numeric_escape(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            // Text fields are excluded above. Any other focus (a section heading, the row's menu button) keeps Alt+arrows for the
            // order: egui reports focus on any widget as wanting the keyboard, which left the keys dead after a click.
            if operation && self.op_sel.len() <= 1 {
                for key in [egui::Key::ArrowUp, egui::Key::ArrowDown] {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                        self.placement.operation_key = Some(key);
                        return;
                    }
                }
            }
            if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                return;
            }
            if !panel {
                self.placement.operation_key = Some(egui::Key::Escape);
                return;
            }
            if self
                .placement
                .open
                .is_none_or(|(_, side)| side == Side::Right)
            {
                self.inspector = None;
            }
            self.placement.open = None;
        }
    }
    pub(crate) fn take_operation_key(&mut self, active: bool) -> Option<egui::Key> {
        self.placement.operation_active = active;
        self.placement.operation_key.take().filter(|_| active)
    }
}

/// Widths are actual UI points including scale. Reserve room for the inspector first, even
/// when neither panel fits. A hidden inspector releases that space to the navigator.
fn fit_panels(
    width: f32,
    scale: f32,
    step: Step,
    left: f32,
    right: f32,
    want_right: bool,
) -> (bool, bool) {
    let tools = if step == Step::Export { 0.0 } else { 40.0 };
    let budget = width - (crate::MIN_CANVAS_W + tools) * scale;
    (
        budget >= left + if want_right { right } else { 0.0 },
        budget >= right,
    )
}

impl App {
    pub fn panel_over_canvas(
        &mut self,
        ctx: &egui::Context,
        workspace: Rect,
        (step, side): (Step, Side),
    ) -> Option<(Side, Rect)> {
        let open = Some((step, side));
        if step != self.ui.step || self.ui.placement.open != open {
            return None;
        }
        let width = match side {
            Side::Left => crate::left_w(ctx),
            Side::Right => crate::right_w(ctx),
        }
        .min(workspace.width());
        let mut panel = workspace;
        match side {
            Side::Left => panel.set_width(width),
            Side::Right => panel.min.x = panel.max.x - width,
        }
        // The transparent remainder consumes a dismissal click before it can draw or select. `workspace` is what the docked
        // panels leave, so a docked inspector stays live beside the floating panel; the header stays live too, so a single
        // click switches directly between panels.
        let dismiss = egui::Area::new(overlay_id())
            .fixed_pos(workspace.min)
            .movable(false)
            .constrain(false)
            .default_size(workspace.size())
            .show(ctx, |ui| {
                ui.set_min_size(workspace.size());
                ui.set_max_size(workspace.size());
                let outside = ui.interact(
                    workspace,
                    ui.scope_id().with("outside"),
                    egui::Sense::click_and_drag(),
                );
                ui.interact(
                    panel,
                    ui.scope_id().with("inside"),
                    egui::Sense::click_and_drag(),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(panel),
                    crate::csd::trapped(|ui| {
                        ui.set_clip_rect(panel);
                        match side {
                            Side::Left => self.show_left_at(ui, width),
                            Side::Right => self.show_right_at(ui, width),
                        };
                    }),
                );
                outside.clicked()
            })
            .inner;
        crate::tour::note(
            ctx,
            if side == Side::Left { "left" } else { "right" },
            panel,
        );
        if dismiss && self.ui.placement.open == open && !crate::widgets::any_popup_open(ctx) {
            self.ui.placement.open = None;
        }
        Some((side, panel))
    }
}

#[cfg(test)]
mod tests {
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
                    "../../tests/data/two_ops_toolchange.project.json"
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
        fn frame(&mut self, events: Vec<egui::Event>) {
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
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    self.labels
                        .push((t.galley.text().into(), t.pos + t.galley.size() * 0.5));
                }
            }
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
            patiocnc_core::load_project(include_str!("../../tests/data/parts.project.json"))
                .unwrap(),
            String::new(),
        );
        let instance = rig.app.doc.data().instances[0].id;
        rig.app.enter_part_edit(instance);
        rig.settle();
        let done = rig.label("Done").expect("Part editor has a Done button");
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
                include_str!("../../tests/data/parts.project.json")
            } else {
                include_str!("../../tests/data/two_ops_toolchange.project.json")
            };
            let mut project = patiocnc_core::load_project(source).unwrap();
            let d = &mut project.data;
            let sel = match kind {
                "instance" => [d.instances[0].id].into_iter().collect(),
                "group" => {
                    for l in &mut d.loops {
                        l.ug = Some(1);
                    }
                    d.loops.iter().map(|l| l.id).collect()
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
            let name = if kind == "instance" {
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
                "../../tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json"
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
}
