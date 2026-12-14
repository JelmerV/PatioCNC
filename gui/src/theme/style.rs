//! Turns a [`Theme`] into egui's `Visuals` and `Style`: the one place the interface's colours, type roles, spacing, radii and
//! strokes are set. Widgets read them back from `ui.visuals()` / `ui.style()`, so nothing else edits `Visuals`.
use super::fonts::{MEDIUM, SEMIBOLD};
use super::{Theme, Tokens};
use eframe::egui::{self, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2, Visuals};

/// The spacing scale, in logical pixels. Layout code uses these steps rather than its own numbers.
pub mod space {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 6.0;
    pub const M: f32 = 8.0;
    pub const L: f32 = 12.0;
}

/// The corner radii: soft, like the routed fillets of the mark.
pub mod radius {
    /// Small parts: chips, check boxes, badges.
    pub const S: f32 = 3.0;
    /// Buttons, text fields, operation cards, menu items.
    pub const M: f32 = 5.0;
    /// Dialogs, menus, popovers.
    pub const L: f32 = 8.0;
}

/// Line widths.
pub mod stroke {
    /// Outlines and separators.
    pub const HAIRLINE: f32 = 1.0;
    /// The keyboard focus ring and the outline of a pressed widget.
    pub const FOCUS: f32 = 1.5;
}

/// Icon sizes by context. `icons::paint_icon` takes a scale (1.0 fits a 36 px button); every icon the interface draws uses one
/// of these four tiers, so the same kind of place gets the same size everywhere (`crate::lints::style` keeps it so).
pub mod icon {
    /// The indent and check box width (egui's `spacing.indent` / `icon_width`).
    pub const TOOL: f32 = 16.0;
    /// The mark in the header bar.
    pub const HEADER: f32 = 20.0;

    /// Tool palette buttons ([`super::button::LARGE`]).
    pub const LARGE: f32 = 1.0;
    /// Compact buttons ([`super::button::MEDIUM`]): list rows, the zoom card, segmented pills.
    pub const MEDIUM: f32 = 0.72;
    /// Row toggles and dense buttons ([`super::button::SMALL`]), icons in front of a button's text, card headers.
    pub const SMALL: f32 = 0.6;
    /// Marks inside a line of text: tree chevrons, the kind of an object, the pen of a renamable row.
    pub const INLINE: f32 = 0.44;

    /// The tier for a square button of side `side`.
    pub fn for_button(side: f32) -> f32 {
        if side >= super::button::LARGE - 2.0 {
            LARGE
        } else if side >= super::button::MEDIUM - 2.0 {
            MEDIUM
        } else {
            SMALL
        }
    }
}

/// Square icon buttons, by context; the icon in each is [`icon::for_button`].
pub mod button {
    /// The tool palette and the drawing's floating bars.
    pub const LARGE: f32 = 36.0;
    /// List rows, the zoom card and other compact bars.
    pub const MEDIUM: f32 = 26.0;
    /// Toggles in dense tree rows, the close button of a card.
    pub const SMALL: f32 = 22.0;
}

/// Type sizes relative to the body text (the desktop's UI font size, or the override): a size written in pixels would not
/// follow a larger desktop font. The body, button, heading, small and monospace roles are egui's `TextStyle`s; these name the
/// other sizes the interface uses, for [`font`] and [`font_size`].
pub mod type_scale {
    /// Counts on tiny badges, the faces of the view cube.
    pub const MICRO: f32 = 0.65;
    /// Captions, hints, key caps (`TextStyle::Small`).
    pub const SMALL: f32 = 0.85;
    /// Body text.
    pub const BODY: f32 = 1.0;
    /// Section headings (`TextStyle::Heading`).
    pub const HEADING: f32 = 1.15;
    /// The title of a dialog or a tour step.
    pub const TITLE: f32 = 1.3;
    /// The title of a welcome page.
    pub const DISPLAY: f32 = 1.75;
}

