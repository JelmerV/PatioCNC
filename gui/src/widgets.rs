//! Small shared widgets.
pub mod number;
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Align, Response, Sense, Ui,
};
pub use number::{fit_text, num_whole, ARROW_W, TEXT_PAD};

fn fmt_val(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Whether lengths are shown in inches (the app's Display units setting). Kept in the egui context so every field can ask for it
/// without being handed the app; stored values are always mm.
pub fn set_inches(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("display_inches"), on));
}
pub fn inches(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(egui::Id::unique("display_inches")))
        .unwrap_or(false)
}
/// "mm" or "in", for the unit after a length field.
pub fn len_unit(ui: &Ui) -> &'static str {
    if inches(ui) {
        "in"
    } else {
        "mm"
    }
}
/// The speed unit the app shows (name, mm/min per unit), kept in the context like the length unit.
pub fn set_speed_unit(ctx: &egui::Context, u: (&'static str, f64)) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("display_speed"), u));
}
/// A feed rate given in mm/min, in the shown speed unit with its name ("800 mm/min", "31.5 in/min").
pub fn fmt_speed(ui: &Ui, mm_min: f64) -> String {
    let (n, f) = ui
        .data(|d| d.get_temp::<(&'static str, f64)>(egui::Id::unique("display_speed")))
        .unwrap_or(("mm/min", 1.0));
    format!("{} {}", fmt_val(mm_min / f.max(1e-9), 2), n)
}

/// Whether inch fields show fractions (see `fmt_inch`).
pub fn set_fractions(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("display_fractions"), on));
}
/// Whether the cards (operations, Clamps) show their explanatory sentences (Preferences, Appearance; set once a frame).
pub fn set_card_notes(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("card_notes"), on));
}
/// Whether the operation cards show their advanced options (set once a frame from the app; the toggle in a card changes it, and the app
/// reads it back after the frame, see `main.rs`).
pub fn set_op_advanced(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_advanced"), on));
}
pub fn op_advanced(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("op_advanced")))
        .unwrap_or(false)
}
pub fn card_notes(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(egui::Id::unique("card_notes")))
        .unwrap_or(true)
}
pub fn fractions(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(egui::Id::unique("display_fractions")))
        .unwrap_or(false)
}

/// A message written in mm, with its lengths in the shown unit (see `units::localize`).
pub fn localize(ui: &Ui, text: &str) -> String {
    crate::units::localize(text, inches(ui), fractions(ui))
}

/// How inch values are shown (Preferences, Units): the decimals of a typical length field (4: 12.3456; a field that shows two decimals in
/// mm shows this many in inches, one that shows more or fewer keeps the difference) and the smallest fraction of an inch (1/64 ...).
/// Kept for the whole program, set once per frame by the app.
static INCH_DECIMALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(4);
static FRACTION_DENOM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(64);
/// The smallest fractions of an inch that can be chosen.
pub const FRACTION_DENOMS: [u32; 7] = [2, 4, 8, 16, 32, 64, 128];
pub fn set_inch_precision(decimals: usize, denom: u32) {
    INCH_DECIMALS.store(decimals.clamp(2, 5), std::sync::atomic::Ordering::Relaxed);
    FRACTION_DENOM.store(
        if FRACTION_DENOMS.contains(&denom) {
            denom as u64
        } else {
            64
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}
/// How many decimals a typical length field shows in millimetres (Preferences, Units: 0 to 2, 2 unless changed). A field that shows more
/// or fewer than the typical two keeps the difference. Only what is shown: the value keeps what was typed.
static MM_DECIMALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);
pub fn set_mm_decimals(decimals: usize) {
    MM_DECIMALS.store(decimals.min(2), std::sync::atomic::Ordering::Relaxed);
}
/// The decimals shown in mm by a field made for `dec` of them.
pub fn mm_decimals(dec: usize) -> usize {
    mm_decimals_for(MM_DECIMALS.load(std::sync::atomic::Ordering::Relaxed), dec)
}
fn mm_decimals_for(setting: usize, dec: usize) -> usize {
    (setting.min(2) as i64 + dec as i64 - 2).clamp(0, 5) as usize
}
/// The decimals a mm length field starts with when it is clicked to be typed in: never fewer than it was made for, so that a setting that
/// shows less does not hide the value while it is edited.
fn mm_edit_decimals(shown: usize) -> usize {
    mm_edit_decimals_for(
        MM_DECIMALS.load(std::sync::atomic::Ordering::Relaxed),
        shown,
    )
}
fn mm_edit_decimals_for(setting: usize, shown: usize) -> usize {
    shown + 2usize.saturating_sub(setting)
}
/// The decimals of an inch field whose mm version shows `mm_dec` decimals.
pub fn inch_decimals(mm_dec: usize) -> usize {
    (INCH_DECIMALS.load(std::sync::atomic::Ordering::Relaxed) as i64 + mm_dec as i64 - 2)
        .clamp(1, 6) as usize
}
pub(crate) fn fraction_denom() -> u64 {
    FRACTION_DENOM.load(std::sync::atomic::Ordering::Relaxed)
}

/// An inch value as an exact fraction of an inch (to the smallest fraction: `3/16`, `1 3/16`), when it is one.
fn exact_fraction(v: f64, den: u64) -> Option<String> {
    let n = (v.abs() * den as f64).round();
    if n > 0.0 && (v.abs() * den as f64 - n).abs() < 0.03 * den as f64 / 64.0 {
        Some(fraction_text(v, n as u64, den))
    } else {
        None
    }
}

fn fraction_text(v: f64, n: u64, den0: u64) -> String {
    let (whole, mut rest, mut den) = (n / den0, n % den0, den0);
    while rest != 0 && rest % 2 == 0 {
        rest /= 2;
        den /= 2;
    }
    let sign = if v < 0.0 { "-" } else { "" };
    if rest == 0 {
        format!("{sign}{whole}")
    } else if whole == 0 {
        format!("{sign}{rest}/{den}")
    } else {
        format!("{sign}{whole} {rest}/{den}")
    }
}

/// An inch value for display: with `frac`, as a fraction of an inch to the nearest smallest fraction (`3/16`, `2 1/4`) from 1/16 up, and when
/// it is an exact fraction below that; otherwise (and for the tiny values of tolerances) as a decimal.
pub fn fmt_inch(v: f64, dec: usize, frac: bool) -> String {
    fmt_inch_with(v, dec, frac, fraction_denom())
}

/// [`fmt_inch`] with the smallest fraction given (one of [`FRACTION_DENOMS`]).
pub fn fmt_inch_with(v: f64, dec: usize, frac: bool, den: u64) -> String {
    if frac {
        if let Some(t) = exact_fraction(v, den) {
            return t;
        }
        // from 1/16 up, and never a value that would round to nothing (0.1 in to the nearest 1/2 stays a decimal)
        if v.abs() >= (1.0_f64 / 16.0).max(0.5 / den as f64) {
            return fraction_text(v, (v.abs() * den as f64).round() as u64, den);
        }
    }
    fmt_val(v, dec)
}

/// What a field starts with when it is clicked to be typed in: an exact fraction, or else the number to its decimals, so that
/// leaving it as it is changes nothing.
fn fmt_inch_edit(v: f64, dec: usize, frac: bool) -> String {
    if frac {
        if let Some(t) = exact_fraction(v, fraction_denom()) {
            return t;
        }
    }
    fmt_val(v, dec)
}

/// mm per shown unit.
pub fn len_k(ui: &Ui) -> f64 {
    if inches(ui) {
        25.4
    } else {
        1.0
    }
}

/// Step in mm for lengths, or in the field's own units for other numbers.
pub fn set_number_step(ctx: &egui::Context, step: f64) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("number_step"), step));
}
/// Steps are stored in mm, degrees, mm/min and rpm, regardless of displayed units.
#[derive(Clone, Copy, Debug)]
pub enum NumberKind {
    Angle,
    Feed(f64),
    Rpm,
}
pub fn set_steps(ctx: &egui::Context, steps: [f64; 4]) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("number_steps"), steps));
}
fn number_steps(ui: &Ui) -> [f64; 4] {
    ui.data(|d| d.get_temp(egui::Id::unique("number_steps")))
        .unwrap_or([1.0, 1.0, 50.0, 100.0])
}
#[allow(clippy::too_many_arguments)] // Standard numeric widget signature matching widgets::num_with
#[track_caller]
pub fn num_kind(
    ui: &mut Ui,
    size: [f32; 2],
    v: &mut f64,
    lo: f64,
    hi: f64,
    speed: f64,
    dec: usize,
    suffix: &str,
    kind: NumberKind,
) -> Response {
    with_kind(ui, kind, |ui| num(ui, size, v, lo, hi, speed, dec, suffix))
}
/// Runs a number field with the step and typing hint of `kind`.
pub fn with_kind<R>(ui: &mut Ui, kind: NumberKind, field: impl FnOnce(&mut Ui) -> R) -> R {
    let steps = number_steps(ui);
    let step = match kind {
        NumberKind::Angle => steps[1],
        NumberKind::Feed(k) => steps[2] / k.max(1e-9),
        NumberKind::Rpm => steps[3],
    };
    let key = egui::Id::unique("number_step_override");
    let previous = ui.data_mut(|d| {
        let p = d.get_temp::<f64>(key);
        d.insert_temp(key, step);
        p
    });
    let hint_key = egui::Id::unique("number_kind_hint");
    let hint = match kind {
        NumberKind::Angle => patiocnc_core::i18n::tr("Angle in degrees"),
        NumberKind::Rpm => patiocnc_core::i18n::tr("Spindle speed in RPM"),
        NumberKind::Feed(_) => patiocnc_core::i18n::tr("Feed in the displayed speed unit"),
    };
    ui.data_mut(|d| d.insert_temp(hint_key, hint.to_string()));
    let response = field(ui);
    ui.data_mut(|d| {
        d.remove::<String>(hint_key);
        if let Some(p) = previous {
            d.insert_temp(key, p);
        } else {
            d.remove::<f64>(key);
        }
    });
    response
}
fn stepped(v: f64, step: f64, direction: f64, lo: f64, hi: f64) -> f64 {
    // Remove binary arithmetic noise without snapping an intentionally typed fractional value to a grid.
    (((v + direction * step) * 1e9).round() / 1e9).clamp(lo, hi)
}

