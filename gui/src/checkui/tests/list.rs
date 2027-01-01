//! The Checks list on the whole window: what it shows for the program on hand and an older one, where it stands, how it is left and
//! where a finding leads.
use crate::app::{App, ExportTab, Step};
use crate::checkui::{counts::Counts, list, unavailable, ORANGE, RED};
use crate::frame::Side;
use eframe::egui::{self, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use patiocnc_core::checks::{Finding, Kind};
use patiocnc_core::i18n::tr;
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::opstate::OpState;
use patiocnc_core::toolpath::note::Remedy;

pub(super) struct Rig {
    pub app: App,
    pub ctx: egui::Context,
    size: Vec2,
    time: f64,
    shapes: Vec<(egui::Shape, Rect)>,
}

fn flat(s: egui::Shape, clip: Rect, out: &mut Vec<(egui::Shape, Rect)>) {
    match s {
        egui::Shape::Vec(v) => v.into_iter().for_each(|s| flat(s, clip, out)),
        s => out.push((s, clip)),
    }
}

pub fn found(kind: Kind, msg: &str) -> Finding {
    Finding {
        sheet: None,
        remedy: None,
        kind,
        op: Some(0),
        mv: Some(0),
        at: [0.0; 3],
        count: 1,
        msg: msg.into(),
        clamps: if kind.about_clamps() { vec![0] } else { vec![] },
    }
}

pub(super) fn counts(a: &mut App) -> Option<Counts> {
    let drawn = a.drawing_checks();
    Counts::of(&a.tp, &drawn)
}

pub(super) const DEEP: &str = "Cuts deeper than the cutter is long.";

impl Rig {
    /// A project whose toolpath runs into a clamp and cuts too deep, with its toolpath made and checked.
    pub fn new(size: Vec2, scale: f32) -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!("../../../../tests/data/holder_clamp.json"))
                .unwrap(),
            String::new(),
        );
        app.edit(None, |d| d.ops[0].p.depth = 16.0);
        app.ui.step = Step::Operations;
        app.regenerate();
        app.finish_checks();
        assert!(!app.tp.state.clamp_hits.is_empty());
        assert!(app.tp.state.checks.len() > app.tp.state.clamp_hits.len());
        (app.ui.show_left, app.ui.show_right) = (true, true);
        let ctx = crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE);
        app.ctx = ctx.clone();
        let mut rig = Self {
            app,
            ctx,
            size,
            time: 0.,
            shapes: vec![],
        };
        rig.settle();
        rig
    }
    /// The findings of the program on hand are these.
    pub fn plant(&mut self, found: Vec<Finding>) {
        let rows = found.into_iter().map(|f| (0, f)).collect();
        self.app.tp.state.checks.set(rows, self.app.doc.data());
        self.app.tp.state.checks_ver = self.app.tp.state.out_ver;
        self.app.tp.jobs.checks_job = None;
        self.settle();
    }
    pub fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        crate::csd::tab_hook(&self.ctx, &mut input);
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.shapes.clear();
        for s in out.shapes {
            flat(s.shape, s.clip_rect, &mut self.shapes);
        }
    }
    pub fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }
    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.settle();
    }
    pub fn escape(&mut self) {
        self.key(Key::Escape, Modifiers::NONE);
    }
    pub fn click(&mut self, pos: Pos2) {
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
    /// The texts with `what` in them that can be seen: where, and in which colour.
    pub fn texts(&self, what: &str) -> Vec<(Rect, egui::Color32)> {
        let seen = |(s, clip): &(egui::Shape, Rect)| match s {
            egui::Shape::Text(t) if t.galley.text().contains(what) => {
                let r = t.galley.rect.translate(t.pos.to_vec2()).intersect(*clip);
                let own = t.galley.job.sections.first().map(|s| s.format.color);
                let col = own.filter(|c| *c != egui::Color32::PLACEHOLDER);
                let col = t.override_text_color.or(col).unwrap_or(t.fallback_color);
                r.is_positive().then_some((r, col))
            }
            _ => None,
        };
        self.shapes.iter().filter_map(seen).collect()
    }
    pub fn text(&self, what: &str) -> Option<Rect> {
        self.texts(what).first().map(|t| t.0)
    }
    /// The button on top with exactly this text.
    pub fn button(&self, text: &str) -> Option<Rect> {
        let on = |(s, clip): &(egui::Shape, Rect)| match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                let r = t.galley.rect.translate(t.pos.to_vec2()).intersect(*clip);
                r.is_positive().then_some(r)
            }
            _ => None,
        };
        self.shapes.iter().rev().find_map(on)
    }
    pub fn header(&self) -> crate::csd::HeaderLayout {
        self.ctx
            .data(|d| d.get_temp(egui::Id::unique("header_layout")))
            .unwrap()
    }
    /// The numbers on the header's Checks button, from the left, and their colours.
    pub fn counted(&self) -> Vec<(String, egui::Color32)> {
        let button = self.header().checks;
        let mut out = vec![];
        for (s, _) in &self.shapes {
            if let egui::Shape::Text(t) = s {
                let text = t.galley.text().trim();
                let inside = button.contains(t.galley.rect.translate(t.pos.to_vec2()).center());
                if inside && text.parse::<usize>().is_ok() {
                    let col = t.galley.job.sections[0].format.color;
                    out.push((t.pos.x, text.to_owned(), col));
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(_, s, c)| (s, c)).collect()
    }
    pub fn at(&self) -> Rect {
        assert!(list::on_screen(&self.ctx), "the list is open");
        self.ctx.memory(|m| m.area_rect(list::id())).unwrap()
    }
    pub fn open(&mut self) {
        self.click(self.header().checks.center());
        assert!(self.app.ui.win.checks);
    }
    /// The layer of the control that has the keyboard focus.
    pub fn focus(&self) -> Option<(egui::LayerId, Rect)> {
        let id = self.ctx.memory(|m| m.focused())?;
        self.ctx.read_response(id).map(|r| (r.layer_id, r.rect))
    }
    /// Where the row made with `key` drew its control.
    pub fn control(&self, key: impl std::hash::Hash + std::fmt::Debug) -> Rect {
        let row = egui::Id::unique(&key).with("focus");
        let at = self.ctx.data(|d| d.get_temp::<Rect>(row));
        at.unwrap_or_else(|| panic!("{key:?} is drawn"))
    }
    /// Follows the first finding and waits until the form has scrolled to where it leads.
    pub fn go(&mut self) {
        self.click(self.text(tr("Go to operation")).unwrap().center());
        self.settle();
        self.settle();
    }
    /// Presses Tab and waits for the focus to arrive: it passes the controls that Tab does not stop at one by one.
    pub fn tab(&mut self, modifiers: Modifiers) {
        self.key(Key::Tab, modifiers);
        let mut still = 0;
        for _ in 0..200 {
            let before = self.focus();
            self.frame(vec![]);
            let stays = before.is_some() && before == self.focus();
            still = if stays { still + 1 } else { 0 };
            if still > 3 {
                return;
            }
        }
        panic!("the focus never settles");
    }
}

pub(super) const WINDOW: Vec2 = vec2(1354., 640.);

/// The findings of the program before stay in the list while the new one is made and checked, and are treated as nothing more.
#[test]
fn findings_stay_until_the_new_check_replaces_them_and_never_count_as_current() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.open();
    let a = &mut rig.app;
    let (old, hits) = (
        a.tp.state.checks.findings().cloned().collect::<Vec<_>>(),
        a.tp.state.clamp_hits.clone(),
    );
    assert!(a.tp.checks_current());
    assert!(matches!(a.op_states()[0], OpState::Error { .. }));
    let counted = rig.counted();
    let ink = rig.texts(&old[0].msg[..20])[0].1;
    // a cut that is shallow enough, clear of the clamp: nothing to warn of once it is checked
    let a = &mut rig.app;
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
    assert!(unavailable(&a.tp).is_some());
    a.show_finding(0);
    assert_eq!((a.ui.v3.goto_mv, a.ui.check_sel), (None, None));
    assert_eq!(a.ui.step, Step::Operations);
    a.export_gcode_dialog();
    assert!(!a.ui.win.export_warn, "old warnings are not asked about");
    assert!(a.ui.win.export);
    rig.settle();
    assert!(rig.text("No unresolved toolpath warnings").is_none());
    assert!(rig.text(tr("Review warnings…")).is_none());
    rig.app.ui.win.export = false;
    rig.settle();
    // the list and the button keep them, both grey
    let weak = rig.ctx.global_style().visuals.weak_text_color();
    assert_ne!(ink, weak);
    assert_eq!(rig.texts(&old[0].msg[..20])[0].1, weak);
    let now = rig.counted();
    let numbers = |c: &[(String, egui::Color32)]| c.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
    assert_eq!(numbers(&now), numbers(&counted));
    assert!(now.iter().all(|c| c.1 == weak) && counted.iter().all(|c| c.1 != weak));
    assert!(!counts(&mut rig.app).unwrap().current);
    assert!(rig.text(tr("checking…")).is_some(), "and the list says so");
    let show = rig.text(tr("Show in 3D")).unwrap().center();
    rig.click(show);
    assert_eq!(rig.app.ui.step, Step::Operations, "it leads nowhere");
    // the check comes in: they go together
    rig.app.tp.jobs.checks_job = real;
    rig.app.finish_checks();
    assert!(rig.app.tp.checks_current() && rig.app.tp.state.clamp_hits.is_empty());
    rig.settle();
    assert!(rig.text(&old[0].msg[..20]).is_none());
    assert!(rig.text(tr(super::NOTHING_FOUND)).is_some());
    assert_eq!(rig.counted(), []);
    assert_eq!(rig.app.op_states()[0], OpState::UpToDate);
}

