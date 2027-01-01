//! The operation navigator reads a snapshot and applies one row gesture after layout.
use super::*;
use crate::app::fmt_time;
use crate::csd::ShowFollowing;
use crate::icons::Icon;
use crate::panels::{clean, operation_name, opstate};
use crate::theme::{self, button, space};
use egui::{pos2, vec2, Align2, Rect, TextStyle};
use patiocnc_core::commands::{panel::Intent, project};
use patiocnc_core::i18n::{tr_f, tr_n};
use patiocnc_core::op_presets::Preset;
use patiocnc_core::opstate::OpState;
use std::collections::BTreeSet;

// Chamfer stores width in the depth field. A missing preview leaves
// only the labelled width available, never an inferred cutting depth.
fn row_depth(
    d: &patiocnc_core::model::ProjectData,
    p: &patiocnc_core::model::OpParams,
    tool: Option<&patiocnc_core::model::Tool>,
    stock_t: f64,
) -> Option<f64> {
    if patiocnc_core::opkind::shows(p.kind, patiocnc_core::opkind::Setting::ChamferSide, p) {
        return patiocnc_core::toolpath::chamfer_preview(tool?, p.depth, p.overrun, stock_t)
            .map(|cut| cut.depth);
    }
    Some(if patiocnc_core::opkind::depth_follows_model(p) {
        patiocnc_core::toolpath::relief_depth(d, p)
    } else {
        p.effective_depth(stock_t)
    })
}

/// Where an operation cuts, seen from the active sheet.
#[derive(Clone, Copy)]
struct Here<'a> {
    cuts: &'a patiocnc_core::sheets::Cuts,
    /// On the active sheet.
    cut: bool,
}

enum Gesture {
    Pick(bool),
    Eye(bool),
    Solo,
    Edit,
    Move(i32),
    Duplicate,
    Delete,
    Save(Box<Preset>),
    Drop(usize),
}

/// The operations that cut a selected shape, kept until the data or the selection changes: a row pick selects the
/// operation's whole geometry, and asking every operation about every selected loop each frame grows with both.
fn linked_ops(
    ui: &Ui,
    d: &patiocnc_core::model::ProjectData,
    edit_ver: u64,
    sel: &patiocnc_core::selection::Selection,
) -> std::sync::Arc<BTreeSet<OperationId>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    sel.hash(&mut h);
    let key = (edit_ver, h.finish());
    let cid = egui::Id::unique("op_linked_memo");
    if let Some((k, set)) =
        ui.data(|x| x.get_temp::<((u64, u64), std::sync::Arc<BTreeSet<OperationId>>)>(cid))
    {
        if k == key {
            return set;
        }
    }
    let set: std::sync::Arc<BTreeSet<OperationId>> = std::sync::Arc::new(if sel.is_empty() {
        BTreeSet::new()
    } else {
        d.loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.loops))
            .filter(|l| sel.contains(&l.id))
            .flat_map(|l| d.cut_by(l))
            .collect()
    });
    ui.data_mut(|x| x.insert_temp(cid, (key, std::sync::Arc::clone(&set))));
    set
}

/// The line under the list: how many operations and cutters, and the time they take, which goes on a line of its own where the panel
/// is too narrow for the words of the language.
pub(super) fn totals(
    ui: &Ui,
    d: &patiocnc_core::model::ProjectData,
    time: &str,
) -> std::sync::Arc<egui::Galley> {
    let of = |o: &patiocnc_core::model::Operation| {
        let p = &o.p;
        let all = std::iter::once(&p.tool).chain(&p.tool2).chain(&p.rest);
        all.filter(|id| !id.is_empty()).cloned().collect::<Vec<_>>()
    };
    let cutters: BTreeSet<_> = d.ops.iter().flat_map(of).collect();
    let counts = format!(
        "{} · {}",
        tr_n(d.ops.len() as u64, "{n} operation", "{n} operations"),
        tr_n(cutters.len() as u64, "{n} tool", "{n} tools")
    );
    let weak = ui.visuals().weak_text_color();
    let lay = |text: String| {
        let font = TextStyle::Small.resolve(ui.style());
        ui.painter().layout(text, font, weak, ui.available_width())
    };
    let line = lay(format!("{counts} · {time}"));
    if line.rows.len() == 1 {
        line
    } else {
        lay(format!("{counts}\n{time}"))
    }
}

