//! Under the stock: the grid, and the machine's work area anchored at the stock's lower-left corner.
use super::OverlayFrame;
use eframe::egui::{self, Color32, Pos2, Stroke};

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
    let mut gx = (x0 / step_mm).floor() * step_mm;
    while gx <= x1 {
        f.painter
            .line_segment([f.to_s([gx, y0]), f.to_s([gx, y1])], gs);
        gx += step_mm;
    }
    let mut gy = (y0 / step_mm).floor() * step_mm;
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
    let (a, b) = (f.to_s([0.0, 0.0]), f.to_s([m.x, m.y]));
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
