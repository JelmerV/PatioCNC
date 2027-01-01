//! Editing the drawing: history steps, delete, duplicate, offset, combine, nudge, snapping.
use super::*;
use patiocnc_core::document::{GestureFailure, StepFailure, StepRefusal};
use patiocnc_core::i18n::{tr, tr_f};

impl App {
    /// Test fixtures: the project `f` makes from the current one, loaded as a file is (no undo step, nothing unsaved), then the
    /// reactions to an edit.
    #[cfg(test)]
    pub(crate) fn set_up(&mut self, f: impl FnOnce(&mut ProjectData)) {
        let mut file = self.doc.file().clone();
        f(&mut file.data);
        let path = self.doc.path().to_string();
        self.doc.replace(file, path);
        self.after_doc_edit();
    }

    /// Test fixtures: one undo step built from `f`, which runs on a private working copy (`commands::derived`), then the
    /// reactions to an edit. A user action is a named core command; this is for tests that set a project up step by step.
    #[cfg(test)]
    pub fn edit<R>(&mut self, label: Option<&str>, f: impl FnOnce(&mut ProjectData) -> R) -> R {
        let (r, changes) = patiocnc_core::commands::scripted::derived(self.doc.data(), f);
        let c = self
            .doc
            .apply(label, changes)
            .unwrap_or_else(|e| panic!("a test edit built an invalid batch: {e:?}"));
        if c.any() {
            self.after_edit(&c);
        }
        r
    }

    /// The reactions to a core command ([`patiocnc_core::commands`]): its value, or `None` when the core refused its batch.
    /// A refusal changed nothing; the document keeps it and [`App::report_refusal`] tells the person at the end of the frame.
    pub fn command<T>(
        &mut self,
        r: Result<patiocnc_core::commands::Outcome<T>, patiocnc_core::document::edit::EditError>,
    ) -> Option<T> {
        use patiocnc_core::usage::{edit_error_code, EditOutcome};
        // a tool's preview applies on a scratch copy: that is no edit of the person's
        if !self.canvas.previewing {
            self.record_gestures();
            let outcome = match &r {
                Ok(o) if o.changed.any() => EditOutcome::Changed,
                Ok(_) => EditOutcome::NoOp,
                Err(e) => EditOutcome::Refused(edit_error_code(e)),
            };
            crate::usage::edit(outcome, self.doc.in_continuous());
        }
        let o = r.ok()?;
        if o.changed.any() {
            self.after_edit(&o.changed);
        }
        Some(o.value)
    }

    /// The reactions to an edit made straight on `self.doc` by a function that has only the document (Align, Trim).
    pub fn after_doc_edit(&mut self) {
        if !self.canvas.previewing {
            self.record_gestures();
            crate::usage::edit(
                patiocnc_core::usage::EditOutcome::Changed,
                self.doc.in_continuous(),
            );
        }
        self.after_edit(&Changed {
            drawing: true,
            rest: true,
        });
    }

    /// The pointer is up and no field has the keyboard: a drag or a typed value ends. Its frames become one undo step (or
    /// none, when it ended where it began) and one edit in the usage record.
    pub fn end_gesture(&mut self) {
        let ver = self.doc.edit_ver();
        self.doc.end_continuous();
        // what the drag moved to another sheet was made for it only now
        if self.doc.edit_ver() != ver {
            self.after_edit(&Changed {
                drawing: true,
                rest: true,
            });
        }
        self.record_gestures();
        crate::usage::edits_settled();
    }

    /// Records the gestures the document closed, by whichever way: the end of the drag, another edit, an undo, Esc, a save.
    /// Not on a tool preview's scratch copy.
    fn record_gestures(&mut self) {
        if !self.canvas.previewing {
            crate::usage::gestures_ended(self.doc.take_gestures_ended());
        }
    }

    /// What follows a change to the project besides its history: banner notes whose problem is fixed go, operations left
    /// without shapes are named, and the toolpaths are asked for again. Nothing while a tool preview runs on a scratch copy.
    pub fn after_edit(&mut self, _c: &Changed) {
        if self.canvas.previewing {
            return;
        }
        self.clear_fixed_notes();
        self.note_empty_ops();
        self.tp.state.gen_pending = true;
        // Give the user time to finish editing in Design before starting the next job.
        if !self.wants_toolpaths() {
            self.cancel_generation();
        }
    }

