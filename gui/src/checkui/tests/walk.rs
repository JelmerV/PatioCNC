//! The rule of the Checks as a whole: whatever is done to a project, the warnings of the generator, the checks and the drawing are
//! the ones that the header, the list, the rows and the export question say, and no G-code reaches a file while one of them has not
//! been accepted.
use super::list::{counts, Rig};
use crate::app::actions::ActionId;
use crate::app::{App, ExportSnapshot, ExportTab, Step};
use crate::checkui::list::{order, Row};
use crate::checkui::unavailable;
use eframe::egui::{Event, Key, Modifiers, PointerButton};
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::{Clamp, ProjectData};
use patiocnc_core::opstate::OpState;
use patiocnc_core::shapes;
use patiocnc_core::split::Split;
use patiocnc_core::toolpath::note::NoteCode;
use patiocnc_core::toolpath::{Note, NoteLevel, Output};
use std::path::PathBuf;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// Opens two operations with a tool change, the first two shapes as a group, and as many inlays as asked, each with its plug on a piece
/// of its own.
fn open(a: &mut App, inlays: usize) {
    let load = |text| patiocnc_core::load_project(text).unwrap();
    let mut file = load(include_str!(
        "../../../../tests/data/two_ops_toolchange.project.json"
    ));
    let d = &mut file.data;
    // for its V-bit
    let other = load(include_str!(
        "../../../../tests/data/hardware_m0_aircut.project.json"
    ));
    for t in other.data.tools {
        if !d.tools.iter().any(|x| x.id == t.id) {
            d.tools.push(t);
        }
    }
    for i in 0..inlays {
        let at = [60., 60. + 30. * i as f64];
        d.loops.push(shapes::new_circle(at, 8., None));
        patiocnc_core::ids::normalize(d);
        let shape = d.loops.last().unwrap().id;
        shapes::add_inlay(d, &[shape].into_iter().collect());
        let n = d.ops.len();
        let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
        let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
        shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
    }
    a.doc.replace(file, String::new());
    a.reset_after_load();
    a.ui.step = Step::Design;
    let two = a.doc.data().loops.iter().take(2).map(|l| l.id);
    let two = two.collect();
    a.doc.set_selection(two);
    a.run_action(&eframe::egui::Context::default(), ActionId::Group);
    assert_eq!(a.doc.data().instances.len(), 1, "{:?}", a.ui.error);
}

/// The programs on hand with the jobs they cut, as the generator made them, and the place of their sheet.
fn programs(a: &App) -> Vec<(usize, ProjectData, std::sync::Arc<Output>)> {
    let st = &a.tp.state;
    let parts = st.first.iter().chain(&st.others);
    parts
        .map(|p| (p.index, (*p.data).clone(), p.output.clone()))
        .collect()
}

/// Every warning there is, worked out from its source: its operation, how it is counted, and its words.
type Warning = (Option<usize>, bool, String);

