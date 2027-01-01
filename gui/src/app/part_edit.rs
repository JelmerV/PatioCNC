//! The group editor of the Design step, and Skip cutting.
//!
//! The editor works on a document of its own: `parts::edit_session` gives the opened group as a drawing (its shapes and the groups
//! in it, placed where they are on the stock), and that document takes the place of the project while the editor is open, so every
//! drawing, selection, node, offset, combine and delete tool works on the group unchanged. The project waits in [`PartEditCtx`] and
//! the rest of the drawing, the other copies of the group included, is drawn dimmed around it from `parts::session_ghosts`, so
//! linked copies follow every change. A group in the opened one is opened the same way from there: each level waits in the one
//! opened from it. *Done* (or Esc) closes one level and writes it back as one undo step, "Edit group <name>"; leaving Design,
//! saving, exporting and opening close them all.
//!
//! The toolpath is always the whole job's: while the editor is open it is made from `App::whole_job_told`, the project as Done would
//! leave it, never from the editor's own document, which holds one group.
use super::{App, Changed, Document, Step};
use patiocnc_core::commands::parts::{commit_session_with, TabsOutside};
use patiocnc_core::document::edit::EditError;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::parts::{
    self,
    even_tabs::{self, Memo, Tabs},
};
use patiocnc_core::selection::Selection;
use std::borrow::Cow;
use std::sync::Arc;

/// An open level of the group editor: which group, what it was opened from, waiting beside it, and the drawing around it (worked out
/// once per edit of the group).
pub struct PartEditCtx {
    pub instance: ObjectId,
    pub name: String,
    /// How many times the whole project had this group when it was opened: all of them change.
    copies: usize,
    /// The document it was opened from: the project, or the group `above` works on.
    main: Document,
    /// The level it was opened from, when that is a group too.
    above: Option<Box<PartEditCtx>>,
    /// The edit version the editor's document started with: at any other the Part has been edited (or edited and undone).
    opened: u64,
    /// The Part as the editor opened it, to see what Done has to write back.
    start: Arc<ProjectData>,
    pub ghosts: Option<(u64, Arc<Vec<LoopData>>)>,
}

impl PartEditCtx {
    /// The project itself, under all levels, as it was when the first group was opened.
    pub fn project(&self) -> &Document {
        self.above.as_ref().map_or(&self.main, |up| up.project())
    }

    /// Whether the project, or a group under this one, has changes that are in no file.
    pub fn waiting_dirty(&self) -> bool {
        self.main.dirty() || self.above.as_ref().is_some_and(|up| up.waiting_dirty())
    }

