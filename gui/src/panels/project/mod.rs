//! The project panel: stock, imports, shapes and operations.

use crate::csd::ShowFollowing;
use crate::widgets::Tip;
use patiocnc_core::commands::panel::{Intent, Note};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, OpKind, Setting};

use super::*;

mod cards;
mod drawn;
mod gallery;
mod imports;
mod inspector;
mod navigator;
mod operations;
pub use cards::show_setting;
pub use navigator::show_objects;
mod placement;
mod sheets;
pub(crate) use sheets::board;
pub use sheets::SheetRow;

use imports::{imports_section, Card, GroupAct};
use operations::{operations_section, OpListCtx, OpListState};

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
/// The operations whose inspector sections are all folded: what the workspace remembers as collapsed.
pub(crate) fn folded_operations(app: &App) -> Vec<OperationId> {
    let ctx = &app.ctx;
    let mut ids: std::collections::BTreeSet<OperationId> = app
        .doc
        .data()
        .ops
        .iter()
        .map(|o| o.id)
        .filter(|&id| cards::all_folded(ctx, std::iter::once(id)))
        .collect();
    // folds asked for (a restored workspace, a screenshot scene) and not drawn yet
    ids.extend(app.ui.collapsed.iter().copied());
    ids.into_iter().collect()
}

pub(crate) fn reset_button(ui: &mut Ui, tip: &str) -> bool {
    ui.add_sized([26.0, ui.spacing().interact_size.y], egui::Button::new("↺"))
        .tip(tip)
        .clicked()
}

pub fn left_panel(ui: &mut Ui, app: &mut App) {
    if app.navigator(ui) {
        project_panel(ui, app, Subject::Objects);
    }
}