impl App {
    pub(super) fn operation_rows(&mut self, ui: &mut Ui) {
        // `ui.collapsed` holds folds asked for by a restored workspace or a screenshot scene: fold those operations' sections
        if !self.ui.collapsed.is_empty() {
            let ids = std::mem::take(&mut self.ui.collapsed);
            crate::panels::project::cards::fold_all(ui.ctx(), ids.into_iter(), true);
        }
        if self.doc.data().ops.is_empty() {
            let d = self.doc.data();
            // not the backdrop: nothing can be cut from a picture to draw over
            let drawn = !d.loops.is_empty() || !d.instances.is_empty() || d.relief.is_some();
            let text = if self.ui.step == Step::Export {
                tr("No operations yet: add them in Operations.")
            } else if drawn {
                tr("Select the shapes, then add an operation for them.")
            } else {
                tr("Nothing is drawn yet: draw or import shapes in Design.")
            };
            theme::components::empty_state(ui, text);
            return;
        }
        let states = self.op_states();
        let cuts = self.cuts();
        let sheet = self.active_sheet();
        let several = patiocnc_core::sheets::several(self.doc.data());
        let (timing, own) = if self.gen_stale() || self.job_failed() {
            (None, None)
        } else {
            let all = crate::timeui::total_timing(&mut self.tp, &self.doc);
            let n = self.doc.data().ops.len();
            (all, self.tp.sheet_timing(n, sheet).filter(|_| several))
        };
        let preview = self.ui.step == Step::Export;
        let at = self.replayed().filter(|_| preview);
        let d = self.doc.data();
        let linked = linked_ops(ui, d, self.doc.edit_ver(), self.doc.selection());
        let scroll = ui.data_mut(|x| {
            let key = egui::Id::unique("op_scroll_target");
            let id = x.get_temp::<OperationId>(key);
            x.remove::<OperationId>(key);
            id
        });
        let mut pending = None;
        // with several sheets the list is about the active one, and the status bar has the time of all
        let total = match timing.as_ref().map(|t| fmt_time(t.total())) {
            Some(_) if several => {
                let here = fmt_time(own.as_ref().map_or(0.0, |t| t.total()));
                tr_f("this sheet: {time}", &[("time", &here)])
            }
            Some(all) => all,
            None => "…".to_owned(),
        };
        let totals = totals(ui, d, &total);
        let on = patiocnc_core::sheets::index_of(d, sheet).unwrap_or(0);
        let shown = if several {
            own.as_ref()
        } else {
            timing.as_ref()
        };
        // worked out, and nothing is cut from this sheet
        let bare = several && timing.is_some() && own.is_none();
        let footer = totals.size().y + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical()
            .id_salt("navigator_operations")
            .max_height((ui.available_height() - footer).max(button::LARGE))
            .auto_shrink([false, false])
            .show_following(ui, |ui| {
                ui.spacing_mut().item_spacing.y = space::XXS;
                let mut rows = Vec::with_capacity(d.ops.len());
                for (i, op) in d.ops.iter().enumerate() {
                    let time = (shown.and_then(|t| t.ops.get(i))).map(|t| t.total());
                    let time = time.or(bare.then_some(0.0));
                    let here = Here {
                        cuts: &cuts,
                        cut: cuts.on(i, on),
                    };
                    let (rect, gesture) = ui
                        .push_id(op.id, |ui| {
                            let marked = if preview {
                                at == Some(op.id)
                            } else {
                                linked.contains(&op.id)
                            };
                            self.operation_row(ui, i, states[i], time, marked, here)
                        })
                        .inner;
                    rows.push((op.id, rect));
                    if scroll == Some(op.id) {
                        ui.scroll_to_rect(rect, None);
                    }
                    if let Some(action) = gesture {
                        pending = Some((op.id, action));
                    }
                }
                if let Some((id, slot)) = crate::opdrag::finish(ui, &rows).filter(|_| !preview) {
                    pending = Some((id, Gesture::Drop(slot)));
                }
                #[cfg(test)]
                {
                    let clip = ui.clip_rect();
                    ui.data_mut(|d| d.insert_temp(egui::Id::unique("test_op_rows"), (rows, clip)));
                }
            });
        ui.label(totals);
        if let Some((id, action)) = pending {
            self.apply_row_action(ui.ctx(), id, action);
        }
    }

