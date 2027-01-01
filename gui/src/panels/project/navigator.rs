//! The job card and the two project views. Each step remembers which section
//! gave way through its existing per-project collapsed sections.
use crate::app::{actions::ActionId, App, Step};
use crate::widgets::{fmt_len, set_sidebar_collapsed, sidebar_collapsed};
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::OperationId;

mod rows;
#[cfg(test)]
mod tests;

fn alternate(step: Step) -> &'static str {
    match step {
        Step::Design => "design.objects",
        Step::Operations => "operations.operations",
        Step::Export => "export.operations",
    }
}

fn showing_objects(ctx: &egui::Context, step: Step) -> bool {
    let other = sidebar_collapsed(ctx)
        .iter()
        .any(|key| key == alternate(step));
    (step == Step::Design) != other
}

fn choose(ctx: &egui::Context, step: Step, objects: bool) {
    let mut keys = sidebar_collapsed(ctx);
    keys.retain(|key| key != alternate(step));
    if objects != (step == Step::Design) {
        keys.push(alternate(step).to_owned());
    }
    set_sidebar_collapsed(ctx, keys);
}

pub fn show_objects(ctx: &egui::Context, step: Step) {
    choose(ctx, step, true);
}

impl crate::app::Chrome {
    /// An explicit navigation target replaces the previous selection, even
    /// when the requested operation was already part of a multi-edit.
    pub(crate) fn focus_operation(
        &mut self,
        ctx: &egui::Context,
        doc: &mut crate::app::Document,
        id: OperationId,
    ) {
        doc.set_active_op(Some(id));
        self.op_sel.clear();
        self.show_operations();
        self.op_sel.insert(id);
        choose(ctx, Step::Operations, false);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_scroll_target"), id));
    }
}

impl App {
    // Palette actions and undo can change the active operation outside the list.
    pub(super) fn reconcile_operation_focus(&mut self) {
        let d = self.doc.data();
        let selected = &mut self.ui.op_sel;
        selected.retain(|id| d.ops.iter().any(|op| op.id == *id));
        if d.act.is_some_and(|id| !selected.contains(&id)) {
            selected.clear();
        }
        if self
            .canvas
            .tab_edit
            .is_some_and(|id| selected.len() > 1 || d.act.is_some_and(|active| active != id))
        {
            self.canvas.tab_edit = None;
        }
    }

    pub(crate) fn open_job_setup(&mut self, ctx: &egui::Context) {
        self.canvas.tab_edit = None;
        if self.ui.step != Step::Export {
            self.doc.sel_mut().clear();
            self.ui.op_sel.clear();
            self.doc.set_active_op(None);
        }
        self.ui.inspector =
            (self.ui.step != Step::Design).then_some((self.ui.step, super::Subject::Job));
        self.ui.reveal_panel(crate::frame::Side::Right);
        let mut folded = sidebar_collapsed(ctx);
        folded.retain(|s| s != "stock" && s != "machine");
        set_sidebar_collapsed(ctx, folded);
    }

    pub(crate) fn inspect_operation(&mut self, ctx: &egui::Context, id: OperationId) {
        self.canvas.tab_edit = None;
        self.ui.focus_operation(ctx, &mut self.doc, id);
    }

    /// Whether the left panel lists the operations of the job in Preview: to look at, not to change.
    pub(crate) fn lists_operations(&self) -> bool {
        self.ui.step == Step::Export && !showing_objects(&self.ctx, self.ui.step)
    }

    pub(crate) fn open_operation_gallery(&mut self, ctx: &egui::Context) {
        self.ui.step = Step::Operations;
        choose(ctx, self.ui.step, false);
        self.ui.reveal_panel(crate::frame::Side::Left);
    }

