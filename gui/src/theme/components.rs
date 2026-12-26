//! Semantic component variants on egui's own widgets: what a control *is for* decides how it looks, so the same kind of control
//! looks the same in every window. They read the tokens (`super::tokens`) and the scales (`super::style`), and return egui's
//! builders where they can, so the caller keeps `add_enabled`, hover texts and the rest.
//!
//! | Variant | Use | Look |
//! |---|---|---|
//! | [`primary`] | the one action a window or step is for (Export…, Import, Restore) | accent fill, text on the accent (4.5:1) |
//! | [`danger`] | an action that removes something and cannot be taken back from that window | error fill, its ink |
//! | egui's `Button` | every other action (secondary) | control fill, outline |
//! | [`toggle`] | a button that stays pressed while a mode is on | the selection fill and its text when on |
//! | [`section_header`] | the title of a group of settings in a dialog | heading type, a hairline under it |
//! | [`badge`] | a short status or count beside a title | a small chip in a status tone |
//! | [`help_mark`] | the explanation of a dialog or a tool, on hover | a round "?" beside its title |
//! | [`empty_state`] | the place of a list that has nothing in it yet, and what to do about it | secondary text on a quiet fill |
use super::{radius, space, tokens, Tokens};
use eframe::egui::{self, Color32, RichText, Ui, Vec2};

/// The action a window or step is for: the accent fill with its text colour. One per window.
pub fn primary(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let k = tokens(ui.ctx());
    filled(ui, text.into(), k.selection_bg, k.text_on_accent)
}

/// An action that removes something (Delete): the error colour with the ink that reads on it.
pub fn danger(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let k = tokens(ui.ctx());
    filled(ui, text.into(), k.error, super::ink_on(k.error))
}

/// A button that stays pressed while `on` (a mode, a choice of a few): the selection fill with its text colour when on.
/// egui's own `Button::selected` fills it but keeps the body text colour, which does not read on a solid accent.
pub fn toggle(ui: &Ui, text: impl Into<RichText>, on: bool) -> egui::Button<'static> {
    let mut text = text.into();
    if on {
        text = text.color(tokens(ui.ctx()).text_on_accent);
    }
    egui::Button::new(text).selected(on)
}

fn filled(ui: &Ui, text: String, fill: Color32, ink: Color32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(ink))
        .fill(fill)
        .min_size(Vec2::new(0.0, ui.spacing().interact_size.y))
}

/// The title of a group of settings: heading type with a hairline under it, the same in every dialog.
pub fn section_header(ui: &mut Ui, title: &str) {
    ui.add_space(space::M);
    ui.label(RichText::new(title).heading());
    ui.add_space(space::XXS);
    ui.separator();
    ui.add_space(space::XS);
}

/// The tone of a [`badge`]: which status colour it wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
    Success,
    Warning,
    Error,
    Attention,
}

impl Tone {
    /// The fill and text colours of a badge in this tone; the text reaches 4.5:1 on the fill.
    pub fn colours(self, k: &Tokens) -> (Color32, Color32) {
        let fill = match self {
            Tone::Neutral => return (k.control_rest, k.text_primary),
            Tone::Info => k.info,
            Tone::Success => k.success,
            Tone::Warning => k.warning,
            Tone::Error => k.error,
            Tone::Attention => k.attention,
        };
        (fill, super::best_ink(fill))
    }
}

/// A small chip with a short status or count, in a status tone.
pub fn badge(ui: &mut Ui, text: &str, tone: Tone) -> egui::Response {
    let k = tokens(ui.ctx());
    let (fill, ink) = tone.colours(&k);
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(radius::S)
        .inner_margin(egui::Margin::symmetric(space::S as i8, space::XXS as i8))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(ink));
        })
        .response
}

/// `t` of the way from `base` to `over` (opaque colours): a surface lightly tinted with the accent, for a selected card.
pub fn tint(base: Color32, over: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        m(base.r(), over.r()),
        m(base.g(), over.g()),
        m(base.b(), over.b()),
    )
}

/// The boundary of an input at rest and under the pointer: `line_strong`, 3:1 against every surface. Buttons and combo boxes
/// have no outline with the PatioCNC colours (`apply_style`), so text and number fields, check boxes and radio buttons draw
/// this one, and a field stays recognisable as a place to type.
pub fn input_stroke(ui: &Ui) -> egui::Stroke {
    egui::Stroke::new(super::stroke::HAIRLINE, tokens(ui.ctx()).line_strong)
}