    /// Drops the banner sentences whose problem has been fixed (the drawing fits, the contours are joined, the text is outlines).
    pub(super) fn clear_fixed_notes(&mut self) {
        if self.ui.notes.is_empty() {
            return;
        }
        if self.ui.error.is_none() {
            self.ui.notes.clear();
            return;
        }
        let d = self.doc.data();
        let done: Vec<String> = self
            .ui
            .notes
            .iter()
            .filter(|(until, _)| match until {
                NoteUntil::Fits(ids) => {
                    let ids = ids.iter().copied().collect();
                    let there = patiocnc_core::parts::lift::placed_shapes(d, &ids);
                    shapes::bbox_many(there.iter()).is_none_or(|b| {
                        let on = patiocnc_core::sheets::at(d, b).stock;
                        (b[2] - b[0]) <= on.w + 1e-6 && (b[3] - b[1]) <= on.h + 1e-6
                    })
                }
                NoteUntil::Closed(ids) => !(d.loops.iter())
                    .chain(d.parts.iter().flat_map(|p| &p.loops))
                    .any(|l| ids.contains(&l.id) && patiocnc_core::cleanup::is_open_path(l)),
                NoteUntil::Selected(sel) => self.doc.selection() != sel,
                NoteUntil::Radius(sel, r) => shapes::radius_held(d, sel, *r) == 0,
                NoteUntil::NotText(g) => !d.groups.iter().any(|x| x.id == *g && x.text.is_some()),
            })
            .map(|(_, s)| s.clone())
            .collect();
        self.drop_notes(&done);
    }

    /// Takes the sentences `done` out of the banner.
    pub(crate) fn drop_notes(&mut self, done: &[String]) {
        if done.is_empty() {
            return;
        }
        self.ui.notes.retain(|(_, s)| !done.contains(s));
        if let Some(mut e) = self.ui.error.take() {
            let level = self.banner_level_with(&e);
            for s in done {
                e = e.replacen(s.as_str(), "", 1);
            }
            let e = e.split_whitespace().collect::<Vec<_>>().join(" ");
            if !e.is_empty() {
                self.ui.banner_level = level.map(|l| (l, e.clone()));
                self.ui.error = Some(e);
            }
        }
    }

    /// An operation that has lost its last shape stays, with all its settings, so the shapes can be redrawn and put back with
    /// "Use selected shapes" in the operation. The status bar says so once, when it happens; the trash icon removes the operation.
    /// A 3D relief works on the model, not on shapes, so it is never counted.
    pub(super) fn note_empty_ops(&mut self) {
        let d = self.doc.data();
        // A live array copies the same operation assignments as its originals. A Part contributes
        // geometry only while at least one of its placements is actually cut.
        let placed = patiocnc_core::parts::cut_parts(d);
        let geometry = d.loops.iter().chain(
            d.parts
                .iter()
                .filter(|p| placed.contains(&p.id))
                .flat_map(|p| &p.loops),
        );
        let empty: Vec<patiocnc_core::ids::OperationId> = d
            .ops
            .iter()
            .filter(|o| {
                !matches!(
                    o.p.kind,
                    patiocnc_core::opkind::OpKind::Relief | patiocnc_core::opkind::OpKind::Photo
                )
            })
            .filter(|o| !geometry.clone().any(|l| d.op_cuts(o, l)))
            .filter(|o| !(d.opened.as_ref()).is_some_and(|g| g.ops.contains(&o.id)))
            .map(|o| o.id)
            .collect();
        let fresh: Vec<patiocnc_core::ids::OperationId> = empty
            .iter()
            .copied()
            .filter(|id| !self.ui.empty_ops.contains(id))
            .collect();
        if !fresh.is_empty() {
            let name = |id: patiocnc_core::ids::OperationId| {
                d.ops
                    .iter()
                    .position(|o| o.id == id)
                    .map(|k| format!("{} ({})", k + 1, crate::panels::operation_name(&d.ops[k])))
                    .unwrap_or_default()
            };
            self.ui.note = Some(if fresh.len() == 1 {
                tr_f("Operation {op} has no shapes now but keeps its settings: select shapes and press \"Use selected shapes\" in it", &[("op", &name(fresh[0]))])
            } else {
                tr_f(
                    "{n} operations have no shapes now but keep their settings",
                    &[("n", &fresh.len())],
                )
            });
        }
        self.ui.empty_ops = empty;
    }

    /// Undo the last change of any kind (Edit menu, Ctrl+Z).
    pub fn do_undo(&mut self) {
        self.step(Scope::All, true);
    }
    pub fn do_redo(&mut self) {
        self.step(Scope::All, false);
    }
    /// Undo the last change to the drawing, leaving stock, operations, tools and the rest alone (toolbar).
    pub fn do_undo_drawing(&mut self) {
        self.step(Scope::Drawing, true);
    }
    pub fn do_redo_drawing(&mut self) {
        self.step(Scope::Drawing, false);
    }

