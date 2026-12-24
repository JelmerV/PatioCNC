//! Linked Parts in the Design step: Make Part, Make unique, Break into shapes, Skip cutting, and the in-place Part editor.
//!
//! The editor works on a document of its own: `parts::edit_session` gives the opened instance's Part as a drawing (its shapes placed
//! where the instance puts them), and that document takes the place of the project while the editor is open, so every drawing,
//! selection, node, offset, combine and delete tool works on the Part unchanged. The project waits in [`PartEditCtx`] and the rest
//! of the drawing, the other instances of the Part included, is drawn dimmed around it from `parts::session_ghosts`, so the siblings
//! follow every change. *Done* (or Esc, or leaving Design, saving, exporting, opening) writes the Part back as one undo step,
//! "Edit part <name>".
//!
//! The toolpath is always the whole job's: while the editor is open it is made from [`App::whole_job`], the project as Done would
//! leave it, never from the editor's own document, which holds one Part.
use super::{App, Changed, Document, Step};
use patiocnc_core::document::edit::EditError;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::parts;
use patiocnc_core::selection::Selection;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The open Part editor: which instance of which Part, the project waiting beside it, and the drawing around it (worked out once
/// per edit of the Part).
pub struct PartEditCtx {
    pub part: ObjectId,
    pub instance: ObjectId,
    pub name: String,
    pub main: Document,
    /// The edit version the editor's document started with: at any other the Part has been edited (or edited and undone).
    opened: u64,
    /// The Part as the editor opened it, to see what Done has to write back.
    start: Arc<ProjectData>,
    pub ghosts: Option<(u64, Arc<Vec<LoopData>>)>,
}

impl PartEditCtx {
    /// The project as Done would leave it now, with the editor's document `session` written back by the same commands. When the
    /// Part is refused it is the project as it was, which is all there is until the edits can be written back.
    pub fn whole_job(&self, session: &Document) -> Cow<'_, ProjectData> {
        self.written_back(session)
            .unwrap_or(Cow::Borrowed(self.main.data()))
    }

    /// [`PartEditCtx::whole_job`], or why the project refuses the edits. The project itself does not change.
    fn written_back(&self, session: &Document) -> Result<Cow<'_, ProjectData>, EditError> {
        let main = self.main.data();
        let edited = part_edited(&self.start, session.data());
        if !edited && !library_changed(main, session.data()) {
            return Ok(Cow::Borrowed(main));
        }
        let mut done = self.main.session(main.clone());
        take_library(&mut done, session);
        if edited {
            patiocnc_core::commands::parts::commit_session(
                &mut done,
                self.instance,
                &self.name,
                session.data(),
            )?;
        }
        Ok(Cow::Owned(done.data().clone()))
    }
}

/// Whether the editor holds anything Done writes back (`parts::commit_session`): any difference from the project it opened, but for
/// what is seen to apart. That is the tool library and a machine with its safe height ([`take_library`]), an operation whose cutter was deleted (the project
/// moves it itself), and the counters for new ids, which an undone edit leaves higher. The undo steps do not tell: a change in the tool
/// library drops the steps that chose a cutter, while their edits stay.
fn part_edited(start: &ProjectData, now: &ProjectData) -> bool {
    let mut was = start.clone();
    patiocnc_core::toollib::reassign_missing(&mut was.ops, &now.tools);
    was.tools.clone_from(&now.tools);
    if let Some(m) = now.machine.as_ref().filter(|_| was.machine != now.machine) {
        was.job.safe = m.safe.unwrap_or(was.job.safe);
        was.machine = Some(m.clone());
    }
    (was.oid, was.sid) = (now.oid, now.sid);
    was != *now
}

/// How the message of a refused Done ends.
fn still_here() -> &'static str {
    tr("Your edits are still here. Undo the ones that caused this, then choose Done again.")
}

fn library_changed(main: &ProjectData, session: &ProjectData) -> bool {
    main.tools != session.tools || main.machine != session.machine
}

/// The tool library and the machine list write to the document on screen. With the Part editor open that is `session`, so the
/// project takes its cutters and machine over: before the Part, whose operations may use a cutter the project does not have yet.
fn take_library(project: &mut Document, session: &Document) {
    let (to, from) = (project.data(), session.data());
    let machine = from
        .machine
        .as_ref()
        .filter(|m| to.machine.as_ref() != Some(m));
    let (new_tools, dirty) = (to.tools != from.tools, session.dirty());
    if new_tools {
        project.sync_tools(from.tools.clone(), dirty);
    }
    if let Some(m) = machine {
        project.sync_machine(m, None, dirty);
    }
}