/// Without a program there is nothing the findings could be about, and another project never shows those of the one before.
#[test]
fn findings_go_when_there_is_no_program_and_with_the_project() {
    let gone = |a: &mut App| {
        assert!(a.tp.state.checks.is_empty() && a.tp.state.clamp_hits.is_empty());
        assert_eq!(
            a.tp.clamp_hit_by(patiocnc_core::ids::ObjectId::NONE, 0, a.doc.data()),
            [].into()
        );
        assert!(a.tp.jobs.checks_job.is_none() && !a.tp.checks_current());
        assert_eq!(counts(a), None);
    };
    let mut rig = Rig::new(WINDOW, 1.);
    rig.app.apply_generated(
        Err(patiocnc_core::toolpath::Note::error(
            patiocnc_core::toolpath::NoteCode::Internal,
            "refused",
        )),
        0.0,
    );
    gone(&mut rig.app);
    rig.open();
    assert_eq!(rig.counted(), []);
    let why = unavailable(&rig.app.tp).unwrap();
    let said = rig.text(why).expect("the list says why it is empty");
    assert!(rig.at().contains_rect(said));
    let mut rig = Rig::new(WINDOW, 1.);
    rig.app.open(&format!(
        "{}/../tests/data/outside_holes.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    gone(&mut rig.app);
    let mut rig = Rig::new(WINDOW, 1.);
    rig.app.new_project();
    gone(&mut rig.app);
}

/// The findings of the program before are marked as such while the new one is checked, and make way for "could not run" when that
/// check stops with an error.
#[test]
fn old_findings_are_marked_until_the_check_has_run_or_failed() {
    let mut rig = Rig::new(WINDOW, 1.);
    let word = crate::notices::outdated;
    assert_eq!(word(&rig.app.tp), None);
    let old = rig.app.tp.state.checks.get(0).unwrap().msg.clone();
    rig.app.edit(None, |d| d.ops[0].p.depth = 3.0);
    rig.app.regenerate();
    assert_eq!(word(&rig.app.tp), Some(tr("checking…")));
    rig.app.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
    rig.settle();
    assert!(rig.app.tp.checks_current() && rig.app.tp.checks_failed());
    assert!(
        rig.app.tp.state.clamp_hits.is_empty(),
        "nothing is known of the clamps"
    );
    rig.open();
    assert!(rig.text(&old).is_none());
    assert!(rig.text(Kind::Unchecked.title()).is_some());
    assert_eq!(rig.counted().len(), 1);
}

/// `clamp_hits` names clamps by position: once one is removed, the one that took its place is not marked for it.
#[test]
fn a_clamp_that_took_the_place_of_a_hit_one_is_not_marked() {
    let mut rig = Rig::new(WINDOW, 1.);
    let mut far = rig.app.doc.data().clamps[0].clone();
    far.x = 185.0;
    rig.app.edit(None, |d| d.clamps.push(far));
    rig.app.regenerate();
    rig.app.finish_checks();
    let tp = |rig: &Rig, i| {
        let hit =
            (rig.app.tp).clamp_hit_by(patiocnc_core::ids::ObjectId::NONE, i, rig.app.doc.data());
        hit.into_iter().collect::<Vec<_>>()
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

/// The export question is about the program on hand: while that is made or checked again it lists no old findings and accepts
/// nothing.
#[test]
fn the_export_question_waits_for_the_check_of_a_changed_program() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    let hit = "Tool holder hits clamp 1";
    rig.app.export_gcode_dialog();
    assert!(rig.app.ui.win.export_warn);
    rig.settle();
    assert!(rig.text(hit).is_some());
    rig.app.edit(None, |d| d.ops[0].p.depth = 15.0);
    rig.app.regenerate();
    let (_tx, pending) = crate::jobs::Job::pending();
    let real = rig.app.tp.jobs.checks_job.replace(pending);
    let ack = rig.app.ui.export_ack;
    rig.settle();
    assert!(rig.text(hit).is_none());
    rig.click(rig.text(tr("Export anyway")).unwrap().center());
    assert!(rig.app.ui.win.export_warn && !rig.app.ui.win.export);
    assert_eq!(rig.app.ui.export_ack, ack);
    rig.app.tp.jobs.checks_job = real;
    rig.app.finish_checks();
    rig.settle();
    rig.click(rig.text(tr("Export anyway")).unwrap().center());
    assert!(rig.app.ui.win.export && !rig.app.ui.win.export_warn);
}

/// "Export anyway" is the answer to what was on screen: findings that come in with the click are not accepted by it.
#[test]
fn the_answer_is_not_for_findings_that_were_not_shown() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.app.export_gcode_dialog();
    rig.settle();
    let pos = rig.button(tr("Export anyway")).unwrap().center();
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    rig.frame(vec![Event::PointerMoved(pos)]);
    rig.frame(vec![press(true)]);
    let new = found(Kind::Spoilboard, "Deeper still.");
    (rig.app.tp.state.checks).set(vec![(0, new)], rig.app.doc.data());
    rig.frame(vec![press(false)]);
    assert!(rig.app.ui.win.export_warn && rig.app.ui.export_ack.is_none());
    rig.settle();
    assert!(rig.text("Deeper still.").is_some());
    rig.click(pos);
    assert!(!rig.app.ui.win.export_warn && rig.app.ui.export_ack.is_some());
}

/// The question says the first few findings in words, the most serious first, and only counts the rest.
#[test]
fn the_export_question_says_the_most_serious_and_counts_the_rest() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.plant(vec![
        found(Kind::TooDeep, DEEP),
        found(Kind::Spoilboard, "Into the table."),
        found(Kind::Clamp, "Runs into clamp number 1."),
        found(Kind::TooSmall, "Too small."),
        found(Kind::Clamp, "Runs into clamp number 2."),
        found(Kind::Unchecked, "Not looked at."),
    ]);
    rig.app.export_gcode_dialog();
    rig.settle();
    let y = |rig: &Rig, text| rig.text(text).map(|r| r.top());
    let said = [
        "clamp number 1.",
        "clamp number 2.",
        "Into the table.",
        "Not looked at.",
    ];
    let at: Vec<_> = said.iter().map(|t| y(&rig, t).expect(t)).collect();
    assert!(at.is_sorted(), "{at:?}");
    assert!(rig.text("…and 2 more").is_some());
    assert!(rig.text(DEEP).is_none() && rig.text("Too small.").is_none());
    assert!(rig.text("2 errors · 4 warnings").is_some());
    rig.click(rig.text(tr("Review warnings")).unwrap().center());
    assert!(!rig.app.ui.win.export_warn && rig.app.ui.win.checks);
    assert!(
        rig.text("clamp number 1.").is_some(),
        "the errors are first"
    );
}

/// In a window in inches a finding says its lengths in inches, and the cutter's name as the tool table has it, also after a new name.
#[test]
fn a_finding_in_inches_keeps_the_name_of_the_cutter() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.disp_in = true;
    for name in ["6 mm flat", "Ball 3 mm"] {
        rig.app.edit(None, |d| d.tools[0].name = name.into());
        rig.app.regenerate();
        rig.app.finish_checks();
        let msg = format!("12.7 mm deep with the {name}.");
        rig.plant(vec![found(Kind::TooDeep, &msg)]);
        rig.app.export_gcode_dialog();
        rig.settle();
        let said = format!("0.5 in deep with the {name}.");
        assert!(rig.text(&said).is_some(), "{said}");
        rig.app.ui.win.export_warn = false;
    }
}

