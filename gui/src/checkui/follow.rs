//! From a finding to the field that resolves it. Which one that is the core decides (`Finding::leads_to`, `Remedy::setting`).
use crate::app::App;
use eframe::egui;

impl App {
    /// Makes the operation of finding `i` the inspector's subject, with the field that resolves the finding on screen and holding
    /// the keyboard focus. A finding that names no field leads to the operation alone.
    pub(super) fn go_to_finding(&mut self, ctx: &egui::Context, i: usize) {
        let Some(id) = self.found_in(i) else {
            return;
        };
        self.ui.check_sel = Some(i);
        self.inspect_operation(ctx, id);
        let d = self.doc.data();
        let Some(op) = d.ops.iter().find(|o| o.id == id) else {
            return;
        };
        let leads = self.tp.state.checks.get(i).map(|f| f.leads_to());
        if let Some(setting) = leads.and_then(|r| r.setting(&op.p)) {
            crate::panels::show_setting(ctx, &mut self.ui, op, &d.tools, setting);
        }
    }
}