    pub(super) fn step(&mut self, s: Scope, undo: bool) {
        // not in the middle of a drag on the canvas: the drag would go on from where it started, on top of the step
        if self.canvas.dragging() {
            return;
        }
        // a placed text is selected as a whole, but its letters may be more or fewer after the step: follow the text, not the shape ids
        let before = self.doc.data();
        let is_text =
            |d: &ProjectData, g: i64| d.groups.iter().any(|x| x.id == g && x.text.is_some());
        let mut texts: Vec<i64> = Vec::new();
        let mut group_selected: std::collections::HashSet<ObjectId> =
            std::collections::HashSet::new();
        for l in &before.loops {
            if !self.doc.selection().contains(&l.id) {
                continue;
            }
            let in_text = l.grp.is_some_and(|g| is_text(before, g));
            if in_text {
                if let Some(g) = l.grp {
                    texts.push(g);
                }
            }
            if in_text {
                group_selected.insert(l.id);
            }
        }
        texts.sort_unstable();
        texts.dedup();
        let curve = self.edited_curve();
        let task = crate::toolhost::works_on(self);
        let stepped = if undo {
            self.doc.try_undo(s)
        } else {
            self.doc.try_redo(s)
        };
        // a gesture still open became the step this takes back: its edit comes before the undo
        self.record_gestures();
        let c = match stepped {
            Ok(Some(c)) => c,
            Ok(None) => return,
            Err(StepFailure::Invalid(e)) => {
                let msg = if undo {
                    tr_f(
                        "That step could not be undone: it would have left {why} in the project. Nothing changed.",
                        &[("why", &e)],
                    )
                } else {
                    tr_f(
                        "That step could not be redone: it would have left {why} in the project. Nothing changed.",
                        &[("why", &e)],
                    )
                };
                self.say(crate::app::Level::Error, msg);
                return;
            }
            Err(StepFailure::Refused(refusal)) => {
                self.report_step_refusal(s, undo, refusal);
                return;
            }
        };
        crate::usage::record(if undo {
            patiocnc_core::usage::Event::Undo
        } else {
            patiocnc_core::usage::Event::Redo
        });
        self.follow_nodes(curve, |p| p);
        self.doc.sel_mut().retain(|id| !group_selected.contains(id));
        self.after_history(&c);
        let d = self.doc.data();
        let add: Vec<ObjectId> = d
            .loops
            .iter()
            .filter(|l| l.grp.is_some_and(|g| texts.contains(&g)))
            .map(|l| l.id)
            .collect();
        self.doc.sel_mut().extend(add);
        // a tool whose shapes the step took away has nothing left to do
        if task.is_some() && crate::toolhost::works_on(self) != task {
            self.close_tool_windows();
        }
    }

    /// Tells the person why an undo or redo of `s` was refused.
    fn report_step_refusal(&mut self, s: Scope, undo: bool, refusal: StepRefusal) {
        // "use the Edit menu" only when the Edit menu would take the step
        let edit_menu_helps =
            s == Scope::Drawing && self.doc.step_refusal(Scope::All, undo).is_none();
        let msg = match (refusal, undo, edit_menu_helps) {
            (StepRefusal::Skips, true, _) => tr("This drawing change cannot be undone on its own: later changes to the operations depend on it. Use Undo in the Edit menu."),
            (StepRefusal::Skips, false, _) => tr("This drawing change cannot be redone on its own: the operations have changed since. Use Redo in the Edit menu."),
            (StepRefusal::Linked, true, true) => tr("This drawing change cannot be undone on its own: a linked shape follows later changes to the operations. Use Undo in the Edit menu."),
            (StepRefusal::Linked, false, true) => tr("This drawing change cannot be redone on its own: a linked shape would no longer match its operation. Use Redo in the Edit menu."),
            (StepRefusal::Linked, true, false) => tr("This change cannot be undone now: a linked shape would no longer match what it follows."),
            (StepRefusal::Linked, false, false) => tr("This change cannot be redone now: the project has changed since, and a linked shape would no longer match it. Make the change again instead."),
        };
        self.say(crate::app::Level::Warning, msg.into());
    }

    /// After an undo or redo: the tool library and the machine list stay the masters of the project's cutters and machine
    /// (narrow syncs, no undo step), then the usual reactions to an edit.
    pub(super) fn after_history(&mut self, c: &Changed) {
        if !self.libs.keep_project_tools {
            let tools = self.libs.tool_libs.current().tools.clone();
            self.doc.sync_tools(tools, false);
        }
        if !self.libs.keep_project_machine {
            let cur = self.libs.machines.def.clone();
            let id = self
                .doc
                .data()
                .machine
                .as_ref()
                .map(|m| m.id.clone())
                .unwrap_or(cur);
            let m = self.libs.machines.resolve(&id).clone();
            self.doc.sync_machine(&m, None, false);
        }
        self.after_edit(c);
    }

