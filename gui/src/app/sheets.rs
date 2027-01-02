//! The sheets as the window works on them: which one is active, and the commands on them with what they say.
use super::{App, Drag, Level, Mode};
use crate::canvas::sheets::Waiting;
use crate::canvas::tools::{CanvasEvent, ToolFrame};
use eframe::egui;
use patiocnc_core::commands::panel::Note;
use patiocnc_core::commands::{sheets as commands, Outcome};
use patiocnc_core::document::edit::EditError;
use patiocnc_core::history::journal::Budget;
use patiocnc_core::i18n::{tr, tr_n, tr_nf};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;
use patiocnc_core::sheets::{self, Effects, SheetView};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What [`App::follow_selection`] looked at last.
pub struct Followed {
    sel: Selection,
    ver: u64,
    /// The sheets it lay on.
    on: BTreeSet<ObjectId>,
}

impl App {
    /// The active sheet.
    pub fn sheet(&self) -> SheetView<'_> {
        sheets::or_first(self.doc.data(), self.canvas.sheet)
    }

    /// The boxes of all sheets in the drawing, mm.
    pub fn sheet_rects(&self) -> Vec<[f64; 4]> {
        let all = sheets::all(self.doc.data());
        all.iter().map(|s| s.rect()).collect()
    }

    pub fn set_active_sheet(&mut self, id: ObjectId) {
        if self.active_sheet() != id {
            self.canvas.sheet = id;
            self.ctx.request_repaint();
        }
    }

    /// A click on the sheet itself, in the list or on its label. In Design the inspector then shows it.
    pub fn pick_sheet(&mut self, id: ObjectId) {
        self.set_active_sheet(id);
        if self.ui.step == super::Step::Design {
            self.doc.sel_mut().clear();
        }
    }

    /// Makes the sheet that was selected on the active one, when another thing is selected or it went to another sheet since the last look.
    /// A sheet picked after that stays active, whatever is changed about it. Not while something is dragged: what is typed and shown would
    /// count from another corner on the way.
    pub fn follow_selection(&mut self) {
        if self.canvas.dragging() {
            return;
        }
        let (sel, ver) = (self.doc.selection(), self.doc.edit_ver());
        let last = self.canvas.sheet_for.as_ref().filter(|s| s.sel == *sel);
        if last.is_some_and(|s| s.ver == ver) {
            return;
        }
        let to = sheets::of_selection(self.doc.data(), sel, self.active_sheet());
        let on = sheets::holding(self.doc.data(), sel).into_iter().collect();
        let to = to.filter(|_| last.is_none_or(|s| s.on != on));
        let sel = sel.clone();
        self.canvas.sheet_for = Some(Followed { sel, ver, on });
        if let Some(id) = to {
            self.set_active_sheet(id);
        }
    }

    /// Makes the sheet that `id` is cut from the active one, after a click on it at `at`: of a group with parts on several sheets the
    /// one that was clicked.
    pub(crate) fn go_to_sheet_of(&mut self, id: ObjectId, at: [f64; 2]) {
        let one = Selection::from([id]);
        let under = sheets::under_point(self.doc.data(), at);
        if let Some(on) = under.filter(|on| sheets::holding(self.doc.data(), &one).contains(on)) {
            self.set_active_sheet(on);
        } else if let Some(on) = sheets::of_selection(self.doc.data(), &one, self.active_sheet()) {
            self.set_active_sheet(on);
        }
    }

    /// A shape that is started on a sheet is of that sheet: it becomes the active one.
    pub(crate) fn draw_on_sheet(&mut self, f: &ToolFrame, events: &[CanvasEvent]) {
        let draws = !matches!(
            self.canvas.mode,
            Mode::Select | Mode::Node | Mode::Trim | Mode::Measure
        );
        if !draws || !self.canvas.poly.is_empty() || !self.canvas.pen.nodes.is_empty() {
            return;
        }
        let at = events.iter().find_map(|e| match e {
            CanvasEvent::DragStart => f.press.map(|s| s.w),
            CanvasEvent::Click { .. } => f.hover,
            _ => None,
        });
        let on = at.and_then(|p| sheets::under_point(self.doc.data(), p));
        if let Some(id) = on {
            self.set_active_sheet(id);
        }
    }

    /// The sheets other than the active one that what is dragged would be cut from if it were let go now.
    pub fn drop_sheets(&self) -> Vec<ObjectId> {
        let d = self.doc.data();
        let mut on = match self.canvas.drag {
            Drag::Move { .. } | Drag::Resize { .. } | Drag::Rotate { .. } => {
                sheets::holding(d, self.doc.selection())
            }
            Drag::Relief { .. } if sheets::several(d) => {
                sheets::under_the_relief(d).into_iter().collect()
            }
            _ => return vec![],
        };
        on.retain(|id| *id != self.active_sheet());
        on
    }

    /// What is not cut because it lies on none of several sheets.
    pub fn waiting_parts(&mut self) -> Arc<Waiting> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(
            memos
                .waiting_memo
                .get(doc.edit_ver(), || Arc::new(Waiting::of(doc.data()))),
        )
    }

    /// Whether *Add a sheet here* has something to do ([`sheets::room_here`]).
    pub(crate) fn sheet_fits_here(&mut self) -> bool {
        let (doc, memos) = (&self.doc, &mut self.memos);
        let edits_group = self.canvas.part_edit.is_some();
        !edits_group
            && *memos
                .sheet_here_memo
                .get(doc.edit_ver(), || sheets::room_here(doc.data()).is_some())
    }

    /// Why the sheets of the project cannot be changed now.
    pub(crate) fn sheets_why(&self) -> Option<String> {
        (self.canvas.part_edit.is_some()).then(|| tr("Finish editing the group first").into())
    }

    /// Why nothing can be done with one of several sheets.
    pub(crate) fn several_why(&self) -> Option<String> {
        (!sheets::several(self.doc.data())).then(|| tr("The project has one sheet").into())
    }

    /// Why the selection cannot go to another sheet.
    pub(crate) fn to_sheet_why(&self) -> Option<String> {
        let d = self.doc.data();
        self.several_why().or_else(|| {
            if self.doc.selection().is_empty() {
                return Some(tr("Select a shape first").into());
            }
            patiocnc_core::why::movable(d, self.doc.selection()).map(|w| tr(w).into())
        })
    }

    /// [`App::command`], with a message when the sheets refuse it.
    fn sheet_command<T>(&mut self, r: Result<Outcome<T>, EditError>) -> Option<T> {
        if let Err(e @ EditError::Sheets(_)) = &r {
            self.say(Level::Warning, e.to_string());
        }
        self.command(r)
    }

    pub fn add_sheet(&mut self) {
        let on = self.active_sheet();
        let r = commands::add(&mut self.doc, on);
        self.show_new_sheet(r);
    }

    /// A second sheet under what lies beside the first.
    pub fn add_sheet_here(&mut self) {
        let r = commands::add_here(&mut self.doc);
        self.show_new_sheet(r);
    }

    pub fn duplicate_sheet(&mut self) {
        let on = self.active_sheet();
        let r = commands::duplicate(&mut self.doc, on);
        self.show_new_sheet(r);
    }

    fn show_new_sheet(&mut self, r: Result<Outcome<commands::NewSheet>, EditError>) {
        let Some(made) = self.sheet_command(r) else {
            return;
        };
        if made.copies.is_empty() {
            self.doc.sel_mut().clear();
        }
        self.set_active_sheet(made.id);
        // all sheets come in view, the new one among them
        self.canvas.fit_pending = true;
        let mut say = vec![];
        say.extend(second_sheet_notes(self.doc.data(), &made.effects));
        if made.left_out > 0 {
            say.push(tr_n(made.left_out as u64, "{n} copy of a grid array is not on the new sheet, because the array also reaches beyond this one.", "{n} copies of a grid array are not on the new sheet, because the array also reaches beyond this one."));
        }
        if !made.inlays.is_empty() {
            say.push(tr_n(
                made.inlays.len() as u64,
                "{n} object of an inlay was not copied: its plug belongs to one pocket.",
                "{n} objects of an inlay were not copied: a plug belongs to one pocket.",
            ));
        }
        self.say_of_sheets(say);
    }

    /// After a command that may have made a sheet for a plug: the new one comes in view with the others, and what lies beside the sheets
    /// from now on is said. `before`: the project before it. `alone`: one undo takes back that command and no more.
    pub(crate) fn show_plug_sheet(
        &mut self,
        before: &patiocnc_core::model::ProjectData,
        alone: bool,
    ) {
        let d = self.doc.data();
        if d.sheets
            .iter()
            .all(|s| sheets::index_of(before, s.id).is_some())
        {
            return;
        }
        let say: Vec<String> = (sheets::second_sheet(before, d).iter())
            .flat_map(|e| second_sheet_notes(d, e))
            .collect();
        self.canvas.fit_pending = true;
        if alone {
            self.say_of_sheets(say);
        } else if !say.is_empty() {
            self.say(Level::Warning, say.join(" "));
            self.ui.true_at = Some(self.doc.edit_ver());
        }
    }

    /// Says what a change to the sheets did, with an Undo button.
    fn say_of_sheets(&mut self, say: Vec<String>) {
        if !say.is_empty() {
            self.say(Level::Warning, say.join(" "));
            self.ui.undo_offer = Some(self.doc.edit_ver());
        }
    }

    /// What [`App::say_of_board`] has to know of sheet `id` from before its new board.
    pub(crate) fn board_before(&self, id: ObjectId) -> BoardBefore {
        let s = sheets::or_first(self.doc.data(), id).stock;
        BoardBefore {
            sheet: id,
            size: [s.w, s.h],
            ver: self.doc.edit_ver(),
            joins: self.doc.in_continuous(),
        }
    }

    /// Says what a new board did to its sheet, or why it was refused. What the one before it said goes: it is about another size. What
    /// the sheet took in just before stays said while that is still on it, and its Undo takes back the sizes since then too.
    pub(crate) fn say_of_board(&mut self, was: &BoardBefore, note: Option<Note>) {
        let told = self.ui.board_told.take();
        let now = self.doc.edit_ver();
        let before = (told.as_ref()).filter(|t| (t.sheet, t.ver) == (was.sheet, was.ver));
        // the frames of one step count together, as one undo takes them all back
        let step = before.filter(|_| was.joins);
        let (mut taken, mut relief) =
            step.map_or_else(Default::default, |t| (t.taken.clone(), t.relief));
        let from = step.map_or(was.size, |t| t.from);
        let mut kept = None;
        let (mut text, undo) = match note {
            Some(Note::Sheet(why)) => (Some(why), false),
            Some(Note::Reboard(done)) => {
                let e = &done.effects;
                taken.extend(e.started.iter().copied());
                taken.retain(|id| !e.stopped.contains(id));
                relief = (relief || e.relief_started) && !e.relief_stopped;
                let takes = sheets::taken_in(self.doc.data(), taken.len(), relief);
                // the message goes with a thickness or a name: its Undo is about sizes
                let s = sheets::or_first(self.doc.data(), was.sheet).stock;
                let sized = [s.w, s.h] != was.size || now == was.ver;
                if takes.is_none() && done.note.is_none() && sized {
                    let still = |o: &TakenIn| {
                        o.what.is_disjoint(&e.stopped) && !(o.relief && e.relief_stopped)
                    };
                    kept = before.and_then(|t| t.offer.clone()).filter(still);
                    if let Some(o) = &mut kept {
                        o.steps += usize::from(!was.joins && now != was.ver);
                    }
                    // the history may no longer go back that far; the step that is open is not in it yet
                    let steps = self.doc.history().undo_len();
                    let steps = steps + usize::from(self.doc.in_continuous());
                    let steps = steps.min(Budget::default().entries.get());
                    kept = kept.filter(|o| o.steps <= steps);
                }
                let all: Vec<String> = takes.into_iter().chain(done.note).collect();
                ((!all.is_empty()).then(|| all.join(" ")), true)
            }
            Some(Note::Fingers(m)) => (Some(m), false),
            Some(Note::GeometryReused) | None => (None, false),
        };
        let shown = (told.as_ref()).filter(|t| t.text.is_some() && t.text == self.ui.error);
        let mut offer = None;
        match (text.clone(), shown) {
            (Some(m), _) if undo => {
                offer = (!taken.is_empty() || relief).then_some(TakenIn {
                    what: taken.clone(),
                    relief,
                    size: from,
                    steps: 1,
                });
                self.say_of_sheets(vec![m]);
            }
            (Some(m), _) => self.say(Level::Warning, m),
            (None, Some(t)) => match kept {
                Some(o) => {
                    offer = Some(o);
                    text.clone_from(&t.text);
                    self.ui.undo_offer = Some(now);
                }
                None => self.ui.error = None,
            },
            (None, None) => {}
        }
        self.ui.board_told = Some(BoardTold {
            sheet: was.sheet,
            ver: now,
            from,
            taken,
            relief,
            text,
            offer,
        });
    }

    /// Nest leaves the active sheet alone, or not any more.
    pub fn lock_sheet_nesting(&mut self) {
        let (on, lock) = (self.active_sheet(), !self.sheet().stock.nest_lock);
        let r = commands::set_nest_lock(&mut self.doc, on, lock);
        self.sheet_command(r);
    }

    pub fn remove_sheet(&mut self) {
        let id = self.active_sheet();
        let Some(k) = sheets::index_of(self.doc.data(), id) else {
            return;
        };
        let name = sheets::label(self.doc.data(), k);
        let r = commands::remove(&mut self.doc, id);
        let Some(effects) = self.sheet_command(r) else {
            return;
        };
        if id.is_none() {
            // the next sheet is the first now: the program of the one that went is not its
            self.tp.clear_on_load();
            // and the 3D view shows another board under the same id
            self.ui.v3.built = None;
        }
        // the sheet that stands in its place now, or the last
        let left = sheets::all(self.doc.data());
        let several = left.len() > 1;
        if let Some(next) = left.get(k).or(left.last()).map(|s| s.id) {
            self.set_active_sheet(next);
        }
        let mut say = vec![];
        let n = effects.stopped.len();
        if n > 0 {
            say.push(tr_nf(n as u64, "{sheet} is deleted. {n} object that lay on it stays in the drawing and is no longer cut.", "{sheet} is deleted. {n} objects that lay on it stay in the drawing and are no longer cut.", &[("sheet", &name)]));
        }
        let n = effects.shifted.union(&effects.started).count();
        if several {
            say.extend(moved_note(&effects));
        } else if n > 0 {
            say.push(tr_nf(n as u64, "{sheet} is deleted. With one sheet everything is cut, so {n} object beside it is cut too.", "{sheet} is deleted. With one sheet everything is cut, so {n} objects beside it are cut too.", &[("sheet", &name)]));
        }
        say.extend(relief_note(self.doc.data(), &effects));
        self.say_of_sheets(say);
    }

    pub fn move_to_sheet(&mut self, id: ObjectId) {
        let sel = self.doc.selection().clone();
        let r = commands::move_to_sheet(&mut self.doc, &sel, id);
        self.sheet_command(r);
    }

    /// Moves the selection to the sheet after its own, and from the last to the first.
    pub fn move_to_next_sheet(&mut self) {
        let d = self.doc.data();
        let all = sheets::all(d);
        let next = match sheets::holding(d, self.doc.selection()).first() {
            Some(on) => sheets::index_of(d, *on).map_or(0, |k| (k + 1) % all.len()),
            // it waits beside the sheets
            None => sheets::index_of(d, self.active_sheet()).unwrap_or(0),
        };
        if let Some(id) = all.get(next).map(|s| s.id) {
            self.move_to_sheet(id);
        }
    }

    pub fn zoom_to_sheet(&mut self, id: ObjectId) {
        self.set_active_sheet(id);
        // Preview has no drawing: the zoom would come when Design is opened again
        self.canvas.zoom_sheet = (self.ui.step != super::Step::Export).then_some(id);
        self.ctx.request_repaint();
    }

    /// The name of the active sheet, ready to be typed.
    pub fn rename_sheet(&mut self, ctx: &egui::Context) {
        self.open_job_setup(ctx);
        crate::panels::name_sheet(ctx);
    }

    /// The Undo button of a message about a change of the sheets. The message goes with the next change.
    pub(crate) fn undo_button(&mut self, ui: &mut egui::Ui) {
        if (self.ui.true_at).is_some_and(|v| v != self.doc.edit_ver()) {
            (self.ui.true_at, self.ui.error) = (None, None);
        }
        let Some(version) = self.ui.undo_offer else {
            return;
        };
        if self.ui.error.is_none() {
            self.ui.undo_offer = None;
            return;
        }
        // after an undo, or another edit, what the message says about what is cut may no longer be so
        if version != self.doc.edit_ver() {
            self.ui.undo_offer = None;
            self.ui.error = None;
            return;
        }
        let button = egui::Button::new(tr("Undo"));
        if self.action_button(ui, super::actions::ActionId::Undo, button) {
            self.ui.undo_offer = None;
            self.ui.error = None;
            let told = self.ui.board_told.take().filter(|t| t.ver == version);
            if let Some((id, back)) = told.and_then(|t| Some((t.sheet, t.offer?))) {
                let size = |a: &Self| {
                    let s = sheets::or_first(a.doc.data(), id).stock;
                    [s.w, s.h]
                };
                for _ in 1..back.steps {
                    if size(self) == back.size {
                        break;
                    }
                    self.do_undo();
                }
            }
        }
    }
}

