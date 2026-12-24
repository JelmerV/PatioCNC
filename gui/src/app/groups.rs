//! The group commands of the window: each runs one command of `patiocnc_core::commands::groups` on the selection, tells what the user
//! has to know about it, and says why when it does nothing.
use super::{App, Level};
use patiocnc_core::commands::groups::{self, Answer, Done, Refused};
use patiocnc_core::document::Document;
use patiocnc_core::i18n::tr;
use patiocnc_core::selection::Selection;

impl App {
    /// Group: the selected shapes and groups become one group. They keep their layers.
    pub fn group_selection(&mut self) {
        self.on_groups(groups::group);
    }

    /// Ungroup: the selected groups come apart by one level; what was in them is selected.
    pub fn ungroup_selection(&mut self) {
        self.on_groups(groups::ungroup);
    }

    /// Duplicate: copies of their own, in the same place and selected.
    pub fn duplicate_selection(&mut self) {
        self.on_groups(|doc, sel| groups::duplicate_independent(doc, sel, [0.0; 2]));
    }

    /// Linked duplicate: the selected groups once more, in the same place and selected. A change in one is a change in all.
    pub fn duplicate_linked(&mut self) {
        self.on_groups(|doc, sel| groups::duplicate_linked(doc, sel, [0.0; 2]));
    }

    /// Unlink: the selected copies become groups of their own.
    pub fn unlink_selection(&mut self) {
        self.on_groups(groups::unlink);
    }

    /// Fit to stock: the selection is centred on the stock, and made smaller when it is larger.
    pub fn fit_selection_to_stock(&mut self) {
        self.on_groups(groups::fit_to_stock);
    }

    /// Edit group: opens the one selected group.
    pub fn edit_group(&mut self) {
        if let Some(i) = self.selected_instance() {
            self.enter_part_edit(i);
        }
    }

    fn on_groups(&mut self, command: impl FnOnce(&mut Document, &Selection) -> Answer) {
        let sel = self.doc.selection().clone();
        let r = command(&mut self.doc, &sel);
        self.group_command(r);
    }

    /// The reactions to a group command: what the user has to know about it, or why it did nothing.
    pub(crate) fn group_command(&mut self, r: Answer) {
        let done = self.group_answer(r);
        if let Some(done) = done.filter(|d| !d.notices.is_empty()) {
            self.say(Level::Info, done.notices.join(" "));
        }
    }

    /// What a group command did; nothing when it was refused, which is said here.
    pub(crate) fn group_answer(&mut self, r: Answer) -> Option<Done> {
        match r {
            Ok(o) => self.command(Ok(o)),
            Err(Refused::Why(why)) => {
                self.blocked(&why);
                None
            }
            Err(Refused::Edit(e)) => self.command(Err(e)),
        }
    }

    /// Why the selection cannot be opened in the group editor.
    pub fn edit_group_why(&self) -> Option<String> {
        let why = match self.selected_instance() {
            Some(i) => patiocnc_core::why::groups::open(self.doc.data(), i),
            None => Some(patiocnc_core::i18n::n_("Select one group first")),
        };
        why.map(|w| tr(w).into())
    }
}

#[cfg(test)]
impl App {
    /// The selection as a group placed once, also of a single shape: what a generator or a PutiaCNC file gives.
    pub(crate) fn make_part_from_selection(&mut self) {
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::parts::make_part(&mut self.doc, &sel);
        if let Some(i) = self.command(r).flatten() {
            self.doc.set_selection(Selection::from([i]));
        }
    }
}

#[cfg(test)]
mod tests;
