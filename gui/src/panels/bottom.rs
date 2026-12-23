//! The toolbar at the bottom of the window and its drop-up menus.
use super::*;
use crate::fields::number;
use patiocnc_core::i18n::tr;

/// The bar under the view: its toggles follow the step (`Export`: 3D playback; `Operations`: the `2D + 3D` split, the drawing's
/// options and playback beside it; `Design`: the drawing's options).
pub fn tool_bar(
    ui: &mut Ui,
    canvas: &mut crate::app::CanvasState,
    chrome: &mut crate::app::Chrome,
) {
    let guides = dropup_text(ui, tr("Guides"));
    let guides_w = dropup_width(&guides);
    if chrome.only_3d() {
        // the bar beside the drawing (2D + 3D) without the drawing's own options: every control in the same spot in both views (the place of
        // Guides is kept empty), on one row or on two in the same windows, so switching views moves nothing
        let h = ui.spacing().interact_size.y;
        let toggles = |ui: &mut Ui, canvas: &mut crate::app::CanvasState| {
            ui.allocate_exact_size(egui::vec2(guides_w, h), egui::Sense::hover());
            crate::widgets::check(ui, &mut canvas.overlays.rapids, tr("Rapids"));
            crate::widgets::check(ui, &mut canvas.overlays.toolpath, tr("Toolpaths"));
        };
        let playback = |ui: &mut Ui, v3: &mut crate::view3d::State| {
            crate::view3d::speed_box(ui, v3, 64.0);
            let w = ui.available_width().max(0.0);
            ui.allocate_ui_with_layout(
                egui::vec2(w, h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| crate::view3d::play_bar(ui, v3),
            );
        };
        if !bar_two_rows(ui, canvas, guides_w) {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    toggles(ui, canvas);
                    playback(ui, &mut chrome.v3);
                });
            });
        } else {
            // the timeline at the bottom, as beside the drawing
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    toggles(ui, canvas)
                });
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    playback(ui, &mut chrome.v3)
                });
            });
        }
        return;
    }
    let split = chrome.split_3d();
    // beside the 3D view one bar does both jobs: the drawing's options on the left, playback in the middle, the view toggles on the right
    // (when the window is too narrow for that, playback gets a row of its own under them)
    let two_rows = split && bar_two_rows(ui, canvas, guides_w);
    ui.horizontal(|ui| {
        // Operations draws nothing: its bar has Arrange and the 2D + 3D split where Design has the grid and snapping (the spec's table)
        if chrome.step == crate::app::Step::Operations { split_toggle(ui, chrome, !two_rows); } else {
            crate::widgets::check(ui, &mut canvas.snap.grid_on, tr("Grid"));
            { let w = grid_field_width(ui, canvas); let r = number::number(ui, w, GRID_SIZE, &mut canvas.snap.snap_mm); ui.weak(crate::widgets::len_unit(ui)); r }.on_hover_text(tr("Grid size (also the snap step)"));
            dropup(ui, "snap_menu", dropup_text(ui, tr("Snap")), |ui| {
                ui.set_width(checks_width(ui, &[tr("To the grid"), tr("To shapes")]));
                crate::widgets::check(ui, &mut canvas.snap.snap_on, tr("To the grid")).on_hover_text(tr("The pointer jumps to the grid; the grid size is the snap step"));
                crate::widgets::check(ui, &mut canvas.snap.osnap_on, tr("To shapes")).on_hover_text(tr("The pointer jumps to the corners, midpoints, centres and crossings of shapes, and to the stock"));
            });
        }
        // view toggles on the right (right-to-left, so listed in reverse)
        let h = ui.spacing().interact_size.y;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sp = ui.spacing();
            let needed = guides_w + tw(ui, tr("Rapids")) + tw(ui, tr("Toolpaths"))
                + 2. * (sp.icon_width + sp.icon_spacing + sp.item_spacing.x);
            let compact = ui.available_width() < needed;
            let label = if ui.available_width() < guides_w { dropup_text(ui, "…") } else { guides };
            guides_menu(ui, canvas, compact, label);
            if !compact {
                path_toggles(ui, canvas);
            }
            if split && !two_rows {
                crate::view3d::speed_box(ui, &mut chrome.v3, 64.0);
                let w = ui.available_width().max(0.0);
                ui.allocate_ui_with_layout(egui::vec2(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| crate::view3d::play_bar(ui, &mut chrome.v3));
            }
        });
    });
    if two_rows {
        ui.horizontal(|ui| {
            let h = ui.spacing().interact_size.y;
            // on two rows the first is full (Arrange, 2D + 3D and the view toggles): the split's orientation goes before the timeline
            if chrome.step == crate::app::Step::Operations {
                split_orientation(ui, chrome);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::view3d::speed_box(ui, &mut chrome.v3, 64.0);
                let w = ui.available_width().max(0.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(w, h),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| crate::view3d::play_bar(ui, &mut chrome.v3),
                );
            });
        });
    }
}

