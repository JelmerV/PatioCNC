//! Selection-side links to every operation that uses the geometry.
use eframe::egui;
use patiocnc_core::ids::OperationId;
use patiocnc_core::{
    i18n::{tr, tr_f},
    model::ProjectData,
    shapes::{self, Membership},
};
use std::collections::BTreeSet;
#[derive(Default)]
pub struct Outcome {
    /// Attach the selected shapes to an operation or detach them from it: the caller applies it as an edit ([`apply`]).
    pub action: Option<(OperationId, Membership)>,
    pub navigate: Option<OperationId>,
}

/// Applies a chip's attach or detach to the project; true when it changed anything.
pub fn apply(d: &mut ProjectData, sel: &BTreeSet<u64>, action: (OperationId, Membership)) -> bool {
    shapes::edit_operation_shapes(d, sel, action.0, action.1)
}
pub fn row(ui: &mut egui::Ui, d: &ProjectData, sel: &BTreeSet<u64>) -> Outcome {
    let total = sel.len();
    // cut by the operation (linked, or on one of its layers), and linked to it by hand: only a link can be detached
    let entries: Vec<_> = d
        .ops
        .iter()
        .map(|op| {
            let count = d
                .loops
                .iter()
                .filter(|l| sel.contains(&l.id.get()) && d.op_cuts(op, l))
                .count();
            let linked = d
                .loops
                .iter()
                .filter(|l| sel.contains(&l.id.get()) && l.uses_operation(op.id))
                .count();
            (op.id, crate::panels::operation_name(op), count, linked)
        })
        .collect();
    let mut out = Outcome::default();
    ui.horizontal_wrapped(|ui|{
        ui.weak(tr("Used by"));
        if entries.iter().all(|(_,_,n,_)|*n==0){ui.weak(tr("No operation"));}
        for (id,name,count,linked) in &entries {
            if *count==0 {continue;}
            ui.push_id(("used_by",id),|ui|{
                let label=if *linked==0{tr_f("{name} (by layer)",&[("name",name)])}else if *count==total{name.clone()}else{tr_f("{name} (some)",&[("name",name)])};
                if ui.small_button(label).on_hover_text(if *linked==0{tr("Open this operation. It cuts the layer these shapes are on: move them to another layer, or untick the layer on the operation, to stop it")}else{tr("Open this operation")}).clicked(){out.navigate=Some(*id);}
                if *linked>0&&ui.small_button("×").on_hover_text(tr("Detach the selected shapes from this operation only")).clicked(){out.action=Some((*id,Membership::Remove));}
            });
        }
        crate::widgets::menu_button(ui, tr("+ Add operation"),|ui|{
            for (id,name,count,_) in &entries {if ui.add_enabled(*count<total,egui::Button::new(name)).on_disabled_hover_text(tr("Every selected shape already uses this operation")).clicked(){out.action=Some((*id,Membership::Add));ui.close();}}
            if entries.is_empty(){ui.weak(tr("Create an operation using the buttons in the operations panel."));}
        });
    });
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
        let sel = [1].into_iter().collect();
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
                apply(d, &sel, a);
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
