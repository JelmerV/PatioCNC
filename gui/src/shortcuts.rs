//! Keyboard shortcuts and mouse actions, as a reference window (Help menu or F1).
use crate::csd::ShowFollowing;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{n_, tr};

use crate::app::actions::{Group, ACTIONS};

/// Rows written by hand: the mouse, and keys that only mean something inside a mode (a key text, its meaning; both `n_` keys).
type HandRows = &'static [(&'static str, &'static str)];

const TOOLS_MOUSE: HandRows = &[(
    n_("Esc or right-click"),
    n_("Cancel, deselect, back to Select (right-click on a shape: its menu)"),
)];
const EDITING_KEYS: HandRows = &[(n_("Arrows"), n_("Nudge by the snap step (Shift: ×10)"))];
const PREVIEW: HandRows = &[
    (n_("Drag"), n_("Orbit")),
    (n_("Right-drag"), n_("Pan")),
    (n_("Scroll"), n_("Zoom")),
    (n_("Double-click"), n_("Reset the view")),
];
const DRAWING: HandRows = &[
    (n_("Click"), n_("Select a shape")),
    (n_("Shift+Click"), n_("Add to or remove from the selection")),
    (
        n_("Alt+Click"),
        n_("Cycle overlapping objects (also Ctrl-click)"),
    ),
    (n_("Drag"), n_("Box-select, or move the selection")),
    (
        n_("Shift+Drag"),
        n_("Move only horizontally, vertically or at 45°"),
    ),
    (
        n_("Alt+Drag"),
        n_("Move without snapping to the grid or shapes (also Ctrl-drag)"),
    ),
    (n_("Shift+Handle"), n_("Resize keeping proportions")),
    (n_("Alt+Handle"), n_("Resize from the centre")),
    (n_("Ctrl+Handle"), n_("Resize without snapping")),
    (n_("Shift+Rotate"), n_("Turn in steps of 15°")),
    (
        n_("Shift+Drag (drawing)"),
        n_("Draw at 45° steps, or a square box"),
    ),
    (
        n_("Alt+Drag (drawing)"),
        n_("Draw without snapping (also Ctrl; rectangle, ellipse: from the centre)"),
    ),
    (n_("Double-click"), n_("Edit the points of a shape")),
    (n_("Enter / C"), n_("Line: finish / close the shape")),
    (n_("Right-click"), n_("Line: finish. Tabs: remove one")),
    (n_("Scroll"), n_("Zoom")),
    (n_("Middle / right-drag"), n_("Pan")),
];
const POINTS: HandRows = &[
    (n_("Drag"), n_("Move a point, or box-select several")),
    (
        n_("Shift / Alt+Drag"),
        n_("Move it in a straight line / without snapping"),
    ),
    (n_("Click an edge"), n_("Add a point")),
    (n_("Del"), n_("Remove the selected points")),
    (n_("Arrows"), n_("Nudge the selected points")),
    (n_("Esc"), n_("Finish")),
];

/// One section of the window: its title and its rows (keys, meaning), translated.
type Section = (String, Vec<(String, String)>);

/// The keys of the actions in `groups`, from the action list, then the hand-written `extra` rows.
fn section(title: &'static str, groups: &[Group], extra: HandRows) -> Section {
    let mut rows: Vec<(String, String)> = ACTIONS
        .iter()
        .filter(|a| groups.contains(&a.group) && a.shortcuts().next().is_some())
        .map(|a| {
            (
                a.shortcuts()
                    .map(|k| k.text())
                    .collect::<Vec<_>>()
                    .join(" / "),
                tr(a.label).to_string(),
            )
        })
        .collect();
    rows.extend(extra.iter().map(|(k, d)| {
        (
            patiocnc_core::i18n::tr_dyn(k).to_string(),
            tr(d).to_string(),
        )
    }));
    (tr(title).to_string(), rows)
}

fn left() -> Vec<Section> {
    vec![
        section(Group::Draw.title(), &[Group::Draw], TOOLS_MOUSE),
        section(Group::Steps.title(), &[Group::Steps], &[]),
        section(Group::File.title(), &[Group::File, Group::Help], &[]),
        section(n_("3D preview"), &[], PREVIEW),
    ]
}