/// In a small window the buttons of the question stay on screen, however long its warnings are.
#[test]
fn the_export_question_keeps_its_buttons_in_a_small_window() {
    for scale in [1., 1.5] {
        let mut rig = Rig::new(vec2(680., 640.), scale);
        let long = "The warning goes on about what it found and what can be done. ".repeat(5);
        let kinds = [Kind::Clamp, Kind::Holder, Kind::Spoilboard, Kind::TooDeep];
        rig.plant(kinds.map(|k| found(k, &long)).to_vec());
        rig.app.export_gcode_dialog();
        rig.settle();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 640.));
        for button in ["Review warnings", "Export anyway", "Cancel"] {
            let at = rig.text(tr(button)).expect(button);
            assert!(screen.contains_rect(at), "{button} at {scale}: {at:?}");
        }
    }
}

/// The places of an older program's findings are not marked in the 3D view, and its counts are grey.
#[test]
fn old_findings_have_no_marks_in_3d() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Export;
    let signs = |rig: &Rig| {
        let sign = |s: &&(egui::Shape, Rect)| matches!(&s.0, egui::Shape::Path(p) if [RED, ORANGE].contains(&p.fill) && p.points.len() == 3);
        rig.shapes.iter().filter(sign).count()
    };
    for _ in 0..100 {
        rig.settle();
        if !rig.app.ui.v3.loading && signs(&rig) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(signs(&rig) > 0);
    rig.app.tp.state.checks_ver = rig.app.tp.state.out_ver.wrapping_sub(1);
    rig.settle();
    assert_eq!(signs(&rig), 0);
    let weak = rig.ctx.global_style().visuals.weak_text_color();
    assert!(!rig.counted().is_empty() && rig.counted().iter().all(|c| c.1 == weak));
}

