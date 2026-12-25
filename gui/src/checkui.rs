//! Warnings about the toolpath: the status-bar chip, the list window and the red markers in the 3D preview.
use crate::app::App;
use crate::csd::ShowFollowing;
use eframe::egui::{self, Color32, Pos2, Stroke};
use patiocnc_core::i18n::{tr, tr_f};

pub const RED: Color32 = Color32::from_rgb(0xe0, 0x1b, 0x24);

/// "checking…" in the toolpath state of the status bar's right zone while the warnings are being worked out (the warnings
/// themselves are in `bar`). The header will own Checks (workspace decision W8, package U4a).
pub fn chip(ui: &mut egui::Ui, tp: &crate::app::Toolpaths) {
    if tp.state.output.is_some() && tp.jobs.checks_job.is_some() {
        ui.weak(tr("checking…"));
    }
}

/// The findings the toolpath warnings' notice speaks for: all but those about clamps, which have a notice of their own. They may be of
/// an older program ([`crate::app::Toolpaths::checks_current`]).
pub fn bar_findings(tp: &crate::app::Toolpaths) -> Vec<usize> {
    if tp.state.output.is_none() {
        return vec![];
    }
    (0..tp.state.checks.len())
        .filter(|&i| {
            tp.state
                .checks
                .get(i)
                .is_some_and(|f| !f.kind.about_clamps())
        })
        .collect()
}

/// The notice of the toolpath warnings (`crate::notices`): the first one in words, how many more there are, and the way to the list
/// and to the place in the 3D preview. It cannot be dismissed; it is there while the warnings are. While the program is made or checked
/// again it keeps the last warnings, says so, and leads to no place.
pub fn bar(ui: &mut egui::Ui, tp: &crate::app::Toolpaths, chrome: &mut crate::app::Chrome) {
    let col = crate::msg::colour(crate::app::Level::Warning, chrome.theme.dark);
    let ids = bar_findings(tp);
    let Some(&first) = ids.first() else { return };
    let n = tp.state.checks.len();
    let Some(f) = tp.state.checks.get(first) else {
        return;
    };
    let msg = tp.state.warning_text(first);
    let text = if ids.len() == 1 {
        msg
    } else {
        tr_f(
            "{msg} (and {n} more)",
            &[("msg", &msg), ("n", &(ids.len() - 1))],
        )
    };
    let outdated = unavailable(tp);
    let go = f.mv.is_some() && outdated.is_none();
    let (mut show, mut list) = (false, false);
    crate::notices::line(ui, |ui| {
        if ui
            .button(tr_f("List ({n})", &[("n", &n)]))
            .on_hover_text(tr("All the warnings about the toolpath"))
            .clicked()
        {
            list = true;
        }
        if ui
            .add_enabled(go, egui::Button::new(tr("Show in 3D")))
            .on_disabled_hover_text(
                outdated.unwrap_or(tr("This warning is not tied to one move of the toolpath")),
            )
            .on_hover_text(tr("Jump the 3D preview to the move"))
            .clicked()
        {
            show = true;
        }
        if let Some(word) = crate::notices::outdated(tp) {
            ui.weak(word);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(2.0);
            crate::msg::sign(ui, crate::app::Level::Warning);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(crate::widgets::localize(ui, &text)).color(col),
                )
                .wrap(),
            );
        });
    });
    if show {
        show_in_3d(tp, chrome, first);
    }
    if list {
        chrome.win.checks = !chrome.win.checks;
        if chrome.win.checks {
            chrome.check_sel = None;
        }
    }
}

/// A warning sign in the 3D preview: a small dot on the exact spot, and a red triangle with a "!" standing over it. The picked
/// warning is larger and says what it is.
pub fn marker(painter: &egui::Painter, at: Pos2, selected: bool, what: &str) {
    marker_sized(painter, at, selected, what, 1.0);
}