/// The size in pixels of a [`type_scale`] role for the current style.
pub fn font_size(ctx: &egui::Context, scale: f32) -> f32 {
    TextStyle::Body.resolve(&ctx.global_style()).size * scale
}

/// The UI font size the layout's fixed widths were drawn for (11 pt at 96 dpi).
pub const DEFAULT_FONT_SIZE: f32 = 11.0 * 96.0 / 72.0;

/// How much larger the text is than [`DEFAULT_FONT_SIZE`] (1 at the default or smaller, at most 1.5): widths laid out for the
/// default size (side panels, number fields) grow by it so larger text is not cut off.
pub fn text_scale(ctx: &egui::Context) -> f32 {
    (font_size(ctx, type_scale::BODY) / DEFAULT_FONT_SIZE).clamp(1.0, 1.5)
}

/// The proportional font of a [`type_scale`] role, for text painted directly.
pub fn font(ctx: &egui::Context, scale: f32) -> FontId {
    FontId::proportional(font_size(ctx, scale))
}

/// The control height of buttons and fields at the default font size (14.7 px): compact, for a desktop.
pub const CONTROL_HEIGHT: f32 = 28.0;

/// The control height for a UI font size: [`CONTROL_HEIGHT`] at the default size, growing with larger fonts so the text of a
/// button or field keeps its padding.
pub fn control_height(font_size: f32) -> f32 {
    CONTROL_HEIGHT.max((font_size * 1.9).round())
}

