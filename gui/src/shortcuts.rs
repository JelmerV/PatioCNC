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
const OPERATIONS: HandRows = &[
    (
        n_("Tab"),
        n_("From the canvas, focus Job setup, then Tab to an operation"),
    ),
    (n_("Enter"), n_("Select the focused operation")),
    (
        n_("Shift+Tab"),
        n_("Go back to the … menu and press Enter for operation commands"),
    ),
    (
        n_("Alt+Up / Alt+Down"),
        n_("Move the active operation. If another row has focus, select it first"),
    ),
];
const PREVIEW: HandRows = &[
    (n_("Drag"), n_("Orbit")),
    (n_("Right-drag"), n_("Pan")),
    (n_("Wheel / pinch"), n_("Zoom")),
    (n_("Space + drag"), n_("Pan")),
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
    (n_("Wheel / pinch"), n_("Zoom")),
    (n_("Space + drag"), n_("Pan")),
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
    rows.extend(
        extra
            .iter()
            .map(|(k, d)| (patiocnc_core::i18n::tr_dyn(k).to_string(), platform(tr(d)))),
    );
    (tr(title).to_string(), rows)
}

fn left() -> Vec<Section> {
    vec![
        section(Group::Draw.title(), &[Group::Draw], TOOLS_MOUSE),
        section(Group::Steps.title(), &[Group::Steps], &[]),
        section(n_("Operations"), &[], OPERATIONS),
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

/// Keep each chord together. Long mouse instructions wrap inside the same keycap.
pub fn platform(text: &str) -> String {
    if cfg!(target_os = "macos") {
        text.replace("Ctrl", "Cmd").replace("Strg", "Cmd")
    } else {
        text.to_owned()
    }
}

fn keys(ui: &mut Ui, combo: &str) {
    let combo = platform(combo);
    egui::Frame::NONE
        .fill(ui.visuals().widgets.inactive.bg_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(crate::theme::radius::S)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            let text = egui::RichText::new(combo)
                .monospace()
                .size(crate::theme::font_size(
                    ui.ctx(),
                    crate::theme::type_scale::SMALL,
                ));
            ui.add(egui::Label::new(text).wrap());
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
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_width(kw);
                            for alt in k.split(" / ") {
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

/// F1 also works while tabbing through a docked or floating panel.
pub fn workspace_focus(ctx: &egui::Context) -> bool {
    !ctx.text_edit_focused()
        && !crate::widgets::any_popup_open(ctx)
        && crate::csd::dialog_layer(ctx).is_none_or(|id| id == crate::frame::overlay_id())
}

pub fn toggle(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        let focus = ctx.memory(|m| m.focused());
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("before_help"), focus));
        if let Some(id) = focus {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    *open = !*open;
}

pub fn window(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        if let Some(id) = ctx
            .data_mut(|d| d.remove_temp::<Option<egui::Id>>(egui::Id::unique("before_help")))
            .flatten()
        {
            if let Some(control) = ctx.read_response(id) {
                control.request_focus();
            }
        }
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
                // Shortcuts and labels are fixed until the language changes.
                let key = egui::Id::unique(("shortcut_sections", patiocnc_core::i18n::language()));
                let sections = ctx.data_mut(|d| {
                    std::sync::Arc::clone(d.get_temp_mut_or_insert_with(key, || {
                        std::sync::Arc::new((left(), right()))
                    }))
                });
                let (left, right) = sections.as_ref();
                let scale = crate::theme::text_scale(ctx);
                let width = (ctx.content_rect().width() - 80.).min(940. * scale);
                ui.set_width(width);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 140.0).max(200.0))
                    .auto_shrink([true, true])
                    .show_following(ui, |ui| {
                        if width < 900. * scale {
                            column(ui, left, "sc_l", 185. * scale);
                            column(ui, right, "sc_r", 185. * scale);
                        } else {
                            ui.columns(2, |cols| {
                                column(&mut cols[0], left, "sc_l", 160. * scale);
                                column(&mut cols[1], right, "sc_r", 185. * scale);
                            });
                        }
                    });
                ui.add_space(6.0);
            }),
        );
    if close {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_descriptions_stay_inside_the_window() {
        for (width, height, scale) in [(680., 360., 1.5), (1354., 640., 1.)] {
            let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE * scale);
            crate::theme::apply_fonts(&ctx, false);
            let mut open = true;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut seen = [false; 3];
            for frame in 0..100 {
                let mut events = vec![egui::Event::PointerMoved(screen.center())];
                if frame >= 5 {
                    events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -120.),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.1),
                    events,
                    ..Default::default()
                };
                let out = crate::headless::run_ui(&ctx, input, |_| window(&ctx, &mut open));
                if frame < 4 {
                    continue;
                }
                for shape in out.shapes {
                    let egui::Shape::Text(t) = shape.shape else {
                        continue;
                    };
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    let clip = screen.intersect(shape.clip_rect).expand(1.);
                    if !clip.intersects(r) {
                        continue;
                    }
                    assert!(
                        r.left() >= clip.left() && r.right() <= clip.right(),
                        "{} {r:?} outside {clip:?}",
                        t.galley.text()
                    );
                    for (i, label) in [tr("Select / move"), tr(OPERATIONS[3].1), tr("Finish")]
                        .iter()
                        .enumerate()
                    {
                        if t.galley.text() == *label && r.is_positive() && clip.contains_rect(r) {
                            seen[i] = true;
                        }
                    }
                }
                if seen == [true; 3] {
                    break;
                }
            }
            assert_eq!(seen, [true; 3], "{width} × {height}");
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
