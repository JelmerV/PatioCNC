//! The History window (Edit → History…): every undo step by name ("Resize rectangle", "Detach from Pocket"), newest first, and the steps
//! that can be redone below them. The pointer over a step previews what going back to it would change: the changes in words under the
//! list, the shapes it would touch emphasised on the canvas and where they would go back to drawn dashed. A click steps back (or
//! forward) to it, one undo step at a time, like pressing Ctrl+Z that many times.
use crate::app::{App, Scope};
use eframe::egui;
use patiocnc_core::changes;
use patiocnc_core::i18n::{tr, tr_f, tr_n};

/// What the window asked for this frame.
enum Go {
    Undo(usize),
    Redo(usize),
}

/// The preview of undoing back to a step: the changes, the shapes now that it would touch, the shapes it would bring back.
type Preview = (
    Vec<changes::Change>,
    Vec<usize>,
    Vec<patiocnc_core::model::LoopData>,
);

/// The key of a cached [`Preview`]: edit version, number of undo steps, step.
type PreviewKey = (u64, usize, usize);

thread_local! {
    /// The last preview with its key (edit version, number of undo steps, step): a hovered row is drawn every frame, and
    /// rewinding the project through the journal costs a project copy and a replay of every later step.
    static LAST: std::cell::RefCell<Option<(PreviewKey, Preview)>> = const { std::cell::RefCell::new(None) };
}

/// The preview of undoing back to undo step `i`: (the changes, the shapes now that it would touch, the shapes it would bring back).
/// Worked out once per edit version and step.
pub fn preview(app: &App, i: usize) -> Preview {
    let key = (app.doc.edit_ver(), app.doc.history().undo_len(), i);
    if let Some(p) = LAST.with_borrow(|l| {
        l.as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, p)| p.clone())
    }) {
        return p;
    }
    let p = rewound_preview(app, i);
    LAST.with_borrow_mut(|l| *l = Some((key, p.clone())));
    p
}

fn rewound_preview(app: &App, i: usize) -> Preview {
    let h = app.doc.history();
    let cur = app.doc.data();
    // going back from now to just before step i: a read-only copy rewound through the journal
    let Some(snap) = h.undo_len().checked_sub(i).and_then(|n| h.rewound(cur, n)) else {
        return (vec![], vec![], vec![]);
    };
    let ch = changes::diff(cur, &snap);
    let (now, back) = changes::affected(&snap, cur);
    let now = patiocnc_core::ids::positions(cur, &now.into_iter().collect());
    (
        ch,
        now,
        back.into_iter()
            .filter_map(|k| snap.loops.iter().find(|l| l.id == k).cloned())
            .collect(),
    )
}

