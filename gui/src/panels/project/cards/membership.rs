//! Geometry links and layer membership in the Shapes section.
use super::*;

pub(super) fn show(
    ui: &mut Ui,
    id: OperationId,
    p: &mut patiocnc_core::model::OpParams,
    ctx: &CardCtx<'_>,
    sel: &mut Selection,
) -> (bool, Option<(OperationId, shapes::Membership)>) {
    let mut changed = false;
    let mut act_use = None;
    let loops = ctx.loops;
    let features = ctx.features;
    let by_layer = ctx.by_layer;
    let layer_names = ctx.layer_names;
    let op_count_total = ctx.op_count_total;
    if opkind::shows(p.kind, Setting::Shapes, p) {
        rec(Setting::Shapes);
        let all = || loops.iter().chain(features.iter().copied());
        let mine = all().filter(|l| l.uses_operation(id)).count() + by_layer.len();
        let shared = all()
            .filter(|l| l.uses_operation(id) && l.ops.len() > 1)
            .count();
        // a placed group stands for every shape in it
        let picked = || all().filter(|l| ctx.picked.contains(&l.id));
        let to_add = picked().any(|l| !l.uses_operation(id));
        let drill_reason = patiocnc_core::why::drill_members(p.kind, picked());
        let to_remove = picked().any(|l| l.uses_operation(id));
        if mine == 0 {
            ui.label(tr("This operation has no shapes yet"));
            ui.weak(format!(
                "{} → {} → {}",
                tr("Select shapes first"),
                tr("Edit shapes…"),
                tr("Add selected shapes")
            ));
        }
        if shared > 0 {
            ui.weak(tr_n(
                shared as u64,
                "{n} shared shape: edits update every linked operation",
                "{n} shared shapes: edits update every linked operation",
            ));
        }
        ui.push_id(("membership", id), |ui| { ui.horizontal(|ui| {
                        // as they are cut: every placement of a Part and every live-array copy counts
                        ui.weak(tr_n(op_count_total as u64, "{n} shape", "{n} shapes"));
                        let edit = crate::widgets::menu_button(ui, tr("Edit shapes…"), |ui| {
                            ui.set_width(270.0);
                            if ui.add_enabled(mine > 0, egui::Button::new(tr("Select operation shapes"))).on_disabled_hover_text(tr("This operation has no shapes yet")).clicked() {
                                *sel = all().filter(|l| l.uses_operation(id)).map(|l| l.id).chain(by_layer.iter().copied()).collect(); ui.close();
                            }
                            ui.separator();
                            for (label, enabled, action) in [
                                (tr("Add selected shapes"), to_add, shapes::Membership::Add),
                                (tr("Remove selected shapes"), to_remove, shapes::Membership::Remove),
                                (tr("Replace with selection"), !sel.is_empty(), shapes::Membership::Replace),
                            ] {
                                let invalid = drill_reason.filter(|_| action != shapes::Membership::Remove);
                                if ui.add_enabled(enabled && invalid.is_none(), egui::Button::new(label)).on_disabled_hover_text(if let Some(reason) = invalid { tr(reason) } else if matches!(action, shapes::Membership::Replace) { tr("Select shapes first") } else if matches!(action, shapes::Membership::Add) { tr("Select shapes that this operation does not cut yet") } else { tr("Select shapes that this operation cuts") }).clicked() { act_use = Some((id, action)); ui.close(); }
                            }
                            ui.weak(tr("Adding shapes keeps their links to other operations. Removing or replacing affects only this operation."));
                            ui.weak(tr("Shift-click shapes in the drawing to adjust the selection."));
                            ui.separator();
                            // operations by layer: everything on a ticked layer is cut too, also what is drawn on it later
                            crate::widgets::menu_button(ui, tr("Cut whole layers"), |ui| {
                                for (lid, name) in layer_names {
                                    let mut on = p.layers.contains(lid);
                                    if crate::theme::components::field(ui, egui::Checkbox::new(&mut on, name.as_str())).on_hover_text(tr("Cut every shape on this layer, also the ones drawn on it later")).changed() {
                                        if on { p.layers.push(*lid); p.layers.sort_unstable(); } else { p.layers.retain(|x| x != lid); }
                                        changed = true;
                                    }
                                }
                            });
                        });
                        crate::fields::row::focus::drawn(egui::Id::unique("shapes"), &edit.response);
                    }); });
    }
    if opkind::shows(p.kind, Setting::Layers, p) {
        rec(Setting::Layers);
        ui.push_id(("by_layer", id), |ui| { ui.horizontal_wrapped(|ui| {
                        ui.weak(tr("Also cuts layers:")).on_hover_text(tr("Every shape on these layers is cut by this operation, once, whether it is linked or not"));
                        let mut gone = None;
                        for lid in p.layers.iter() {
                            let name = layer_names.iter().find(|(x, _)| x == lid).map(|(_, n)| n.clone()).unwrap_or_else(|| tr("(deleted layer)").to_string());
                            if ui.small_button(format!("{name} ×")).on_hover_text(tr("Stop cutting this layer (shapes linked by hand stay)")).clicked() { gone = Some(*lid); }
                        }
                        if let Some(g) = gone { p.layers.retain(|x| *x != g); changed = true; }
                    }); });
    }
    (changed, act_use)
}