    pub fn delete_selection(&mut self) {
        if self.doc.selection().is_empty() || self.delete_refused() {
            return;
        }
        // a shape picked together with its Part goes, or stays, with it
        let d = self.doc.data();
        let own = d.parts.iter().flat_map(|p| p.loops.iter().map(|l| l.id));
        let own: std::collections::HashSet<ObjectId> = own.collect();
        self.doc.sel_mut().retain(|id| !own.contains(id));
        // locked shapes and groups stay: say so, and delete the rest of the selection
        let (d, sel) = (self.doc.data(), self.doc.selection());
        let (kept, count) = patiocnc_core::locks::kept_from_delete(d, sel);
        if !kept.is_empty() {
            self.doc.sel_mut().retain(|id| !kept.contains(id));
            self.say(
                Level::Info,
                patiocnc_core::i18n::tr_n(
                    count as u64,
                    "{n} shape on a locked layer was not deleted.",
                    "{n} shapes on a locked layer were not deleted.",
                ),
            );
            if self.doc.selection().is_empty() {
                self.doc.set_selection(kept);
                return;
            }
        }
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::delete_selection(&mut self.doc, &sel);
        self.command(r);
        self.doc.sel_mut().clear();
        // the tools that work on the selection have nothing left to work on
        self.close_tool_windows();
    }

    /// Ends the open tool.
    pub fn close_tool_windows(&mut self) {
        self.tools.close_selection();
    }

    /// Shows `msg` in the banner at the given level.
    /// Tells the person when a tool library or machine sync dropped undo or redo steps whose replay would have overwritten it
    /// (decision M16), naming the newest one.
    pub fn report_dropped_steps(&mut self) {
        let dropped = self.doc.take_dropped_steps();
        // newest first (`SyncReport::invalidated_steps`): name the one the person most likely remembers
        let Some(newest) = dropped.first() else {
            return;
        };
        let n = dropped.len() as u64;
        let msg = patiocnc_core::i18n::tr_nf(
            n,
            "The tool library or machine changed: undo step \"{step}\" was dropped",
            "The tool library or machine changed: {n} undo steps were dropped, including \"{step}\"",
            &[("n", &n), ("step", newest)],
        );
        self.say(Level::Info, msg);
    }

    /// Tells the person when the core refused a change this frame (it would have left the project inconsistent), from
    /// whichever window or tool asked for it. Nothing changed.
    ///
    /// Also what the shapes that follow an edit had to say about a step of this frame (a text that follows its shape no
    /// longer, a font that is missing): once per step, and for a drag when it ends.
    pub fn report_refusal(&mut self) {
        self.record_gestures();
        if let Some(note) = self.doc.take_follow_note() {
            self.say(Level::Warning, note);
        }
        self.say_radius_held();
        if let Some(e) = self.doc.take_refusal() {
            let msg = tr_f(
                "That change was not made: it would have left {why} in the project",
                &[("why", &e)],
            );
            self.say(Level::Error, msg);
        }
        if let Some(failure) = self.doc.take_gesture_failure() {
            let code = match &failure {
                GestureFailure::RolledBack { .. } => "GestureRolledBack",
                GestureFailure::Kept { .. } => "GestureKept",
                GestureFailure::Stranded { .. } => "GestureStranded",
            };
            crate::usage::edit(
                patiocnc_core::usage::EditOutcome::Refused(patiocnc_core::usage::Code::new(code)),
                false,
            );
            let msg = match &failure {
                GestureFailure::RolledBack { error } => tr_f(
                    "That change was taken back: it would have left {why} in the project",
                    &[("why", error)],
                ),
                GestureFailure::Kept { error } => tr_f(
                    "That change could not be cancelled ({why}): it was kept as one undo step",
                    &[("why", error)],
                ),
                GestureFailure::Stranded { error } => tr_f(
                    "That change could neither be kept as an undo step nor taken back ({why}). It stays in the project, and the undo history was cleared.",
                    &[("why", error)],
                ),
            };
            self.say(Level::Error, msg);
            self.after_edit(&Changed {
                drawing: true,
                rest: true,
            });
        }
    }

    pub fn say(&mut self, level: Level, msg: String) {
        self.ui.say(level, msg);
    }

    fn banner_level_with(&self, msg: &str) -> Option<Level> {
        self.ui
            .banner_level
            .as_ref()
            .filter(|(_, m)| m == msg)
            .map(|(l, _)| *l)
    }

    /// The level of the message now in the banner.
    #[cfg(test)]
    pub fn banner_level_now(&self) -> Level {
        self.ui.banner_level_now()
    }