/// In the 3D view a finding has the colour it has in the list: red for an error, orange for a warning.
#[test]
fn the_sign_in_3d_has_the_colour_of_the_severity() {
    for (kind, colour) in [(Kind::Clamp, RED), (Kind::TooDeep, ORANGE)] {
        let ctx = egui::Context::default();
        let out = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            crate::checkui::marker(ui.painter(), &found(kind, ""), Pos2::new(50., 50.), false);
        });
        let fills: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Path(p) => Some(p.fill),
                _ => None,
            })
            .collect();
        assert_eq!(fills, [egui::Color32::WHITE, colour], "{kind:?}");
    }
}

/// Every finding is counted, a collision as an error, the rest as warnings, on the button, in the Job summary and in
/// the words of the tooltip.
#[test]
fn every_finding_is_counted_by_severity() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.plant(vec![
        found(Kind::TooDeep, DEEP),
        found(Kind::Clamp, "a"),
        found(Kind::Holder, "b"),
        found(Kind::Setting, "c"),
        found(Kind::Shank, "d"),
    ]);
    let c = counts(&mut rig.app).unwrap();
    let all = c.all();
    assert_eq!((all.errors, all.warnings, c.current), (2, 3, true));
    assert_eq!(all.words(), "2 errors · 3 warnings");
    let numbers: Vec<_> = rig.counted().into_iter().map(|c| c.0).collect();
    assert_eq!(numbers, ["2", "3"]);
    rig.app.ui.show_export_tab(ExportTab::Export);
    rig.settle();
    assert!(rig.text("2 errors").is_some() && rig.text("3 warnings").is_some());
    assert!(rig.text(DEEP).is_none());
    rig.click(rig.text(tr("Review warnings…")).unwrap().center());
    assert!(rig.text(DEEP).is_some());
}

