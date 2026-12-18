//! The shared numeric control of a form row: a number field sized to the text it has to show (plan *Form layout* rule 2), never
//! one whose text is shrunk or cut to fewer decimals to fit a width chosen for it.
//!
//! [`need_width`] is the width a field needs at the current font, display units and precision, from what it may show:
//! - its current value, at the display precision (mm decimals, decimal inches, or a fraction of an inch with fractions on);
//! - its lower limit, and its upper limit as a representative value: a limit with more than [`MAX_DIGITS`] whole digits in the
//!   shown unit (1000 mm, which only means "no real limit") counts as the widest number with that many digits. A value typed
//!   past it still widens the field, because the current value always counts;
//! - where the field takes negative values, the widest of those limits with a minus sign;
//! - the decimal places of the precision filled with the widest digit of the font, and for inches with fractions the widest
//!   fraction of the smallest fraction set (`63/64`), so that a value the user steps to is never wider than the field;
//! - then the edit padding on both sides and the step arrows.
use eframe::egui::{self, Response, Ui};
use patiocnc_core::settings::FieldKind;

use crate::widgets::{self, NumberKind, ARROW_W, TEXT_PAD};

/// Whole digits beyond which an upper limit stands for "no real limit" and counts as the widest number of this many digits.
pub const MAX_DIGITS: usize = 3;

/// How a numeric kind shows its value: decimals, the size of its unit in mm (lengths only) and whether inches show fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// The kind's limits in the shown unit.
    pub lo: f64,
    pub hi: f64,
    pub dec: usize,
    /// mm per shown unit, for a length; `None` for any other number.
    pub unit_mm: Option<f64>,
    pub frac: bool,
}

/// How `kind` shows its value with the current display units and precision; `None` for a kind that is not a number.
pub fn shown(ui: &Ui, kind: FieldKind) -> Option<Shown> {
    let plain = |lo: f64, hi: f64, dec: usize| Shown {
        lo,
        hi,
        dec,
        unit_mm: None,
        frac: false,
    };
    Some(match kind {
        FieldKind::Length {
            min, max, decimals, ..
        } => {
            let k = widgets::len_k(ui);
            let inch = k > 1.0;
            Shown {
                lo: min / k,
                hi: max / k,
                dec: if inch {
                    widgets::inch_decimals(decimals)
                } else {
                    widgets::mm_decimals(decimals)
                },
                unit_mm: Some(k),
                frac: inch && widgets::fractions(ui),
            }
        }
        FieldKind::Angle { min, max } => plain(min, max, 2),
        FieldKind::Count { min, max } => plain(min as f64, max as f64, 0),
        FieldKind::Percent { min, max } | FieldKind::Seconds { min, max } => plain(min, max, 2),
        _ => return None,
    })
}

/// The unit written after a value of `kind`: the display unit of a length, `°`, `%` or `s`; empty for a count or a kind that
/// is not a number.
pub fn unit(ui: &Ui, kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Length { .. } => widgets::len_unit(ui),
        FieldKind::Angle { .. } => "°",
        FieldKind::Percent { .. } => "%",
        FieldKind::Seconds { .. } => patiocnc_core::i18n::tr("s"),
        _ => "",
    }
}

/// The text a field of kind `kind` shows for `v` (in mm for a length), as the field draws it.
pub fn text(ui: &Ui, kind: FieldKind, v: f64) -> String {
    match shown(ui, kind) {
        Some(s) => widgets::number::text(v / s.unit_mm.unwrap_or(1.0), s.dec, s.frac),
        None => String::new(),
    }
}

/// The width a numeric field of kind `kind` holding `v` (mm for a length) needs at the current font (see the module help for
/// what it measures). 0 for a kind that is not a number.
pub fn need_width(ui: &Ui, kind: FieldKind, v: f64) -> f32 {
    shown(ui, kind).map_or(0.0, |s| need_shown(ui, s, v))
}

