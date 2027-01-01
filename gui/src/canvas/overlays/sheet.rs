//! Under the shapes: the grid and the machine's work area, both from the corner of the active sheet, and the sheets.
use super::OverlayFrame;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use patiocnc_core::i18n::tr;

pub(super) fn grid(f: &OverlayFrame) {
    let (app, view, rect) = (f.app, &f.frame.view, f.frame.rect);
    let step_mm = if app.ui.disp_in {
        // inch mode: sixteenths-and-thirty-seconds first, then round inches
        [1.0 / 32.0, 1.0 / 8.0, 0.5, 1.0, 5.0, 20.0]
            .into_iter()
            .map(|s| s * 25.4)
            .find(|s| s * app.canvas.scale as f64 >= 14.0)
            .unwrap_or(25.4 * 100.0)
    } else {
        [1.0, 5.0, 10.0, 50.0, 100.0, 500.0]
            .into_iter()
            .find(|s| s * app.canvas.scale as f64 >= 14.0)
            .unwrap_or(1000.0)
    };
    let tl = view.s2w(rect.left_top());
    let br = view.s2w(rect.right_bottom());
    let (x0, x1, y0, y1) = (tl[0], br[0], br[1], tl[1]);
    let gs = Stroke::new(1.0_f32, app.ui.theme.grid());
    // the lines run through the corner of the active sheet, as the grid that is snapped to does
    let [cx, cy, ..] = f.frame.sheet;
    let mut gx = cx + ((x0 - cx) / step_mm).floor() * step_mm;
    while gx <= x1 {
        f.painter
            .line_segment([f.to_s([gx, y0]), f.to_s([gx, y1])], gs);
        gx += step_mm;
    }
    let mut gy = cy + ((y0 - cy) / step_mm).floor() * step_mm;
    while gy <= y1 {
        f.painter
            .line_segment([f.to_s([x0, gy]), f.to_s([x1, gy])], gs);
        gy += step_mm;
    }
}

pub(super) fn machine_area(f: &OverlayFrame) {
    let Some(m) = &f.app.doc.data().machine else {
        return;
    };
    let [cx, cy, ..] = f.frame.sheet;
    let (a, b) = (f.to_s([cx, cy]), f.to_s([cx + m.x, cy + m.y]));
    let col = if f.app.ui.theme.dark {
        Color32::from_rgb(240, 170, 80)
    } else {
        Color32::from_rgb(200, 110, 20)
    };
    let pts = [a, Pos2::new(b.x, a.y), b, Pos2::new(a.x, b.y), a];
    f.painter.extend(egui::Shape::dashed_line(
        &pts,
        Stroke::new(1.5_f32, col),
        8.0,
        5.0,
    ));
    f.painter.text(
        Pos2::new(b.x - 6.0, b.y + 4.0),
        egui::Align2::RIGHT_TOP,
        format!(
            "{}: {} × {}",
            m.name,
            crate::widgets::fmt_len(f.ui, m.x),
            crate::widgets::fmt_len(f.ui, m.y)
        ),
        egui::TextStyle::Small.resolve(f.ui.style()),
        col,
    );
}

/// Every sheet in the look of its material.
pub(super) fn sheets(f: &OverlayFrame) {
    for s in patiocnc_core::sheets::all(f.app.doc.data()) {
        let [x0, y0, x1, y1] = s.rect();
        let r = Rect::from_two_pos(f.to_s([x0, y0]), f.to_s([x1, y1]));
        if !f.frame.rect.intersects(r) {
            continue;
        }
        let m = f.app.ui.theme.material(&s.stock.mat);
        f.painter.rect_filled(r, 0.0, m.fill);
        f.painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.5_f32, m.stroke),
            egui::StrokeKind::Middle,
        );
    }
    // those the open tool would add
    let col = f.app.ui.theme.accent();
    for [x0, y0, x1, y1] in &f.app.canvas.ghost.sheets {
        let r = Rect::from_two_pos(f.to_s([*x0, *y0]), f.to_s([*x1, *y1]));
        if !f.frame.rect.intersects(r) {
            continue;
        }
        f.painter.rect_filled(r, 0.0, col.gamma_multiply(0.08));
        let corners = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        let line = Stroke::new(1.5_f32, col);
        (f.painter).extend(egui::Shape::dashed_line(&corners, line, 8.0, 5.0));
        let font = egui::TextStyle::Button.resolve(f.ui.style());
        let name = (f.painter).layout_no_wrap(tr("New sheet").into(), font, col);
        if name.size().x <= r.width() {
            let at = r.left_top() - egui::vec2(0.0, name.size().y + 4.0);
            f.painter.galley(at, name, col);
        }
    }
}