fn right() -> Vec<Section> {
    vec![
        section(
            Group::Edit.title(),
            &[Group::Edit, Group::View],
            EDITING_KEYS,
        ),
        section(n_("Drawing and selecting"), &[], DRAWING),
        section(n_("Editing points"), &[], POINTS),
    ]
}

/// One key combination as a row of small keycaps.
fn keys(ui: &mut Ui, combo: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, part) in combo.split('+').enumerate() {
            if i > 0 {
                ui.weak("+");
            }
            // "Ctrl" is Cmd on a Mac
            let part = if part == "Ctrl" && cfg!(target_os = "macos") {
                "Cmd"
            } else {
                part
            };
            let fill = ui.visuals().widgets.inactive.bg_fill;
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            egui::Frame::NONE
                .fill(fill)
                .stroke(stroke)
                .corner_radius(crate::theme::radius::S)
                .inner_margin(egui::Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(part)
                            .monospace()
                            .size(crate::theme::font_size(
                                ui.ctx(),
                                crate::theme::type_scale::SMALL,
                            )),
                    );
                });
        }
    });
}

fn column(ui: &mut Ui, sections: &[Section], id: &str, kw: f32) {
    for (si, (title, rows)) in sections.iter().enumerate() {
        if si > 0 {
            ui.add_space(10.0);
        }
        ui.strong(title);
        ui.add_space(2.0);
        ui.push_id((id, si), |ui| {
            for (k, d) in rows {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(kw, 22.0),
                        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                        |ui| {
                            ui.set_width(kw);
                            for (i, alt) in k.split(" / ").enumerate() {
                                if i > 0 {
                                    ui.weak("/");
                                }
                                keys(ui, alt);
                            }
                        },
                    );
                    ui.add(egui::Label::new(d).wrap());
                });
            }
        });
    }
}

pub fn window(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    let mut close = false;
    egui::Window::new("Keyboard shortcuts")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .current_pos(crate::csd::spot(
            ctx,
            "Keyboard shortcuts",
            ctx.content_rect().center(),
        ))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                if crate::csd::dialog_header(ui, tr("Keyboard shortcuts"), true) {
                    close = true;
                }
                let scale = crate::theme::text_scale(ctx);
                let width = (ctx.content_rect().width() - 80.).min(940. * scale);
                ui.set_width(width);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 140.0).max(200.0))
                    .auto_shrink([true, true])
                    .show_following(ui, |ui| {
                        if width < 900. * scale {
                            column(ui, &left(), "sc_l", 185. * scale);
                            column(ui, &right(), "sc_r", 185. * scale);
                        } else {
                            ui.columns(2, |cols| {
                                column(&mut cols[0], &left(), "sc_l", 160. * scale);
                                column(&mut cols[1], &right(), "sc_r", 185. * scale);
                            });
                        }
                    });
                ui.add_space(6.0);
            }),
        );
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_descriptions_stay_inside_the_window() {
        for (width, scale) in [(680., 1.5), (1354., 1.)] {
            let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE * scale);
            let mut open = true;
            let mut seen = false;
            for _ in 0..5 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 640.),
                    )),
                    ..Default::default()
                };
                let out = crate::headless::run_ui(&ctx, input, |_| window(&ctx, &mut open));
                seen = false;
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == tr("Select / move") {
                            seen = true;
                        }
                        assert!(
                            t.pos.x >= 0. && t.pos.x + t.galley.size().x <= width,
                            "{}",
                            t.galley.text()
                        );
                    }
                }
            }
            assert!(seen);
        }
    }

    #[test]
    fn every_action_with_a_key_is_in_the_window() {
        let shown: Vec<String> = left()
            .into_iter()
            .chain(right())
            .flat_map(|(_, rows)| rows.into_iter().map(|(_, d)| d))
            .collect();
        let missing: Vec<&str> = ACTIONS
            .iter()
            .filter(|a| a.shortcuts().next().is_some() && !shown.contains(&tr(a.label).to_string()))
            .map(|a| a.label)
            .collect();
        assert!(
            missing.is_empty(),
            "keys not in the shortcut window: {missing:?}"
        );
    }
}