/// The same sign at `scale` times its size (the 2D drawing shows it smaller).
pub fn marker_sized(painter: &egui::Painter, at: Pos2, selected: bool, what: &str, scale: f32) {
    let (w, h) = if selected {
        (30.0_f32 * scale, 26.0_f32 * scale)
    } else {
        (21.0_f32 * scale, 18.0_f32 * scale)
    };
    let base = at + egui::vec2(0.0, -4.0 * scale);
    let top = base + egui::vec2(0.0, -h);
    let (l, r) = (
        base + egui::vec2(-w / 2.0, 0.0),
        base + egui::vec2(w / 2.0, 0.0),
    );
    painter.line_segment([at, base], Stroke::new(2.0_f32 * scale, Color32::WHITE));
    painter.circle_filled(at, 3.5 * scale, Color32::WHITE);
    painter.circle_filled(at, 2.2 * scale, RED);
    // a white rim first, so the sign reads on wood, shadow and the dark background alike
    let grow = |p: Pos2, dir: egui::Vec2| p + dir * 2.2 * scale;
    painter.add(egui::Shape::convex_polygon(
        vec![
            grow(top, egui::vec2(0.0, -1.0)),
            grow(r, egui::vec2(1.0, 0.6)),
            grow(l, egui::vec2(-1.0, 0.6)),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![top, r, l],
        RED,
        Stroke::new(1.0_f32, RED),
    ));
    let c = base + egui::vec2(0.0, -h * 0.38);
    let k = h / 18.0;
    painter.line_segment(
        [c + egui::vec2(0.0, -4.5 * k), c + egui::vec2(0.0, 1.2 * k)],
        Stroke::new(1.8_f32 * k.max(1.0 * scale), Color32::WHITE),
    );
    painter.circle_filled(
        c + egui::vec2(0.0, 4.2 * k),
        1.1 * k.max(1.0),
        Color32::WHITE,
    );
    if selected && !what.is_empty() {
        let g = painter.layout_no_wrap(
            what.to_string(),
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
        let rect = egui::Rect::from_min_size(
            Pos2::new(r.x + 8.0, base.y - h * 0.5 - g.size().y / 2.0 - 3.0),
            g.size() + egui::vec2(12.0, 6.0),
        );
        painter.rect_filled(rect, 5.0, Color32::from_black_alpha(190));
        painter.galley(rect.min + egui::vec2(6.0, 3.0), g, Color32::WHITE);
    }
}

/// Goes to the move of warning `i` in the 3D preview; nothing happens when the warnings are of an older program, whose moves are gone.
pub fn show_in_3d(tp: &crate::app::Toolpaths, chrome: &mut crate::app::Chrome, i: usize) {
    if !tp.checks_current() {
        return;
    }
    let Some(mv) = tp.state.checks.get(i).and_then(|f| f.mv) else {
        return;
    };
    chrome.check_sel = Some(i);
    chrome.v3.part = tp.state.checks.part(i).unwrap_or(0);
    chrome.v3.goto_mv = Some(mv);
    chrome.show_in_3d();
    chrome.v3.playing = false;
}

/// Keep the header action and the existing window in agreement, including while
/// a generation finishes with the window open. An unchecked result is never a clean one.
pub fn unavailable(tp: &crate::app::Toolpaths) -> Option<&'static str> {
    let state = &tp.state;
    if let Some(reason) = patiocnc_core::why::toolpath(
        state.output.is_some(),
        tp.gen_stale(),
        state.gen_error.as_deref(),
    ) {
        return Some(tr(reason));
    }
    if tp.jobs.checks_job.is_some() {
        return Some(tr("checking…"));
    }
    // Current output with no check running and none recorded for it: the worker died (`Poll::Lost`). Nothing
    // reruns it until the next change, so the reason must not promise a check that is on its way.
    (state.checks_ver != state.out_ver)
        .then(|| tr("The checks could not run. They run again after the next change."))
}

pub fn window(
    ctx: &egui::Context,
    doc: &mut crate::app::Document,
    tp: &crate::app::Toolpaths,
    chrome: &mut crate::app::Chrome,
) {
    if !chrome.win.checks {
        return;
    }
    let mut close = false;
    let mut show: Option<usize> = None;
    let mut goto: Option<usize> = None;
    egui::Window::new("Toolpath warnings").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Toolpath warnings", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(520.0);
        if crate::csd::dialog_header(ui, tr("Toolpath warnings"), true) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        ui.add_space(8.0);
        if let Some(reason) = unavailable(tp) {
            ui.label(reason);
        } else if tp.state.checks.is_empty() {
            ui.label(tr("Nothing found: no move goes deeper than the cutting length, through the stock at rapid speed, outside the machine or into a clamp."));
        } else {
            ui.add(egui::Label::new(egui::RichText::new(tr("The G-code is still written. These are things to look at before cutting; the cutting length and shank of each tool are in the tool manager, clamps are under Stock.")).weak()).wrap());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show_following(ui, |ui| {
                let names = tp.state.part_names();
                for (i, (_, f)) in tp.state.checks.rows().enumerate() {
                    let sel = chrome.check_sel == Some(i);
                    egui::Frame::NONE.fill(if sel { ui.visuals().selection.bg_fill.gamma_multiply(0.4) } else { Color32::TRANSPARENT })
                        .inner_margin(egui::Margin::symmetric(6, 5)).corner_radius(4.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // a collision with a clamp is an error, as in its bar; the other findings are warnings
                            crate::msg::sign(ui, if f.kind.about_clamps() { crate::app::Level::Error } else { crate::app::Level::Warning });
                            ui.label(egui::RichText::new(f.kind.title()).strong().size(19.0));
                            if let Some(name) = names.get(tp.state.checks.part(i).unwrap_or(0)).filter(|_| tp.state.of_several()) { ui.weak(name); }
                            if f.count > 1 { ui.weak(tr_f("({count} moves)", &[("count", &f.count)])); }
                        });
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(crate::widgets::localize(ui, &f.msg)).wrap());
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if f.mv.is_some() && crate::panels::dlg_button(ui, crate::icons::Icon::Fit, tr("Show in 3D"), None, None, false).on_hover_text(tr("Jump the preview to the first move that does it")).clicked() { show = Some(i); }
                            if f.op.is_some() && crate::panels::dlg_button(ui, crate::icons::Icon::ChevR, tr("Go to operation"), None, None, false).clicked() { goto = Some(i); }
                        });
                        ui.add_space(4.0);
                    });
                }
            });
        }
        ui.add_space(6.0);
        });
    }));
    if let Some(i) = show {
        show_in_3d(tp, chrome, i);
    }
    if let Some(i) = goto {
        if let Some(op) = tp.state.checks.get(i).and_then(|f| f.op) {
            if let Some(id) = doc.data().ops.get(op).map(|o| o.id) {
                chrome.focus_operation(ctx, doc, id);
            }
        }
    }
    if close {
        chrome.win.checks = false;
    }
}