/// How long a step arrow must be held before it starts repeating, and how often it steps after that (seconds).
const HOLD_DELAY: f64 = 0.4;
const HOLD_REPEAT: f64 = 0.08;

/// One arrow of a number field being held down: when it was pressed, how many steps it has taken since, and whether the
/// pointer left it while still down (so it must not repeat again for this press).
#[derive(Clone, Copy)]
struct ArrowHold {
    pressed: f64,
    steps: u32,
    stopped: bool,
}

/// The steps a step arrow has taken `held` seconds after it was pressed: one at once, then one every [`HOLD_REPEAT`] once
/// [`HOLD_DELAY`] has passed. Pure, so the press-and-hold timing can be tested without a pointer.
fn hold_steps_at(held: f64) -> u32 {
    if held < HOLD_DELAY {
        1
    } else {
        2 + ((held - HOLD_DELAY) / HOLD_REPEAT) as u32
    }
}

/// A length field: `v` is in mm, the field shows and takes mm or inches as the Display units say. `lo`, `hi`, `speed` and `dec` are
/// given for mm; in inches the field gets two more decimals (a thousandth of an inch is 0.0254 mm).
#[allow(clippy::too_many_arguments)] // Standard numeric widget signature matching widgets::num_with
#[track_caller]
pub fn len(
    ui: &mut Ui,
    size: [f32; 2],
    v: &mut f64,
    lo: f64,
    hi: f64,
    speed: f64,
    dec: usize,
    suffix: &str,
) -> Response {
    let k = len_k(ui);
    if k == 1.0 {
        return num_with(
            ui,
            size,
            v,
            lo,
            hi,
            speed,
            mm_decimals(dec),
            suffix,
            Some(1.0),
        );
    }
    let mut x = *v / k;
    // inch values are longer (more decimals, fractions): a little more room than the same field in mm
    let r = num_with(
        ui,
        [size[0] + INCH_EXTRA_W, size[1]],
        &mut x,
        lo / k,
        hi / k,
        speed / k,
        inch_decimals(dec),
        suffix,
        Some(k),
    );
    if r.changed() {
        *v = (x * k).clamp(lo, hi);
    }
    r
}

/// A length for a message or a readout, in the shown unit with its name ("12.5 mm", "0.492 in").
pub fn fmt_len(ui: &Ui, mm: f64) -> String {
    if inches(ui) {
        format!(
            "{} in",
            fmt_inch(mm / 25.4, inch_decimals(1), fractions(ui))
        )
    } else {
        format!("{} mm", fmt_val(mm, mm_decimals(2)))
    }
}

/// A small length such as a tolerance, in inches when `inches`, with as many decimals as it needs (up to 4 in mm, 5 in
/// inches) and never as a fraction: "0.005 mm", "0.0002 in". [`fmt_len`] would round it away.
pub fn fmt_fine_len(inches: bool, mm: f64) -> String {
    if inches {
        format!("{} in", fmt_val(mm / 25.4, 5))
    } else {
        format!("{} mm", fmt_val(mm, 4))
    }
}

/// What a number field takes: a decimal (comma or point), a fraction (`1/8`, `3/16`) or a mixed number (`1 3/16`, `1-3/16`), with an
/// optional minus sign. Spaces round it and a trailing inch mark (`"` or `in`) are ignored.
pub fn parse_number(text: &str) -> Option<f64> {
    parse_number_unit(text).map(|(x, _)| x)
}

/// [`parse_number`] for a length in a unit of `unit_mm` mm: a unit typed after the number (`mm`, `cm`, `m`, `in` or `"`) is converted.
pub fn parse_length(text: &str, unit_mm: f64) -> Option<f64> {
    let (x, u) = parse_number_unit(text)?;
    Some(match u {
        Some(u) if (u - unit_mm).abs() > 1e-12 => x * u / unit_mm,
        _ => x,
    })
}

/// The number and, when one is typed after it, the unit as mm per unit.
fn parse_number_unit(text: &str) -> Option<(f64, Option<f64>)> {
    let t = text.trim();
    let low = t.to_lowercase();
    let (body, unit) = if let Some(b) = low.strip_suffix("mm") {
        (b, Some(1.0))
    } else if let Some(b) = low.strip_suffix("cm") {
        (b, Some(10.0))
    } else if let Some(b) = low.strip_suffix("in") {
        (b, Some(25.4))
    } else if let Some(b) = low.strip_suffix('"') {
        (b, Some(25.4))
    } else if let Some(b) = low.strip_suffix('m') {
        (b, Some(1000.0))
    } else {
        (low.as_str(), None)
    };
    parse_plain(body)
        .or_else(|| patiocnc_core::number::evaluate(&body.replace(',', ".")))
        .filter(|x| x.is_finite())
        .map(|x| (x, unit))
}

fn parse_plain(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".");
    if let Ok(x) = t.parse::<f64>() {
        return Some(x);
    }
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim()),
        None => (false, t.as_str()),
    };
    let frac = |s: &str| -> Option<f64> {
        let (n, d) = s.split_once('/')?;
        let (n, d) = (n.trim().parse::<f64>().ok()?, d.trim().parse::<f64>().ok()?);
        (d != 0.0 && n >= 0.0 && d > 0.0).then_some(n / d)
    };
    let v = if let Some(x) = frac(t) {
        x
    } else {
        // a whole number, then a fraction, after a space or a hyphen
        let (w, r) = t.split_once([' ', '-'])?;
        w.trim().parse::<f64>().ok().filter(|w| *w >= 0.0)? + frac(r)?
    };
    Some(if neg { -v } else { v })
}

/// How much wider a length field is in inches than in mm.
pub const INCH_EXTRA_W: f32 = 8.0;

/// Width of a number field in the dialogs.
pub const FIELD_W: f32 = 70.0;

/// A right-aligned numeric field: click to type, or use its up/down step arrows.
/// `speed` is retained for call compatibility; `dec` is the maximum decimals shown.
#[allow(clippy::too_many_arguments)] // Standard numeric widget signature matching widgets::num_with
#[track_caller]
pub fn num(
    ui: &mut Ui,
    size: [f32; 2],
    v: &mut f64,
    lo: f64,
    hi: f64,
    speed: f64,
    dec: usize,
    suffix: &str,
) -> Response {
    num_with(ui, size, v, lo, hi, speed, dec, suffix, None)
}

/// [`num`] for a length: `unit_mm` is the size of the shown unit in mm (1 or 25.4), so that typed text with a unit (`3 mm`, `1/8"`,
/// `2.5cm`) is converted to it.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn num_with(
    ui: &mut Ui,
    size: [f32; 2],
    v: &mut f64,
    lo: f64,
    hi: f64,
    _speed: f64,
    dec: usize,
    suffix: &str,
    unit_mm: Option<f64>,
) -> Response {
    num_impl(ui, size, v, lo, hi, dec, suffix, unit_mm, false)
}

