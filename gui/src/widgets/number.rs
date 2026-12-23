//! The number field's text and the room it takes: the value is always drawn at the field's font with every decimal it has, and
//! the field is never narrower than that needs ([`need`]), whatever width its caller asks for (issue #11).
use eframe::egui::{self, Response, Ui};

/// The width of the step arrows at the right of a number field.
pub const ARROW_W: f32 = 16.0;
/// The room the number field leaves on each side of its text.
pub const TEXT_PAD: f32 = 5.0;

/// Whole digits beyond which an upper limit stands for "no real limit" and counts as the widest number of this many digits.
pub const MAX_DIGITS: usize = 3;

/// A number field `width` points wide, or as wide as it needs when that is more (see [`need`]; the height is the theme's
/// control height): `dec` decimals (as [`super::fmt_val`] trims them) or, for inches with fractions on, a fraction. Typing,
/// units, steps, Enter and Esc work as in [`super::num_with`].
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
    super::num_impl(ui, [width, h], v, lo, hi, dec, "", unit_mm)
}

/// The width a number field needs at the current font to show `v` and what it may be given next, whole and at full size: `v`
/// and the limits `lo..=hi` as they are, the widest number with as many digits as the limits allow (at most [`MAX_DIGITS`]:
/// a larger limit only means "no real limit") and `dec` decimals, the same with a minus sign where the field takes one, and
/// the widest fraction when `frac`; then the padding on both sides and the step arrows. `suffix` follows every number.
pub fn need(ui: &Ui, v: f64, (lo, hi): (f64, f64), dec: usize, frac: bool, suffix: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = |t: &str| {
        ui.painter()
            .layout_no_wrap(
                format!("{t}{suffix}"),
                font.clone(),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x
    };
    let widest_digit = ('0'..='9')
        .max_by(|a, b| width(&a.to_string()).total_cmp(&width(&b.to_string())))
        .unwrap_or('8');
    // the widest text of `digits` whole digits at the precision: decimals, or for inches a fraction (and a small value's decimals)
    let fill = |digits: usize, neg: bool| -> Vec<String> {
        let sign = if neg { "-" } else { "" };
        let whole: String = std::iter::repeat_n(widest_digit, digits.max(1)).collect();
        let decimals: String = std::iter::repeat_n(widest_digit, dec).collect();
        let mut out = vec![if dec == 0 {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{decimals}")
        }];
        if frac {
            let den = super::fraction_denom();
            let num: String = (den - 1).to_string();
            out.push(format!("{sign}{whole} {num}/{den}"));
        }
        out
    };
    // an open limit (no maximum) counts as the most digits measured
    let digits = |x: f64| {
        if x.is_finite() {
            (x.abs().max(1.0).log10().floor() as usize + 1).min(MAX_DIGITS)
        } else {
            MAX_DIGITS
        }
    };
    let mut texts: Vec<String> = [v, lo]
        .into_iter()
        .filter(|x| x.is_finite())
        .map(|x| text(x, dec, frac))
        .collect();
    let wide = digits(hi.abs().max(lo.abs()));
    texts.extend(fill(digits(hi), false));
    if lo < 0.0 {
        texts.extend(fill(wide, true));
    }
    let text_w = texts.iter().map(|t| width(t)).fold(0.0_f32, f32::max);
    (text_w + 2.0 * TEXT_PAD + ARROW_W + 2.0).ceil()
}

/// The text of a value with `dec` decimals, or a fraction of an inch when `frac` (see [`super::fmt_inch`]).
pub fn text(v: f64, dec: usize, frac: bool) -> String {
    if frac {
        super::fmt_inch(v, dec, true)
    } else {
        super::fmt_val(v, dec)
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
        /// The line that drew the field, and what it was given.
        pub at: String,
        pub made: Made,
    }
    /// What a number field was made for: its limits and decimals in the shown unit, mm per unit for a length, and the text
    /// that says its value whole.
    #[derive(Clone, Debug)]
    pub struct Made {
        pub lo: f64,
        pub hi: f64,
        pub dec: usize,
        pub unit_mm: Option<f64>,
        pub frac: bool,
        pub whole: String,
    }
    fn key() -> egui::Id {
        egui::Id::unique("number_texts_drawn_for_tests")
    }
    #[allow(clippy::too_many_arguments)] // what one field drew, handed over once
    pub(in crate::widgets) fn push(
        ctx: &egui::Context,
        field: Rect,
        text_area: Rect,
        clip: Rect,
        g: &egui::Galley,
        pos: Pos2,
        at: &std::panic::Location,
        made: Made,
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
            rect: Rect::from_min_size(pos, g.size()),
            text: g.text().to_string(),
            size,
            at: format!("{}:{}", at.file(), at.line()),
            made,
        };
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Text>>(key()).push(t));
    }
    pub fn take(ctx: &egui::Context) -> Vec<Text> {
        ctx.data_mut(|d| d.remove_temp::<Vec<Text>>(key()))
            .unwrap_or_default()
    }
}
