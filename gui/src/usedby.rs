//! Selection-side links to every operation that uses the geometry.
use eframe::egui;
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use patiocnc_core::{
    i18n::{tr, tr_f},
    model::ProjectData,
    shapes::Membership,
};
#[derive(Default)]
pub struct Outcome {
    /// Attach the selected shapes to an operation or detach them from it: the caller applies it through the selection bar
    /// command (`commands::modify::selection_bar_frame`).
    pub action: Option<(OperationId, Membership)>,
    pub add: bool,
    pub navigate: Option<OperationId>,
}

pub fn row(ui: &mut egui::Ui, d: &ProjectData, sel: &Selection) -> Outcome {
    let features = patiocnc_core::parts::feature_ids(d, sel);
    let picked: Vec<_> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id))
        .chain(
            d.parts
                .iter()
                .flat_map(|p| p.loops.iter())
                .filter(|l| features.contains(&l.id)),
        )
        .collect();
    let total = picked.len();
    let entries: Vec<_> = d
        .ops
        .iter()
        .map(|op| {
            let count = picked.iter().filter(|l| d.op_cuts(op, l)).count();
            let linked = picked.iter().filter(|l| l.uses_operation(op.id)).count();
            (op.id, crate::panels::operation_name(op), count, linked)
        })
        .collect();
    let mut out = Outcome::default();
    ui.strong(tr("Used by"));
    let ids: Vec<_> = features.iter().copied().collect();
    if patiocnc_core::objects::in_linked_copies(d, &ids) {
        ui.weak(tr(
            "Changes to machining assignments apply to every linked copy of the group.",
        ));
    }
    if entries.iter().all(|(_, _, n, _)| *n == 0) {
        ui.weak(tr("No operation"));
    }
    for (id, name, count, linked) in &entries {
        if *count == 0 {
            continue;
        }
        let label = if *count < total {
            tr_f("{name} (some)", &[("name", name)])
        } else if *linked == 0 {
            tr_f("{name} (by layer)", &[("name", name)])
        } else {
            name.clone()
        };
        let tip = if *linked == 0 {
            tr("Open this operation. It cuts the layer these shapes are on: move them to another layer, or untick the layer on the operation, to stop it")
        } else {
            tr("Open this operation")
        };
        ui.push_id(("used_by", id), |ui| {
            ui.horizontal(|ui| {
                let remove = crate::panels::tw(ui, "×") + ui.spacing().button_padding.x * 2.;
                let width =
                    (ui.available_width() - remove.ceil() - ui.spacing().item_spacing.x - 1.)
                        .max(0.);
                if ui
                    .add_sized(
                        [width, ui.spacing().interact_size.y],
                        egui::Button::new(&label).truncate(),
                    )
                    .on_hover_text(format!("{label}\n{tip}"))
                    .clicked()
                {
                    out.navigate = Some(*id);
                }
                if *linked > 0
                    && ui
                        .small_button("×")
                        .on_hover_text(tr("Detach the selected shapes from this operation only"))
                        .clicked()
                {
                    out.action = Some((*id, Membership::Remove));
                }
            })
        });
    }
    if entries.is_empty() {
        out.add = ui.button(tr("+ Add operation")).clicked();
    } else {
        crate::widgets::menu_button(ui, tr("+ Add operation"), |ui| {
            if ui.button(tr("New operation…")).clicked() {
                out.add = true;
                ui.close();
            }
            for ((id, name, count, _), op) in entries.iter().zip(&d.ops) {
                let why = patiocnc_core::why::drill_selection(d, sel, op.p.kind);
                if ui
                    .add_enabled(why.is_none() && *count < total, egui::Button::new(name))
                    .on_disabled_hover_text(why.map_or_else(
                        || tr("Every selected shape already uses this operation"),
                        tr,
                    ))
                    .clicked()
                {
                    out.action = Some((*id, Membership::Add));
                    ui.close();
                }
            }
        });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chips_attach_detach_and_navigate_without_copying_geometry() {
        let mut p = patiocnc_core::load_project(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        p.data.loops.truncate(1);
        patiocnc_core::ids::normalize(&mut p.data);
        let sel = [1]
            .into_iter()
            .map(patiocnc_core::ids::ObjectId::from_wire)
            .collect();
        let ctx = egui::Context::default();
        let mut text = Vec::new();
        let mut result = Outcome::default();
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>, d: &mut ProjectData| {
            time += 0.1;
            text.clear();
            let out = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100.0, 400.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| result = row(ui, d, &sel));
                },
            );
            if let Some(a) = result.action.take() {
                patiocnc_core::shapes::edit_operation_shapes(d, &sel, a.0, a.1);
            }
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    text.push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0));
                }
            }
            text.clone()
        };
        let mut click = |label: &str, d: &mut ProjectData| {
            let mut labels = frame(vec![], d);
            for _ in 0..3 {
                labels = frame(vec![], d);
            }
            let pos = labels.iter().find(|(s, _)| s == label).expect(label).1;
            frame(vec![egui::Event::PointerMoved(pos)], d);
            for pressed in [true, false] {
                frame(
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    d,
                );
            }
        };
        click("+ Add operation", &mut p.data);
        click("Profile outside", &mut p.data);
        assert_eq!(
            p.data.loops[0].ops,
            [1, 2].map(|n| OperationId::from_wire(n).unwrap())
        );
        assert_eq!(p.data.loops.len(), 1);
        click("×", &mut p.data);
        assert_eq!(
            p.data.loops[0].ops,
            [2].map(|n| OperationId::from_wire(n).unwrap())
        );
    }
}