impl App {
    /// The project every program, check and time is made from: the document, or with the Part editor open the whole project
    /// with the Part as edited so far.
    pub fn whole_job(&self) -> Cow<'_, ProjectData> {
        match &self.canvas.part_edit {
            Some(c) => c.whole_job(&self.doc),
            None => Cow::Borrowed(self.doc.data()),
        }
    }

    /// The in-place Part editor is open.
    pub fn part_editing(&self) -> bool {
        self.canvas.part_edit.is_some()
    }

    /// The edit bar's text: "Editing part: Side panel (3 instances)".
    pub fn part_edit_title(&self) -> Option<String> {
        let c = self.canvas.part_edit.as_ref()?;
        let n = c
            .main
            .data()
            .instances
            .iter()
            .filter(|i| i.part == c.part)
            .count();
        Some(tr_f(
            "Editing part: {name} ({count})",
            &[
                ("name", &c.name),
                ("count", &tr_n(n as u64, "{n} instance", "{n} instances")),
            ],
        ))
    }

    /// The single instance of the selection, if that is all it holds.
    pub fn selected_instance(&self) -> Option<ObjectId> {
        let sel = self.doc.selection();
        let insts = parts::selected_instances(self.doc.data(), sel);
        (insts.len() == 1 && sel.len() == 1)
            .then(|| insts.into_iter().next())
            .flatten()
    }

    /// Opens instance `inst` in the Part editor (double click, Edit part, Enter). Design only; nothing happens while it is open.
    pub fn enter_part_edit(&mut self, inst: ObjectId) {
        if self.part_editing() {
            return;
        }
        let Some(sub) = parts::edit_session(self.doc.data(), inst) else {
            return;
        };
        let Some(i) = parts::instance(self.doc.data(), inst) else {
            return;
        };
        if i.lock {
            self.ui.note = Some(tr(patiocnc_core::why::LOCKED).into());
            return;
        }
        let (part, name) = (
            i.part,
            parts::part_of(self.doc.data(), i)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
        );
        self.close_tool_windows();
        // the export window lists the files of the project, not of a Part: opened again, it closes the editor
        self.ui.win.export = false;
        self.canvas.drag = super::Drag::None;
        self.canvas.rotate_mode = false;
        self.canvas.leave_node_edit();
        self.canvas.pen.clear();
        self.canvas.poly.clear();
        self.ui.step = Step::Design;
        let session = self.doc.session(sub);
        let main = std::mem::replace(&mut self.doc, session);
        self.canvas.part_edit = Some(Box::new(PartEditCtx {
            part,
            instance: inst,
            name,
            main,
            opened: self.doc.edit_ver(),
            start: self.doc.edit_snapshot(),
            ghosts: None,
        }));
    }

    /// Closes the Part editor and writes the Part back into the project as one undo step (none when nothing changed). The opened
    /// instance is selected again. When the project refuses the edits the editor stays open with them, and says so. False then: what
    /// the caller was to do with the whole project must wait.
    #[must_use = "the editor can stay open, and the document is then the Part alone"]
    pub fn finish_part_edit(&mut self) -> bool {
        let Some(ctx) = &self.canvas.part_edit else {
            return true;
        };
        self.canvas.drag = super::Drag::None;
        // a drag or a typed value still open (a text field kept the focus) is an edit too: it becomes a step before the count
        self.doc.end_continuous();
        if let Err(e) = ctx.written_back(&self.doc) {
            self.ui.step = Step::Design;
            // nothing goes on by itself once the project is saved another time
            (self.ui.pending, self.ui.after_save) = (None, None);
            let refused = tr_f("The part was not changed: {e}", &[("e", &e)]);
            self.say(super::Level::Error, format!("{refused}. {}", still_here()));
            return false;
        }
        let Some(ctx) = self.canvas.part_edit.take() else {
            return true;
        };
        // what an earlier Done said is over; any other message stays
        let refusal = |e: &String| e.ends_with(still_here());
        if self.ui.error.as_ref().is_some_and(refusal) {
            self.ui.error = None;
        }
        let PartEditCtx {
            instance,
            name,
            main,
            opened,
            start,
            ..
        } = *ctx;
        self.canvas.leave_node_edit();
        self.canvas.pen.clear();
        self.canvas.poly.clear();
        // a tool's plan was made on the Part's own document: it must not be committed on the project's
        self.tools.host.forget_plan();
        let mut session = std::mem::replace(&mut self.doc, main);
        crate::usage::gestures_ended(session.take_gestures_ended());
        self.doc.follow(&session);
        take_library(&mut self.doc, &session);
        if part_edited(&start, session.data()) {
            let sub = session.data().clone();
            let r = patiocnc_core::commands::parts::commit_session(
                &mut self.doc,
                instance,
                &name,
                &sub,
            );
            self.command(r);
        }
        // the program is asked for again even when nothing was written back: an edit undone leaves no step here
        if session.edit_ver() != opened {
            self.after_edit(&Changed {
                drawing: true,
                rest: true,
            });
        }
        let keep = self.doc.data().instances.iter().any(|i| i.id == instance);
        self.doc.set_selection(if keep {
            Selection::from([instance])
        } else {
            Selection::new()
        });
        true
    }

    /// Run every frame: the editor belongs to Design, so leaving Design closes it.
    pub fn part_edit_guard(&mut self) {
        if self.part_editing() && self.ui.step != Step::Design {
            let _ = self.finish_part_edit();
        }
    }

    /// The drawing around the open Part (dimmed on the canvas): the rest of the project and every other placement, live.
    pub fn part_edit_ghosts(&mut self) -> Option<Arc<Vec<LoopData>>> {
        let ver = self.doc.edit_ver();
        let sub = self.doc.data();
        let c = self.canvas.part_edit.as_mut()?;
        if let Some((v, g)) = &c.ghosts {
            if *v == ver {
                return Some(Arc::clone(g));
            }
        }
        let g = Arc::new(parts::session_ghosts(c.main.data(), c.instance, sub));
        c.ghosts = Some((ver, Arc::clone(&g)));
        Some(g)
    }

    /// Make Part (`Ctrl+Shift+P`): the selected shapes become a Part with one instance in their place, which is then selected.
    pub fn make_part_from_selection(&mut self) {
        let sel = self.doc.selection().clone();
        if patiocnc_core::why::editable(self.doc.data(), &sel).is_some() {
            return;
        }
        let r = patiocnc_core::commands::parts::make_part(&mut self.doc, &sel);
        let inst = self.command(r).flatten();
        if let Some(i) = inst {
            self.doc.set_selection(BTreeSet::from([i]));
        }
    }

    /// Make unique: the selected instances get a copy of their Part of their own.
    pub fn make_unique_selection(&mut self) {
        let ids = parts::selected_instances(self.doc.data(), self.doc.selection());
        if ids.is_empty() {
            return;
        }
        let r = patiocnc_core::commands::parts::make_unique(&mut self.doc, &ids);
        self.command(r);
    }

    /// Break into shapes: each selected instance becomes shapes of its own, which are then selected.
    pub fn break_selection(&mut self) {
        let ids = parts::selected_instances(self.doc.data(), self.doc.selection());
        if ids.is_empty() {
            return;
        }
        let r = patiocnc_core::commands::parts::break_into_shapes(&mut self.doc, &ids);
        let fresh: Selection = self.command(r).unwrap_or_default();
        self.doc.set_selection(fresh);
    }

    /// Skip cutting: the selected instances are drawn but not cut, or cut again when they all were skipped.
    pub fn toggle_skip_selection(&mut self) {
        let d = self.doc.data();
        let ids = parts::selected_instances(d, self.doc.selection());
        if ids.is_empty() {
            return;
        }
        let skip = !d
            .instances
            .iter()
            .filter(|i| ids.contains(&i.id))
            .all(|i| i.skip);
        let r = patiocnc_core::commands::parts::set_skip(&mut self.doc, &ids, skip);
        self.command(r);
    }

    /// The selection is all instances, all skipped (the menus' check mark).
    pub fn selection_skipped(&self) -> bool {
        let d = self.doc.data();
        let ids = parts::selected_instances(d, self.doc.selection());
        !ids.is_empty()
            && d.instances
                .iter()
                .filter(|i| ids.contains(&i.id))
                .all(|i| i.skip)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, Step};
    use patiocnc_core::ids::ObjectId;
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    /// An app with a rectangle and a hole, made into a Part, and a second instance of it.
    fn app_with_part() -> (App, ObjectId, ObjectId) {
        let mut a = App::new(None);
        a.ui.step = Step::Design;
        a.edit(None, |d| {
            d.loops.clear();
            d.loops
                .push(shapes::new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None));
            d.loops.push(shapes::new_circle([20.0, 20.0], 2.0, None));
            patiocnc_core::ids::normalize(d);
        });
        let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(all);
        a.make_part_from_selection();
        let first = a.selected_instance().unwrap();
        let second = a
            .edit(None, |d| {
                patiocnc_core::parts::duplicate_instance(d, first, 100.0, 0.0)
            })
            .unwrap();
        (a, first, second)
    }

    #[test]
    fn done_keeps_an_edit_whose_gesture_is_still_open() {
        let (mut a, first, _) = app_with_part();
        let part_before = a.doc.data().parts[0].clone();
        a.enter_part_edit(first);
        let one = a.doc.data().loops[0].id;
        let sel = Selection::from([one]);
        let ch = patiocnc_core::commands::translate_changes(a.doc.data(), &sel, 5.0, 0.0);
        a.doc.apply_continuous(None, ch).unwrap();
        assert!(a.doc.in_continuous());
        assert!(a.finish_part_edit());
        assert_ne!(
            a.doc.data().parts[0],
            part_before,
            "the move made in the editor was dropped"
        );
    }

    #[test]
    fn a_group_made_in_the_editor_is_kept_and_drawn_once() {
        let (mut a, first, _) = app_with_part();
        a.enter_part_edit(first);
        let hole = a.doc.data().loops[1].id;
        a.doc.set_selection(Selection::from([hole]));
        a.make_part_from_selection();
        assert_eq!(a.doc.data().instances.len(), 1);
        let ghosts = a.part_edit_ghosts().unwrap();
        assert_eq!(ghosts.len(), 2, "the second instance only");
        assert!(a.finish_part_edit());
        assert_eq!(patiocnc_core::expand::cutting(a.doc.data()).loops.len(), 4);
        assert_eq!(a.doc.data().parts.len(), 2);
    }

    #[test]
    fn make_part_selects_the_instance_in_one_undo_step() {
        let (mut a, first, _) = app_with_part();
        assert_eq!(a.doc.data().loops.len(), 0);
        assert_eq!(a.doc.data().parts.len(), 1);
        assert!(a.doc.data().instances.iter().any(|i| i.id == first));
        a.do_undo_drawing();
        a.do_undo_drawing();
        assert_eq!((a.doc.data().loops.len(), a.doc.data().parts.len()), (2, 0));
    }

    #[test]
    fn the_part_editor_changes_every_instance_and_undoes_in_one_step() {
        let (mut a, first, second) = app_with_part();
        let before = patiocnc_core::expand::cutting(a.doc.data()).into_owned();
        a.enter_part_edit(first);
        assert!(a.part_editing());
        assert_eq!(
            a.part_edit_title().unwrap(),
            "Editing part: Part 1 (2 instances)"
        );
        // the editor's drawing is the Part, placed where the first instance is
        assert_eq!(a.doc.data().loops.len(), 2);
        assert!(a.doc.data().parts.is_empty());
        let ghosts = a.part_edit_ghosts().unwrap();
        assert_eq!(ghosts.len(), 2, "the second instance, dimmed around it");
        // move the hole 5 mm right, in the editor, with the ordinary tools
        let hole = a.doc.data().loops[1].id;
        a.doc.set_selection(Selection::from([hole]));
        a.nudge(5.0, 0.0);
        let ghosts = a.part_edit_ghosts().unwrap();
        let moved = ghosts
            .iter()
            .map(|l| shapes::bbox(l).unwrap())
            .any(|b| (b[0] - 123.0).abs() < 0.01);
        assert!(
            moved,
            "the sibling follows live: {:?}",
            ghosts.iter().map(shapes::bbox).collect::<Vec<_>>()
        );
        // leaving Design closes the editor and writes the Part back
        a.ui.step = Step::Operations;
        a.part_edit_guard();
        assert!(!a.part_editing());
        assert_eq!(a.doc.selection(), &Selection::from([first]));
        let after = patiocnc_core::expand::cutting(a.doc.data()).into_owned();
        let hole_x = |d: &patiocnc_core::model::ProjectData| {
            d.loops
                .iter()
                .filter(|l| l.cr.is_some())
                .map(|l| (shapes::bbox(l).unwrap()[0] * 100.0).round() / 100.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(hole_x(&before), vec![18.0, 118.0]);
        assert_eq!(hole_x(&after), vec![23.0, 123.0], "both instances");
        assert_eq!(
            a.doc
                .history()
                .undo_step(a.doc.history().undo_len().wrapping_sub(1))
                .map(|s| s.0),
            Some("Edit part Part 1")
        );
        a.do_undo_drawing();
        assert_eq!(
            hole_x(&patiocnc_core::expand::cutting(a.doc.data())),
            vec![18.0, 118.0],
            "one step back"
        );
        let _ = second;
    }

    #[test]
    fn an_editor_closed_without_a_change_leaves_no_step() {
        let (mut a, first, _) = app_with_part();
        let steps = a.doc.history().undo_len();
        a.enter_part_edit(first);
        assert!(a.finish_part_edit());
        assert_eq!(a.doc.history().undo_len(), steps);
    }

    #[test]
    fn skip_unique_and_break_on_the_selected_instance() {
        let (mut a, first, second) = app_with_part();
        a.doc.set_selection(Selection::from([second]));
        a.toggle_skip_selection();
        assert!(a.selection_skipped());
        assert_eq!(
            patiocnc_core::expand::cutting(a.doc.data()).loops.len(),
            2,
            "only the first is cut"
        );
        a.toggle_skip_selection();
        assert!(!a.selection_skipped());
        a.make_unique_selection();
        assert_eq!(a.doc.data().parts.len(), 2);
        a.doc.set_selection(Selection::from([first]));
        a.break_selection();
        assert_eq!(a.doc.data().loops.len(), 2);
        assert_eq!(a.doc.selection().len(), 2, "the new shapes are selected");
        assert_eq!(
            a.doc.data().parts.len(),
            1,
            "the first Part went with its last instance"
        );
    }
}

#[cfg(test)]
mod tools_tests {
    use crate::app::{App, Step};
    use patiocnc_core::ids::ObjectId;
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    /// A Part of one 20 x 10 mm rectangle with its corner at (10, 10), one instance, selected.
    fn app() -> (App, ObjectId) {
        let mut a = App::new(None);
        a.ui.step = Step::Design;
        a.edit(None, |d| {
            d.loops.clear();
            d.loops
                .push(shapes::new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None));
            patiocnc_core::ids::normalize(d);
        });
        let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(all);
        a.make_part_from_selection();
        let i = a.selected_instance().unwrap();
        (a, i)
    }

    fn boxes(a: &App) -> Vec<[f64; 4]> {
        patiocnc_core::expand::cutting(a.doc.data())
            .loops
            .iter()
            .map(|l| {
                shapes::bbox(l)
                    .unwrap()
                    .map(|v| (v * 100.0).round() / 100.0)
            })
            .collect()
    }

    #[test]
    fn duplicate_mirror_copy_rotate_and_delete_work_on_instances() {
        let (mut a, i) = app();
        a.duplicate_selection();
        assert_eq!(
            a.doc.data().instances.len(),
            2,
            "a new placement of the Part"
        );
        assert_ne!(a.selected_instance(), Some(i));
        a.doc.set_selection(Selection::from([i]));
        a.mirror_copy_selection(true);
        assert_eq!(a.doc.data().instances.len(), 3);
        assert!(a.doc.data().instances[2].mirror);
        a.doc.set_selection(Selection::from([i]));
        a.rotate_selection_by(90.0);
        assert_eq!(a.doc.data().instances[0].rot_deg, 90.0);
        assert_eq!(
            boxes(&a)[0],
            [15.0, 5.0, 25.0, 25.0],
            "turned about its centre"
        );
        a.nudge(1.0, 0.0);
        assert_eq!(boxes(&a)[0], [16.0, 5.0, 26.0, 25.0]);
        a.delete_selection();
        assert_eq!(a.doc.data().instances.len(), 2);
    }

    #[test]
    fn align_nest_and_a_live_grid_take_instances_as_whole_units() {
        let (mut a, i) = app();
        assert!(
            crate::align::align_selection(&mut a, false, 0),
            "to the stock's left edge"
        );
        assert_eq!(boxes(&a)[0][0], 0.0);
        a.tools.array.cols = 3.0;
        a.tools.array.rows = 1.0;
        a.tools.array.gap_x = 5.0;
        a.tools.array.virtual_array = true;
        a.tools.array.editing = None;
        assert!(a.array_selection().is_none());
        assert_eq!(a.doc.data().arrays.len(), 1);
        assert_eq!(
            a.doc.data().instances[0].arr,
            Some(a.doc.data().arrays[0].id)
        );
        let xs: Vec<f64> = boxes(&a).iter().map(|b| b[0]).collect();
        assert_eq!(
            xs,
            vec![0.0, 25.0, 50.0],
            "the instance and two live copies of it"
        );
        a.doc.set_selection(Selection::from([i]));
        a.tools.array.circular = true;
        assert!(
            a.array_selection().is_some(),
            "a circle of placed parts is refused with a note"
        );
        a.tools.array.circular = false;
        let said = a.try_tool(patiocnc_core::tools::nest::ID, &[]);
        assert!(
            said.is_some_and(|m| m.starts_with("The copies of a live array")),
            "the copies come along and are not kept clear"
        );
        assert_eq!(
            a.doc.data().instances.len(),
            1,
            "nesting moves the instance, it does not break it"
        );
    }
}
