//! The controls that run an action: rows of a menu and buttons, greyed out with the reason when it cannot run.
use super::{action, key_text, label, ActionId};
use crate::app::App;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::usage::Surface;

impl App {
    /// A menu row for `id`: its label, first key, hover text, and why it is greyed out (a toggle is a check box). True when it
    /// was clicked (the menu is closed and the action run).
    pub fn menu_item(&mut self, ui: &mut Ui, id: ActionId) -> bool {
        self.menu_row(ui, id, false)
    }

    /// Like [`App::menu_item`], with the action's short label (inside a submenu that names it).
    pub fn menu_item_short(&mut self, ui: &mut Ui, id: ActionId) -> bool {
        self.menu_row(ui, id, true)
    }

    fn menu_row(&mut self, ui: &mut Ui, id: ActionId, short: bool) -> bool {
        let a = action(id);
        let text = match (short, a.short) {
            (true, Some(s)) => tr(s).to_string(),
            _ => label(self, a),
        };
        let why = (a.why)(self);
        let mut on = a.checked.map(|checked| checked(self));
        let r = match &mut on {
            Some(on) => {
                let row = |ui: &mut Ui| crate::widgets::check(ui, on, &text);
                crate::widgets::why_ui(ui.add_enabled_ui(why.is_none(), row), why.as_deref()).inner
            }
            None => ui
                .add_enabled(
                    why.is_none(),
                    egui::Button::new(text).shortcut_text(key_text(a)),
                )
                .on_disabled_hover_text(why.unwrap_or_default()),
        };
        let r = match (a.tip_with, a.tip) {
            (Some(f), _) => r.on_hover_text(f(self)),
            (None, Some(t)) => r.on_hover_text(tr(t)),
            (None, None) => r,
        };
        if self.tried_action(&r, id, crate::usage::menu_surface()) {
            // the menu lies over the message
            ui.close();
            return false;
        }
        if on.is_some() {
            // the menu stays open, so that the tick is seen to change
            if r.changed() {
                crate::usage::action(id, crate::usage::menu_surface(), false);
                (a.run)(self, ui.ctx());
            }
            return false;
        }
        if r.clicked() {
            ui.close();
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, crate::usage::menu_surface());
            return true;
        }
        false
    }

    /// A button for `id` (a header action such as Generate, Checks or Export): greyed out with its reason when it cannot run. True when it was clicked and
    /// run.
    pub fn action_button(&mut self, ui: &mut Ui, id: ActionId, button: egui::Button) -> bool {
        let a = action(id);
        let why = (a.why)(self);
        let k = key_text(a);
        let what = match (a.tip_with, a.tip) {
            (Some(f), _) => f(self),
            (None, Some(t)) => tr(t).to_string(),
            (None, None) => label(self, a),
        };
        let tip = if k.is_empty() {
            what
        } else {
            format!("{what} ({k})")
        };
        let r = ui
            .add_enabled(why.is_none(), button)
            .on_disabled_hover_text(why.unwrap_or_default())
            .on_hover_text(tip);
        self.tried_action(&r, id, Surface::Header);
        if r.clicked() {
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, Surface::Header);
            return true;
        }
        false
    }

    /// An icon button for `id` (the header's Undo/Redo), with the action's label as its tip ("Undo Resize rectangle (Ctrl+Z)"),
    /// filled when it is the `primary` one of the step.
    pub fn action_icon_button(
        &mut self,
        ui: &mut Ui,
        id: ActionId,
        icon: crate::icons::Icon,
        primary: bool,
    ) -> bool {
        let a = action(id);
        let why = (a.why)(self);
        let k = key_text(a);
        let tip = if k.is_empty() {
            label(self, a)
        } else {
            format!("{} ({k})", label(self, a))
        };
        let r =
            crate::icons::icon_button_why(ui, icon, primary && why.is_none(), why.as_deref(), &tip);
        if r.clicked() && why.is_none() {
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, Surface::Header);
            return true;
        }
        false
    }
}