/// A result that comes, changes or grows old moves nothing in the header, at any width and scale, and the parts of
/// a narrow header do not overlap with the counts there.
#[test]
fn the_header_keeps_its_layout_whatever_is_counted() {
    for (width, scale) in [(1354., 1.), (1354., 1.5), (680., 1.), (680., 1.5)] {
        let mut rig = Rig::new(vec2(width, 640.), scale);
        let many = |n: usize| (0..n).map(|_| found(Kind::Clamp, "a")).collect::<Vec<_>>();
        let layout = |rig: &Rig| format!("{:?}", rig.header());
        rig.plant(vec![]);
        let clean = layout(&rig);
        let mut both = many(120);
        both.extend((0..120).map(|_| found(Kind::TooDeep, "b")));
        for f in [many(1), many(12), both, vec![found(Kind::TooDeep, "b")]] {
            rig.plant(f);
            assert_eq!(layout(&rig), clean, "{width} at {scale}");
            let h = rig.header();
            for (r, _) in rig.texts("99") {
                assert!(h.checks.contains_rect(r), "{r} {:?}", h.checks);
            }
            rig.app.tp.state.checks_ver = rig.app.tp.state.out_ver.wrapping_sub(1);
            rig.settle();
            assert_eq!(layout(&rig), clean, "older: {width} at {scale}");
        }
        let h = rig.header();
        assert!(h.checks.right() <= h.export.left());
        assert!(h.steps.right() <= h.checks.left(), "{h:?}");
        // the counts take the place of the word where the header is short of room, and never the button; one count fits beside it
        let words = rig.texts(tr("Checks"));
        let word = words.iter().any(|(r, _)| h.checks.contains_rect(*r));
        assert!(!rig.counted().is_empty());
        assert!(word || width < 1354. || scale > 1., "{h:?}");
    }
}

