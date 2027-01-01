//! Trace picture: a picture is traced into closed shapes (see `patiocnc_core::bitmap`). The dialog shows the picture
//! with the traced outlines on top, and the shapes are placed on the stock like any other imported drawing.
use crate::imagechoice::Picture;
use crate::jobs::{Job, Poll};
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use patiocnc_core::bitmap::{Bitmap, Mode, Opts};
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::svg::Imported;
use std::sync::Arc;

type Traced = Result<Imported, String>;

#[derive(Default)]
pub struct TraceTool {
    pub open: bool,
    pub name: String,
    pub bm: Option<Arc<Bitmap>>,
    pub opts: Opts,
    pub tex: Option<egui::TextureHandle>,
    /// The latest finished trace. While a newer one is being worked out it is still drawn, faded.
    pub result: Option<Traced>,
    /// The settings changed since the running trace (or the shown one) was started.
    pub dirty: bool,
    /// The trace running on a worker thread (one at a time); its answer arrives here.
    pub job: Option<Job<Traced>>,
    /// When the running trace started: the busy sign over the preview only shows once the wait is long enough to notice.
    pub started: Option<std::time::Instant>,
    /// The settings to remember for next time (see `Settings::trace`).
    pub remember: Option<Opts>,
    /// Tracing a picture that is also the backdrop: its (x, y, width in mm). The shapes then land exactly on it, so the width is not free.
    pub link: Option<(f64, f64, f64)>,
}

impl TraceTool {
    pub fn load(
        &mut self,
        picture: &Picture,
        stock: (f64, f64),
        saved: Option<Opts>,
    ) -> Result<(), String> {
        let bm = Bitmap::load(&picture.bytes)?;
        // Keep the last settings and size the picture to fit in 80% of the stock.
        let aspect = bm.h as f64 / bm.w as f64;
        let w = (stock.0 * 0.8).min(stock.1 * 0.8 / aspect);
        self.name.clone_from(&picture.name);
        self.opts = Opts {
            width_mm: (w * 10.0).round() / 10.0,
            ..saved.unwrap_or_default()
        };
        self.bm = Some(Arc::new(bm));
        self.tex = None;
        self.result = None;
        self.job = None;
        self.started = None; // an answer still on its way for the previous picture is dropped
        self.dirty = true;
        self.link = None;
        self.open = true;
        Ok(())
    }

    /// A trace is running or waiting to start: what is shown does not match the settings yet.
    pub fn working(&self) -> bool {
        self.dirty || self.job.is_some()
    }

    /// Collect a finished trace and start the next one when the settings changed meanwhile. The window never waits for a trace.
    fn pump(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.job {
            match job.poll() {
                Poll::Ready(r) => {
                    self.result = Some(r);
                    self.job = None;
                    self.started = None;
                }
                Poll::Lost => {
                    self.job = None;
                    self.started = None;
                }
                Poll::Running => {}
            }
        }
        if self.dirty && self.job.is_none() {
            if let Some(bm) = self.bm.clone() {
                let opts = self.opts.clone();
                self.started = Some(std::time::Instant::now());
                self.dirty = false;
                self.job = Some(Job::spawn(ctx, "trace", move || bm.trace(&opts)));
            }
        }
    }
}

pub enum Action {
    Place {
        imp: Imported,
        name: String,
        origin: Option<[f64; 2]>,
    },
}