    /// The Text window with whatever it was doing: a text being edited goes back as it was.
    pub fn close_text_window(&mut self) {
        self.tools.close_text();
    }

    pub fn tool_window_open(&self, w: ToolWin) -> bool {
        self.tools.is_open(w)
    }

    /// The button of a tool: ends it when it is on screen, opens it (and closes the others) or brings its panel back when it is not.
    pub fn toggle_tool_window(&mut self, w: ToolWin) {
        if crate::toolhost::panel::ends(self, w) {
            self.close_tool_windows();
        } else {
            self.open_tool_window(w);
        }
    }

    /// Safety net for any way of opening a tool: when more than one is open, the one opened last stays.
    pub fn one_tool_window(&mut self) {
        let all = || {
            patiocnc_core::tools::REGISTRY
                .iter()
                .map(|t| ToolWin::Shape(t.descriptor().id))
                .chain(super::tool_windows::OWN_TOOLS.iter().map(|w| w.id))
        };
        let open: Vec<ToolWin> = all().filter(|w| self.tool_window_open(*w)).collect();
        if open.len() > 1 {
            let newest = open
                .iter()
                .copied()
                .find(|w| !self.tools.seen.contains(w))
                .unwrap_or(open[open.len() - 1]);
            self.open_tool_window(newest);
        }
        self.tools.seen = all().filter(|w| self.tool_window_open(*w)).collect();
    }

    /// Opens a selection tool. Only one tool is active at a time, so every other tool closes, the Text tool too. A tool that is
    /// already a task in the inspector goes on as it is, and its panel comes back when it was put away.
    pub fn open_tool_window(&mut self, w: ToolWin) {
        let own = super::tool_windows::own_tool(w);
        if crate::toolhost::task(self).is_some_and(|t| t.id() == w) {
            self.tools.host.call();
            // none of the others, however it was opened
            for t in super::tool_windows::OWN_TOOLS {
                if t.id != w {
                    (t.close)(&mut self.tools);
                }
            }
            if let Some(t) = own {
                (t.again)(self);
            }
            return;
        }
        self.close_tool_windows();
        if self.canvas.mode == Mode::Text {
            self.canvas.mode = Mode::Select;
        }
        self.close_text_window();
        match w {
            ToolWin::Shape(id) => self.tools.host.open = Some(id),
            _ => {
                if let Some(t) = own {
                    (t.open)(self);
                }
            }
        }
    }

    /// Runs a tool that is not a registered shape tool and shows its message, if any. True when the drawing
    /// changed, so the tool can close; when nothing happened it stays open for new values. The registered tools
    /// refuse a locked or linked selection themselves (`patiocnc_core::tools`).
    pub fn run_tool(
        &mut self,
        tool: &'static str,
        f: impl FnOnce(&mut App) -> Option<String>,
    ) -> bool {
        self.tools.note = None;
        // the tool edits through `App::edit`, which bumps the edit version only when the project changed
        let ver = self.doc.edit_ver();
        let msg = f(self);
        let changed = self.doc.edit_ver() != ver;
        // a result that only matters while the tool is open stays with the tool; a note about what was done goes to the banner
        if let Some(m) = msg {
            if changed {
                self.say(Level::Info, m);
            } else {
                self.tools.note = Some((tool, m));
            }
        }
        changed
    }

    /// Grows (or shrinks) the selected closed shapes by `dist` mm. With `keep` the originals stay and the
    /// results are added; otherwise a result replaces its original. Returns a note when something was skipped. For tests and the
    /// action fuzz: the Offset tool applies through the tool host (`toolhost`), with the same plan and commit.
    #[cfg(test)]
    pub fn offset_selection(&mut self, dist: f64, keep: bool) -> Option<String> {
        if self.doc.selection().is_empty() || dist.abs() < 1e-9 {
            return None;
        }
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::modify::offset(&mut self.doc, &sel, dist, keep);
        let skips = self.command(r)?;
        patiocnc_core::tools::offset::note(skips, dist).map(|n| n.text)
    }

    /// True when the selection cannot be moved or turned as a whole; the message bar then says why.
    pub fn move_refused(&mut self) -> bool {
        let why = patiocnc_core::why::movable(self.doc.data(), self.doc.selection());
        if let Some(why) = why {
            self.blocked(tr(why));
        }
        why.is_some()
    }

    /// True when something selected is locked (`patiocnc_core::locks`).
    pub fn sel_locked(&self) -> bool {
        self.doc.sel_locked()
    }

    /// The Array tool loads the selection's array (if it is one) from the shapes.
    pub fn array_load(&mut self) {
        self.tools
            .array
            .load_from(self.doc.data(), self.doc.selection());
    }

