//! *What this will do* says whose lines it shows. They are read beside the window, which takes seconds for a big program: until then
//! the lines there are can be of the program before or in another language, and never of another project or piece.
use super::*;
use crate::app::actions::ActionId;
use patiocnc_core::{i18n::tr, ids::ObjectId, shapes, summary::Row};

const READING: &str = "Reading the program…";
const NOTHING: &str = "Nothing is cut from this sheet.";
/// What only the program of the first project says.
const FIRST: &str = "T2 6 mm flat end mill";

impl Rig {
    fn summary() -> Self {
        let mut rig = Self::new(1354., 1.);
        rig.app.ui.step = Step::Export;
        rig.app.finish_summary();
        rig.settle();
        rig
    }
    /// Shows the summary while its lines are still being read.
    fn reading(&mut self) -> std::sync::mpsc::Sender<Vec<Row>> {
        let app = &mut self.app;
        let sheet = app.active_sheet();
        assert!(!(app.tp).read_summary(&app.ctx, sheet));
        let (tx, held) = crate::jobs::Job::pending();
        app.tp.jobs.summary_job.as_mut().unwrap().1 = held;
        self.settle();
        tx
    }
    fn read(&mut self) {
        self.app.tp.jobs.summary_job = None;
        self.app.finish_summary();
        self.settle();
    }
    fn made(&mut self) {
        self.app.regenerate();
        self.app.finish_checks();
    }
    fn has(&self, text: &str) -> bool {
        self.labels.iter().any(|(t, _)| t.contains(text))
    }
    /// Whether the word is beside the title, over lines that stay, and not in place of them.
    fn title_says(&self, word: &str) -> bool {
        let at = |text: &str| self.labels.iter().find(|(t, _)| t.contains(text));
        let title = at("What this will do").unwrap().1;
        (self.labels.iter()).any(|(t, p)| t == word && (p.y - title.y).abs() < 6.)
    }
    fn open_file(&mut self, name: &str) {
        let dir = env!("CARGO_MANIFEST_DIR");
        self.app.open(&format!("{dir}/../tests/data/{name}"));
        assert!(!self.app.doc.data().ops.is_empty());
        self.app.ui.step = Step::Export;
        self.app.ui.export_tab = crate::app::ExportTab::Export;
    }
}

#[test]
fn another_project_never_shows_the_lines_of_the_one_before() {
    let mut rig = Rig::summary();
    assert!(rig.has(FIRST));
    rig.open_file("outside_holes.project.json");
    rig.made();
    let _held = rig.reading();
    assert!(!rig.app.gen_stale());
    assert!(!rig.has(FIRST) && rig.has(READING));
    rig.read();
    assert!(!rig.has(FIRST) && !rig.has(READING) && rig.has("Starts the spindle"));
}

/// A reader of the project before that ends late has nobody to tell.
#[test]
fn a_late_reader_does_not_land_in_the_next_project() {
    let mut rig = Rig::summary();
    let (_, lines) = rig.app.tp.state.summary.clone().unwrap();
    rig.app.edit(None, |d| d.ops[0].p.depth += 0.5);
    rig.made();
    let late = rig.reading();
    rig.open_file("outside_holes.project.json");
    assert!(rig.app.tp.state.summary.is_none());
    assert!(late.send(lines).is_err(), "nothing listens");
    rig.made();
    rig.settle();
    assert!(!rig.has(FIRST));
}

#[test]
fn a_rebuilt_program_says_that_its_lines_are_still_read() {
    let mut rig = Rig::summary();
    assert!(rig.has("Down to Z -3 mm") && !rig.has(READING));
    rig.app.edit(None, |d| {
        d.ops.iter_mut().for_each(|o| o.p.depth = 4.);
    });
    rig.made();
    let _held = rig.reading();
    assert!(!rig.app.gen_stale());
    assert!(rig.has("Down to Z -3 mm") && rig.title_says(READING));
    rig.read();
    assert!(rig.has("Down to Z -4 mm") && !rig.has("Down to Z -3 mm"));
    assert!(!rig.has(READING));
    // back to the first project, but not to the first program
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, ActionId::Undo);
    rig.made();
    let _held = rig.reading();
    assert!(rig.has("Down to Z -4 mm") && rig.title_says(READING));
    rig.read();
    assert!(rig.has("Down to Z -3 mm") && !rig.has(READING));
}