pub fn dialog(ctx: &egui::Context, t: &mut TraceTool) -> Option<Action> {
    if !t.open {
        return None;
    }
    let (mut place, mut cancel) = (false, false);
    {
        let Some(bm) = t.bm.clone() else {
            t.open = false;
            return None;
        };
        if t.tex.is_none() {
            let px = bm.luma.iter().map(|&v| Color32::from_gray(v)).collect();
            t.tex = Some(ctx.load_texture(
                "trace_src",
                egui::ColorImage::new([bm.w, bm.h], px),
                egui::TextureOptions::LINEAR,
            ));
        }
        // on top of a backdrop the traced area has the backdrop's scale
        if let Some((_, _, bw)) = t.link {
            let (x0, _, x1, _) = bm.region(&t.opts);
            let want = (x1 - x0) as f64 * bw / bm.w as f64;
            if (t.opts.width_mm - want).abs() > 1e-6 {
                t.opts.width_mm = want;
                t.dirty = true;
            }
        }
        t.pump(ctx);
    }
    // as large as the window allows: the picture is what the settings are judged by
    let (dw, ph) = {
        let r = ctx.content_rect();
        (
            (r.width() - 140.0).clamp(380.0, 660.0),
            (r.height() - 90.0 - 466.0).clamp(160.0, 460.0),
        )
    };
    egui::Window::new("Trace picture").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Trace picture", egui::pos2(560.0, 172.0))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(dw);
        if crate::csd::dialog_header(ui, tr("Trace picture"), true) { cancel = true; }
        crate::csd::scroll(ui, 96.0 + crate::csd::footer_room(ui), |ui| {
        let (bw, bh) = t.bm.as_ref().map(|b| (b.w as f32, b.h as f32)).unwrap_or((1.0, 1.0));
        // the picture, dimmed, with the traced outlines on top
        let size = Vec2::new(dw, (dw * bh / bw).min(ph));
        let scale = (size.x / bw).min(size.y / bh);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(dw, size.y), Sense::hover());
        let img = Rect::from_center_size(rect.center(), Vec2::new(bw * scale, bh * scale));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
        if let Some(tex) = &t.tex { painter.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(110)); }
        // the part that is traced; what is cropped or trimmed away is darkened
        let (x0, y0, x1, y1) = t.bm.as_ref().map(|b| b.region(&t.opts)).unwrap_or((0, 0, bw as usize, bh as usize));
        let reg = Rect::from_min_max(Pos2::new(img.min.x + x0 as f32 * scale, img.min.y + y0 as f32 * scale), Pos2::new(img.min.x + x1 as f32 * scale, img.min.y + y1 as f32 * scale));
        if reg != img {
            let shade = Color32::from_black_alpha(120);
            for r in [
                Rect::from_min_max(img.min, Pos2::new(img.max.x, reg.min.y)), Rect::from_min_max(Pos2::new(img.min.x, reg.max.y), img.max),
                Rect::from_min_max(Pos2::new(img.min.x, reg.min.y), Pos2::new(reg.min.x, reg.max.y)), Rect::from_min_max(Pos2::new(reg.max.x, reg.min.y), Pos2::new(img.max.x, reg.max.y)),
            ] { painter.rect_filled(r, 0.0, shade); }
            painter.rect_stroke(reg, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(0x30, 0x90, 0xe0)), egui::StrokeKind::Middle);
        }
        if let Some(Ok(imp)) = &t.result {
            let k = reg.width() / imp.width_mm as f32;
            let to_s = |x: i64, y: i64| Pos2::new(reg.min.x + x as f32 / 1000.0 * k, reg.max.y - y as f32 / 1000.0 * k);
            // faded while a newer trace is on its way: it no longer matches the settings
            let st = Stroke::new(1.4_f32, if t.working() { Color32::from_rgba_unmultiplied(0xe0, 0x30, 0x30, 90) } else { Color32::from_rgb(0xe0, 0x30, 0x30) });
            for l in &imp.loops {
                let mut pts: Vec<Pos2> = l.pts.chunks_exact(2).map(|c| to_s(c[0], c[1])).collect();
                if l.closed() { if let Some(f) = pts.first().copied() { pts.push(f); } }
                painter.add(egui::Shape::line(pts, st));
            }
        }
        // a trace that takes a moment: the preview is dimmed and says so (quick ones show nothing)
        if t.working() && t.started.is_some_and(|s| s.elapsed().as_secs_f32() > 0.3) {
            let dark = ui.visuals().dark_mode;
            painter.rect_filled(rect, 4.0, Color32::from_black_alpha(if dark { 125 } else { 70 }));
            let pill = Rect::from_center_size(rect.center(), Vec2::new(170.0, 44.0));
            painter.rect(pill, 12.0, ui.visuals().window_fill().gamma_multiply(0.95), ui.visuals().widgets.noninteractive.bg_stroke, egui::StrokeKind::Middle);
            egui::Spinner::new().size(18.0).paint_at(ui, Rect::from_center_size(Pos2::new(pill.left() + 32.0, pill.center().y), Vec2::splat(18.0)));
            painter.text(Pos2::new(pill.left() + 55.0, pill.center().y), egui::Align2::LEFT_CENTER, tr("Tracing\u{2026}"), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
        }
        ui.add_space(8.0);
        let mut changed = false;
        // the label columns are as wide in both grids, so the labels line up
        let col1 = [tr("Trace"), tr("Blur"), tr("Smoothing"), tr("Simplify"), tr("Threshold"), tr("Corners"), tr("Tolerance"), tr("Width"), tr("Edge trim")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        let col3 = crate::panels::tw(ui, tr("Ignore specks")).max(crate::panels::tw(ui, tr("Height")));
        egui::Grid::new("trace_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            crate::toolmgr::rlabel(ui, col1, tr("Trace"));
            ui.horizontal(|ui| {
                let (c, _) = crate::zoomcard::seg2(ui, [tr("Outlines"), tr("Centre line")], [tr("Closed outlines of the shapes, holes included: for Profile, Pocket, V-carve"), tr("One open line along the middle of each stroke: for engraving lines and writing")], (t.opts.mode == Mode::Centerline) as usize);
                if let Some(i) = c { let m = if i == 0 { Mode::Outline } else { Mode::Centerline }; if t.opts.mode != m { t.opts.mode = m; changed = true; } }
            });
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Blur"));
            // the slider takes the rest of the row, up to the number box
            ui.spacing_mut().slider_width = (ui.available_width() - 64.0).max(80.0);
            changed |= crate::theme::components::slider(ui, egui::Slider::new(&mut t.opts.blur_passes, 0..=6)).tip(tr("Extra blur passes before thresholding. Fine strokes may disappear")).changed();
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Threshold"));
            let mut th = t.opts.threshold as i32;
            if crate::theme::components::slider(ui, egui::Slider::new(&mut th, 1..=254)).tip(tr("Pixels darker than this become part of the shape")).changed() { t.opts.threshold = th as u8; changed = true; }
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Smoothing"));
            changed |= crate::theme::components::slider(ui, egui::Slider::new(&mut t.opts.smoothing, 0..=12)).tip(tr("Smooth the paths before fitting. Higher values round corners")).changed();
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Corners"));
            if crate::theme::components::slider(ui, egui::Slider::new(&mut t.opts.corner_deg, 0.0..=180.0).suffix("\u{b0}").fixed_decimals(0)).tip(tr("Bends of at least this angle stay sharp corners. Lower keeps more corners; 180\u{b0} rounds them all")).changed() { changed = true; }
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Tolerance"));
            if crate::theme::components::slider(ui, egui::Slider::new(&mut t.opts.tolerance_px, 0.1..=4.0).logarithmic(true).suffix(" px").fixed_decimals(2)).tip(tr("How far the result may stray from the edge in the picture, in its pixels. Higher gives simpler shapes with fewer points")).changed() { changed = true; }
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Simplify"));
            changed |= crate::theme::components::slider(ui, egui::Slider::new(&mut t.opts.simplify_px, 0.0..=4.0).suffix(" px").fixed_decimals(2)).tip(tr("Remove points after fitting. Maximum deviation in pixels, zero keeps all points")).changed();
            ui.end_row();
        });
        ui.add_space(8.0);
        // number fields in pairs: label, field, label, field
        egui::Grid::new("trace_grid2").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
            let (_, hmm) = t.bm.as_ref().map(|b| b.size_mm(&t.opts)).unwrap_or((0.0, 0.0));
            crate::toolmgr::rlabel(ui, col1, tr("Width"));
            if t.link.is_some() { ui.weak(crate::widgets::fmt_len(ui, t.opts.width_mm)).tip(tr("The shapes are placed on the backdrop at its scale")); }
            else { ui.horizontal(|ui| { changed |= crate::widgets::len(ui, [66.0, 24.0], &mut t.opts.width_mm, 1.0, 5000.0, 0.5, 2, "").changed(); ui.weak(crate::widgets::len_unit(ui)); }); }
            crate::toolmgr::rlabel(ui, col3, tr("Height"));
            ui.weak(crate::widgets::fmt_len(ui, hmm));
            ui.end_row();
            crate::toolmgr::rlabel(ui, col1, tr("Edge trim"));
            ui.horizontal(|ui| { changed |= crate::widgets::num(ui, [66.0, 24.0], &mut t.opts.trim_pct, 0.0, 45.0, 0.1, 1, "").tip(tr("Ignore this part of every edge, for a scanner border or a frame")).changed(); ui.weak("%"); });
            crate::toolmgr::rlabel(ui, col3, tr("Ignore specks"));
            ui.horizontal(|ui| { changed |= crate::widgets::num(ui, [66.0, 24.0], &mut t.opts.speck_mm2, 0.0, 10000.0, 0.1, 1, "").tip(tr("Shapes this small (or smaller) are left out")).changed(); ui.weak("mm\u{b2}"); });
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            changed |= crate::widgets::check(ui, &mut t.opts.crop, tr("Crop to content")).tip(tr("Cut the picture down to the area that has something in it")).changed();
            ui.add_space(8.0);
            changed |= crate::widgets::check(ui, &mut t.opts.invert, tr("Invert")).tip(tr("Trace the light areas instead of the dark ones")).changed();
            ui.add_space(8.0);
            changed |= crate::widgets::check(ui, &mut t.opts.smooth, tr("Smooth curves")).tip(tr("Off joins the corners with straight lines")).changed();
        });
        // Show the complexity of the actual paths alongside the shape count.
        ui.horizontal(|ui| {
            changed |= crate::widgets::check(ui, &mut t.opts.smart_cleanup, tr("Smart cleanup")).tip(tr("Fit circles and straighten long edges. Align nearly parallel edges and square up near-right angles within each path")).changed();
            ui.add_space(8.0);
            let count = match &t.result { Some(Ok(i)) => i.loops.len(), _ => 0 };
            let (txt, tip) = if t.opts.mode == Mode::Outline { (tr_n(count as u64, "{n} outline", "{n} outlines"), tr("Holes included")) } else { (tr_n(count as u64, "{n} line", "{n} lines"), tr("Centre lines found")) };
            ui.weak(txt).tip(tip);
            if let Some(Ok(i)) = &t.result {
                let points: usize = i.loops.iter().map(point_count).sum();
                ui.weak(format!("{}  {points}", tr("Points")));
            }
        });
        if changed {
            t.dirty = true;
            t.remember = Some(Opts { width_mm: 100.0, ..t.opts.clone() });
        }
        match &t.result {
            Some(Ok(i)) if !i.warnings.is_empty() => { ui.add_space(4.0); ui.colored_label(ui.visuals().warn_fg_color, i.warnings.join(" ")); }
            Some(Err(e)) => { ui.add_space(4.0); ui.colored_label(ui.visuals().error_fg_color, e.as_str()); }
            _ => {}
        }
        });
        let count = match &t.result { Some(Ok(i)) => i.loops.len(), _ => 0 };
        ui.add_space(8.0);
        let why = if t.working() { Some(tr("Still tracing the picture")) } else { (count == 0).then(|| tr("Nothing traced: change the settings above")) };
        let pressed = crate::csd::footer(ui, crate::theme::components::primary(ui, tr("Import")), why, tr("Cancel"));
        place = pressed.go;
        cancel |= pressed.leave;
    }));
    if place {
        let mut out = None;
        if let Some(Ok(imp)) = t.result.take() {
            let name = t.name.clone();
            let origin = if let (Some((bx, by, bw)), Some(bm)) = (t.link, t.bm.clone()) {
                // the lower-left corner of the traced area, on the backdrop
                let (x0, _, _, y1) = bm.region(&t.opts);
                let k = bw / bm.w as f64;
                Some([bx + x0 as f64 * k, by + (bm.h - y1) as f64 * k])
            } else {
                None
            };
            out = Some(Action::Place { imp, name, origin });
        }
        t.open = false;
        t.tex = None;
        t.bm = None;
        t.job = None;
        return out;
    }
    if cancel {
        t.open = false;
        t.tex = None;
        t.bm = None;
        t.job = None;
    }
    None
}

/// The nodes of a shape as Edit points shows them. The points of a true curve are only what it is drawn with.
fn point_count(l: &patiocnc_core::model::LoopData) -> usize {
    match l.native() {
        Some(n) => n.contour().node_count(),
        None => l.pts.len() / 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_traced_circle_counts_as_two_points() {
        let (w, h) = (120, 120);
        let dark = |i: usize| (i % w) as f64 - 60.0;
        let luma = (0..w * h).map(|i| {
            let d = dark(i).hypot((i / w) as f64 - 60.0) - 40.0;
            ((d + 0.5).clamp(0.0, 1.0) * 255.0) as u8
        });
        let pic = Bitmap {
            w,
            h,
            luma: luma.collect(),
        };
        let opts = Opts {
            smart_cleanup: true,
            ..Opts::default()
        };
        let made = pic.trace(&opts).expect("a disc");
        assert_eq!(made.loops.iter().map(point_count).sum::<usize>(), 2);
    }
}
