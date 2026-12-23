//! The two parts of a Flute operation's card: *Depth along the path* (always shown) and *Pattern* (behind Advanced options). Both
//! draw a preview from `flute::preview`, the same numbers the generator cuts. What the settings mean is decided in
//! `patiocnc_core::flute`; this only shows and edits them.
use crate::fields::row::{seg_width, Section};
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui};
use patiocnc_core::flute::{self, Curve, Flips, Flute, Pattern, Profile, Shape, Wave};
use patiocnc_core::i18n::{tr, tr_dyn, tr_nf};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Tool};
use patiocnc_core::settings::FieldKind;

/// The groove's colour in the previews, and the colour of the stock above it.
fn colours(ui: &Ui) -> (Color32, Color32, Color32) {
    let dark = ui.visuals().dark_mode;
    let stock = if dark {
        Color32::from_rgb(92, 74, 56)
    } else {
        Color32::from_rgb(222, 196, 160)
    };
    let cut = if dark {
        Color32::from_rgb(40, 32, 26)
    } else {
        Color32::from_rgb(140, 104, 70)
    };
    (stock, cut, ui.visuals().hyperlink_color)
}

/// A length field of `lo..=hi` mm, as the cards draw them.
fn len_kind((lo, hi): (f64, f64)) -> FieldKind {
    crate::fields::number::len_kind(lo, hi)
}

/// A drop-down `w` wide over `items`, showing `name(item)`; the item picked goes to `got` (`changed()` then).
fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    cur: T,
    items: &[T],
    name: impl Fn(T) -> String,
    got: &mut Option<T>,
) -> egui::Response {
    let mut r = egui::ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(name(cur))
        .show_ui(ui, |ui| {
            for &it in items {
                if ui.selectable_label(it == cur, name(it)).clicked() && it != cur {
                    *got = Some(it);
                }
            }
        })
        .response;
    if got.is_some() {
        r.mark_changed();
    }
    r
}

/// The width of a drop-down of `items`.
fn pick_width<T: Copy>(ui: &Ui, items: &[T], name: impl Fn(T) -> String) -> f32 {
    let names: Vec<String> = items.iter().map(|&i| name(i)).collect();
    crate::widgets::combo_fit(ui, &names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// *Depth along the path*: the profile's mode, its fields, a side view of the groove and *alternate passes*. `len` is the length the
/// preview shows (the operation's longest path), `pass` the depth per pass in effect, `flips` its flipped and selected paths; the
/// labels share a column at least `lmin` wide. Returns true when something changed.
pub(super) fn profile(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    len: f64,
    pass: f64,
    flips: &Flips,
    lmin: f32,
) -> bool {
    let mut changed = false;
    let depth = p.depth;
    let f = p.flute.get_or_insert_with(Flute::default);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(tr("Depth along the path")).strong())
            .tip(tr("How deep the tool is at each point as it follows the path. Depth above is the deepest point"));
        let sel = match f.profile { Profile::Constant => 0, Profile::Ramp { .. } => 1, Profile::Taper { .. } => 2 };
        let names = [tr("Constant"), tr("Ramp"), tr("Taper")];
        let (mut mode, mut curve_pick) = (None, None);
        let (curves, curve_tip): (&[Curve], &str) = match f.profile {
            Profile::Ramp { .. } => (&[Curve::Linear, Curve::Smooth], tr("Straight: one even slope. Smooth: eases in and out, with no kink where it starts and ends")),
            _ => (&Curve::ALL, tr("Straight: an even slope. Smooth: eases in and out. Round end: steep at the surface and flat at the bottom, like a carved flute")),
        };
        let cname = |c: Curve| tr_dyn(c.name_key());
        let cw = pick_width(ui, curves, cname);
        let mut s = Section::new(("flute_profile", id)).label_min(lmin).custom("shape", tr("Shape"), seg_width(ui, &names), |ui, w| {
            let (c, mut r) = crate::fields::choice(ui, ("flshape", id), w, &names, &[
                tr("The same depth all along the path"),
                tr("From a start depth at the start of the path to the depth at its end"),
                tr("Down from the surface at the start, at full depth in the middle, back up at the end: a flute"),
            ], sel);
            mode = c.filter(|i| *i != sel);
            if mode.is_some() {
                r.mark_changed();
            }
            r
        }).narrows();
        let curve = match &mut f.profile {
            Profile::Constant => None,
            Profile::Ramp { start, curve } => {
                s = s.number("start", tr("Start at"), len_kind(flute::START), start).note(tr("deep, to the depth at the end"));
                Some(*curve)
            }
            Profile::Taper { inl, out, curve } => {
                s = s
                    .number("in", tr("In"), len_kind(flute::ALONG), inl)
                    .number("out", tr("Out"), len_kind(flute::ALONG), out)
                    .tip(tr("How long the slope back up to the surface is at the end of the path"))
                    .beside();
                Some(*curve)
            }
        };
        if let Some(c) = curve {
            s = s.custom("curve", tr("Slope"), cw, move |ui, w| pick(ui, ("flcurve", id), w, c, curves, cname, &mut curve_pick)).tip(curve_tip);
        }
        changed |= s.show(ui).changed;
        if let Some(i) = mode {
            f.profile = f.profile.with_mode(["constant", "ramp", "taper"][i]);
        }
        if let (Some(c), Profile::Ramp { curve, .. } | Profile::Taper { curve, .. }) = (curve_pick, &mut f.profile) {
            *curve = c;
        }
        let preview = flute::preview(f, len, depth, 240);
        side_view(ui, &preview, depth.max(flute::max_depth(f, depth)), pass, len);
        changed |= flip_row(ui, f, flips);
        changed |= crate::widgets::check(ui, &mut f.alt, tr("Cut back and forth on open paths"))
            .tip(tr("Each pass after the first goes back the way the last one came, so the tool goes down where it is instead of travelling back to the start"))
            .changed();
    });
    changed
}

