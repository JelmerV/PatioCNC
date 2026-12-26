use super::*;
use crate::app::App;
use patiocnc_core::checks::{Finding, Kind};

mod agree;
mod groups;
mod list;
mod walk;
pub use list::found;

impl App {
    /// Exports the program on hand to `path` as a person does who says "Export anyway" to what is found.
    pub fn export_to(&mut self, path: std::path::PathBuf) {
        self.finish_checks();
        self.ui.win.export = true;
        self.export_from_window();
        if self.ui.win.export_warn {
            assert!(self.tp.export.export_snap.is_none());
            self.ui.export_ack = Some(self.checks_key());
            self.ui.win.export_warn = false;
            self.go_on_exporting();
        }
        // a test has no dialog of the desktop
        self.ui.dlg = None;
        self.finish_dialog(crate::app::DlgKind::ExportGcode, path);
    }
}

fn app() -> App {
    let mut a = App::new(None);
    a.open(&format!(
        "{}/../tests/data/outside_holes.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    a.start_generation();
    a.finish_generation();
    assert!(a.tp.state.output.is_some(), "{:?}", a.ui.error);
    a
}

fn finding(op: usize, msg: &str) -> Finding {
    Finding {
        remedy: None,
        kind: Kind::OutOfArea,
        op: Some(op),
        mv: Some(0),
        at: [0.0; 3],
        count: 1,
        msg: msg.into(),
        clamps: vec![],
    }
}

/// Review warnings is the primary (accent-filled) button of "Before you export", not Export anyway (audit P1-5: a person
/// who presses the highlighted button should look at the warnings, not write past them).
#[test]
fn the_export_question_leads_to_the_list() {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            s => out.push(s.clone()),
        }
    }
    let mut a = app();
    a.tp.state.checks.set(
        vec![(0, finding(0, "Goes past the edge of the machine."))],
        a.doc.data(),
    );
    a.tp.state.checks_ver = a.tp.state.out_ver;
    a.ui.win.export_warn = true;
    let ctx = egui::Context::default();
    let mut last = None;
    for i in 0..8 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 1000.0),
            )),
            time: Some(0.1 * f64::from(i)),
            ..Default::default()
        };
        last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
    }
    let mut shapes = vec![];
    for c in &last.unwrap().shapes {
        walk(&c.shape, &mut shapes);
    }
    let accent = crate::theme::tokens(&ctx).selection_bg;
    let filled = |label: &str| {
        let text = shapes
            .iter()
            .find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{label} is drawn"));
        shapes.iter().any(|s| {
            matches!(s, egui::Shape::Rect(r) if r.fill == accent && r.rect.contains(text.center()))
        })
    };
    assert!(
        filled(tr("Review warnings")),
        "Review warnings is the primary button"
    );
    assert!(!filled(tr("Export anyway")), "Export anyway is not");
}

#[test]
fn exporting_asks_only_while_there_are_warnings_and_only_once_for_the_same_ones() {
    let mut a = app();
    // nothing found: straight to the file chooser or the split window, never the question
    a.tp.state.checks.clear();
    a.tp.state.checks_ver = a.tp.state.out_ver;
    a.export_gcode_dialog();
    assert!(!a.ui.win.export_warn);
    a.ui.win.export = false;
    // a warning: the question comes first and nothing is exported yet
    a.tp.state.checks.set(
        vec![(0, finding(0, "Goes past the edge of the machine."))],
        a.doc.data(),
    );
    a.tp.state.checks_ver = a.tp.state.out_ver;
    a.export_gcode_dialog();
    assert!(a.ui.win.export_warn && !a.ui.win.export);
    // "Export anyway": remembered, and the same warning does not ask again
    a.ui.export_ack = Some(a.checks_key());
    a.ui.win.export_warn = false;
    a.export_gcode_dialog();
    assert!(!a.ui.win.export_warn);
    a.ui.win.export = false;
    // a different warning asks again
    a.tp.state.checks.set(
        vec![
            (0, finding(0, "Goes past the edge of the machine.")),
            (0, finding(0, "Another one.")),
        ],
        a.doc.data(),
    );
    a.export_gcode_dialog();
    assert!(a.ui.win.export_warn);
    // warnings from an older toolpath do not count
    a.ui.win.export_warn = false;
    a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_sub(1);
    a.export_gcode_dialog();
    assert!(!a.ui.win.export_warn);
}

/// Whether an export asks first, along both ways to a file: opening the export window, and *Export…* in one that was left open.
fn asks(a: &mut App) -> bool {
    a.ui.win.export = false;
    a.export_gcode_dialog();
    let opening = std::mem::take(&mut a.ui.win.export_warn);
    a.ui.win.export = true;
    a.export_from_window();
    let pressing = std::mem::take(&mut a.ui.win.export_warn);
    assert_eq!(a.tp.export.export_snap.take().is_some(), !pressing);
    a.ui.dlg = None;
    assert_eq!(opening, pressing);
    pressing
}

