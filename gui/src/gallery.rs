//! The component gallery: a development page that shows every shared control of the styling system in each of its states, the
//! type roles, the colour roles and the semantic variants, in the current theme. It is not part of the product and is not
//! translated. Open it with `PATIOCNC_COMPONENT_GALLERY=1` (with `PATIOCNC_THEME`, `PATIOCNC_COLOURS`, `PATIOCNC_FONTS`,
//! `PATIOCNC_FONT_SIZE` and `PATIOCNC_LANG` as for any screenshot); it covers the window.
//!
//! The states of a control are shown side by side by drawing it with egui's visuals for that state put in place of the rest
//! state (hover, pressed or focused), in a greyed-out scope (disabled) and with `selected` where a control has it, so one
//! picture shows them all without a pointer.
use crate::icons::{self, Icon};
use crate::theme::components;
use crate::theme::{self, button, icon, radius, space, type_scale};
use eframe::egui::{self, Color32, RichText, Ui, Vec2};

mod opcard;
mod rows;

/// Whether the gallery was asked for (read once).
pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("PATIOCNC_COMPONENT_GALLERY").is_some())
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Rest,
    Hover,
    Pressed,
    Disabled,
    Selected,
}

const STATES: [(State, &str); 5] = [
    (State::Rest, "Rest"),
    (State::Hover, "Hover"),
    (State::Pressed, "Pressed / focused"),
    (State::Disabled, "Disabled"),
    (State::Selected, "Selected"),
];

/// Runs `add` in a child ui whose rest visuals are those of `state`.
fn in_state(ui: &mut Ui, state: State, add: impl FnOnce(&mut Ui, bool)) {
    ui.scope(|ui| {
        let w = ui.visuals().widgets.clone();
        match state {
            State::Hover => ui.visuals_mut().widgets.inactive = w.hovered,
            State::Pressed => ui.visuals_mut().widgets.inactive = w.active,
            _ => {}
        }
        if state == State::Disabled {
            ui.disable();
        }
        add(ui, state == State::Selected);
    });
}

/// The ring the app draws around a focused text field (`csd::focus_ring`), for the field shown in its focused state.
fn focus_ring(ui: &Ui, r: egui::Rect) {
    let k = theme::tokens(ui.ctx());
    ui.painter().rect_stroke(
        r,
        radius::M,
        egui::Stroke::new(theme::stroke::FOCUS, k.focus),
        egui::StrokeKind::Middle,
    );
}

/// One row of the state table: the label, then the control in each state.
fn state_row(ui: &mut Ui, name: &str, mut add: impl FnMut(&mut Ui, State, bool)) {
    ui.label(name);
    for (s, _) in STATES {
        in_state(ui, s, |ui, selected| add(ui, s, selected));
    }
    ui.end_row();
}

pub fn window(ctx: &egui::Context) {
    if !enabled() {
        return;
    }
    let k = theme::tokens(ctx);
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("component-gallery"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(k.surface_window)
                .inner_margin(egui::Margin::same((space::L) as i8))
                .show(ui, |ui| {
                    ui.set_min_size(screen.size() - Vec2::splat(2.0 * space::L));
                    ui.set_max_size(screen.size() - Vec2::splat(2.0 * space::L));
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, page);
                });
        });
}

fn page(ui: &mut Ui) {
    let k = theme::tokens(ui.ctx());
    ui.label(
        RichText::new("PatioCNC component gallery")
            .size(theme::font_size(ui.ctx(), type_scale::TITLE))
            .strong(),
    );
    ui.label(
        RichText::new("Every shared control in each state, the type and colour roles and the semantic variants (development only).")
            .weak(),
    );
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(760.0);
            components::section_header(ui, "Form rows");
            rows::show(ui);
            states(ui);
            components::section_header(ui, "Icon buttons by tier");
            ui.horizontal(|ui| {
                for (name, scale) in [
                    ("LARGE", icon::LARGE),
                    ("MEDIUM", icon::MEDIUM),
                    ("SMALL", icon::SMALL),
                    ("INLINE", icon::INLINE),
                ] {
                    let side = (36.0 * scale).max(18.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
                    icons::paint_icon(
                        ui.painter(),
                        Icon::Pen,
                        r.center(),
                        ui.visuals().text_color(),
                        icon::for_button(side).min(scale),
                    );
                    ui.label(RichText::new(name).small().weak());
                    ui.add_space(space::M);
                }
            });
            components::section_header(ui, "Form layout");
            form(ui);
        });
        ui.add_space(space::L * 2.0);
        ui.vertical(|ui| {
            ui.set_width(520.0);
            type_roles(ui);
            panel_parts(ui);
            opcard::show(ui);
            components::section_header(ui, "Empty state");
            components::empty_state(ui, "No operations yet: add them in Operations.");
            components::section_header(ui, "Card and table");
            egui::Frame::group(ui.style())
                .corner_radius(radius::M)
                .show(ui, |ui| {
                    egui::Grid::new("gallery-table")
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            for row in [
                                ["Operation", "Tool", "Time"],
                                ["1. Profile outside", "1/8\" flat end mill", "13 min 41 s"],
                                ["2. Pocket", "1/8\" flat end mill", "3 min 33 s"],
                                ["3. Drill", "1/8\" flat end mill", "1 min 20 s"],
                            ] {
                                for (i, c) in row.iter().enumerate() {
                                    if row[0] == "Operation" {
                                        ui.label(RichText::new(*c).strong());
                                    } else if i == 2 {
                                        ui.label(RichText::new(*c).weak());
                                    } else {
                                        ui.label(*c);
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });
            components::section_header(ui, "Colour roles");
            colours(ui, &k);
        });
    });
}