/// A program is read in the units it was written in, whatever the next one will be in.
#[test]
fn other_units_are_read_from_their_own_program() {
    let mut rig = Rig::summary();
    rig.app.ui.imperial = true;
    rig.app.tp.state.summary = None;
    rig.read();
    assert!(rig.has("Down to Z -3 mm"));
    rig.made();
    let _held = rig.reading();
    assert!(rig.has("Down to Z -3 mm") && rig.title_says(READING));
    rig.read();
    assert!(!rig.has("Down to Z -3 mm") && rig.has("Down to Z -0.1181 in"));
    assert!(!rig.has(READING));
}

/// Two inlays, each with its plug on a sheet of its own.
fn plugs(rig: &mut Rig) -> [patiocnc_core::ids::OperationId; 2] {
    let mut plugs = vec![];
    rig.app.edit(None, |d| {
        let mut tool = d.tools[0].clone();
        (tool.id, tool.shape, tool.angle) = ("v".into(), "vbit".into(), 60.);
        d.tools.push(tool);
        for x in [40., 120.] {
            d.loops.push(shapes::new_circle([x, 60.], 15., None));
            patiocnc_core::ids::normalize(d);
            let shape = d.loops.last().unwrap().id;
            shapes::add_inlay(d, &[shape].into_iter().collect());
            let n = d.ops.len();
            let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
            let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
            shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
            plugs.push(plug);
        }
    });
    rig.made();
    assert_eq!(
        rig.app.tp.state.others.len(),
        2,
        "{:?}",
        rig.app.tp.state.gen_error
    );
    [plugs[0], plugs[1]]
}

#[test]
fn a_sheet_never_shows_the_lines_of_another() {
    let mut rig = Rig::summary();
    plugs(&mut rig);
    rig.read();
    let main = |rig: &Rig| rig.has(FIRST);
    assert!(main(&rig));
    let other = rig.app.tp.state.others[0].id;
    rig.app.set_active_sheet(other);
    let _held = rig.reading();
    assert!(!main(&rig) && rig.has(READING) && !rig.title_says(READING));
    rig.read();
    assert!(!main(&rig) && !rig.has(READING) && rig.has("Starts the spindle"));
}

/// The active sheet decides whose program the summary and the G-code are of. One that nothing is cut from any more says so, and
/// the lines of another sheet do not take their place.
#[test]
fn the_active_sheet_stays_when_a_program_goes() {
    let mut rig = Rig::summary();
    let [first, second] = plugs(&mut rig);
    let on = rig.app.tp.state.others[1].id;
    rig.app.set_active_sheet(on);
    rig.read();
    assert!(rig.has("Starts the spindle") && !rig.has(FIRST));
    rig.app.edit(None, |d| {
        shapes::remove_operation(d, first);
    });
    rig.made();
    rig.read();
    assert_eq!(rig.app.active_sheet(), on);
    assert!(rig.has("Starts the spindle") && !rig.has(NOTHING));
    rig.app.edit(None, |d| {
        // one that is still called "Plug" goes with its plug
        let sheet = d.sheets.iter_mut().find(|s| s.id == on).unwrap();
        sheet.stock.name = "Oak".into();
        shapes::remove_operation(d, second);
    });
    rig.made();
    rig.settle();
    assert_eq!(rig.app.active_sheet(), on);
    assert!(rig.has(NOTHING) && !rig.has("Starts the spindle") && !rig.has(FIRST));
    rig.app.ui.export_tab = crate::app::ExportTab::Gcode;
    rig.settle();
    assert!(rig.has(NOTHING) && !rig.has("G-code ("));
    rig.app.set_active_sheet(ObjectId::NONE);
    rig.settle();
    assert!(!rig.has(NOTHING) && rig.has("G-code ("));
}

