//! Every place that counts, names or follows a finding says the same: also once the project is not the one that was checked, and for
//! the findings that need no toolpath.
use super::list::{counts, found, Rig, DEEP, WINDOW};
use crate::app::{App, ExportTab, Step};
use crate::checkui::list::Row;
use crate::checkui::{counts::Tally, unavailable};
use eframe::egui::{self, vec2};
use patiocnc_core::checks::{Finding, Kind};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::OperationId;
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::opstate::OpState;

pub(super) fn load(name: &str) -> App {
    let mut a = App::new(None);
    a.open(&format!(
        "{}/../tests/data/{name}",
        env!("CARGO_MANIFEST_DIR")
    ));
    a.regenerate();
    a.finish_checks();
    a
}

impl Rig {
    pub fn with(mut a: App) -> Self {
        let mut rig = Self::new(WINDOW, 1.);
        a.ctx = rig.ctx.clone();
        a.ui.step = Step::Operations;
        a.answer_tool_question(crate::toolask::Answer::Keep);
        (a.ui.show_left, a.ui.show_right) = (true, true);
        rig.app = a;
        rig.settle();
        rig
    }
    /// The new program is there and its checks are not.
    pub fn made_not_checked(&mut self) {
        self.app.regenerate();
        let (tx, pending) = crate::jobs::Job::pending();
        std::mem::forget(tx);
        self.app.tp.jobs.checks_job = Some(pending);
        self.settle();
        assert!(unavailable(&self.app.tp).is_some());
    }
    /// Changes the project, and the new program stays on its way.
    pub fn edit_not_made(&mut self, change: impl FnOnce(&mut patiocnc_core::ProjectData)) {
        self.app.edit(None, change);
        let (tx, pending) = crate::jobs::Job::pending();
        std::mem::forget(tx);
        self.app.tp.jobs.gen_job = Some(pending);
        self.app.tp.state.gen_pending = false;
        self.settle();
        assert!(self.app.gen_stale());
    }
    pub fn leads_to(&mut self) -> Option<OperationId> {
        let drawn = self.app.drawing_checks();
        self.app.found_in(&drawn, Row::Toolpath(0))
    }
}

/// Two operations, a finding about the first of them, and the list open.
fn two_operations() -> (Rig, OperationId, OperationId) {
    let mut rig = Rig::with(load("two_ops_toolchange.project.json"));
    let ops = &rig.app.doc.data().ops;
    let (first, second) = (ops[0].id, ops[1].id);
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.open();
    assert_eq!(rig.leads_to(), Some(first));
    (rig, first, second)
}

#[test]
fn a_finding_follows_its_operation_when_the_order_changes() {
    let (mut rig, first, second) = two_operations();
    assert!(rig.text("now operation").is_none());
    rig.app.edit(None, |d| d.ops.swap(0, 1));
    assert_eq!(rig.leads_to(), Some(first), "not made yet");
    rig.made_not_checked();
    assert_eq!(rig.app.doc.data().ops[0].id, second);
    assert!(rig.text("now operation 2").is_some());
    rig.go();
    assert_eq!(rig.app.doc.data().act, Some(first));
    // back in the order that was checked
    let ctx = rig.ctx.clone();
    (rig.app).run_action(&ctx, crate::app::actions::ActionId::Undo);
    rig.made_not_checked();
    assert_eq!(rig.leads_to(), Some(first));
    assert!(rig.text("now operation").is_none());
}

#[test]
fn a_finding_of_a_deleted_operation_leads_nowhere_until_it_is_back() {
    let (mut rig, first, second) = two_operations();
    rig.app.edit(None, |d| {
        patiocnc_core::shapes::remove_operation(d, first);
    });
    rig.made_not_checked();
    assert_eq!(rig.app.doc.data().ops[0].id, second);
    assert_eq!(rig.leads_to(), None);
    assert!(rig.text(DEEP).is_some(), "still said, as of the one before");
    assert!(rig.text(tr("operation deleted")).is_some());
    assert!(rig.text(tr("Go to operation")).is_none());
    let ctx = rig.ctx.clone();
    (rig.app).run_action(&ctx, crate::app::actions::ActionId::Undo);
    rig.made_not_checked();
    assert_eq!(rig.leads_to(), Some(first));
    rig.go();
    assert_eq!(rig.app.doc.data().act, Some(first));
}