/// The grid size (and snap step).
const GRID_SIZE: patiocnc_core::settings::FieldKind = number::len_kind(0.01, 500.0);

fn grid_field_width(ui: &Ui, canvas: &crate::app::CanvasState) -> f32 {
    number::need_width(ui, GRID_SIZE, canvas.snap.snap_mm)
}

fn dropup_text(ui: &Ui, label: &str) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER)
}

fn dropup_width(text: &egui::Galley) -> f32 {
    text.size().x + 36.0
}

/// Whether the bar under a 3D view (2D + 3D, or 3D preview) needs two rows: when one row would leave the timeline less than 300 pt.
/// Both views ask what the 2D + 3D bar needs, the fuller of the two, so the bar has the same rows in both and switching views does not
/// move it; on two rows the timeline is the bottom one in both.
fn bar_two_rows(ui: &Ui, canvas: &crate::app::CanvasState, guides_w: f32) -> bool {
    let sp = ui.spacing();
    let (gap, extra) = (
        sp.item_spacing.x,
        sp.icon_width + sp.icon_spacing + 2.0 * sp.button_padding.x,
    );
    let left = extra
        + tw(ui, tr("Grid"))
        + grid_field_width(ui, canvas)
        + tw(ui, crate::widgets::len_unit(ui))
        + dropup_width(&dropup_text(ui, tr("Snap")))
        + 3.0 * gap;
    let right =
        guides_w + 2.0 * extra + tw(ui, tr("Rapids")) + tw(ui, tr("Toolpaths")) + 64.0 + 4.0 * gap;
    ui.available_width() - left - right - 2.0 * gap < 300.0
}

fn path_toggles(ui: &mut Ui, canvas: &mut crate::app::CanvasState) {
    crate::widgets::check(ui, &mut canvas.overlays.rapids, tr("Rapids"));
    crate::widgets::check(ui, &mut canvas.overlays.toolpath, tr("Toolpaths"));
}

// Keep the canvas height stable when translations or a resized inspector leave little room.
fn guides_menu(
    ui: &mut Ui,
    canvas: &mut crate::app::CanvasState,
    compact: bool,
    label: std::sync::Arc<egui::Galley>,
) {
    dropup(ui, "guides_menu", label, |ui| {
        ui.set_width(checks_width(
            ui,
            &[
                tr("Rulers"),
                tr("Axes"),
                tr("Machine area"),
                tr("Rapids"),
                tr("Toolpaths"),
            ],
        )); // a set width: a separator would otherwise stretch the menu across the screen
        if compact {
            path_toggles(ui, canvas);
            ui.separator();
        }
        crate::widgets::check(ui, &mut canvas.overlays.rulers, tr("Rulers")).on_hover_text(tr("Rulers in mm along the top and left of the drawing area; they mark the pointer and the selection"));
        crate::widgets::check(ui, &mut canvas.overlays.axes, tr("Axes")).on_hover_text(tr(
            "Graduated X and Y axes along the stock's lower and left edges",
        ));
        crate::widgets::check(ui, &mut canvas.overlays.machine_area, tr("Machine area"))
            .on_hover_text(tr(
                "Outline of the machine work area, from the stock's lower-left corner",
            ));
    });
}