/// *Flip selected paths* and how many paths are flipped. A constant depth has no ends to turn round, so it has no such row.
fn flip_row(ui: &mut Ui, f: &mut Flute, flips: &Flips) -> bool {
    if matches!(f.profile, Profile::Constant) {
        return false;
    }
    let why = flips.why(f);
    ui.horizontal_wrapped(|ui| {
        let clicked = ui
            .add_enabled(why.is_none(), egui::Button::new(tr("Flip selected paths")))
            .on_hover_text(tr("Turns the depth of each selected path round: it comes in at the other end. The pattern and the direction of the cut stay as they are. The drawing marks the end each path comes in at"))
            .on_disabled_hover_text(why.unwrap_or_default())
            .clicked();
        if flips.flipped > 0 {
            ui.weak(tr_nf(
                flips.paths as u64,
                "{k} of {n} path flipped",
                "{k} of {n} paths flipped",
                &[("k", &flips.flipped)],
            ));
        }
        if clicked {
            f.toggle_flip(&flips.selected);
        }
        clicked
    })
    .inner
}

/// The side view of the groove: the stock in section along the path, the depth cut out of it, and the pass depths as faint lines.
fn side_view(ui: &mut Ui, pts: &[[f64; 3]], deepest: f64, pass: f64, len: f64) {
    let (stock, cut, _) = colours(ui);
    let w = ui.available_width().max(60.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 44.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let top = rect.min.y + 8.0;
    let h = rect.height() - 12.0;
    let deep = deepest.max(0.1);
    let lift = pts.iter().map(|p| -p[1]).fold(0.0, f64::max);
    // above the stock there is room for what a pattern lifts: 8 px, in proportion
    let scale = h as f64 / (deep + lift.min(deep * 0.3));
    let top = top + (lift.min(deep * 0.3) * scale) as f32 - 8.0 * (lift > 0.0) as u8 as f32;
    let x = |s: f64| rect.min.x + (s / len.max(1e-9)) as f32 * rect.width();
    let y = |d: f64| top + (d * scale) as f32;
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.min.x, top), rect.max),
        2.0,
        stock,
    );
    // the groove: down to the depth, never above the surface
    let mut poly: Vec<Pos2> = pts
        .iter()
        .map(|p| Pos2::new(x(p[0]), y(p[1].max(0.0))))
        .collect();
    poly.push(Pos2::new(rect.max.x, top));
    poly.push(Pos2::new(rect.min.x, top));
    for w in poly.windows(2) {
        // filled as thin quads, since the shape is not convex
        let (a, b) = (w[0], w[1]);
        if a.y > top || b.y > top {
            painter.add(egui::Shape::convex_polygon(
                vec![Pos2::new(a.x, top), a, b, Pos2::new(b.x, top)],
                cut,
                Stroke::NONE,
            ));
        }
    }
    if pass > 0.0 && pass < deep {
        let mut d = pass;
        while d < deep - 1e-9 {
            painter.line_segment(
                [Pos2::new(rect.min.x, y(d)), Pos2::new(rect.max.x, y(d))],
                Stroke::new(1.0_f32, ui.visuals().weak_text_color().gamma_multiply(0.4)),
            );
            d += pass;
        }
    }
    // the tool's path, lifted parts included
    let path: Vec<Pos2> = pts.iter().map(|p| Pos2::new(x(p[0]), y(p[1]))).collect();
    painter.add(egui::Shape::line(
        path,
        Stroke::new(1.5_f32, ui.visuals().strong_text_color()),
    ));
    resp.on_hover_text(tr("Side view along the longest path of the operation: the stock is cut away where the groove is; faint lines are the passes"));
}

