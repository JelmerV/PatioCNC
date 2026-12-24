use super::*;
use crate::app::{Level, Step};
use eframe::egui::{pos2, vec2, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};
use patiocnc_core::opstate::OpState;

struct Rig {
    app: App,
    ctx: egui::Context,
    size: Vec2,
    time: f64,
    shapes: Vec<egui::Shape>,
}

fn flat(s: egui::Shape, out: &mut Vec<egui::Shape>) {
    match s {
        egui::Shape::Vec(v) => v.into_iter().for_each(|s| flat(s, out)),
        s => out.push(s),
    }
}

impl Rig {
    /// A project whose toolpath runs into a clamp and cuts too deep, with its toolpath made and checked.
    fn new(size: Vec2, scale: f32) -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!("../../../tests/data/holder_clamp.json"))
                .unwrap(),
            String::new(),
        );
        app.edit(None, |d| d.ops[0].p.depth = 16.0);
        app.regenerate();
        app.finish_checks();
        assert!(!app.tp.state.clamp_hits.is_empty());
        assert!(!crate::checkui::bar_findings(&app.tp).is_empty());
        app.ui.show_left = true;
        app.ui.show_right = true;
        let mut rig = Self {
            app,
            ctx: crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE),
            size,
            time: 0.,
            shapes: vec![],
        };
        rig.settle();
        rig
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.shapes.clear();
        for s in out.shapes {
            flat(s.shape, &mut self.shapes);
        }
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }
    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.button(pos, true);
        self.button(pos, false);
        self.settle();
    }
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for k in 1..=4 {
            self.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 4.))]);
        }
        self.button(to, false);
        self.settle();
    }
    fn scroll(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 40.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
            Event::Zoom(1.3),
        ]);
        self.settle();
    }
    fn text(&self, what: &str) -> Option<Rect> {
        self.shapes.iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text().contains(what) => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
    }
    /// Shows exactly the first `n` of: checks, clamps, message, crash report.
    fn notices(&mut self, n: usize) {
        self.app.tp.state.checks_ver = self.app.tp.state.out_ver;
        self.app.tp.finding_fixture(n > 0, n > 1);
        self.app.ui.error = None;
        if n > 2 {
            self.app.say(Level::Error, "Save failed.".into());
        }
        self.app.ui.crash_report = (n > 3).then(|| "/tmp/crash-1.txt".into());
        self.settle();
    }
    fn at(&self) -> Rect {
        self.app.canvas.notices.expect("a notice is shown")
    }
    /// Everything that decides where the drawing and the 3D scene are on screen.
    fn views(&self) -> impl PartialEq + std::fmt::Debug {
        let (c, v) = (&self.app.canvas, &self.app.ui.v3);
        (
            crate::canvas::central_rect(&self.ctx),
            c.split_rect,
            (c.view_origin, c.scale, c.offset),
            (v.yaw, v.pitch, v.dist, v.target),
        )
    }
    /// A point of the drawing on screen.
    fn on_screen(&self, p: [f64; 2]) -> Pos2 {
        let c = &self.app.canvas;
        c.view_origin + c.offset + vec2(p[0] as f32, -(p[1] as f32)) * c.scale
    }
}

impl Toolpaths {
    /// Keeps the findings of the kinds asked for, for as many frames as a test needs.
    fn finding_fixture(&mut self, checks: bool, clamps: bool) {
        use patiocnc_core::checks::{Finding, Kind};
        let finding = |kind, clamps| Finding {
            sheet: None,
            kind,
            op: Some(0),
            mv: Some(0),
            at: [0.0; 3],
            count: 1,
            msg: "Cuts deeper than the cutting length.".into(),
            clamps,
        };
        self.state.checks.clear();
        self.state.clamp_hits.clear();
        if checks {
            self.state.checks.push(0, finding(Kind::TooDeep, vec![]));
        }
        if clamps {
            self.state.checks.push(0, finding(Kind::Clamp, vec![0]));
            self.state.clamp_hits.push((0, vec![0]));
        }
    }
}

const SCREENS: [(Vec2, f32); 3] = [
    (vec2(1354., 800.), 1.),
    (vec2(1354., 640.), 1.5),
    (vec2(680., 360.), 1.),
];

fn view_kinds() -> [(Step, bool, bool); 4] {
    [
        (Step::Design, false, false),
        (Step::Operations, true, false),
        (Step::Operations, true, true),
        (Step::Export, false, false),
    ]
}