    fn apply_row_action(&mut self, ctx: &egui::Context, id: OperationId, action: Gesture) {
        match action {
            Gesture::Pick(_) if self.ui.step == Step::Export => self.ui.v3.go_to_operation(id),
            Gesture::Pick(add) => {
                // the inspector shows the operation again: a second click lets it go
                let only = self.ui.op_sel.len() <= 1 && self.doc.data().act == Some(id);
                if self.leave_tool() && only && !add {
                    self.ui.show_operations();
                } else {
                    self.pick_operation(id, add)
                }
            }
            Gesture::Edit => self.inspect_operation(ctx, id),
            Gesture::Eye(only) => self.operation_eye(id, only),
            Gesture::Solo => self.canvas.solo_op = (self.canvas.solo_op != Some(id)).then_some(id),
            Gesture::Move(by) => self.order_operation(ctx, id, by),
            Gesture::Drop(slot) => {
                self.operation_intent(ctx, id, Intent::ReorderOperation(id, slot))
            }
            Gesture::Delete => self.operation_intent(ctx, id, Intent::RemoveOperation(id)),
            Gesture::Save(p) => self.save_operation_preset(id, *p),
            Gesture::Duplicate => {
                let r = project::duplicate_operation(&mut self.doc, id);
                if let Some(new_id) = self.command(r).flatten() {
                    self.inspect_operation(ctx, new_id);
                }
            }
        }
        ctx.request_repaint();
    }

    /// The operation the replay is at. The steps of the replay can still be of the program before the one on hand: then none.
    pub(super) fn replayed(&self) -> Option<OperationId> {
        let current = self.ui.v3.ver == self.tp.state.out_ver;
        self.ui.v3.operation().filter(|_| current)
    }

