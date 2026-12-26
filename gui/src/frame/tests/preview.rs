//! Preview's inspector and the header's Export button, in the whole window.
use super::*;
use crate::app::{actions::ActionId, ExportTab};
use patiocnc_core::i18n::tr;
use patiocnc_core::split::Split;

const STEPS: [Step; 3] = [Step::Design, Step::Operations, Step::Export];

impl Rig {
    fn preview(width: f32, scale: f32) -> Self {
        let mut rig = Self::new(width, scale);
        rig.app.ui.step = Step::Export;
        rig.app.finish_summary();
        rig.settle();
        rig
    }
    fn count(&self, text: &str) -> usize {
        self.labels.iter().filter(|(t, _)| t == text).count()
    }
    /// Whether something in the inspector says `text`.
    fn says(&self, text: &str) -> bool {
        self.labels.iter().any(|(t, _)| t.contains(text))
    }
    /// Changes the project and keeps the new program on its way.
    fn edit_not_made(&mut self) {
        self.app.edit(None, |d| d.ops[0].p.depth += 0.5);
        let (tx, pending) = crate::jobs::Job::pending();
        std::mem::forget(tx);
        self.app.tp.jobs.gen_job = Some(pending);
        self.app.tp.state.gen_pending = false;
        self.settle();
        assert!(self.app.gen_stale());
    }
    /// The fills drawn inside the header's Export button.
    fn export_fills(&mut self) -> Vec<egui::Color32> {
        let at = self.header().export.expand(1.);
        let out = self.frame_out(vec![]);
        let shapes = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if at.contains_rect(r.rect) => Some(r.fill),
            _ => None,
        });
        shapes.collect()
    }
    fn copied(&mut self, at: egui::Pos2) -> bool {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        let out = self.frame_out(vec![button(false)]);
        let commands = &out.platform_output.commands;
        commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
    }
}

/// The header's button is the one way to export on screen, folded to an icon or not; it is the main one in Preview only.
#[test]
fn export_is_one_button_at_every_width_and_is_filled_in_preview() {
    let mut folded = 0;
    for width in [680., 960., 1354.] {
        for scale in [1., 1.5] {
            let mut rig = Rig::new(width, scale);
            for step in STEPS {
                rig.app.ui.step = step;
                rig.settle();
                let at = format!("{width} ×{scale} {step:?}");
                let export = rig.header().export;
                let spelled: Vec<egui::Pos2> = (rig.labels.iter())
                    .filter(|(t, _)| t.starts_with(tr("Export")))
                    .map(|(_, p)| *p)
                    .collect();
                assert!(spelled.len() <= 1, "{at}: {spelled:?}");
                assert!(spelled.iter().all(|p| export.contains(*p)), "{at}");
                folded += usize::from(spelled.is_empty());
                let accent = crate::theme::tokens(&rig.ctx).selection_bg;
                let filled = rig.export_fills().contains(&accent);
                assert_eq!(filled, step == Step::Export, "{at}");
            }
        }
    }
    assert!(folded > 0, "the icon was seen too");
}

#[test]
fn export_goes_to_preview_and_opens_the_review() {
    for width in [680., 1354.] {
        for step in STEPS {
            let mut rig = Rig::new(width, 1.);
            rig.app.ui.step = step;
            rig.settle();
            rig.click(rig.header().export.center());
            assert_eq!(rig.app.ui.step, Step::Export, "{width} {step:?}");
            assert!(rig.app.ui.win.export || rig.app.ui.win.export_warn);
        }
    }
}

/// A greyed out Export says why and leaves the step alone.
#[test]
fn export_without_a_program_stays_where_it_is() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.edit(None, |d| d.ops.clear());
    rig.app.regenerate();
    rig.settle();
    let why = (crate::app::actions::action(ActionId::Export).why)(&rig.app);
    assert!(why.is_some_and(|w| !w.is_empty()));
    rig.click(rig.header().export.center());
    assert_eq!(rig.app.ui.step, Step::Operations);
    assert!(!rig.app.ui.win.export && !rig.app.ui.win.export_warn);
}