/// What the drawing, the checks and the generator warn of, each asked by itself. Of the generator's, `Err` when a check, the
/// drawing or a more telling note says the same.
fn sources(a: &App) -> (Vec<Warning>, Vec<Result<Note, Note>>) {
    let idle = idle(a);
    let of = |f: &checks::Finding| (f.op, f.kind.is_error(), f.msg.clone());
    let made = a.tp.state.out_from.as_ref().unwrap();
    let drawn: Vec<_> = checks::drawing(made)
        .into_iter()
        .filter(|f| !f.kind.is_info())
        .collect();
    let mut found: Vec<_> = drawn.iter().map(of).collect();
    let mut notes = vec![];
    for (i, (sheet, data, out)) in programs(a).iter().enumerate() {
        // what the checks find is not known when they did not run
        let ran = match a.tp.checks_failed() {
            true => vec![],
            false => checks::run_sheet(made, *sheet, data, out),
        };
        for f in &ran {
            // an operation that cuts nothing because its tool does not fit says so once, in the words of its note or in these
            let mut own = out.notes.iter().filter(|n| n.op == f.op);
            let row = |(_, g): (_, &checks::Finding)| {
                (g.kind, g.op, &g.msg) == (Kind::NoToolpath, f.op, &f.msg)
            };
            if f.kind == Kind::TooSmall
                && f.op.is_some_and(|k| idle.contains(&k))
                && (own.any(|n| n.code == NoteCode::ToolTooWideForShape)
                    || a.tp.state.checks.rows().any(row))
            {
                continue;
            }
            let mut f = f.clone();
            let mut own = out.notes.iter().filter(|n| n.op == f.op);
            let why =
                own.find(|n| (n.code, f.kind) == (NoteCode::InlayPlugTooTall, Kind::Spoilboard));
            if let Some(n) = why {
                f.msg = n.sentence();
            }
            let f = &f;
            // of the machine, and so of every program
            if !(i > 0 && f.op.is_none() && found.contains(&of(f))) {
                found.push(of(f));
            }
        }
        for n in &out.notes {
            let warns = n.level == NoteLevel::Warning || n.code == NoteCode::OpNoToolpath;
            let into = |k| ran.iter().any(|f| f.kind == k && f.op == n.op);
            let drew = |k| drawn.iter().any(|f| f.kind == k);
            let tall = |x: &Note| x.code == NoteCode::InlayPlugTooTall && x.op == n.op;
            let said = match n.code {
                NoteCode::DepthExceedsStock => into(Kind::Spoilboard) || out.notes.iter().any(tall),
                NoteCode::InlayPlugTooTall => into(Kind::Spoilboard),
                NoteCode::TabsSkipped => into(Kind::CutLoose),
                NoteCode::OpenPathsSkipped
                | NoteCode::NeedsClosedShapes
                | NoteCode::InlayNoClosedShapes => {
                    let open = |f: &checks::Finding| f.kind == Kind::OpenContour && f.op == n.op;
                    drawn.iter().any(open)
                }
                NoteCode::OutsideStock => drew(Kind::OutsideStock),
                NoteCode::StockExceedsMachine => i == 0 && drew(Kind::StockExceedsMachine),
                // said by the operation that cuts nothing
                NoteCode::OpNoToolpath => true,
                _ => false,
            };
            if warns {
                notes.push(if said { Err(n.clone()) } else { Ok(n.clone()) });
            }
        }
    }
    (found, notes)
}

/// The operations that have something to cut and cut nothing, by what the programs hold.
fn idle(a: &App) -> Vec<usize> {
    let cut: std::collections::BTreeSet<usize> = programs(a)
        .iter()
        .flat_map(|(_, _, out)| out.moves.iter().filter(|m| m.cut).map(|m| m.op))
        .collect();
    let made = a.tp.state.out_from.as_ref().unwrap();
    let whole = patiocnc_core::expand::cutting(made);
    let some = |k: usize| {
        let o = &whole.ops[k];
        let mut own = whole.loops.iter().filter(|l| l.uses_operation(o.id));
        own.any(|l| l.closed() || o.p.kind.takes_open_shapes())
    };
    (0..whole.ops.len())
        .filter(|k| !cut.contains(k) && some(*k))
        .collect()
}

struct Walk {
    rig: Rig,
    rng: Rng,
    dir: PathBuf,
    /// The program that "Export anyway" was last answered for.
    accepted: Option<u64>,
    /// What the choice of a file was opened for.
    to_file: Option<ExportSnapshot>,
    log: Vec<String>,
    asked: usize,
    files: usize,
    clear: usize,
    unchecked: usize,
    idle: usize,
    together: usize,
}

impl Walk {
    /// The list as the app has it, in its order.
    fn listed(&mut self) -> Vec<Warning> {
        let drawn = self.rig.app.drawing_checks();
        let rows = order(&self.rig.app.tp, &drawn, false);
        rows.iter()
            .map(|&row| {
                let f = match row {
                    Row::Toolpath(i) => self.rig.app.tp.state.checks.get(i).unwrap(),
                    Row::Drawing(i) => &drawn.findings[i],
                };
                (f.op, f.kind.is_error(), f.msg.clone())
            })
            .collect()
    }

    /// The program that a question is about: the one on hand, when anything was found.
    fn asked_about(&mut self) -> Option<u64> {
        let found = !self.list_is_whole().is_empty();
        found.then_some(self.rig.app.tp.state.out_ver)
    }

    fn known(&self) -> bool {
        unavailable(&self.rig.app.tp).is_none()
    }