/// Runs `add` with [`input_stroke`] as the outline of resting, hovered and open widgets: for egui's own inputs, which take their
/// outline from the widget visuals (a pressed or focused one keeps the focus ring).
pub fn input_scope<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let edge = input_stroke(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = edge;
        w.hovered.bg_stroke = edge;
        w.open.bg_stroke = edge;
        add(ui)
    })
    .inner
}

/// A text field (or another egui input) with its boundary: every `egui::TextEdit` goes through here (`crate::lints::style`).
pub fn field(ui: &mut Ui, input: impl egui::Widget) -> egui::Response {
    input_scope(ui, |ui| ui.add(input))
}

/// A slider whose rail can be seen on every surface: egui paints the rail in the control fill, which is meant to sit inside an
/// outline and all but disappears on the panels. Here the rail is the controls' outline colour and the part before the handle the
/// accent (the handle, when idle, takes the rail's colour; under the pointer and dragged it has the usual control fills).
pub fn slider(ui: &mut Ui, slider: egui::Slider<'_>) -> egui::Response {
    let rail = tokens(ui.ctx()).line_strong;
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_fill = rail;
        ui.add(slider.trailing_fill(true))
    })
    .inner
}

/// The round "?" in the middle of `b`: hover it for `help`, the explanations that do not need to stay on screen.
pub fn help_mark(ui: &mut Ui, b: egui::Rect, help: impl FnOnce(&mut Ui)) {
    let resp = ui.interact(b, ui.scope_id().with("help_mark"), egui::Sense::hover());
    let vis = ui.visuals();
    let col = if resp.hovered() {
        let r = b.height().min(24.0) / 2.0;
        ui.painter()
            .circle_filled(b.center(), r, vis.widgets.hovered.bg_fill);
        vis.text_color()
    } else {
        vis.weak_text_color()
    };
    ui.painter()
        .circle_stroke(b.center(), 8.5, egui::Stroke::new(1.3_f32, col));
    ui.painter().text(
        b.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        super::font(ui.ctx(), super::type_scale::SMALL),
        col,
    );
    resp.on_hover_ui(|ui| {
        ui.set_max_width(300.0);
        help(ui);
    });
}

/// What an empty list shows: one line of secondary text, saying what will be here and how to add it, on a quiet fill.
pub fn empty_state(ui: &mut Ui, text: &str) {
    let k = tokens(ui.ctx());
    egui::Frame::NONE
        .fill(k.surface_faint)
        .corner_radius(radius::M)
        .inner_margin(egui::Margin::symmetric(space::M as i8, space::S as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        });
}

#[cfg(test)]
mod tests {
    use super::super::{contrast, for_mode, Colours, Desktop, TEXT_CONTRAST};
    use super::*;

    /// Every badge tone and the primary and danger buttons reach 4.5:1 between their text and fill, in every mode and with a
    /// desktop accent.
    #[test]
    fn variants_have_readable_text_in_every_mode() {
        for colours in [Colours::Brand, Colours::Desktop] {
            for mode in ["light", "dark"] {
                let k = for_mode(mode, colours, &Desktop::default()).tokens();
                for tone in [
                    Tone::Neutral,
                    Tone::Info,
                    Tone::Success,
                    Tone::Warning,
                    Tone::Error,
                    Tone::Attention,
                ] {
                    let (fill, ink) = tone.colours(&k);
                    assert!(
                        contrast(fill, ink) >= TEXT_CONTRAST,
                        "{mode} {colours:?} {tone:?}"
                    );
                }
                assert!(contrast(k.selection_bg, k.text_on_accent) >= TEXT_CONTRAST);
                assert!(contrast(k.error, super::super::ink_on(k.error)) >= TEXT_CONTRAST);
            }
        }
    }

    /// The variants draw without a window: a frame with each of them runs.
    #[test]
    fn variants_draw() {
        let ctx = egui::Context::default();
        let t = for_mode("light", Colours::Brand, &Desktop::default());
        super::super::apply_style(&ctx, &t);
        let _ = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                section_header(ui, "Section");
                ui.add(primary(ui, "Export…"));
                ui.add(danger(ui, "Delete"));
                ui.add(toggle(ui, "Pick", true));
                badge(ui, "3", Tone::Attention);
                empty_state(ui, "No operations yet.");
            });
        });
    }
}