    /// The project as closing every level would leave it now, with the editor's document `session` written back by the same commands.
    /// A level that is refused counts as it was, which is all there is until its edits can be written back.
    #[cfg(test)]
    pub fn whole_job(&self, session: &Document) -> Cow<'_, ProjectData> {
        self.job(session, Tabs::Known)
    }

    /// [`PartEditCtx::whole_job`] without the tabs outside the group that have to be looked up (`tab_lookup`), for a look that does
    /// not ask for them.
    pub fn whole_job_but_tabs(&self, session: &Document) -> Cow<'_, ProjectData> {
        self.job(session, Tabs::Leave)
    }

    pub(super) fn job(&self, session: &Document, tabs: Tabs) -> Cow<'_, ProjectData> {
        self.job_with(session, tabs, &mut |_, _, _| {})
    }

    /// [`PartEditCtx::whole_job`] for a program or a file, with what is to be said about tabs outside the group that are not where they
    /// were.
    pub(super) fn whole_job_told(&self, session: &Document) -> (Cow<'_, ProjectData>, Vec<String>) {
        let mut notes: Vec<String> = vec![];
        let job = self.job_with(session, Tabs::Known, &mut |level, sub, done| {
            let tabs = TabsOutside::of(level.main.data(), level.instance, sub, Tabs::Known);
            for note in tabs.notes(done) {
                if !notes.contains(&note) {
                    notes.push(note);
                }
            }
        });
        (job, notes)
    }

    /// `each`: called for every level that is written back, with the group's drawing and what it was written back to.
    fn job_with(
        &self,
        session: &Document,
        tabs: Tabs,
        each: &mut dyn FnMut(&PartEditCtx, &ProjectData, &ProjectData),
    ) -> Cow<'_, ProjectData> {
        let done = self.written_back(session, tabs).ok().flatten();
        if let Some(done) = &done {
            each(self, session.data(), done.data());
        }
        match &self.above {
            Some(up) => up.job_with(done.as_ref().unwrap_or(&self.main), tabs, each),
            None => done.map_or(Cow::Borrowed(self.main.data()), |done| {
                Cow::Owned(done.data().clone())
            }),
        }
    }

    /// The document it was opened from with the edits in `session`, none when there are none, or why it refuses them. That document
    /// itself does not change.
    fn written_back(&self, session: &Document, tabs: Tabs) -> Result<Option<Document>, EditError> {
        let main = self.main.data();
        let edited = part_edited(&self.start, session.data());
        if !edited && !library_changed(main, session.data()) {
            return Ok(None);
        }
        let mut done = self.main.session(main.clone());
        take_library(&mut done, session);
        if edited {
            let (at, name, sub) = (self.instance, &self.name, session.data());
            commit_session_with(&mut done, at, name, sub, tabs)?;
        }
        Ok(Some(done))
    }

    /// What is drawn around the opened group: the rest of every level, as closing this one would leave it.
    fn around(&self, session: &Document) -> Vec<LoopData> {
        let mut out = parts::session_ghosts(self.main.data(), self.instance, session.data());
        if let Some(up) = &self.above {
            let done = self.written_back(session, Tabs::Leave).ok().flatten();
            out.extend(up.around(done.as_ref().unwrap_or(&self.main)));
        }
        out
    }

    /// Whether tabs outside a group that is open have to be looked up for the whole project.
    pub(super) fn asks(&self, session: &Document) -> bool {
        even_tabs::asks(self.main.data(), session.data())
            || self.above.as_ref().is_some_and(|up| up.asks(&self.main))
    }

    /// The groups that are open: each one's place and what it was opened as.
    pub(super) fn opened(&self) -> Vec<(ObjectId, u64)> {
        let mut out = self.above.as_ref().map_or(vec![], |up| up.opened());
        out.push((self.instance, self.opened));
        out
    }

    /// What is remembered of the tabs outside each group that is open, outermost first. A group that is opened again starts anew.
    pub(super) fn tab_memos(&self, session: &Document) -> Vec<Memo> {
        let mut out = (self.above.as_ref()).map_or(vec![], |up| up.tab_memos(&self.main));
        out.extend(session.data().opened.as_ref().map(|o| o.tabs.clone()));
        out
    }

    /// The project as closing every level has to leave it: worked out without a limit and without anything that is remembered.
    #[cfg(test)]
    pub(super) fn afresh(&self, session: &Document) -> ProjectData {
        let mut done = self.main.session(self.main.data().clone());
        take_library(&mut done, session);
        let mut sub = session.data().clone();
        if let Some(opened) = &mut sub.opened {
            opened.tabs = Memo::default();
        }
        if part_edited(&self.start, session.data()) {
            let find = Tabs::Find(&patiocnc_core::toolpath::Cancel::never());
            let (at, name) = (self.instance, &self.name);
            assert!(commit_session_with(&mut done, at, name, &sub, find).is_ok());
        }
        match &self.above {
            Some(up) => up.afresh(&done),
            None => done.data().clone(),
        }
    }

    /// A copy to work out [`PartEditCtx::whole_job`] with beside the window. What it looks up is known to this one too.
    pub(super) fn copy(&self) -> PartEditCtx {
        PartEditCtx {
            instance: self.instance,
            name: self.name.clone(),
            copies: self.copies,
            main: self.main.session(self.main.data().clone()),
            above: self.above.as_ref().map(|up| Box::new(up.copy())),
            opened: self.opened,
            start: Arc::clone(&self.start),
            ghosts: None,
        }
    }

    /// A save begun before the editor opened is done ([`Document::mark_written`]): the project beside the editor is what was
    /// written, and `session` follows its file name, as does every level between. Whether nothing is left to save, in no level either.
    pub fn mark_written(
        &mut self,
        session: &mut Document,
        path: &str,
        data: ProjectData,
        ver: u64,
    ) -> bool {
        let below = match &mut self.above {
            Some(up) => up.mark_written(&mut self.main, path, data, ver),
            None => self.main.mark_written(path, data, ver),
        };
        let all = below && session.edit_ver() == self.opened;
        session.set_path(path.to_string());
        if all {
            session.clear_dirty();
        }
        all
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

/// The tool library and the machine list write to the document on screen. With the group editor open that is `session`, so the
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
    /// The project every program, check and time is made from: the document, or with the group editor open the whole project
    /// with the Part as edited so far.
    #[cfg(test)]
    pub fn whole_job(&self) -> Cow<'_, ProjectData> {
        match &self.canvas.part_edit {
            Some(c) => c.whole_job(&self.doc),
            None => Cow::Borrowed(self.doc.data()),
        }
    }

    /// The in-place group editor is open.
    pub fn part_editing(&self) -> bool {
        self.canvas.part_edit.is_some()
    }

    /// The project itself, with an open group as it was opened.
    pub fn project_beside(&self) -> &ProjectData {
        let mut at = self.canvas.part_edit.as_deref();
        let mut data = self.doc.data();
        while let Some(c) = at {
            data = c.main.data();
            at = c.above.as_deref();
        }
        data
    }

    /// The opened groups, outermost first.
    pub fn open_groups(&self) -> Vec<&str> {
        let mut out = vec![];
        let mut at = self.canvas.part_edit.as_deref();
        while let Some(c) = at {
            out.push(c.name.as_str());
            at = c.above.as_deref();
        }
        out.reverse();
        out
    }

    /// The opened group for the edit bar, with how many copies change with it.
    pub fn part_edit_title(&self) -> Option<String> {
        let c = self.canvas.part_edit.as_ref()?;
        if c.copies < 2 {
            return Some(c.name.clone());
        }
        Some(tr_f(
            "{name} (changes all {n} linked copies)",
            &[("name", &c.name), ("n", &c.copies)],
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

    /// Opens group `inst` in the group editor (double click, Edit group, Enter), also one in the group that is open. Design only.
    pub fn enter_part_edit(&mut self, inst: ObjectId) {
        let Some(sub) = parts::edit_session(self.doc.data(), inst) else {
            return;
        };
        if let Some(why) = patiocnc_core::why::groups::open(self.doc.data(), inst) {
            self.blocked(tr(why));
            return;
        }
        let Some(i) = parts::instance(self.doc.data(), inst) else {
            return;
        };
        let name = parts::part_of(self.doc.data(), i).map(|p| p.name.clone());
        let name = name.unwrap_or_default();
        let part = i.part;
        let whole = match &self.canvas.part_edit {
            Some(c) => c.whole_job_but_tabs(&self.doc),
            None => Cow::Borrowed(self.doc.data()),
        };
        let copies = patiocnc_core::nesting::placed_counts(&whole, |_| true);
        drop(whole);
        let copies = copies.get(&part).copied().unwrap_or(1);
        self.close_tool_windows();
        // the export window lists the files of the project, not of a Part: opened again, it closes the editor
        (self.ui.win.export, self.ui.win.export_warn) = (false, false);
        self.canvas.drag = super::Drag::None;
        self.canvas.rotate_mode = false;
        self.canvas.leave_node_edit();
        self.canvas.pen.clear();
        self.canvas.poly.clear();
        self.ui.step = Step::Design;
        let session = self.doc.session(sub);
        let main = std::mem::replace(&mut self.doc, session);
        let above = self.canvas.part_edit.take();
        self.canvas.part_edit = Some(Box::new(PartEditCtx {
            instance: inst,
            name,
            copies,
            main,
            above,
            opened: self.doc.edit_ver(),
            start: self.doc.edit_snapshot(),
            ghosts: None,
        }));
    }

    /// Closes every open level ([`App::finish_part_edit`]), for what needs the whole project.
    #[must_use = "the editor can stay open, and the document is then one group alone"]
    pub fn close_part_editor(&mut self) -> bool {
        self.close_groups_to(0)
    }

    /// Closes the innermost groups until `depth` are open.
    pub fn close_groups_to(&mut self, depth: usize) -> bool {
        while self.open_groups().len() > depth {
            if !self.finish_part_edit() {
                self.close_down_to(depth);
                return false;
            }
        }
        true
    }

    /// Closes the innermost open group and writes it back into what it was opened from as one undo step (none when nothing changed).
    /// The group is selected again. When the edits are refused the editor stays open with them, and says so. False then: what the
    /// caller was to do with the whole project must wait.
    /// Also false while the tabs outside the group are looked up (`tab_lookup`): it closes by itself after that.
    #[must_use = "the editor can stay open, and the document is then the Part alone"]
    pub fn finish_part_edit(&mut self) -> bool {
        if !self.part_editing() {
            return true;
        }
        self.canvas.drag = super::Drag::None;
        // a drag or a typed value still open (a text field kept the focus) is an edit too: it becomes a step before the count
        self.doc.end_continuous();
        if !self.tabs_looked_up() {
            self.close_when_looked_up();
            return false;
        }
        let Some(ctx) = &self.canvas.part_edit else {
            return true;
        };
        if let Err(e) = ctx.written_back(&self.doc, Tabs::Known) {
            self.ui.step = Step::Design;
            // nothing goes on by itself once the project is saved another time
            (self.ui.pending, self.ui.after_save) = (None, None);
            let refused = tr_f("The group was not changed: {e}", &[("e", &e)]);
            self.say(super::Level::Error, format!("{refused}. {}", still_here()));
            return false;
        }
        let Some(ctx) = self.canvas.part_edit.take() else {
            return true;
        };
        // what an earlier Done said is over, and what waited for it; any other message stays
        let waits = tr("Finish editing the group first");
        let refusal = |e: &String| e.ends_with(still_here()) || e == waits;
        if self.ui.error.as_ref().is_some_and(refusal) {
            self.ui.error = None;
        }
        let PartEditCtx {
            instance,
            name,
            main,
            opened,
            start,
            above,
            ..
        } = *ctx;
        self.canvas.part_edit = above;
        if !self.part_editing() {
            self.tabs_outside_told();
        }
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
            // looked up by now, never here: that can take minutes
            let r = commit_session_with(&mut self.doc, instance, &name, &sub, Tabs::Known);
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
        self.close_if_looked_up();
        if self.part_editing() && self.ui.step != Step::Design {
            let _ = self.close_part_editor();
        }
    }

    /// The drawing around the open group (dimmed on the canvas): the rest of the project and every linked copy, live.
    pub fn part_edit_ghosts(&mut self) -> Option<Arc<Vec<LoopData>>> {
        let ver = self.doc.edit_ver();
        let doc = &self.doc;
        let c = self.canvas.part_edit.as_mut()?;
        if let Some((v, g)) = &c.ghosts {
            if *v == ver {
                return Some(Arc::clone(g));
            }
        }
        let g = Arc::new(c.around(doc));
        c.ghosts = Some((ver, Arc::clone(&g)));
        Some(g)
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
            "Part 1 (changes all 2 linked copies)"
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
            Some("Edit group Part 1")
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
    fn skip_unlink_and_ungroup_on_the_selected_instance() {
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
        a.unlink_selection();
        assert_eq!(a.doc.data().parts.len(), 2);
        a.doc.set_selection(Selection::from([first]));
        a.ungroup_selection();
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
        a.duplicate_linked();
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