/// A warning line: the painted triangle, then the text wrapped beside it, both in `col`.
pub fn warn_line(ui: &mut egui::Ui, col: Color32, text: &str) -> egui::Response {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        crate::msg::sign(ui, crate::app::Level::Warning);
        ui.add(
            egui::Label::new(egui::RichText::new(crate::widgets::localize(ui, text)).color(col))
                .wrap(),
        )
    })
    .inner
}

/// "Before you export": the warnings about the toolpath, asked once (only while there are some). Review warnings, the primary
/// action, opens the list; Export anyway goes on to the export window and remembers these warnings; Cancel goes back.
pub fn export_gate(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.export_warn {
        return;
    }
    // the program can change behind the question: warnings of the one before are neither shown nor accepted for this one
    let waiting = unavailable(&app.tp);
    let (mut close, mut review, mut go) = (false, false, false);
    egui::Window::new("Before you export").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Before you export", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(480.0));
        if crate::csd::dialog_header(ui, tr("Before you export"), true) { close = true; }
        ui.add_space(8.0);
        let n = if waiting.is_some() { 0 } else { app.tp.state.checks.len() };
        ui.add(egui::Label::new(if let Some(reason) = waiting { reason.to_string() } else if n == 0 { tr("No unresolved toolpath warnings").to_string() } else if n == 1 { tr("The toolpath has a warning:").to_string() } else { tr_f("The toolpath has {n} warnings:", &[("n", &n)]) }).wrap());
        ui.add_space(6.0);
        for (i, f) in app.tp.state.checks.findings().take(n.min(4)).enumerate() {
            ui.horizontal_top(|ui| {
                crate::msg::sign(ui, if f.kind.about_clamps() { crate::app::Level::Error } else { crate::app::Level::Warning });
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(f.kind.title()).strong());
                    ui.add(egui::Label::new(egui::RichText::new(crate::widgets::localize(ui, &app.tp.state.warning_text(i))).weak()).wrap());
                });
            });
            ui.add_space(4.0);
        }
        if n > 4 { ui.weak(tr_f("…and {n} more", &[("n", &(n - 4))])); }
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new(tr("The G-code can still be written. You will not be asked again until the warnings change.")).weak()).wrap());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // looking at the warnings is the action this window is for; writing the file without is the other way on
                if ui.add(crate::theme::components::primary(ui, tr("Review warnings"))).clicked() { review = true; }
                if ui.add_enabled(waiting.is_none(), egui::Button::new(tr("Export anyway"))).on_disabled_hover_text(waiting.unwrap_or_default()).clicked() { go = true; }
                if ui.button(tr("Cancel")).clicked() { close = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if go {
        app.ui.export_ack = app.checks_key();
        app.ui.win.export_warn = false;
        app.export_gcode_dialog();
    } else if review {
        app.ui.win.export_warn = false;
        app.ui.win.checks = true;
        app.ui.check_sel = None;
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.win.export_warn = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::checks::{Finding, Kind};

    fn app() -> App {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/outside_holes.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.start_generation();
        a.finish_generation();
        assert!(a.tp.state.output.is_some(), "{:?}", a.ui.error);
        a
    }

    fn finding(op: usize, msg: &str) -> Finding {
        Finding {
            sheet: None,
            kind: Kind::OutOfArea,
            op: Some(op),
            mv: Some(0),
            at: [0.0; 3],
            count: 1,
            msg: msg.into(),
            clamps: vec![],
        }
    }

    /// Review warnings is the primary (accent-filled) button of "Before you export", not Export anyway (audit P1-5: a person
    /// who presses the highlighted button should look at the warnings, not write past them).
    #[test]
    fn the_export_question_leads_to_the_warnings() {
        fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
                s => out.push(s.clone()),
            }
        }
        let mut a = app();
        a.tp.state
            .checks
            .set(vec![(0, finding(0, "Goes past the edge of the machine."))]);
        a.tp.state.checks_ver = a.tp.state.out_ver;
        a.ui.win.export_warn = true;
        let ctx = egui::Context::default();
        let mut last = None;
        for i in 0..8 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 1000.0),
                )),
                time: Some(0.1 * f64::from(i)),
                ..Default::default()
            };
            last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
        }
        let mut shapes = vec![];
        for c in &last.unwrap().shapes {
            walk(&c.shape, &mut shapes);
        }
        let accent = crate::theme::tokens(&ctx).selection_bg;
        let filled = |label: &str| {
            let text = shapes
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.galley.rect.translate(t.pos.to_vec2()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} is drawn"));
            shapes.iter().any(|s| {
                matches!(s, egui::Shape::Rect(r) if r.fill == accent && r.rect.contains(text.center()))
            })
        };
        assert!(
            filled(tr("Review warnings")),
            "Review warnings is the primary button"
        );
        assert!(!filled(tr("Export anyway")), "Export anyway is not");
    }

    #[test]
    fn exporting_asks_only_while_there_are_warnings_and_only_once_for_the_same_ones() {
        let mut a = app();
        // nothing found: straight to the file chooser or the split window, never the question
        a.tp.state.checks.clear();
        a.tp.state.checks_ver = a.tp.state.out_ver;
        a.export_gcode_dialog();
        assert!(!a.ui.win.export_warn);
        a.ui.win.export = false;
        // a warning: the question comes first and nothing is exported yet
        a.tp.state
            .checks
            .set(vec![(0, finding(0, "Goes past the edge of the machine."))]);
        a.tp.state.checks_ver = a.tp.state.out_ver;
        a.export_gcode_dialog();
        assert!(a.ui.win.export_warn && !a.ui.win.export);
        // "Export anyway": remembered, and the same warning does not ask again
        a.ui.export_ack = a.checks_key();
        a.ui.win.export_warn = false;
        a.export_gcode_dialog();
        assert!(!a.ui.win.export_warn);
        a.ui.win.export = false;
        // a different warning asks again
        a.tp.state.checks.set(vec![
            (0, finding(0, "Goes past the edge of the machine.")),
            (0, finding(0, "Another one.")),
        ]);
        a.export_gcode_dialog();
        assert!(a.ui.win.export_warn);
        // warnings from an older toolpath do not count
        a.ui.win.export_warn = false;
        a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_sub(1);
        a.export_gcode_dialog();
        assert!(!a.ui.win.export_warn);
    }

    fn settled(a: &mut App) {
        a.start_generation();
        a.finish_generation();
        for _ in 0..600 {
            if !a.poll_checks() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn the_generators_warnings_join_the_list_and_a_repeat_of_a_check_is_left_out() {
        let mut a = app();
        let stock_t = a.doc.data().stock.t;
        a.edit(None, |d| {
            d.ops[0].p.depth = stock_t + 4.0;
            // a cutter that reaches: with no cutting length set, a cut past three diameters also asks about the flutes
            for t in d.tools.iter_mut() {
                t.flute = 30.0;
            }
        });
        settled(&mut a);
        let out = a.tp.state.output.clone().unwrap();
        assert!(
            out.notes
                .iter()
                .any(|n| n.starts_with("⚠ ") && n.contains("depth exceeds stock thickness")),
            "the generator says it: {:?}",
            out.notes
        );
        let deep: Vec<_> =
            a.tp.state
                .checks
                .findings()
                .filter(|f| f.op == Some(0) && matches!(f.kind, Kind::Spoilboard | Kind::TooDeep))
                .collect();
        assert_eq!(
            deep.len(),
            1,
            "the toolpath check says it once: {:?}",
            a.tp.state
                .checks
                .findings()
                .map(|f| (f.kind, &f.msg))
                .collect::<Vec<_>>()
        );
        assert!(
            !a.tp
                .state
                .checks
                .findings()
                .any(|f| f.kind == Kind::Setting && f.msg.contains("depth exceeds")),
            "no second warning for the same thing"
        );
        // a generator warning with no check of its own is in the list: shapes beyond the stock
        a.edit(None, |d| {
            d.ops[0].p.depth = 3.0;
        });
        a.edit(None, |d| {
            d.stock.w = 20.0;
        });
        settled(&mut a);
        let Some(s) =
            a.tp.state
                .checks
                .findings()
                .find(|f| f.kind == Kind::Setting)
        else {
            panic!("the shapes beyond the stock are in the list")
        };
        assert!(s.msg.contains("beyond the stock"), "{}", s.msg);
        assert!(a.tp.state.checks.rows().all(|(p, _)| p == 0));
    }

    /// Every text the warnings window draws, after a few frames so it has settled.
    fn window_texts(a: &mut App) -> Vec<String> {
        fn walk(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                _ => {}
            }
        }
        a.ui.win.checks = true;
        let ctx = egui::Context::default();
        let mut last = None;
        for i in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 1000.0),
                )),
                time: Some(0.1 * f64::from(i)),
                ..Default::default()
            };
            last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
        }
        let mut out = vec![];
        for c in &last.unwrap().shapes {
            walk(&c.shape, &mut out);
        }
        out
    }

    const NOTHING_FOUND: &str = "Nothing found: no move goes deeper than the cutting length, through the stock at rapid speed, outside the machine or into a clamp.";

    /// Warnings from an older toolpath (or none at all) are never shown as a clean result.
    #[test]
    fn the_window_never_reports_clean_for_unchecked_output() {
        let mut a = app();
        // no check worker in flight that could land findings between frames
        a.tp.jobs.checks_job = None;
        a.tp.state.checks.clear();
        a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_sub(1);
        let texts = window_texts(&mut a);
        assert!(!texts.iter().any(|t| t == tr(NOTHING_FOUND)), "{texts:?}");
        let reason = unavailable(&a.tp).expect("the output is unchecked");
        assert!(texts.iter().any(|t| t == reason), "{texts:?}");
        // and once checked with nothing found, it says so
        a.tp.state.checks_ver = a.tp.state.out_ver;
        assert!(window_texts(&mut a).iter().any(|t| t == tr(NOTHING_FOUND)));
    }

    /// A check worker that dies runs no more checks until the next change: the reason must not promise one.
    #[test]
    fn a_lost_check_worker_says_the_checks_could_not_run() {
        let mut a = app();
        a.tp.state.checks_ver = a.tp.state.out_ver.wrapping_sub(1);
        a.tp.jobs.checks_job = Some(crate::jobs::Job::lost());
        assert_eq!(unavailable(&a.tp), Some(tr("checking…")));
        assert!(!a.poll_checks(), "nothing more is coming");
        assert!(a.tp.jobs.checks_job.is_none());
        assert_eq!(
            unavailable(&a.tp),
            Some(tr(
                "The checks could not run. They run again after the next change."
            ))
        );
        assert_ne!(unavailable(&a.tp), Some(tr("Not checked yet.")));
    }
}