/// G8: a notice that comes or goes never moves or resizes the drawing or the 3D view, whatever the panels do.
#[test]
fn notices_never_move_or_resize_the_views() {
    for (size, scale) in SCREENS {
        let mut rig = Rig::new(size, scale);
        for (step, split, vertical) in view_kinds() {
            rig.app.ui.step = step;
            rig.app.ui.ops_split = split;
            rig.app.ui.prefs.split_vertical = vertical;
            for panels in [true, false] {
                rig.app.ui.show_left = panels;
                rig.app.ui.show_right = panels;
                rig.notices(0);
                assert_eq!(rig.app.canvas.notices, None);
                let (before, central) = (rig.views(), crate::canvas::central_rect(&rig.ctx));
                assert_eq!(rig.app.canvas.split_rect.is_some(), split);
                for n in [1, 2, 3, 4, 2, 0] {
                    rig.notices(n);
                    let what = format!("{n} notices, {step:?} {split} {vertical} {size} {scale}");
                    assert!(rig.views() == before, "{what}: {:?}", rig.views());
                    if n == 0 {
                        assert_eq!(rig.app.canvas.notices, None);
                        continue;
                    }
                    let at = rig.at();
                    let all = central.union(rig.app.canvas.split_rect.unwrap_or(central));
                    assert!(all.expand(0.5).contains_rect(at), "{what}: {at}");
                    let part = if vertical { central } else { all };
                    // one line always fits; more than that scrolls
                    let most = (part.height() * 0.6).max(45. * scale);
                    assert!(at.height() < most, "{what}: {at} {part}");
                }
            }
        }
    }
}

/// The collision with a clamp is the notice that shows when the window has no room for all.
#[test]
fn a_small_window_shows_the_clamp_collision_first() {
    let mut rig = Rig::new(vec2(680., 360.), 1.);
    rig.app.ui.step = Step::Design;
    rig.notices(4);
    let text = rig.text("runs into clamp 1").expect("it is drawn");
    assert!(rig.at().contains_rect(text), "{text} {}", rig.at());
}

/// With room for all four, they follow each other from the top without overlapping.
#[test]
fn stacked_notices_do_not_overlap() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.notices(4);
    let texts = [
        "runs into clamp 1",
        "Save failed.",
        "crash-1.txt",
        "Cuts deeper",
    ]
    .map(|t| rig.text(t).unwrap_or_else(|| panic!("{t} is drawn")));
    for w in texts.windows(2) {
        assert!(w[0].bottom() <= w[1].top(), "{w:?}");
    }
    assert!(rig.at().contains_rect(texts[0]) && rig.at().contains_rect(texts[3]));
}

#[test]
fn a_notice_takes_the_pointer_and_the_drawing_beside_it_stays_usable() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    let id = rig.app.doc.data().loops[0].id;
    let corner = patiocnc_core::shapes::points(&rig.app.doc.data().loops[0])[0];
    for n in [0, 4] {
        rig.notices(n);
        // put a corner of the first shape 60 points under the top of the view
        let y = rig.on_screen(corner).y;
        rig.app.canvas.offset.y += rig.app.canvas.view_origin.y + 60. - y;
        rig.app.canvas.view_touched = true;
        rig.app.doc.sel_mut().clear();
        rig.settle();
        let p = rig.on_screen(corner);
        rig.click(p);
        let picked = rig.app.doc.selection().contains(&id);
        assert_eq!(picked, n == 0, "{n} notices");
        if n == 0 {
            continue;
        }
        assert!(rig.at().contains(p));
        let before = rig.views();
        let edits = rig.app.doc.edit_ver();
        rig.scroll(p);
        rig.drag(p, p + vec2(120., 30.));
        assert!(rig.views() == before, "no zoom or pan");
        assert!(rig.app.doc.selection().is_empty());
        assert_eq!(rig.app.doc.edit_ver(), edits);
        // a drawing tool does not start a line on a notice
        rig.app.choose_tool(crate::app::Mode::Line);
        rig.click(p);
        assert!(rig.app.canvas.poly.is_empty());
        rig.click(pos2(p.x, rig.at().bottom() + 60.));
        assert_eq!(rig.app.canvas.poly.len(), 1, "beside it the tool works");
        rig.app.choose_tool(crate::app::Mode::Select);
        rig.scroll(pos2(p.x, rig.at().bottom() + 60.));
        assert!(rig.views() != before, "beside it the wheel zooms");
    }
}

#[test]
fn a_notice_takes_the_pointer_over_the_3d_view_and_the_cube_stays_clear_of_it() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Export;
    rig.notices(4);
    let before = rig.views();
    let p = rig.at().center();
    rig.scroll(p);
    rig.drag(p, p + vec2(90., 200.));
    assert!(rig.views() == before, "no orbit or zoom");
    let cube = rig
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("viewcube")))
        .expect("the cube is shown");
    assert!(cube.top() >= rig.at().bottom(), "{cube} {}", rig.at());
    let q = pos2(p.x, rig.at().bottom() + 200.);
    rig.drag(q, q + vec2(60., 20.));
    assert!(rig.views() != before, "beside it the view orbits");
}

