//! The look of a message, in one place: a level (error, warning or news) has one colour and one sign wherever it is shown
//! (the banner, the bars under the view tabs, the notes in dialogs, warnings in the panels and the update window).
use crate::app::Level;
use eframe::egui::{self, Color32, Pos2};

/// The colour of a level's text and sign. Softer than pure red or orange on the dark theme, which is hard to read.
/// The hues are the theme's status tokens (`theme::status`), the same with either colour choice.
pub fn colour(level: Level, dark: bool) -> Color32 {
    let s = crate::theme::status(dark);
    match level {
        Level::Error => s.error,
        Level::Warning => s.warning,
        Level::Info => s.info,
    }
}

/// Paints the sign of a level centred on `c`: a circle with "!" for an error, a triangle with "!" for a warning, a circle with "i" for news.
pub fn paint_sign(p: &egui::Painter, c: Pos2, level: Level, col: Color32) {
    paint_sign_sized(p, c, level, col, 8.0);
}

/// [`paint_sign`] at radius `r` (8 for the standard sign).
pub fn paint_sign_sized(p: &egui::Painter, c: Pos2, level: Level, col: Color32, r: f32) {
    let k = r / 8.0;
    let v = |x: f32, y: f32| egui::vec2(x * k, y * k);
    // the sign's ink: white on the light theme's deep hues, dark on the dark theme's soft ones
    let ink = crate::theme::ink_on(col);
    let stroke = egui::Stroke::new((1.8 * k).max(1.0), ink);
    match level {
        Level::Error => {
            p.circle_filled(c, r, col);
            p.line_segment([c + v(0.0, -3.5), c + v(0.0, 1.0)], stroke);
            p.circle_filled(c + v(0.0, 4.0), 1.1 * k, ink);
        }
        Level::Warning => {
            let tri = vec![c + v(0.0, -8.5), c + v(9.0, 7.0), c + v(-9.0, 7.0)];
            p.add(egui::Shape::convex_polygon(
                tri,
                col,
                egui::Stroke::new(1.6 * k, col),
            ));
            p.line_segment([c + v(0.0, -2.5), c + v(0.0, 2.0)], stroke);
            p.circle_filled(c + v(0.0, 4.6), 1.0 * k, ink);
        }
        Level::Info => {
            p.circle_filled(c, r, col);
            p.circle_filled(c + v(0.0, -3.8), 1.1 * k, ink);
            p.line_segment([c + v(0.0, -0.8), c + v(0.0, 4.5)], stroke);
        }
    }
}

const SIGN: egui::Vec2 = egui::vec2(18.0, 20.0);
const SIGN_GAP: f32 = 6.0;

/// The sign as a widget.
pub fn sign(ui: &mut egui::Ui, level: Level) {
    let (r, _) = ui.allocate_exact_size(SIGN, egui::Sense::hover());
    paint_sign(
        ui.painter(),
        r.center(),
        level,
        colour(level, ui.visuals().dark_mode),
    );
}

/// How high [`line`] is with `text` (as shown) in `width`.
pub fn height(ui: &egui::Ui, text: &str, width: f32) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let room = (width - SIGN.x - SIGN_GAP).max(1.0);
    let text = ui
        .painter()
        .layout(text.to_owned(), font, Color32::PLACEHOLDER, room);
    text.size().y.max(SIGN.y)
}

/// A message in a window or a panel: the level's sign, then the text in the level's colour, wrapping.
pub fn line(ui: &mut egui::Ui, level: Level, text: &str) -> egui::Response {
    let col = colour(level, ui.visuals().dark_mode);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = SIGN_GAP;
        sign(ui, level);
        ui.add(
            egui::Label::new(egui::RichText::new(crate::widgets::localize(ui, text)).color(col))
                .wrap(),
        )
    })
    .inner
}

/// How the values that a machine's limits give a tool are said: a warning when they are hard on it.
pub fn held(held: &patiocnc_core::model::Held) -> Level {
    match held.strain {
        Some(_) => Level::Warning,
        None => Level::Info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_has_its_own_colour_in_both_themes() {
        for dark in [true, false] {
            let c = [Level::Error, Level::Warning, Level::Info].map(|l| colour(l, dark));
            assert!(c[0] != c[1] && c[1] != c[2] && c[0] != c[2], "{c:?}");
        }
        // and the colours are the ones the banner has always had
        assert_eq!(
            colour(Level::Warning, true),
            Color32::from_rgb(0xff, 0x95, 0x2e)
        );
    }

    /// A message is raised with `say` and its level, never by setting the banner's text directly (which shows as an error whatever it is).
    #[test]
    fn nothing_sets_the_banner_text_without_a_level() {
        fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, bad);
                    continue;
                }
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                // `say` itself, the preview that puts the banner back as it was, and the model and picture tools' own fields are the exceptions
                if !name.ends_with(".rs")
                    || [
                        "msg.rs",
                        "edit.rs",
                        "chrome.rs",
                        "preview.rs",
                        "model3d.rs",
                        "picrelief.rs",
                    ]
                    .contains(&name.as_str())
                {
                    continue;
                }
                for (n, l) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
                    if l.contains("ui.error = Some(")
                        || l.contains("app.error = Some(")
                        || l.contains("self.error = Some(")
                        || l.contains("a.error = Some(")
                    {
                        bad.push(format!("{name}:{}", n + 1));
                    }
                }
            }
        }
        let mut bad = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut bad,
        );
        assert!(
            bad.is_empty(),
            "set with app.say(level, text) instead: {bad:?}"
        );
    }

    #[test]
    fn nothing_to_export_is_a_warning_not_an_error() {
        let mut a = crate::app::App::new(None);
        a.edit(None, |d| {
            d.ops.clear();
        });
        a.export_gcode_dialog();
        assert!(a.ui.error.is_some());
        assert_eq!(a.banner_level_now(), Level::Warning);
    }
}
