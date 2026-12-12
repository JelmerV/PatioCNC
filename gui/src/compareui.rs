//! The comparison of the design with its last saved version (File → Compare with saved…, or a click on "Unsaved changes" in the status
//! bar): every change since the project was opened or saved, grouped (shapes, operations, cutters, stock), with a count at the top. The
//! pointer over a shape's change emphasises the shape on the canvas and draws dashed where it was; a click selects it, or opens the
//! operation a change is about. The changes are worked out by `patiocnc_core::changes` against the project as it was at the last open or
//! save (`App::saved_data`), so tools and machine data the app adds on loading do not show as changes.
use crate::app::App;
use eframe::egui;
use patiocnc_core::changes::{self, Area};
use patiocnc_core::i18n::{tr, tr_f};

/// Why the comparison cannot be opened, if it cannot.
pub fn why_not(app: &App) -> Option<&'static str> {
    if app.doc.saved_data().is_none() {
        Some(tr(
            "Save the project first: there is no saved version to compare with",
        ))
    } else {
        None
    }
}

/// The changes since the last save, newest state on the right.
pub fn changes(doc: &crate::app::Document) -> Vec<changes::Change> {
    doc.saved_data()
        .as_ref()
        .map_or_else(Vec::new, |s| changes::diff(s, doc.data()))
}

pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.compare {
        return;
    }
    let Some(saved) = app.doc.saved_data() else {
        app.ui.win.compare = false;
        return;
    };
    let all = changes::diff(saved, app.doc.data());
    let mut close = false;
    let mut pick: Option<u64> = None;
    let mut open_op: Option<patiocnc_core::ids::OperationId> = None;
    let mut hover: Option<(Option<u64>, Option<u64>)> = None;
    // at the left of the drawing, so it does not cover the History window at the right
    let at = egui::pos2(app.canvas.canvas_left + 12.0, app.canvas.bars_bottom + 12.0);
    egui::Window::new("Compare with saved")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::LEFT_TOP)
        .default_pos(at)
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(crate::csd::dialog_w(400.0));
                if crate::csd::dialog_header(ui, tr("Compared with the saved file"), true) {
                    close = true;
                }
                if all.is_empty() {
                    ui.weak(tr("No changes since the project was last saved."));
                    return;
                }
                ui.label(
                    egui::RichText::new(crate::units::localize(
                        &changes::summary(&all),
                        app.ui.disp_in,
                        app.ui.frac_in,
                    ))
                    .strong(),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for area in [
                            Area::Shapes,
                            Area::Operations,
                            Area::Cutters,
                            Area::Stock,
                            Area::Other,
                        ] {
                            let rows: Vec<&changes::Change> =
                                all.iter().filter(|c| c.area == area).collect();
                            if rows.is_empty() {
                                continue;
                            }
                            ui.add_space(4.0);
                            ui.strong(format!("{} ({})", area.title(), rows.len()));
                            ui.with_layout(
                                egui::Layout::top_down_justified(egui::Align::LEFT),
                                |ui| {
                                    for c in rows {
                                        let text = crate::units::localize(
                                            &c.text,
                                            app.ui.disp_in,
                                            app.ui.frac_in,
                                        );
                                        let r = ui.add(
                                            egui::Button::new(format!("• {text}"))
                                                .frame(false)
                                                .wrap(true),
                                        );
                                        let r = if c.shape.is_some() {
                                            r.on_hover_text(tr("Click to select it"))
                                        } else if c.op.is_some() {
                                            r.on_hover_text(tr("Click to open the operation"))
                                        } else {
                                            r
                                        };
                                        if r.hovered() && (c.shape.is_some() || c.was.is_some()) {
                                            hover = Some((
                                                c.shape.map(|id| id.get()),
                                                c.was.map(|id| id.get()),
                                            ));
                                        }
                                        if r.clicked() {
                                            if let Some(id) = c.shape {
                                                pick = Some(id.get());
                                            } else if let Some(id) = c.op.filter(|id| {
                                                app.doc.data().ops.iter().any(|o| o.id == *id)
                                            }) {
                                                open_op = Some(id);
                                            }
                                        }
                                    }
                                },
                            );
                        }
                    });
            }),
        );
    if let Some((now, was)) = hover {
        let now_ids: std::collections::BTreeSet<u64> = now.into_iter().collect();
        crate::hoverlink::loops(ctx, patiocnc_core::ids::positions(app.doc.data(), &now_ids));
        crate::hoverlink::ghosts(
            ctx,
            was.and_then(|k| saved.loops.iter().find(|l| l.id.get() == k).cloned())
                .into_iter()
                .collect(),
        );
    }
    if let Some(id) = pick {
        if !app.loop_hidden(id) {
            app.doc
                .set_selection(app.doc.text_siblings(id).into_iter().collect());
        }
    }
    if let Some(id) = open_op {
        app.ui.show_operations();
        app.ui.collapsed.remove(&id);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("op_scroll_target"), id));
    }
    if close {
        app.ui.win.compare = false;
    }
}

/// The status bar's word for the save state, with the comparison one click away while there are changes.
pub fn status_label(
    ui: &mut egui::Ui,
    doc: &crate::app::Document,
    compare_open: &mut bool,
    short: &str,
    status: &str,
) {
    if doc.dirty() && doc.saved_data().is_some() {
        let r = ui
            .add(egui::Label::new(egui::RichText::new(short).weak()).sense(egui::Sense::click()))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let n = changes(doc).len();
        let r = r.on_hover_text(format!(
            "{status}\n{}",
            tr_f(
                "{n} changes since the last save: click to compare",
                &[("n", &n)]
            )
        ));
        if r.clicked() {
            *compare_open = true;
        }
    } else {
        ui.weak(short).on_hover_text(status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    #[test]
    fn the_comparison_is_against_the_project_as_it_was_last_saved() {
        let dir = std::env::temp_dir().join(format!("patiocnc-compare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cmp.project.json").display().to_string();
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../tests/data/two_ops_toolchange.project.json"
            ),
            &path,
        )
        .unwrap();
        let mut a = App::new(None);
        assert!(why_not(&a).is_some(), "a new project has no saved version");
        a.doc.set_path(path.clone());
        a.open(&path);
        assert!(why_not(&a).is_none());
        assert!(
            changes(&a.doc).is_empty(),
            "nothing changed since opening: {:?}",
            changes(&a.doc)
        );
        // move a shape, deepen the first operation, swap the order
        a.edit(None, |d| {
            shapes::translate(&mut d.loops[0], 10.0, 0.0);
        });
        a.edit(None, |d| {
            d.ops[0].p.depth += 2.0;
        });
        a.edit(None, |d| {
            d.ops.swap(0, 1);
        });
        a.after_doc_edit();
        let c = changes(&a.doc);
        let texts: Vec<&str> = c.iter().map(|c| c.text.as_str()).collect();
        assert!(
            texts.iter().any(|t| t.contains("moved 10 mm right")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t.contains("depth")), "{texts:?}");
        assert!(
            texts.iter().any(|t| t.starts_with("Operations reordered")),
            "{texts:?}"
        );
        // saving makes it the new reference
        a.save();
        assert!(changes(&a.doc).is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
