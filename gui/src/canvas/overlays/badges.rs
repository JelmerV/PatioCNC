//! The number of the operation on the shapes that belong to one, so the link does not rest on colour alone. Shapes of one
//! operation that lie close together (the letters of a text, a hole in its outline) share a single badge; huge drawings get
//! none.
use super::OverlayFrame;
use crate::theme::op_color;
use eframe::egui::{self, Color32, Rect, Vec2};
use patiocnc_core::shapes;

/// More shapes than this, and no badges are drawn.
pub(super) const MAX_SHAPES: usize = 600;

pub(super) fn paint(f: &OverlayFrame) {
    let (app, painter) = (f.app, f.painter);
    let d = app.doc.data();
    let th = app.ui.theme;
    let boxes: Vec<Option<(Vec<usize>, Rect)>> = d
        .loops
        .iter()
        .map(|l| {
            if d.shape_hidden(l) {
                return None;
            }
            let k: Vec<usize> = d
                .ops
                .iter()
                .enumerate()
                .filter(|(_, o)| d.op_cuts(o, l))
                .map(|(k, _)| k)
                .collect();
            if k.is_empty() {
                return None;
            }
            let b = shapes::bbox(l)?;
            Some((
                k,
                Rect::from_two_pos(f.to_s([b[0], b[1]]), f.to_s([b[2], b[3]])),
            ))
        })
        .collect();
    let mut root: Vec<usize> = (0..boxes.len()).collect();
    fn find(r: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    for i in 0..boxes.len() {
        let Some((ki, ri)) = &boxes[i] else { continue };
        for j in 0..i {
            let Some((kj, rj)) = &boxes[j] else { continue };
            // the letters of one text always share a badge; other shapes of an operation do when they lie close together compared with
            // their own size (so the grouping does not fall apart when the view is zoomed in)
            let same_group = d.loops[i].grp.is_some() && d.loops[i].grp == d.loops[j].grp;
            let reach =
                (0.4 * ri.width().max(ri.height()).min(rj.width().max(rj.height()))).max(10.0);
            if ki == kj && (same_group || ri.expand(reach).intersects(*rj)) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a] = b;
            }
        }
    }
    let mut clusters: std::collections::BTreeMap<usize, (Vec<usize>, Rect)> = Default::default();
    for i in 0..boxes.len() {
        let Some((k, r)) = &boxes[i] else { continue };
        let rt = find(&mut root, i);
        clusters
            .entry(rt)
            .and_modify(|(_, u)| *u = u.union(*r))
            .or_insert((k.clone(), *r));
    }
    for (k, r) in clusters.values() {
        // only specks too small to tell apart go without; the badge sits clear of the shape, so it does not hide a small one
        if !painter.clip_rect().intersects(*r) || (r.width() < 6.0 && r.height() < 6.0) {
            continue;
        }
        let col = op_color(k[0], th.dark);
        let lum = 0.299 * col.r() as f32 + 0.587 * col.g() as f32 + 0.114 * col.b() as f32;
        let ink = if lum > 150.0 {
            Color32::from_rgb(0x1e, 0x1e, 0x1e)
        } else {
            Color32::WHITE
        };
        let c = r.left_top() + Vec2::new(-12.0, -12.0);
        let label = k
            .iter()
            .map(|k| (k + 1).to_string())
            .collect::<Vec<_>>()
            .join(",");
        let text = painter.layout_no_wrap(label, egui::FontId::proportional(10.0), ink);
        let size = Vec2::new((text.size().x + 9.0).max(14.0), 14.0);
        let badge = Rect::from_center_size(c, size);
        painter.rect_filled(badge.expand(1.5), 8.5, th.view());
        painter.rect_filled(badge, 7.0, col);
        painter.galley(badge.center() - text.size() / 2.0, text, ink);
    }
}