/// A sheet just before it gets a new board ([`App::board_before`]).
pub(crate) struct BoardBefore {
    sheet: ObjectId,
    size: [f64; 2],
    ver: u64,
    /// The change goes on with the undo step that is open.
    joins: bool,
}

/// What [`App::say_of_board`] said last.
#[derive(Default)]
pub struct BoardTold {
    sheet: ObjectId,
    /// The edit version after it.
    ver: u64,
    /// The size before that step.
    from: [f64; 2],
    /// What the sheet took in during that step.
    taken: Selection,
    /// The relief too.
    relief: bool,
    text: Option<String>,
    /// What the message on screen says that the sheet took in, in that step or one before it.
    offer: Option<TakenIn>,
}

/// What a growing sheet took in, and how to take that back.
#[derive(Clone)]
struct TakenIn {
    what: Selection,
    relief: bool,
    /// The size before it.
    size: [f64; 2],
    /// How many undo steps there are since then, at most.
    steps: usize,
}

/// What a second sheet did to what lies beside the first.
fn second_sheet_notes(d: &patiocnc_core::model::ProjectData, e: &Effects) -> Vec<String> {
    let n = e.stopped.len();
    let objects = (n > 0).then(|| {
        tr_n(
            n as u64,
            "With a second sheet, {n} object beside the sheets is no longer cut.",
            "With a second sheet, {n} objects beside the sheets are no longer cut.",
        )
    });
    objects.into_iter().chain(relief_note(d, e)).collect()
}

fn moved_note(e: &Effects) -> Option<String> {
    let n = e.shifted.len() as u64;
    let one = "{n} object is now cut from another sheet.";
    (n > 0).then(|| tr_n(n, one, "{n} objects are now cut from another sheet."))
}

fn relief_note(d: &patiocnc_core::model::ProjectData, e: &Effects) -> Option<String> {
    let why = match (e.relief_stopped, e.relief_shifted) {
        (true, _) => sheets::relief_not_carved(d),
        (_, true) => tr("The relief is now carved from another place."),
        _ => return None,
    };
    Some(why.into())
}

#[cfg(test)]
mod tests;