/// The number field. `whole`: `size` is in points as given and the value is drawn whole, at the field's font and every decimal
/// (`number::whole`); otherwise `size` is for the default font size and the text shrinks to fit (`number::fit_text`).
#[allow(clippy::too_many_arguments)]
#[track_caller]
fn num_impl(
    ui: &mut Ui,
    size: [f32; 2],
    v: &mut f64,
    lo: f64,
    hi: f64,
    dec: usize,
    suffix: &str,
    unit_mm: Option<f64>,
    whole: bool,
) -> Response {
    #[cfg(test)]
    numlog::push(
        ui,
        std::panic::Location::caller(),
        size[0],
        hi,
        dec,
        unit_mm,
        suffix,
    );
    // while the field is being typed in, the box under the text is not a stop for the Tab key (the text is), so Shift+Tab goes to the field
    // before and not to this field's own box
    let typing = ui
        .data(|d| d.get_temp::<String>(ui.next_auto_id().with("edit")))
        .is_some();
    let sense = if typing { Sense::CLICK } else { Sense::click() };
    // the widths callers give are for the default font size; larger text gets a wider and taller box
    let k = if whole {
        1.0
    } else {
        crate::theme::text_scale(ui.ctx())
    };
    let box_size = egui::vec2(size[0] * k, size[1] * k);
    let (rect, mut resp) = ui.allocate_exact_size(box_size, sense);
    let id = resp.id;
    let frac = unit_mm.is_some_and(|k| k > 25.0) && fractions(ui);
    let edit_id = id.with("edit");
    let mut editing: Option<String> = ui.data(|d| d.get_temp(edit_id));
    let unit_hint = if let Some(k) = unit_mm {
        if k > 25.0 {
            patiocnc_core::i18n::tr("Length in inches; also accepts mm, cm, m or in").to_string()
        } else {
            patiocnc_core::i18n::tr("Length in millimetres; also accepts mm, cm, m or in")
                .to_string()
        }
    } else {
        ui.data(|d| d.get_temp::<String>(egui::Id::unique("number_kind_hint")))
            .unwrap_or_else(|| suffix.trim().to_string())
    };
    let help=format!("{}\n{}",unit_hint,patiocnc_core::i18n::tr("Calculations: (80-2*6)/3 · Fractions: 1/8 · Enter applies · Esc restores the starting value · Shift+arrows uses 10 steps"));
    // the general help on typing (units, calculations, keys) shows while the field is typed in; hovering the field shows only the help of
    // the setting itself (given with `.tip()`), so that every field does not show the same text
    let arrow_w = number::ARROW_W;
    let arrows = egui::Rect::from_min_max(egui::pos2(rect.right() - arrow_w, rect.top()), rect.max);
    let text_rect = egui::Rect::from_min_max(rect.min, egui::pos2(arrows.left(), rect.bottom()));
    let configured = ui
        .data(|d| d.get_temp::<f64>(egui::Id::unique("number_step_override")))
        .unwrap_or_else(|| {
            if let Some(k) = unit_mm {
                number_steps(ui)[0] / k
            } else {
                ui.data(|d| d.get_temp::<f64>(egui::Id::unique("number_step")))
                    .unwrap_or(1.0)
            }
        });
    let step = if unit_mm.is_none() && dec == 0 {
        configured.round().max(1.0)
    } else {
        configured.max(1e-6)
    };
    let keyboard_focus = resp.has_focus() || ui.memory(|m| m.has_focus(id.with("te")));
    let keyboard = if keyboard_focus {
        ui.input_mut(|i| {
        let index=i.events.iter().position(|event|matches!(event,egui::Event::Key{key:egui::Key::ArrowUp|egui::Key::ArrowDown,pressed:true,modifiers,..} if !modifiers.command && !modifiers.alt));
        index.map(|index|match i.events.remove(index) {
            egui::Event::Key{key,modifiers,..}=> (if modifiers.shift {10.0} else {1.0}) * (if key==egui::Key::ArrowUp {1.0} else {-1.0}),
            _=>unreachable!(),
        })
    })
    } else {
        None
    };
    if let Some(direction) = keyboard {
        let base = editing
            .as_deref()
            .and_then(|t| match unit_mm {
                Some(k) => parse_length(t, k),
                None => parse_number(t),
            })
            .unwrap_or(*v);
        let next = stepped(base, step, direction, lo, hi);
        if next != *v {
            *v = next;
            resp.mark_changed();
        }
        if editing.is_some() {
            let text = fmt_val(next, 9);
            editing = Some(text.clone());
            ui.data_mut(|d| {
                d.insert_temp(edit_id, text.clone());
                d.insert_temp(id.with("orig"), text);
            });
        }
    }
    // Pressing an arrow steps at once; holding it repeats after HOLD_DELAY. A step is applied on the press (not the release), so a quick
    // click still changes the value exactly once and a release never adds a second step.
    let apply_steps = |ui: &mut Ui,
                       resp: &mut Response,
                       v: &mut f64,
                       editing: &mut Option<String>,
                       steps: f64| {
        let base = editing
            .as_deref()
            .and_then(|t| match unit_mm {
                Some(k) => parse_length(t, k),
                None => parse_number(t),
            })
            .unwrap_or(*v);
        let next = stepped(base, step, steps, lo, hi);
        if next != *v {
            *v = next;
            resp.mark_changed();
        }
        ui.data_mut(|d| {
            d.remove::<String>(edit_id);
            d.remove::<String>(id.with("orig"));
            d.remove::<f64>(id.with("original_value"));
            d.remove::<bool>(id.with("first"));
        });
        ui.memory_mut(|m| m.surrender_focus(id.with("te")));
        *editing = None;
    };
    let mut arrow_clicked = false;
    for (up, direction) in [(true, 1.0), (false, -1.0)] {
        let ar = if up {
            egui::Rect::from_min_max(arrows.min, egui::pos2(arrows.right(), arrows.center().y))
        } else {
            egui::Rect::from_min_max(egui::pos2(arrows.left(), arrows.center().y), arrows.max)
        };
        let a = ui.interact(ar, id.with(if up { "up" } else { "down" }), Sense::CLICK);
        let vis = ui.style().interact(&a);
        if a.hovered() {
            ui.painter()
                .rect_filled(ar, crate::theme::radius::S, vis.bg_fill);
        }
        let c = ar.center();
        let dy = if up { -1.0 } else { 1.0 };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                c + egui::vec2(-3.0, -dy),
                c + egui::vec2(3.0, -dy),
                c + egui::vec2(0.0, 2.0 * dy),
            ],
            vis.fg_stroke.color,
            egui::Stroke::NONE,
        ));
        let a = a.on_hover_text(format!("{} {step}", if up { "+" } else { "−" }));
        let hold_id = a.id.with("hold");
        let held = ui.data(|d| d.get_temp::<ArrowHold>(hold_id));
        // read every context value before taking the data or memory lock (nesting the two deadlocks)
        let (down, pos, has_pointer, focused, shift, now) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.pointer.has_pointer(),
                i.focused,
                i.modifiers.shift,
                i.time,
            )
        });
        let pointer_over = has_pointer && pos.is_some_and(|p| ar.contains(p));
        let per = direction * if shift { 10.0 } else { 1.0 };
        if a.is_pointer_button_down_on() && pointer_over && held.is_none() {
            // a new press on this arrow: one step at once, then the repeats begin after HOLD_DELAY
            apply_steps(ui, &mut resp, v, &mut editing, per);
            ui.data_mut(|d| {
                d.insert_temp(
                    hold_id,
                    ArrowHold {
                        pressed: now,
                        steps: 1,
                        stopped: false,
                    },
                )
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(HOLD_DELAY));
            arrow_clicked = true;
        } else if let Some(h) = held {
            if h.stopped || !(down && pointer_over && focused) {
                // released, or the pointer (or the window's focus) left this arrow: no more repeats for this press
                if down {
                    ui.data_mut(|d| d.insert_temp(hold_id, ArrowHold { stopped: true, ..h }));
                } else {
                    ui.data_mut(|d| d.remove::<ArrowHold>(hold_id));
                }
                arrow_clicked = true;
            } else {
                let elapsed = now - h.pressed;
                let due = hold_steps_at(elapsed);
                if due > h.steps {
                    apply_steps(
                        ui,
                        &mut resp,
                        v,
                        &mut editing,
                        per * f64::from(due - h.steps),
                    );
                    arrow_clicked = true;
                }
                let steps = h.steps.max(due);
                ui.data_mut(|d| {
                    d.insert_temp(
                        hold_id,
                        ArrowHold {
                            pressed: h.pressed,
                            steps,
                            stopped: false,
                        },
                    )
                });
                let next_at = if steps <= 1 {
                    HOLD_DELAY
                } else {
                    HOLD_DELAY + HOLD_REPEAT * (f64::from(steps) - 1.0)
                };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        (next_at - elapsed).max(0.001),
                    ));
            }
        } else if a.clicked() {
            // a click whose press frame we did not see (press and release in one frame, or keyboard activation): step once
            let shift = ui.input(|i| {
                i.events
                    .iter()
                    .rev()
                    .find_map(|event| match event {
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers,
                            ..
                        } => Some(modifiers.shift),
                        _ => None,
                    })
                    .unwrap_or(i.modifiers.shift)
            });
            apply_steps(
                ui,
                &mut resp,
                v,
                &mut editing,
                direction * if shift { 10.0 } else { 1.0 },
            );
            arrow_clicked = true;
        }
    }

    let start_edit = |ui: &mut Ui, v: f64| {
        ui.data_mut(|d| {
            let t0 = if frac {
                fmt_inch_edit(v, dec, true)
            } else if unit_mm == Some(1.0) {
                fmt_val(v, mm_edit_decimals(dec))
            } else {
                fmt_val(v, dec)
            };
            d.insert_temp(id.with("original_value"), v);
            d.insert_temp(id.with("orig"), t0.clone());
            d.insert_temp(edit_id, t0);
            d.insert_temp(id.with("first"), true);
        });
        ui.ctx().request_repaint();
    };

    if let Some(mut text) = editing.take() {
        let frame = ui.ctx().cumulative_frame_nr();
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("numeric_editor_frame"), frame));
        let first = ui
            .data(|d| d.get_temp::<bool>(id.with("first")))
            .unwrap_or(true);
        let te_id = id.with("te");
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        let edit_font = if whole {
            egui::TextStyle::Button
        } else {
            egui::TextStyle::Small
        }
        .resolve(ui.style());
        let out = crate::theme::components::field(
            &mut child,
            egui::TextEdit::singleline(&mut text)
                .id(te_id)
                .font(edit_font)
                .align(egui::Align2::RIGHT_CENTER)
                .margin(egui::vec2(4.0, 2.0))
                .desired_width((text_rect.width() - 8.0).max(10.0)),
        );
        out.clone().on_hover_text(&help);
        if first {
            out.request_focus();
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te_id) {
                st.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(text.chars().count()),
                )));
                st.store(ui.ctx(), te_id);
            }
            ui.data_mut(|d| d.insert_temp(id.with("first"), false));
        }
        if !text.trim().is_empty()
            && (match unit_mm {
                Some(k) => parse_length(&text, k),
                None => parse_number(&text),
            })
            .is_none()
        {
            ui.painter().rect_stroke(
                text_rect,
                crate::theme::radius::S,
                egui::Stroke::new(1.0_f32, ui.visuals().error_fg_color),
                egui::StrokeKind::Middle,
            );
            out.clone().on_hover_text(patiocnc_core::i18n::tr(
                "Enter a number or calculation, for example (80-2*6)/3",
            ));
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if out.lost_focus() || esc {
            if esc {
                if let Some(original) = ui.data(|d| d.get_temp::<f64>(id.with("original_value"))) {
                    if *v != original {
                        *v = original;
                        resp.mark_changed();
                    }
                }
                ui.memory_mut(|m| m.surrender_focus(te_id));
            }
            // text left as it was when the field was clicked changes nothing (the value may have more decimals than the text shows)
            let untouched = ui
                .data(|d| d.get_temp::<String>(id.with("orig")))
                .is_some_and(|o| o == text);
            if !esc && !untouched {
                if let Some(x) = match unit_mm {
                    Some(k) => parse_length(&text, k),
                    None => parse_number(&text),
                } {
                    let nv = x.clamp(lo, hi);
                    if (nv - *v).abs() > f64::EPSILON {
                        *v = nv;
                        resp.mark_changed();
                    }
                }
            }
            ui.data_mut(|d| {
                d.remove::<String>(edit_id);
                d.remove::<String>(id.with("orig"));
                d.remove::<f64>(id.with("original_value"));
                d.remove::<bool>(id.with("first"));
            });
        } else {
            ui.data_mut(|d| d.insert_temp(edit_id, text));
        }
        return resp;
    }

    // the field being edited makes a child ui, which uses up one of the parent's automatic widget ids; making one here too keeps the ids of
    // the fields after this one the same whether or not it is being edited (the order Tab follows, and every field's state, depend on them)
    let _same_ids = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    // Clicking the number edits it; arrows change it by an exact step. Wheel and drag never change values.
    let number_click = resp.clicked()
        && resp
            .interact_pointer_pos()
            .is_some_and(|p| text_rect.contains(p));
    if !arrow_clicked && (number_click || resp.gained_focus()) {
        start_edit(ui, *v);
    }
    let vis = *ui.style().interact(&resp);
    // an input: its boundary stays when buttons lose theirs (a pressed or focused field keeps the ring)
    let edge = if vis.bg_stroke.width > crate::theme::stroke::HAIRLINE {
        vis.bg_stroke
    } else {
        crate::theme::components::input_stroke(ui)
    };
    ui.painter().rect(
        text_rect,
        vis.corner_radius,
        vis.weak_bg_fill,
        edge,
        egui::StrokeKind::Middle,
    );
    let font = egui::TextStyle::Button.resolve(ui.style());
    let col = ui
        .visuals()
        .override_text_color
        .unwrap_or(vis.fg_stroke.color);
    let room = (text_rect.width() - 2.0 * number::TEXT_PAD).max(8.0);
    let (text, g) = if whole {
        number::whole(ui, &font, col, number::text(*v, dec, frac) + suffix)
    } else {
        fit_text(
            ui,
            &font,
            col,
            room,
            |d| {
                format!(
                    "{}{}",
                    if frac && d == dec {
                        fmt_inch(*v, d, true)
                    } else {
                        fmt_val(*v, d)
                    },
                    suffix
                )
            },
            dec,
            if unit_mm.is_some_and(|k| k > 25.0) {
                3.min(dec)
            } else {
                0
            },
        )
    };
    let at = egui::pos2(
        text_rect.max.x - number::TEXT_PAD - g.size().x,
        rect.center().y - g.size().y / 2.0,
    );
    let painter = ui.painter().with_clip_rect(rect);
    #[cfg(test)]
    number::drawn::push(ui.ctx(), rect, text_rect, painter.clip_rect(), &g, at);
    painter.galley(at, g, col);
    let _ = text;
    resp
}

