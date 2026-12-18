//! The project panel: stock, imports, shapes and operations.

use crate::csd::ShowFollowing;
use crate::widgets::Tip;
use patiocnc_core::commands::panel::{Intent, Note};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, OpKind, Setting};

use super::*;

mod cards;
mod imports;
mod operations;
mod placement;

use imports::{imports_section, GroupAct};
use operations::{add_op_buttons, operations_section, OpListCtx, OpListState};

// The rows a card drew in this frame (tests only): `card_rows_follow_the_core_table` checks them against `tests/data/op_card_rows.json`.
#[cfg(test)]
thread_local! { pub(crate) static CARD_ROWS: std::cell::RefCell<(Vec<Setting>, Vec<Setting>, usize)> = Default::default(); }
/// Notes that the card drew the row (tests only).
pub(super) fn rec(s: Setting) {
    #[cfg(test)]
    CARD_ROWS.with(|r| r.borrow_mut().0.push(s));
    let _ = s;
}
/// Notes that the card drew the row, greyed out unless `on` (tests only).
pub(super) fn rec_off(s: Setting, on: bool) {
    rec(s);
    #[cfg(test)]
    if !on {
        CARD_ROWS.with(|r| r.borrow_mut().1.push(s));
    }
    let _ = on;
}
/// Whether the row is on the card: the core's table says so, and an advanced row only with *Advanced options* open or its option on.
pub(super) fn row_on(
    p: &OpParams,
    s: Setting,
    tools: &[patiocnc_core::model::Tool],
    adv: bool,
) -> bool {
    opkind::visible(p.kind, s, p, tools) && (adv || opkind::folded(p.kind, s, p))
}
/// The row's tip for this kind, translated ("" when it has none).
pub(super) fn tip_of(k: OpKind, s: Setting) -> &'static str {
    opkind::tip(k, s).map(tr).unwrap_or_default()
}
/// The row's label for this kind, translated, else `fallback`.
pub(super) fn label_for(k: OpKind, s: Setting, fallback: &'static str) -> &'static str {
    tr(opkind::label(k, s).unwrap_or(fallback))
}
/// The row's default value (0 when it has none, which the table never asks for).
pub(super) fn dflt(k: OpKind, s: Setting) -> f64 {
    opkind::default(k, s).unwrap_or_default()
}

/// The small round-arrow button that puts a field back to its default: a real button with the usual padding.
pub(crate) fn reset_button(ui: &mut Ui, tip: &str) -> bool {
    ui.add_sized([26.0, ui.spacing().interact_size.y], egui::Button::new("↺"))
        .tip(tip)
        .clicked()
}

pub fn left_panel(ui: &mut Ui, app: &mut App) {
    project_panel(ui, app, false);
}

/// Design's drawing warnings (`checks::drawing`), at the top of the left panel: what is wrong with the drawing, known without a
/// toolpath.
fn drawing_warnings_card(ui: &mut Ui, found: &[patiocnc_core::checks::Finding]) {
    use patiocnc_core::checks::Kind;
    for f in found {
        let level = if matches!(f.kind, Kind::NoOperation | Kind::EmptyOperation) {
            crate::app::Level::Info
        } else {
            crate::app::Level::Warning
        };
        crate::msg::line(ui, level, &f.msg).on_hover_text(tr(f.kind.title()));
    }
    ui.add_space(4.0);
}

/// Operations' Machine & Stock chip: which machine and stock are on, in two lines, and *Edit in Design*. True when that is clicked.
fn machine_stock_chip(ui: &mut Ui, d: &patiocnc_core::model::ProjectData, machine: &str) -> bool {
    let st = &d.stock;
    let size = format!(
        "{} × {} × {}",
        crate::widgets::fmt_len(ui, st.w),
        crate::widgets::fmt_len(ui, st.h),
        crate::widgets::fmt_len(ui, st.t)
    );
    let material = patiocnc_core::feeds::material(&st.cut).map(|m| tr(m.label));
    let z = super::ZMODES
        .iter()
        .find(|(k, _)| *k == st.z_zero().wire())
        .map(|(_, l)| tr(l))
        .unwrap_or_default();
    let mut edit = false;
    egui::Frame::group(ui.style())
        .corner_radius(crate::theme::radius::M)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(if machine.is_empty() {
                    tr("No machine")
                } else {
                    machine
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    edit = ui
                        .link(tr("Edit in Design"))
                        .on_hover_text(tr("Machine and stock are set in Design"))
                        .clicked();
                });
            });
            let mut line = size;
            if let Some(m) = material {
                line = format!("{line} · {m}");
            }
            if !z.is_empty() {
                line = format!("{line} · Z0 {z}");
            }
            ui.weak(line);
        });
    ui.add_space(4.0);
    edit
}
/// The Operations tab of the right panel.
pub fn ops_panel(ui: &mut Ui, app: &mut App) {
    project_panel(ui, app, true);
}