/// The width a menu of checkboxes needs: the longest label and the box in front of it.
fn checks_width(ui: &Ui, labels: &[&str]) -> f32 {
    let sp = ui.spacing();
    labels.iter().map(|l| tw(ui, l)).fold(0.0_f32, f32::max) + sp.icon_width + sp.icon_spacing + 2.0
}

/// A button with a painted arrow whose panel opens upwards and stays open while its toggles are clicked.
fn dropup(
    ui: &mut Ui,
    name: &str,
    galley: std::sync::Arc<egui::Galley>,
    contents: impl FnOnce(&mut Ui),
) {
    let id = ui.scope_id().with(name);
    if std::env::var("PATIOCNC_DROPUP").is_ok_and(|v| v == name) {
        egui::Popup::open_id(ui.ctx(), id);
    }
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let size = egui::vec2(dropup_width(&galley), ui.spacing().interact_size.y);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let v = ui.style().interact_selectable(&resp, open);
    ui.painter().rect(
        rect.expand(v.expansion),
        v.corner_radius,
        v.bg_fill,
        v.bg_stroke,
        egui::StrokeKind::Middle,
    );
    let col = v.fg_stroke.color;
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        col,
    );
    let c = egui::pos2(rect.right() - 12.0, rect.center().y);
    let tri = if open {
        [
            c + egui::vec2(-4.0, -2.0),
            c + egui::vec2(4.0, -2.0),
            c + egui::vec2(0.0, 3.0),
        ]
    } else {
        [
            c + egui::vec2(-4.0, 3.0),
            c + egui::vec2(4.0, 3.0),
            c + egui::vec2(0.0, -2.0),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        tri.to_vec(),
        col,
        egui::Stroke::NONE,
    ));
    egui::Popup::from_toggle_button_response(&resp)
        .id(id)
        .align(egui::emath::RectAlign::TOP_END)
        .gap(4.)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .layout(egui::Layout::top_down(egui::Align::LEFT))
        .show(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            contents(ui);
        });
}

/// The `2D + 3D` toggle of `Operations` and, while it is on and `orientation` is set, the orientation of the split.
fn split_toggle(ui: &mut Ui, chrome: &mut crate::app::Chrome, orientation: bool) {
    crate::widgets::check(ui, &mut chrome.arrange, tr("Arrange")).on_hover_text(tr("Move, rotate and resize shapes here (A). Off, a click only selects, so operations, tabs and start points are safe to pick"));
    ui.separator();
    crate::widgets::check(ui, &mut chrome.ops_split, tr("2D + 3D"))
        .on_hover_text(tr("Show the 3D preview beside the drawing"));
    if chrome.ops_split && orientation {
        split_orientation(ui, chrome);
    }
}

/// Side by side or stacked: the orientation of the `2D + 3D` split.
fn split_orientation(ui: &mut Ui, chrome: &mut crate::app::Chrome) {
    egui::ComboBox::from_id_salt("split_orientation")
        .width(0.0)
        .selected_text(if chrome.prefs.split_vertical {
            tr("Stacked")
        } else {
            tr("Side by side")
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chrome.prefs.split_vertical, false, tr("Side by side"));
            ui.selectable_value(&mut chrome.prefs.split_vertical, true, tr("Stacked"));
        })
        .response
        .on_hover_text(tr("Arrange the 2D and 3D views horizontally or vertically"));
}

#[cfg(test)]
mod bar_tests {
    use crate::app::{App, Step};
    use eframe::egui;
    use patiocnc_core::i18n::tr;