/// egui closes a combo box popup on any click inside it. A click that does not pick anything (a search box, a heading) should leave it
/// open: call this inside the popup, and when it says so, `reopen_combo` right after the combo box.
pub fn click_inside_popup(ui: &Ui) -> bool {
    ui.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| ui.min_rect().expand(8.0).contains(p))
    })
}

/// Open the popup of the combo box made with `ComboBox::from_id_salt(id)` again.
pub fn reopen_combo(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug) {
    egui::Popup::open_id(ui.ctx(), combo_popup_id(ui, id));
}

/// The popup id of the combo box made with `ComboBox::from_id_salt(id)` in this `ui` (egui builds it the same way).
pub fn combo_popup_id(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
    ui.make_persistent_id(egui::IdSalt::new(id)).with("popup")
}

/// The app's own popups (an `Area` such as the colour picker's), one at a time as egui's popups are. Since egui 0.32 a popup in
/// egui's memory closes unless egui's `Popup` shows it every frame, so these keep their open state here. Opening one closes egui's
/// popups; an egui popup (a combo box, a menu) opening closes it.
fn app_popup_key() -> egui::Id {
    egui::Id::unique("app_popup")
}

pub fn app_popup_is_open(ctx: &egui::Context, id: egui::Id) -> bool {
    let open = ctx.data(|d| d.get_temp::<egui::Id>(app_popup_key()));
    if open.is_some() && egui::Popup::is_any_open(ctx) {
        app_popup_close(ctx);
        return false;
    }
    open == Some(id)
}

pub fn app_popup_open(ctx: &egui::Context, id: egui::Id) {
    egui::Popup::close_all(ctx);
    ctx.data_mut(|d| d.insert_temp(app_popup_key(), id));
}

pub fn app_popup_close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<egui::Id>(app_popup_key()));
}

pub fn app_popup_toggle(ctx: &egui::Context, id: egui::Id) {
    if app_popup_is_open(ctx, id) {
        app_popup_close(ctx);
    } else {
        app_popup_open(ctx, id);
    }
}

/// Whether any popup is open: egui's (a combo box, a menu) or the app's own.
pub fn any_popup_open(ctx: &egui::Context) -> bool {
    egui::Popup::is_any_open(ctx)
        || ctx
            .data(|d| d.get_temp::<egui::Id>(app_popup_key()))
            .is_some()
}

/// egui 0.27's menus stayed open until an item closed them (`ui.close()`); since egui 0.32 any click in a menu closes it. The app
/// closes its menus itself, so its menus keep the old behaviour: a checkbox or a text field in one leaves it open.
pub fn menu_config() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// `ui.menu_button` with `menu_config` (a submenu takes its menu's).
pub fn menu_button<'a, R>(
    ui: &mut Ui,
    atoms: impl egui::IntoAtoms<'a>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    if egui::containers::menu::is_in_menu(ui) {
        return ui.menu_button(atoms, add_contents);
    }
    let (response, inner) = egui::containers::menu::MenuButton::new(atoms)
        .config(menu_config())
        .ui(ui, add_contents);
    egui::InnerResponse::new(inner.map(|i| i.inner), response)
}

/// `response.context_menu` with `menu_config`.
pub fn context_menu(
    response: &egui::Response,
    add_contents: impl FnOnce(&mut Ui),
) -> Option<egui::InnerResponse<()>> {
    egui::Popup::context_menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(add_contents)
}

/// A popup below `response` that a click on it opens and closes, as `egui::popup::popup_below_widget` did before egui 0.32.
pub fn popup_below<R>(
    response: &egui::Response,
    id: egui::Id,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    egui::Popup::from_toggle_button_response(response)
        .id(id)
        .layout(egui::Layout::top_down_justified(egui::Align::LEFT))
        .show(add_contents)
        .map(|r| r.inner)
}

/// The `ComboBox::width` that holds the widest of `labels` (in the button font) with its arrow and padding, so the box
/// keeps one width whichever option is selected.
pub fn combo_fit(ui: &Ui, labels: &[&str]) -> f32 {
    let sp = ui.spacing();
    let extra = sp.icon_spacing + sp.icon_width + 2.0 * sp.button_padding.x;
    let font = egui::TextStyle::Button.resolve(ui.style());
    labels
        .iter()
        .map(|l| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap(l.to_string(), font.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            })
        })
        .fold(0.0_f32, f32::max)
        .ceil()
        + extra
        + 1.0
}

/// `s` shortened with an ellipsis so that, shown in a combo box of `width`, it needs no more room than the box has.
pub fn combo_elide(ui: &Ui, s: &str, width: f32) -> String {
    let sp = ui.spacing();
    elide_text(
        ui,
        s,
        width - (sp.icon_spacing + sp.icon_width + 2.0 * sp.button_padding.x) - 1.0,
    )
}

/// `s` cut to fit `max_w` points in the button font, with an ellipsis when something was left out.
pub fn elide_text(ui: &Ui, s: &str, max_w: f32) -> String {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let w = |t: &str| {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
    };
    if w(s) <= max_w {
        return s.to_string();
    }
    #[cfg(test)]
    tiplog::elided(ui.ctx(), s);
    let mut t: Vec<char> = s.chars().collect();
    while !t.is_empty() {
        t.pop();
        let c: String = t.iter().collect::<String>().trim_end().to_string() + "…";
        if w(&c) <= max_w {
            return c;
        }
    }
    "…".into()
}

/// A checkbox that looks like the rest of the app: a square with softly rounded corners, the accent colour and a white tick when
/// ticked, a plain outline when not. Same use as `crate::widgets::check(ui, &mut flag, "text")`.
pub fn check(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> Response {
    let icon = ui.spacing().icon_width;
    let gap = ui.spacing().icon_spacing;
    let wrap = ui.available_width() - icon - gap;
    let label: egui::WidgetText = label.into();
    let galley = if label.is_empty() {
        None
    } else {
        Some(label.into_galley(ui, None, wrap.max(20.0), egui::TextStyle::Button))
    };
    let tw = galley.as_ref().map_or(0.0, |g| g.size().x + gap);
    let th = galley.as_ref().map_or(0.0, |g| g.size().y);
    let size = egui::vec2(icon + tw, ui.spacing().interact_size.y.max(th).max(icon));
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            ui.is_enabled(),
            *on,
            galley.as_ref().map_or("", |g| g.text()),
        )
    });
    if ui.is_rect_visible(rect) {
        let v = ui.visuals().clone();
        let enabled = ui.is_enabled();
        let w = v.widgets.style(&resp);
        let bx = egui::Rect::from_min_size(
            egui::pos2(rect.min.x, rect.center().y - icon / 2.0),
            egui::vec2(icon, icon),
        );
        let fade = |c: egui::Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let (fill, stroke) = if *on {
            (v.selection.bg_fill, v.selection.bg_fill)
        } else {
            (
                v.extreme_bg_color,
                if resp.hovered() {
                    v.widgets.hovered.fg_stroke.color
                } else {
                    v.widgets
                        .noninteractive
                        .fg_stroke
                        .color
                        .gamma_multiply(0.55)
                },
            )
        };
        ui.painter().rect(
            bx,
            crate::theme::radius::S,
            fade(fill),
            egui::Stroke::new(1.0_f32, fade(stroke)),
            egui::StrokeKind::Middle,
        );
        if *on {
            let c = bx.center();
            let tick = egui::Stroke::new(2.0_f32, fade(v.selection.stroke.color));
            ui.painter().line_segment(
                [
                    egui::pos2(c.x - 4.0, c.y + 0.5),
                    egui::pos2(c.x - 1.2, c.y + 3.5),
                ],
                tick,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(c.x - 1.2, c.y + 3.5),
                    egui::pos2(c.x + 4.5, c.y - 3.5),
                ],
                tick,
            );
        }
        if let Some(g) = galley {
            let col = if enabled {
                w.fg_stroke.color
            } else {
                v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5)
            };
            ui.painter().galley(
                egui::pos2(rect.min.x + icon + gap, rect.center().y - g.size().y / 2.0),
                g,
                col,
            );
        }
    }
    resp
}

/// A label that has been drawn and is waiting for the field beside it, so that the field's hover help can be shown on the label too.
#[derive(Clone)]
struct PendingLabel {
    resp: Response,
    frame: u64,
}

fn pending_id() -> egui::Id {
    egui::Id::unique("label_waiting_for_its_field")
}

/// A right-aligned label for a row of a form; the field that follows (and gets its help through [`Tip::tip`]) shares that help with it.
pub fn label_cell(ui: &mut Ui, w: f32, text: impl Into<String>) -> Response {
    let text: String = text.into();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let g = ui
        .painter()
        .layout_no_wrap(text.clone(), font, ui.visuals().text_color());
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 22.0), Sense::hover());
    ui.painter().galley(
        egui::pos2(rect.max.x - g.size().x, rect.center().y - g.size().y / 2.0),
        g,
        ui.visuals().text_color(),
    );
    wait_for_field(ui.ctx(), &resp, &text);
    resp
}