fn states(ui: &mut Ui) {
    components::section_header(ui, "Controls in every state");
    egui::Grid::new("gallery-states")
        .num_columns(6)
        .spacing(Vec2::new(space::L, space::M))
        .show(ui, |ui| {
            ui.label("");
            for (_, name) in STATES {
                ui.label(RichText::new(name).small().weak());
            }
            ui.end_row();
            state_row(ui, "Button", |ui, _, sel| {
                ui.add(components::toggle(ui, "Secondary", sel));
            });
            state_row(ui, "Primary", |ui, _, _| {
                ui.add(components::primary(ui, "Export…"));
            });
            state_row(ui, "Danger", |ui, _, _| {
                ui.add(components::danger(ui, "Delete"));
            });
            state_row(ui, "Icon button", |ui, s, sel| {
                let why = (s == State::Disabled).then_some("Disabled in the gallery");
                icons::icon_button_why(ui, Icon::Fit, sel, why, "");
                icons::small_icon_button_why(ui, Icon::Add, why, "");
                icons::row_toggle_button(ui, Icon::Lock, sel, s == State::Disabled, "");
            });
            state_row(ui, "Check box", |ui, _, _| {
                let mut on = true;
                crate::theme::components::field(ui, egui::Checkbox::new(&mut on, "Ramp in"));
            });
            state_row(ui, "Radio", |ui, _, sel| {
                let _ = crate::theme::components::field(ui, egui::RadioButton::new(sel, "Climb"));
            });
            state_row(ui, "Text field", |ui, s, _| {
                let mut t = String::from("6 mm end mill");
                let r = crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(&mut t).desired_width(110.0),
                );
                if s == State::Pressed {
                    focus_ring(ui, r.rect);
                }
            });
            state_row(ui, "Number", |ui, _, _| {
                let mut v = 3.0_f64;
                let h = ui.spacing().interact_size.y;
                crate::widgets::num(
                    ui,
                    [crate::widgets::FIELD_W, h],
                    &mut v,
                    0.0,
                    100.0,
                    0.1,
                    1,
                    "",
                );
                ui.weak("mm");
            });
            state_row(ui, "Combo box", |ui, s, _| {
                egui::ComboBox::from_id_salt(("gallery-combo", s as u8))
                    .selected_text("Outside")
                    .width(100.0)
                    .show_ui(ui, |_| {});
            });
            state_row(ui, "Slider", |ui, _, _| {
                let mut v = 40.0_f32;
                crate::theme::components::slider(
                    ui,
                    egui::Slider::new(&mut v, 0.0..=100.0).show_value(false),
                );
            });
            state_row(ui, "Link", |ui, _, _| {
                let _ = ui.link("Release notes");
            });
        });
}

/// What the side panels are made of beside the operation card: sections that fold, tabs, a switch of two, the help of a tool and the
/// messages of each level.
fn panel_parts(ui: &mut Ui) {
    components::section_header(ui, "Panel sections, tabs and messages");
    ui.horizontal(|ui| {
        crate::widgets::sidebar_header(ui, "gallery-section", "Stock");
        ui.add_space(space::L);
        let (mark, _) = ui.allocate_exact_size(Vec2::splat(button::MEDIUM), egui::Sense::hover());
        components::help_mark(ui, mark, |ui| {
            ui.label("What the tool does.");
        });
        ui.add_space(space::L);
        crate::zoomcard::seg2(ui, ["Main stock", "Plug piece"], ["", ""], 0);
    });
    crate::panels::summary_tabs_sample(ui);
    for (level, text) in [
        (crate::app::Level::Error, "The cutter runs into clamp 1."),
        (crate::app::Level::Warning, "2 open shapes are left out."),
        (crate::app::Level::Info, "Helix ramps were used."),
    ] {
        crate::msg::line(ui, level, text);
    }
}

