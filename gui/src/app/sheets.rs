//! The sheets as the window works on them: which one is active, and the commands on them with what they say.
use super::{App, Drag, Level, Mode};
use crate::canvas::sheets::Waiting;
use crate::canvas::tools::{CanvasEvent, ToolFrame};
use eframe::egui;
use patiocnc_core::commands::panel::{Intent, Note};
use patiocnc_core::commands::{sheets as commands, Outcome};
use patiocnc_core::document::edit::EditError;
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
        let n = made.effects.stopped.len();
        if n > 0 {
            say.push(tr_n(
                n as u64,
                "With a second sheet, {n} object beside the sheets is no longer cut.",
                "With a second sheet, {n} objects beside the sheets are no longer cut.",
            ));
        }
        say.extend(relief_note(self.doc.data(), &made.effects));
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

    /// Says what a change to the sheets did, with an Undo button.
    fn say_of_sheets(&mut self, say: Vec<String>) {
        if !say.is_empty() {
            self.say(Level::Warning, say.join(" "));
            self.ui.undo_offer = Some(self.doc.edit_ver());
        }
    }

    /// Says what a new board did to its sheet, or why it was refused. What the one before it said goes: it is about another size.
    /// `was`: the edit version before it.
    pub(crate) fn say_of_board(&mut self, was: u64, intent: &Intent, note: Option<Note>) {
        let sheet = match intent {
            Intent::Sheet(id, _) => *id,
            _ => ObjectId::NONE,
        };
        let step = self.doc.history().undo_len();
        let told = self.ui.board_told.take();
        let mut taken = Selection::default();
        // the frames of one step count together, as one undo takes them all back
        let same = |t: &&BoardTold| (t.sheet, t.step, t.ver) == (sheet, step, was);
        if let Some(t) = told.as_ref().filter(same) {
            taken.clone_from(&t.taken);
        }
        let (text, undo) = match note {
            Some(Note::Sheet(why)) => (Some(why), false),
            Some(Note::Reboard(done)) => {
                taken.extend(done.effects.started.iter().copied());
                taken.retain(|id| !done.effects.stopped.contains(id));
                let all: Vec<String> = (sheets::taken_in(taken.len()).into_iter())
                    .chain(done.note)
                    .collect();
                ((!all.is_empty()).then(|| all.join(" ")), true)
            }
            Some(Note::Fingers(m)) => (Some(m), false),
            Some(Note::GeometryReused) | None => (None, false),
        };
        match &text {
            Some(m) if undo => self.say_of_sheets(vec![m.clone()]),
            Some(m) => self.say(Level::Warning, m.clone()),
            None if told.is_some_and(|t| t.text.is_some() && t.text == self.ui.error) => {
                self.ui.error = None;
            }
            None => {}
        }
        self.ui.board_told = Some(BoardTold {
            sheet,
            step,
            ver: self.doc.edit_ver(),
            taken,
            text,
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
            say.push(tr_nf(n as u64, "{sheet} is removed. {n} object that lay on it stays in the drawing and is no longer cut.", "{sheet} is removed. {n} objects that lay on it stay in the drawing and are no longer cut.", &[("sheet", &name)]));
        }
        let n = effects.shifted.union(&effects.started).count();
        if several {
            say.extend(moved_note(&effects));
        } else if n > 0 {
            say.push(tr_nf(n as u64, "{sheet} is removed. With one sheet everything is cut, so {n} object beside it is cut too.", "{sheet} is removed. With one sheet everything is cut, so {n} objects beside it are cut too.", &[("sheet", &name)]));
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
        }
    }
}

/// What [`App::say_of_board`] said last.
#[derive(Default)]
pub struct BoardTold {
    sheet: ObjectId,
    /// The length of the undo list after it.
    step: usize,
    /// The edit version after it.
    ver: u64,
    /// What the sheet took in during that step.
    taken: Selection,
    text: Option<String>,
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