pub fn apply_style(ctx: &egui::Context, t: &Theme) {
    let k = t.tokens();
    let mut v = if t.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let control = CornerRadius::same(radius::M as u8);
    let text = Stroke::new(stroke::HAIRLINE, k.text_primary);
    v.override_text_color = None;
    v.panel_fill = k.surface_window;
    v.window_fill = k.surface_raised;
    v.extreme_bg_color = k.surface_sunken;
    v.faint_bg_color = k.surface_faint;
    v.code.bg_color = k.surface_faint;
    v.window_stroke = Stroke::new(stroke::HAIRLINE, k.line_subtle);
    v.window_corner_radius = CornerRadius::same(radius::L as u8);
    v.menu_corner_radius = CornerRadius::same(radius::L as u8);
    v.selection.bg_fill = k.selection_bg;
    v.selection.stroke = Stroke::new(stroke::HAIRLINE, k.text_on_accent);
    v.hyperlink_color = k.accent_text;
    v.warn_fg_color = k.warning;
    v.error_fg_color = k.error;
    v.text_cursor.stroke = Stroke::new(stroke::FOCUS, k.text_primary);
    // egui 0.27 drew a steady cursor; later versions blink it, which also repaints an idle window twice a second
    v.text_cursor.blink = false;

    // Non-interactive: labels, frames, separators. `weak_bg_fill` is what egui greys out towards (weak text, disabled widgets).
    v.widgets.noninteractive.bg_fill = k.surface_window;
    v.widgets.noninteractive.weak_bg_fill = k.fade;
    v.widgets.noninteractive.bg_stroke = Stroke::new(stroke::HAIRLINE, k.line_subtle);
    v.widgets.noninteractive.fg_stroke = text;
    v.widgets.noninteractive.corner_radius = control;
    v.widgets.noninteractive.expansion = 0.0;
    // Interactive states: rest, hover, pressed or keyboard-focused (egui draws a focused widget with `active`), and open.
    // With the PatioCNC colours buttons and combo boxes are quiet fills without an outline; inputs (text and number fields,
    // check boxes, radio buttons) draw their own boundary in `line_strong` (`components::input_stroke`). *Colours: Desktop*
    // keeps the outlined controls it always had.
    let edge = if t.colours == super::Colours::Brand {
        Stroke::NONE
    } else {
        Stroke::new(stroke::HAIRLINE, k.line_strong)
    };
    let ring = Stroke::new(stroke::FOCUS, k.focus);
    for (w, fill, outline) in [
        (&mut v.widgets.inactive, k.control_rest, edge),
        (&mut v.widgets.hovered, k.control_hover, edge),
        (&mut v.widgets.active, k.control_active, ring),
        (&mut v.widgets.open, k.control_active, edge),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = outline;
        w.fg_stroke = text;
        w.corner_radius = control;
        w.expansion = 0.0;
    }
    if t.colours == super::Colours::Brand {
        // one soft, close shadow lifts dialogs and menus; egui's own is large and dark
        let alpha = if t.dark { 110 } else { 34 };
        v.window_shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: egui::Color32::from_black_alpha(alpha),
        };
        v.popup_shadow = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: egui::Color32::from_black_alpha(alpha),
        };
    }
    // egui picks between a dark and a light style by its own theme setting (the desktop's, by default); the app decides the theme
    // itself, so egui's follows it and the visuals below go to that one
    ctx.set_theme(if t.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    // text as egui 0.27 drew it: its font atlas mapped coverage to alpha with a gamma of 0.55 in both themes, without hinting
    // (0.35 made light mode use the raw coverage, which draws thinner, greyer text)
    v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(0.55);
    v.text_options.font_hinting = false;
    // weak text half way to the background, as egui 0.27 greyed it (0.35 made it the text colour at 60 % alpha)
    v.weak_text_color = Some(v.gray_out(v.text_color()));
    ctx.set_visuals(v);

    let mut s = (*ctx.global_style()).clone();
    let size = t.size.clamp(10.0, 24.0);
    let semibold = FontFamily::Name(SEMIBOLD.into());
    s.text_styles = [
        (
            TextStyle::Small,
            FontId::new(size * 0.85, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(size, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(size, FontFamily::Name(MEDIUM.into())),
        ),
        (TextStyle::Heading, FontId::new(size * 1.15, semibold)),
        (
            TextStyle::Monospace,
            FontId::new(size * 0.95, FontFamily::Monospace),
        ),
    ]
    .into();
    s.spacing.item_spacing = Vec2::new(space::M, space::S);
    s.spacing.button_padding = Vec2::new(space::M + space::XXS, space::XS);
    s.spacing.interact_size = Vec2::new(button::LARGE, control_height(size));
    // 14 px: kept from before the styling system so dialogs keep their size and layout
    s.spacing.window_margin = egui::Margin::same((space::L + space::XXS) as i8);
    s.spacing.menu_margin = egui::Margin::same((space::S) as i8);
    s.spacing.indent = icon::TOOL;
    s.spacing.icon_width = icon::TOOL;
    s.spacing.icon_width_inner = 10.0;
    // scrollbars get their own lane beside the content instead of floating over it
    s.spacing.scroll = egui::style::ScrollStyle {
        bar_width: space::S,
        handle_min_length: control_height(size),
        bar_inner_margin: 3.0,
        bar_outer_margin: 0.0,
        // no fade over the ends of a scrolled list (egui 0.34 added it); the list's edge stays as it was
        fade: egui::style::ScrollFadeStyle {
            strength: 0.0,
            ..Default::default()
        },
        ..egui::style::ScrollStyle::solid()
    };
    // egui 0.35 doubled the default to 0.2 s; panels, menus and collapsing headers keep the quicker pace they had
    s.animation_time = 1.0 / 12.0;
    super::fonts::ensure_fonts(ctx);
    ctx.set_global_style(s);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(TOKENS_KEY), k);
        d.insert_temp(
            egui::Id::unique(BRAND_KEY),
            t.colours == super::Colours::Brand,
        );
    });
}

const BRAND_KEY: &str = "patiocnc.theme.brand";

/// Whether [`apply_style`] last applied the PatioCNC colours (the quiet controls) rather than *Colours: Desktop*; true before
/// the first call.
pub fn brand_look(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique(BRAND_KEY)))
        .unwrap_or(true)
}