/// The list hangs under the header beside the inspector, inside the window, and scrolls when there is more than fits.
#[test]
fn the_list_stays_inside_the_window_and_beside_the_inspector() {
    let long = "Operation 1 cuts deeper than the cutter is long, by a good deal, near 12.3, 45.6 mm. Use a longer one.";
    for (size, scale) in [
        (WINDOW, 1.),
        (WINDOW, 1.5),
        (vec2(1354., 640.), 1.25),
        (vec2(680., 640.), 1.),
        (vec2(680., 640.), 1.5),
        (vec2(680., 360.), 1.),
    ] {
        for step in [Step::Design, Step::Operations, Step::Export] {
            let what = format!("{step:?} {size} at {scale}");
            let mut rig = Rig::new(size, scale);
            rig.app.ui.step = step;
            rig.plant((0..12).map(|_| found(Kind::TooDeep, long)).collect());
            rig.open();
            let at = rig.at();
            let window = Rect::from_min_max(egui::pos2(0., crate::csd::HEADER_H), size.to_pos2());
            assert!(window.contains_rect(at), "{what}: {at}");
            assert!(at.width() >= 300. * scale - 1., "{what}: {at}");
            if rig.app.ui.panel_visible(Side::Right) {
                let panel = rig.app.ui.panel_width_scaled(Side::Right, scale);
                assert!(at.right() <= size.x - panel, "{what}: {at}");
            }
            let shown = rig.texts(long).len();
            assert!((1..12).contains(&shown), "{what}: {shown} rows are seen");
            for (r, _) in rig.texts(long) {
                assert!(at.contains_rect(r), "{what}: {r} {at}");
            }
            rig.open_again_closes();
        }
    }
}

/// What fits is shown whole, without scrolling, and the list grows and shrinks with what there is to say.
#[test]
fn the_list_is_as_tall_as_what_it_says() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.plant(vec![]);
    rig.open();
    let whole = |rig: &Rig, what: &str| {
        let list = rig.at();
        let texts = rig.texts(what);
        let seen = texts.iter().find(|(r, _)| list.contains_rect(*r));
        seen.unwrap_or_else(|| panic!("{what} is in the list")).0
    };
    let said = whole(&rig, tr(super::NOTHING_FOUND));
    assert!(said.height() > 40., "all its lines: {said}");
    let empty = rig.at().height();
    rig.plant(vec![found(Kind::TooDeep, DEEP), found(Kind::Clamp, "a")]);
    whole(&rig, DEEP);
    let last = rig.texts(tr("Show in 3D")).last().unwrap().0;
    assert!(rig.at().contains_rect(last) && rig.at().height() > empty);
    rig.plant(vec![]);
    assert_eq!(rig.at().height(), empty);
}

impl Rig {
    fn open_again_closes(&mut self) {
        self.click(self.header().checks.center());
        assert!(!self.app.ui.win.checks && !list::on_screen(&self.ctx));
    }
}

/// The drawing and the operation form stay in use with the list open.
#[test]
fn a_click_in_the_drawing_picks_a_shape_and_leaves_the_list_open() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.app.ui.step = Step::Design;
    rig.settle();
    rig.open();
    let shape = &rig.app.doc.data().loops[0];
    let (id, [x, y]) = (shape.id, patiocnc_core::shapes::points(shape)[0]);
    let c = &rig.app.canvas;
    let p = c.view_origin + c.offset + vec2(x as f32, -(y as f32)) * c.scale;
    assert!(!rig.at().contains(p), "{p} {}", rig.at());
    rig.click(p);
    assert!(rig.app.doc.selection().contains(&id));
    assert!(rig.app.ui.win.checks);
    // and what is clicked on the list is not in the drawing under it
    let q = rig.at().left_top() + vec2(4., 4.);
    rig.click(q);
    assert!(rig.app.doc.selection().contains(&id));
}

/// Esc ends what is going on in the drawing, then closes the list, then a panel that was opened over the drawing.
#[test]
fn escape_closes_the_list_after_a_canvas_session_and_before_a_panel() {
    let mut rig = Rig::new(WINDOW, 1.5);
    let op = rig.app.doc.data().ops[0].id;
    rig.app.edit(None, |d| {
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_pts = Some(vec![]);
    });
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.open();
    rig.app.doc.set_active_op(Some(op));
    rig.app.canvas.tab_edit = Some(op);
    rig.settle();
    rig.escape();
    assert_eq!(rig.app.canvas.tab_edit, None);
    assert!(rig.app.ui.win.checks);
    rig.app.ui.reveal_panel(Side::Right);
    rig.settle();
    assert!(rig.app.ui.overlay().is_some() && rig.app.ui.win.checks);
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    assert!(rig.app.ui.overlay().is_some());
    rig.escape();
    assert!(rig.app.ui.overlay().is_none());
}