/// With several sheets the summary has the time of each and of them all.
#[test]
fn the_summary_adds_up_the_sheets() {
    let mut rig = Rig::summary();
    assert!(!rig.has("All sheets"));
    plugs(&mut rig);
    rig.read();
    assert!(rig.has("All sheets") && rig.has("Total"));
    let n = rig.app.doc.data().ops.len();
    let mut sum = 0.0;
    let ids: Vec<_> = patiocnc_core::sheets::all(rig.app.doc.data())
        .iter()
        .map(|s| s.id)
        .collect();
    for id in ids {
        let time = rig.app.tp.sheet_timing(n, id).unwrap().total();
        assert!(rig.has(&crate::app::fmt_time(time)));
        sum += time;
    }
    let all = rig.app.tp.total_timing(n).unwrap().total();
    assert!((all - sum).abs() < 1e-9 && rig.has(&crate::app::fmt_time(all)));
}

#[test]
fn another_project_starts_at_its_first_sheet() {
    let mut rig = Rig::summary();
    plugs(&mut rig);
    let on = rig.app.tp.state.others[0].id;
    rig.app.set_active_sheet(on);
    rig.app.ui.v3.goto_line = Some(5);
    rig.open_file("outside_holes.project.json");
    assert!(rig.app.active_sheet().is_none());
    assert_eq!(rig.app.ui.v3.goto_line, None);
}

/// The language is the whole program's, so this runs in a process of its own.
#[test]
fn another_language_is_read_again() {
    const CHILD: &str = "PATIOCNC_SUMMARY_LANG";
    if std::env::var(CHILD).is_err() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "frame::tests::summary::another_language_is_read_again",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && log.contains("1 passed"),
            "{log}{err}"
        );
        return;
    }
    let mut rig = Rig::summary();
    assert!(rig.has("Starts the spindle"));
    patiocnc_core::i18n::set_language("de");
    let _held = rig.reading();
    assert!(rig.has("Starts the spindle") && rig.has("Programm wird gelesen…"));
    rig.read();
    assert!(!rig.has("Starts the spindle") && rig.has("Startet die Spindel"));
    assert!(!rig.has("lower-left corner") && rig.has(tr("lower-left corner")));
    // a clamp has the name in the drawing that the Checks list gives it
    rig.app.edit(None, |d| {
        d.clamps.push(patiocnc_core::model::Clamp {
            x: 0.,
            y: 0.,
            w: 60.,
            h: 60.,
            height: 20.,
        });
    });
    rig.app.ui.step = Step::Design;
    rig.settle();
    let name = patiocnc_core::i18n::tr_f("Clamp {n}", &[("n", &1)]);
    assert!(name != "Clamp 1" && rig.has(&name) && !rig.has("Clamp 1"));
}

/// The tabs are tabs with a name for a screen reader, and the one with the keyboard shows it.
#[test]
fn the_tabs_have_a_name_and_show_the_keyboard() {
    use eframe::egui::{
        accesskit::{Role, Toggled},
        Event, Key, Modifiers, RawInput, Shape,
    };
    let mut rig = Rig::summary();
    rig.ctx.enable_accesskit();
    let mut tabs = vec![];
    for i in 0..160 {
        rig.time += 0.1;
        let key = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Default::default(),
                egui::vec2(1354., 640.),
            )),
            time: Some(rig.time),
            events: if i % 2 == 0 { vec![key] } else { vec![] },
            ..Default::default()
        };
        crate::csd::tab_hook(&rig.ctx, &mut input);
        let ctx = rig.ctx.clone();
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            rig.app.ui_frame(ui);
            crate::csd::focus_ring(&ctx);
        });
        if i % 2 == 0 {
            continue;
        }
        let tree = out.platform_output.accesskit_update.expect("a tree");
        let Some((_, node)) = tree.nodes.iter().find(|(id, _)| *id == tree.focus) else {
            continue;
        };
        if node.role() != Role::Tab {
            continue;
        }
        let name = node.label().unwrap_or_default().to_owned();
        if tabs.iter().any(|(n, _)| *n == name) {
            break;
        }
        let ink = crate::theme::tokens(&ctx).focus;
        let word = rig.ctx.memory(|m| m.focused()).unwrap();
        let word = rig.ctx.read_response(word).unwrap().rect;
        let ring = |s: &Shape| matches!(s, Shape::Rect(r) if r.stroke.color == ink && r.rect.contains_rect(word));
        assert!(out.shapes.iter().any(|s| ring(&s.shape)), "{name}");
        tabs.push((name, node.toggled() == Some(Toggled::True)));
    }
    let tab = |name: &str, on| (name.to_owned(), on);
    assert_eq!(
        tabs,
        [
            tab("Summary", true),
            tab("G-code", false),
            tab("Notes", false)
        ]
    );
}