    fn job_card(&mut self, ui: &mut Ui, compact: bool) {
        let d = self.doc.data();
        // of the one sheet: of several the list under the card has them
        let st = self.sheet().stock;
        let name = match &d.machine {
            Some(_) if patiocnc_core::machines::old_machine_note(d).is_some() => {
                tr("Choose a machine")
            }
            Some(m) => m.name.as_str(),
            None => tr("No machine"),
        };
        let size = format!(
            "{} × {} × {}",
            fmt_len(ui, st.w),
            fmt_len(ui, st.h),
            fmt_len(ui, st.t)
        );
        let z = super::z_zero_label(ui, st);
        let zero = format!("XY {} · Z0 {z}", super::xy_zero_label(st));
        let w = ui.available_width();
        let several = patiocnc_core::sheets::several(d);
        let name = super::elide(ui, name, w - ui.spacing().button_padding.x * 2.);
        // with several sheets the list under it has the size, and the inspector the zero, of each
        let label = match several {
            true => format!("{}\n{name} · {}", tr("Job setup"), d.wcs_name()),
            false => format!("{}\n{name}\n{size}\n{zero}", tr("Job setup")),
        };
        let (card, tip) = if compact {
            (egui::Button::new(tr("Job setup")).truncate(), label)
        } else {
            (
                egui::Button::new(label).wrap(),
                tr("The machine, the stock with its zero, and the clamps").to_owned(),
            )
        };
        let job = ui.add(card.min_size(egui::vec2(w, 0.))).on_hover_text(tip);
        if ui
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("focus_job_card")))
            .is_some()
        {
            job.request_focus();
            ui.ctx().request_repaint();
        }
        if job.clicked() {
            self.run_action(ui.ctx(), ActionId::Stock);
        }
        self.add_sheet_button(ui, job.rect);
    }

    /// *+ Sheet*, on the first line of the job card `card`: all there is about sheets while there is one, and over the list of them after that.
    fn add_sheet_button(&mut self, ui: &mut Ui, card: egui::Rect) {
        let pad = ui.spacing().button_padding;
        let high = ui.text_style_height(&egui::TextStyle::Button) + pad.y * 2.;
        // the title stands in the middle of the card
        let beside = (card.width() - super::tw(ui, tr("Job setup"))) / 2. - pad.x;
        let words = format!("+ {}", tr("Sheet"));
        let wide = super::tw(ui, &words) + pad.x * 2.;
        let (words, wide) = match wide <= beside {
            true => (words.as_str(), wide),
            false => ("+", high),
        };
        let at = egui::Rect::from_min_size(
            card.right_top() - egui::vec2(wide, 0.),
            egui::vec2(wide, high),
        );
        let text = egui::RichText::new(words).color(ui.visuals().weak_text_color());
        let mut on_card = ui.new_child(egui::UiBuilder::new().max_rect(at));
        let button = egui::Button::new(text)
            .frame_when_inactive(false)
            .min_size(at.size());
        self.action_button(&mut on_card, ActionId::AddSheet, button);
    }

    /// Returns true for the object tree.
    pub(super) fn navigator(&mut self, ui: &mut Ui) -> bool {
        self.reconcile_operation_focus();
        // Leave a complete operation row below the switches and gallery, even
        // when larger fonts make the four-line job summary wrap.
        let compact = ui.available_height() < 10. * ui.spacing().interact_size.y;
        self.job_card(ui, compact);
        if patiocnc_core::sheets::several(self.doc.data()) {
            self.sheet_list(ui);
        }
        let step = self.ui.step;
        let mut objects = showing_objects(ui.ctx(), step);
        ui.horizontal_wrapped(|ui| {
            let reserve = ui.spacing().interact_size.y + 2. * ui.spacing().item_spacing.x;
            let width = ((ui.available_width() - reserve) / 2.).max(0.);
            for (show, label) in [(true, tr("Objects")), (false, tr("Operations"))] {
                let choice = if compact {
                    ui.add_sized(
                        [width, ui.spacing().interact_size.y],
                        egui::Button::selectable(objects == show, label).truncate(),
                    )
                    .on_hover_text(label)
                } else {
                    ui.selectable_label(objects == show, label)
                };
                if choice.clicked() {
                    objects = show;
                    choose(ui.ctx(), step, show);
                }
            }
            let one = step == Step::Export || step == Step::Operations && self.ui.op_sel.len() <= 1;
            if !objects && one {
                self.marked_operation_menu(ui);
            }
        });
        if objects {
            if step != Step::Export && !self.ui.prefs.operation_presets.is_empty() {
                crate::presetui::panel(ui, self, tr("Apply preset"));
            }
            return true;
        }
        if step != Step::Export {
            self.operation_gallery(ui);
        }
        self.operation_rows(ui);
        false
    }
}

