//! Entry points on an empty stock. Use the same actions, prompts and shortcuts
//! as the menus, so opening a sample also respects unsaved project settings.
use super::*;
use crate::app::actions::ActionId;
use patiocnc_core::i18n::tr;

impl App {
    pub(super) fn empty_actions(&mut self, ctx: &egui::Context, rect: Rect) {
        let d = self.doc.data();
        if self.ui.step != patiocnc_core::workflow::Step::Design
            || self.canvas.mode != Mode::Select
            || !matches!(self.canvas.drag, Drag::None)
            || self.part_editing()
            || crate::toolhost::task(self).is_some()
            || !d.loops.is_empty()
            || !d.ops.is_empty()
            || !d.clamps.is_empty()
            || !d.instances.is_empty()
            || d.backdrop.is_some()
            || d.relief.is_some()
        {
            return;
        }
        use ActionId::*;
        egui::Area::new(egui::Id::unique("empty_drawing"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(crate::notices::clear_of(&self.canvas, rect).center())
            .movable(false)
            .show(ctx, |ui| {
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().panel_fill)
                    .show(ui, |ui| {
                        for (title, ids) in [
                            (
                                tr("Draw"),
                                &[
                                    ToolLine,
                                    ToolRect,
                                    ToolEllipse,
                                    ToolPolygon,
                                    ToolPoint,
                                    ToolText,
                                ][..],
                            ),
                            (
                                tr("Import"),
                                &[ImportVectors, ImportBitmap, ImportModel][..],
                            ),
                            (
                                tr("Sample projects"),
                                &[
                                    SampleNamePlate,
                                    SampleBox,
                                    SampleRelief,
                                    SampleShapedRelief,
                                    SampleDiamondSign,
                                    SampleOval,
                                    SampleFlutedColumn,
                                    SampleTwoSheets,
                                ][..],
                            ),
                        ] {
                            crate::widgets::menu_button(ui, title, |ui| {
                                let _surface = crate::usage::MenuSurface::enter(
                                    patiocnc_core::usage::Surface::Panel,
                                );
                                for &id in ids {
                                    self.menu_item(ui, id);
                                }
                            });
                        }
                    });
            });
    }
}