/// Remembers a label until the field next to it asks for its hover help.
pub fn wait_for_field(ctx: &egui::Context, label: &Response, _text: &str) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        d.insert_temp(
            pending_id(),
            PendingLabel {
                resp: label.clone(),
                frame,
            },
        )
    });
    #[cfg(test)]
    tiplog::label(ctx, label.rect, _text);
}

/// Whether `field` is the control that belongs to `label`: on the same row, right after it.
fn beside(label: egui::Rect, field: egui::Rect) -> bool {
    field.left() >= label.right() - 1.0
        && field.left() - label.right() <= 40.0
        && label.center().y >= field.top() - 3.0
        && label.center().y <= field.bottom() + 3.0
}

/// Hover help for a control and for the label beside it.
pub trait Tip {
    /// Like `on_hover_text`, and the label drawn just before this control in the same row shows the same help.
    fn tip(self, text: impl Into<egui::WidgetText>) -> Response;
}

impl Tip for Response {
    fn tip(self, text: impl Into<egui::WidgetText>) -> Response {
        let text: egui::WidgetText = text.into();
        let ctx = self.ctx.clone();
        let mut paired = None;
        if let Some(p) = ctx.data(|d| d.get_temp::<PendingLabel>(pending_id())) {
            if p.frame == ctx.cumulative_frame_nr()
                && p.resp.layer_id == self.layer_id
                && beside(p.resp.rect, self.rect)
            {
                ctx.data_mut(|d| d.remove::<PendingLabel>(pending_id()));
                paired = Some(p.resp.rect);
                p.resp.on_hover_text(text.clone());
            }
        }
        #[cfg(test)]
        tiplog::field(&ctx, self.rect, paired, text.text());
        let _ = paired;
        // a greyed-out control keeps its help too, as its label does
        if self.enabled() {
            self.on_hover_text(text)
        } else {
            // egui shows one tooltip per layer, so a greyed-out block around this control (`why_ui`) shows this help with its reason
            let over = |r: egui::Rect| ctx.rect_contains_pointer(self.layer_id, r);
            if over(self.rect) || paired.is_some_and(over) {
                let help = DisabledHelp {
                    frame: ctx.cumulative_frame_nr(),
                    layer: self.layer_id,
                    rect: self.rect,
                    text: text.text().to_owned(),
                };
                ctx.data_mut(|d| d.insert_temp(disabled_help_id(), help));
            }
            self.on_disabled_hover_text(text)
        }
    }
}

/// The help of the greyed-out control under the pointer in this frame, for the reason its block shows.
#[derive(Clone)]
struct DisabledHelp {
    frame: u64,
    layer: egui::LayerId,
    rect: egui::Rect,
    text: String,
}

fn disabled_help_id() -> egui::Id {
    egui::Id::unique("help_of_disabled_control_under_pointer")
}

/// Hover help over a rectangle that is not a widget, such as words painted next to a checkbox.
pub fn tip_rect(
    ui: &mut Ui,
    rect: egui::Rect,
    salt: &str,
    text: impl Into<egui::WidgetText>,
) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("tip_rect", salt)), Sense::hover());
    #[cfg(test)]
    {
        let t: egui::WidgetText = text.into();
        tiplog::painted(ui.ctx(), rect, t.text());
        r.on_hover_text(t)
    }
    #[cfg(not(test))]
    r.on_hover_text(text)
}

/// What the survey of number fields needs: where each field is made, how wide it is and how much room its longest likely text needs
/// (in the decimals the field shows and, for inches, as a fraction).
#[cfg(test)]
pub mod numlog {
    use super::*;
    #[derive(Clone, Debug)]
    pub struct Entry {
        pub at: String,
        pub width: f32,
        pub need_dec: f32,
        pub need_frac: Option<f32>,
        pub inches: bool,
        pub hi: f64,
        pub suffix: String,
    }
    fn id() -> egui::Id {
        egui::Id::unique("num_log_for_tests")
    }
    pub fn push(
        ui: &Ui,
        at: &std::panic::Location,
        width: f32,
        hi: f64,
        dec: usize,
        unit_mm: Option<f64>,
        suffix: &str,
    ) {
        let inch = unit_mm.is_some_and(|k| k > 25.0);
        let digits = |x: f64| (x.abs().max(1.0).log10().floor() as usize) + 1;
        let ndig = digits(hi).min(if inch { 2 } else { 3 });
        let int: f64 = (0..ndig).map(|i| 9.0 * 10f64.powi(i as i32)).sum();
        let v = int + 0.87654321;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let w = |t: String| {
            ui.painter()
                .layout_no_wrap(t, font.clone(), egui::Color32::WHITE)
                .size()
                .x
                + 14.0
        };
        let need_dec = w(format!("{}{}", fmt_val(v, dec), suffix));
        let need_frac = inch.then(|| w(format!("{} 63/64{}", int, suffix)));
        let e = Entry {
            at: format!("{}:{}", at.file(), at.line()),
            width,
            need_dec,
            need_frac,
            inches: inch,
            hi,
            suffix: suffix.to_string(),
        };
        ui.ctx()
            .data_mut(|d| d.get_temp_mut_or_default::<Vec<Entry>>(id()).push(e));
    }
    pub fn take(ctx: &egui::Context) -> Vec<Entry> {
        ctx.data_mut(|d| d.remove_temp::<Vec<Entry>>(id()))
            .unwrap_or_default()
    }
}