const TOKENS_KEY: &str = "patiocnc.theme.tokens";

/// The tokens [`apply_style`] last handed to egui, for code that draws without the app's [`Theme`] at hand; before the first
/// [`apply_style`] (in tests), the PatioCNC tokens for egui's current light or dark mode.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    ctx.data(|d| d.get_temp::<Tokens>(egui::Id::unique(TOKENS_KEY)))
        .unwrap_or_else(|| {
            let dark = ctx.global_style().visuals.dark_mode;
            Tokens::new(dark, super::Colours::Brand, super::palette::JADE)
        })
}

#[cfg(test)]
mod tests {
    use super::super::{Colours, Desktop};
    use super::*;

    /// `apply_style` puts the tokens where egui reads them: the surfaces, the selection, the focus ring of a pressed or focused
    /// widget, and the fade target that makes egui's weak text the secondary-text token.
    #[test]
    fn the_style_uses_the_tokens() {
        for colours in [Colours::Brand, Colours::Desktop] {
            for dark in [false, true] {
                let t = Theme {
                    dark,
                    colours,
                    ..super::super::for_mode("system", colours, &Desktop::default())
                };
                let k = t.tokens();
                let ctx = egui::Context::default();
                apply_style(&ctx, &t);
                let v = ctx.global_style().visuals.clone();
                assert_eq!(v.panel_fill, k.surface_window);
                assert_eq!(v.window_fill, k.surface_raised);
                assert_eq!(v.extreme_bg_color, k.surface_sunken);
                assert_eq!(v.selection.bg_fill, k.selection_bg);
                assert_eq!(v.selection.stroke.color, k.text_on_accent);
                assert_eq!(v.widgets.active.bg_stroke.color, k.focus);
                // buttons are quiet fills with the PatioCNC colours, outlined with the desktop's
                if colours == Colours::Brand {
                    assert_eq!(v.widgets.inactive.bg_stroke, Stroke::NONE);
                } else {
                    assert_eq!(v.widgets.inactive.bg_stroke.color, k.line_strong);
                }
                assert_eq!(v.weak_text_color(), k.text_secondary());
                assert_eq!(v.error_fg_color, k.error);
                assert_eq!(v.warn_fg_color, k.warning);
                assert_eq!(v.hyperlink_color, k.accent_text);
            }
        }
    }

    /// Controls grow with the font: the default size keeps the compact 28 px, larger fonts get taller controls.
    #[test]
    fn controls_follow_the_font_size() {
        assert_eq!(control_height(14.7), CONTROL_HEIGHT);
        assert_eq!(control_height(11.0), CONTROL_HEIGHT);
        assert!(control_height(20.0) >= 38.0);
        for size in [10.0, 14.7, 18.0, 24.0] {
            let t = Theme {
                size,
                ..super::super::for_mode("light", Colours::Brand, &Desktop::default())
            };
            let ctx = egui::Context::default();
            apply_style(&ctx, &t);
            let h = ctx.global_style().spacing.interact_size.y;
            let font = TextStyle::Body.resolve(&ctx.global_style()).size;
            assert!(
                h >= font * 1.7,
                "size {size}: control {h} for a {font} px font"
            );
        }
    }

    /// The icon tiers fall from the tool palette to text marks, and each button size gets its own tier.
    #[test]
    fn icon_tiers_match_the_button_sizes() {
        const {
            assert!(
                icon::LARGE > icon::MEDIUM
                    && icon::MEDIUM > icon::SMALL
                    && icon::SMALL > icon::INLINE
            )
        };
        assert_eq!(icon::for_button(button::LARGE), icon::LARGE);
        assert_eq!(icon::for_button(button::MEDIUM), icon::MEDIUM);
        assert_eq!(icon::for_button(button::SMALL), icon::SMALL);
    }
}