    /// Everything that is known about the program on hand is in the list, and the list has nothing else.
    fn list_is_whole(&mut self) -> Vec<Warning> {
        let list = self.listed();
        let mut left = list.clone();
        let failed = self.rig.app.tp.checks_failed();
        let (found, notes) = sources(&self.rig.app);
        let mut take = |w: &Warning| match left.iter().position(|x| x == w) {
            Some(i) => {
                left.remove(i);
                true
            }
            None => false,
        };
        for w in &found {
            assert!(take(w), "{w:?} is not in {list:#?}\n{:?}", self.log);
        }
        let mut said: Vec<Warning> = vec![];
        for n in &notes {
            let (Ok(n) | Err(n)) = n;
            let w = (n.op, false, n.sentence());
            if notes.contains(&Err(n.clone())) || said.contains(&w) {
                continue;
            }
            let guess = n.code == NoteCode::OpNoToolpath;
            assert!(
                take(&w) || guess,
                "{w:?} is not in {list:#?}\n{:?}",
                self.log
            );
            said.push(w);
        }
        let idle = idle(&self.rig.app);
        self.idle += idle.len();
        let checks = &self.rig.app.tp.state.checks;
        let unsaid = |k: &usize| {
            let mut own = checks.rows().filter(|(_, f)| f.op == Some(*k));
            !own.any(|(_, f)| f.kind == Kind::NoToolpath)
        };
        let unsaid: Vec<_> = idle.iter().filter(|k| unsaid(k)).collect();
        assert_eq!(unsaid, [&0; 0], "{list:#?}\n{:?}", self.log);
        if failed {
            let why = tr("The checks could not run. They run again after the next change.");
            assert!(take(&(None, false, why.into())), "{list:#?}");
        }
        // the rest: operations that cut nothing, in the words of their own note, and the same line about both programs
        left.retain(|w| !w.0.is_some_and(|k| idle.contains(&k)) && !said.contains(w));
        assert_eq!(left, [], "nothing says these\n{:?}", self.log);
        list
    }

    /// The header, the rows of the operations and the list say the same number.
    fn all_agree(&mut self) {
        self.frames(3);
        let drawn = self.rig.app.drawing_checks().iter().count();
        let ok = tr("✔ No warnings: nothing too deep, outside the machine or in a clamp's way.");
        if !self.known() {
            assert!(self.rig.text(ok).is_none(), "{:?}", self.log);
            assert!(self.rig.text(tr(super::NOTHING_FOUND)).is_none());
            // an operation that an edit leaves as it is stays as it was; one whose program is not checked has no tick
            let made = !self.rig.app.gen_stale() && self.rig.app.tp.state.output.is_some();
            for s in self.rig.app.op_states().iter().filter(|_| made) {
                assert_ne!(*s, OpState::UpToDate, "{:?}", self.log);
            }
            let c = counts(&mut self.rig.app);
            assert_eq!(c.map_or(0, |c| c.drawing.total()), drawn);
            return;
        }
        let list = self.list_is_whole();
        let errors = list.iter().filter(|w| w.1).count();
        let c = counts(&mut self.rig.app).unwrap().all();
        assert_eq!((c.errors, c.warnings), (errors, list.len() - errors));
        let numbers: Vec<_> = self.rig.counted().into_iter().map(|c| c.0).collect();
        let want = [errors, list.len() - errors];
        let want = want.iter().filter(|n| **n > 0).map(|n| n.to_string());
        assert_eq!(numbers, want.collect::<Vec<_>>(), "{:?}", self.log);
        if self.rig.app.ui.win.checks {
            let clean = self.rig.text(tr(super::NOTHING_FOUND)).is_some();
            assert_eq!(clean, list.is_empty(), "{:?}", self.log);
        }
        assert!(self.rig.text(ok).is_none() || list.is_empty());
        self.clear += usize::from(list.is_empty());
        let failed = self.rig.app.tp.checks_failed();
        self.unchecked += usize::from(failed);
        let idle = idle(&self.rig.app);
        for (k, s) in self.rig.app.op_states().iter().enumerate() {
            let own = |e: bool| list.iter().filter(|w| w.0 == Some(k) && w.1 == e).count();
            let own = (own(true), own(false));
            let right = match *s {
                OpState::Error { count } => count == own.0,
                OpState::Warning { count } => own.0 == 0 && count == own.1,
                OpState::UpToDate => own == (0, 0) && !failed && !idle.contains(&k),
                OpState::NotChecked => own == (0, 0) && failed,
                OpState::NothingToCut { .. } => own == (0, 0),
                _ => false,
            };
            assert!(right, "operation {k}: {s:?} for {own:?}\n{:?}", self.log);
        }
    }