/// What the tests need to know: every label, every control with help and which label got that help too.
#[cfg(test)]
pub mod tiplog {
    use eframe::egui::{self, Rect};
    #[derive(Clone, Default, Debug)]
    pub struct Log {
        pub labels: Vec<(Rect, String)>,
        pub fields: Vec<(Rect, Option<Rect>, String)>,
        pub painted: Vec<(Rect, String)>,
        /// The texts `elide_text` cut short, whole.
        pub elided: Vec<String>,
    }
    fn id() -> egui::Id {
        egui::Id::unique("tip_log_for_tests")
    }
    fn with(ctx: &egui::Context, f: impl FnOnce(&mut Log)) {
        ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Log>(id())))
    }
    pub fn label(ctx: &egui::Context, r: Rect, t: &str) {
        with(ctx, |l| l.labels.push((r, t.to_string())))
    }
    pub fn field(ctx: &egui::Context, r: Rect, label: Option<Rect>, t: &str) {
        with(ctx, |l| l.fields.push((r, label, t.to_string())))
    }
    pub fn painted(ctx: &egui::Context, r: Rect, t: &str) {
        with(ctx, |l| l.painted.push((r, t.to_string())))
    }
    pub fn elided(ctx: &egui::Context, t: &str) {
        with(ctx, |l| l.elided.push(t.to_string()))
    }
    pub fn take(ctx: &egui::Context) -> Log {
        ctx.data_mut(|d| d.remove_temp::<Log>(id()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    /// What `elide_text` cuts short is logged whole, for the inspector width proof's "cut short" column; what fits is not.
    #[test]
    fn elide_text_logs_what_it_cuts_short() {
        let ctx = egui::Context::default();
        let _ = crate::headless::run_ui(&ctx, Default::default(), |ui| {
            tiplog::take(ui.ctx());
            assert_eq!(elide_text(ui, "Short", 500.0), "Short");
            let cut = elide_text(ui, "A rather long choice of words", 60.0);
            assert!(cut.ends_with('…'), "{cut}");
            assert_eq!(
                tiplog::take(ui.ctx()).elided,
                ["A rather long choice of words"]
            );
        });
    }

    fn with_units<R>(inches: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
        let ctx = egui::Context::default();
        let mut out = None;
        let mut f = Some(f);
        let _ = crate::headless::run_ui(&ctx, Default::default(), |root| {
            let ctx = &root.ctx().clone();
            set_inches(ctx, inches);
            egui::CentralPanel::default().show(root, |ui| {
                if let Some(f) = f.take() {
                    out = Some(f(ui));
                }
            });
        });
        out.unwrap()
    }

    /// Long numbers in inches (decimals with the two extra places, fractions above 1) and a larger scale must stay inside the field.
    #[test]
    fn long_inch_values_fit_the_field() {
        for ppp in [1.0f32, 1.3, 2.0] {
            let ctx = egui::Context::default();
            let _ = crate::headless::run_ui(&ctx, Default::default(), |root| {
                let ctx = &root.ctx().clone();
                ctx.set_pixels_per_point(ppp);
                egui::CentralPanel::default().show(root, |ui| {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    for w in [70.0f32, 54.0, 46.0] {
                        let room = w - 14.0;
                        for v in [10.1875, 123.456789, 3.0 / 7.0 * 25.0, 99.9999] {
                            for frac in [false, true] {
                                let (t, g) = fit_text(
                                    ui,
                                    &font,
                                    egui::Color32::WHITE,
                                    room,
                                    |d| {
                                        format!(
                                            "{} in",
                                            if frac && d == 4 {
                                                fmt_inch(v, d, true)
                                            } else {
                                                fmt_val(v, d)
                                            }
                                        )
                                    },
                                    4,
                                    3,
                                );
                                assert!(
                                    g.size().x <= room + 0.5,
                                    "{t:?} is {} wide in {room} (field {w}, scale {ppp})",
                                    g.size().x
                                );
                            }
                        }
                    }
                });
            });
        }
    }

    /// The smallest fraction is a setting; values are rounded to it for display only.
    #[test]
    fn the_smallest_fraction_is_a_setting() {
        assert_eq!(fmt_inch_with(0.1181, 4, true, 16), "1/8"); // 3 mm
        assert_eq!(fmt_inch_with(0.1181, 4, true, 32), "1/8");
        assert_eq!(fmt_inch_with(0.1181, 4, true, 64), "1/8");
        assert_eq!(fmt_inch_with(0.1181, 4, true, 128), "15/128");
        assert_eq!(fmt_inch_with(0.1875, 4, true, 128), "3/16");
        assert_eq!(fmt_inch_with(2.2, 4, true, 16), "2 3/16");
        assert_eq!(fmt_inch_with(2.2, 4, true, 128), "2 13/64");
        assert_eq!(fmt_inch_with(0.0078125, 4, true, 128), "1/128");
        assert_eq!(fmt_inch_with(0.0078125, 4, true, 64), "0.0078");
        assert_eq!(fmt_inch_with(1.0, 4, true, 128), "1");
        // coarse fractions: to the nearest half, quarter or eighth, and a small value is not rounded away to nothing
        assert_eq!(fmt_inch_with(2.2, 4, true, 2), "2");
        assert_eq!(fmt_inch_with(2.3, 4, true, 2), "2 1/2");
        assert_eq!(fmt_inch_with(2.3, 4, true, 4), "2 1/4");
        assert_eq!(fmt_inch_with(0.7, 4, true, 8), "3/4");
        assert_eq!(fmt_inch_with(0.3, 4, true, 2), "1/2");
        assert_eq!(fmt_inch_with(0.1181, 4, true, 2), "0.1181");
        assert_eq!(fmt_inch_with(0.1181, 4, true, 8), "1/8");
        assert_eq!(fmt_inch_with(-1.3125, 4, true, 16), "-1 5/16");
    }

    /// The decimals setting moves every inch field by the same amount; a field that shows more in mm keeps the difference.
    #[test]
    fn inch_decimals_follow_the_mm_decimals() {
        set_inch_precision(4, 64); // the default: the same as every other test
        assert_eq!(
            (
                inch_decimals(1),
                inch_decimals(2),
                inch_decimals(3),
                inch_decimals(0)
            ),
            (3, 4, 5, 2)
        );
        // millimetres: 2 unless changed, every field moved by the same amount and never below none (the setting itself is not touched
        // here: other tests read it at the same time)
        assert_eq!(
            (
                mm_decimals_for(2, 1),
                mm_decimals_for(2, 2),
                mm_decimals_for(2, 3)
            ),
            (1, 2, 3)
        );
        assert_eq!(
            (
                mm_decimals_for(0, 1),
                mm_decimals_for(0, 2),
                mm_decimals_for(0, 3)
            ),
            (0, 0, 1)
        );
        assert_eq!(
            (
                mm_decimals_for(1, 1),
                mm_decimals_for(1, 2),
                mm_decimals_for(1, 3)
            ),
            (0, 1, 2)
        );
        // more than two is not offered (the narrow fields have no room for it)
        assert_eq!((mm_decimals_for(3, 2), mm_decimals_for(9, 2)), (2, 2));
        // a field that shows fewer decimals still opens with the ones it was made for
        assert_eq!(
            (
                mm_edit_decimals_for(0, 0),
                mm_edit_decimals_for(1, 1),
                mm_edit_decimals_for(2, 2)
            ),
            (2, 2, 2)
        );
    }

    #[test]
    fn fields_take_fractions() {
        let p = parse_number;
        assert_eq!(p("1/8"), Some(0.125));
        assert_eq!(p("3/16"), Some(0.1875));
        assert_eq!(p("1 3/16"), Some(1.1875));
        assert_eq!(p("1-1/2\""), Some(1.5));
        assert_eq!(p("-1/4"), Some(-0.25));
        assert_eq!(p(" 2,5 "), Some(2.5));
        assert_eq!(p("0.75 in"), Some(0.75));
        assert_eq!(p("1/0"), None);
        assert_eq!(p("a/b"), None);
        assert_eq!(p(""), None);
    }

    /// Clicks the field at (30, 15), then clicks away from it; returns the value after that.
    fn click_and_leave(v0: f64, dec: usize) -> f64 {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
        let ctx = egui::Context::default();
        let mut v = v0;
        let frame = |t: f64, events: Vec<Event>, v: &mut f64| {
            let input = RawInput {
                time: Some(t),
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    num(ui, [70.0, 22.0], v, 0.0, 100.0, 0.1, dec, "");
                });
            });
        };
        let click = |p: Pos2| {
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(
            0.0,
            vec![Event::PointerMoved(Pos2::new(30.0, 15.0))],
            &mut v,
        );
        frame(0.1, click(Pos2::new(30.0, 15.0)), &mut v);
        for i in 0..3 {
            frame(0.2 + 0.1 * i as f64, vec![], &mut v);
        }
        frame(0.6, click(Pos2::new(300.0, 150.0)), &mut v);
        for i in 0..3 {
            frame(0.7 + 0.1 * i as f64, vec![], &mut v);
        }
        v
    }

    #[test]
    fn clicking_a_field_and_leaving_it_changes_nothing() {
        for v0 in [0.123456, 1.0, 2.0 / 3.0, 12.7, 0.0394] {
            assert_eq!(click_and_leave(v0, 2), v0, "value {v0}");
        }
    }

    #[test]
    fn inches_as_fractions() {
        assert_eq!(fmt_inch(0.1875, 4, true), "3/16");
        assert_eq!(fmt_inch(1.1875, 4, true), "1 3/16");
        assert_eq!(fmt_inch(0.125, 4, true), "1/8");
        assert_eq!(fmt_inch(2.0, 4, true), "2");
        assert_eq!(fmt_inch(-0.25, 4, true), "-1/4");
        assert_eq!(fmt_inch(0.1181, 4, true), "1/8"); // 3 mm: the nearest 1/64 of an inch
        assert_eq!(fmt_inch(2.25, 4, true), "2 1/4");
        assert_eq!(fmt_inch(2.2, 4, true), "2 13/64");
        assert_eq!(fmt_inch(0.03, 4, true), "0.03"); // too small to be rounded to a 64th
        assert_eq!(fmt_inch(0.1181, 4, false), "0.1181");
        assert_eq!(fmt_inch_edit(0.1181, 4, true), "0.1181"); // clicking a field must not round its value
        assert_eq!(fmt_inch(0.1875, 4, false), "0.1875");
        for t in ["3/16", "1 3/16", "-1/4"] {
            assert_eq!(fmt_inch(parse_number(t).unwrap(), 4, true), t);
        }
    }

    #[test]
    fn typed_units_are_converted() {
        assert_eq!(parse_number("(80-2*6)/3"), Some(68.0 / 3.0));
        assert_eq!(parse_length("(25+6) cm", 1.0), Some(310.0));
        assert_eq!(parse_number("1/0"), None);
        assert_eq!(parse_number("NaN"), None);
        assert_eq!(
            parse_length("3 mm", 25.4).map(|x| (x * 1000.0).round()),
            Some(118.0)
        );
        assert_eq!(parse_length("1/8\"", 1.0), Some(3.175));
        assert_eq!(parse_length("2.5cm", 1.0), Some(25.0));
        assert_eq!(parse_length("0.5 in", 25.4), Some(0.5));
        assert_eq!(parse_length("1 3/16 in", 25.4), Some(1.1875));
        assert_eq!(parse_length("0.1 m", 1.0), Some(100.0));
        assert_eq!(parse_length("12", 25.4), Some(12.0));
        assert_eq!(parse_length("mm", 1.0), None);
    }

    #[test]
    fn lengths_follow_the_display_units() {
        assert_eq!(
            with_units(false, |ui| (len_unit(ui), fmt_len(ui, 12.5))),
            ("mm", "12.5 mm".to_string())
        );
        assert_eq!(
            with_units(true, |ui| (len_unit(ui), fmt_len(ui, 25.4))),
            ("in", "1 in".to_string())
        );
        assert_eq!(with_units(true, |ui| fmt_len(ui, 3.0)), "0.118 in");
    }

    #[test]
    fn inch_rulers_step_in_round_inches() {
        let k = 25.4;
        // 1 mm = 4 px: labels need 70 px, so 0.5 in (50.8 mm = 203 px) is not needed, 0.2 in (20 px/mm... 5.08 mm = 20 px) is too close; 0.5 in is the first that fits
        let (s, _) = crate::canvas::rulers_tick_step(4.0, k);
        assert!((s * k * 4.0) >= 70.0 && s <= 1.0, "{s}");
        assert_eq!(crate::canvas::rulers_tick_step(4.0, 1.0).0, 20.0);
    }
}