    /// True when this shape, loose or in a group, is locked.
    pub fn loop_locked(&self, id: ObjectId) -> bool {
        self.doc.loop_locked(id)
    }

    /// Mirrors the selection about its own centre, left to right or top to bottom (Modify menu).
    pub fn mirror_selection(&mut self, left_right: bool) {
        if self.doc.selection().is_empty() || self.move_refused() {
            return;
        }
        self.canvas.rotate_mode = false;
        let sel = self.doc.selection().clone();
        let curve = self.edited_curve().filter(|(id, _)| sel.contains(id));
        let b = patiocnc_core::parts::selection_bbox(self.doc.data(), &sel).unwrap_or_default();
        let r = patiocnc_core::commands::modify::mirror(&mut self.doc, &sel, left_right);
        self.command(r);
        self.follow_nodes(curve, |[x, y]| match left_right {
            true => [b[0] + b[2] - x, y],
            false => [x, b[1] + b[3] - y],
        });
    }

    /// Mirror-copy: a mirrored copy of the selection beside it (left to right) or above it (top to bottom), at the Array tool's last
    /// spacing; the copy becomes the selection (Modify menu, right-click menu, palette).
    pub fn mirror_copy_selection(&mut self, left_right: bool) {
        let sel = self.doc.selection().clone();
        if patiocnc_core::why::mirror_copy(self.doc.data(), &sel).is_some() {
            return;
        }
        self.canvas.rotate_mode = false;
        let gap = if left_right {
            self.tools.array.gap_x
        } else {
            self.tools.array.gap_y
        };
        let r = patiocnc_core::commands::modify::mirror_copy(&mut self.doc, &sel, left_right, gap);
        self.command(r);
    }

    /// Turns the selection by `deg` degrees (counter-clockwise is positive) about the centre of its box (Modify menu).
    pub fn rotate_selection_by(&mut self, deg: f64) {
        if self.doc.selection().is_empty() || self.move_refused() {
            return;
        }
        let d = self.doc.data();
        let Some(b) = patiocnc_core::parts::selection_bbox(d, self.doc.selection()) else {
            return;
        };
        self.canvas.rotate_mode = false;
        self.canvas.rot_pivot = None;
        let sel = self.doc.selection().clone();
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let r = patiocnc_core::commands::modify::rotate(&mut self.doc, &sel, c, deg);
        self.command(r);
    }

    /// Shows the rotate handles and the angle field for the selection, like a double click on it (Modify menu).
    pub fn start_rotate(&mut self) {
        if self.doc.selection().is_empty() || self.move_refused() {
            return;
        }
        self.canvas.mode = Mode::Select;
        self.canvas.rot_sel = self.doc.selection().clone();
        self.canvas.rot_pivot = None;
        self.canvas.rotate_mode = true;
    }

    pub fn nudge(&mut self, dx: f64, dy: f64) {
        if self.doc.selection().is_empty() || self.move_refused() {
            return;
        }
        self.canvas.rotate_mode = false;
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::translate_selection(&mut self.doc, &sel, dx, dy);
        self.command(r);
    }

    /// The layer a new shape goes on (none = the first layer).
    pub fn new_shape_layer(&self) -> Option<patiocnc_core::ids::LayerId> {
        self.doc.new_shape_layer()
    }
    pub fn stamp_layer(&self, ls: &mut [patiocnc_core::model::LoopData]) {
        self.doc.stamp_layer(ls);
    }
    /// A shape on a hidden layer: not drawn, not picked, not in a selection box.
    pub fn loop_hidden(&self, id: ObjectId) -> bool {
        self.doc.loop_hidden(id)
    }

    pub fn add_loop(&mut self, mut l: patiocnc_core::model::LoopData) {
        l.lay = self.new_shape_layer();
        let r = patiocnc_core::commands::modify::add_shape(&mut self.doc, l);
        self.command(r);
        // drawing a shape hands control back to the select tool
        self.canvas.mode = Mode::Select;
        self.canvas.poly.clear();
    }

    /// Adds a native curve shape drawn on the canvas (the Path tool) as one undo step, on the layer new shapes go on and
    /// selected, and hands control back to Select. A refused edit (past the points a file can be opened with) is said.
    pub fn add_contour(&mut self, c: patiocnc_core::curve::Contour) {
        let r = patiocnc_core::commands::curves::add_contour(&mut self.doc, c);
        self.added_curve(r);
    }

    /// Adds what a drawing tool drew, the shape its preview is, as [`App::add_contour`] adds a path: one undo step, selected,
    /// back to Select. One that is too small or too large is said, and the tool stays; false then.
    pub fn add_drawn(&mut self, drawing: &patiocnc_core::shapes::Drawing) -> bool {
        let mode = self.canvas.mode;
        let r = patiocnc_core::commands::curves::add_drawn(&mut self.doc, drawing);
        let added = r.is_ok();
        self.added_curve(r);
        self.canvas.poly.clear();
        if !added {
            self.canvas.mode = mode;
        }
        added
    }