fn accept(a: &mut App) {
    a.ui.export_ack = Some(a.checks_key());
}

/// A program whose checks did not run says the same whatever is wrong with it: it is asked about once, and the next one again.
#[test]
fn an_answer_about_an_unchecked_program_is_not_for_the_next_one() {
    let mut a = app();
    let unchecked = |a: &mut App| {
        a.regenerate();
        a.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
        a.finish_checks();
        assert!(a.tp.checks_failed());
    };
    unchecked(&mut a);
    assert!(asks(&mut a));
    accept(&mut a);
    assert!(!asks(&mut a) && !asks(&mut a));
    a.edit(None, |d| {
        d.clamps.push(patiocnc_core::model::Clamp {
            x: 60.0,
            y: 20.0,
            w: 20.0,
            h: 20.0,
            height: 20.0,
        });
    });
    unchecked(&mut a);
    assert!(asks(&mut a));
    // what nobody knew when that answer was given
    a.regenerate();
    a.finish_checks();
    let hits = |f: &Finding| f.kind == Kind::Clamp;
    assert!(a.tp.state.checks.rows().any(|(_, f)| hits(f)));
}

/// An answer is for one program. What makes no new toolpath does not ask again; whatever makes one does, with the very same findings.
#[test]
fn an_answer_is_for_one_program() {
    use crate::app::{actions::ActionId, Step};
    let mut rig = list::Rig::new(egui::vec2(1354.0, 800.0), 1.0);
    let ctx = rig.ctx.clone();
    let a = &mut rig.app;
    a.ui.step = Step::Design;
    let all = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(all);
    a.run_action(&ctx, ActionId::Group);
    let made = |a: &mut App| {
        a.regenerate();
        a.finish_checks();
        (a.tp.state.out_ver, a.tp.state.checks.len())
    };
    let (program, found) = made(a);
    assert!(found > 0 && asks(a));
    accept(a);
    // the export window again and again, the list, every step
    rig.settle();
    for step in [Step::Operations, Step::Export, Step::Design] {
        rig.app.ui.step = step;
        rig.app.ui.win.checks ^= true;
        rig.settle();
        assert!(!asks(&mut rig.app));
    }
    let a = &mut rig.app;
    // a group that was opened and left as it was
    let copy = a.doc.data().instances[0].id;
    a.enter_part_edit(copy);
    assert!(a.part_editing() && a.finish_part_edit());
    // saving
    let path = std::env::temp_dir().join(format!("patio-answer-{}.patio", std::process::id()));
    a.write_project(path.to_str().unwrap());
    while a.ui.file_work.saving() {
        a.poll_file_work();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    std::fs::remove_file(&path).unwrap();
    // the same findings in another language
    let rows = a.tp.state.checks.rows();
    let other = |(part, f): (usize, &Finding)| {
        let msg = format!("({})", f.msg);
        (part, Finding { msg, ..f.clone() })
    };
    let rows = rows.map(other).collect();
    a.tp.state.checks.set(rows, a.doc.data());
    rig.settle();
    let a = &mut rig.app;
    assert_eq!(a.tp.state.out_ver, program);
    assert!(!a.gen_stale() && !asks(a));
    // a name is an edit like any other
    a.edit(None, |d| d.parts[0].name = "Lid".into());
    assert!(a.gen_stale());
    assert_eq!(made(a), (program + 1, found));
    assert!(asks(a));
}

/// The answer goes with the project it was given for, also when the next one is the very same.
#[test]
fn an_answer_is_not_kept_for_another_project() {
    let mut a = app();
    let deep = |a: &mut App| {
        let deep = found(Kind::TooDeep, "Too deep.");
        a.tp.state.checks.set(vec![(0, deep)], a.doc.data());
        a.tp.jobs.checks_job = None;
        a.tp.state.checks_ver = a.tp.state.out_ver;
    };
    deep(&mut a);
    accept(&mut a);
    assert!(!asks(&mut a));
    a.open(&format!(
        "{}/../tests/data/outside_holes.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    a.regenerate();
    deep(&mut a);
    assert!(asks(&mut a));
}

fn settled(a: &mut App) {
    a.start_generation();
    a.finish_generation();
    for _ in 0..600 {
        if !a.poll_checks() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn the_generators_warnings_join_the_list_and_a_repeat_of_a_check_is_left_out() {
    let mut a = app();
    let stock_t = a.doc.data().stock.t;
    a.edit(None, |d| {
        d.ops[0].p.depth = stock_t + 4.0;
        // a cutter that reaches: with no cutting length set, a cut past three diameters also asks about the flutes
        for t in d.tools.iter_mut() {
            t.flute = 30.0;
        }
    });
    settled(&mut a);
    let out = a.tp.state.output.clone().unwrap();
    assert!(
        out.notes
            .iter()
            .any(|n| n.starts_with("⚠ ") && n.contains("more than the stock is thick")),
        "the generator says it: {:?}",
        out.notes
    );
    let deep: Vec<_> =
        a.tp.state
            .checks
            .findings()
            .filter(|f| f.op == Some(0) && matches!(f.kind, Kind::Spoilboard | Kind::TooDeep))
            .collect();
    assert_eq!(
        deep.len(),
        1,
        "the toolpath check says it once: {:?}",
        a.tp.state
            .checks
            .findings()
            .map(|f| (f.kind, &f.msg))
            .collect::<Vec<_>>()
    );
    assert!(
        !a.tp
            .state
            .checks
            .findings()
            .any(|f| f.kind == Kind::DeeperThanStock),
        "no second warning for the same thing"
    );
    // the check tells the deepest cut alone; of a second one the generator tells it
    a.edit(None, |d| {
        let mut deeper = d.ops[0].clone();
        deeper.id = patiocnc_core::ids::OperationId::from_wire(9).unwrap();
        d.ops[0].p.depth = stock_t + 1.0;
        for l in d.loops.iter_mut().filter(|l| l.uses_operation(d.ops[0].id)) {
            l.ops.push(deeper.id);
        }
        d.ops.push(deeper);
    });
    settled(&mut a);
    let Some(s) =
        a.tp.state
            .checks
            .findings()
            .find(|f| f.kind == Kind::DeeperThanStock)
    else {
        panic!("the depth is in the list")
    };
    assert!(s.msg.starts_with("Operation 1: the depth ("), "{}", s.msg);
    let out = a.tp.state.output.as_ref().unwrap();
    let note = (out.notes.iter()).find(|n| s.msg.contains(n.plain()));
    let named = note.expect("it is the generator's note").remedy();
    assert_eq!(s.remedy, Some(named), "what the note named is kept");
    assert!(a.tp.state.checks.rows().all(|(p, _)| p == 0));
}

/// Every text the app draws with the list open, after a few frames so it has settled.
fn window_texts(a: &mut App) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            _ => {}
        }
    }
    a.ui.win.checks = true;
    let ctx = egui::Context::default();
    let mut last = None;
    for i in 0..6 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 1000.0),
            )),
            time: Some(0.1 * f64::from(i)),
            ..Default::default()
        };
        last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
    }
    let mut out = vec![];
    for c in &last.unwrap().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