#[cfg(test)]
mod tab_tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};

    struct Rig {
        ctx: egui::Context,
        vals: [f64; 3],
        ids: Vec<egui::Id>,
        rects: Vec<Rect>,
        time: f64,
        button: Option<egui::Id>,
    }

    impl Rig {
        fn new() -> Self {
            Rig {
                ctx: egui::Context::default(),
                vals: [1.0, 2.0, 3.0],
                ids: vec![],
                rects: vec![],
                time: 0.0,
                button: None,
            }
        }
        fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
            self.time += 0.1;
            self.frame_at(self.time, events, modifiers);
        }
        fn frame_at(&mut self, time: f64, events: Vec<Event>, modifiers: Modifiers) {
            self.time = time;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                time: Some(time),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            let (vals, ids, rects, button) = (
                &mut self.vals,
                &mut self.ids,
                &mut self.rects,
                &mut self.button,
            );
            let _ = crate::headless::run_ui(&self.ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ids.clear();
                    rects.clear();
                    for v in vals.iter_mut() {
                        let r = num(ui, [80.0, 24.0], v, 0.0, 100.0, 1.0, 1, "");
                        ids.push(r.id);
                        rects.push(r.rect);
                    }
                    *button = Some(ui.button("OK").id);
                });
            });
        }
        fn settle(&mut self, m: Modifiers) {
            for _ in 0..3 {
                self.frame(vec![], m);
            }
        }
        fn editing(&self, i: usize) -> bool {
            self.ctx
                .data(|d| d.get_temp::<String>(self.ids[i].with("edit")))
                .is_some()
        }
        fn click(&mut self, i: usize) {
            let p = self.rects[i].center();
            self.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
            self.frame(
                vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                Modifiers::NONE,
            );
            self.frame(
                vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                Modifiers::NONE,
            );
            self.settle(Modifiers::NONE);
        }
        fn tab(&mut self, shift: bool) {
            let m = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            self.frame(
                vec![Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                }],
                m,
            );
            self.frame(
                vec![Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: m,
                }],
                m,
            );
            self.settle(m);
        }
    }

    /// A step arrow steps once at once, and again every HOLD_REPEAT after HOLD_DELAY while it is held.
    #[test]
    fn held_arrows_step_after_the_initial_delay() {
        assert_eq!(hold_steps_at(0.0), 1);
        assert_eq!(hold_steps_at(HOLD_DELAY - 0.001), 1);
        assert_eq!(hold_steps_at(HOLD_DELAY), 2);
        assert_eq!(hold_steps_at(HOLD_DELAY + HOLD_REPEAT - 0.001), 2);
        assert_eq!(hold_steps_at(HOLD_DELAY + HOLD_REPEAT), 3);
        assert_eq!(hold_steps_at(HOLD_DELAY + 10.0 * HOLD_REPEAT), 12);
    }

    #[test]
    fn a_quick_arrow_click_steps_once_and_holding_repeats() {
        let mut r = Rig::new();
        set_number_step(&r.ctx, 0.1);
        r.settle(Modifiers::NONE);
        let arrow = r.rects[0].right_top() + egui::vec2(-8.0, 6.0);
        let press = |p: Pos2, pressed: bool| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        // one quick click: down and up in separate frames, then a release
        r.frame_at(
            1.0,
            vec![Event::PointerMoved(arrow), press(arrow, true)],
            Modifiers::NONE,
        );
        r.frame_at(1.1, vec![press(arrow, false)], Modifiers::NONE);
        assert_eq!(r.vals[0], 1.1);
        assert!(!r.editing(0), "an arrow must not start the text editor");
        // a hold: the press steps at once, the next step comes after HOLD_DELAY, then every HOLD_REPEAT
        r.frame_at(
            2.0,
            vec![Event::PointerMoved(arrow), press(arrow, true)],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 1.2);
        r.frame_at(2.0 + HOLD_DELAY * 0.5, vec![], Modifiers::NONE);
        assert_eq!(r.vals[0], 1.2, "no repeat before the delay");
        r.frame_at(
            2.0 + HOLD_DELAY + HOLD_REPEAT * 1.5,
            vec![],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 1.4, "two repeats after the delay");
        r.frame_at(
            2.0 + HOLD_DELAY + HOLD_REPEAT * 10.5,
            vec![],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 2.3);
        // after the last repeat (egui 0.38 refuses a clock that goes back)
        r.frame_at(3.5, vec![press(arrow, false)], Modifiers::NONE);
        assert_eq!(r.vals[0], 2.3, "releasing must not step again");
        // leaving the arrow while still down stops the repeats
        r.frame_at(
            4.0,
            vec![Event::PointerMoved(arrow), press(arrow, true)],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 2.4);
        r.frame_at(
            4.1,
            vec![Event::PointerMoved(Pos2::new(350.0, 250.0))],
            Modifiers::NONE,
        );
        r.frame_at(5.0, vec![], Modifiers::NONE);
        assert_eq!(
            r.vals[0], 2.4,
            "a pointer that left the arrow must not keep repeating"
        );
        r.frame_at(
            5.1,
            vec![Event::PointerButton {
                pos: Pos2::new(350.0, 250.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 2.4);
    }

    #[test]
    fn holding_an_arrow_with_shift_uses_ten_steps() {
        let mut r = Rig::new();
        set_number_step(&r.ctx, 1.0);
        r.settle(Modifiers::NONE);
        let arrow = r.rects[0].right_top() + egui::vec2(-8.0, 6.0);
        let press = |p: Pos2, pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::SHIFT,
        };
        r.frame_at(
            1.0,
            vec![Event::PointerMoved(arrow), press(arrow, true)],
            Modifiers::SHIFT,
        );
        assert_eq!(r.vals[0], 11.0);
        r.frame_at(
            1.0 + HOLD_DELAY + HOLD_REPEAT * 0.5,
            vec![],
            Modifiers::SHIFT,
        );
        assert_eq!(r.vals[0], 21.0);
        r.frame_at(1.5, vec![press(arrow, false)], Modifiers::SHIFT);
        assert_eq!(r.vals[0], 21.0);
    }

    #[test]
    fn arrows_step_exactly_and_drag_does_not_change_numbers() {
        let mut r = Rig::new();
        set_number_step(&r.ctx, 0.1);
        r.settle(Modifiers::NONE);
        let p = r.rects[0].right_top() + egui::vec2(-8.0, 6.0);
        for _ in 0..3 {
            r.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
            for pressed in [true, false] {
                r.frame(
                    vec![Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                    Modifiers::NONE,
                );
            }
        }
        assert_eq!(r.vals[0], 1.3);
        assert!(!r.editing(0));
        let p = r.rects[0].center();
        r.frame(
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        r.frame(
            vec![Event::PointerMoved(p + egui::vec2(100.0, 0.0))],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 1.3);
        assert_eq!(stepped(0.2, 0.1, -1.0, 0.0, 10.0), 0.1);
        assert_eq!(stepped(0.0, 1.0, -1.0, 0.0, 10.0), 0.0);
    }

    #[test]
    fn sidebar_headers_collapse_and_reopen() {
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let mut open = false;
        {
            let mut frame = |events| {
                let _ = crate::headless::run_ui(
                    &ctx,
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            open = sidebar_header(ui, "stock", "Stock");
                            rect = ui.min_rect();
                        });
                    },
                );
            };
            frame(vec![]);
        }
        assert!(open);
        let p = rect.left_top() + egui::vec2(30.0, 15.0);
        for _ in 0..2 {
            for pressed in [true, false] {
                let _ = crate::headless::run_ui(
                    &ctx,
                    egui::RawInput {
                        events: vec![
                            Event::PointerMoved(p),
                            Event::PointerButton {
                                pos: p,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            open = sidebar_header(ui, "stock", "Stock");
                        });
                    },
                );
            }
            assert_eq!(open, sidebar_collapsed(&ctx).is_empty());
        }
        assert!(open);
    }

    #[test]
    fn arrow_keys_step_the_focused_editor_and_shift_uses_ten_steps() {
        let mut r = Rig::new();
        set_number_step(&r.ctx, 0.1);
        r.settle(Modifiers::NONE);
        r.click(0);
        let key = |key, mods| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: mods,
        };
        r.frame(vec![key(Key::ArrowUp, Modifiers::NONE)], Modifiers::NONE);
        assert_eq!(r.vals[0], 1.1);
        r.frame(vec![key(Key::ArrowDown, Modifiers::SHIFT)], Modifiers::NONE);
        assert_eq!(r.vals[0], 0.1);
        assert_eq!(r.vals[1], 2.0, "other fields must stay unchanged");
    }
    #[test]
    fn escape_restores_the_original_value_after_typing_and_keyboard_steps() {
        let mut r = Rig::new();
        r.vals[0] = 1.23456789;
        set_number_step(&r.ctx, 0.1);
        r.settle(Modifiers::NONE);
        r.click(0);
        r.frame(vec![Event::Text("20/2".into())], Modifiers::NONE);
        r.frame(
            vec![Event::Key {
                key: Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 10.1);
        r.frame(
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
        assert_eq!(r.vals[0], 1.23456789);
        assert_eq!(r.vals[1], 2.0);
        assert!(!r.editing(0));
    }
    #[test]
    fn classified_steps_convert_feed_units_and_keep_whole_counts() {
        let ctx = egui::Context::default();
        let mut vals = [10.0, 1000.0, 2.0, 5.0];
        let mut rects = Vec::new();
        set_steps(&ctx, [0.1, 2.5, 60.0, 250.0]);
        for target in 0..4 {
            for phase in 0..3 {
                let point = rects
                    .get(target)
                    .map(|r: &Rect| r.right_top() + egui::vec2(-8.0, 6.0));
                let events = if let Some(p) = point {
                    vec![
                        Event::PointerMoved(p),
                        Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed: phase != 2,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![]
                };
                let _ = crate::headless::run_ui(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(400.0, 300.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            rects.clear();
                            for (i, v) in vals.iter_mut().enumerate() {
                                let r = match i {
                                    0 => num_kind(
                                        ui,
                                        [90.0, 24.0],
                                        v,
                                        0.0,
                                        100000.0,
                                        1.0,
                                        2,
                                        "",
                                        NumberKind::Angle,
                                    ),
                                    1 => num_kind(
                                        ui,
                                        [90.0, 24.0],
                                        v,
                                        0.0,
                                        100000.0,
                                        1.0,
                                        0,
                                        "",
                                        NumberKind::Rpm,
                                    ),
                                    2 => num_kind(
                                        ui,
                                        [90.0, 24.0],
                                        v,
                                        0.0,
                                        100000.0,
                                        1.0,
                                        3,
                                        "",
                                        NumberKind::Feed(60.0),
                                    ),
                                    _ => num(ui, [90.0, 24.0], v, 0.0, 100000.0, 1.0, 0, ""),
                                };
                                rects.push(r.rect);
                            }
                        });
                    },
                );
            }
        }
        assert_eq!(vals, [12.5, 1250.0, 3.0, 6.0]);
    }

    #[test]
    fn tab_takes_the_value_and_opens_the_next_field_and_shift_tab_the_one_before() {
        let mut r = Rig::new();
        r.settle(Modifiers::NONE);
        assert!(!r.editing(0) && !r.editing(1));
        r.click(0);
        assert!(r.editing(0), "a click opens the field");
        r.frame(
            vec![Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            Modifiers::COMMAND,
        );
        r.frame(vec![Event::Text("42".into())], Modifiers::NONE);
        r.tab(false);
        assert_eq!(r.vals[0], 42.0, "Tab takes what was typed");
        assert!(
            !r.editing(0) && r.editing(1),
            "and opens the next field: {} {} {}",
            r.editing(0),
            r.editing(1),
            r.editing(2)
        );
        r.tab(false);
        assert!(r.editing(2) && !r.editing(1));
        r.tab(true);
        assert!(r.editing(1) && !r.editing(2), "Shift+Tab goes back");
        assert_eq!(r.vals[1], 2.0, "a field left untouched keeps its value");
        // after the last field comes the button, which can be used from the keyboard, and Shift+Tab comes back to the field
        r.tab(false);
        assert!(r.editing(2));
        r.tab(false);
        let b = r.button.unwrap();
        assert!(
            r.ctx.memory(|m| m.has_focus(b)) && !r.editing(2),
            "Tab from the last field reaches the button"
        );
        r.tab(true);
        assert!(r.editing(2), "and Shift+Tab goes back to the field");
    }
}

/// A small flag for a language code, drawn with shapes (flag emoji are not in the fonts),
/// and a globe for anything else (Automatic). It tells a reader who cannot read the word "Language" what the list is for.
pub fn flag(ui: &mut Ui, code: &str) -> Response {
    flag_sized(ui, code, egui::vec2(24.0, 16.0))
}

pub fn flag_sized(ui: &mut Ui, code: &str, size: egui::Vec2) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(r) {
        paint_flag(ui.painter(), r, code, ui.visuals().text_color());
    }
    resp
}

/// Draws the flag of `code` in `r` (a globe in `ink` for "" and unknown codes).
pub fn paint_flag(painter: &egui::Painter, r: egui::Rect, code: &str, ink: egui::Color32) {
    use egui::{vec2, Color32, Pos2, Rect, Stroke};
    let p = painter.with_clip_rect(r);
    let k = r.height() / 16.0;
    match code {
        "nl" | "de" => {
            let colors = if code == "nl" {
                [
                    Color32::from_rgb(174, 28, 40),
                    Color32::WHITE,
                    Color32::from_rgb(33, 70, 139),
                ]
            } else {
                [
                    Color32::BLACK,
                    Color32::from_rgb(221, 0, 0),
                    Color32::from_rgb(255, 206, 0),
                ]
            };
            let h = r.height() / 3.0;
            for (n, color) in colors.into_iter().enumerate() {
                p.rect_filled(
                    Rect::from_min_size(r.min + vec2(0.0, h * n as f32), vec2(r.width(), h + 0.5)),
                    0.0,
                    color,
                );
            }
        }
        "it" => {
            let w = r.width() / 3.0;
            for (n, c) in [
                Color32::from_rgb(0x00, 0x92, 0x46),
                Color32::WHITE,
                Color32::from_rgb(0xce, 0x2b, 0x37),
            ]
            .into_iter()
            .enumerate()
            {
                p.rect_filled(
                    Rect::from_min_size(r.min + vec2(w * n as f32, 0.0), vec2(w + 0.5, r.height())),
                    0.0,
                    c,
                );
            }
        }
        "en" => {
            let (blue, red) = (
                Color32::from_rgb(0x01, 0x21, 0x69),
                Color32::from_rgb(0xc8, 0x10, 0x2e),
            );
            p.rect_filled(r, 0.0, blue);
            let (a, b, c, d) = (
                r.left_top(),
                r.right_bottom(),
                r.right_top(),
                r.left_bottom(),
            );
            for (u, v) in [(a, b), (c, d)] {
                p.line_segment([u, v], Stroke::new(3.2 * k, Color32::WHITE));
                p.line_segment([u, v], Stroke::new(1.2 * k, red));
            }
            let m = r.center();
            let (h, v) = (
                [Pos2::new(r.left(), m.y), Pos2::new(r.right(), m.y)],
                [Pos2::new(m.x, r.top()), Pos2::new(m.x, r.bottom())],
            );
            p.line_segment(h, Stroke::new(5.0 * k, Color32::WHITE));
            p.line_segment(v, Stroke::new(5.0 * k, Color32::WHITE));
            p.line_segment(h, Stroke::new(2.8 * k, red));
            p.line_segment(v, Stroke::new(2.8 * k, red));
        }
        _ => {
            let c = r.center();
            let rad = r.height() / 2.0 - 1.0;
            let s = Stroke::new(1.2 * k, ink);
            p.circle_stroke(c, rad, s);
            p.line_segment([Pos2::new(c.x - rad, c.y), Pos2::new(c.x + rad, c.y)], s);
            p.line_segment([Pos2::new(c.x, c.y - rad), Pos2::new(c.x, c.y + rad)], s);
            let pts: Vec<Pos2> = (0..=24)
                .map(|n| {
                    let t = n as f32 / 24.0 * std::f32::consts::TAU;
                    Pos2::new(c.x + rad * 0.45 * t.cos(), c.y + rad * t.sin())
                })
                .collect();
            p.add(egui::Shape::line(pts, s));
            return;
        }
    }
    painter.rect_stroke(
        r,
        1.5,
        Stroke::new(1.0_f32, crate::theme::tokens(painter.ctx()).line_strong),
        egui::StrokeKind::Middle,
    );
}

/// Collapsible sidebar headers, saved with the user's preferences.
pub fn set_sidebar_collapsed(ctx: &egui::Context, collapsed: Vec<String>) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("sidebar_collapsed"), collapsed));
}
pub fn sidebar_collapsed(ctx: &egui::Context) -> Vec<String> {
    ctx.data(|d| d.get_temp(egui::Id::unique("sidebar_collapsed")))
        .unwrap_or_default()
}
pub fn sidebar_header(ui: &mut Ui, key: &str, title: &str) -> bool {
    let mut collapsed = sidebar_collapsed(ui.ctx());
    let mut open = !collapsed.iter().any(|s| s == key);
    let r = ui.add(
        egui::Button::new(
            egui::RichText::new(format!("{}  {title}", if open { "▾" } else { "▸" })).heading(),
        )
        .frame(false),
    );
    if r.clicked() {
        open = !open;
        collapsed.retain(|s| s != key);
        if !open {
            collapsed.push(key.to_owned());
        }
        set_sidebar_collapsed(ui.ctx(), collapsed);
    }
    open
}

