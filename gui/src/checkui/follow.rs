//! From a finding to the field that resolves it. Which one that is the core decides (`Finding::leads_to`, `Remedy::setting`).
use super::{list::Row, Drawn};
use crate::app::App;
use eframe::egui;
use patiocnc_core::ids::OperationId;
use patiocnc_core::toolpath::note::Remedy;

impl App {
    /// Makes the operation of a finding the inspector's subject, with the field that resolves the finding on screen and holding
    /// the keyboard focus. A finding that names no field leads to the operation alone.
    pub(super) fn go_to_finding(&mut self, ctx: &egui::Context, drawn: &Drawn, row: Row) {
        let Some(id) = self.found_in(drawn, row) else {
            return;
        };
        if let Some(finding) = self.pick(drawn, row) {
            self.lead_to(ctx, id, finding.leads_to());
        }
    }

    /// An open group is closed first, as for all that needs the whole project.
    fn lead_to(&mut self, ctx: &egui::Context, id: OperationId, remedy: Remedy) {
        if !self.close_part_editor() {
            let ctx = ctx.clone();
            self.when_closed(Box::new(move |app| app.lead_to(&ctx, id, remedy)));
            return;
        }
        let d = self.doc.data();
        if !d.ops.iter().any(|o| o.id == id) {
            return;
        }
        self.inspect_operation(ctx, id);
        let d = self.doc.data();
        let op = d.ops.iter().find(|o| o.id == id);
        let setting = op.and_then(|op| Some((op, remedy.setting(&op.p)?)));
        if let Some((op, setting)) = setting {
            crate::panels::show_setting(ctx, &mut self.ui, op, &d.tools, setting);
        }
    }
}