    /// The commands of the operation the list marks: the one being edited, in Preview the one being replayed.
    pub(super) fn marked_operation_menu(&mut self, ui: &mut Ui) {
        let d = self.doc.data();
        let marked = if self.ui.step == Step::Export {
            self.replayed()
        } else {
            d.act
        };
        let Some(index) = d.ops.iter().position(|op| Some(op.id) == marked) else {
            return;
        };
        let id = d.ops[index].id;
        let menu = crate::widgets::menu_button(ui, "…", |ui| {
            let trap = crate::csd::card_begin(ui, "row_commands");
            let action = self.row_menu(ui, index);
            crate::csd::card_end(ui, trap);
            action
        });
        if menu.inner.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            menu.response.request_focus();
        }
        #[cfg(test)]
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::unique("test_operation_menu"), menu.response.id)
        });
        menu.response.on_hover_text(format!(
            "{} · {}",
            tr("Operation"),
            operation_name(&d.ops[index])
        ));
        if let Some(action) = menu.inner.flatten() {
            self.apply_row_action(ui.ctx(), id, action);
        }
    }

    fn row_menu(&self, ui: &mut Ui, index: usize) -> Option<Gesture> {
        let d = self.doc.data();
        let op = &d.ops[index];
        let mut chosen = None;
        if self.ui.step == Step::Export {
            let edit = ui.button(tr("Edit in Operations"));
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::unique("test_operation_edit"), edit.id));
            if edit.clicked() {
                ui.close();
                chosen = Some(Gesture::Edit);
            }
            return self.solo_entry(ui, op.id).or(chosen);
        }
        for (up, label, key) in [
            (true, tr("Move up (runs earlier)"), "Alt+↑"),
            (false, tr("Move down (runs later)"), "Alt+↓"),
        ] {
            let why = patiocnc_core::why::move_op(index, d.ops.len(), up).map(tr);
            let direction = if up { Icon::Up } else { Icon::Down };
            let arrow = egui::Atom::paint(vec2(16., 16.), move |ui, args| {
                crate::icons::paint_icon(
                    ui.painter(),
                    direction,
                    args.rect.center(),
                    args.fallback_text_color,
                    theme::icon::SMALL,
                );
            });
            if ui
                .add_enabled(
                    why.is_none(),
                    egui::Button::new((arrow, label)).shortcut_text(key),
                )
                .on_disabled_hover_text(why.unwrap_or_default())
                .clicked()
            {
                chosen = Some(Gesture::Move(if up { -1 } else { 1 }));
            }
        }
        let why = project::duplicate_operation_why(op.p.kind);
        let duplicate = ui
            .add_enabled(why.is_none(), egui::Button::new(tr("Duplicate")))
            .on_disabled_hover_text(why.unwrap_or_default());
        #[cfg(test)]
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::unique("test_operation_duplicate"), duplicate.id)
        });
        if duplicate.clicked() {
            chosen = Some(Gesture::Duplicate);
        }
        if let Some(p) = crate::presetui::save_menu(ui, op, d) {
            chosen = Some(Gesture::Save(Box::new(p)));
        }
        chosen = self.solo_entry(ui, op.id).or(chosen);
        ui.separator();
        let delete = ui.button(tr("Delete operation"));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::unique("test_operation_delete"), delete.id));
        if delete.clicked() {
            chosen = Some(Gesture::Delete);
        }
        if chosen.is_some() {
            ui.close();
        }
        chosen
    }

    fn solo_entry(&self, ui: &mut Ui, id: OperationId) -> Option<Gesture> {
        let label = if self.canvas.solo_op == Some(id) {
            tr("Exit Solo")
        } else {
            tr("Solo this operation in 2D and 3D; click again to show all")
        };
        ui.button(label).clicked().then(|| {
            ui.close();
            Gesture::Solo
        })
    }

    fn operation_row(
        &self,
        ui: &mut Ui,
        i: usize,
        state: OpState,
        minutes: Option<f64>,
        marked: bool,
        here: Here<'_>,
    ) -> (Rect, Option<Gesture>) {
        let d = self.doc.data();
        let o = &d.ops[i];
        let id = o.id;
        let h1 = ui.text_style_height(&TextStyle::Body);
        let h2 = ui.text_style_height(&TextStyle::Small);
        let h = (h1 + h2 + space::XS).max(button::LARGE);
        let sense = match self.ui.step {
            Step::Export => egui::Sense::click(),
            _ => egui::Sense::click_and_drag(),
        };
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
        crate::opdrag::follow(ui, &response, id);
        let active =
            self.ui.step == Step::Operations && (d.act == Some(id) || self.ui.op_sel.contains(&id));
        let hidden = d.hidden_ops.contains(&id);
        let hovered = response.hovered();
        if hovered {
            crate::hoverlink::operation(ui.ctx(), Some(id));
        }
        let k = theme::tokens(ui.ctx());
        let fill = if active {
            theme::components::tint(k.surface_raised, k.selection_bg, 0.18)
        } else if hovered {
            k.control_hover
        } else {
            k.surface_raised
        };
        let p = ui.painter_at(r);
        p.rect_filled(r, theme::radius::S, fill);
        if active || marked || crate::hoverlink::active(ui.ctx(), id) {
            let stroke = if active {
                egui::Stroke::new(theme::stroke::FOCUS, k.focus)
            } else {
                egui::Stroke::new(theme::stroke::HAIRLINE, k.line_strong)
            };
            p.rect_stroke(r, theme::radius::S, stroke, egui::StrokeKind::Inside);
        }
        if i > 0 && o.p.tool != d.ops[i - 1].p.tool {
            ui.painter().hline(
                r.x_range(),
                r.top() - space::XXS / 2.,
                egui::Stroke::new(theme::stroke::HAIRLINE, k.line_strong),
            );
        }
        let grip = Rect::from_min_size(r.min, vec2(button::SMALL, h));
        let y1 = r.center().y - h2 / 2.;
        let y2 = r.center().y + h1 / 2.;
        p.circle_filled(
            pos2(grip.center().x, y1),
            space::XS,
            theme::op_color(i, self.ui.theme.dark),
        );
        crate::icons::paint_icon(
            &p,
            crate::icons::kind_icon(o.p.kind),
            pos2(grip.center().x, y2),
            k.text_primary,
            theme::icon::INLINE,
        );
        let eye = Rect::from_center_size(
            pos2(r.right() - button::MEDIUM / 2., r.center().y),
            vec2(button::SMALL, button::SMALL),
        );
        let mut action = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(eye), |ui| {
            let tip = if hidden {tr("Hidden in the 3D preview only: it is still exported. Click to show it (Alt-click: show only this one)")} else {tr("Shown in the 3D preview. Click to hide it (Alt-click: show only this one)")};
            let toggle = crate::icons::row_toggle_button(
                ui, if hidden { Icon::EyeOff } else { Icon::Eye }, false, false, tip,
            );
            if toggle.clicked() {
                action = Some(Gesture::Eye(ui.input(|x| x.modifiers.alt)));
            }
            // Floating panels render after shortcuts, so remember which operation
            // owns the focused widget and check its ID when consuming a key.
            for widget in [&response, &toggle] {
                if widget.has_focus() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::unique("focused_operation"), (widget.id, id)));
                }
            }
        });
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::unique(("test_op_row", id)), response.id));
        // Keep every slot, grip and Tab stop for scrolling and drag-and-drop.
        // Clipped rows need no text layout, cutter lookup or depth calculation.
        if !ui.is_rect_visible(r) && !response.clicked() && !response.context_menu_opened() {
            return (r, action);
        }
        let body = TextStyle::Body.resolve(ui.style());
        let small = TextStyle::Small.resolve(ui.style());
        let time = minutes.map(fmt_time);
        let time = match (&time, here.cut) {
            (Some(t), true) => t.as_str(),
            (None, true) => "…",
            (_, false) => "",
        };
        let title = format!("{}. {}", i + 1, operation_name(o));
        let ink = if !here.cut || hidden && self.ui.shows_3d() {
            ui.visuals().weak_text_color()
        } else {
            k.text_primary
        };
        let x = grip.right() + space::XXS;
        let end = eye.left() - space::XXS;
        let room = end - x;
        let time_g = p.layout_no_wrap(time.into(), small.clone(), ui.visuals().weak_text_color());
        let time_x = end - time_g.size().x;
        p.galley(
            pos2(time_x, y1 - time_g.size().y / 2.),
            time_g,
            k.text_primary,
        );
        let name = crate::panels::elide(ui, &title, (time_x - x - space::XS).max(0.));
        p.text(pos2(x, y1), Align2::LEFT_CENTER, name, body, ink);
        let mut badge = opstate::of_state(state);
        let away = tr("Not on this sheet");
        // what is wrong with it is said first
        let away_said = !here.cut && matches!(state, OpState::UpToDate | OpState::Updating);
        if away_said {
            badge = opstate::Badge {
                sign: opstate::Sign::Nothing,
                word: away.to_owned(),
                tip: badge.tip,
            };
        }
        let tip = badge.tip.clone();
        let tool = d.tools.iter().find(|t| t.id == o.p.tool);
        let short = tool
            .map(|t| format!("Ø{}", patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true)))
            .unwrap_or_else(|| tr("no tool").into());
        let mut depths: Vec<String> = Vec::new();
        for t in here.cuts.thicknesses(d, i) {
            let text = match row_depth(d, &o.p, tool, t) {
                Some(depth) => fmt_len(ui, depth),
                None => format!("{} {}", tr("Width"), fmt_len(ui, o.p.depth)),
            };
            if !depths.contains(&text) {
                depths.push(text);
            }
        }
        let depth = depths.join(", ");
        let summary = format!("{short} · {depth}");
        let measure = |b: &opstate::Badge| opstate::width(ui, std::slice::from_ref(b), &small, 1);
        let sub = ui.visuals().weak_text_color();
        let g = p.layout_no_wrap(summary, small.clone(), sub);
        if measure(&badge) + space::XS + g.size().x > room
            && matches!(state, OpState::NothingToCut { .. })
        {
            badge.word = state.label().to_owned();
        }
        let abbreviation = |s: &str, w: f32| crate::panels::elide(ui, s, w.max(0.));
        // that it is not cut here says more than its tool: only the depth keeps its place
        let depth_g = p.layout_no_wrap(depth.clone(), small.clone(), sub);
        let most = match away_said {
            true => (room - depth_g.size().x - 2. * space::XS).max(room * 0.55),
            false => room * 0.55,
        };
        if measure(&badge) > most {
            badge.word = abbreviation(&badge.word, most - button::SMALL);
        }
        let width = measure(&badge);
        let bx = end - width;
        let available = bx - space::XXS - x;
        // Never clip digits off a depth. If the combination is too wide, shorten
        // the cutter and keep the unabridged specification in the tooltip.
        let g = if g.size().x > available {
            let short = abbreviation(&short, available - depth_g.size().x - space::M);
            if depth_g.size().x + space::M + small.size < available {
                p.layout_no_wrap(format!("{short}  {depth}"), small.clone(), sub)
            } else if depth_g.size().x <= available {
                depth_g
            } else {
                p.layout_no_wrap("…".into(), small.clone(), sub)
            }
        } else {
            g
        };
        let clip = p.with_clip_rect(Rect::from_min_max(
            pos2(x, r.top()),
            pos2(bx - space::XXS, r.bottom()),
        ));
        clip.galley(pos2(x, y2 - g.size().y / 2.), g, sub);
        opstate::paint(
            ui,
            &p,
            pos2(bx, y2),
            width,
            std::slice::from_ref(&badge),
            &small,
        );
        let tool = tool
            .map(|t| clean(&t.name))
            .unwrap_or_else(|| tr("no tool").into());
        let time = if here.cut { time } else { away };
        let details = format!(
            "{title} · {}\n{tool} · {depth} · {time}\n{tip}",
            o.p.kind.label()
        );
        let help = if self.ui.step == Step::Export {
            tr("Click to move the replay to where this operation starts.").to_owned()
        } else {
            let toggle = if active {
                tr("Hide the settings")
            } else {
                tr("Show the settings")
            };
            format!("{toggle} · {}", tr("Click to open or close this operation and select its shapes in the drawing. Ctrl+click or Shift+click more operations to edit their shared settings together."))
        };
        let help = match self.ui.step {
            Step::Export => help,
            _ => format!("{help}\n{}", tr("Drag to reorder operation")),
        };
        let help = crate::shortcuts::platform(&help);
        let response = response.on_hover_text(format!("{details}\n\n{help}"));
        crate::widgets::context_menu(&response, |ui| {
            if let Some(a) = self.row_menu(ui, i) {
                action = Some(a);
            }
        });
        if response.clicked() && action.is_none() {
            let adding = |m: &egui::Modifiers| m.ctrl || m.command || m.shift;
            let add = ui.input(|x| adding(&x.modifiers) || x.events.iter().any(|e| matches!(e,egui::Event::PointerButton{modifiers,..} if adding(modifiers))));
            action = Some(Gesture::Pick(add));
        }
        (r, action)
    }
}

#[test]
fn chamfer_rows_report_tip_depth_and_never_substitute_width() {
    let mut d = patiocnc_core::shapes::blank_project().data;
    d.stock.t = 18.;
    let mut tool = d.tools[0].clone();
    tool.shape = "vbit".into();
    tool.angle = 60.;
    tool.dia = 10.;
    let mut p = patiocnc_core::shapes::default_op_params(&tool.id);
    p.kind = patiocnc_core::opkind::OpKind::Chamfer;
    p.depth = 1.;
    p.overrun = Some(0.);
    let tip = row_depth(&d, &p, Some(&tool), d.stock.t);
    assert!(tip.is_some_and(|depth| depth > p.depth));
    assert_eq!(row_depth(&d, &p, None, d.stock.t), None);

    let mut cut = patiocnc_core::shapes::default_op_params(&tool.id);
    cut.kind = patiocnc_core::opkind::OpKind::Outside;
    cut.depth = 4.0;
    cut.through = true;
    cut.through_offset = Some(0.5);
    assert_eq!(row_depth(&d, &cut, Some(&tool), d.stock.t), Some(18.5));
}