/// *Pattern*: on or off, a preset, the two waves, fitting and fading, and a top view. `tool` gives the diameter (for the
/// presets); the labels share a column at least `lmin` wide. Returns true when something changed.
pub(super) fn pattern(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tool: Option<&Tool>,
    len: f64,
    lmin: f32,
) -> bool {
    let mut changed = false;
    let depth = p.depth;
    let dia = tool.map_or(6.0, |t| t.dia);
    let f = p.flute.get_or_insert_with(Flute::default);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut on = f.rise.is_some() || f.side.is_some();
        if crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Pattern")).strong())
            .tip(tr("Weaves a repeating motion over the path: the tool rises and falls, swings from side to side, or both"))
            .changed()
        {
            (f.rise, f.side) = if on { Pattern::Zigzag.waves(depth, dia) } else { (None, None) };
            changed = true;
        }
        if !on { return; }
        let cur = Pattern::of(f, depth, dia);
        let name = |p: Option<Pattern>| p.map_or_else(|| tr("Custom").to_string(), |p| tr_dyn(p.name_key()));
        let items: Vec<Option<Pattern>> = Pattern::ALL.into_iter().filter(|p| *p != Pattern::None).map(Some).collect();
        let pw = pick_width(ui, &items, name);
        let mut preset = None;
        let mut fade = f.fade.unwrap_or(0.0);
        let rise_fresh = Wave { shape: Shape::Sine, amp: (depth * 0.5).max(0.1), len: (dia * 3.0).max(4.0), phase: 0.0 };
        let side_fresh = Wave { shape: Shape::Triangle, amp: dia.max(0.5), len: (dia * 4.0).max(4.0), phase: 0.0 };
        let s = Section::new(("flute_pattern", id))
            .label_min(lmin)
            .custom("preset", tr("Preset"), pw, |ui, w| pick(ui, ("flpat", id), w, cur, &items, name, &mut preset))
            .tip(tr("A starting point for both waves, made to the depth and the tool. Change any value after it"));
        let (mut rise_on, mut side_on) = (f.rise.is_some(), f.side.is_some());
        let (mut rise_shape, mut side_shape) = (None, None);
        let s = Wave3 { key: "flrise", title: tr("Up and down"), size: tr("Height"), tip: tr("Lifts the tool up from the depth along the path and back down. A height bigger than the depth lifts it out of the stock") }
            .rows(ui, s, id, &mut rise_on, f.rise.as_mut(), &mut rise_shape);
        let s = Wave3 { key: "flside", title: tr("Side to side"), size: tr("Width"), tip: tr("Moves the tool to either side of the path, by up to the width each way (to the left first)") }
            .rows(ui, s, id, &mut side_on, f.side.as_mut(), &mut side_shape);
        let names = [tr("Regular"), tr("Center"), tr("Fit")];
        let selected = if f.fit { 2 } else { usize::from(f.center) };
        let out = s
            .custom("placement", tr("Placement"), seg_width(ui, &names), |ui, w| {
                let (choice, mut response) = crate::fields::choice(ui, ("placement", id), w, &names, &[
                    tr("Start at the beginning of the path with the specified wavelengths"),
                    tr("Keep the wavelengths and split the extra length evenly between both ends"),
                    tr("Scale both waves so the longest repeats a whole number of times"),
                ], selected);
                if let Some(i) = choice.filter(|i| *i != selected) {
                    f.fit = i == 2;
                    f.center = i == 1;
                    response.mark_changed();
                }
                response
            }).narrows()
            .number("fade", tr("Fade"), len_kind(flute::ALONG), &mut fade)
            .tip(tr("The waves grow from nothing over this length at each end of the path (0 = at full size straight away)"))
            .show(ui);
        changed |= out.changed;
        let row = |key: &str| out.rows.iter().find(|r| r.key == egui::Id::unique(key));
        apply(&mut f.rise, row("flrise").is_some_and(|r| r.changed), rise_on, rise_shape, rise_fresh);
        apply(&mut f.side, row("flside").is_some_and(|r| r.changed), side_on, side_shape, side_fresh);
        if row("fade").is_some_and(|r| r.changed) {
            f.fade = (fade > 0.0).then_some(fade);
        }
        if let Some(Some(pt)) = preset {
            (f.rise, f.side) = pt.waves(depth, dia);
        }
        let preview = flute::preview(f, len, depth, 600);
        let radii: Vec<f64> = preview.iter().map(|q| tool.map_or(dia / 2.0, |t| flute::cut_radius(t, q[1]))).collect();
        top_view(ui, &preview, &radii, dia, f.side.map_or(0.0, |w| w.amp), len);
    });
    changed
}

