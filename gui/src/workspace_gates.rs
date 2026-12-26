//! The gates of the last workspace packages (docs/plans/workspace.md: U4a, U4b, U4c), written before the packages against what
//! is on screen, not against how it is built. Each package takes the `#[ignore]` off its own tests.
use crate::app::{App, Step, ToolWin};
use eframe::egui::{self, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use patiocnc_core::checks::{Finding, Kind};
use patiocnc_core::i18n::tr;
use patiocnc_core::tools::offset;

const STEPS: [Step; 3] = [Step::Design, Step::Operations, Step::Export];

struct Rig {
    app: App,
    ctx: egui::Context,
    time: f64,
    /// Every text on screen, with the part of it that is not clipped away.
    texts: Vec<(String, Rect)>,
}

impl Rig {
    /// Two operations, made and checked, at the smallest desktop window.
    fn new() -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        (app.ui.show_left, app.ui.show_right) = (true, true);
        app.ui.step = Step::Operations;
        app.regenerate();
        app.finish_checks();
        let mut rig = Self {
            app,
            ctx: crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE),
            time: 0.,
            texts: vec![],
        };
        rig.settle();
        rig
    }

    /// A warning with a place, a clamp collision and a warning about the job as a whole, all of the program on hand.
    fn with_findings() -> Self {
        let mut rig = Self::new();
        let finding = |kind, op, msg: &str, clamps| Finding {
            remedy: None,
            kind,
            op,
            mv: op.map(|_| 0),
            at: [0.0; 3],
            count: 1,
            msg: msg.into(),
            clamps,
        };
        rig.app.tp.state.checks.set(
            vec![
                (0, finding(Kind::TooDeep, Some(1), DEEP, vec![])),
                (0, finding(Kind::Clamp, Some(0), CLAMP, vec![0])),
                (0, finding(Kind::OutOfArea, None, AREA, vec![])),
            ],
            rig.app.doc.data(),
        );
        rig.app.tp.state.clamp_hits = vec![(0, vec![0])];
        rig.app.tp.state.checks_ver = rig.app.tp.state.out_ver;
        rig.settle();
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                egui::Shape::Text(t) => {
                    let seen = t.galley.rect.translate(t.pos.to_vec2()).intersect(clip);
                    if seen.is_positive() {
                        out.push((t.galley.text().to_string(), seen));
                    }
                }
                _ => {}
            }
        }
        self.time += 0.1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1354., 640.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        crate::csd::tab_hook(&self.ctx, &mut input);
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.texts.clear();
        for s in &out.shapes {
            walk(&s.shape, s.clip_rect, &mut self.texts);
        }
    }

    /// Five frames, and in 3D as many more as the replay needs to get where the playback is: until then it names the operation it
    /// has reached. How far it comes in a frame depends on how busy the computer is.
    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
        let start = std::time::Instant::now();
        while self.app.ui.shows_3d() && self.app.ui.v3.catching_up {
            assert!(start.elapsed().as_secs() < 60, "the replay never got there");
            self.frame(vec![]);
        }
    }

    fn step(&mut self, step: Step) {
        self.app.ui.step = step;
        self.settle();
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
        self.settle();
    }

    fn escape(&mut self) {
        self.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        self.settle();
    }

    /// Where a text that contains `what` is on screen, once per place.
    fn all(&self, what: &str) -> Vec<Rect> {
        self.texts
            .iter()
            .filter(|(t, _)| t.contains(what))
            .map(|(_, r)| *r)
            .collect()
    }

    /// The one control with exactly this label.
    fn button(&self, label: &str) -> Rect {
        let found: Vec<Rect> = self
            .texts
            .iter()
            .filter(|(t, _)| t == label)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(found.len(), 1, "{label} is on screen once: {found:?}");
        found[0]
    }

    fn open_checks(&mut self) {
        let header: crate::csd::HeaderLayout = self
            .ctx
            .data(|d| d.get_temp(egui::Id::unique("header_layout")))
            .unwrap();
        self.click(header.checks.center());
    }

    /// The windows, bars and panels that lie over the drawing (egui layers above the background, without tooltips).
    fn over_the_drawing(&self) -> Vec<egui::LayerId> {
        let canvas = crate::canvas::central_rect(&self.ctx);
        let mut found: Vec<egui::LayerId> = vec![];
        for x in 1..20 {
            for y in 1..20 {
                let p = canvas.lerp_inside(vec2(x as f32 / 20., y as f32 / 20.));
                if let Some(l) = self.ctx.layer_id_at(p) {
                    if l.order != egui::Order::Background && !found.contains(&l) {
                        found.push(l);
                    }
                }
            }
        }
        found
    }
}