#[test]
fn remembered_navigator_views_are_independent_and_preserve_folded_sections() {
    let ctx = egui::Context::default();
    set_sidebar_collapsed(&ctx, vec!["clamps".into()]);
    assert!(showing_objects(&ctx, Step::Design));
    assert!(!showing_objects(&ctx, Step::Operations));
    choose(&ctx, Step::Design, false);
    choose(&ctx, Step::Operations, true);
    let mut app = App::new(None);
    app.ui.prefs.sidebar_collapsed = sidebar_collapsed(&ctx);
    let ws = app.capture_workspace();
    let mut fresh = App::new(None);
    fresh.apply_workspace(&ws);
    let restored = egui::Context::default();
    set_sidebar_collapsed(&restored, fresh.ui.prefs.sidebar_collapsed);
    assert!(!showing_objects(&restored, Step::Design));
    assert!(showing_objects(&restored, Step::Operations));
    choose(&restored, Step::Design, true);
    choose(&restored, Step::Operations, false);
    assert_eq!(sidebar_collapsed(&restored), ["clamps"]);
}

impl App {
    /// Explicit row selection follows the geometry of the chosen operations.
    /// Picking geometry itself never calls this or changes the inspector subject; clicking a toolpath does ([`App::pick_toolpath`]).
    fn pick_operation(&mut self, id: OperationId, add: bool) {
        self.canvas.tab_edit = None;
        let d = self.doc.data();
        let selected = &mut self.ui.op_sel;
        if !add && self.ui.step == Step::Operations && d.act == Some(id) && selected.len() <= 1 {
            selected.clear();
            self.doc.set_active_op(None);
            self.ui.inspector = None;
            return;
        }
        if add && selected.is_empty() && self.ui.step == Step::Operations {
            selected.extend(d.act);
        }
        *selected = crate::multiopui::click(selected, id, add);
        let active = if selected.contains(&id) {
            Some(id)
        } else {
            selected.first().copied()
        };
        let geometry = d
            .loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.loops))
            .filter(|l| {
                d.ops
                    .iter()
                    .any(|o| selected.contains(&o.id) && d.op_cuts(o, l))
            })
            .map(|l| l.id)
            .collect();
        self.doc.set_selection(geometry);
        self.doc.set_active_op(active);
        self.ui.show_operations();
    }

    /// A click at `p` on a toolpath in Operations selects its operation as its row does, and shows the row. False when the click is
    /// not on a toolpath that is shown, is on a shape's outline (`selection::shape_or_cut`), or adds to shapes that are being picked.
    pub(crate) fn pick_toolpath(&mut self, p: [f64; 2], tol: f64, add: bool) -> bool {
        if self.ui.step != Step::Operations || !crate::canvas::toolpath_shown(self) {
            return false;
        }
        let open = self.doc.data().act.is_some() || !self.ui.op_sel.is_empty();
        // Shift adds to the shapes that are being picked: an operation would take their place
        if add && !open && !self.doc.selection().is_empty() {
            return false;
        }
        let Some((id, cut)) = self.cut_at(p, tol) else {
            return false;
        };
        let placed = self.instance_snap_shapes(&Default::default());
        let d = self.doc.data();
        let outline = d
            .loops
            .iter()
            .filter(|l| !d.shape_hidden(l))
            .chain(placed.iter())
            .map(|l| patiocnc_core::shapes::dist_to_loop(l, p))
            .fold(f64::INFINITY, f64::min);
        // a sixth of the pick distance is a pixel
        let pick = patiocnc_core::selection::shape_or_cut(outline, cut, tol / 6.0, open);
        if pick == patiocnc_core::selection::ShapeOrCut::Shape {
            return false;
        }
        // a click on the row of the one selected operation closes it; a click on its toolpath keeps it
        if add || d.act != Some(id) || self.ui.op_sel.len() > 1 {
            self.pick_operation(id, add);
        }
        self.ui.op_reveal = Some(id);
        true
    }

    /// The operation of the toolpath at `p` on the drawing, and how far its cut is. Only the one shown alone, if there is one.
    fn cut_at(&self, p: [f64; 2], tol: f64) -> Option<(OperationId, f64)> {
        let tp = &self.tp.state;
        let d = self.doc.data();
        // the project as it was when the toolpath was made: it may have changed since
        let from = tp.out_from.as_deref().unwrap_or(d);
        let shown = |id: OperationId| {
            self.canvas.solo_op.is_none_or(|solo| solo == id) && d.ops.iter().any(|o| o.id == id)
        };
        let seen: Vec<bool> = from.ops.iter().map(|o| shown(o.id)).collect();
        let seen = |op: usize| seen.get(op).is_some_and(|&s| s);
        // each sheet's toolpath is drawn where the sheet lies
        let parts = (tp.first.iter().chain(&tp.others)).zip(self.part_places());
        let near = parts.filter_map(|(part, at)| {
            let at = at?;
            let q = [p[0] - at[0], p[1] - at[1]];
            let (op, dist) = patiocnc_core::selection::pick_cut(&part.output.moves, q, tol, seen)?;
            Some((from.ops.get(op)?.id, dist))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub(crate) fn save_operation_preset(
        &mut self,
        id: OperationId,
        p: patiocnc_core::op_presets::Preset,
    ) {
        let name = p.name.clone();
        let presets = &mut self.ui.prefs.operation_presets;
        match presets.iter_mut().find(|x| x.name == name) {
            Some(x) => *x = p,
            None => presets.push(p),
        }
        let r = patiocnc_core::commands::project::link_preset(&mut self.doc, id, name);
        self.command(r);
    }

    /// Apply a panel shortcut exactly once, including when the navigator is hidden.
    pub(crate) fn operation_shortcuts(&mut self, ctx: &egui::Context) {
        self.reconcile_operation_focus();
        if let Some(id) = self.ui.op_reveal.take() {
            choose(ctx, Step::Operations, false);
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_scroll_target"), id));
            ctx.request_repaint();
        }
        let active = self.doc.data().act;
        let in_ops = self.ui.step == Step::Operations;
        let Some(key) = self
            .ui
            .take_operation_key(in_ops && (active.is_some() || !self.ui.op_sel.is_empty()))
        else {
            return;
        };
        if key == egui::Key::Escape {
            self.doc.set_active_op(None);
            self.ui.op_sel.clear();
            self.ui.inspector = None;
            ctx.request_repaint();
        } else if let Some(id) = active {
            if let Some((widget, row)) = ctx.data(|d| {
                d.get_temp::<(egui::Id, OperationId)>(egui::Id::unique("focused_operation"))
            }) {
                if row != id && ctx.memory(|m| m.has_focus(widget)) {
                    return;
                }
            }
            let d = self.doc.data();
            let Some(i) = d.ops.iter().position(|o| o.id == id) else {
                return;
            };
            let up = key == egui::Key::ArrowUp;
            if patiocnc_core::why::move_op(i, d.ops.len(), up).is_none() {
                self.order_operation(ctx, id, if up { -1 } else { 1 });
            }
        }
    }

    fn order_operation(&mut self, ctx: &egui::Context, id: OperationId, by: i32) {
        self.operation_intent(
            ctx,
            id,
            patiocnc_core::commands::panel::Intent::ShiftOperation(id, by),
        );
    }

    fn operation_intent(
        &mut self,
        ctx: &egui::Context,
        id: OperationId,
        intent: patiocnc_core::commands::panel::Intent,
    ) {
        let r = patiocnc_core::commands::panel::apply(&mut self.doc, &intent);
        self.command(r);
        if self.doc.data().ops.iter().any(|o| o.id == id) {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_scroll_target"), id));
        } else {
            self.ui.op_sel.remove(&id);
            if self.canvas.solo_op == Some(id) {
                self.canvas.solo_op = None;
            }
            // keep the active operation when it survived the delete; move it only off a removed one
            let act = self.doc.data().act;
            if act.is_none_or(|a| !self.ui.op_sel.contains(&a)) {
                if let Some(&next) = self.ui.op_sel.first() {
                    self.doc.set_active_op(Some(next));
                }
            }
        }
        ctx.request_repaint();
    }

    fn operation_eye(&mut self, id: OperationId, only: bool) {
        if !only {
            self.doc.toggle_hidden_op(id);
            return;
        }
        let d = self.doc.data();
        let others: Vec<_> = d.ops.iter().map(|o| o.id).filter(|&x| x != id).collect();
        let restore = others.iter().all(|x| d.hidden_ops.contains(x));
        self.doc
            .set_hidden_ops(if restore { Vec::new() } else { others });
    }
}