const NOTHING_FOUND: &str = "Nothing found: no move goes deeper than the cutting length, through the stock at rapid speed, outside the machine or into a clamp.";

/// Warnings from an older toolpath (or none at all) are never shown as a clean result.
#[test]
fn the_list_never_reports_clean_for_unchecked_output() {
    let mut a = app();
    // no check worker in flight that could land findings between frames
    a.tp.jobs.checks_job = None;
    a.tp.state.checks.clear();
    a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_sub(1);
    let texts = window_texts(&mut a);
    assert!(!texts.iter().any(|t| t == tr(NOTHING_FOUND)), "{texts:?}");
    let reason = unavailable(&a.tp).expect("the output is unchecked");
    assert!(texts.iter().any(|t| t == reason), "{texts:?}");
    // and once checked with nothing found, it says so
    a.tp.state.checks_ver = a.tp.state.out_ver;
    assert!(window_texts(&mut a).iter().any(|t| t == tr(NOTHING_FOUND)));
}

/// Checks that stopped with an error are a warning like any other, beside what the generator said, in every place.
#[test]
fn a_lost_check_worker_says_the_checks_could_not_run() {
    let mut a = app();
    let t = a.doc.data().stock.t;
    a.edit(None, |d| d.ops[0].p.depth = t + 0.4);
    a.regenerate();
    a.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
    assert_eq!(unavailable(&a.tp), Some(tr("checking…")));
    assert!(!a.poll_checks(), "nothing more is coming");
    assert!(a.tp.jobs.checks_job.is_none());
    assert_eq!(unavailable(&a.tp), None);
    let kinds: Vec<_> = a.tp.state.checks.findings().map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::DeeperThanStock, Kind::Unchecked]);
    let texts = window_texts(&mut a);
    assert!(!texts.iter().any(|t| t == tr(NOTHING_FOUND)), "{texts:?}");
    let why = tr("The checks could not run. They run again after the next change.");
    assert!(texts.iter().any(|t| t == why), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("more than the stock is thick")),
        "{texts:?}"
    );
    a.export_gcode_dialog();
    assert!(a.ui.win.export_warn && !a.ui.win.export);
}