const DEEP: &str = "Operation 2 cuts 4 mm deeper than its cutter is long.";
const CLAMP: &str = "Operation 1 runs into clamp 1 on its way in.";
const AREA: &str = "The job is 12 mm wider than the machine.";

// ---- U4a: one Checks list ----

/// W8: a finding is said in words in one place, the list; everything else counts or links. That goes for each stage.
#[test]
fn a_finding_is_said_once_and_only_in_the_list() {
    let mut rig = Rig::with_findings();
    for step in STEPS {
        rig.step(step);
        for msg in [DEEP, CLAMP, AREA] {
            assert_eq!(rig.all(msg).len(), 0, "{step:?}: closed list, {msg}");
        }
        rig.open_checks();
        for msg in [DEEP, CLAMP, AREA] {
            assert_eq!(rig.all(msg).len(), 1, "{step:?}: open list, {msg}");
        }
        rig.open_checks();
        assert_eq!(rig.all(DEEP).len(), 0, "{step:?}: the button closes it too");
    }
}

/// The export review counts the findings first and leads to the list; it no longer prints them.
#[test]
fn the_export_review_counts_the_findings_and_links_to_the_list() {
    let mut rig = Rig::with_findings();
    rig.app.ui.win.export = true;
    rig.settle();
    for msg in [DEEP, CLAMP, AREA] {
        assert_eq!(rig.all(msg).len(), 0, "{msg}");
    }
    let link = rig.button(tr("Review warnings…"));
    let job = rig.all(tr("Review job"))[0];
    assert!(
        link.bottom() <= job.top(),
        "above the operations, however many there are"
    );
    rig.click(link.center());
    assert!(!rig.app.ui.win.export, "the review gives way to the list");
    assert_eq!(rig.all(DEEP).len(), 1);
}

/// A finding leads to its operation: the operation becomes the inspector's subject and the list does not cover it.
#[test]
fn a_finding_opens_its_operation_beside_the_list() {
    let mut rig = Rig::with_findings();
    rig.step(Step::Export);
    let second = rig.app.doc.data().ops[1].id;
    rig.open_checks();
    let rows = rig.all(DEEP);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = rows[0];
    let go = rig
        .all(tr("Go to operation"))
        .into_iter()
        .filter(|r| r.top() >= row.top())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the finding leads to its operation");
    rig.click(go.center());
    assert_eq!(rig.app.ui.step, Step::Operations);
    assert_eq!(rig.app.doc.data().act, Some(second));
    assert_eq!(rig.all(DEEP).len(), 1, "the list stays while it is fixed");
    let inspector = rig.app.ui.panel_width_scaled(crate::frame::Side::Right, 1.);
    assert!(
        rig.all(DEEP)[0].right() <= 1354. - inspector,
        "beside the form, not over it"
    );
}

/// The clamp collision counts like every other finding (audit P1-5).
#[test]
fn the_header_counts_a_clamp_collision() {
    let mut rig = Rig::with_findings();
    rig.app.tp.state.checks.set(
        vec![(
            0,
            Finding {
                remedy: None,
                kind: Kind::Clamp,
                op: Some(0),
                mv: Some(0),
                at: [0.0; 3],
                count: 1,
                msg: CLAMP.into(),
                clamps: vec![0],
            },
        )],
        rig.app.doc.data(),
    );
    rig.settle();
    let header: crate::csd::HeaderLayout = rig
        .ctx
        .data(|d| d.get_temp(egui::Id::unique("header_layout")))
        .unwrap();
    assert!(
        rig.texts
            .iter()
            .any(|(t, r)| t.trim() == "1" && header.checks.expand(4.).contains_rect(*r)),
        "the count is on the Checks button"
    );
}

// ---- U4b: Preview ----

/// S6: the export action has one control on screen in every stage, and it is the header's.
#[test]
fn export_has_one_control_in_every_stage() {
    let mut rig = Rig::new();
    for step in STEPS {
        rig.step(step);
        let r = rig.button(tr("Export G-code…"));
        assert!(r.bottom() <= crate::csd::HEADER_H, "{step:?}: {r:?}");
    }
}