/// A settings group laid out as the design system asks: a section title, labels in one column, fields aligned in the next,
/// the advanced settings folded, and one primary action.
fn form(ui: &mut Ui) {
    egui::Frame::group(ui.style())
        .corner_radius(radius::M)
        .inner_margin(egui::Margin::same((space::L) as i8))
        .show(ui, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("Operation settings").heading());
            ui.separator();
            egui::Grid::new("gallery-form")
                .num_columns(2)
                .spacing(Vec2::new(space::L, space::S))
                .show(ui, |ui| {
                    ui.label("Tool");
                    egui::ComboBox::from_id_salt("gallery-tool")
                        .selected_text("6 mm end mill")
                        .width(180.0)
                        .show_ui(ui, |_| {});
                    ui.end_row();
                    ui.label("Depth");
                    let mut d = 3.0_f64;
                    ui.add(
                        egui::DragValue::new(&mut d)
                            .suffix(" mm")
                            .speed(0.1)
                            .fixed_decimals(2),
                    );
                    ui.end_row();
                });
            egui::CollapsingHeader::new("Advanced settings")
                .default_open(false)
                .show(ui, |ui| {
                    ui.label("Feeds and speeds");
                });
            ui.add_space(space::S);
            ui.add_sized(
                Vec2::new(
                    ui.available_width(),
                    ui.spacing().interact_size.y + space::S,
                ),
                components::primary(ui, "Generate toolpath"),
            );
        });
}

fn type_roles(ui: &mut Ui) {
    components::section_header(ui, "Type roles");
    let ctx = ui.ctx().clone();
    for (name, text) in [
        (
            "Display",
            RichText::new("PatioCNC")
                .size(theme::font_size(&ctx, type_scale::DISPLAY))
                .strong(),
        ),
        (
            "Title",
            RichText::new("Save changes?")
                .size(theme::font_size(&ctx, type_scale::TITLE))
                .strong(),
        ),
        ("Heading", RichText::new("Operation settings").heading()),
        (
            "Body",
            RichText::new("Design and CAM software for CNC routers."),
        ),
        (
            "Button",
            RichText::new("Export G-code…").text_style(egui::TextStyle::Button),
        ),
        (
            "Secondary",
            RichText::new("Flat end mill · Ø1/8\" · 2 flutes").weak(),
        ),
        (
            "Small",
            RichText::new("1/8\" flat end mill · 1 shape").small(),
        ),
        (
            "Monospace",
            RichText::new("G1 X8.6258 Y0.4375 F800").monospace(),
        ),
    ] {
        ui.horizontal(|ui| {
            ui.add_sized(
                Vec2::new(90.0, 0.0),
                egui::Label::new(RichText::new(name).small().weak()),
            );
            ui.label(text);
        });
    }
}

fn colours(ui: &mut Ui, k: &theme::Tokens) {
    let swatch = |ui: &mut Ui, name: &str, fill: Color32, ink: Color32| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(120.0, button::LARGE), egui::Sense::hover());
        ui.painter().rect(
            r,
            radius::S,
            fill,
            egui::Stroke::new(theme::stroke::HAIRLINE, k.line_subtle),
            egui::StrokeKind::Middle,
        );
        ui.painter().text(
            r.left_center() + Vec2::new(space::S, 0.0),
            egui::Align2::LEFT_CENTER,
            name,
            theme::font(ui.ctx(), type_scale::SMALL),
            ink,
        );
    };
    ui.horizontal_wrapped(|ui| {
        swatch(ui, "window", k.surface_window, k.text_primary);
        swatch(ui, "panel", k.surface_panel, k.text_primary);
        swatch(ui, "raised", k.surface_raised, k.text_primary);
        swatch(ui, "sunken", k.surface_sunken, k.text_primary);
        swatch(ui, "control", k.control_rest, k.text_primary);
        swatch(ui, "accent", k.selection_bg, k.text_on_accent);
        swatch(ui, "brand", k.brand_fill, k.text_on_brand);
        swatch(ui, "error", k.surface_raised, k.error);
        swatch(ui, "warning", k.surface_raised, k.warning);
        swatch(ui, "success", k.surface_raised, k.success);
        swatch(ui, "info", k.surface_raised, k.info);
        swatch(ui, "link", k.surface_raised, k.accent_text);
    });
}

#[cfg(test)]
mod tests {
    /// The gallery draws in both modes without a window (it is only shown when asked for, so the test calls its page directly).
    #[test]
    fn the_gallery_draws() {
        for mode in ["light", "dark"] {
            let ctx = eframe::egui::Context::default();
            let t = crate::theme::for_mode(
                mode,
                crate::theme::Colours::Brand,
                &crate::theme::Desktop::default(),
            );
            crate::theme::apply_style(&ctx, &t);
            let _ = crate::headless::run_ui(&ctx, eframe::egui::RawInput::default(), |ui| {
                eframe::egui::CentralPanel::default().show(ui, super::page);
            });
        }
    }
}