impl App {
    /// Drawing steps may skip unrelated parameter edits. Keep them separate from global history.
    fn drawing_steps(&mut self, ui: &mut egui::Ui) {
        use crate::icons::Icon;
        ui.horizontal(|ui| {
            ui.label(tr("Drawing"));

            let undo_tip = match self.doc.history().next_label(Scope::Drawing, true) {
                Some(l) => tr_f(
                    "Undo drawing change: {step} (Edit menu: undo anything)",
                    &[("step", &l)],
                ),
                None => tr("Undo drawing change (Edit menu: undo anything)").to_string(),
            };
            let redo_tip = match self.doc.history().next_label(Scope::Drawing, false) {
                Some(l) => tr_f(
                    "Redo drawing change: {step} (Edit menu: redo anything)",
                    &[("step", &l)],
                ),
                None => tr("Redo drawing change (Edit menu: redo anything)").to_string(),
            };
            if crate::icons::icon_button_why(
                ui,
                Icon::Undo,
                false,
                patiocnc_core::why::drawing_step(self.doc.history(), true).map(tr),
                &undo_tip,
            )
            .clicked()
            {
                self.do_undo_drawing();
            }
            if crate::icons::icon_button_why(
                ui,
                Icon::Redo,
                false,
                patiocnc_core::why::drawing_step(self.doc.history(), false).map(tr),
                &redo_tip,
            )
            .clicked()
            {
                self.do_redo_drawing();
            }
        });
    }
}
pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.history {
        return;
    }
    let mut close = false;
    let mut go = None;
    type HistoryHover = (
        String,
        Vec<changes::Change>,
        Vec<usize>,
        Vec<patiocnc_core::model::LoopData>,
    );
    let mut hover: Option<HistoryHover> = None;
    let at = egui::pos2(
        app.canvas.canvas_right - 12.0,
        app.canvas.bars_bottom + 12.0,
    );
    egui::Window::new("History")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .pivot(egui::Align2::RIGHT_TOP)
        .current_pos(crate::csd::spot(ctx, "History", at))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(crate::csd::dialog_w(330.0));
                if crate::csd::dialog_header(ui, tr("History"), true) {
                    close = true;
                }
                app.drawing_steps(ui);
                let n_undo = app.doc.history().undo_len();
                if n_undo == 0 && app.doc.history().redo_len() == 0 {
                    ui.weak(tr(
                        "Nothing to undo yet. Each change you make is listed here by name.",
                    ));
                    return;
                }
                ui.weak(tr(
                    "Point at a step to see what undoing back to it changes; click to go there.",
                ));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            // redo steps above, greyed: the newest state is at the top, as the list reads from now backwards
                            for k in 0..app.doc.history().redo_len() {
                                let label = app.doc.history().redo_label(k);
                                let r = ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(format!("↷ {label}")).weak(),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(tr("Undone: click to redo up to this step"));
                                if r.clicked() {
                                    go = Some(Go::Redo(k));
                                }
                            }
                            let now = ui.add(
                                crate::theme::components::toggle(
                                    ui,
                                    egui::RichText::new(tr("● Now")).strong(),
                                    true,
                                )
                                .frame(false),
                            );
                            now.on_hover_text(tr("The project as it is"));
                            for i in (0..n_undo).rev() {
                                let label = app.doc.history().undo_label(i);
                                let steps = n_undo - i;
                                let r =
                                    ui.add(egui::Button::new(format!("↶ {label}")).frame(false));
                                if r.hovered() {
                                    let (ch, now, back) = preview(app, i);
                                    let title = if steps == 1 {
                                        tr_f("Undo {step}", &[("step", &label)])
                                    } else {
                                        tr_f(
                                            "Undo {n} steps, back to before {step}",
                                            &[("n", &steps), ("step", &label)],
                                        )
                                    };
                                    hover = Some((title, ch, now, back));
                                }
                                if r.clicked() {
                                    go = Some(Go::Undo(steps));
                                }
                            }
                        });
                    });
                // PATIOCNC_HISTORY_HOVER=n: the preview of the n-th step from the top, as if the pointer were on it (for screenshots)
                if hover.is_none() {
                    if let Some(k) = std::env::var("PATIOCNC_HISTORY_HOVER")
                        .ok()
                        .and_then(|v| v.parse::<usize>().ok())
                        .filter(|k| (1..=n_undo).contains(k))
                    {
                        let i = n_undo - k;
                        let label = app.doc.history().undo_label(i);
                        let (ch, now, back) = preview(app, i);
                        let title = if k == 1 {
                            tr_f("Undo {step}", &[("step", &label)])
                        } else {
                            tr_f(
                                "Undo {n} steps, back to before {step}",
                                &[("n", &k), ("step", &label)],
                            )
                        };
                        hover = Some((title, ch, now, back));
                    }
                }
                ui.separator();
                match &hover {
                    Some((title, ch, ..)) => {
                        ui.strong(title);
                        let localize =
                            |t: &str| crate::units::localize(t, app.ui.disp_in, app.ui.frac_in);
                        for c in ch.iter().take(8) {
                            ui.label(format!("• {}", localize(&c.text)));
                        }
                        if ch.len() > 8 {
                            ui.weak(tr_n(
                                (ch.len() - 8) as u64,
                                "and {n} more change",
                                "and {n} more changes",
                            ));
                        }
                        if ch.is_empty() {
                            ui.weak(tr("No visible change"));
                        }
                    }
                    None => {
                        ui.weak(match app.doc.history().next_label(Scope::All, true) {
                            Some(l) => crate::shortcuts::platform(&tr_f(
                                "Ctrl+Z undoes: {step}",
                                &[("step", &l)],
                            )),
                            None => tr("Nothing left to undo").to_string(),
                        });
                    }
                }
            }),
        );
    if let Some((_, _, now, back)) = hover {
        crate::hoverlink::loops(ctx, now);
        crate::hoverlink::ghosts(ctx, back);
    }
    if close {
        app.ui.win.history = false;
    }
    match go {
        Some(Go::Undo(n)) => {
            for _ in 0..n {
                // a refused step stops the walk: it would be refused (and reported) again every time
                let left = app.doc.history().undo_len();
                app.do_undo();
                if app.doc.history().undo_len() >= left {
                    break;
                }
            }
        }
        Some(Go::Redo(k)) => {
            let n = app.doc.history().redo_len() - k;
            for _ in 0..n {
                let left = app.doc.history().redo_len();
                app.do_redo();
                if app.doc.history().redo_len() >= left {
                    break;
                }
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    #[test]
    fn the_preview_of_a_step_lists_its_changes_and_the_shapes_it_touches() {
        let mut a = App::new(None);
        a.set_up(|d| {
            d.loops = vec![
                shapes::new_rect([0.0, 0.0], [40.0, 20.0], 0.0, None),
                shapes::new_circle([60.0, 10.0], 5.0, None),
            ]
        });
        let (rect, circle) = (a.doc.data().loops[0].id, a.doc.data().loops[1].id);
        a.edit(None, |d| {
            shapes::translate(&mut d.loops[1], 10.0, 0.0);
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_point([5.0, 5.0], None));
        });
        let point = a.doc.data().loops[2].id;
        assert_eq!(a.doc.history().undo_label(0), "Move circle");
        assert_eq!(a.doc.history().undo_label(1), "Add point");
        // back to before the move: the point goes and the circle moves back
        let (ch, now, back) = preview(&a, 0);
        assert_eq!(ch.len(), 2, "{ch:?}");
        let touched: patiocnc_core::selection::Selection = ch
            .iter()
            .flat_map(|c| c.shape.into_iter().chain(c.was))
            .collect();
        assert_eq!(
            touched,
            [circle, point]
                .into_iter()
                .collect::<patiocnc_core::selection::Selection>(),
            "{ch:?}"
        );
        assert!(!touched.contains(&rect), "the rectangle did not change");
        assert_eq!(
            now,
            patiocnc_core::ids::positions(a.doc.data(), &[circle, point].into_iter().collect())
        );
        assert_eq!(back.len(), 1);
        assert_eq!(
            back[0].id, circle,
            "the shape it would bring back is the circle"
        );
        assert_eq!(shapes::bbox(&back[0]).map(|b| b[0]), Some(55.0));
        // going there takes two undo steps
        a.ui.win.history = true;
        for _ in 0..2 {
            a.do_undo();
        }
        assert_eq!(a.doc.data().loops.len(), 2);
        assert_eq!(
            a.doc.history().redo_label(0),
            "Add point",
            "the top of the redo list is the newest state"
        );
        assert_eq!(
            a.doc.history().next_label(Scope::All, false),
            Some("Move circle"),
            "the next redo"
        );
    }
}
