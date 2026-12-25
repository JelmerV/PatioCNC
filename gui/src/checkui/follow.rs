//! From a finding to the field that resolves it. Which one that is the core decides (`Finding::leads_to`, `Remedy::setting`).
use super::{list::Row, Drawn};
use crate::app::App;
use eframe::egui;

impl App {
    /// Makes the operation of a finding the inspector's subject, with the field that resolves the finding on screen and holding
    /// the keyboard focus. A finding that names no field leads to the operation alone.
    pub(super) fn go_to_finding(&mut self, ctx: &egui::Context, drawn: &Drawn, row: Row) {
        let Some(id) = self.found_in(drawn, row) else {
            return;
        };
        let leads = self.pick(drawn, row).map(|f| f.leads_to());
        self.inspect_operation(ctx, id);
        let d = self.doc.data();
        let Some(op) = d.ops.iter().find(|o| o.id == id) else {
            return;
        };
        if let Some(setting) = leads.and_then(|r| r.setting(&op.p)) {
            crate::panels::show_setting(ctx, &mut self.ui, op, &d.tools, setting);
        }
    }
}