    /// The texts of the bottom bars (the tool bar and the status bar) of a window `w` wide: none runs into another.
    fn overlaps(step: Step, split: bool, w: f32, scale: f32) -> Vec<String> {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.ui.theme.size = crate::theme::DEFAULT_FONT_SIZE * scale;
        a.ui.step = step;
        a.ui.ops_split = split;
        let ctx = egui::Context::default();
        crate::theme::apply_style(&ctx, &a.ui.theme);
        // measured in the fonts the app draws with (Inter is wider than egui's default font)
        crate::theme::apply_fonts(&ctx, false);
        let h = 640.0;
        let frame = |a: &mut App, i: usize| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, h),
                )),
                time: Some(0.1 * i as f64),
                ..Default::default()
            };
            crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui))
        };
        // The first frame starts the toolpath on a worker (Operations and Export; Design waits for 0.4 s of quiet, which these
        // frames never reach). Wait for it and for its checks explicitly, so the bars are measured with the finished toolpath
        // and its warnings whatever the machine's load, then draw until the layout has settled.
        frame(&mut a, 0);
        a.finish_generation();
        a.finish_checks();
        let mut out = None;
        for i in 1..4 {
            out = Some(frame(&mut a, i));
        }
        assert!(
            a.background_idle(),
            "{step:?} split={split} {w}px: background work started again while drawing"
        );
        let out = out.unwrap();
        // Inspect the original text bounds before intersecting with the clip.
        // Clipping a whole control must fail just as a partial overlap does.
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let visible = |label: &str| {
            out.shapes.iter().any(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return false;
                };
                let r = t.galley.rect.translate(t.pos.to_vec2());
                t.galley.text() == label
                    && r.top() > h - 160.
                    && r.is_positive()
                    && !t.galley.elided
                    && screen.intersect(s.clip_rect).expand(1.).contains_rect(r)
            })
        };
        let required = match step {
            Step::Design => [tr("Grid"), tr("Snap")],
            Step::Operations => [tr("Arrange"), tr("2D + 3D")],
            Step::Export => [tr("Toolpaths"), tr("Rapids")],
        };
        for key in required {
            assert!(
                visible(key),
                "{step:?} {w} {scale}: {key} clipped or missing"
            );
        }
        if step != Step::Export {
            assert!(
                visible(tr("Guides")) || visible("…"),
                "{step:?} {w} {scale}: Guides"
            );
            assert_eq!(visible(tr("Rapids")), visible(tr("Toolpaths")));
            if w >= 1354. {
                assert!(visible(tr("Rapids")));
            }
        }
        let texts: Vec<(String, egui::Rect)> = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) if !t.galley.text().trim().is_empty() => Some((
                    t.galley.text().to_string(),
                    t.galley
                        .rect
                        .translate(t.pos.to_vec2())
                        .intersect(s.clip_rect),
                )),
                _ => None,
            })
            .filter(|(_, r)| r.min.y > h - 120.0 && r.width() > 0.0 && r.height() > 0.0)
            .collect();
        let mut bad = vec![];
        for (i, (ta, ra)) in texts.iter().enumerate() {
            for (tb, rb) in &texts[i + 1..] {
                if ra.shrink(1.0).intersects(rb.shrink(1.0)) {
                    bad.push(format!(
                        "{step:?} split={split} {w}px: \"{ta}\" {ra:?} runs into \"{tb}\" {rb:?}"
                    ));
                }
            }
        }
        bad
    }

    #[test]
    fn the_bottom_bars_fit_in_every_step() {
        let mut bad = vec![];
        for (w, scale) in [(680., 1.5), (960., 1.25), (1354., 1.), (1920., 1.)] {
            for step in patiocnc_core::workflow::STEPS {
                for split in [false, true] {
                    bad.extend(overlaps(step, split, w, scale));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