/// The words of one wave's rows. Its rows (on or off, shape, size, length and phase) are section rows whose labels wrap or go
/// above the fields when the card is narrow (inches, longer languages), so a wave never widens the panel (U0 workspace audit H8).
struct Wave3 {
    key: &'static str,
    title: &'static str,
    size: &'static str,
    tip: &'static str,
}

impl Wave3 {
    /// Adds the wave's rows to `s`: the check box `on`, and the rest while the wave `w` is on (a shape picked goes to `got`).
    fn rows<'a>(
        self,
        ui: &Ui,
        s: Section<'a>,
        id: OperationId,
        on: &'a mut bool,
        w: Option<&'a mut Wave>,
        got: &'a mut Option<Shape>,
    ) -> Section<'a> {
        let key = self.key;
        let s = s.check(key, self.title, on).tip(self.tip);
        let Some(wv) = w else { return s };
        let sname = |s: Shape| tr_dyn(s.name_key());
        let sw = pick_width(ui, &Shape::ALL, sname);
        let cur = wv.shape;
        s.custom((key, "shape"), tr("Shape"), sw, move |ui, w| pick(ui, (key, id, "shape"), w, cur, &Shape::ALL, sname, got))
            .tip(tr("The shape of the wave: smooth, straight lines between the peaks, a jump halfway, or a slow climb and a sudden drop"))
            .number((key, "amp"), self.size, len_kind(flute::AMP), &mut wv.amp)
            .number((key, "len"), tr("Length"), len_kind(flute::WAVE_LEN), &mut wv.len)
            .tip(tr("The length of one wave along the path"))
            .beside()
            .number((key, "phase"), tr("Shift"), FieldKind::Angle { min: flute::PHASE.0, max: flute::PHASE.1 }, &mut wv.phase)
            .tip(tr("Where the first wave starts: 180° starts it halfway through, 90° a quarter of the way"))
    }
}

/// What a wave's rows did: turned on (as `fresh`) or off by its check box (`toggled`), or its shape picked.
fn apply(w: &mut Option<Wave>, toggled: bool, on: bool, shape: Option<Shape>, fresh: Wave) {
    if toggled {
        *w = on.then_some(fresh);
    } else if let (Some(s), Some(wv)) = (shape, w.as_mut()) {
        wv.shape = s;
    }
}

/// The top view of the pattern over a straight stretch of path: the path's centre line, the tool's centre where it cuts (strong) and
/// where it is lifted out of the stock (faint), and the width of the cut around it (`radii`, one per point).
fn top_view(ui: &mut Ui, pts: &[[f64; 3]], radii: &[f64], dia: f64, amp: f64, len: f64) {
    let (stock, cut, accent) = colours(ui);
    let w = ui.available_width().max(60.0);
    let half = (amp + dia / 2.0).max(1.0);
    let h = 52.0_f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, stock);
    // the same scale along and across, unless the stretch is too long for that: then across is stretched to stay readable
    let sx = rect.width() as f64 / len.max(1e-9);
    let sy = ((h as f64 - 8.0) / (2.0 * half)).min(sx.max((h as f64 - 8.0) / (2.0 * half) * 0.25));
    let cy = rect.center().y;
    let at = |p: &[f64; 3]| Pos2::new(rect.min.x + (p[0] * sx) as f32, cy - (p[2] * sy) as f32);
    // the cut: a disc as wide as the tool cuts at the surface there, wherever the tool is below it
    for (p, r) in pts.iter().zip(radii) {
        if p[1] > 0.0 && *r > 0.0 {
            painter.circle_filled(at(p), ((r * sy) as f32).max(0.75), cut);
        }
    }
    painter.line_segment(
        [Pos2::new(rect.min.x, cy), Pos2::new(rect.max.x, cy)],
        Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
    );
    for w in pts.windows(2) {
        let lifted = w[0][1] <= 0.0 && w[1][1] <= 0.0;
        let col = if lifted {
            accent.gamma_multiply(0.35)
        } else {
            accent
        };
        painter.line_segment([at(&w[0]), at(&w[1])], Stroke::new(1.5_f32, col));
    }
    resp.on_hover_text(tr("Top view of the pattern along the path (up to 200 mm): dark where the tool cuts, faint where it is lifted out of the stock"));
}
