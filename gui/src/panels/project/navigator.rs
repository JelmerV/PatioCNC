//! The job card and the two project views. Each step remembers which section
//! gave way through its existing per-project collapsed sections.
use crate::app::{actions::ActionId, App, Step};
use crate::csd::ShowFollowing;
use crate::widgets::{fmt_len, set_sidebar_collapsed, sidebar_collapsed};
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::OperationId;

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

impl App {
    pub(crate) fn open_job_setup(&mut self, ctx: &egui::Context) {
        if self.ui.step != Step::Export {
            self.doc.sel_mut().clear();
            self.ui.op_sel.clear();
        }
        self.ui.inspector =
            (self.ui.step != Step::Design).then_some((self.ui.step, super::Subject::Job));
        self.ui.reveal_panel(crate::frame::Side::Right);
        let mut folded = sidebar_collapsed(ctx);
        folded.retain(|s| s != "stock" && s != "machine");
        set_sidebar_collapsed(ctx, folded);
    }

    pub(crate) fn inspect_operation(&mut self, ctx: &egui::Context, id: OperationId) {
        self.doc.set_active_op(Some(id));
        self.ui.op_sel.clear();
        self.ui.show_operations();
        self.ui.collapsed.remove(&id);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_scroll_target"), id));
    }

    fn job_card(&mut self, ui: &mut Ui) {
        let d = self.doc.data();
        let st = &d.stock;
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
        let z = if st.z_zero() == patiocnc_core::modes::ZZero::Height {
            fmt_len(ui, st.zh)
        } else {
            tr("Stock top").to_owned()
        };
        let zero = format!("XY {} · Z0 {z}", super::label_of(super::ZEROS, &st.zr));
        let w = ui.available_width();
        let name = super::elide(ui, name, w - ui.spacing().button_padding.x * 2.);
        let label = format!("{}\n{name}\n{size}\n{zero}", tr("Job setup"));
        let card = egui::Button::new(label).wrap().min_size(egui::vec2(w, 0.));
        if ui.add(card).on_hover_text(tr("Change stock")).clicked() {
            self.run_action(ui.ctx(), ActionId::Stock);
        }
    }

    /// Returns true for the existing object tree. Operation links reveal the
    /// existing operation cards without clearing the geometry selection.
    pub(super) fn navigator(&mut self, ui: &mut Ui) -> bool {
        self.job_card(ui);
        let step = self.ui.step;
        let mut objects = showing_objects(ui.ctx(), step);
        ui.horizontal_wrapped(|ui| {
            for (show, label) in [(true, tr("Objects")), (false, tr("Operations"))] {
                if ui.selectable_label(objects == show, label).clicked() {
                    objects = show;
                    choose(ui.ctx(), step, show);
                }
            }
        });
        if objects {
            return true;
        }
        ui.separator();
        let mut target = None;
        egui::ScrollArea::vertical()
            .id_salt("navigator_operations")
            .show_following(ui, |ui| {
                if self.doc.data().ops.is_empty() && ui.button(tr("+ Add operation")).clicked() {
                    self.ui.show_operations();
                }
                for (i, op) in self.doc.data().ops.iter().enumerate() {
                    let name = format!("{}. {}", i + 1, super::operation_name(op));
                    let button =
                        egui::Button::selectable(self.doc.data().act == Some(op.id), &name)
                            .truncate()
                            .min_size(egui::vec2(ui.available_width(), 0.));
                    if ui.add(button).on_hover_text(name).clicked() {
                        target = Some(op.id);
                    }
                }
            });
        if let Some(id) = target {
            self.inspect_operation(ui.ctx(), id);
        }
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