    fn added_curve(
        &mut self,
        r: Result<
            patiocnc_core::commands::Outcome<ObjectId>,
            patiocnc_core::commands::curves::CurveCommandError,
        >,
    ) {
        use patiocnc_core::commands::curves::CurveCommandError;
        match r {
            Ok(o) => {
                self.command(Ok(o));
            }
            Err(CurveCommandError::Edit(e)) => {
                let msg = tr_f("The shape was not added: {e}", &[("e", &e)]);
                self.command::<ObjectId>(Err(e));
                self.say(Level::Error, msg);
            }
            Err(e) => self.say(
                Level::Error,
                tr_f("The shape was not added: {e}", &[("e", &e)]),
            ),
        }
        self.canvas.mode = Mode::Select;
        self.canvas.pen.clear();
    }

    /// The object snap point near `p`, if object snap is on and one is close. Hidden shapes and the shapes being moved or edited
    /// (`snap.skip`) are left out; the shapes of visible placed Parts (`snap.extra`) count like any other.
    pub fn object_snap(&self, p: [f64; 2]) -> Option<crate::osnap::Hit> {
        self.object_snaps(&[p]).pop().flatten()
    }

    /// [`App::object_snap`] for each of several points near each other (the key points of a moved box): the shapes that can
    /// have a snap point near any of them are looked up once.
    pub fn object_snaps(&self, ps: &[[f64; 2]]) -> Vec<Option<crate::osnap::Hit>> {
        let snap = &self.canvas.snap;
        if !snap.osnap_on {
            return vec![None; ps.len()];
        }
        let around = ps
            .iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            });
        let near = self.snap_shapes(around);
        let sheets = self.sheet_rects();
        ps.iter()
            .map(|&p| crate::osnap::find_in(near.iter().copied(), &sheets, p, snap.tol_mm))
            .collect()
    }

    /// The shapes that may be snapped to (see [`App::object_snap`]) and can have a snap point within reach of the box `around`.
    pub fn snap_shapes(&self, around: [f64; 4]) -> Vec<&patiocnc_core::model::LoopData> {
        let (d, snap) = (self.doc.data(), &self.canvas.snap);
        (d.loops.iter().enumerate())
            .filter(|(i, l)| !snap.skip.contains(i) && !d.shape_hidden(l))
            .map(|(_, l)| l)
            .chain(snap.extra.iter())
            .filter(|l| crate::osnap::reaches(l, around, snap.tol_mm))
            .collect()
    }

    /// `p` on the grid, which starts at the corner of the active sheet.
    pub fn grid_snap(&self, p: [f64; 2]) -> [f64; 2] {
        let step = self.canvas.snap.snap_mm;
        if !self.canvas.snap.snap_on || step <= 1e-6 {
            return p;
        }
        let sheet = self.sheet();
        let on = |v: f64, corner: f64| corner + ((v - corner) / step).round() * step;
        [on(p[0], sheet.x), on(p[1], sheet.y)]
    }
}

/// The grid size every project starts with: 1 mm, or 1/32 in in inch mode.
const GRID_MM: f64 = 1.0;
const GRID_IN_MM: f64 = 25.4 / 32.0;

impl App {
    /// A grid size nobody has changed follows the display units: 1 mm in millimetres, 1/32 in in inches. A size the user chose is kept.
    pub fn sync_grid_units(&mut self) {
        if self.ui.grid_units_in == Some(self.ui.disp_in) {
            return;
        }
        let was_in = self.ui.grid_units_in.unwrap_or(false);
        self.ui.grid_units_in = Some(self.ui.disp_in);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        if self.ui.disp_in && near(self.canvas.snap.snap_mm, GRID_MM) {
            self.canvas.snap.snap_mm = GRID_IN_MM;
        } else if !self.ui.disp_in && was_in && near(self.canvas.snap.snap_mm, GRID_IN_MM) {
            self.canvas.snap.snap_mm = GRID_MM;
        }
    }
}

#[cfg(test)]
mod grid_unit_tests {
    use super::*;