/// [`need_width`] for a plain number that is not a field kind (a spindle speed, a feed): `dec` decimals within `lo..=hi`.
pub fn need_plain(ui: &Ui, lo: f64, hi: f64, dec: usize, v: f64) -> f32 {
    let s = Shown {
        lo,
        hi,
        dec,
        unit_mm: None,
        frac: false,
    };
    need_shown(ui, s, v)
}

fn need_shown(ui: &Ui, s: Shown, v: f64) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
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
        let decimals: String = std::iter::repeat_n(widest_digit, s.dec).collect();
        let mut out = vec![if s.dec == 0 {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{decimals}")
        }];
        if s.frac {
            let den = widgets::fraction_denom();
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
    let shown_v = v / s.unit_mm.unwrap_or(1.0);
    let mut texts: Vec<String> = [shown_v, s.lo]
        .into_iter()
        .filter(|x| x.is_finite())
        .map(|x| widgets::number::text(x, s.dec, s.frac))
        .collect();
    let wide = digits(s.hi.abs().max(s.lo.abs()));
    texts.extend(fill(digits(s.hi), false));
    if s.lo < 0.0 {
        texts.extend(fill(wide, true));
    }
    let text_w = texts.iter().map(|t| width(t)).fold(0.0_f32, f32::max);
    (text_w + 2.0 * TEXT_PAD + ARROW_W + 2.0).ceil()
}

/// The numeric control of kind `kind`, `width` wide (at least [`need_width`] for its value, as the form row gives it), editing
/// `v` (mm for a length; whole numbers for a count) within the kind's limits. Its text is never shrunk and keeps its decimals.
#[track_caller]
pub fn number(ui: &mut Ui, width: f32, kind: FieldKind, v: &mut f64) -> Response {
    let Some(s) = shown(ui, kind) else {
        return ui.label("");
    };
    let k = s.unit_mm.unwrap_or(1.0);
    let mut x = *v / k;
    let r = if let FieldKind::Angle { .. } = kind {
        // an angle steps by the angle step of the preferences
        widgets::with_kind(ui, NumberKind::Angle, |ui| {
            widgets::num_whole(ui, width, &mut x, s.lo, s.hi, s.dec, None)
        })
    } else {
        widgets::num_whole(ui, width, &mut x, s.lo, s.hi, s.dec, s.unit_mm)
    };
    if r.changed() {
        let nx = x * k;
        *v = match kind {
            FieldKind::Count { min, max } => (nx.round() as i64).clamp(min, max) as f64,
            FieldKind::Length { min, max, .. } => nx.clamp(min, max),
            _ => nx,
        };
    }
    r
}

/// The kind of a length of `lo..=hi` mm shown with two decimals (in mm; inches get their own precision).
pub fn len_kind(lo: f64, hi: f64) -> FieldKind {
    FieldKind::Length {
        min: lo,
        max: hi,
        speed: 0.25,
        decimals: 2,
    }
}

/// A length field of `lo..=hi` mm at least `width` wide and never narrower than its text ([`need_width`]), for a panel that
/// places its own fields (the stock, the clamps, an import's placement). True when the value changed.
pub fn length(ui: &mut Ui, width: f32, v: &mut f64, lo: f64, hi: f64) -> bool {
    let kind = len_kind(lo, hi);
    let w = width.max(need_width(ui, kind, *v));
    number(ui, w, kind, v).changed()
}

/// A plain number `width` wide (at least [`need_plain`]) with `dec` decimals within `lo..=hi`, stepping as `kind` does: the
/// same field as [`number`], for a value that is not a field kind.
pub fn plain(
    ui: &mut Ui,
    width: f32,
    v: &mut f64,
    (lo, hi, dec): (f64, f64, usize),
    kind: NumberKind,
) -> Response {
    widgets::with_kind(ui, kind, |ui| {
        widgets::num_whole(ui, width, v, lo, hi, dec, None)
    })
}

#[cfg(test)]
pub(crate) mod tests;