/// What is read from the program before the last change says so, stays where it is and cannot be used.
#[test]
fn an_older_program_is_marked_and_nothing_moves() {
    let mut rig = Rig::preview(1354., 1.);
    let word = "checking…";
    let left = rig.width - crate::right_w(&rig.ctx);
    // the first line, the counts of the Checks, says that they are not known; the rest is below it
    let places = |rig: &Rig| -> Vec<(String, egui::Pos2)> {
        let inspector = (rig.labels.iter()).filter(|(t, p)| p.x > left && p.y < 600. && t != word);
        let from = inspector
            .clone()
            .position(|(t, _)| t.contains("What this will do"));
        inspector.skip(from.unwrap()).cloned().collect()
    };
    assert_eq!(rig.count(word), 0);
    let fresh = places(&rig);
    assert!(fresh.len() > 5, "{fresh:?}");
    rig.edit_not_made();
    assert!(rig.count(word) >= 1);
    assert_eq!(places(&rig), fresh);

    rig.app.ui.export_tab = ExportTab::Gcode;
    rig.settle();
    let copy = rig.label("Copy").unwrap();
    let line = rig.labels.iter().find(|(t, _)| t.starts_with("G21"));
    let line = line.expect("the program is still there").1;
    assert!(rig.count(word) >= 1);
    assert!(!rig.copied(copy));
    let t = rig.app.ui.v3.t;
    rig.click(line);
    assert_eq!((rig.app.ui.v3.goto_line, rig.app.ui.v3.t), (None, t));

    rig.app.regenerate();
    rig.app.finish_checks();
    rig.settle();
    assert_eq!(rig.count(word), 0);
    assert!(rig.copied(rig.label("Copy").unwrap()));
}

/// Without a program the summary says what to do about it, and shows no figures.
#[test]
fn a_job_without_a_program_says_what_to_do() {
    let mut rig = Rig::preview(1354., 1.);
    rig.app.edit(None, |d| d.ops.clear());
    rig.app.regenerate();
    rig.settle();
    assert!(!rig.says("What this will do"));
    assert!(rig.says(tr("No operations yet: add them in Operations.")));
    let left = rig.width - crate::right_w(&rig.ctx);
    for tab in [ExportTab::Export, ExportTab::Gcode] {
        rig.app.ui.export_tab = tab;
        rig.settle();
        let why = rig.app.tp.state.gen_error.clone().unwrap();
        let mut inspector = rig.labels.iter().filter(|(_, p)| p.x > left);
        assert!(inspector.any(|(t, _)| *t == why.text), "{tab:?}: {why}");
    }
}

/// The Checks list hangs over the panel, so it closes first; then Job setup gives way to the summary, which stays.
#[test]
fn escape_closes_the_checks_then_job_setup_and_then_nothing() {
    let mut rig = Rig::preview(1354., 1.);
    rig.app.run_action(&rig.ctx, ActionId::Stock);
    rig.settle();
    rig.click(rig.header().checks.center());
    assert!(rig.app.ui.win.checks && rig.app.ui.inspector.is_some());
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    assert!(rig.label("Back to summary").is_some());
    rig.escape();
    assert!(rig.label("Job summary").is_some());
    let (act, visible) = (rig.app.doc.data().act, rig.visible());
    rig.escape();
    assert!(rig.label("Job summary").is_some());
    assert_eq!(rig.app.ui.step, Step::Export);
    assert_eq!((rig.app.doc.data().act, rig.visible()), (act, visible));
}

