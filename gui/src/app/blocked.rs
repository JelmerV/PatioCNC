//! A blocked action says so (G17): the message bar over the views says what is in the way, why, and what to do instead, however the
//! action was tried. A key, the palette and a click on a greyed out button or menu entry all come here through
//! [`App::run_action_from`]; a drag or a click on the drawing, and a control without an action, call [`App::blocked`] with the reason.
//! The reason stays the tooltip of the greyed out control.
//!
//! To give another action this: let its `why` return the full reason (`patiocnc_core::why`) and add it to [`tells`].
use super::actions::{action, ActionId, Group};
use super::{App, Level};
use eframe::egui;
use patiocnc_core::selection::Selection;
use patiocnc_core::usage::Surface;

/// The reason in the message bar, and the selection it is about.
pub struct Blocked {
    why: String,
    selection: Selection,
}

/// Whether trying `id` while it cannot run says why. Not for actions whose key is pressed idly, such as Undo with nothing to undo.
pub fn tells(id: ActionId) -> bool {
    use ActionId as A;
    action(id).group == Group::Modify
        || matches!(
            id,
            A::Duplicate
                | A::DuplicateLinked
                | A::Group
                | A::Ungroup
                | A::Unlink
                | A::EditGroup
                | A::SkipCut
        )
}

/// Whether the greyed out control `r` was clicked, which egui does not call a click.
pub fn tried(r: &egui::Response) -> bool {
    !r.enabled() && r.contains_pointer() && r.ctx.input(|i| i.pointer.primary_clicked())
}

impl App {
    /// Says that what was just tried did not happen, and why (translated). Said again while it is still there, it stays one message.
    pub fn blocked(&mut self, why: &str) {
        if self.ui.error.as_deref() != Some(why) {
            self.say(Level::Warning, why.to_owned());
        }
        self.ui.blocked = Some(Blocked {
            why: why.to_owned(),
            selection: self.doc.selection().clone(),
        });
    }

    /// A menu entry without an action that cannot run, for the reason `why`: greyed out, and it says so when it is clicked.
    pub fn blocked_entry(&mut self, ui: &mut egui::Ui, text: &str, why: &str) {
        let r = ui
            .add_enabled(false, egui::Button::new(text))
            .on_disabled_hover_text(why);
        if tried(&r) {
            self.blocked(why);
        }
    }

    /// `id` was tried and cannot run, for the reason `why`.
    pub(super) fn not_run(&mut self, id: ActionId, why: &str) {
        if tells(id) {
            self.blocked(why);
        }
    }

    /// Takes the reason away: something was done since.
    pub(super) fn unblocked(&mut self) {
        if let Some(b) = self.ui.blocked.take() {
            if self.ui.error.as_ref() == Some(&b.why) {
                self.ui.error = None;
            }
        }
    }

    /// Takes the reason away when it is about a selection that is no longer there. Called every frame.
    pub fn check_blocked(&mut self) {
        let other = |b: &Blocked| b.selection != *self.doc.selection();
        if self.ui.blocked.as_ref().is_some_and(other) {
            self.unblocked();
        }
    }

    /// Runs `id` as far as saying why it cannot run, when its greyed out control `r` was clicked. True when it did.
    pub(super) fn tried_action(
        &mut self,
        r: &egui::Response,
        id: ActionId,
        surface: Surface,
    ) -> bool {
        let hit = tells(id) && tried(r);
        if hit {
            self.run_action_from(&r.ctx, id, surface);
        }
        hit
    }
}

#[cfg(test)]
mod tests;
