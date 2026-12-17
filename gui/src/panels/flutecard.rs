//! The two parts of a Flute operation's card: *Depth along the path* (always shown) and *Pattern* (behind Advanced options). Both
//! draw a preview from `flute::preview`, the same numbers the generator cuts. What the settings mean is decided in
//! `patiocnc_core::flute`; this only shows and edits them.
use super::{dl_w, dv_w};
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui};
use patiocnc_core::flute::{self, Curve, Flute, Pattern, Profile, Shape, Wave};
use patiocnc_core::i18n::{tr, tr_dyn};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Tool};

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

fn field_w(ui: &Ui) -> f32 {
    if crate::widgets::inches(ui) {
        56.0
    } else {
        46.0
    }
}

/// A combo box over `items`, showing `name(item)`. Returns the item picked when it changed.
fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    cur: T,
    items: &[T],
    name: impl Fn(T) -> String,
    tip: &str,
) -> Option<T> {
    let mut got = None;
    let r = egui::ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(name(cur))
        .show_ui(ui, |ui| {
            for &it in items {
                if ui.selectable_label(it == cur, name(it)).clicked() && it != cur {
                    got = Some(it);
                }
            }
        });
    if !tip.is_empty() {
        r.response.tip(tip);
    }
    got
}

/// *Depth along the path*: the profile's mode, its fields, a side view of the groove and *alternate passes*. `len` is the length the
/// preview shows (the operation's longest path), `pass` the depth per pass in effect. Returns true when something changed.
pub(super) fn profile(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    len: f64,
    pass: f64,
    l1: f32,
    sp: f32,
) -> bool {
    let mut changed = false;
    let depth = p.depth;
    let f = p.flute.get_or_insert_with(Flute::default);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = sp;
        ui.label(egui::RichText::new(tr("Depth along the path")).strong())
            .tip(tr("How deep the tool is at each point as it follows the path. Depth above is the deepest point"));
        ui.horizontal(|ui| {
            crate::toolmgr::rlabel(ui, l1, tr("Shape"));
            let sel = match f.profile { Profile::Constant => 0, Profile::Ramp { .. } => 1, Profile::Taper { .. } => 2 };
            let (c, _) = crate::zoomcard::seg3(ui, [tr("Constant"), tr("Ramp"), tr("Taper")], [
                tr("The same depth all along the path"),
                tr("From a start depth at the start of the path to the depth at its end"),
                tr("Down from the surface at the start, at full depth in the middle, back up at the end: a flute"),
            ], sel);
            if let Some(i) = c.filter(|i| *i != sel) {
                f.profile = f.profile.with_mode(["constant", "ramp", "taper"][i]);
                changed = true;
            }
        });
        let fw = field_w(ui);
        match &mut f.profile {
            Profile::Constant => {}
            Profile::Ramp { start, curve } => {
                ui.horizontal(|ui| {
                    crate::toolmgr::rlabel(ui, l1, tr("Start at"));
                    changed |= dl_w(ui, fw, start, flute::START.0, flute::START.1, "");
                    ui.weak(crate::widgets::len_unit(ui));
                    ui.weak(tr("deep, to the depth at the end"));
                });
                ui.horizontal(|ui| {
                    crate::toolmgr::rlabel(ui, l1, tr("Slope"));
                    if let Some(c) = pick(ui, ("flcurve", id), 120.0, *curve, &[Curve::Linear, Curve::Smooth], |c| tr_dyn(c.name_key()), tr("Straight: one even slope. Smooth: eases in and out, with no kink where it starts and ends")) { *curve = c; changed = true; }
                });
            }
            Profile::Taper { inl, out, curve } => {
                ui.horizontal(|ui| {
                    crate::toolmgr::rlabel(ui, l1, tr("In"));
                    changed |= dl_w(ui, fw, inl, flute::ALONG.0, flute::ALONG.1, "");
                    ui.weak(crate::widgets::len_unit(ui));
                    ui.add_space(8.0);
                    ui.label(tr("Out")).tip(tr("How long the slope back up to the surface is at the end of the path"));
                    changed |= dl_w(ui, fw, out, flute::ALONG.0, flute::ALONG.1, "");
                    ui.weak(crate::widgets::len_unit(ui));
                });
                ui.horizontal(|ui| {
                    crate::toolmgr::rlabel(ui, l1, tr("Slope"));
                    if let Some(c) = pick(ui, ("flcurve", id), 120.0, *curve, &Curve::ALL, |c| tr_dyn(c.name_key()), tr("Straight: an even slope. Smooth: eases in and out. Round end: steep at the surface and flat at the bottom, like a carved flute")) { *curve = c; changed = true; }
                });
            }
        }
        let preview = flute::preview(f, len, depth, 240);
        side_view(ui, &preview, depth.max(flute::max_depth(f, depth)), pass, len);
        changed |= crate::widgets::check(ui, &mut f.alt, tr("Cut back and forth on open paths"))
            .tip(tr("Each pass after the first goes back the way the last one came, so the tool goes down where it is instead of travelling back to the start"))
            .changed();
    });
    changed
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