/// From the job card to Job setup and back: the step, the tab and the place of the replay stay.
#[test]
fn the_job_card_opens_job_setup_and_keeps_the_replay() {
    let mut rig = Rig::preview(1354., 1.);
    rig.app.ui.export_tab = ExportTab::Notes;
    let last = rig.app.doc.data().ops.last().unwrap().id;
    rig.app.ui.v3.go_to_operation(last);
    rig.settle();
    let at = rig.app.ui.v3.t;
    assert!(at > 0.);
    let card = (rig.labels.iter())
        .find(|(t, _)| t.starts_with(tr("Job setup")))
        .unwrap()
        .1;
    for back in ["button", "escape"] {
        rig.click(card);
        assert!(rig.label("Back to summary").is_some());
        assert_eq!(rig.count(tr("Job summary")), 0);
        match back {
            "button" => rig.click(rig.label("Back to summary").unwrap()),
            _ => rig.escape(),
        }
        assert!(rig.label("Job summary").is_some(), "{back}");
        assert_eq!(rig.app.ui.step, Step::Export);
        assert_eq!(rig.app.ui.export_tab, ExportTab::Notes);
        assert_eq!(rig.app.ui.v3.t, at, "{back}");
    }
}

/// The choice under Output is the one the export review starts from.
#[test]
fn the_split_of_the_summary_is_that_of_the_review() {
    let mut rig = Rig::preview(1354., 1.);
    let what = |rig: &Rig| {
        rig.labels
            .iter()
            .find(|(t, _)| t.contains("What this will do"))
            .unwrap()
            .1
    };
    // folded away, for room
    rig.click(what(&rig));
    rig.click(rig.label("One file").unwrap());
    rig.click(rig.label("One file per tool").unwrap());
    assert_eq!(rig.app.ui.export_split, Split::PerTool);
    rig.click(rig.header().export.center());
    assert_eq!(rig.app.ui.export_split, Split::PerTool);
}

/// Only the label of the stage is Preview: what a settings file and a script call it stays `export`.
#[test]
fn a_layout_saved_before_preview_opens_in_the_same_stage() {
    let mut rig = Rig::new(1354., 1.);
    let mut ws = rig.app.capture_workspace();
    (ws.step, ws.export_tab) = ("export".into(), "gcode".into());
    rig.app.apply_workspace(&ws);
    rig.settle();
    assert_eq!(rig.app.ui.step, Step::Export);
    assert_eq!(Step::Export.label(), "Preview");
    assert_eq!(rig.app.ui.export_tab.as_str(), "gcode");
    assert_eq!(rig.app.capture_workspace().step, "export");
}

/// The operations are in the navigator, once, and nowhere else.
#[test]
fn preview_has_the_operation_list_on_the_left_only() {
    let rig = Rig::preview(1354., 1.);
    assert!(rig.visible().0);
    let inspector = rig.width - crate::right_w(&rig.ctx);
    for op in &rig.app.doc.data().ops {
        let name = patiocnc_core::objects::operation_name(op).to_string();
        let named = |t: &str| t.contains(&name);
        let says = rig.labels.iter().filter(|(t, _)| named(t));
        // the bar over the replay says which operation it is in
        let beside: Vec<_> = (says)
            .filter(|(_, p)| p.x < crate::LEFT_W || p.x > inspector)
            .collect();
        assert_eq!(beside.len(), 1, "{beside:?}");
        assert!(beside[0].1.x < crate::LEFT_W, "{beside:?}");
    }
}

/// A new operation is asked for with one button, and the total time is said once in words.
#[test]
fn the_gallery_and_the_total_time_are_on_screen_once() {
    let mut rig = Rig::preview(1354., 1.);
    for step in STEPS {
        rig.app.ui.step = step;
        rig.settle();
        let time = (rig.labels.iter()).filter(|(t, _)| t.starts_with("Estimated time"));
        assert_eq!(time.count(), 1, "{step:?}");
        let add = rig.count("+ Add operation");
        assert_eq!(add, usize::from(step == Step::Operations), "{step:?}");
    }
}