/// Tab goes from the drawing into the open list and on to the rest of the window, and Shift+Tab comes back.
#[test]
fn the_keyboard_reaches_the_list_and_leaves_it() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.open();
    assert_eq!(
        rig.focus(),
        None,
        "a click leaves the keys with the drawing"
    );
    let inside = |rig: &Rig| rig.focus().is_some_and(|(l, _)| l == list::layer());
    rig.tab(Modifiers::NONE);
    assert!(inside(&rig), "{:?}", rig.focus());
    let mut n = 0;
    while inside(&rig) {
        rig.tab(Modifiers::NONE);
        n += 1;
        assert!(n < 30, "Tab never leaves the list");
    }
    assert!(n > 2, "every action of the rows is a stop");
    let (layer, at) = rig.focus().expect("the focus moved on");
    assert_eq!(layer.order, egui::Order::Background);
    let left = crate::frame::LEFT_W;
    assert!(at.right() <= left, "to the navigator: {at}");
    rig.tab(Modifiers::SHIFT);
    assert!(inside(&rig), "{:?}", rig.focus());
    // opened by a key or from the palette, the list has the focus at once
    rig.escape();
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    let ctx = rig.ctx.clone();
    (rig.app).run_action(&ctx, crate::app::actions::ActionId::Checks);
    rig.settle();
    assert!(inside(&rig));
    rig.key(Key::Enter, Modifiers::NONE);
    assert!(rig.app.ui.check_sel.is_some(), "Enter follows the finding");
}

/// A cut that is too deep leads to the operation's Depth, ready to be typed over, from another step and with the section folded.
#[test]
fn a_finding_that_is_too_deep_puts_the_focus_in_the_depth_field() {
    for scale in [1., 1.5] {
        let mut rig = Rig::new(WINDOW, scale);
        rig.app.edit(None, |d| d.ops[0].p.through = false);
        rig.app.regenerate();
        rig.plant(vec![found(Kind::TooDeep, DEEP)]);
        if scale == 1. {
            // the navigator folds the operation's sections
            let op = rig.app.doc.data().ops[0].id;
            rig.app.ui.collapsed = [op].into_iter().collect();
            rig.settle();
            assert_eq!(crate::panels::folded_operations(&rig.app), [op]);
        }
        rig.app.ui.show_export_tab(ExportTab::Export);
        rig.settle();
        rig.open();
        rig.go();
        assert_eq!(rig.app.ui.step, Step::Operations);
        assert!(rig.app.ui.panel_visible(Side::Right));
        let (_, at) = rig.focus().expect("a field has the focus");
        let field = rig.control("Depth");
        assert!(field.expand(2.).contains_rect(at), "{at} {field}");
        assert!(rig.app.ui.win.checks, "both fit at {scale}");
        assert!(rig.at().right() <= field.left(), "{} {field}", rig.at());
        let bottom = rig.size.y - 40.;
        assert!(field.top() > 40. && field.bottom() < bottom, "{field}");
        // what is typed replaces the value
        rig.frame(vec![Event::Text("4".into())]);
        rig.key(Key::Enter, Modifiers::NONE);
        assert_eq!(rig.app.doc.data().ops[0].p.depth, 4.);
    }
}

/// Where the list and the form do not fit beside each other, the form that was asked for is the one that shows.
#[test]
fn a_narrow_window_shows_the_field_instead_of_the_list() {
    let mut rig = Rig::new(vec2(680., 640.), 1.5);
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.open();
    rig.go();
    assert!(rig.app.ui.panel_visible(Side::Right) && !rig.app.ui.win.checks);
    let (_, at) = rig.focus().expect("a field has the focus");
    assert!(rig.control("Depth").expand(2.).contains_rect(at));
}

/// The settings that checks and the generator's notes name lead to a control that takes the focus, an advanced one included (a
/// relief's own are in `agree`).
#[test]
fn the_other_remedies_reach_their_rows() {
    use Setting as S;
    for (kind, setting, row) in [
        (OpKind::Outside, S::Tool, "tool"),
        (OpKind::Outside, S::Tabs, "tabs"),
        (OpKind::Outside, S::TabHeight, ""),
        (OpKind::Outside, S::Lead, "lead"),
        (OpKind::Outside, S::Helix, "helix"),
        (OpKind::Outside, S::PassDepth, ""),
        (OpKind::Outside, S::WallLeave, "w_leave"),
        (OpKind::Pocket, S::Rest, "rest"),
        (OpKind::Pocket, S::Adaptive, ""),
        (OpKind::Chamfer, S::Overrun, "overrun_on"),
        (OpKind::Bore, S::BoreAngle, ""),
        (OpKind::VCarve, S::Tool2, "tool2"),
        (OpKind::VCarve, S::Flat, ""),
        (OpKind::Plug, S::Fit, ""),
        (OpKind::Plug, S::Sheet, "sheet"),
    ] {
        let mut rig = Rig::new(vec2(1354., 900.), 1.);
        rig.app.edit(None, |d| {
            // these are cut with a cone: a small shape, and the flat end mill clears it
            if matches!(kind, OpKind::Chamfer | OpKind::VCarve | OpKind::Plug) {
                let mut cone = d.tools[0].clone();
                (cone.id, cone.shape) = ("cone".into(), "vbit".into());
                d.tools.push(cone);
                let p = &mut d.ops[0].p;
                (p.depth, p.tool2) = (1., Some(std::mem::replace(&mut p.tool, "cone".into())));
                d.loops.drain(..2);
                d.clamps.clear();
            }
            let p = &mut d.ops[0].p;
            p.kind = kind;
            p.adaptive = setting == S::Adaptive;
            p.tabs = setting == S::TabHeight;
        });
        rig.app.regenerate();
        let made = &rig.app.tp.state;
        assert!(made.output.is_some(), "{kind:?}: {:?}", made.gen_error);
        rig.plant(vec![Finding {
            remedy: Some(Remedy::Setting {
                op: Some(0),
                setting,
            }),
            ..found(Kind::Setting, DEEP)
        }]);
        rig.open();
        rig.go();
        let Some((_, at)) = rig.focus() else {
            panic!("{kind:?} {setting:?}: nothing has the focus");
        };
        // the row of the setting's own name where there is no other
        let name = setting.name();
        let row = if row.is_empty() { &name } else { row };
        let control = rig.control(row).expand(2.);
        assert!(
            control.intersects(at),
            "{kind:?} {setting:?}: {at} {control}"
        );
    }
}

