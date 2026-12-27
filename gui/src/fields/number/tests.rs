//! The shared numeric control draws its value whole: at the field's font, every decimal of the display precision, inside the
//! part of the field left of the arrows, at text scale 1 and 1.5 (`docs/engineering/interface.md`, *Form rows*).
use super::*;
use crate::fields::row::Section;
use crate::widgets::number::{drawn, TEXT_PAD};
use eframe::egui::{self, Pos2, Rect};

/// A context styled as the app is, with the UI font `size` px (14.67 is text scale 1, 22 is 1.5).
pub(crate) fn styled(size: f32) -> egui::Context {
    let ctx = egui::Context::default();
    let mut t = crate::theme::for_mode(
        "light",
        crate::theme::Colours::Brand,
        &crate::theme::Desktop::default(),
    );
    t.size = size;
    crate::theme::apply_style(&ctx, &t);
    ctx
}

/// Draws `add` a few frames in a `w` wide panel with the display units given; returns the number texts of the last frame.
pub(crate) fn frames(
    ctx: &egui::Context,
    w: f32,
    inches: bool,
    fractions: bool,
    mut add: impl FnMut(&mut Ui),
) -> Vec<drawn::Text> {
    let mut texts = vec![];
    for i in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 900.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        drawn::take(ctx);
        let _ = crate::headless::run_ui(ctx, input, |ui| {
            crate::widgets::set_inches(ui.ctx(), inches);
            crate::widgets::set_fractions(ui.ctx(), fractions);
            egui::CentralPanel::default().show(ui, |ui| add(ui));
        });
        texts = drawn::take(ctx);
    }
    texts
}

/// Draws the whole app `a` a few frames in a window tall enough for a whole operation card at text scale 1.5 (the panel draws
/// only what is scrolled into view); returns the number texts of the last frame.
pub(crate) fn frames_app(ctx: &egui::Context, a: &mut crate::app::App) -> Vec<drawn::Text> {
    let mut texts = vec![];
    for i in 0..8 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(2400.0, 1600.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        drawn::take(ctx);
        let _ = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
        texts = drawn::take(ctx);
    }
    texts
}

/// The default UI font size: text scale 1.
const FONT_1: f32 = 11.0 * 96.0 / 72.0;

const LENGTH: FieldKind = FieldKind::Length {
    min: 0.01,
    max: 1000.0,
    speed: 0.25,
    decimals: 2,
};
const ANGLE: FieldKind = FieldKind::Angle {
    min: -180.0,
    max: 180.0,
};

#[test]
fn the_value_is_drawn_whole_at_the_field_font_inside_the_field() {
    crate::widgets::set_inch_precision(4, 64);
    crate::widgets::set_mm_decimals(2);
    // (kind, value in mm or degrees, inches, fractions, the text the field must show)
    let cases = [
        (LENGTH, 10.5, false, false, "10.5"),
        (LENGTH, 0.2067 * 25.4, true, false, "0.2067"),
        (LENGTH, 405.60625, true, true, "15 31/32"),
        (LENGTH, 999.99, false, false, "999.99"),
        (ANGLE, -45.5, false, false, "-45.5"),
        (ANGLE, -179.9, false, false, "-179.9"),
        (ANGLE, 22.25, false, false, "22.25"),
    ];
    for size in [FONT_1, 22.0] {
        let ctx = styled(size);
        for (kind, v, inches, fractions, want) in cases {
            let mut x = v;
            let mut need = 0.0;
            let mut font = 0.0;
            let texts = frames(&ctx, 360.0, inches, fractions, |ui| {
                need = need_width(ui, kind, x);
                font = egui::TextStyle::Button.resolve(ui.style()).size;
                Section::new("one")
                    .number("v", "Value", kind, &mut x)
                    .show(ui);
            });
            let case = format!("{want} at {size}px");
            assert_eq!(texts.len(), 1, "{case}: {texts:?}");
            let t = &texts[0];
            assert_eq!(t.text, want, "{case}: the full value, no decimal dropped");
            assert_eq!(t.size, font, "{case}: the field's own font, never smaller");
            assert!(
                t.text_area.expand(0.5).contains_rect(t.rect),
                "{case}: the text {:?} lies inside the field's text area {:?}",
                t.rect,
                t.text_area
            );
            assert!(
                t.rect.left() >= t.text_area.left() + TEXT_PAD - 0.5,
                "{case}: room is left before the text"
            );
            assert!(
                (t.field.width() - need).abs() < 0.5,
                "{case}: the field is as wide as it needs ({} vs {need})",
                t.field.width()
            );
            assert_eq!(x, v, "{case}: drawing changes nothing");
        }
    }
}

