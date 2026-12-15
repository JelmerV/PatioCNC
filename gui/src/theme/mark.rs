//! The PatioCNC mark (the P with its Jade corner, `assets/brand/patiocnc-mark.svg`) drawn in the interface: the header bar,
//! About and the Setup welcome. The P is a white mask (`assets/icons/patiocnc-mark-mask-*.png`, from `export_rasters.py`)
//! tinted with a theme colour; the corner is a triangle drawn on top, so it stays sharp at any display scale.
use super::palette;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

const MASK_SMALL: &[u8] = include_bytes!("../../../assets/icons/patiocnc-mark-mask-64.png");
const MASK_LARGE: &[u8] = include_bytes!("../../../assets/icons/patiocnc-mark-mask-256.png");

/// The mark's drawing box (the SVG's view box): 401 wide, 478 high.
const ASPECT: f32 = 401.0 / 478.0;

/// The width of the mark when it is `height` high.
pub fn mark_width(height: f32) -> f32 {
    height * ASPECT
}

/// The colour of the P on a surface: Petrol on light surfaces, Canvas on dark ones and on the Petrol brand panel.
pub fn mark_ink(on_dark: bool) -> Color32 {
    if on_dark {
        palette::CANVAS
    } else {
        palette::PETROL
    }
}

/// Paints the mark `height` high with its top-left corner at `at`, the P in `ink` and the corner in Jade; returns its
/// rectangle. Without the mask (it cannot be decoded) the P is left out and only the corner shows.
pub fn paint_mark(
    ctx: &egui::Context,
    painter: &egui::Painter,
    at: Pos2,
    height: f32,
    ink: Color32,
) -> Rect {
    let rect = Rect::from_min_size(at, Vec2::new(mark_width(height), height));
    let physical = height * ctx.pixels_per_point();
    if let Some(tex) = mask(ctx, physical > 96.0) {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            ink,
        );
    }
    // the corner: the triangle (286, 0), (401, 0), (401, 115) of the drawing
    let k = height / 478.0;
    let p = |x: f32, y: f32| rect.min + Vec2::new(x * k, y * k);
    painter.add(egui::Shape::convex_polygon(
        vec![p(286.0, 0.0), p(401.0, 0.0), p(401.0, 115.0)],
        palette::JADE,
        egui::Stroke::NONE,
    ));
    rect
}

/// The mark as a widget `height` high, laid out like an image.
pub fn mark(ui: &mut egui::Ui, height: f32, ink: Color32) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(mark_width(height), height), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_mark(ui.ctx(), ui.painter(), rect.min, height, ink);
    }
    resp
}

/// The P's mask (the large one for big or high-density drawing), decoded once and kept in the context.
fn mask(ctx: &egui::Context, large: bool) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("patiocnc_mark_mask", large));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let bytes = if large { MASK_LARGE } else { MASK_SMALL };
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &buf[..info.buffer_size()],
    );
    let t = ctx.load_texture("patiocnc-mark", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both masks decode, are white, and have the mark's proportions, so the tint gives exactly the theme colour.
    #[test]
    fn the_masks_decode_white_in_the_marks_proportions() {
        for (bytes, h) in [(MASK_SMALL, 64usize), (MASK_LARGE, 256)] {
            let mut r = png::Decoder::new(bytes).read_info().expect("a PNG");
            let mut buf = vec![0; r.output_buffer_size()];
            let info = r.next_frame(&mut buf).expect("a frame");
            assert_eq!(info.color_type, png::ColorType::Rgba);
            assert_eq!(info.height as usize, h);
            assert_eq!(info.width as usize, (h as f32 * ASPECT).round() as usize);
            assert!(buf[..info.buffer_size()]
                .chunks(4)
                .all(|p| p[..3] == [255, 255, 255]));
        }
        let ctx = egui::Context::default();
        assert!(mask(&ctx, false).is_some() && mask(&ctx, true).is_some());
    }
}