/// W6: only the label changes. What a settings file and a script call the stage stays `export`.
#[test]
fn a_layout_saved_before_preview_opens_in_the_same_stage() {
    let mut rig = Rig::new();
    let mut ws = rig.app.capture_workspace();
    (ws.step, ws.export_tab) = ("export".into(), "gcode".into());
    rig.app.apply_workspace(&ws);
    rig.settle();
    assert_eq!(rig.app.ui.step, Step::Export);
    assert_eq!(rig.app.ui.step.as_str(), "export");
    assert_eq!(rig.app.ui.export_tab.as_str(), "gcode");
    assert_eq!(rig.app.capture_workspace().step, "export");
}

/// The operations are in the navigator in Preview, once, and nowhere else.
#[test]
fn preview_has_the_operation_list_on_the_left_only() {
    let mut rig = Rig::new();
    rig.step(Step::Export);
    assert!(rig.app.ui.panel_visible(crate::frame::Side::Left));
    assert_eq!(Step::Export.label(), "Preview");
    let name = patiocnc_core::objects::operation_name(&rig.app.doc.data().ops[0]).to_string();
    let rows = rig.all(&name);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].right() <= crate::frame::LEFT_W);
}

/// F6: Job setup opens over the summary and goes back to it without leaving Preview.
#[test]
fn job_setup_opens_and_returns_in_preview() {
    let mut rig = Rig::new();
    rig.step(Step::Export);
    rig.app
        .run_action(&rig.ctx.clone(), crate::app::actions::ActionId::Stock);
    rig.settle();
    assert_eq!(rig.app.ui.step, Step::Export);
    assert_eq!(rig.all(tr("Job summary")).len(), 0);
    let back = rig.button(tr("Back to summary"));
    rig.click(back.center());
    assert_eq!(rig.app.ui.step, Step::Export);
    assert_eq!(rig.all(tr("Job summary")).len(), 1);
}

// ---- U4c: tools as tasks in the inspector ----

fn offset_rig() -> Rig {
    let mut rig = Rig::new();
    rig.app.ui.step = Step::Design;
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.settle();
    rig.app.open_tool_window(ToolWin::Shape(offset::ID));
    rig.settle();
    rig
}

/// S3: nothing lies over the drawing while a tool is open, and the canvas keeps its size.
#[test]
fn an_open_tool_leaves_the_drawing_clear() {
    let mut rig = offset_rig();
    assert_eq!(rig.over_the_drawing(), vec![]);
    let with = crate::canvas::central_rect(&rig.ctx);
    rig.escape();
    assert_eq!(crate::canvas::central_rect(&rig.ctx), with);
}

/// The buttons are pinned: they are where they were after Apply has said something (audit P2-3).
#[test]
fn the_buttons_of_a_tool_do_not_move() {
    let mut rig = offset_rig();
    let (apply, close) = (rig.button(tr("Apply")), rig.button(tr("Close")));
    assert!(apply.top() > 640. - 90., "at the bottom: {apply:?}");
    rig.click(apply.center());
    assert!(rig.app.tools.host.is_open(offset::ID));
    assert_eq!(rig.button(tr("Apply")), apply);
    assert_eq!(rig.button(tr("Close")), close);
}

/// Esc ends the task and the inspector goes back to what it showed.
#[test]
fn the_inspector_returns_when_a_tool_ends() {
    let mut rig = offset_rig();
    rig.escape();
    let before: Vec<String> = rig.texts.iter().map(|(t, _)| t.clone()).collect();
    assert_eq!(
        rig.all(tr("Keep proportions")).len(),
        1,
        "the Shapes subject"
    );
    rig.app.open_tool_window(ToolWin::Shape(offset::ID));
    rig.settle();
    assert_eq!(rig.all(tr("Keep proportions")).len(), 0);
    rig.escape();
    assert!(!rig.app.tools.host.is_open(offset::ID));
    let after: Vec<String> = rig.texts.iter().map(|(t, _)| t.clone()).collect();
    assert_eq!(before, after);
    assert!(
        !rig.app.doc.selection().is_empty(),
        "the selection is still there"
    );
}

/// F1 to F3 as numbers: with a shape selected the drawing is at least 650 points wide and nothing lies over it.
#[test]
fn a_selected_shape_leaves_650_points_of_drawing() {
    let mut rig = Rig::new();
    rig.app.ui.step = Step::Design;
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into_iter().collect());
    rig.settle();
    assert!(crate::canvas::central_rect(&rig.ctx).width() >= 650.);
    assert_eq!(rig.over_the_drawing(), vec![]);
}