    #[test]
    fn the_default_grid_follows_the_display_units() {
        let mut a = App::new(None);
        a.ui.disp_in = false;
        a.ui.grid_units_in = None;
        a.canvas.snap.snap_mm = 1.0;
        a.sync_grid_units();
        assert_eq!(a.canvas.snap.snap_mm, 1.0);
        a.ui.disp_in = true;
        a.sync_grid_units();
        assert!((a.canvas.snap.snap_mm - 25.4 / 32.0).abs() < 1e-9);
        a.ui.disp_in = false;
        a.sync_grid_units();
        assert_eq!(a.canvas.snap.snap_mm, 1.0);
        // a size the user chose stays
        a.canvas.snap.snap_mm = 5.0;
        a.ui.disp_in = true;
        a.sync_grid_units();
        assert_eq!(a.canvas.snap.snap_mm, 5.0);
    }
}

#[cfg(test)]
mod duplicate_tests {
    use super::*;
    #[test]
    fn duplicate_stays_in_place_and_selects_only_the_copy() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
        });
        let orig = a.doc.data().loops[0].id;
        a.doc.set_selection([orig].into_iter().collect());
        a.duplicate_selection();
        let copy = a.doc.data().loops[1].id;
        assert_ne!(orig, copy);
        assert_eq!(a.doc.data().loops[0].pts, a.doc.data().loops[1].pts);
        assert_eq!(a.doc.selection(), &[copy].into_iter().collect());
        a.nudge(5.0, 0.0);
        assert_eq!(shapes::bbox(&a.doc.data().loops[0]).unwrap()[0], 10.0);
        assert_eq!(shapes::bbox(&a.doc.data().loops[1]).unwrap()[0], 15.0);
    }

    #[test]
    fn mirror_copy_places_the_copy_at_the_array_spacing_selects_it_and_undoes_in_one_step() {
        let ctx = eframe::egui::Context::default();
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
        });
        let orig = a.doc.data().loops[0].id;
        a.doc.set_selection([orig].into_iter().collect());
        a.tools.array.gap_x = 7.0;
        a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyX);
        assert_eq!(a.doc.data().loops.len(), 2);
        let copy = a.doc.data().loops[1].id;
        assert_eq!(a.doc.selection(), &[copy].into_iter().collect());
        assert_eq!(
            shapes::bbox(&a.doc.data().loops[1]).unwrap(),
            [37.0, 20.0, 57.0, 60.0]
        );
        a.run_action(&ctx, crate::app::actions::ActionId::Undo);
        assert_eq!(
            a.doc.data().loops.len(),
            1,
            "one undo step takes the copy away"
        );
        // a locked selection: the action is greyed out and makes nothing
        a.edit(None, |d| d.loops[0].lock = true);
        a.doc.set_selection([orig].into_iter().collect());
        assert!(
            (crate::app::actions::action(crate::app::actions::ActionId::MirrorCopyY).why)(&a)
                .is_some()
        );
        a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyY);
        assert_eq!(a.doc.data().loops.len(), 1);
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::*;
    use patiocnc_core::document::edit::{Change, ListEdit};

    #[test]
    fn a_refused_command_changes_nothing_and_the_frame_says_why() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)]
        });
        let before = a.doc.data().clone();
        let v = a.doc.edit_ver();
        // a shape on a layer that does not exist: the core refuses the batch
        let mut l = before.loops[0].clone();
        l.lay = Some(patiocnc_core::ids::LayerId::from_wire(99));
        let r = a.doc.apply(
            None,
            vec![Change::Shape(ListEdit::Replace { id: l.id, value: l })],
        );
        assert!(r.is_err());
        // as a command result: no panic, no value
        let o = a.command(r.map(|changed| patiocnc_core::commands::Outcome {
            value: (),
            changed,
            revision: 0,
        }));
        assert!(o.is_none());
        assert_eq!(a.doc.data(), &before);
        assert_eq!(a.doc.edit_ver(), v);
        a.report_refusal();
        assert_eq!(a.ui.banner_level_now(), Level::Error);
        assert!(a
            .ui
            .error
            .as_deref()
            .is_some_and(|m| m.contains("shape layer")));
        // reported once
        a.ui.error = None;
        a.report_refusal();
        assert!(a.ui.error.is_none());
    }

    #[test]
    fn a_tool_sync_that_drops_an_undo_step_says_so() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect([10.0, 20.0], [30.0, 60.0], 0.0, None)];
            patiocnc_core::ids::normalize(d);
            let sel = [d.loops[0].id].into_iter().collect();
            shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Outside);
        });
        a.edit(Some("Depth"), |d| d.ops[0].p.depth = 6.0);
        let used = a.doc.data().ops[0].p.tool.clone();
        let fewer: Vec<_> = a
            .doc
            .data()
            .tools
            .iter()
            .filter(|t| t.id != used)
            .cloned()
            .collect();
        a.doc.sync_tools(fewer, false);
        a.report_dropped_steps();
        assert!(
            a.ui.error.as_deref().is_some_and(|m| m.contains("Depth")),
            "{:?}",
            a.ui.error
        );
    }
}
