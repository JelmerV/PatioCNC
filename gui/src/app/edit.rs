//! Editing the drawing: history steps, delete, duplicate, offset, combine, nudge, snapping.
use super::*;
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

    /// One undo step: runs `f` on the project through [`Document::edit`] and, when it changed something, the reactions to an
    /// edit ([`App::after_edit`]). `label` names the step in the History window (`None`: named from the change itself).
    pub fn edit<R>(&mut self, label: Option<&str>, f: impl FnOnce(&mut ProjectData) -> R) -> R {
        let (r, c) = self.doc.edit(label, f);
        if c.any() {
            self.after_edit(&c);
        }
        r
    }

    /// One frame of a continuous edit (a drag, a slider, typing a value): every frame joins one undo step, closed by
    /// `doc.end_continuous()` when the pointer is released and no field has the keyboard.
    pub fn edit_continuous<R>(
        &mut self,
        label: Option<&str>,
        f: impl FnOnce(&mut ProjectData) -> R,
    ) -> R {
        let (r, c) = self.doc.edit_continuous(label, f);
        if c.any() {
            self.after_edit(&c);
        }
        r
    }

    /// The reactions to an edit made straight on `self.doc` by a function that has only the document (Align, Trim).
    pub fn after_doc_edit(&mut self) {
        self.after_edit(&Changed {
            drawing: true,
            rest: true,
        });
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
    fn clear_fixed_notes(&mut self) {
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
            .filter(|(until, _)| match *until {
                NoteUntil::Fits(g) => {
                    match shapes::bbox_many(d.loops.iter().filter(|l| l.grp == Some(g))) {
                        Some(b) => {
                            (b[2] - b[0]) <= d.stock.w + 1e-6 && (b[3] - b[1]) <= d.stock.h + 1e-6
                        }
                        None => true,
                    }
                }
                NoteUntil::Closed(g) => !d
                    .loops
                    .iter()
                    .any(|l| l.grp == Some(g) && patiocnc_core::cleanup::is_open_path(l)),
                NoteUntil::NotText(g) => !d.groups.iter().any(|x| x.id == g && x.text.is_some()),
            })
            .map(|(_, s)| s.clone())
            .collect();
        if done.is_empty() {
            return;
        }
        self.ui.notes.retain(|(_, s)| !done.contains(s));
        if let Some(mut e) = self.ui.error.take() {
            let level = self.banner_level_with(&e);
            for s in &done {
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
        let placed: std::collections::HashSet<_> = d
            .instances
            .iter()
            .filter(|i| !i.skip)
            .map(|i| i.part)
            .collect();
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
        // a placed text is selected as a whole, but its letters may be more or fewer after the step: follow the text, not the shape ids
        let before = self.doc.data();
        let is_text =
            |d: &ProjectData, g: i64| d.groups.iter().any(|x| x.id == g && x.text.is_some());
        let mut texts: Vec<i64> = Vec::new();
        let mut ugs: Vec<i64> = Vec::new();
        let mut group_selected: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for l in &before.loops {
            if !self.doc.selection().contains(&l.id.get()) {
                continue;
            }
            let in_text = l.grp.is_some_and(|g| is_text(before, g));
            if in_text {
                if let Some(g) = l.grp {
                    texts.push(g);
                }
            }
            if let Some(g) = l.ug {
                ugs.push(g);
            }
            if in_text || l.ug.is_some() {
                group_selected.insert(l.id.get());
            }
        }
        texts.sort_unstable();
        texts.dedup();
        ugs.sort_unstable();
        ugs.dedup();
        let stepped = if undo {
            self.doc.undo(s)
        } else {
            self.doc.redo(s)
        };
        let Some(c) = stepped else {
            if self.doc.step_refused(s, undo) {
                let msg = if undo {
                    tr("This drawing change cannot be undone on its own: later changes to the operations depend on it. Use Undo in the Edit menu.")
                } else {
                    tr("This drawing change cannot be redone on its own: the operations have changed since. Use Redo in the Edit menu.")
                };
                self.say(crate::app::Level::Warning, msg.into());
            }
            return;
        };
        self.doc.sel_mut().retain(|id| !group_selected.contains(id));
        self.after_history(&c);
        let d = self.doc.data();
        let add: Vec<u64> = d
            .loops
            .iter()
            .filter(|l| {
                l.grp.is_some_and(|g| texts.contains(&g)) || l.ug.is_some_and(|g| ugs.contains(&g))
            })
            .map(|l| l.id.get())
            .collect();
        self.doc.sel_mut().extend(add);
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
        if self.doc.selection().is_empty() {
            return;
        }
        // shapes on a locked layer stay: say so, and delete the rest of the selection
        let d = self.doc.data();
        let kept: Vec<u64> = d
            .loops
            .iter()
            .filter(|l| self.doc.selection().contains(&l.id.get()) && d.shape_locked(l))
            .map(|l| l.id.get())
            .collect();
        if !kept.is_empty() {
            self.doc.sel_mut().retain(|id| !kept.contains(id));
            self.say(
                Level::Info,
                patiocnc_core::i18n::tr_n(
                    kept.len() as u64,
                    "{n} shape on a locked layer was not deleted.",
                    "{n} shapes on a locked layer were not deleted.",
                ),
            );
            if self.doc.selection().is_empty() {
                self.doc.set_selection(kept.into_iter().collect());
                return;
            }
        }
        let sel = self.doc.selection().clone();
        self.edit(None, |d| {
            shapes::delete_shapes(d, &sel);
            patiocnc_core::parts::delete_instances(d, &sel);
        });
        self.doc.sel_mut().clear();
        // the tools that work on the selection have nothing left to work on
        self.close_tool_windows();
    }

    /// Closes the windows of the tools that work on the selection.
    pub fn close_tool_windows(&mut self) {
        self.tools.close_selection();
    }

    /// Shows `msg` in the banner at the given level.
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

    /// The button of a tool: closes its window when it is open, opens it (and closes the others) when it is not.
    pub fn toggle_tool_window(&mut self, w: ToolWin) {
        if self.tool_window_open(w) {
            self.close_tool_windows();
        } else {
            self.open_tool_window(w);
        }
    }

    /// Safety net for any way of opening a tool window: when more than one is open, the one opened last stays.
    pub fn one_tool_window(&mut self) {
        const ALL: [ToolWin; 12] = [
            ToolWin::Align,
            ToolWin::Offset,
            ToolWin::TileFill,
            ToolWin::Array,
            ToolWin::Nest,
            ToolWin::Corners,
            ToolWin::Combine,
            ToolWin::Clean,
            ToolWin::Fingers,
            ToolWin::Box,
            ToolWin::Surface,
            ToolWin::Relief,
        ];
        let open: Vec<ToolWin> = ALL
            .into_iter()
            .filter(|w| self.tool_window_open(*w))
            .collect();
        if open.len() > 1 {
            let newest = open
                .iter()
                .copied()
                .find(|w| !self.tools.seen.contains(w))
                .unwrap_or(open[open.len() - 1]);
            self.open_tool_window(newest);
        }
        self.tools.seen = ALL
            .into_iter()
            .filter(|w| self.tool_window_open(*w))
            .collect();
    }

    /// Opens the window of a selection tool. Only one tool is active at a time, so every other tool window closes, the Text tool too.
    pub fn open_tool_window(&mut self, w: ToolWin) {
        self.close_tool_windows();
        if self.canvas.mode == Mode::Text {
            self.canvas.mode = Mode::Select;
        }
        self.close_text_window();
        match w {
            ToolWin::Align => self.tools.align.open = true,
            ToolWin::Offset => self.tools.offset.open = true,
            ToolWin::TileFill => self.open_tile_fill(),
            ToolWin::Array => {
                self.array_load();
                self.tools.array.open = true;
            }
            ToolWin::Nest => self.tools.nest.open = true,
            ToolWin::Corners => self.tools.corners.open = true,
            ToolWin::Combine => self.tools.combine.open = true,
            ToolWin::Clean => {
                self.tools.clean.open = true;
                self.tools.clean.msg.clear();
            }
            ToolWin::Fingers => self.tools.fingers.open = true,
            ToolWin::Box => self.tools.boxgen.open = true,
            ToolWin::Surface => self.tools.surface.open = true,
            ToolWin::Relief => self.tools.reliefgen.open = true,
        }
    }

    /// Runs a tool that changes the selected shapes and shows its message, if any. True when the drawing changed, so the
    /// tool's window can close; when nothing happened it stays open for new values.
    /// The tools that change or replace the selected shapes: they leave locked ones alone.
    pub fn changes_selection(tool: &str) -> bool {
        matches!(tool, "corners" | "combine" | "offset" | "fingers" | "nest")
    }

    /// Why tool `tool` leaves the selection alone: some of it is locked, or it holds the result of a linked feature that the
    /// tool would move without its sources or reshape (Nest only moves, so it takes a result together with its sources).
    pub fn tool_refused(&self, tool: &str) -> Option<&'static str> {
        if !Self::changes_selection(tool) {
            return None;
        }
        let (d, sel) = (self.doc.data(), self.doc.selection());
        patiocnc_core::why::linked(d, sel)
            .or_else(|| (tool != "nest").then(|| patiocnc_core::why::reshape_selection(d, sel)).flatten())
            .or_else(|| self.sel_locked().then_some(patiocnc_core::i18n::n_("Some of the selected shapes are locked (their layer or drawing): unlock them first.")))
    }

    pub fn run_tool(
        &mut self,
        tool: &'static str,
        f: impl FnOnce(&mut App) -> Option<String>,
    ) -> bool {
        self.tools.note = None;
        if let Some(why) = self.tool_refused(tool) {
            self.tools.note = Some((tool, tr(why).into()));
            return false;
        }
        // the tool edits through `App::edit`, which bumps the edit version only when the project changed
        let ver = self.doc.edit_ver();
        let msg = f(self);
        let changed = self.doc.edit_ver() != ver;
        // a result that only matters while the window is open stays in the window; a note about what was done goes to the banner
        if let Some(m) = msg {
            if changed {
                self.say(Level::Info, m);
            } else {
                self.tools.note = Some((tool, m));
            }
        }
        changed
    }

    pub fn duplicate_selection(&mut self) {
        if self.doc.selection().is_empty() {
            return;
        }
        let sel = self.doc.selection().clone();
        let fresh = self.edit(Some(tr("Duplicate")), |d| {
            let pos = patiocnc_core::ids::positions(d, &sel);
            let mut new = Vec::with_capacity(pos.len());
            let mut gc = shapes::GroupCopies::new(&d.loops);
            let mut text_copies: std::collections::HashMap<i64, Option<i64>> = Default::default();
            for i in pos {
                let orig = d.loops[i].id;
                let mut l = d.loops[i].clone();
                gc.apply(&mut l); // a copy of a group is a group of its own (and gets id = 0)
                                  // a copy of a placed text is a text of its own (listed in the panel, editable); a copy of an imported drawing's shape is loose
                l.grp = l.grp.and_then(|g| {
                    *text_copies
                        .entry(g)
                        .or_insert_with(|| shapes::copy_text_group(d, g))
                });
                new.push((orig, l));
            }
            // a duplicated instance is a new placement of the same Part, in the same place, as a duplicated shape is
            let mut fresh: std::collections::BTreeSet<u64> =
                patiocnc_core::parts::duplicate_instances(d, &sel, 0.0, 0.0)
                    .into_iter()
                    .collect();
            for (orig, mut l) in new {
                let to = patiocnc_core::ids::fresh(d);
                l.id = to;
                d.loops.push(l);
                shapes::tabs_copy(&mut d.ops, orig, to);
                fresh.insert(to.get());
            }
            fresh
        });
        self.doc.set_selection(fresh);
    }

    /// Grows (or shrinks) the selected closed shapes by `dist` mm. With `keep` the originals stay and the
    /// results are added; otherwise a result replaces its original. Returns a note when something was skipped.
    pub fn offset_selection(&mut self, dist: f64, keep: bool) -> Option<String> {
        if self.doc.selection().is_empty() || dist.abs() < 1e-9 {
            return None;
        }
        let sel = self.doc.selection().clone();
        let (skipped, vanished, new_sel) = self.edit(Some(tr("Offset")), |d| {
            let (mut skipped, mut vanished) = (0, 0);
            let mut added: Vec<patiocnc_core::model::LoopData> = vec![];
            let mut replaced: Vec<u64> = vec![];
            let mut removed: Vec<u64> = vec![];
            for pos in patiocnc_core::ids::positions(d, &sel) {
                let l = d.loops[pos].clone();
                let id = l.id;
                if !l.closed() {
                    skipped += 1;
                    continue;
                }
                let mut res = shapes::offset_loop(&l, dist);
                if res.is_empty() {
                    vanished += 1;
                    continue;
                }
                if keep {
                    added.extend(res);
                } else if res.len() == 1 {
                    let mut nl = res.swap_remove(0);
                    nl.id = id;
                    d.loops[pos] = nl;
                    replaced.push(id.get());
                } else {
                    removed.push(id.get());
                    added.extend(res);
                }
            }
            if !removed.is_empty() {
                let rem_set: std::collections::HashSet<u64> = removed.iter().copied().collect();
                d.loops.retain(|l| !rem_set.contains(&l.id.get()));
                shapes::tabs_drop(&mut d.ops, &removed);
            }
            let start = d.loops.len();
            d.loops.extend(added);
            patiocnc_core::ids::normalize(d);
            let fresh: Vec<u64> = d.loops[start..].iter().map(|l| l.id.get()).collect();
            (
                skipped,
                vanished,
                replaced
                    .iter()
                    .copied()
                    .chain(fresh)
                    .collect::<std::collections::BTreeSet<u64>>(),
            )
        });
        self.doc.set_selection(new_sel);
        let mut notes = vec![];
        if skipped > 0 {
            notes.push(patiocnc_core::i18n::tr_n(
                skipped as u64,
                "{n} open shape cannot be offset",
                "{n} open shapes cannot be offset",
            ));
        }
        if vanished > 0 {
            notes.push(patiocnc_core::i18n::tr_nf(
                vanished as u64,
                "{n} shape is too small to shrink by {d} mm",
                "{n} shapes are too small to shrink by {d} mm",
                &[("d", &dist.abs())],
            ));
        }
        if notes.is_empty() {
            None
        } else {
            Some(notes.join("; ") + ".")
        }
    }

    /// Replaces the selected closed shapes by their union, difference, intersection or exclusion.
    /// Returns a message when nothing could be done or something was left out.
    pub fn combine_selection(
        &mut self,
        op: shapes::BoolOp,
        keep: bool,
        swap: bool,
    ) -> Option<String> {
        let positions = patiocnc_core::ids::positions(self.doc.data(), self.doc.selection());
        let closed_pos: Vec<usize> = positions
            .into_iter()
            .filter(|&i| self.doc.data().loops[i].closed())
            .collect();
        let open = self.doc.selection().len().saturating_sub(closed_pos.len());
        if closed_pos.len() < 2 {
            return Some(tr("Select at least two closed shapes.").into());
        }
        let idx: Vec<u64> = closed_pos
            .iter()
            .map(|&i| self.doc.data().loops[i].id)
            .map(|id| id.get())
            .collect();
        let result = {
            let refs: Vec<&patiocnc_core::model::LoopData> = closed_pos
                .iter()
                .map(|&i| &self.doc.data().loops[i])
                .collect();
            shapes::combine(&refs, op, swap)
        };
        if result.is_empty() {
            return Some(tr("Nothing is left: the shapes do not overlap that way.").into());
        }
        let new_sel = self.edit(Some(tr("Combine shapes")), |d| {
            if !keep {
                let idx_set: std::collections::HashSet<u64> = idx.iter().copied().collect();
                d.loops.retain(|l| !idx_set.contains(&l.id.get()));
                shapes::tabs_drop(&mut d.ops, &idx);
            }
            let start = d.loops.len();
            d.loops.extend(result);
            patiocnc_core::ids::normalize(d);
            d.loops[start..].iter().map(|l| l.id.get()).collect()
        });
        self.doc.set_selection(new_sel);
        if open > 0 {
            Some(patiocnc_core::i18n::tr_n(
                open as u64,
                "{n} open shape was left out.",
                "{n} open shapes were left out.",
            ))
        } else {
            None
        }
    }

    /// True when a selected shape belongs to a locked imported drawing or is on a locked layer.
    pub fn sel_locked(&self) -> bool {
        self.doc.sel_locked()
    }

    /// The Array tool loads the selection's array (if it is one) from the shapes.
    pub fn array_load(&mut self) {
        self.tools
            .array
            .load_from(self.doc.data(), self.doc.selection());
    }

    /// True when this shape belongs to a locked imported drawing or is on a locked layer.
    pub fn loop_locked(&self, id: u64) -> bool {
        self.doc.loop_locked(id)
    }

    /// Mirrors the selection about its own centre, left to right or top to bottom (Modify menu).
    pub fn mirror_selection(&mut self, left_right: bool) {
        if self.doc.selection().is_empty() || self.sel_locked() {
            return;
        }
        self.canvas.rotate_mode = false;
        let label = if left_right {
            tr("Mirror left to right")
        } else {
            tr("Mirror top to bottom")
        };
        let sel = self.doc.selection().clone();
        self.edit(Some(label), |d| {
            let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
            shapes::mirror_selection(&mut d.loops, &mut d.ops, &sel, left_right, &tabs0);
            patiocnc_core::parts::mirror_instances(d, &sel, left_right);
        });
    }

    /// Mirror-copy: a mirrored copy of the selection beside it (left to right) or above it (top to bottom), at the Array tool's last
    /// spacing; the copy becomes the selection (Modify menu, right-click menu, palette).
    pub fn mirror_copy_selection(&mut self, left_right: bool) {
        let sel = self.doc.selection().clone();
        if patiocnc_core::why::editable(self.doc.data(), &sel).is_some() {
            return;
        }
        self.canvas.rotate_mode = false;
        let gap = if left_right {
            self.tools.array.gap_x
        } else {
            self.tools.array.gap_y
        };
        let label = if left_right {
            tr("Mirror-copy left to right")
        } else {
            tr("Mirror-copy top to bottom")
        };
        let fresh = self.edit(Some(label), |d| {
            let mut f = shapes::mirror_copy_selection(d, &sel, left_right, gap);
            f.extend(patiocnc_core::parts::mirror_copy_instances(
                d, &sel, left_right, gap,
            ));
            f
        });
        if !fresh.is_empty() {
            self.doc.set_selection(fresh.into_iter().collect());
        }
    }

    /// Turns the selection by `deg` degrees (counter-clockwise is positive) about the centre of its box (Modify menu).
    pub fn rotate_selection_by(&mut self, deg: f64) {
        if self.doc.selection().is_empty() || self.sel_locked() {
            return;
        }
        let d = self.doc.data();
        let Some(b) = patiocnc_core::parts::selection_bbox(d, self.doc.selection()) else {
            return;
        };
        self.canvas.rotate_mode = false;
        self.canvas.rot_pivot = None;
        let label = patiocnc_core::i18n::tr_f("Rotate {deg}°", &[("deg", &deg)]);
        let sel = self.doc.selection().clone();
        self.edit(Some(&label), |d| {
            let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
            let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            shapes::rotate_selection(&mut d.loops, &mut d.ops, &sel, c, deg, &tabs0);
            patiocnc_core::parts::rotate_instances(d, &sel, c, deg);
        });
    }

    /// Shows the rotate handles and the angle field for the selection, like a double click on it (Modify menu).
    pub fn start_rotate(&mut self) {
        if self.doc.selection().is_empty() || self.sel_locked() {
            return;
        }
        self.canvas.mode = Mode::Select;
        self.canvas.rot_sel = self.doc.selection().clone();
        self.canvas.rot_pivot = None;
        self.canvas.rotate_mode = true;
    }

    pub fn nudge(&mut self, dx: f64, dy: f64) {
        if self.doc.selection().is_empty() || self.sel_locked() {
            return;
        }
        self.canvas.rotate_mode = false;
        let sel = self.doc.selection().clone();
        self.edit(None, |d| {
            patiocnc_core::parts::translate_selection(d, &sel, dx, dy)
        });
    }

    /// The layer a new shape goes on (none = the first layer).
    pub fn new_shape_layer(&self) -> Option<patiocnc_core::ids::LayerId> {
        self.doc.new_shape_layer()
    }
    pub fn stamp_layer(&self, ls: &mut [patiocnc_core::model::LoopData]) {
        self.doc.stamp_layer(ls);
    }
    /// A shape on a hidden layer: not drawn, not picked, not in a selection box.
    pub fn loop_hidden(&self, id: u64) -> bool {
        self.doc.loop_hidden(id)
    }
    /// The shape under a point of the drawing, hidden layers left out.
    /// The shape under `p`: in Operations (without Arrange) a placed Part gives its feature, elsewhere the whole instance.
    pub fn pick_shape(&self, p: [f64; 2], tol: f64) -> Option<u64> {
        if let Some((_, repeats)) =
            crate::tile_fill::tile_scene(&self.tools.tile_fill, self.doc.data())
        {
            if let Some(index) = shapes::pick_where(&repeats, p, tol, |_| true) {
                return Some(repeats[index].id.get());
            }
        }
        if self.ui.canvas_policy().features {
            self.doc.pick_feature(p, tol)
        } else {
            self.doc.pick_shape(p, tol)
        }
    }

    pub fn add_loop(&mut self, mut l: patiocnc_core::model::LoopData) {
        l.lay = self.new_shape_layer();
        let id = self.edit(None, |d| {
            l.id = patiocnc_core::ids::fresh(d);
            let id = l.id;
            d.loops.push(l);
            id
        });
        // drawing a shape hands control back to the select tool
        self.canvas.mode = Mode::Select;
        self.canvas.poly.clear();
        self.doc.set_selection([id.get()].into_iter().collect());
    }

    /// The object snap point near `p`, if object snap is on and one is close. Hidden shapes and the shapes being moved or edited
    /// (`snap.skip`) are left out; the shapes of visible placed Parts (`snap.extra`) count like any other.
    pub fn object_snap(&self, p: [f64; 2]) -> Option<crate::osnap::Hit> {
        if !self.canvas.snap.osnap_on {
            return None;
        }
        let d = self.doc.data();
        let st = &d.stock;
        let own = d
            .loops
            .iter()
            .enumerate()
            .filter(|(i, l)| !self.canvas.snap.skip.contains(i) && !d.shape_hidden(l))
            .map(|(_, l)| l);
        crate::osnap::find_in(
            own.chain(self.canvas.snap.extra.iter()),
            (st.w, st.h),
            p,
            self.canvas.snap.tol_mm,
        )
    }

    /// The shapes of the visible placed Parts in the drawing's coordinates, leaving out the instances in `skip` (being moved).
    pub fn instance_snap_shapes(
        &self,
        skip: &std::collections::BTreeSet<u64>,
    ) -> Vec<patiocnc_core::model::LoopData> {
        let d = self.doc.data();
        d.instances
            .iter()
            .filter(|i| !i.hide && !skip.contains(&i.id.get()))
            .filter_map(|i| patiocnc_core::parts::part_of(d, i).map(|p| (i, p)))
            .flat_map(|(i, p)| {
                p.loops
                    .iter()
                    .filter(|l| !l.hide)
                    .map(move |l| patiocnc_core::parts::shape_world(i, l))
            })
            .collect()
    }

    pub fn grid_snap(&self, p: [f64; 2]) -> [f64; 2] {
        if self.canvas.snap.snap_on && self.canvas.snap.snap_mm > 1e-6 {
            [
                (p[0] / self.canvas.snap.snap_mm).round() * self.canvas.snap.snap_mm,
                (p[1] / self.canvas.snap.snap_mm).round() * self.canvas.snap.snap_mm,
            ]
        } else {
            p
        }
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
        a.doc.set_selection([orig.get()].into_iter().collect());
        a.duplicate_selection();
        let copy = a.doc.data().loops[1].id;
        assert_ne!(orig, copy);
        assert_eq!(a.doc.data().loops[0].pts, a.doc.data().loops[1].pts);
        assert_eq!(a.doc.selection(), &[copy.get()].into_iter().collect());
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
        a.doc.set_selection([orig.get()].into_iter().collect());
        a.tools.array.gap_x = 7.0;
        a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyX);
        assert_eq!(a.doc.data().loops.len(), 2);
        let copy = a.doc.data().loops[1].id;
        assert_eq!(a.doc.selection(), &[copy.get()].into_iter().collect());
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
        a.doc.set_selection([orig.get()].into_iter().collect());
        assert!(
            (crate::app::actions::action(crate::app::actions::ActionId::MirrorCopyY).why)(&a)
                .is_some()
        );
        a.run_action(&ctx, crate::app::actions::ActionId::MirrorCopyY);
        assert_eq!(a.doc.data().loops.len(), 1);
    }
}