/// A drag that began on the drawing goes on under a notice and ends there.
#[test]
fn a_drag_of_a_shape_goes_on_under_a_notice() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    let edge = |rig: &Rig| {
        let p = patiocnc_core::shapes::points(&rig.app.doc.data().loops[0]);
        [
            (p[0][0] * 0.7 + p[1][0] * 0.3),
            (p[0][1] * 0.7 + p[1][1] * 0.3),
        ]
    };
    let mut moved = vec![];
    for n in [0, 4] {
        rig.notices(n);
        let was = edge(&rig);
        let from = rig.on_screen(was);
        let to = pos2(from.x, rig.app.canvas.view_origin.y + 50.);
        if n > 0 {
            assert!(rig.at().contains(to) && !rig.at().contains(from));
        }
        rig.drag(from, to);
        moved.push(edge(&rig)[1] - was[1]);
        assert!(rig
            .app
            .doc
            .undo(patiocnc_core::history::Scope::All)
            .is_some());
        rig.settle();
    }
    assert!(moved[0] > 10.0, "{moved:?}");
    assert!((moved[0] - moved[1]).abs() < 1e-6, "{moved:?}");
}

#[test]
fn the_buttons_of_a_notice_work_and_escape_still_belongs_to_the_drawing() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    rig.notices(4);
    let id = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([id].into_iter().collect());
    rig.settle();
    rig.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    rig.settle();
    assert!(rig.app.doc.selection().is_empty());
    assert!(rig.app.ui.error.is_some() && rig.app.ui.crash_report.is_some());
    // the cross of the message, at the right end of its line
    let line = rig.text("Save failed.").unwrap();
    rig.click(pos2(rig.at().right() - 25., line.center().y + 2.));
    assert!(rig.app.ui.error.is_none());
    let list = rig.text("List (").expect("the way to the list").center();
    rig.click(list);
    assert!(rig.app.ui.win.checks);
}

/// The warnings of the program before stay up while the new one is made and checked, and are treated as nothing more than that.
#[test]
fn warnings_stay_until_the_new_check_replaces_them_and_never_count_as_current() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Operations;
    rig.settle();
    let a = &mut rig.app;
    let (old, hits) = (
        a.tp.state.checks.findings().cloned().collect::<Vec<_>>(),
        a.tp.state.clamp_hits.clone(),
    );
    assert!(a.tp.checks_current());
    assert!(matches!(a.op_states()[0], OpState::Error { .. }));
    // a cut that is shallow enough, clear of the clamp: nothing to warn of once it is checked
    a.edit(None, |d| {
        d.ops[0].p.depth = 3.0;
        d.clamps[0].x = 190.0;
    });
    a.regenerate();
    let (_tx, pending) = crate::jobs::Job::pending();
    let real = a.tp.jobs.checks_job.replace(pending);
    assert_eq!(a.tp.state.checks.len(), old.len(), "still up");
    assert_eq!(a.tp.state.clamp_hits, hits);
    assert!(!a.tp.checks_current());
    assert_eq!(a.op_states()[0], OpState::Updating);
    assert!(crate::checkui::unavailable(&a.tp).is_some());
    crate::checkui::show_in_3d(&a.tp, &mut a.ui, 0);
    assert_eq!((a.ui.v3.goto_mv, a.ui.check_sel), (None, None));
    assert_eq!(a.ui.step, Step::Operations);
    a.export_gcode_dialog();
    assert!(!a.ui.win.export_warn, "old warnings are not asked about");
    assert!(a.ui.win.export);
    rig.settle();
    assert!(
        rig.text("Toolpath checks are still running").is_some()
            || rig.text("Toolpath checks pending").is_some()
    );
    assert!(rig.text("No unresolved toolpath warnings").is_none());
    rig.app.ui.win.export = false;
    rig.settle();
    assert!(rig.text(&old[0].msg[..20]).is_some(), "the notice is up");
    assert!(rig.text(tr("checking…")).is_some(), "and says so");
    let show = rig.text("Show in 3D").unwrap().center();
    rig.click(show);
    assert_eq!(rig.app.ui.step, Step::Operations, "it leads nowhere");
    // the check comes in: the notices go together with their findings
    rig.app.tp.jobs.checks_job = real;
    rig.app.finish_checks();
    assert!(rig.app.tp.checks_current());
    assert!(rig.app.tp.state.clamp_hits.is_empty());
    rig.settle();
    assert!(rig.text(&old[0].msg[..20]).is_none());
    assert_eq!(rig.app.op_states()[0], OpState::UpToDate);
}

