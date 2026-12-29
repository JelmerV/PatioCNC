//! What the Nest tool shows besides its form: which sheets it fills, when there is a choice, and *Add sheets for them* when parts found no
//! place. With one sheet and parts that fit, nothing.
use super::ToolHost;
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui::Ui;
use patiocnc_core::i18n::{n_, tr};
use patiocnc_core::settings::{FieldContext, FieldValue};
use patiocnc_core::sheets;
use patiocnc_core::tools::nest::{self, on_sheets};
use patiocnc_core::tools::ToolDescriptor;

/// Which sheets the tool fills, as the form has it.
fn fill(host: &ToolHost) -> &'static str {
    let values = host.values_of(nest::ID);
    values
        .and_then(|v| v.choice(on_sheets::SHEETS))
        .unwrap_or(on_sheets::ALL)
}

fn set_fill(host: &mut ToolHost, to: &'static str) {
    let ctx = FieldContext::default();
    host.set(nest::ID, on_sheets::SHEETS, FieldValue::Choice(to), &ctx);
}

/// The heading of the tool, where that is another than its own.
pub(super) fn title(app: &App, d: &ToolDescriptor) -> &'static str {
    let over = d.id == nest::ID
        && !app.part_editing()
        && on_sheets::offered(app.doc.data(), fill(&app.tools.host));
    match over {
        true => n_("Nest on sheets"),
        false => d.title,
    }
}

impl App {
    /// Another selection: sheets that were added for the one before are not asked for again where there is one sheet.
    pub(super) fn nest_fresh(&mut self) {
        if fill(&self.tools.host) == on_sheets::MORE && !sheets::several(self.doc.data()) {
            set_fill(&mut self.tools.host, on_sheets::ALL);
        }
    }

    /// *Add sheets for them*, for the parts that are selected.
    pub fn nest_more(&mut self) {
        let selected = self.doc.selection().clone();
        self.tools.host.readied.insert(nest::ID, selected);
        set_fill(&mut self.tools.host, on_sheets::MORE);
    }

    /// Over the form, as it is the first thing to choose, and to be seen with large text too.
    pub(super) fn nest_above(&mut self, ui: &mut Ui) {
        if self.part_editing() {
            return;
        }
        let chosen = fill(&self.tools.host);
        let d = self.doc.data();
        if on_sheets::offered(d, chosen) {
            let groups = (d.instances.iter()).any(|i| self.doc.selection().contains(&i.id));
            let mut keys = vec![on_sheets::SHEETS];
            if groups && chosen != on_sheets::THIS {
                keys.push(on_sheets::KEEP_GROUPS);
            }
            let ctx = FieldContext { tools: &d.tools };
            crate::fields::some(
                ui,
                "nest_sheets",
                self.tools.host.values(&nest::NEST),
                &ctx,
                &keys,
            );
        }
        if chosen == on_sheets::MORE {
            return;
        }
        // of the last plan: a button that goes while the next one is looked for would move the form on every value typed
        let state = self.tool_ctx(&nest::DESCRIPTOR).state();
        let host = &self.tools.host;
        // after Apply it is the one that was applied: what did not fit still has no place
        let rests = host.searching().is_some_and(|s| s.is_applied());
        let plan = host.plan.as_ref().filter(|p| rests || p.key.doc == state);
        if plan.is_some_and(|p| on_sheets::left_some(&p.notes)) {
            let add = ui.button(tr("Add sheets for them"));
            if add
                .tip(tr(
                    "Nests all of it again, on every sheet and as many new ones as the parts need",
                ))
                .clicked()
            {
                self.nest_more();
            }
            ui.add_space(crate::theme::space::S);
        }
    }

    /// *Nest this sheet*: the tool, open for all that lies on the active sheet.
    pub fn nest_sheet(&mut self) {
        let on = self.active_sheet();
        let all = on_sheets::content(self.doc.data(), on);
        self.doc.set_selection(all);
        self.open_tool_window(crate::app::ToolWin::Shape(nest::ID));
        // ready for this selection already: what is chosen here stays
        let met = self.doc.selection().clone();
        self.tools.host.readied.insert(nest::ID, met);
        set_fill(&mut self.tools.host, on_sheets::THIS);
    }

    /// Why *Nest this sheet* has nothing to do.
    pub(crate) fn nest_sheet_why(&self) -> Option<String> {
        self.several_why()
            .or_else(|| self.sheets_why())
            .or_else(|| {
                let on = self.sheet();
                let why = if on.stock.nest_lock {
                    tr("This sheet is locked for nesting")
                } else if on_sheets::content(self.doc.data(), on.id).is_empty() {
                    tr("Nothing lies on this sheet")
                } else {
                    return None;
                };
                Some(why.into())
            })
    }
}