/// A finding about the shapes leads to the button that edits them; one about the job leads to the job setup or the machines.
#[test]
fn a_finding_about_the_shapes_or_the_job_leads_there() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.plant(vec![found(Kind::TooClose, DEEP)]);
    rig.open();
    rig.go();
    let (_, at) = rig.focus().expect("the button has the focus");
    assert!(at.contains_rect(rig.text(tr("Edit shapes…")).unwrap()));
    rig.plant(vec![found(Kind::Clamp, DEEP)]);
    let inside = |rig: &Rig, what: &str| {
        let list = rig.at();
        let r = rig
            .texts(what)
            .into_iter()
            .find(|(r, _)| list.contains_rect(*r));
        r.unwrap_or_else(|| panic!("{what} is in the list"))
            .0
            .center()
    };
    rig.click(inside(&rig, tr("Job setup")));
    assert!(
        rig.app.ui.win.checks,
        "the clamps are changed beside the list"
    );
    assert!(rig.text("Clamp 1").is_some());
    rig.plant(vec![Finding {
        op: None,
        mv: None,
        ..found(Kind::ZTravel, DEEP)
    }]);
    assert!(rig.text(tr("Go to operation")).is_none());
    rig.click(inside(&rig, tr("Machines…")));
    assert!(rig.app.ui.win.machines);
}

#[test]
fn the_checks_list_opens_whatever_the_state_and_counts_only_a_finished_check_as_current() {
    let mut rig = Rig::new(vec2(680., 640.), 1.);
    let action = crate::app::actions::action(crate::app::actions::ActionId::Checks);
    let current = |rig: &mut Rig| counts(&mut rig.app).map(|c| c.current);
    assert_eq!((action.why)(&rig.app), None);
    assert_eq!(current(&mut rig), Some(true));
    rig.app.tp.state.gen_pending = true;
    assert_eq!((action.why)(&rig.app), None);
    assert_eq!(current(&mut rig), Some(false));
    rig.app.tp.state.gen_pending = false;
    rig.app.tp.state.out_ver += 1;
    assert_eq!((action.why)(&rig.app), None);
    assert_eq!(current(&mut rig), Some(false), "of the program before");
    rig.app.tp.state.checks.clear();
    assert_eq!(
        current(&mut rig),
        None,
        "checks that did not run found nothing out"
    );
}

/// "Show in 3D" of a warning about another sheet makes that sheet the active one, where its move is.
#[test]
fn a_warning_of_another_sheet_is_shown_on_that_sheet() {
    let mut rig = Rig::new(WINDOW, 1.);
    let a = &mut rig.app;
    let on = patiocnc_core::commands::sheets::duplicate(&mut a.doc, Default::default());
    let on = on.unwrap().value.id;
    a.edit(None, |d| {
        let clamp = patiocnc_core::model::Clamp {
            x: 0.0,
            y: 0.0,
            w: d.stock.w,
            h: d.stock.h,
            height: 15.0,
        };
        d.sheets[0].clamps = Some(vec![clamp]);
    });
    a.regenerate();
    a.finish_checks();
    a.set_active_sheet(Default::default());
    let found = (0..a.tp.state.checks.len()).find(|i| {
        a.sheet_of_finding(*i) == Some(on) && a.tp.state.checks.get(*i).unwrap().mv.is_some()
    });
    a.show_finding(found.expect("a collision on the second sheet"));
    assert_eq!(a.active_sheet(), on);
    rig.settle();
    let v3 = &rig.app.ui.v3;
    assert_eq!((v3.built, v3.goto_mv), (Some(on), None));
    assert!(v3.t > 0.0 && rig.app.ui.step == Step::Export);
}
