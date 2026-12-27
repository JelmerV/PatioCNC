//! The estimated time, split up: where it goes, operation by operation. Opens from the time in the status bar.
use crate::app::{fmt_time, Document, Toolpaths};
use eframe::egui::{self, Color32, Sense, Vec2};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::toolpath::Timing;

/// The time of the main program and of the plug pieces together, per operation (the pieces keep the project's operation numbers).
pub fn total_timing(tp: &mut Toolpaths, doc: &Document) -> Option<Timing> {
    tp.total_timing(doc.data().ops.len())
}

pub fn window(
    ctx: &egui::Context,
    doc: &Document,
    tp: &mut Toolpaths,
    dark: bool,
    open: &mut bool,
) {
    if !*open {
        return;
    }
    let n = tp.made_ops(doc.data()).len();
    let Some(t) = tp.total_timing(n) else {
        return;
    };
    // a toolpath that is made again keeps its times, faint, each beside the operation it is of and not the one in its place now
    let (made, now) = (tp.made_ops(doc.data()), &doc.data().ops);
    let old = tp.gen_stale();
    let mut close = false;
    egui::Window::new("Estimated time").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Estimated time", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(520.0);
        if crate::csd::dialog_header(ui, tr("Estimated time"), true) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
            ui.add_space(8.0);
            let sum: f64 = t.ops.iter().map(|o| o.total()).sum::<f64>() + t.waits;
            let widest = t.ops.iter().map(|o| o.total()).fold(t.waits, f64::max).max(1e-9);
            let (name_w, bar_w, time_w, pct_w) = (190.0_f32, 130.0_f32, 118.0_f32, 40.0_f32);
            let weak = ui.visuals().weak_text_color();
            let time = |v: f64| {
                let text = egui::RichText::new(fmt_time(v)).monospace();
                if old { text.color(weak) } else { text }
            };
            let pct = |v: f64| if sum > 0.0 { let p = v / sum * 100.0; if p > 0.0 && p < 1.0 { "<1%".to_string() } else { format!("{:.0}%", p) } } else { String::new() };
            egui::Grid::new("time_grid").num_columns(4).spacing([10.0, 7.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, dot: Color32, name: String, cut: f64, travel: f64, tip: &str| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, dot);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(name_w - 16.0, 20.0), Sense::hover());
                        let g = ui.painter().layout_no_wrap(name, egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
                        ui.painter().with_clip_rect(r).galley(egui::pos2(r.min.x, r.center().y - g.size().y / 2.0), g, ui.visuals().text_color());
                    });
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(bar_w, 14.0), Sense::hover());
                    ui.painter().rect_filled(r, crate::theme::radius::S, ui.visuals().faint_bg_color);
                    let (wc, wt) = ((cut / widest) as f32 * bar_w, (travel / widest) as f32 * bar_w);
                    let mid = egui::pos2(r.min.x + wc, r.min.y);
                    if wc > 0.0 { ui.painter().rect_filled(egui::Rect::from_min_max(r.min, egui::pos2(mid.x, r.max.y)), crate::theme::radius::S, dot); }
                    if wt > 0.0 { ui.painter().rect_filled(egui::Rect::from_min_max(mid, egui::pos2((mid.x + wt).min(r.max.x), r.max.y)), crate::theme::radius::S, dot.gamma_multiply(0.45)); }
                    resp.on_hover_text(tip);
                    ui.add_sized([time_w, 20.0], egui::Label::new(time(cut + travel)));
                    ui.allocate_ui_with_layout(Vec2::new(pct_w, 20.0), egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(pct(cut + travel)).color(weak)));
                    ui.end_row();
                };
                for (i, o) in t.ops.iter().enumerate() {
                    let place = made.get(i).and_then(|o| now.iter().position(|x| x.id == o.id));
                    let (dot, name) = match place {
                        Some(k) => (crate::theme::op_color(k, dark), format!("{} · {}", k + 1, crate::panels::operation_name(&now[k]))),
                        None => (weak, made.get(i).map_or(String::new(), crate::panels::operation_name)),
                    };
                    let tip = tr_f("cutting {cut} · moving between cuts {travel}", &[("cut", &fmt_time(o.cut)), ("travel", &fmt_time(o.travel))]);
                    row(ui, dot, name, o.cut, o.travel, &tip);
                }
                if t.waits > 0.0 {
                    row(ui, ui.visuals().weak_text_color(), tr("Waiting for the spindle").into(), t.waits, 0.0, tr("The program waits after the spindle starts or changes speed (machine settings: Spindle wait)"));
                }
                // the total in the same columns, so the times line up
                ui.label(egui::RichText::new(tr("Total")).strong());
                let (r, _) = ui.allocate_exact_size(Vec2::new(bar_w, 14.0), Sense::hover());
                if old {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, tr("Updating…"), font, weak);
                }
                ui.painter().hline(r.x_range(), r.center().y - 7.0 - 4.0, egui::Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color));
                ui.add_sized([time_w, 20.0], egui::Label::new(if old { time(sum) } else { time(sum).strong() }));
                ui.label("");
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(tr("Solid: cutting. Faded: moving between cuts (rapids, plunges, retracts). Pauses for you (M0) and tool changes by hand take no time here. Includes the machine's time correction, and the plug pieces.")).small().weak()).wrap());
            ui.add_space(6.0);
        });
    }));
    if close {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    /// The rows of the window: what each is called and its time.
    fn rows(a: &mut App) -> Vec<(String, String)> {
        let ctx = egui::Context::default();
        let mut texts = vec![];
        for _ in 0..3 {
            let out = crate::headless::run_ui(&ctx, Default::default(), |_| {
                window(&ctx, &a.doc, &mut a.tp, false, &mut true);
            });
            let of = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            };
            texts = out.shapes.iter().filter_map(of).collect();
        }
        let at = texts.iter().enumerate();
        at.filter(|(_, t)| t.contains(" · "))
            .map(|(i, t)| (t.clone(), texts[i + 1].clone()))
            .collect()
    }

    /// The times of a program go by the places its operations had. While it is made again each stays beside its own operation.
    #[test]
    fn a_time_stays_beside_its_operation_when_the_order_changes() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.regenerate();
        let made = rows(&mut a);
        assert_eq!(made.len(), 2, "{made:?}");
        assert_ne!(made[0].1, made[1].1, "{made:?}");
        let kind = |r: &(String, String)| r.0.split(" · ").nth(1).unwrap().to_owned();
        a.edit(None, |d| d.ops.reverse());
        assert!(a.gen_stale());
        let now = rows(&mut a);
        for (before, after) in made.iter().zip(&now) {
            assert_eq!((kind(before), &before.1), (kind(after), &after.1));
        }
        assert!(now[0].0.starts_with("2 · ") && now[1].0.starts_with("1 · "));
        // one that is new has no time yet, and one that is gone keeps its name
        a.edit(None, |d| {
            let mut new = d.ops[0].clone();
            new.id = d.new_operation_id();
            d.ops[1] = new;
        });
        let now = rows(&mut a);
        assert_eq!(now.len(), 1, "{now:?}");
        assert_eq!((kind(&made[1]), &made[1].1), (kind(&now[0]), &now[0].1));
    }
}