/// A compact reference-point button opening nine comfortably sized targets.
pub fn anchor_picker(ui: &mut Ui, anchor: &mut usize) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 24.0), Sense::click());
    let paint = |ui: &Ui, rect: egui::Rect, selected: usize| {
        for i in 0..9 {
            let p = rect.min + egui::vec2(7.0 + (i % 3) as f32 * 8.0, 4.0 + (i / 3) as f32 * 8.0);
            ui.painter().circle_filled(
                p,
                if i == selected { 3.0 } else { 1.5 },
                if i == selected {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().text_color()
                },
            );
        }
    };
    paint(ui, rect, *anchor);
    let response = response.on_hover_text(patiocnc_core::i18n::tr(
        "Reference point for X/Y and resizing",
    ));
    let popup = response.id.with("anchor_popup");
    popup_below(&response, popup, |ui| {
        use patiocnc_core::i18n::tr;
        let labels = [
            tr("Top left"),
            tr("Top centre"),
            tr("Top right"),
            tr("Middle left"),
            tr("Centre"),
            tr("Middle right"),
            tr("Bottom left"),
            tr("Bottom centre"),
            tr("Bottom right"),
        ];
        egui::Grid::new("anchor_grid")
            .spacing([3.0, 3.0])
            .show(ui, |ui| {
                for (i, label) in labels.iter().enumerate() {
                    let r = ui
                        .add_sized(
                            [26.0, 26.0],
                            crate::theme::components::toggle(
                                ui,
                                if i == *anchor { "●" } else { "·" },
                                i == *anchor,
                            ),
                        )
                        .on_hover_text(*label);
                    if r.clicked() {
                        *anchor = i;
                        ui.close();
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
    });
}

/// A tooltip at the pointer for as long as this is called each frame (egui's `show_tooltip_text` before 0.32).
pub fn show_tooltip_text(ctx: &egui::Context, layer: egui::LayerId, id: egui::Id, text: &str) {
    egui::Tooltip::always_open(ctx.clone(), layer, id, egui::PopupAnchor::Pointer).show(|ui| {
        ui.label(text);
    });
}

/// The reason a block of controls made with `add_enabled_ui` is greyed out, shown when the pointer is over it, under the
/// help of the control the pointer is on. `why` is `None` while it is enabled.
pub fn why_ui<R>(r: egui::InnerResponse<R>, why: Option<&str>) -> egui::InnerResponse<R> {
    let Some(w) = why else {
        return r;
    };
    let resp = &r.response;
    if !resp.contains_pointer() {
        return r;
    }
    // egui shows one tooltip per layer, and the help of the control may be given after this call (`check(..).tip(..)`),
    // so the two are shown together at the end of the frame; the innermost block (the first one here) wins
    let ctx = &resp.ctx;
    let frame = ctx.cumulative_frame_nr();
    let why = PendingWhy {
        frame,
        layer: resp.layer_id,
        rect: resp.rect,
        id: resp.id.with("why"),
        text: w.to_owned(),
    };
    let first = ctx
        .data(|d| d.get_temp::<PendingWhy>(pending_why_id()))
        .is_none_or(|p| p.frame != frame);
    if first {
        ctx.data_mut(|d| d.insert_temp(pending_why_id(), why));
        ctx.add_plugin(WhyTooltip);
    }
    r
}

/// The reason of the greyed-out block under the pointer in this frame.
#[derive(Clone)]
struct PendingWhy {
    frame: u64,
    layer: egui::LayerId,
    rect: egui::Rect,
    id: egui::Id,
    text: String,
}

fn pending_why_id() -> egui::Id {
    egui::Id::unique("reason_of_disabled_block_under_pointer")
}

/// Shows the reason of [`why_ui`] once the frame's controls have given their help.
struct WhyTooltip;

impl egui::Plugin for WhyTooltip {
    fn debug_name(&self) -> &'static str {
        "why_ui"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let frame = ctx.cumulative_frame_nr();
        let Some(why) = ctx
            .data(|d| d.get_temp::<PendingWhy>(pending_why_id()))
            .filter(|p| p.frame == frame)
        else {
            return;
        };
        let help = ctx
            .data(|d| d.get_temp::<DisabledHelp>(disabled_help_id()))
            .filter(|h| {
                h.frame == frame
                    && h.layer == why.layer
                    && why.rect.expand(1.0).contains_rect(h.rect)
            });
        egui::Tooltip::always_open(ctx, why.layer, why.id, egui::PopupAnchor::Pointer).show(|ui| {
            if let Some(h) = help {
                ui.label(h.text);
                ui.separator();
            }
            ui.label(why.text);
        });
    }
}

/// egui releases text focus at the beginning of Escape's frame. The canvas must still
/// leave that key to the numeric editor that was active in the preceding frame.
pub fn numeric_escape(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape))
        && ctx
            .data(|d| d.get_temp::<u64>(egui::Id::unique("numeric_editor_frame")))
            .is_some_and(|frame| ctx.cumulative_frame_nr().saturating_sub(frame) <= 1)
}
