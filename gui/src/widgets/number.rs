//! The number field's text: how it is fitted into the box. [`whole`] draws the value at the field's font and every decimal it
//! has, for fields sized to their text (`crate::fields::number`, plan *Form layout* rule 2); [`fit_text`] is the older way,
//! for the fields that callers still give a width of their own: the text shrinks and loses decimals until it fits.
use eframe::egui::{self, Response, Ui};

/// The width of the step arrows at the right of a number field.
pub const ARROW_W: f32 = 16.0;
/// The room the number field leaves on each side of its text.
pub const TEXT_PAD: f32 = 5.0;

/// A number field `width` points wide (the given height is the theme's control height) whose text is never made smaller and
/// never loses decimals: `dec` decimals (as [`super::fmt_val`] trims them) or, for inches with fractions on, a fraction. The
/// caller sizes it to its text (`crate::fields::number::need_width`); a text that is still too long is clipped, not shrunk.
/// Typing, units, steps, Enter and Esc work as in [`super::num_with`].
#[track_caller]
pub fn num_whole(
    ui: &mut Ui,
    width: f32,
    v: &mut f64,
    lo: f64,
    hi: f64,
    dec: usize,
    unit_mm: Option<f64>,
) -> Response {
    let h = ui.spacing().interact_size.y;
    super::num_impl(ui, [width, h], v, lo, hi, dec, "", unit_mm, true)
}

/// The text of a value with `dec` decimals, or a fraction of an inch when `frac` (see [`super::fmt_inch`]).
pub fn text(v: f64, dec: usize, frac: bool) -> String {
    if frac {
        super::fmt_inch(v, dec, true)
    } else {
        super::fmt_val(v, dec)
    }
}

/// `text` laid out whole, at `font`.
pub(super) fn whole(
    ui: &Ui,
    font: &egui::FontId,
    col: egui::Color32,
    text: String,
) -> (String, std::sync::Arc<egui::Galley>) {
    let g = ui.painter().layout_no_wrap(text.clone(), font.clone(), col);
    (text, g)
}

/// The text of a number field made to fit `room` points: the text is made smaller (down to 50 %), and when it still does not fit,
/// decimals are dropped one by one, down to `floor` (3 in inches: XX.XXX is the least anyone wants to lose; below that the text only gets smaller and is clipped), the value itself keeps them; clicking the field shows them. A fraction that does not fit becomes a decimal (the closure gets `d == dec` only for the first try). `text_for(d)` is the text with `d` decimals.
pub fn fit_text(
    ui: &Ui,
    font: &egui::FontId,
    col: egui::Color32,
    room: f32,
    text_for: impl Fn(usize) -> String,
    dec: usize,
    floor: usize,
) -> (String, std::sync::Arc<egui::Galley>) {
    let mut d = dec;
    loop {
        let text = text_for(d);
        let mut g = ui.painter().layout_no_wrap(text.clone(), font.clone(), col);
        if g.size().x <= room {
            return (text, g);
        }
        // the size is made smaller step by step: the width does not follow the size exactly (glyphs are placed on whole pixels)
        let mut f = 1.0f32;
        while g.size().x > room && f > 0.5 {
            f *= 0.94;
            g = ui.painter().layout_no_wrap(
                text.clone(),
                egui::FontId::new(font.size * f, font.family.clone()),
                col,
            );
        }
        if g.size().x <= room || d <= floor {
            return (text, g);
        }
        d -= 1;
    }
}

/// What the tests read back: where each number field drew its text, at which size, inside which box.
#[cfg(test)]
pub mod drawn {
    use eframe::egui::{self, Pos2, Rect};
    #[derive(Clone, Debug)]
    pub struct Text {
        /// The whole field and the part left of the arrows the text belongs in.
        pub field: Rect,
        pub text_area: Rect,
        /// What the text is clipped to.
        pub clip: Rect,
        /// Where the text was drawn, its words and its font size.
        pub rect: Rect,
        pub text: String,
        pub size: f32,
    }
    fn key() -> egui::Id {
        egui::Id::unique("number_texts_drawn_for_tests")
    }
    pub(in crate::widgets) fn push(
        ctx: &egui::Context,
        field: Rect,
        text_area: Rect,
        clip: Rect,
        g: &egui::Galley,
        at: Pos2,
    ) {
        let size = g
            .job
            .sections
            .first()
            .map_or(0.0, |s| s.format.font_id.size);
        let t = Text {
            field,
            text_area,
            clip,
            rect: Rect::from_min_size(at, g.size()),
            text: g.text().to_string(),
            size,
        };
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Text>>(key()).push(t));
    }
    pub fn take(ctx: &egui::Context) -> Vec<Text> {
        ctx.data_mut(|d| d.remove_temp::<Vec<Text>>(key()))
            .unwrap_or_default()
    }
}
