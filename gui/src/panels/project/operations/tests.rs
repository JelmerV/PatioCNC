use super::*;
use egui::{Pos2, Rect};

mod sheets;

/// Draw the inspector by itself so the Checks button in the main header cannot
/// masquerade as the one pinned next to this operation's result.
fn draw(ctx: &egui::Context, app: &mut App, height: f32) -> Vec<(String, Pos2)> {
    let output = crate::headless::run_ui(
        ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(344., height))),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(root, |ui| {
                    super::super::project_panel(ui, app, super::super::Subject::Operations);
                });
        },
    );
    output
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_result_stays_below_the_scrolling_form_and_drops_the_old_time_after_an_edit() {
    let mut app = crate::audit::project_for_tests();
    app.finish_checks();
    let id = app.doc.data().ops[0].id;
    app.doc.set_active_op(Some(id));
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    for height in [480., 320.] {
        draw(&ctx, &mut app, height);
        let labels = draw(&ctx, &mut app, height);
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::unique("operation_result_rect")))
            .unwrap();
        assert!((rect.bottom() - height).abs() <= 1., "{rect:?}");
        let at_bottom = |needle: &str| {
            labels
                .iter()
                .any(|(s, p)| rect.contains(*p) && s.contains(needle))
        };
        assert!(at_bottom(tr("Checks")), "{labels:?}");
        assert!(
            at_bottom(&format!("{} · ", OpState::UpToDate.label())),
            "{labels:?}"
        );
    }
    app.edit(None, |d| d.ops[0].p.depth += 0.5);
    app.after_doc_edit();
    let labels = draw(&ctx, &mut app, 320.);
    let rect = ctx
        .data(|d| d.get_temp::<Rect>(egui::Id::unique("operation_result_rect")))
        .unwrap();
    let new = state_badge(OpState::Updating, false);
    assert!(
        labels
            .iter()
            .any(|(s, p)| rect.contains(*p) && s == &new.word),
        "{labels:?}"
    );
}

#[test]
fn multi_selection_replaces_the_single_form_and_its_estimate() {
    let mut app = App::new(None);
    app.doc.replace(
        patiocnc_core::load_project(include_str!(
            "../../../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap(),
        String::new(),
    );
    let id = app.doc.data().ops[0].id;
    app.doc.set_active_op(Some(id));
    app.ui.op_sel = app.doc.data().ops.iter().map(|o| o.id).collect();
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    let labels = draw(&ctx, &mut app, 1400.);
    let has = |label: &str| labels.iter().any(|(s, _)| s == label);
    assert!(
        has(&tr_f("{n} operations selected", &[("n", &2)])),
        "{labels:?}"
    );
    assert!(!has(tr("Checks")) && !has(tr("Save as preset…")));
    app.ui.op_sel.clear();
    let labels = draw(&ctx, &mut app, 1400.);
    assert!(
        labels.iter().any(|(s, _)| s == tr("Save as preset…")),
        "{labels:?}"
    );
    assert!(labels.iter().any(|(s, _)| s == tr("Checks")));
}

#[test]
fn a_part_feature_cut_only_by_layer_is_not_an_empty_operation() {
    use patiocnc_core::ids::{LayerId, ObjectId};
    use patiocnc_core::model::{PartDef, PartInstance};
    let mut app = crate::audit::project_for_tests();
    app.edit(None, |d| {
        let mut feature = d.loops.remove(0);
        d.loops.clear();
        feature.ops.clear();
        feature.lay = None;
        let part = ObjectId::from_wire(301);
        d.parts.push(PartDef {
            id: part,
            loops: vec![feature],
            ..Default::default()
        });
        d.instances.push(PartInstance {
            id: ObjectId::from_wire(302),
            part,
            ..Default::default()
        });
        d.ops[0].p.layers = vec![LayerId::FIRST];
    });
    let id = app.doc.data().ops[0].id;
    app.doc.set_active_op(Some(id));
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    draw(&ctx, &mut app, 900.);
    let labels = draw(&ctx, &mut app, 900.);
    assert!(labels.iter().any(|(s, _)| s == "Edit shapes…"));
    assert!(!labels
        .iter()
        .any(|(s, _)| s == "This operation has no shapes yet"));
}