    /// Draws a few frames and sees whether one of them leads to a file.
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.rig.frame(events);
        let snap = &self.rig.app.tp.export.export_snap;
        if self.to_file.is_none() && snap.is_some() {
            self.to_file = snap.clone();
            self.a_file_is_allowed();
        }
    }

    /// The one rule of the export: nothing was found, or it was accepted for this very program.
    fn a_file_is_allowed(&mut self) {
        assert!(self.known(), "{:?}", self.log);
        let now = self.asked_about();
        let yes = now.is_none() || self.accepted == now;
        assert!(yes, "unasked: {:#?}\n{:?}", self.listed(), self.log);
    }

    fn press(&mut self, button: &'static str) -> bool {
        let Some(at) = self.rig.button(tr(button)) else {
            return false;
        };
        let pos = at.center();
        self.log.push(format!("press {button}"));
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frames(2);
        true
    }

    fn escape(&mut self) {
        self.log.push("Escape".into());
        self.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        self.frames(2);
    }

    fn act(&mut self, id: ActionId) {
        let ctx = self.rig.ctx.clone();
        self.rig.app.run_action(&ctx, id);
    }

    /// One change to the project, and now and then one that a person makes with a window open.
    fn edit(&mut self) {
        let a = &mut self.rig.app;
        let n = a.doc.data().ops.len();
        let k = self.rng.below(n);
        let t = a.doc.data().stock.t;
        let what = self.rng.below(14);
        self.log.push(format!("edit {what} of {k}"));
        let x = self.rng.below(100) as f64;
        match what {
            0 | 1 => {
                let depth = self.rng.of(&[1., 3., t + 0.2, t + 0.4, t + 2.]);
                a.edit(None, |d| d.ops[k].p.depth = depth);
            }
            2 => {
                let size = self.rng.of(&[2., 6., 90.]);
                let tool = a.doc.data().ops[k].p.tool.clone();
                a.edit(None, |d| {
                    let cutter = d.tools.iter_mut().find(|t| t.id == tool);
                    cutter.unwrap().dia = size;
                });
            }
            3 => {
                let (tool, long) = (a.doc.data().ops[k].p.tool.clone(), self.rng.of(&[1., 40.]));
                a.edit(None, |d| {
                    let cutter = d.tools.iter_mut().find(|t| t.id == tool);
                    cutter.unwrap().flute = long;
                });
            }
            4 => a.edit(None, |d| {
                d.clamps.push(Clamp {
                    x,
                    y: x,
                    w: 30.,
                    h: 30.,
                    height: 40.,
                });
            }),
            5 => a.edit(None, |d| d.clamps.clear()),
            6 => a.edit(Some("Line"), |d| {
                let line = shapes::new_poly(&[[x, 5.], [x + 9., 9.]], false, Some(d.ops[k].id));
                d.loops.push(line.unwrap());
                patiocnc_core::ids::normalize(d);
            }),
            7 => a.edit(None, |d| d.loops.retain(|l| l.closed())),
            8 => a.edit(None, |d| {
                d.job.safe = if d.job.safe > 0. { 0. } else { 5. };
            }),
            9 => a.edit(None, |d| {
                for i in &mut d.instances {
                    i.skip = !i.skip;
                }
            }),
            10 => a.edit(None, |d| {
                // a sheet that is thinner than its plug, or thick enough
                for sheet in &mut d.sheets {
                    sheet.stock.t = if sheet.stock.t > 1. { 1. } else { 18. };
                }
            }),
            13 => self.act(ActionId::Undo),
            11 => self.act(ActionId::Redo),
            _ => {
                if a.part_editing() {
                    let _ = a.finish_part_edit();
                } else if let Some(copy) = a.doc.data().instances.first().map(|i| i.id) {
                    a.enter_part_edit(copy);
                }
            }
        }
    }

    /// The program is made, and its checks run, stop with an error or stay on their way; or not even that.
    fn wait(&mut self) {
        let how = self.rng.below(6);
        self.log.push(format!("wait {how}"));
        let a = &mut self.rig.app;
        let hold = |a: &mut App| {
            let (tx, pending) = crate::jobs::Job::pending();
            std::mem::forget(tx);
            a.tp.jobs.checks_job = Some(pending);
        };
        match how {
            0 => {
                a.regenerate();
                if a.tp.state.output.is_some() {
                    a.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
                }
            }
            1 => {
                a.regenerate();
                if a.tp.state.output.is_some() {
                    hold(a);
                }
            }
            _ => {
                a.regenerate();
                a.finish_checks();
            }
        }
        self.frames(1);
    }

    /// Settles what is still on its way for the frame after an unfinished edit, so that no worker brings it at its own time.
    fn hold_generation(&mut self) {
        let a = &mut self.rig.app;
        if a.gen_stale() {
            let (tx, pending) = crate::jobs::Job::pending();
            std::mem::forget(tx);
            a.tp.jobs.gen_job = Some(pending);
            a.tp.state.gen_pending = false;
        }
    }

    /// Goes for the export, with changes on the way, and answers whatever comes up.
    fn export(&mut self) {
        self.to_file = None;
        let open = self.rig.app.part_editing();
        self.log.push("export".into());
        let known = self.known();
        self.act(ActionId::Export);
        if open {
            // the tabs outside the group may be looked up first
            for _ in 0..2000 {
                self.rig.app.part_edit_guard();
                if !self.rig.app.part_editing() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        self.hold_generation();
        self.frames(3);
        if known && !open {
            // asked when it must, and no more than that
            let now = self.asked_about();
            let due = now.is_some() && self.accepted != now;
            assert_eq!(self.rig.app.ui.win.export_warn, due, "{:?}", self.log);
        }
        for _ in 0..8 {
            if let Some(snap) = self.to_file.take() {
                self.answer_file(snap);
                return;
            }
            let (ask, window) = (self.rig.app.ui.win.export_warn, self.rig.app.ui.win.export);
            if !ask && !window {
                return;
            }
            if self.rng.below(5) == 0 {
                self.edit();
                self.hold_generation();
                self.frames(1);
            }
            if self.rng.below(3) == 0 || !self.known() {
                self.wait();
            }
            if self.rig.app.ui.win.export_warn {
                self.answer_question();
            } else if self.rng.below(8) == 0 {
                self.escape();
            } else if self.rig.app.can_split() && self.rng.below(3) == 0 {
                self.rig.app.ui.export_split =
                    self.rng
                        .of(&[Split::One, Split::PerTool, Split::PerOperation]);
                self.frames(1);
            } else {
                self.press("Export…");
            }
        }
        self.rig.app.ui.win.export = false;
        self.rig.app.ui.win.export_warn = false;
        self.frames(1);
    }

    /// The sentences of the question in their order, each with the number of findings it says: one for several operations that run
    /// into the same clamps, and one for every other finding, such as that of the return after the last operation.
    fn question_lines(&mut self) -> Vec<(String, usize)> {
        let drawn = self.rig.app.drawing_checks();
        let app = &self.rig.app;
        let mut lines: Vec<(checks::Finding, Option<String>, Vec<usize>)> = vec![];
        for row in order(&app.tp, &drawn, false) {
            let (f, _, piece) = app.said(&drawn, row).unwrap();
            let hit: std::collections::BTreeSet<_> = f.clamps.iter().collect();
            let same = lines.iter_mut().find(|(g, p, _)| {
                let other: std::collections::BTreeSet<_> = g.clamps.iter().collect();
                let moves = f.mv.is_some() && g.mv.is_some();
                moves && !hit.is_empty() && (g.kind, p, other) == (f.kind, &piece, hit.clone())
            });
            match same {
                Some(line) => line.2.extend(f.op),
                None => lines.push((f.clone(), piece, f.op.into_iter().collect())),
            }
        }
        let said = |(f, _, ops): (checks::Finding, Option<String>, Vec<usize>)| {
            let n = checks::numbers(&ops);
            let them = if f.clamps.len() == 1 {
                "clamp"
            } else {
                "clamps"
            };
            let mut hit = f.clamps.clone();
            hit.sort_unstable();
            let these = format!("{them} {}", checks::numbers(&hit));
            let msg = match (ops.len(), f.kind) {
                (0 | 1, _) => f.msg,
                (_, Kind::Clamp) => {
                    format!("Operations {n} run into {these}. Move the {them} or the shapes.")
                }
                _ => format!("The tool holder of operations {n} runs into {these}. Move the {them}, or let the tools stick out further."),
            };
            (msg, ops.len().max(1))
        };
        lines.into_iter().map(said).collect()
    }

    fn answer_question(&mut self) {
        self.asked += 1;
        self.frames(2);
        let window = self.rig.app.ui.win.export;
        if self.known() {
            let total = self.list_is_whole().len();
            let lines = self.question_lines();
            for (msg, _) in lines.iter().take(4) {
                assert!(self.rig.text(msg).is_some(), "{msg}\n{:?}", self.log);
            }
            // what the lines say and what they leave out is the number in the header
            let said: usize = lines.iter().take(4).map(|l| l.1).sum();
            let more = format!("…and {} more", total - said);
            assert_eq!(self.rig.text(&more).is_some(), said < total, "{more}");
            self.together += usize::from(lines.iter().any(|l| l.1 > 1));
        }
        match self.rng.below(8) {
            0 => {
                self.press("Cancel");
                assert_eq!(self.rig.app.ui.win.export, window, "back to where it was");
            }
            1 => {
                self.press("Review warnings");
                assert!(self.rig.app.ui.win.checks && !self.rig.app.ui.win.export);
                assert!(self.to_file.is_none());
            }
            2 => self.escape(),
            _ => {
                let known = self.known();
                let now = known.then(|| self.asked_about()).flatten();
                self.accepted = now.or(self.accepted);
                assert!(self.press("Export anyway"));
                if !known {
                    assert!(self.rig.app.ui.win.export_warn, "nothing to accept yet");
                }
            }
        }
        if self.rig.app.ui.win.export_warn {
            self.escape();
        }
    }

    /// The dialog of the desktop gives a name, whatever has happened to the project since.
    fn answer_file(&mut self, snap: ExportSnapshot) {
        self.files += 1;
        self.edit();
        self.hold_generation();
        let a = &mut self.rig.app;
        // a test has no dialog of the desktop: it was closed again without a name
        a.ui.dlg = None;
        a.tp.export.export_snap = Some(snap.clone());
        let path = self.dir.join(format!("out-{}.nc", self.files));
        a.finish_dialog(crate::app::DlgKind::ExportGcode, path.clone());
        while a.poll_export() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if snap.split == Split::One {
            let lines = |t: &str| t.lines().map(str::to_owned).collect::<Vec<_>>();
            for part in &snap.parts {
                let suffix = patiocnc_core::sheets::file_suffix(&snap.data, part.index);
                let text = std::fs::read_to_string(App::split_path(&path, &suffix)).unwrap();
                assert_eq!(lines(&text), lines(&part.output.program_text()));
            }
        }
        // the answer is used up: the same dialog does not write what came after
        a.finish_dialog(crate::app::DlgKind::ExportGcode, path);
        assert!(a.tp.export.export_job.is_none());
    }
}

fn walk(seed: u64, inlays: usize, steps: usize) -> [usize; 6] {
    let mut app = App::new(None);
    open(&mut app, inlays);
    app.regenerate();
    app.finish_checks();
    let dir = std::env::temp_dir().join(format!("patiocnc-walk-{}-{seed}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rig = Rig::with(app);
    rig.app.ui.win.checks = true;
    let mut w = Walk {
        rig,
        rng: Rng(seed * 7919 + 1),
        dir,
        accepted: None,
        to_file: None,
        log: vec![],
        asked: 0,
        files: 0,
        clear: 0,
        unchecked: 0,
        idle: 0,
        together: 0,
    };
    for _ in 0..steps {
        if w.log.len() > 60 {
            w.log.drain(..30);
        }
        match w.rng.below(10) {
            0..=5 => {
                w.edit();
                if w.rng.below(4) == 0 {
                    w.hold_generation();
                } else {
                    w.wait();
                }
            }
            6 => {
                let step = w.rng.of(&[Step::Design, Step::Operations, Step::Export]);
                if !w.rig.app.part_editing() {
                    w.rig.app.ui.step = step;
                    w.rig.app.ui.show_export_tab(ExportTab::Export);
                }
                w.hold_generation();
            }
            7 if w.rng.below(6) == 0 => {
                w.log.push("another project".into());
                open(&mut w.rig.app, inlays);
                w.rig.app.ui.win.checks = true;
                w.wait();
            }
            _ => w.export(),
        }
        w.all_agree();
    }
    std::fs::remove_dir_all(&w.dir).unwrap();
    [w.asked, w.files, w.clear, w.unchecked, w.idle, w.together]
}

#[test]
fn no_warning_is_lost_and_none_is_exported_unasked() {
    let mut seen = [0; 6];
    for (seed, inlays) in [(22, 1), (23, 2), (30, 0), (62, 0)] {
        let got = walk(seed, inlays, 30);
        eprintln!("seed {seed}: {got:?}");
        seen.iter_mut().zip(got).for_each(|(a, b)| *a += b);
    }
    assert!(seen.iter().all(|n| *n > 0), "every kind was met: {seen:?}");
}