/// Without a program there is nothing the findings could be about, and another project never shows those of the one before.
#[test]
fn findings_go_when_there_is_no_program_and_with_the_project() {
    let gone = |a: &App| {
        assert!(a.tp.state.checks.is_empty() && a.tp.state.clamp_hits.is_empty());
        assert_eq!(a.tp.clamp_hit_by(0, 1), &[] as &[usize]);
        assert!(a.tp.jobs.checks_job.is_none() && !a.tp.checks_current());
    };
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.apply_generated(Err("refused".into()), 0.0);
    gone(&rig.app);
    rig.settle();
    assert_eq!(rig.app.canvas.notices, None);
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.open(&format!(
        "{}/../tests/data/outside_holes.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    gone(&rig.app);
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.new_project();
    gone(&rig.app);
}

/// A check that could not run leaves the last warnings up, marked as not checked again rather than as being checked.
#[test]
fn a_lost_check_keeps_the_old_warnings_marked() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    assert_eq!(outdated(&rig.app.tp), None);
    rig.app.edit(None, |d| d.ops[0].p.depth = 15.0);
    rig.app.regenerate();
    assert_eq!(outdated(&rig.app.tp), Some(tr("checking…")));
    rig.app.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
    rig.settle();
    assert!(!rig.app.tp.checks_current() && !rig.app.tp.state.checks.is_empty());
    assert!(rig.text(tr("not checked again")).is_some());
}

/// `clamp_hits` names clamps by position: once one is removed, the one that took its place is not marked for it.
#[test]
fn a_clamp_that_took_the_place_of_a_hit_one_is_not_marked() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    let mut far = rig.app.doc.data().clamps[0].clone();
    far.x = 185.0;
    rig.app.edit(None, |d| d.clamps.push(far));
    rig.app.regenerate();
    rig.app.finish_checks();
    let tp = |rig: &Rig, i| {
        let count = rig.app.doc.data().clamps.len();
        rig.app.tp.clamp_hit_by(i, count).to_vec()
    };
    assert_eq!((tp(&rig, 0), tp(&rig, 1)), (vec![0], vec![]));
    // moved: the mark stays with the clamp until the new check says otherwise
    rig.app.edit(None, |d| d.clamps[0].x += 1.0);
    assert_eq!(tp(&rig, 0), [0]);
    rig.app.edit(None, |d| {
        d.clamps.remove(0);
    });
    assert_eq!(tp(&rig, 0), [] as [usize; 0]);
    rig.app.regenerate();
    assert_eq!(tp(&rig, 0), [] as [usize; 0], "and not once it is made");
}

/// The export question is about the program on hand: while that is made or checked again it lists no old warnings and accepts nothing.
#[test]
fn the_export_question_waits_for_the_check_of_a_changed_program() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.export_gcode_dialog();
    assert!(rig.app.ui.win.export_warn);
    rig.settle();
    assert!(rig.text("The toolpath has").is_some());
    rig.app.edit(None, |d| d.ops[0].p.depth = 15.0);
    rig.app.regenerate();
    let (_tx, pending) = crate::jobs::Job::pending();
    let real = rig.app.tp.jobs.checks_job.replace(pending);
    let ack = rig.app.ui.export_ack;
    rig.settle();
    assert!(rig.text("The toolpath has").is_none());
    rig.click(rig.text("Export anyway").unwrap().center());
    assert!(rig.app.ui.win.export_warn && !rig.app.ui.win.export);
    assert_eq!(rig.app.ui.export_ack, ack);
    rig.app.tp.jobs.checks_job = real;
    rig.app.finish_checks();
    rig.settle();
    rig.click(rig.text("Export anyway").unwrap().center());
    assert!(rig.app.ui.win.export && !rig.app.ui.win.export_warn);
}

/// The places of an older program's findings are neither marked in the 3D view nor counted on the Export tab.
#[test]
fn old_findings_have_no_marks_in_3d_and_no_count() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Export;
    let signs = |rig: &Rig| {
        let red = |s: &&egui::Shape| matches!(s, egui::Shape::Path(p) if p.fill == crate::checkui::RED && p.points.len() == 3);
        rig.shapes.iter().filter(red).count()
    };
    for _ in 0..100 {
        rig.settle();
        if !rig.app.ui.v3.loading && signs(&rig) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(signs(&rig) > 0);
    let count = crate::checkui::bar_findings(&rig.app.tp).len().to_string();
    let badge = |rig: &Rig| {
        rig.shapes.iter().any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == count && t.pos.y < crate::csd::HEADER_H))
    };
    assert!(badge(&rig));
    rig.app.tp.state.checks_ver = rig.app.tp.state.out_ver.wrapping_sub(1);
    rig.settle();
    assert_eq!(signs(&rig), 0);
    assert!(!badge(&rig));
}