/// Design's drawing warnings (`checks::drawing`), at the top of the left panel: what is wrong with the drawing, known without a
/// toolpath.
fn drawing_warnings_card(
    ui: &mut Ui,
    d: &patiocnc_core::ProjectData,
    found: &[patiocnc_core::checks::Finding],
) {
    for f in found {
        let level = if f.kind.is_info() {
            crate::app::Level::Info
        } else {
            crate::app::Level::Warning
        };
        crate::msg::line(ui, level, &f.told(d)).on_hover_text(tr(f.kind.title()));
    }
    ui.add_space(4.0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Objects,
    Shapes,
    Job,
    Operations,
}

impl App {
    /// Export keeps its own tabs. An explicit Job setup task can temporarily replace
    /// either the operation cards or those tabs without navigating away.
    pub(super) fn inspect_project(&mut self, ui: &mut Ui) -> bool {
        self.reconcile_operation_focus();
        // an open tool comes first, in every step; which subject is under it stays as it is
        if self.show_tool(ui) {
            return true;
        }
        let selected = !self.doc.selection().is_empty();
        if !selected && matches!(self.ui.inspector, Some((_, Subject::Shapes))) {
            self.ui.inspector = None;
        }
        let subject = match self.ui.inspector {
            Some((step, subject)) if step == self.ui.step => subject,
            _ => match self.ui.step {
                Step::Design if selected => Subject::Shapes,
                Step::Design => Subject::Job,
                Step::Operations if self.doc.data().act.is_some() || self.ui.op_sel.len() > 1 => {
                    Subject::Operations
                }
                Step::Operations if selected => Subject::Shapes,
                Step::Operations => Subject::Job,
                Step::Export => return false,
            },
        };
        if subject == Subject::Shapes {
            self.shape_inspector(ui);
            return true;
        }
        if subject == Subject::Job {
            let several = patiocnc_core::sheets::several(self.doc.data());
            let back = self.ui.step != Step::Design && self.ui.inspector.is_some();
            if several {
                self.sheet_heading(ui);
            }
            let line = (!several || back).then_some(());
            line.map(|()| {
                ui.horizontal_wrapped(|ui| {
                    if !several {
                        ui.heading(tr("Job setup"));
                    }
                    if back {
                        let back = if self.ui.step == Step::Export {
                            tr("Back to summary")
                        } else {
                            tr("Operations")
                        };
                        if ui.button(back).clicked() {
                            self.ui.inspector = None;
                        }
                    }
                })
            });
        }
        project_panel(ui, self, subject);
        true
    }
}

/// Draw from the current document, then apply panel intents in the order received.
pub(super) fn project_panel(ui: &mut Ui, app: &mut App, subject: Subject) {
    let ops = subject == Subject::Operations;
    let job = subject == Subject::Job;
    if ops {
        app.pinned_result(ui);
    }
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
            use patiocnc_core::role::ToolRole;
            use patiocnc_core::toolpath::{NoteCode, NoteLevel};
            // what the card says itself: that nothing is picked, and what the machine makes of its first tool's feeds
            let own = match note.code {
                NoteCode::NoShapes => true,
                NoteCode::CustomFeedsHeld => {
                    note.ctx.as_ref().and_then(|c| c.role) != Some(ToolRole::Second)
                }
                _ => false,
            };
            note.level == NoteLevel::Info && !own
        })
        .filter_map(|note| Some((note.op?, crate::widgets::localize(ui, note.plain()))))
        .collect();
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
    let (cuts, sheet) = (app.cuts(), app.active_sheet());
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
    let design = app.ui.step == Step::Design;
    let drawing_warnings = (subject == Subject::Objects && design).then(|| app.drawing_findings());
    let mut group_act: Option<(Card, GroupAct)> = None;
    let mut obj_action: Option<crate::objlist::PanelAction> = None;
    let mut plug_act = None;
    let scroll_key = (
        subject,
        ops.then(|| (app.doc.data().act, app.ui.op_sel.clone())),
    );
    let mut sel_copy = app.doc.selection().clone();
    let _form = egui::ScrollArea::vertical()
        .id_salt(scroll_key)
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
                        ..
                    },
                ui: crate::app::Chrome { op_sel, prefs, .. },
                ..
            } = app;
            let presets = prefs.operation_presets.clone();
            if let Some(found) = drawing_warnings.as_deref().filter(|f| !f.is_empty()) {
                // those of another sheet are counted on its row in the list
                let k = patiocnc_core::sheets::index_of(doc.data(), sheet);
                let here: Vec<_> = (found.iter())
                    .filter(|f| f.sheet.is_none() || f.sheet == k)
                    .cloned()
                    .collect();
                drawing_warnings_card(ui, doc.data(), &here);
            }
            let mut machine = |ui: &mut Ui| {
                if crate::widgets::sidebar_header(ui, "machine", tr("Machine")) {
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
            };
            let d = doc.data();
            let out = &mut asked;
            if job {
                let on = patiocnc_core::sheets::or_first(d, sheet);
                // with several sheets the form is about the active one, and the machine is for them all
                let several = patiocnc_core::sheets::several(d);
                if !several {
                    machine(ui);
                }
                stock_card(ui, d, &on, out);
                clamps_card(ui, d, &on, show_clamps, out);
                if design {
                    imports_section(ui, d, &on, edit_ver, rebuilding, &mut group_act, out);
                }
                if several {
                    machine(ui);
                }
            }
            if ops {
                let res = operations_section(
                    ui,
                    d,
                    OpListState {
                        sel,
                        op_sel,
                        tab_edit,
                    },
                    OpListCtx {
                        edit_ver,
                        op_states: &op_states,
                        cuts: &cuts,
                        sheet,
                        op_notes: &op_notes,
                        presets: &presets,
                        spd,
                    },
                    out,
                );
                open_tools |= res.open_tools;
                saved_preset = res.saved_preset;
                preset_update = res.preset_update;
                plug_act = res.plug_act;
            }
            if subject == Subject::Objects {
                obj_action = crate::objlist::section(ui, d, sel, edit_ver, out);
            }
        });
    #[cfg(test)]
    if ops {
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("operation_form_overflows"),
                _form.content_size.y > _form.inner_rect.height() + 1.0,
            )
        });
    }
    if !asked.is_empty() {
        // the cards drew the project as it was: draw it again as it is now
        ui.ctx().request_repaint();
    }
    for intent in &asked {
        app.apply_panel_intent(ui, intent);
    }
    // what the cards selected, less what an intent of this frame took away (a drawing made into a Part)
    let live = patiocnc_core::ids::all_ids(app.doc.data());
    sel_copy.retain(|id| live.contains(id));
    if sel_copy != *app.doc.selection() {
        app.doc.set_selection(sel_copy);
    }
    if let Some((id, p)) = saved_preset {
        app.save_operation_preset(id, p);
    }
    if let Some(op) = preset_update {
        patiocnc_core::op_presets::update_from(
            &mut app.ui.prefs.operation_presets,
            &op,
            app.doc.data(),
        );
    }
    if let Some((pocket, plug, to)) = plug_act {
        let before = app.doc.data().clone();
        let r =
            patiocnc_core::commands::project::put_plug_on_sheet(&mut app.doc, pocket, plug, &to);
        if let Err(e @ patiocnc_core::document::edit::EditError::Sheets(_)) = &r {
            app.say(crate::app::Level::Warning, e.to_string());
        }
        app.command(r);
        app.doc.sel_mut().clear();
        app.show_plug_sheet(&before, true);
    }
    if let Some(act) = obj_action {
        match act {
            crate::objlist::PanelAction::Group => app.group_selection(),
            crate::objlist::PanelAction::Ungroup => app.ungroup_selection(),
            crate::objlist::PanelAction::Edit(id) => app.enter_part_edit(id),
            crate::objlist::PanelAction::IntoGroup(ids, group) => {
                let sel = ids.into_iter().collect();
                let r = patiocnc_core::commands::groups::add_to_group(&mut app.doc, &sel, group);
                app.group_command(r);
            }
            crate::objlist::PanelAction::OutOfGroup(ids) => {
                let sel = ids.into_iter().collect();
                let r = patiocnc_core::commands::groups::remove_from_group(&mut app.doc, &sel);
                app.group_command(r);
            }
            crate::objlist::PanelAction::Blocked(why) => app.blocked(tr(why)),
            crate::objlist::PanelAction::AddOperation(layer, kind) => {
                let had = app.doc.data().ops.len();
                app.apply_panel_intent(ui, &Intent::AddLayerOperation(layer, kind));
                if let Some(id) = app
                    .doc
                    .data()
                    .act
                    .filter(|_| app.doc.data().ops.len() > had)
                {
                    app.inspect_operation(ui.ctx(), id);
                }
            }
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
            (Card::Backdrop, GroupAct::SetScale) => {
                app.canvas.measure.clear();
                app.canvas.bd_scale = Some(0.0);
                app.choose_tool(crate::app::Mode::Measure);
            }
            (Card::Backdrop, GroupAct::Delete) => {
                let r = patiocnc_core::commands::set_backdrop(
                    &mut app.doc,
                    Some(tr("Delete backdrop")),
                    None,
                );
                app.command(r);
                app.canvas.backdrop_tex = None;
            }
            (Card::Relief, GroupAct::RebuildRelief) => app.rebuild_relief(None),
            (Card::Relief, GroupAct::KeepRelief) => {
                let r = patiocnc_core::commands::regen::keep_relief_as_built(&mut app.doc);
                app.command(r);
            }
            (Card::Relief, GroupAct::EditRelief) => {
                app.doc.set_selection(Default::default());
                app.open_tool_window(crate::app::ToolWin::Relief);
            }
            (Card::Relief, GroupAct::Delete) => {
                let r = patiocnc_core::commands::set_relief(
                    &mut app.doc,
                    Some(tr("Delete 3D model")),
                    None,
                );
                app.command(r);
            }
            _ => {}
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