/// One body for both panels: `ops` picks the Operations section (right panel) or the
/// Name / Stock / Selection / Tools sections (left panel), so editing and undo logic is shared.
pub(super) fn project_panel(ui: &mut Ui, app: &mut App, ops: bool) {
    if ops {
        crate::hoverlink::operation(ui.ctx(), None);
    }
    if ops && app.canvas.solo_op.is_some() && ui.button(tr("Exit Solo")).clicked() {
        app.canvas.solo_op = None;
    }
    let op_times: Vec<f64> = if ops {
        let n = app.doc.data().ops.len();
        crate::timeui::total_timing(&mut app.tp, &app.doc).map_or_else(
            || vec![0.0; n],
            |t| t.ops.iter().map(|o| o.total()).collect(),
        )
    } else {
        Vec::new()
    };
    let timings_ready = app.tp.state.output.is_some() && !app.gen_stale();
    let op_notes: Vec<(usize, String)> = app
        .tp
        .state
        .output
        .as_ref()
        .filter(|_| ops && timings_ready)
        .into_iter()
        .flat_map(|out| &out.notes)
        .filter(|note| {
            note.level == patiocnc_core::toolpath::NoteLevel::Info
                && note.code != patiocnc_core::toolpath::NoteCode::NoShapes
        })
        .filter_map(|note| Some((note.op?, note.plain().to_owned())))
        .collect();
    let dark = app.ui.theme.dark;
    if ops {
        crate::presetui::panel(ui, app);
    }
    let mut saved_preset = None;
    let mut preset_update: Option<patiocnc_core::model::Operation> = None;
    let edit_ver = app.doc.edit_ver();
    let rebuilding = app.tools.reliefgen.rebuilding();
    // what the cards ask for, in the order it happened: made below, when they are all drawn
    let mut asked: Vec<Intent> = Vec::new();
    let mut open_tools = false;
    let spd = app.tool_speed();
    // each operation's state for its card header, worked out once per edit and toolpath
    let op_states = if ops {
        app.op_states()
    } else {
        Default::default()
    };
    let job_failed = ops && app.job_failed();
    let mach_names: Vec<(String, String)> = app
        .libs
        .machines
        .list
        .iter()
        .map(|m| (m.id.clone(), m.name.clone()))
        .collect();
    let (mach_cur, mach_name, mach_area) = match &app.doc.data().machine {
        Some(_) if patiocnc_core::machines::old_machine_note(app.doc.data()).is_some() => (
            String::new(),
            tr("Choose a machine").to_string(),
            String::new(),
        ),
        Some(m) => (
            m.id.clone(),
            m.name.clone(),
            tr_f(
                "Work area {x} × {y} × {z}",
                &[
                    ("x", &crate::widgets::fmt_len(ui, m.x)),
                    ("y", &crate::widgets::fmt_len(ui, m.y)),
                    ("z", &crate::widgets::fmt_len(ui, m.z)),
                ],
            ),
        ),
        None => (String::new(), String::new(), String::new()),
    };
    let mut mach_pick: Option<String> = None;
    let mut open_machines = false;
    let in_ops = !ops && app.ui.step == crate::app::Step::Operations;
    let drawing_warnings =
        (!ops && app.ui.step == crate::app::Step::Design).then(|| app.drawing_findings());
    let mut edit_in_design = false;
    let mut group_act: Option<(Option<i64>, GroupAct)> = None;
    let mut obj_action: Option<crate::objlist::PanelAction> = None;
    let mut piece_act: Option<(
        patiocnc_core::ids::OperationId,
        patiocnc_core::ids::OperationId,
        Option<patiocnc_core::model::PlugPiece>,
    )> = None;
    let in3d = app.ui.shows_3d();
    let add_kind = if ops {
        add_op_buttons(
            ui,
            app.doc.data(),
            app.doc.selection(),
            &mut app.ui.collapsed,
        )
    } else {
        None
    };

    let mut sel_copy = app.doc.selection().clone();
    let mut eye_out: Option<(patiocnc_core::ids::OperationId, bool)> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_following(ui, |ui| {
            let sel = &mut sel_copy;
            let App {
                doc,
                canvas:
                    crate::app::CanvasState {
                        tab_edit,
                        overlays:
                            crate::app::Overlays {
                                clamps: show_clamps,
                                ..
                            },
                        solo_op,
                        ..
                    },
                ui:
                    crate::app::Chrome {
                        collapsed,
                        op_sel,
                        prefs,
                        ..
                    },
                ..
            } = app;
            let presets = prefs.operation_presets.clone();
            if let Some(found) = drawing_warnings.as_deref().filter(|f| !f.is_empty()) {
                drawing_warnings_card(ui, found);
            }
            if in_ops {
                edit_in_design = machine_stock_chip(ui, doc.data(), &mach_name);
            }
            if !ops && !in_ops && crate::widgets::sidebar_header(ui, "machine", tr("Machine")) {
                ui.horizontal(|ui| {
                    let mw = (ui.available_width() - 10.0).max(80.0);
                    egui::ComboBox::from_id_salt("project_machine")
                        .width(mw)
                        .selected_text(elide(ui, &mach_name, mw - 30.0))
                        .show_ui(ui, |ui| {
                            for (id, name) in &mach_names {
                                if ui.selectable_label(*id == mach_cur, name).clicked()
                                    && *id != mach_cur
                                {
                                    mach_pick = Some(id.clone());
                                }
                            }
                            ui.separator();
                            if ui
                                .selectable_label(false, tr("Manage machines…"))
                                .tip(tr("Create and edit machines"))
                                .clicked()
                            {
                                open_machines = true;
                                ui.close();
                            }
                        });
                });
                ui.weak(&mach_area);
            }
            let d = doc.data();
            let out = &mut asked;
            if !ops && !in_ops {
                let _ = stock_card(ui, d, out);
            }
            if in_ops {
                let aw = ui.available_width();
                clamps_card(ui, d, show_clamps, aw - 12.0, aw, out);
            }
            if ops {
                let res = operations_section(
                    ui,
                    d,
                    OpListState {
                        sel,
                        collapsed,
                        op_sel,
                        tab_edit,
                        solo_op,
                    },
                    OpListCtx {
                        edit_ver,
                        dark,
                        in3d,
                        timings_ready,
                        op_times: &op_times,
                        op_states: &op_states,
                        job_failed,
                        op_notes: &op_notes,
                        presets: &presets,
                        spd,
                        add_kind,
                    },
                    out,
                );
                open_tools |= res.open_tools;
                eye_out = res.eye_out;
                saved_preset = res.saved_preset;
                preset_update = res.preset_update;
                piece_act = res.piece_act;
            }
            if !ops {
                obj_action = crate::objlist::section(ui, d, sel, edit_ver, out);
                if !in_ops {
                    imports_section(ui, d, edit_ver, rebuilding, &mut group_act, out);
                }
            }
        });
    if edit_in_design {
        // the stock card unfolds, so the click lands on what it named
        let mut c = crate::widgets::sidebar_collapsed(ui.ctx());
        c.retain(|k| k != "stock" && k != "machine");
        crate::widgets::set_sidebar_collapsed(ui.ctx(), c);
        let ctx = ui.ctx().clone();
        app.run_action(&ctx, crate::app::actions::ActionId::StepDesign);
    }
    if !asked.is_empty() {
        // the cards drew the project as it was: draw it again as it is now
        ui.ctx().request_repaint();
    }
    for intent in &asked {
        let r = patiocnc_core::commands::panel::apply(&mut app.doc, intent);
        match app.command(r).flatten() {
            Some(Note::Fingers(m)) => {
                if app.ui.error.is_none() {
                    app.say(crate::app::Level::Warning, m);
                }
            }
            // Existing references survive: the new operation reuses the selected geometry.
            Some(Note::GeometryReused) => {
                let now = ui.input(|i| i.time);
                ui.ctx().data_mut(|x| {
                    x.insert_temp(
                        egui::Id::unique("status_note"),
                        (
                            tr("Geometry reused: existing operations keep their links").to_string(),
                            now,
                        ),
                    )
                });
            }
            None => {}
        }
    }
    // what the cards selected, less what an intent of this frame took away (a drawing made into a Part)
    let live = patiocnc_core::ids::all_ids(app.doc.data());
    sel_copy.retain(|id| live.contains(id));
    if sel_copy != *app.doc.selection() {
        app.doc.set_selection(sel_copy);
    }
    if let Some((id, only)) = eye_out {
        if only {
            let others: Vec<patiocnc_core::ids::OperationId> = app
                .doc
                .data()
                .ops
                .iter()
                .map(|o| o.id)
                .filter(|&x| x != id)
                .collect();
            // Alt on the only visible operation brings everything back
            let all_hidden = others.iter().all(|x| app.doc.data().hidden_ops.contains(x));
            app.doc
                .set_hidden_ops(if all_hidden { vec![] } else { others });
        } else {
            app.doc.toggle_hidden_op(id);
        }
    }
    // a saved preset replaces one of the same name, and the operation it was saved from is linked to it
    if let Some((id, p)) = saved_preset {
        let name = p.name.clone();
        match app
            .ui
            .prefs
            .operation_presets
            .iter_mut()
            .find(|x| x.name == name)
        {
            Some(x) => *x = p,
            None => app.ui.prefs.operation_presets.push(p),
        }
        let r = patiocnc_core::commands::project::link_preset(&mut app.doc, id, name);
        app.command(r);
    }
    if let Some(op) = preset_update {
        patiocnc_core::op_presets::update_from(
            &mut app.ui.prefs.operation_presets,
            &op,
            app.doc.data(),
        );
    }
    if let Some((pocket, plug, pc)) = piece_act {
        let r = patiocnc_core::commands::project::put_plug_on_piece(&mut app.doc, pocket, plug, pc);
        app.command(r);
        app.doc.sel_mut().clear();
    }
    if let Some(act) = obj_action {
        match act {
            crate::objlist::PanelAction::Group => app.group_selection(),
            crate::objlist::PanelAction::Ungroup => app.ungroup_selection(),
            crate::objlist::PanelAction::Move(ids, target) => {
                app.edit_layer(crate::layers::LayerEdit::Move(ids, target))
            }
            crate::objlist::PanelAction::DeleteLayer(id) => {
                app.edit_layer(crate::layers::LayerEdit::Delete(id))
            }
        }
    }
    if let Some((g, act)) = group_act {
        match (g, act) {
            (Some(-1), GroupAct::SetScale) => {
                app.canvas.measure.clear();
                app.canvas.bd_scale = Some(0.0);
                app.choose_tool(crate::app::Mode::Measure);
            }
            (Some(-1), GroupAct::Delete) => {
                let r = patiocnc_core::commands::set_backdrop(
                    &mut app.doc,
                    Some(tr("Delete backdrop")),
                    None,
                );
                app.command(r);
                app.canvas.backdrop_tex = None;
            }
            (Some(id), GroupAct::Delete) => {
                app.doc.set_selection(
                    app.doc
                        .data()
                        .loops
                        .iter()
                        .filter(|l| l.grp == Some(id))
                        .map(|l| l.id)
                        .collect(),
                );
                app.delete_selection();
                if app.doc.data().groups.iter().any(|x| x.id == id) {
                    let r = patiocnc_core::commands::generate::delete_group(&mut app.doc, id);
                    app.command(r);
                }
            }
            (Some(id), GroupAct::EditText) => app.edit_text(id),
            (Some(id), GroupAct::ToOutlines) => app.text_to_outlines(id),
            (
                Some(_),
                GroupAct::SetScale
                | GroupAct::RebuildRelief
                | GroupAct::KeepRelief
                | GroupAct::EditRelief,
            ) => {}
            (None, GroupAct::RebuildRelief) => app.rebuild_relief(None),
            (None, GroupAct::KeepRelief) => {
                let r = patiocnc_core::commands::regen::keep_relief_as_built(&mut app.doc);
                app.command(r);
            }
            (None, GroupAct::EditRelief) => {
                app.doc.set_selection(Default::default());
                app.open_tool_window(crate::app::ToolWin::Relief);
            }
            (None, GroupAct::Delete) => {
                let r = patiocnc_core::commands::set_relief(
                    &mut app.doc,
                    Some(tr("Delete 3D model")),
                    None,
                );
                app.command(r);
            }
            (None, _) => {}
        }
    }
    if open_tools {
        app.ui.win.tools = true;
    }
    if open_machines {
        app.ui.win.machines = true;
    }
    if let Some(id) = mach_pick {
        app.set_machine(&id);
    }
}

/// A bold name (of an imported file) on one line that stops short of the delete button at the right, cut with an ellipsis when it is
/// too long (the whole name is the tooltip), so a long file name never makes the panel wider than it is.
/// A bold name that is cut short to leave `reserve` px at the right for icon buttons.
pub(super) fn long_name_r(ui: &mut Ui, text: &str, reserve: f32) {
    let w = (ui.available_width() - reserve).max(40.0);
    ui.allocate_ui_with_layout(
        egui::vec2(w, 20.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(w);
            ui.add(egui::Label::new(egui::RichText::new(text).strong()).truncate())
                .on_hover_text(text);
        },
    );
}