/// *Copy* is one click, and the message says what is wrong with the program that is now on the clipboard.
#[test]
fn a_copy_says_how_many_warnings_the_program_has() {
    let mut rig = Rig::summary();
    rig.app.ui.export_tab = crate::app::ExportTab::Gcode;
    let copy = |rig: &mut Rig| {
        (rig.app.ui.error, rig.app.ui.note) = (None, None);
        rig.settle();
        let at = rig.label("Copy").expect("the button");
        rig.click(at);
        let said = rig.app.ui.error.clone();
        (said, rig.app.ui.banner_level.clone().map(|(l, _)| l))
    };
    rig.app.edit(None, |d| d.ops.truncate(1));
    rig.made();
    let drawn = rig.app.drawing_checks();
    let known = crate::checkui::counts::copied(&rig.app.tp, &drawn);
    assert_eq!(known.0, crate::app::Level::Info, "{known:?}");
    assert_eq!(copy(&mut rig).0, None, "nothing to warn of");
    // through the table
    rig.app.edit(None, |d| {
        let deep = d.stock.t + 5.;
        d.ops.iter_mut().for_each(|o| o.p.depth = deep);
    });
    rig.made();
    let (said, level) = copy(&mut rig);
    let said = said.expect("a message");
    assert_eq!(level, Some(crate::app::Level::Warning));
    let drawn = rig.app.drawing_checks();
    let all = crate::checkui::counts::Counts::of(&rig.app.tp, &drawn).unwrap();
    assert!(
        all.all().total() > 0 && said.contains(&all.all().words()),
        "{said}"
    );
    // the checks of this program have not come yet
    rig.app.tp.state.checks.clear();
    rig.app.tp.state.checks_ver = 0;
    let drawn = rig.app.drawing_checks();
    let (level, said) = crate::checkui::counts::copied(&rig.app.tp, &drawn);
    assert_eq!(level, crate::app::Level::Warning);
    assert!(said.contains("not known"), "{said}");
}

/// The lines of the G-code are for the mouse: Tab goes past them, and a click still takes the 3D view to a line.
#[test]
fn tab_does_not_stop_at_the_lines_of_the_gcode() {
    let mut rig = Rig::summary();
    rig.app.ui.export_tab = crate::app::ExportTab::Gcode;
    rig.settle();
    let list = rig.labels.iter().find(|(t, _)| t.starts_with("G0 "));
    let line = list.expect("a line of the program").1;
    let mut stops = 0;
    for _ in 0..40 {
        rig.frame(vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        rig.frame(vec![]);
        let at = rig.ctx.memory(|m| m.focused());
        let at = at.and_then(|id| rig.ctx.read_response(id));
        stops += at.is_some() as usize;
        let first = |r: egui::Response| r.rect.contains(line);
        assert!(!at.is_some_and(first), "a line has the focus");
    }
    assert!(stops > 0, "Tab goes somewhere");
    rig.click(line);
    assert!(
        rig.app.ui.v3.goto_line.is_some()
            || rig
                .app
                .ui
                .v3
                .gcode_lines(&rig.app.tp, ObjectId::NONE)
                .is_some()
    );
}

/// A message about the program on screen names the cutters it was made with: their names stay as they are in inches, though the
/// project has renamed them since.
#[test]
fn the_names_of_the_cutters_of_the_program_shown_stay() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.ui.disp_in = true;
    let made = rig.app.tp.state.out_from.clone().expect("a program");
    let mut was = (*made).clone();
    was.tools[0].name = "Old 7 mm cutter".into();
    rig.app.tp.state.out_from = Some(std::sync::Arc::new(was));
    rig.app.tp.state.gen_pending = false;
    rig.frame(vec![]);
    let mut said = String::new();
    let _ = crate::headless::run_ui(&rig.ctx, egui::RawInput::default(), |ui| {
        said = crate::widgets::localize(ui, "Old 7 mm cutter cuts 25.4 mm deep.");
    });
    assert_eq!(said, "Old 7 mm cutter cuts 1 in deep.");
}