#[test]
fn the_width_covers_the_limits_and_the_widest_steps() {
    crate::widgets::set_inch_precision(4, 64);
    crate::widgets::set_mm_decimals(2);
    let ctx = styled(FONT_1);
    let mut w = [0.0_f32; 6];
    let _ = frames(&ctx, 360.0, false, false, |ui| {
        w[0] = need_width(ui, LENGTH, 1.0);
        w[1] = need_width(ui, LENGTH, 0.5);
        // a value typed past the representative limit widens the field
        w[2] = need_width(ui, LENGTH, 1234567.25);
        w[3] = need_width(ui, ANGLE, 1.0);
        w[4] = need_width(
            ui,
            FieldKind::Angle {
                min: 0.0,
                max: 180.0,
            },
            1.0,
        );
        w[5] = need_width(ui, FieldKind::Count { min: 1, max: 9 }, 3.0);
    });
    assert_eq!(w[0], w[1], "the width does not follow small values");
    assert!(w[2] > w[0]);
    assert!(
        w[3] > w[4],
        "room for a minus sign where the field takes one"
    );
    assert!(w[5] < w[4]);
    let mut frac = [0.0_f32; 2];
    let _ = frames(&ctx, 360.0, true, false, |ui| {
        frac[0] = need_width(ui, LENGTH, 1.0);
    });
    let _ = frames(&ctx, 360.0, true, true, |ui| {
        frac[1] = need_width(ui, LENGTH, 1.0);
    });
    assert!(frac[1] > frac[0], "fractions such as 39 63/64 are wider");
}

#[test]
fn larger_text_gets_a_wider_field_not_smaller_text() {
    let mut w = [0.0_f32; 2];
    for (i, size) in [FONT_1, 22.0].into_iter().enumerate() {
        let ctx = styled(size);
        let _ = frames(&ctx, 360.0, false, false, |ui| {
            w[i] = need_width(ui, LENGTH, 10.5);
        });
    }
    assert!(w[1] > w[0] * 1.3, "{w:?}");
}

/// A caller that asks for less room than the text needs gets what it needs: the value keeps every decimal and its font size,
/// and nothing is cut off.
#[test]
fn a_field_asked_for_too_narrow_is_as_wide_as_its_text_needs() {
    crate::widgets::set_mm_decimals(2);
    for size in [FONT_1, 22.0] {
        let ctx = styled(size);
        let mut font = 0.0;
        let mut x = 999.99;
        let texts = frames(&ctx, 360.0, false, false, |ui| {
            font = egui::TextStyle::Button.resolve(ui.style()).size;
            let _ = crate::widgets::num_whole(ui, 40.0, &mut x, 0.01, 1000.0, 2, Some(1.0));
            let _ = crate::widgets::len(ui, [40.0, 24.0], &mut x, 0.01, 1000.0, 0.1, 2, "");
        });
        assert_eq!(texts.len(), 2, "{texts:?}");
        for t in &texts {
            assert_eq!(t.text, "999.99", "every decimal stays");
            assert_eq!(t.size, font, "the field's own font, not a smaller one");
            assert!(
                t.text_area.expand(0.5).contains_rect(t.rect) && t.clip == t.field,
                "the text {:?} lies inside the field {:?}",
                t.rect,
                t.field
            );
        }
    }
}

/// A length with no maximum (an open limit such as a clearing pass's) measures as the most digits, and does not overflow.
#[test]
fn an_open_limit_measures_as_the_most_digits() {
    let ctx = styled(FONT_1);
    let mut w = [0.0_f32; 2];
    let open = FieldKind::Length {
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        speed: 0.25,
        decimals: 2,
    };
    let _ = frames(&ctx, 360.0, false, false, |ui| {
        w[0] = need_width(ui, open, 1.0);
        w[1] = need_width(ui, LENGTH, 1.0);
    });
    assert!(w[0].is_finite() && w[0] >= w[1], "{w:?}");
}