/// With several sheets: the outline of the active one, the sheets that what is dragged will be on, and the label above each.
pub(super) fn labels(f: &OverlayFrame) {
    let (app, th) = (f.app, f.app.ui.theme);
    let d = app.doc.data();
    let active = app.active_sheet();
    let over = app.drop_sheets();
    for s in patiocnc_core::sheets::all(d) {
        let [x0, y0, x1, y1] = s.rect();
        let r = Rect::from_two_pos(f.to_s([x0, y0]), f.to_s([x1, y1]));
        if over.contains(&s.id) {
            f.painter
                .rect_filled(r, 0.0, th.accent().gamma_multiply(0.14));
        }
        if s.id == active || over.contains(&s.id) {
            let line = Stroke::new(2.5_f32, th.accent());
            f.painter
                .rect_stroke(r, 0.0, line, egui::StrokeKind::Outside);
        }
    }
    let text = f.ui.visuals().text_color();
    for l in f.frame.labels.iter() {
        let ink = if l.id == active { th.accent() } else { text };
        f.painter.galley(l.rect.min, l.name.clone(), ink);
        if let Some((at, detail)) = &l.detail {
            let weak = f.ui.visuals().weak_text_color();
            f.painter.galley(*at, detail.clone(), weak);
        }
    }
}

/// What is not cut because it lies on none of several sheets: a dashed box round it, and what to do about it.
pub(super) fn waiting(f: &OverlayFrame) {
    let Some(w) = f.prep.waiting.as_deref().filter(|w| w.objects > 0) else {
        return;
    };
    let col = crate::msg::colour(crate::app::Level::Warning, f.app.ui.theme.dark);
    let mut boxes: Vec<Rect> = vec![];
    for b in &w.boxes {
        let mut r = Rect::from_two_pos(f.to_s([b[0], b[1]]), f.to_s([b[2], b[3]])).expand(8.0);
        // zoomed out, neighbours share a frame
        while let Some(i) = boxes.iter().position(|o| o.intersects(r)) {
            r = r.union(boxes.swap_remove(i));
        }
        boxes.push(r);
    }
    for r in boxes.iter().filter(|r| f.frame.rect.intersects(**r)) {
        let pts = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        let line = Stroke::new(1.5_f32, col);
        f.painter
            .extend(egui::Shape::dashed_line(&pts, line, 6.0, 4.0));
    }
    // the words stand once, beside the first box that is in view
    let Some(r) = boxes.iter().find(|r| f.frame.rect.contains_rect(**r)) else {
        return;
    };
    let style = f.ui.style();
    let room = f.frame.rect.right() - r.right() - 20.0;
    let beside = room >= 180.0;
    let layout = |text: String, font: egui::TextStyle| {
        let wide = if beside { room.min(380.0) } else { 380.0 };
        (f.painter).layout(text, font.resolve(style), Color32::PLACEHOLDER, wide)
    };
    let what = layout(w.text(), egui::TextStyle::Body);
    let how = layout(w.advice().into(), egui::TextStyle::Small);
    let h = what.size().y + how.size().y;
    let size = egui::vec2(what.size().x.max(how.size().x), h);
    let at = match beside {
        true => Pos2::new(r.right() + 10.0, r.center().y - h / 2.0),
        false => {
            let left = r.left().min(f.frame.rect.right() - size.x - 10.0);
            // under it: above it are the labels of the sheets in its row
            Pos2::new(left, r.bottom() + 8.0)
        }
    };
    let back = Rect::from_min_size(at, size).expand(4.0);
    let bg = f.ui.visuals().panel_fill.gamma_multiply(0.85);
    f.painter.rect_filled(back, crate::theme::radius::S, bg);
    f.painter.galley(at, what.clone(), col);
    let below = at + egui::vec2(0.0, what.size().y);
    f.painter.galley(below, how, f.ui.visuals().text_color());
}