#[test]
fn another_project_takes_no_finding_over() {
    let (mut rig, first, _) = two_operations();
    // the same project again: its operations have the same ids
    rig.app.open(&format!(
        "{}/../tests/data/two_ops_toolchange.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    assert_eq!(rig.app.doc.data().ops[0].id, first);
    assert_eq!(rig.leads_to(), None);
    rig.made_not_checked();
    assert_eq!(rig.leads_to(), None);
    assert!(rig.text(DEEP).is_none());
}

/// A finding picked in the list is no longer picked once other findings took its place.
#[test]
fn new_findings_are_not_picked_for_the_old() {
    let mut rig = Rig::new(WINDOW, 1.);
    rig.open();
    rig.app.edit(None, |d| d.ops[0].p.depth = 15.0);
    rig.app.regenerate();
    let (_tx, pending) = crate::jobs::Job::pending();
    let real = rig.app.tp.jobs.checks_job.replace(pending);
    rig.settle();
    rig.go();
    assert!(rig.app.ui.check_sel.is_some());
    rig.app.tp.jobs.checks_job = real;
    rig.app.finish_checks();
    assert_eq!(rig.app.ui.check_sel, None);
}

/// Two open lines on an operation that cuts closed shapes, beside the closed ones.
fn with_open_lines() -> App {
    let mut a = load("outside_holes.project.json");
    let op = a.doc.data().ops[0].id;
    a.edit(None, |d| {
        for y in [90., 100.] {
            let line = patiocnc_core::shapes::new_poly(&[[10., y], [40., y]], false, Some(op));
            d.loops.push(line.unwrap());
        }
        patiocnc_core::ids::normalize(d);
    });
    a.regenerate();
    a.finish_checks();
    a
}

/// The number of warnings each place says: the operation's row, its inspector, the header, the Job summary, the review before the file is
/// written.
pub(super) fn agree(rig: &mut Rig, n: usize) {
    let warnings = Tally {
        errors: 0,
        warnings: n,
    };
    assert_eq!(rig.app.op_states()[0], OpState::Warning { count: n });
    assert_eq!(counts(&mut rig.app).unwrap().all(), warnings);
    let header: Vec<_> = rig.counted().into_iter().map(|c| c.0).collect();
    assert_eq!(header, [n.to_string()]);
    assert_eq!(rig.texts(tr("Go to operation")).len(), n);
    assert!(rig.text(tr(super::NOTHING_FOUND)).is_none());
    let words = warnings.words();
    let list = rig.at();
    rig.app.ui.step = Step::Operations;
    let first = rig.app.doc.data().ops[0].id;
    rig.app.doc.set_active_op(Some(first));
    rig.settle();
    let state = format!("{} {n}", tr("Warning"));
    let (row, inspector) = beside_the_drawing(rig, &state);
    assert_eq!((row, inspector), (1, 2), "the row; the title and the foot");
    let outside = |rig: &Rig| {
        let said = rig.texts(&words);
        said.iter().any(|(r, _)| !list.contains_rect(*r))
    };
    rig.app.ui.show_export_tab(ExportTab::Export);
    rig.settle();
    assert!(outside(rig), "the Job summary");
    rig.app.ui.step = Step::Operations;
    rig.app.ui.win.export = true;
    rig.settle();
    assert!(outside(rig), "the review");
    rig.app.ui.win.export = false;
    rig.settle();
}

/// How often `what` is said in the navigator, and how often in the inspector.
fn beside_the_drawing(rig: &Rig, what: &str) -> (usize, usize) {
    let canvas = crate::canvas::central_rect(&rig.ctx);
    let said = rig.texts(what);
    (
        said.iter().filter(|t| t.0.right() < canvas.left()).count(),
        said.iter().filter(|t| t.0.left() > canvas.right()).count(),
    )
}

/// While the program is made anew no place passes the old count for the new one: the header keeps it in grey, the operation says that it is
/// being updated, and the summary and the review count what the drawing itself says, which is known.
#[test]
fn while_the_program_is_made_anew_every_place_says_so() {
    let mut rig = Rig::with(with_open_lines());
    rig.made_not_checked();
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.open();
    agree(&mut rig, 2);
    rig.edit_not_made(|d| d.ops[0].p.depth = 2.);
    let weak = rig.ctx.global_style().visuals.weak_text_color();
    assert_eq!(rig.counted(), [("2".to_owned(), weak)]);
    assert_eq!(rig.app.op_states()[0], OpState::Updating);
    assert_eq!(beside_the_drawing(&rig, "Updating…"), (1, 2));
    assert!(rig.text("Warning 2").is_none());
    let why = unavailable(&rig.app.tp).unwrap();
    rig.escape();
    assert!(!rig.app.ui.win.checks);
    let known = |rig: &Rig| {
        assert!(rig.text(why).is_some());
        assert!(rig.text("1 warning").is_some() && rig.text("2 warnings").is_none());
    };
    rig.app.ui.show_export_tab(ExportTab::Export);
    rig.settle();
    known(&rig);
    rig.app.ui.step = Step::Operations;
    rig.app.ui.win.export = true;
    rig.settle();
    known(&rig);
    rig.app.ui.win.export = false;
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.open();
    agree(&mut rig, 1);
}

#[test]
fn skipped_open_shapes_are_said_alike_everywhere() {
    let mut rig = Rig::with(with_open_lines());
    assert!(rig.app.tp.state.checks.is_empty(), "the drawing's alone");
    rig.open();
    agree(&mut rig, 1);
    let weak = rig.ctx.global_style().visuals.weak_text_color();
    let said = "2 open shapes are left out";
    assert_ne!(rig.texts(said)[0].1, weak);
    assert!(rig.text("moves)").is_none(), "it counts shapes");
    // it is known at once: while the toolpath is checked it is neither grey nor counted again
    let (_tx, pending) = crate::jobs::Job::pending();
    rig.app.tp.jobs.checks_job = Some(pending);
    rig.app.tp.state.checks_ver = rig.app.tp.state.out_ver.wrapping_sub(1);
    rig.settle();
    assert!(rig.text(tr("checking…")).is_some());
    agree(&mut rig, 1);
    assert_ne!(rig.texts(said)[0].1, weak);
    assert_ne!(rig.counted()[0].1, weak);
    // a finding of the older program beside it is grey, and so is the number that has it in it
    let old = (0, found(Kind::TooDeep, DEEP));
    (rig.app.tp.state.checks).set(vec![old], rig.app.doc.data());
    rig.settle();
    assert_eq!(rig.texts(DEEP)[0].1, weak);
    assert_ne!(rig.texts(said)[0].1, weak);
    assert_eq!(rig.counted()[0], ("2".to_owned(), weak));
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    agree(&mut rig, 2);
    // it leads to the shapes of its operation
    rig.plant(vec![]);
    rig.go();
    let (_, at) = rig.focus().expect("the button has the focus");
    assert!(at.contains_rect(rig.text(tr("Edit shapes…")).unwrap()));
}

/// Without a program the drawing's findings are still known, and none of them passes for a finished check.
#[test]
fn skipped_open_shapes_are_said_without_a_program() {
    let mut rig = Rig::with(with_open_lines());
    rig.app.apply_generated(
        Err(patiocnc_core::toolpath::Note::error(
            patiocnc_core::toolpath::NoteCode::Internal,
            "refused",
        )),
        0.0,
    );
    rig.open();
    let c = counts(&mut rig.app).unwrap();
    assert_eq!(
        (c.toolpath, c.drawing.warnings, c.current),
        (None, 1, false)
    );
    assert_eq!(rig.counted().len(), 1);
    assert!(rig.text("2 open shapes are left out").is_some());
    assert!(rig.text(unavailable(&rig.app.tp).unwrap()).is_some());
}

/// The question before an export is about the drawing's findings as much as the toolpath's, and is asked again only for others.
#[test]
fn skipped_open_shapes_are_asked_about_before_an_export() {
    let mut rig = Rig::with(with_open_lines());
    let answer = |rig: &mut Rig| {
        rig.settle();
        rig.click(rig.text(tr("Export anyway")).unwrap().center());
        assert!(!rig.app.ui.win.export_warn && rig.app.ui.win.export);
        rig.app.ui.win.export = false;
    };
    rig.app.export_gcode_dialog();
    assert!(rig.app.ui.win.export_warn && !rig.app.ui.win.export);
    rig.settle();
    assert!(rig.text("2 open shapes are left out").is_some());
    answer(&mut rig);
    rig.app.export_gcode_dialog();
    assert!(!rig.app.ui.win.export_warn && rig.app.ui.win.export);
    rig.app.ui.win.export = false;
    // one more finding: both are said, with the number of the header
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.app.export_gcode_dialog();
    assert!(rig.app.ui.win.export_warn);
    rig.settle();
    assert!(rig.text("2 warnings").is_some(), "the number of the header");
    assert!(rig.text(DEEP).is_some() && rig.text("2 open shapes are left out").is_some());
    answer(&mut rig);
}

/// On every project of the tests the list has as many findings about an operation as its state counts, and the header has them all.
#[test]
fn the_list_and_the_operation_states_agree_on_real_projects() {
    let mut compared = 0;
    for name in [
        "holder_clamp.json",
        "outside_holes.project.json",
        "parts.project.json",
        "two_ops_toolchange.project.json",
    ] {
        for depth in [3., 16.] {
            let mut a = load(name);
            a.edit(None, |d| {
                let op = d.ops[0].id;
                let points = [[10., 10.], [40., 30.]];
                let line = patiocnc_core::shapes::new_poly(&points, false, Some(op));
                d.loops.push(line.unwrap());
                d.ops.iter_mut().for_each(|o| o.p.depth = depth);
                patiocnc_core::ids::normalize(d);
            });
            a.regenerate();
            a.finish_checks();
            if a.tp.state.output.is_none() {
                continue;
            }
            let drawn = a.drawing_checks();
            let checks = a.tp.state.checks.clone();
            let all: Vec<_> = (checks.findings())
                .chain(drawn.iter().map(|(_, f)| f))
                .collect();
            for (k, state) in a.op_states().iter().enumerate() {
                let mine = all.iter().copied().filter(|f| f.op == Some(k));
                let (errors, warnings): (Vec<_>, Vec<_>) = mine.partition(|f| f.kind.is_error());
                match state {
                    OpState::Error { count } => assert_eq!(*count, errors.len(), "{name} {k}"),
                    OpState::Warning { count } => {
                        assert_eq!((errors.len(), *count), (0, warnings.len()), "{name} {k}");
                    }
                    _ => assert_eq!(errors.len() + warnings.len(), 0, "{name} {k}"),
                }
                compared += 1;
            }
            assert_eq!(counts(&mut a).unwrap().all().total(), all.len(), "{name}");
        }
    }
    assert!(compared > 6, "{compared}");
}

/// Every clamp an operation runs into is named, in the list and in the question before an export.
#[test]
fn a_collision_names_all_its_clamps() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    let hits = |kind, clamps| Finding {
        clamps,
        ..found(kind, "Runs into a clamp.")
    };
    let all = [
        hits(Kind::Holder, vec![0]),
        hits(Kind::Clamp, vec![2, 0]),
        hits(Kind::Clamp, vec![1, 0, 2]),
    ];
    let titles = [
        "Tool holder hits clamp 1",
        "Tool hits clamps 1 and 3",
        "Tool hits clamps 1, 2 and 3",
    ];
    rig.plant(all.to_vec());
    rig.open();
    for t in titles {
        assert!(rig.text(t).is_some(), "{t} in the list");
    }
    rig.app.ui.win.checks = false;
    rig.app.export_gcode_dialog();
    rig.settle();
    for t in titles {
        assert!(rig.text(t).is_some(), "{t} in the question");
    }
    // the numbers are of the clamps that were checked
    rig.app.ui.win.export_warn = false;
    rig.open();
    rig.app.edit(None, |d| d.clamps.clear());
    rig.frame(vec![]);
    assert!(rig.text(titles[0]).is_none());
    assert!(rig.text(Kind::Holder.title()).is_some());
}

/// The clamp in the drawing names the operations that run into it by the numbers they have now, each once, and not one that is gone.
#[test]
fn a_clamp_in_the_drawing_names_the_operations_of_now() {
    let mut rig = Rig::with(load("holder_clamp.json"));
    rig.app.edit(None, |d| {
        let mut second = d.ops[0].clone();
        second.id = OperationId::from_wire(900).unwrap();
        d.ops.push(second);
        patiocnc_core::ids::normalize(d);
    });
    rig.app.regenerate();
    let hit = |op, kind| {
        (
            0,
            Finding {
                op,
                ..found(kind, DEEP)
            },
        )
    };
    let hits = vec![hit(Some(0), Kind::Clamp), hit(Some(0), Kind::Holder)];
    let show = |rig: &mut Rig, hits: Vec<(usize, Finding)>| {
        let st = &mut rig.app.tp.state;
        st.clamp_hits = crate::app::toolpaths::ClampHits::of(&hits, rig.app.doc.data());
        st.checks.set(hits, rig.app.doc.data());
        st.checks_ver = st.out_ver;
        rig.app.tp.jobs.checks_job = None;
        rig.settle();
    };
    let clamp = |rig: &Rig| {
        rig.text("Clamp 1")
            .expect("the clamp's name")
            .center_bottom()
    };
    let tip = |rig: &mut Rig, says: &str| {
        // the sign stands somewhere in the top right corner of the clamp
        let at = clamp(rig);
        (0..60).any(|k| {
            let step = vec2(2. * f32::from(k % 12_u8), 6. + 4. * f32::from(k / 12_u8));
            rig.frame(vec![egui::Event::PointerMoved(at + step)]);
            rig.frame(vec![]);
            rig.text(says).is_some()
        })
    };
    show(&mut rig, hits.clone());
    assert!(tip(&mut rig, "Operation 1 runs into this clamp"));
    rig.edit_not_made(|d| d.ops.swap(0, 1));
    assert!(tip(&mut rig, "Operation 2 runs into this clamp"));
    let both = vec![hit(Some(0), Kind::Clamp), hit(Some(1), Kind::Clamp)];
    show(&mut rig, both);
    assert!(tip(&mut rig, "Operations 1 and 2 run into this clamp"));
    let first = rig.app.doc.data().ops[0].id;
    rig.edit_not_made(|d| {
        patiocnc_core::shapes::remove_operation(d, first);
    });
    assert!(tip(&mut rig, "Operation 1 runs into this clamp"));
}

/// The job setup opens at the clamp of the finding, unfolded and in sight.
#[test]
fn a_collision_leads_to_its_clamp_in_the_job_setup() {
    let mut rig = Rig::new(WINDOW, 1.);
    let mut far = rig.app.doc.data().clamps[0].clone();
    far.x = 170.0;
    rig.app.edit(None, |d| d.clamps.extend([far.clone(), far]));
    rig.app.regenerate();
    rig.app.finish_checks();
    let folded = egui::Id::unique("clamp_folded");
    rig.ctx.data_mut(|d| d.insert_temp(folded, vec![true; 3]));
    crate::widgets::set_sidebar_collapsed(&rig.ctx, vec!["clamps".into()]);
    rig.plant(vec![Finding {
        clamps: vec![2, 1],
        ..found(Kind::Clamp, DEEP)
    }]);
    rig.open();
    let list = rig.at();
    let buttons = rig.texts(tr("Job setup"));
    let button = buttons.iter().find(|(r, _)| list.contains_rect(*r));
    rig.click(button.unwrap().0.center());
    rig.settle();
    let title = rig.text("Clamp 2").expect("the clamp is in sight");
    let field = rig.control(("clamp", 1usize));
    let (_, at) = rig.focus().expect("its first number has the focus");
    assert!(field.expand(2.).contains_rect(at), "{field} {at}");
    assert!(title.bottom() <= field.top() && field.bottom() < WINDOW.y - 40.);
}

/// With several sheets a finding says which one it is about, unless it is about the whole job.
#[test]
fn a_finding_of_a_sheet_says_which() {
    let mut rig = Rig::new(WINDOW, 1.);
    let first = patiocnc_core::ids::ObjectId::NONE;
    patiocnc_core::commands::sheets::duplicate(&mut rig.app.doc, first).unwrap();
    rig.app
        .edit(None, |d| d.sheets[0].stock.name = "Back".into());
    rig.app.regenerate();
    rig.app.finish_checks();
    rig.plant(vec![found(Kind::TooDeep, DEEP)]);
    rig.open();
    // (the switch of the sheets names them too)
    let tags = |rig: &Rig| {
        let list = rig.at();
        let mut all = rig.texts("Back");
        // the drawing under the list has the sheet's label
        let label = rig.texts("2 Back");
        all.retain(|t| list.contains_rect(t.0) && !label.contains(t));
        all
    };
    assert_eq!(tags(&rig).len(), 0);
    let row = Finding {
        sheet: Some(1),
        ..found(Kind::TooSmall, "Too small.")
    };
    rig.app.tp.state.checks.push(1, row);
    rig.settle();
    let tag = tags(&rig);
    let title = rig.text(Kind::TooSmall.title()).unwrap();
    assert_eq!(tag.len(), 1);
    assert!((tag[0].0.center().y - title.center().y).abs() < 2.);
}

/// A clamp of a sheet with clamps of its own has its number whatever happens to the clamps the other sheets share. The job setup shows it
/// among the clamps of its sheet, also after a number was typed there for another.
#[test]
fn a_clamp_of_a_sheet_of_its_own_is_not_one_of_the_job() {
    let mut rig = Rig::new(WINDOW, 1.);
    let first = patiocnc_core::ids::ObjectId::NONE;
    patiocnc_core::commands::sheets::duplicate(&mut rig.app.doc, first).unwrap();
    rig.app
        .edit(None, |d| d.sheets[0].clamps = Some(d.clamps.clone()));
    rig.app.regenerate();
    rig.app.finish_checks();
    let hit = |sheet| Finding {
        sheet: Some(sheet),
        clamps: vec![0],
        ..found(Kind::Clamp, DEEP)
    };
    let numbered = "Tool hits clamp 1";
    for (sheet, stays) in [(0, false), (1, true)] {
        rig.app.ui.win.checks = false;
        rig.plant(vec![hit(sheet)]);
        rig.open();
        assert_eq!(rig.texts(numbered).len(), 1, "sheet {sheet}");
        let list = rig.at();
        let buttons = rig.texts(tr("Job setup"));
        let button = buttons.iter().find(|(r, _)| list.contains_rect(*r));
        rig.click(button.unwrap().0.center());
        rig.settle();
        let field = rig.control(("clamp", 0usize)).expand(2.);
        let at = rig.focus().is_some_and(|(_, at)| field.contains_rect(at));
        assert!(at, "sheet {sheet}");
        let on = patiocnc_core::sheets::index_of(rig.app.doc.data(), rig.app.active_sheet());
        assert_eq!(on, Some(sheet));
        rig.edit_not_made(|d| d.clamps.clear());
        assert_eq!(!rig.texts(numbered).is_empty(), stays, "sheet {sheet}");
        let ctx = rig.ctx.clone();
        rig.app
            .run_action(&ctx, crate::app::actions::ActionId::Undo);
        rig.app.regenerate();
        rig.app.finish_checks();
    }
}

/// A relief's two steps and the feeds of each are settings with a tick box of their own.
#[test]
fn a_note_about_a_step_of_a_relief_leads_to_it() {
    let mut rig = Rig::new(vec2(1354., 900.), 1.);
    let ctx = rig.ctx.clone();
    for (setting, row) in [
        (Setting::Custom, "custom"),
        (Setting::Custom2, "custom2"),
        (Setting::Rough, "rough"),
        (Setting::Finish, "finish"),
    ] {
        rig.app.edit(None, |d| d.ops[0].p.kind = OpKind::Relief);
        let op = rig.app.doc.data().ops[0].clone();
        rig.app.inspect_operation(&ctx, op.id);
        let tools = rig.app.doc.data().tools.clone();
        crate::panels::show_setting(&ctx, &mut rig.app.ui, &op, &tools, setting);
        for _ in 0..16 {
            // a relief without a model has no toolpath to wait for
            rig.app.tp.state.gen_pending = false;
            rig.frame(vec![]);
        }
        let (_, at) = rig.focus().expect("a tick box has the focus");
        assert!(rig.control(row).expand(2.).intersects(at), "{setting:?}");
    }
}