/// *Pattern*: on or off, a preset, the two waves, fitting and fading, and a top view. `dia` is the tool's diameter (for the presets).
/// Returns true when something changed.
pub(super) fn pattern(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tool: Option<&Tool>,
    len: f64,
    l1: f32,
    sp: f32,
) -> bool {
    let mut changed = false;
    let depth = p.depth;
    let dia = tool.map_or(6.0, |t| t.dia);
    let f = p.flute.get_or_insert_with(Flute::default);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = sp;
        let mut on = f.rise.is_some() || f.side.is_some();
        if crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Pattern")).strong())
            .tip(tr("Weaves a repeating motion over the path: the tool rises and falls, swings from side to side, or both"))
            .changed()
        {
            (f.rise, f.side) = if on { Pattern::Zigzag.waves(depth, dia) } else { (None, None) };
            changed = true;
        }
        if !on { return; }
        ui.horizontal(|ui| {
            crate::toolmgr::rlabel(ui, l1, tr("Preset"));
            let cur = Pattern::of(f, depth, dia);
            let name = |p: Option<Pattern>| p.map_or_else(|| tr("Custom").to_string(), |p| tr_dyn(p.name_key()));
            let items: Vec<Option<Pattern>> = Pattern::ALL.into_iter().filter(|p| *p != Pattern::None).map(Some).collect();
            if let Some(Some(pt)) = pick(ui, ("flpat", id), 180.0, cur, &items, name, tr("A starting point for both waves, made to the depth and the tool. Change any value after it")) {
                (f.rise, f.side) = pt.waves(depth, dia);
                changed = true;
            }
        });
        changed |= wave_row(ui, ("flrise", id), &mut f.rise, tr("Up and down"), tr("Height"), tr("Lifts the tool up from the depth along the path and back down. A height bigger than the depth lifts it out of the stock"), Wave { shape: Shape::Sine, amp: (depth * 0.5).max(0.1), len: (dia * 3.0).max(4.0), phase: 0.0 }, l1);
        changed |= wave_row(ui, ("flside", id), &mut f.side, tr("Side to side"), tr("Width"), tr("Moves the tool to either side of the path, by up to the width each way (to the left first)"), Wave { shape: Shape::Triangle, amp: dia.max(0.5), len: (dia * 4.0).max(4.0), phase: 0.0 }, l1);
        ui.horizontal(|ui| {
            changed |= crate::widgets::check(ui, &mut f.fit, tr("Whole waves on each path"))
                .tip(tr("Stretches or squeezes the waves a little so a whole number of them fits each path: the pattern ends as it starts, and a closed shape joins up"))
                .changed();
            ui.add_space(8.0);
            let mut fade = f.fade.unwrap_or(0.0);
            ui.label(tr("Fade")).tip(tr("The waves grow from nothing over this length at each end of the path (0 = at full size straight away)"));
            if dl_w(ui, field_w(ui), &mut fade, flute::ALONG.0, flute::ALONG.1, "") { f.fade = (fade > 0.0).then_some(fade); changed = true; }
            ui.weak(crate::widgets::len_unit(ui));
        });
        let preview = flute::preview(f, len.min(200.0), depth, 600);
        let radii: Vec<f64> = preview.iter().map(|q| tool.map_or(dia / 2.0, |t| flute::cut_radius(t, q[1]))).collect();
        top_view(ui, &preview, &radii, dia, f.side.map_or(0.0, |w| w.amp), len.min(200.0));
    });
    changed
}

/// One wave: on or off, its shape, size, length and phase. `fresh` is what it becomes when turned on.
#[allow(clippy::too_many_arguments)]
fn wave_row(
    ui: &mut Ui,
    id: (&str, OperationId),
    w: &mut Option<Wave>,
    title: &str,
    size: &str,
    tip: &str,
    fresh: Wave,
    l1: f32,
) -> bool {
    let mut changed = false;
    let fw = field_w(ui);
    ui.horizontal(|ui| {
        let mut on = w.is_some();
        if crate::widgets::check(ui, &mut on, title).tip(tip).changed() { *w = on.then_some(fresh); changed = true; }
        let Some(wv) = w.as_mut() else { return };
        let rest = (l1 + 40.0 - ui.min_rect().width()).max(4.0);
        ui.add_space(rest);
        if let Some(s) = pick(ui, (id.0, id.1, "shape"), 90.0, wv.shape, &Shape::ALL, |s| tr_dyn(s.name_key()), tr("The shape of the wave: smooth, straight lines between the peaks, a jump halfway, or a slow climb and a sudden drop")) { wv.shape = s; changed = true; }
    });
    if let Some(wv) = w.as_mut() {
        // three label-field-unit groups that wrap as wholes when the card is narrower than the row (inches, longer languages): a
        // fixed row ran past the panel's edge and left the whole panel cut off on its left (U0 workspace audit H8)
        ui.horizontal_wrapped(|ui| {
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.label(size);
                changed |= dl_w(ui, fw, &mut wv.amp, flute::AMP.0, flute::AMP.1, "");
                ui.weak(crate::widgets::len_unit(ui));
            });
            ui.horizontal(|ui| {
                ui.label(tr("every")).tip(tr("The length of one wave along the path"));
                changed |= dl_w(ui, fw, &mut wv.len, flute::WAVE_LEN.0, flute::WAVE_LEN.1, "");
                ui.weak(crate::widgets::len_unit(ui));
            });
            // a group is never split, but neither does the wrapped row move one that does not fit: start a new line for the last
            // group when it would run past the panel's edge (inches and longer translations do); available_width() here is the whole row's
            let sp = ui.spacing().item_spacing.x;
            let text = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_owned(), egui::TextStyle::Body.resolve(ui.style()), Color32::WHITE).size().x;
            if text(ui, tr("shift")) + text(ui, "°") + 48.0 + 3.0 * sp > ui.max_rect().right() - ui.cursor().min.x {
                ui.end_row();
                ui.add_space(22.0);
            }
            ui.horizontal(|ui| {
                ui.label(tr("shift")).tip(tr("Where the first wave starts: 180° starts it halfway through, 90° a quarter of the way"));
                changed |= dv_w(ui, 48.0, &mut wv.phase, flute::PHASE.0, flute::PHASE.1, "");
                ui.weak("°");
            });
        });
    }
    changed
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
