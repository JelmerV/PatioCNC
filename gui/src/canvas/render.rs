//! Pure render-only 2D canvas painting phase (takes immutable `&App`, enforcing no Document mutation).

use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use std::collections::BTreeSet;
use std::sync::Arc;

use crate::app::{App, CanvasState, Document, Drag, DrawKind, Mode, NodeDrag, Toolpaths, View};
use crate::theme::op_color;
use eframe::egui::{self, Color32, Pos2, Rect, Response, Stroke, Ui, Vec2};
use patiocnc_core::shapes;

use super::backdrop::bd_corner;
use super::draw::{paint_alignment, point_centre, DrawHud};
use super::handles::handle_screen;
use super::interact::{CanvasFrame, InteractOut};
use super::measure::paint_measure;
use super::nodes::node_at;
use super::rulers::{draw_axes, draw_rulers, RULER};
use super::tabs::{self, hovered_tab, nearest_outline, TAB_REACH_PX};
use super::trim::{trim_hover, TrimHover};

/// Precomputed read-only snapshots prepared before the render phase so [`paint`] needs only `&App`.
pub(super) struct RenderPrep {
    pub sel_info: Arc<crate::app::doc_memos::SelInfo>,
    pub part_ghosts: Option<Arc<Vec<patiocnc_core::model::LoopData>>>,
    pub stale_ops: Option<BTreeSet<usize>>,
    pub drawing_findings: Option<Arc<Vec<patiocnc_core::checks::Finding>>>,
}

/// Lazily synchronizes cached GPU textures for backdrop and relief before immutable rendering.
pub(super) fn sync_textures(ctx: &egui::Context, doc: &Document, canvas: &mut CanvasState) {
    let d = doc.data();
    if let Some(bd) = d.backdrop.as_ref().filter(|b| b.visible) {
        let key = std::sync::Arc::as_ptr(&bd.img) as *const u8 as usize ^ bd.img.len();
        if canvas.backdrop_tex.as_ref().is_none_or(|(k, _)| *k != key) {
            canvas.backdrop_tex = bd.rgba().map(|(w, h, px)| {
                (
                    key,
                    ctx.load_texture(
                        "backdrop",
                        egui::ColorImage::from_rgba_unmultiplied([w, h], &px),
                        egui::TextureOptions::LINEAR,
                    ),
                )
            });
        }
    }
    if let Some(rel) = &d.relief {
        let key = format!(
            "{}|{}|{}|{}|{}",
            rel.name,
            rel.nx,
            rel.ny,
            rel.hm.len(),
            rel.hm.get(..48).unwrap_or("")
        );
        if canvas.relief_tex.as_ref().is_none_or(|(k, _)| *k != key) {
            let h = rel.heights();
            let step = (rel.nx.max(rel.ny) as f32 / 256.0).ceil().max(1.0) as usize;
            let (w, hh) = (rel.nx / step, rel.ny / step);
            let mut px = vec![Color32::TRANSPARENT; w * hh];
            for y in 0..hh {
                for x in 0..w {
                    let mut m = 0f32;
                    for dy in 0..step {
                        for dx in 0..step {
                            m = m.max(h[(y * step + dy) * rel.nx + x * step + dx]);
                        }
                    }
                    let v = (55.0 + 185.0 * m) as u8;
                    px[(hh - 1 - y) * w + x] = Color32::from_rgba_unmultiplied(v, v, v, 215);
                }
            }
            let img = egui::ColorImage::new([w, hh], px);
            canvas.relief_tex = Some((
                key,
                ctx.load_texture("relief", img, egui::TextureOptions::LINEAR),
            ));
        }
    }
}

/// Paints the entire 2D canvas and returns the inner rect available for floating overlays (inset by rulers when shown).
pub(super) fn paint(
    ui: &mut Ui,
    painter: &egui::Painter,
    resp: &Response,
    app: &App,
    frame: &CanvasFrame,
    inter: &InteractOut,
    prep: &RenderPrep,
) -> Rect {
    let ctx = ui.ctx().clone();
    let policy = frame.policy;
    let rect = frame.rect;
    let sw = frame.sw;
    let sh = frame.sh;
    let zero = frame.zero;
    let view = frame.view;
    let hover_w = frame.hover_w;
    let pointer_w = frame.input.pointer;
    let keys = frame.input.keys;
    let tol = frame.tol;
    let hover_ops = &frame.hover_ops;
    let hover_op = frame.hover_op;

    let editing_tabs = inter.editing_tabs;
    let editing_nodes = inter.editing_nodes;
    let clamp_hot = inter.clamp_hot;
    let draw_eval = &inter.draw_eval;
    let hover_target = inter.hover_target;
    let typed_at = inter.typed_at;

    let th = app.ui.theme;
    let dark = th.dark;
    // taken before `d` is borrowed: the memo behind `sel_info` needs `&mut app`, and `d` outlives this block
    let sel_info = &prep.sel_info;
    let part_ghosts = &prep.part_ghosts;
    let d = app.doc.data();
    let to_s = |p: [f64; 2]| view.w2s(p);
    if app.canvas.snap.grid_on {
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
        let gs = Stroke::new(1.0_f32, th.grid());
        let mut gx = (x0 / step_mm).floor() * step_mm;
        while gx <= x1 {
            painter.line_segment([to_s([gx, y0]), to_s([gx, y1])], gs);
            gx += step_mm;
        }
        let mut gy = (y0 / step_mm).floor() * step_mm;
        while gy <= y1 {
            painter.line_segment([to_s([x0, gy]), to_s([x1, gy])], gs);
            gy += step_mm;
        }
    }
    // machine work area, anchored at the stock's lower-left corner
    if app.canvas.overlays.machine_area {
        if let Some(m) = &d.machine {
            let (a, b) = (to_s([0.0, 0.0]), to_s([m.x, m.y]));
            let col = if dark {
                Color32::from_rgb(240, 170, 80)
            } else {
                Color32::from_rgb(200, 110, 20)
            };
            let pts = [a, Pos2::new(b.x, a.y), b, Pos2::new(a.x, b.y), a];
            painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5_f32, col),
                8.0,
                5.0,
            ));
            painter.text(
                Pos2::new(b.x - 6.0, b.y + 4.0),
                egui::Align2::RIGHT_TOP,
                format!(
                    "{}: {} × {}",
                    m.name,
                    crate::widgets::fmt_len(ui, m.x),
                    crate::widgets::fmt_len(ui, m.y)
                ),
                egui::TextStyle::Small.resolve(ui.style()),
                col,
            );
        }
    }
    let sr = Rect::from_two_pos(to_s([0.0, 0.0]), to_s([sw, sh]));
    let mat = th.material(&d.stock.mat);
    painter.rect_filled(sr, 0.0, mat.fill);
    painter.rect_stroke(
        sr,
        0.0,
        Stroke::new(1.5_f32, mat.stroke),
        egui::StrokeKind::Middle,
    );
    // the Part editor: the rest of the drawing, the other instances of the Part among it, dimmed under the Part being edited
    if let Some(g) = &part_ghosts {
        painter.rect_filled(sr, 0.0, th.view().gamma_multiply(0.35));
        let col = th.shape_idle().gamma_multiply(0.4);
        for l in g.iter() {
            let mut pts: Vec<Pos2> = l
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if l.closed() {
                if let Some(f) = pts.first().copied() {
                    pts.push(f);
                }
            }
            if pts.len() > 1 {
                painter.add(egui::Shape::line(pts, Stroke::new(1.2_f32, col)));
            } else if let Some(p) = pts.first() {
                painter.circle_stroke(*p, 3.0, Stroke::new(1.2_f32, col));
            }
        }
    }
    // the backdrop: a picture to draw over, on the stock and under everything else
    if let Some(bd) = d.backdrop.as_ref().filter(|b| b.visible) {
        // backdrop texture is synchronized before render::paint
        if let Some((_, tex)) = &app.canvas.backdrop_tex {
            let r = Rect::from_two_pos(to_s([bd.x, bd.y]), to_s([bd.x + bd.w, bd.y + bd.h()]));
            painter.image(
                tex.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_white_alpha((bd.opacity.clamp(0.05, 1.0) * 255.0) as u8),
            );
            // an unlocked backdrop shows its frame and corner handles (drag the picture to move it, a corner to resize it)
            if !bd.locked && app.canvas.mode == Mode::Select {
                let c = Color32::from_rgb(90, 170, 255);
                painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, c), egui::StrokeKind::Middle);
                for k in 0..4 {
                    painter.rect(
                        Rect::from_center_size(bd_corner(&view, bd, k), Vec2::splat(9.0)),
                        1.0,
                        c,
                        Stroke::new(1.0_f32, Color32::WHITE),
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
    }
    // separate pieces of stock (inlay plugs), beside the main one
    for (k, o) in d.ops.iter().enumerate() {
        let Some(pc) =
            o.p.piece
                .as_ref()
                .filter(|_| o.p.kind == patiocnc_core::opkind::OpKind::Plug)
                .map(|p| p.effective(&d.stock))
        else {
            continue;
        };
        let pm = th.material(&pc.mat);
        let r = Rect::from_two_pos(to_s([pc.x, pc.y]), to_s([pc.x + pc.w, pc.y + pc.h]));
        painter.rect_filled(r, 0.0, pm.fill);
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.5_f32, pm.stroke),
            egui::StrokeKind::Middle,
        );
        painter.text(
            r.left_top() + egui::vec2(0.0, -3.0),
            egui::Align2::LEFT_BOTTOM,
            format!(
                "Plug piece, operation {}: {} × {} × {}{}",
                k + 1,
                crate::widgets::fmt_len(ui, pc.w),
                crate::widgets::fmt_len(ui, pc.h),
                crate::widgets::fmt_len(ui, pc.t),
                if pc.same {
                    ", takes the place of the main stock"
                } else {
                    ""
                }
            ),
            egui::TextStyle::Small.resolve(ui.style()),
            th.shape_idle(),
        );
    }
    // clamps: keep-out rectangles on the table
    for (i, c) in d
        .clamps
        .iter()
        .enumerate()
        .filter(|_| app.canvas.overlays.clamps)
    {
        let r = Rect::from_two_pos(to_s([c.x, c.y]), to_s([c.x + c.w, c.y + c.h]));
        // a clamp the toolpath runs into (from the background checks; the last result stays up while a new one is worked out)
        let hit_by: Vec<usize> = app
            .tp
            .state
            .clamp_hits
            .iter()
            .find(|h| h.0 == i)
            .map(|h| h.1.clone())
            .unwrap_or_default();
        let hit = !hit_by.is_empty();
        painter.rect_filled(
            r,
            2.0,
            Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, if hit { 130 } else { 55 }),
        );
        painter.rect_stroke(
            r,
            2.0,
            Stroke::new(
                if clamp_hot == Some(i) || hit {
                    3.0_f32
                } else {
                    1.5_f32
                },
                Color32::from_rgb(0xe0, 0x1b, 0x24),
            ),
            egui::StrokeKind::Middle,
        );
        if hit {
            let ops: Vec<String> = hit_by.iter().map(|o| (o + 1).to_string()).collect();
            let tip = format!("Operation {} runs into this clamp", ops.join(", "));
            // the same warning sign as in the 3D preview, standing in the clamp's top right corner
            let c0 = r.right_top() + egui::vec2(-11.0, 23.0);
            crate::checkui::marker_sized(painter, c0, false, "", 0.85);
            if hover_w.is_some()
                && resp.hovered()
                && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                    (p.x - c0.x).abs() < 11.0 && p.y > c0.y - 21.0 && p.y < c0.y + 3.0
                })
                && !crate::widgets::any_popup_open(ui.ctx())
            {
                crate::widgets::show_tooltip_text(
                    ui.ctx(),
                    ui.layer_id(),
                    egui::Id::unique(("clamp_hit", i)),
                    &tip,
                );
            }
        }
        painter.line_segment(
            [r.left_top(), r.right_bottom()],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, 120),
            ),
        );
        painter.line_segment(
            [r.right_top(), r.left_bottom()],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, 120),
            ),
        );
        painter.text(
            r.center_top() + egui::vec2(0.0, -3.0),
            egui::Align2::CENTER_BOTTOM,
            format!("Clamp {}", i + 1),
            egui::TextStyle::Small.resolve(ui.style()),
            Color32::from_rgb(0xe0, 0x1b, 0x24),
        );
    }
    // the imported 3D model, as a shaded height map on the stock
    if let Some(rel) = &d.relief {
        // relief texture is synchronized before render::paint
        let (mw, mh) = rel.size();
        let r = Rect::from_two_pos(to_s([rel.x, rel.y]), to_s([rel.x + mw, rel.y + mh]));
        if let Some((_, tex)) = &app.canvas.relief_tex {
            painter.image(
                tex.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0_f32, mat.stroke),
            egui::StrokeKind::Middle,
        );
    }
    let (zx, zy) = d.stock.work_zero_xy();
    let z = to_s([zx, zy]);
    painter.line_segment(
        [z - Vec2::new(8.0, 0.0), z + Vec2::new(8.0, 0.0)],
        Stroke::new(2.0_f32, Color32::RED),
    );
    painter.line_segment(
        [z - Vec2::new(0.0, 8.0), z + Vec2::new(0.0, 8.0)],
        Stroke::new(2.0_f32, Color32::GREEN),
    );

    let act_idx = d.ops.iter().position(|o| Some(o.id) == d.act);
    // the rows of the object list the pointer is over
    let hovered: std::collections::BTreeSet<usize> =
        crate::hoverlink::hovered_loops(&ctx).into_iter().collect();
    let listed: Vec<ObjectId> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(i, _)| hovered.contains(i))
        .map(|(_, l)| l.id)
        .collect();
    draw_shapes_mesh(
        painter,
        &view,
        app,
        d,
        &th,
        dark,
        hover_op,
        hover_ops,
        &listed,
        editing_nodes,
    );
    // the History window's preview: where the shapes an undo touches would go back to, dashed
    for l in crate::hoverlink::hovered_ghosts(&ctx) {
        let mut pts: Vec<Pos2> = l
            .pts
            .chunks_exact(2)
            .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
            .collect();
        if l.closed() {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        if pts.len() > 1 {
            painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5_f32, th.accent().gamma_multiply(0.8)),
                6.0,
                4.0,
            ));
        } else if let Some(p) = pts.first() {
            painter.circle_stroke(
                *p,
                5.0,
                Stroke::new(1.5_f32, th.accent().gamma_multiply(0.8)),
            );
        }
    }
    // a hidden object the pointer is over in the object list is suggested, dashed, so it can still be found
    if !listed.is_empty() {
        let listed_set: std::collections::HashSet<ObjectId> = listed.iter().copied().collect();
        for l in d
            .loops
            .iter()
            .filter(|l| listed_set.contains(&l.id) && d.shape_hidden(l))
        {
            let mut pts: Vec<Pos2> = l
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if l.closed() {
                if let Some(f) = pts.first().copied() {
                    pts.push(f);
                }
            }
            if pts.len() > 1 {
                painter.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.5_f32, th.accent()),
                    5.0,
                    4.0,
                ));
            }
        }
    }
    // the number of the operation on the shapes that belong to one, so the link does not rest on colour alone. Shapes of one operation
    // that lie close together (the letters of a text, a hole in its outline) share a single badge; huge drawings get none
    if app.canvas.overlays.badges && d.loops.len() <= 600 {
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
                    Rect::from_two_pos(to_s([b[0], b[1]]), to_s([b[2], b[3]])),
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
        let mut clusters: std::collections::BTreeMap<usize, (Vec<usize>, Rect)> =
            Default::default();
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
            let col = op_color(k[0], dark);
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
    // live ("virtual") array copies and the shapes of placed Part instances (`expand::for_display`): drawn dashed and muted,
    // following every change to their originals; an instance that is not cut is fainter still
    if !d.arrays.is_empty() || !d.instances.is_empty() {
        let previewing = app.tools.array.open && app.canvas.ghost.owner == "array";
        let shown = patiocnc_core::expand::for_display(d);
        for expanded in &shown.shapes {
            let shape = &expanded.geometry;
            let r = &expanded.source;
            if previewing && r.cell.is_some_and(|c| app.tools.array.editing == Some(c.0)) {
                continue;
            }
            let preferred = app.canvas.solo_op.or(d.act);
            let opi = d
                .ops
                .iter()
                .position(|o| Some(o.id) == preferred && d.op_cuts(o, shape))
                .or_else(|| d.ops.iter().position(|o| d.op_cuts(o, shape)));
            let layer_col = if opi.is_none() {
                d.layers
                    .iter()
                    .find(|x| x.id == d.layer_of(shape))
                    .and_then(|x| x.rgb())
                    .map(|c| Color32::from_rgb(c[0], c[1], c[2]))
            } else {
                None
            };
            let base = if app.doc.selection().contains(&r.shape)
                || r.instance.is_some_and(|i| app.doc.selection().contains(&i))
            {
                th.shape_selected()
            } else {
                opi.map(|k| op_color(k, dark))
                    .or(layer_col)
                    .unwrap_or(th.shape_idle())
            };
            let solo_fade = if app
                .canvas
                .solo_op
                .is_some_and(|id| !d.ops.iter().any(|o| o.id == id && d.op_cuts(o, shape)))
            {
                0.12
            } else {
                1.0
            };
            // in Operations a placed Part's shapes are features to pick: drawn like shapes, lit by the operation under the pointer
            let feature = policy.features && r.instance.is_some() && r.cell.is_none();
            let hot_op = hover_op
                .and_then(|id| d.ops.iter().position(|o| o.id == id && d.op_cuts(o, shape)))
                .or_else(|| {
                    d.ops
                        .iter()
                        .position(|o| hover_ops.contains(&o.id) && d.op_cuts(o, shape))
                });
            let base = hot_op.map_or(base, |k| op_color(k, dark));
            let strength = if hot_op.is_some() || feature {
                1.0
            } else {
                0.55
            };
            let col =
                base.gamma_multiply(strength * solo_fade * if r.skipped { 0.45 } else { 1.0 });
            if shapes::is_point(shape) {
                if let Some(b) = shapes::bbox(shape) {
                    let s = to_s([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                    let st = Stroke::new(1.4_f32, col);
                    painter.circle_stroke(s, 4.0, st);
                    painter.line_segment([s - Vec2::new(7.0, 0.0), s + Vec2::new(7.0, 0.0)], st);
                    painter.line_segment([s - Vec2::new(0.0, 7.0), s + Vec2::new(0.0, 7.0)], st);
                }
                continue;
            }
            let mut pts: Vec<Pos2> = shape
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if shape.closed() {
                if let Some(f) = pts.first().copied() {
                    pts.push(f);
                }
            }
            if pts.len() < 2 {
                continue;
            }
            if feature && !r.skipped {
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(if hot_op.is_some() { 2.4_f32 } else { 1.6_f32 }, col),
                ));
            } else {
                painter.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.4_f32, col),
                    5.0,
                    3.5,
                ));
            }
        }
    }
    if let Some(([x0, y0, x1, y1], copies)) = crate::tile_fill::tile_scene(&app.tools.tile_fill, d)
    {
        let cell = Rect::from_two_pos(to_s([x0, y0]), to_s([x1, y1]));
        let inside = painter.with_clip_rect(cell.intersect(painter.clip_rect()));
        for outline in &copies {
            let mut points: Vec<_> = shapes::iter_points(outline).map(to_s).collect();
            if let Some(first) = points.first().copied() {
                points.push(first);
                painter.add(egui::Shape::line(
                    points.clone(),
                    Stroke::new(1.0_f32, th.accent().gamma_multiply(0.35)),
                ));
                inside.add(egui::Shape::line(points, Stroke::new(1.6_f32, th.accent())));
            }
        }
        painter.rect_stroke(
            cell,
            0.0,
            Stroke::new(1.0_f32, th.accent()),
            egui::StrokeKind::Middle,
        );
    }
    // the preview of the tool whose dialog is open: what it would add or change
    for l in &app.canvas.ghost.loops {
        if shapes::is_point(l) {
            continue;
        }
        let mut pts: Vec<Pos2> = l
            .pts
            .chunks_exact(2)
            .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
            .collect();
        if l.closed() {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, th.accent())));
    }
    // a dashed box round each selected group, so it is plain which shapes belong together (when the group is the whole selection, the selection box says it)
    if editing_nodes.is_none() && !app.doc.selection().is_empty() && !app.group_is_whole_selection()
    {
        let mut ids: Vec<i64> = d
            .loops
            .iter()
            .filter(|l| app.doc.selection().contains(&l.id))
            .filter_map(|l| l.ug)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for g in ids {
            if let Some(b) = shapes::bbox_many(d.loops.iter().filter(|l| l.ug == Some(g))) {
                let r = Rect::from_two_pos(to_s([b[0], b[1]]), to_s([b[2], b[3]])).expand(2.0);
                let pts = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                painter.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.0_f32, th.shape_selected().gamma_multiply(0.7)),
                    5.0,
                    4.0,
                ));
            }
        }
    }
    if let Some(b) = sel_info.bbox.filter(|_| editing_nodes.is_none()) {
        let r = Rect::from_two_pos(to_s([b[0], b[1]]), to_s([b[2], b[3]])).expand(4.0);
        // a selected shape on a hidden layer is not drawn: its outline is only suggested, dashed, and the box says the same
        if sel_info.hidden.is_empty() {
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0_f32, th.shape_selected().gamma_multiply(0.3)),
                egui::StrokeKind::Middle,
            );
        } else {
            let faint = Stroke::new(1.0_f32, th.shape_selected().gamma_multiply(0.6));
            let corners = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(&corners, faint, 4.0, 4.0));
            let hidden_set: std::collections::HashSet<ObjectId> =
                sel_info.hidden.iter().copied().collect();
            for l in d.loops.iter().filter(|l| hidden_set.contains(&l.id)) {
                let mut pts: Vec<Pos2> = l
                    .pts
                    .chunks_exact(2)
                    .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                    .collect();
                if l.closed() {
                    if let Some(f) = pts.first().copied() {
                        pts.push(f);
                    }
                }
                if pts.len() > 1 {
                    painter.extend(egui::Shape::dashed_line(&pts, faint, 4.0, 4.0));
                }
            }
        }
        if app.canvas.mode == Mode::Select
            && sel_info.handles_apply
            && policy.move_shapes
            && app.canvas.rotate_mode
        {
            // rotate handles: a round handle with a turning arrow on each corner, and the centre of rotation
            let acc = Stroke::new(1.5_f32, th.accent());
            for h in [0usize, 2, 4, 6] {
                let c = handle_screen(&view, b, h);
                painter.circle_filled(c, 6.5, th.view());
                painter.circle_stroke(c, 6.5, acc);
                // an arc of about 270 degrees with an arrow head
                let pts: Vec<Pos2> = (0..=14)
                    .map(|k| {
                        let t = 0.6 + k as f32 * 0.32;
                        c + Vec2::new(t.cos(), -t.sin()) * 3.2
                    })
                    .collect();
                painter.add(egui::Shape::line(pts.clone(), acc));
                if let (Some(&e), Some(&p)) = (pts.last(), pts.get(pts.len() - 2)) {
                    let dir = (e - p).normalized();
                    let n = Vec2::new(-dir.y, dir.x);
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            e + dir * 2.6,
                            e - dir * 0.6 + n * 2.2,
                            e - dir * 0.6 - n * 2.2,
                        ],
                        th.accent(),
                        Stroke::NONE,
                    ));
                }
            }
            let pv = view.w2s(
                app.canvas
                    .rot_pivot
                    .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
            );
            painter.circle_filled(pv, 5.0, th.view());
            painter.circle_stroke(pv, 5.0, acc);
            painter.line_segment([pv - Vec2::new(8.0, 0.0), pv + Vec2::new(8.0, 0.0)], acc);
            painter.line_segment([pv - Vec2::new(0.0, 8.0), pv + Vec2::new(0.0, 8.0)], acc);
        } else if app.canvas.mode == Mode::Select && sel_info.handles_apply && policy.move_shapes {
            for h in 0..8 {
                let hr = Rect::from_center_size(handle_screen(&view, b, h), Vec2::splat(9.0));
                painter.rect_filled(hr, 2.0, th.view());
                painter.rect_stroke(
                    hr,
                    2.0,
                    Stroke::new(1.5_f32, th.accent()),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }

    // points of the shape being edited
    if let Some(node_shape) = editing_nodes.and_then(|id| d.loops.iter().find(|l| l.id == id)) {
        let pts = shapes::points(node_shape);
        let hov = hover_w.and_then(|w| node_at(app, &pts, w));
        if let NodeDrag::Box { start } = &app.canvas.node_drag {
            if let Some(cur) = pointer_w {
                let r = Rect::from_two_pos(to_s(*start), to_s(cur));
                painter.rect_filled(r, 0.0, th.accent().gamma_multiply(0.12));
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0_f32, th.accent()),
                    egui::StrokeKind::Middle,
                );
            }
        }
        // where a click would add a point
        if hov.is_none() && matches!(app.canvas.node_drag, NodeDrag::None) {
            if let Some(w) = hover_w {
                let mut probe = node_shape.clone();
                if let Some(i) = shapes::insert_point(&mut probe, w, tol) {
                    let q = shapes::points(&probe)[i];
                    painter.circle(
                        to_s(q),
                        4.5,
                        th.accent().gamma_multiply(0.35),
                        Stroke::new(1.0_f32, th.accent()),
                    );
                }
            }
        }
        // very dense shapes (a flattened circle): small dots instead of handles that would merge into a blob
        let per: f32 = pts
            .windows(2)
            .map(|w| to_s(w[0]).distance(to_s(w[1])))
            .sum();
        let dense = per / (pts.len().max(1) as f32) < 8.0;
        for (k, p) in pts.iter().enumerate() {
            let s = to_s(*p);
            let (sel, hot) = (app.canvas.node_sel.contains(&k), hov == Some(k));
            if dense && !sel && !hot {
                painter.circle_filled(s, 1.6, th.accent());
                continue;
            }
            let r = Rect::from_center_size(s, Vec2::splat(if hot { 9.0 } else { 7.0 }));
            painter.rect_filled(r, 1.5, if sel { th.accent() } else { Color32::WHITE });
            painter.rect_stroke(
                r,
                1.5,
                Stroke::new(1.5_f32, th.accent()),
                egui::StrokeKind::Middle,
            );
        }
    }

    // holding tabs (automatic and manual)
    {
        let hov_tab = editing_tabs.and_then(|id| hover_w.and_then(|w| hovered_tab(app, id, w)));
        for (k, o) in d.ops.iter().enumerate() {
            if !o.p.tabs
                || !matches!(
                    o.p.kind,
                    patiocnc_core::opkind::OpKind::Outside
                        | patiocnc_core::opkind::OpKind::Inside
                        | patiocnc_core::opkind::OpKind::Online
                )
            {
                continue;
            }
            // manual tabs follow their shapes; automatic ones sit where the generated toolpath really leaves them (an estimate while it is
            // being regenerated); the copies of live arrays have theirs too, each on its own copy
            let marks: Option<Vec<[f64; 2]>> = app
                .tp
                .state
                .output
                .as_ref()
                .filter(|_| !app.gen_stale())
                .map(|out| {
                    out.tab_marks
                        .iter()
                        .filter(|m| m.op == k)
                        .map(|m| m.mid)
                        .collect()
                });
            let items = patiocnc_core::arrays::tab_spots(d, k, marks.as_deref());
            let editing = editing_tabs == Some(o.id);
            let col = op_color(k, dark);
            let half = o.p.tab_w.unwrap_or(5.0) / 2.0;
            // the operation's own tabs, then (manual tabs only) those its Parts hold, on every instance
            let mut marks: Vec<(crate::app::TabRef, Option<TabSpot>)> = items
                .into_iter()
                .enumerate()
                .map(|(i, it)| (crate::app::TabRef::Own(i), it))
                .collect();
            if o.p.tab_pts.is_some() {
                marks.extend(
                    tabs::part_tab_marks(d, o.id)
                        .into_iter()
                        .map(|(r, q, t)| (r, Some((q, t)))),
                );
            }
            for (tref, item) in marks.iter() {
                let Some((t, tang)) = item else { continue };
                let (a, b) = (
                    to_s([t[0] - tang[0] * half, t[1] - tang[1] * half]),
                    to_s([t[0] + tang[0] * half, t[1] + tang[1] * half]),
                );
                let hot = editing && hov_tab == Some(*tref);
                painter.line_segment(
                    [a, b],
                    Stroke::new(
                        if editing { 10.0_f32 } else { 9.0 },
                        Color32::WHITE.gamma_multiply(0.95),
                    ),
                );
                painter.line_segment(
                    [a, b],
                    Stroke::new(
                        if editing { 6.0_f32 } else { 5.5 },
                        if hot { th.accent() } else { col },
                    ),
                );
                if editing {
                    painter.circle(
                        to_s(*t),
                        4.0,
                        Color32::WHITE,
                        Stroke::new(1.5_f32, if hot { th.accent() } else { col }),
                    );
                }
            }
        }
        if let (Some(id), Some(w)) = (editing_tabs, hover_w) {
            if hov_tab.is_none() && app.canvas.tab_drag.is_none() {
                if let Some((_, q, dist, tang)) = nearest_outline(app, id, w) {
                    if dist * app.canvas.scale as f64 <= TAB_REACH_PX {
                        let half = d
                            .ops
                            .iter()
                            .find(|o| o.id == id)
                            .and_then(|o| o.p.tab_w)
                            .unwrap_or(5.0)
                            / 2.0;
                        let (a, b) = (
                            to_s([q[0] - tang[0] * half, q[1] - tang[1] * half]),
                            to_s([q[0] + tang[0] * half, q[1] + tang[1] * half]),
                        );
                        painter.line_segment(
                            [a, b],
                            Stroke::new(6.0_f32, th.accent().gamma_multiply(0.45)),
                        );
                    }
                }
            }
        }
    }

    if app.canvas.overlays.toolpath {
        // the toolpath on hand stays drawn while a new one is worked out, so it does not blink off with every change; the operations the
        // changes since have made out of date are drawn grey and thin, so they are never taken for the result (the others are still exact)
        let stale = prep.stale_ops.as_ref();
        let opacity = app.ui.prefs.toolpath_opacity.unwrap_or(0.4).clamp(0.1, 1.0);
        let fade = opacity;
        // the operations of the toolpath by id, as they were when it was made (the list may have changed since)
        let made_ops = app
            .tp
            .state
            .out_from
            .as_ref()
            .map_or(&app.doc.data().ops, |d| &d.ops);
        if let Some(o) = &app.tp.state.output {
            // a pen draws a line as wide as the pen, in its ink colour when it has one: so the 2D view shows what the paper will get
            let pens: Vec<Option<(f64, Option<Color32>)>> = app
                .doc
                .data()
                .ops
                .iter()
                .map(|op| {
                    if op.p.kind != patiocnc_core::opkind::OpKind::Draw {
                        return None;
                    }
                    app.doc
                        .data()
                        .tools
                        .iter()
                        .find(|t| t.id == op.p.tool)
                        .map(|t| {
                            (
                                t.dia,
                                t.ink_rgb().map(|c| Color32::from_rgb(c[0], c[1], c[2])),
                            )
                        })
                })
                .collect();
            let n_ops = made_ops
                .len()
                .max(pens.len())
                .max(o.moves.iter().map(|m| m.op + 1).max().unwrap_or(0));
            let stale_stroke =
                Stroke::new(1.0_f32, th.rapid().gamma_multiply(0.45 * opacity.max(0.6)));
            let mut op_styles: Vec<OpStyle> = Vec::with_capacity(n_ops);
            for op in 0..n_ops {
                if stale.is_some_and(|s| s.contains(&op)) {
                    op_styles.push((stale_stroke, stale_stroke, None));
                    continue;
                }
                let op_fade = if app
                    .canvas
                    .solo_op
                    .is_some_and(|id| made_ops.get(op).is_none_or(|o| o.id != id))
                {
                    0.12
                } else {
                    1.0
                };
                let hot = made_ops.get(op).is_some_and(|o| hover_ops.contains(&o.id));
                let f = if hot { 1.0 } else { fade * op_fade };
                let rapid = Stroke::new(
                    if hot { 2.4_f32 } else { 1.0_f32 },
                    th.rapid().gamma_multiply(f),
                );
                if let Some((dia, ink)) = pens.get(op).copied().flatten() {
                    // opaque, so the joints of a long line do not show as darker beads; rounded ends make the corners meet
                    let c = ink.unwrap_or_else(|| op_color(op, dark)).gamma_multiply(f);
                    let w = (dia as f32 * app.canvas.scale).max(1.0);
                    let cap = (w > 2.5).then_some((w / 2.0, c));
                    op_styles.push((Stroke::new(w, c), rapid, cap));
                } else {
                    let cut = Stroke::new(
                        if hot { 2.4_f32 } else { 1.0_f32 },
                        op_color(op, dark).gamma_multiply(0.85 * f),
                    );
                    op_styles.push((cut, rapid, None));
                }
            }
            draw_toolpath_runs(
                painter,
                &view,
                app.tp.state.out_ver,
                0,
                &o.moves,
                [0.0, 0.0],
                app.canvas.overlays.rapids,
                &op_styles,
            );
        }
        // the toolpath of each separate piece, in the piece's own frame: drawn where the piece sits in the drawing
        for (pi, pp) in app.tp.state.pieces.iter().enumerate() {
            let Some(pc) = app
                .doc
                .data()
                .ops
                .get(pp.job.op_index)
                .and_then(|o| o.p.piece.as_ref())
            else {
                continue;
            };
            let f = fade
                * if app.canvas.solo_op.is_some_and(|id| {
                    app.doc
                        .data()
                        .ops
                        .get(pp.job.op_index)
                        .is_none_or(|o| o.id != id)
                }) {
                    0.12
                } else {
                    1.0
                };
            let n_ops = pp.output.moves.iter().map(|m| m.op + 1).max().unwrap_or(0);
            let rapid = Stroke::new(1.0_f32, th.rapid().gamma_multiply(f));
            let op_styles: Vec<OpStyle> = (0..n_ops)
                .map(|op| {
                    (
                        Stroke::new(1.0_f32, op_color(op, dark).gamma_multiply(0.85 * f)),
                        rapid,
                        None,
                    )
                })
                .collect();
            draw_toolpath_runs(
                painter,
                &view,
                app.tp.state.out_ver,
                pi + 1,
                &pp.output.moves,
                [pc.x, pc.y],
                app.canvas.overlays.rapids,
                &op_styles,
            );
        }
    }

    if app.canvas.overlays.toolpath {
        crate::cutcues::draw(painter, &view, app);
    }
    if app.canvas.overlays.toolpath {
        updating_badge(painter, &app.tp, prep.stale_ops.as_ref(), rect, th.accent());
    }
    // Design's drawing warnings, marked where they are (a sign at the first shape concerned)
    if app.ui.step == crate::app::Step::Design {
        let found: &[patiocnc_core::checks::Finding] =
            prep.drawing_findings.as_deref().map_or(&[], Vec::as_slice);
        let mut placed: Vec<Pos2> = Vec::new();
        for f in found.iter().filter(|f| {
            !matches!(
                f.kind,
                patiocnc_core::checks::Kind::EmptyOperation
                    | patiocnc_core::checks::Kind::StockExceedsMachine
                    | patiocnc_core::checks::Kind::AllSkipped
            )
        }) {
            let level = if f.kind == patiocnc_core::checks::Kind::NoOperation {
                crate::app::Level::Info
            } else {
                crate::app::Level::Warning
            };
            // two findings about the same shape stand side by side
            let mut c = view.w2s([f.at[0], f.at[1]]) + Vec2::new(0.0, -14.0);
            while placed.iter().any(|p| p.distance(c) < 16.0) {
                c.x += 18.0;
            }
            placed.push(c);
            if rect.contains(c) {
                crate::msg::paint_sign(painter, c, level, crate::msg::colour(level, dark));
            }
        }
    }
    // the start marker goes over the handles and the cutting cues: it is what the pointer grabs first there
    crate::startpt::draw(painter, &view, app, th.accent(), resp.hover_pos());

    // previews
    let prev_col = act_idx.map(|k| op_color(k, dark)).unwrap_or(th.accent());
    let mut hud: Option<String> = None;
    if let Drag::Rotate { total, .. } = &app.canvas.drag {
        hud = Some(format!("{:.1}°", total));
    }
    if let Some(e) = &draw_eval {
        let (a, b) = (e.a, e.b);
        let faint = Stroke::new(1.0_f32, prev_col.gamma_multiply(0.4));
        let outline = |l: &patiocnc_core::model::LoopData| {
            let mut pts: Vec<Pos2> = l
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
            egui::Shape::line(pts, Stroke::new(2.0_f32, prev_col))
        };
        match e.kind {
            DrawKind::PointGrid | DrawKind::BoltCircle => {
                for c in e.loops.iter().filter_map(point_centre) {
                    let s = to_s(c);
                    let st = Stroke::new(2.0_f32, prev_col);
                    painter.circle_stroke(s, 4.0, st);
                    painter.line_segment([s - Vec2::new(8.0, 0.0), s + Vec2::new(8.0, 0.0)], st);
                    painter.line_segment([s - Vec2::new(0.0, 8.0), s + Vec2::new(0.0, 8.0)], st);
                }
                if e.kind == DrawKind::PointGrid {
                    painter.rect_stroke(
                        Rect::from_two_pos(to_s(a), to_s(b)),
                        0.0,
                        faint,
                        egui::StrokeKind::Middle,
                    );
                } else {
                    painter.circle_stroke(
                        to_s(a),
                        (b[0] - a[0]).hypot(b[1] - a[1]) as f32 * app.canvas.scale,
                        faint,
                    );
                }
            }
            _ => {
                for l in &e.loops {
                    painter.add(outline(l));
                }
                if e.kind == DrawKind::Circle {
                    let s = to_s(a);
                    let st = Stroke::new(1.0_f32, prev_col);
                    painter.line_segment([s - Vec2::new(6.0, 0.0), s + Vec2::new(6.0, 0.0)], st);
                    painter.line_segment([s - Vec2::new(0.0, 6.0), s + Vec2::new(0.0, 6.0)], st);
                }
            }
        }
        let l = |v: f64| crate::widgets::fmt_len(ui, v);
        hud = Some(match e.hud {
            DrawHud::Holes { n, radius } => format!("{} holes, radius {}", n, l(radius)),
            DrawHud::Grid { n, w, h } => format!("{} holes, {} × {}", n, l(w), l(h)),
            DrawHud::Radius(r) => format!("radius {}", l(r)),
            DrawHud::Diameter(d) => format!("diameter {}", l(d)),
            DrawHud::Size(w, h) => format!("{} × {}", l(w), l(h)),
        });
    }
    if app.tools.text.open {
        for l in &app.tools.text.preview {
            let mut pts: Vec<Pos2> = l
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
            painter.add(egui::Shape::line(pts, Stroke::new(2.2_f32, prev_col)));
        }
        if let Some(p) = app.tools.text.pos {
            let c = to_s(p);
            painter.line_segment(
                [c - Vec2::new(6.0, 0.0), c + Vec2::new(6.0, 0.0)],
                Stroke::new(1.0_f32, prev_col),
            );
            painter.line_segment(
                [c - Vec2::new(0.0, 6.0), c + Vec2::new(0.0, 6.0)],
                Stroke::new(1.0_f32, prev_col),
            );
        }
    }
    if let Drag::Box { start } = &app.canvas.drag {
        if let Some(cur) = pointer_w {
            let r = Rect::from_two_pos(to_s(*start), to_s(cur));
            let crossing = cur[0] < start[0];
            let color = if crossing {
                Color32::from_rgb(40, 165, 95)
            } else {
                th.accent()
            };
            painter.rect_filled(r, 0.0, color.gamma_multiply(0.15));
            if crossing {
                painter.add(egui::Shape::dashed_line(
                    &[
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                        r.left_top(),
                    ],
                    Stroke::new(1.0_f32, color),
                    5.0,
                    3.0,
                ));
            } else {
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0_f32, color),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
    if let Some(p) = typed_at {
        if let Some(all) = crate::dynin::preview(app, p, zero) {
            for v in all {
                painter.add(egui::Shape::line(
                    v.iter().map(|q| to_s(*q)).collect(),
                    Stroke::new(2.0_f32, prev_col),
                ));
            }
        }
    }
    if app.canvas.mode == Mode::Line && !app.canvas.poly.is_empty() {
        let mut pts: Vec<Pos2> = app.canvas.poly.iter().map(|p| to_s(*p)).collect();
        if let (Some(t), Some(&last), true) = (
            hover_target,
            app.canvas.poly.last(),
            app.canvas.dyn_in.is_none(),
        ) {
            let c = t.p;
            hud = Some(crate::widgets::fmt_len(
                ui,
                (c[0] - last[0]).hypot(c[1] - last[1]),
            ));
            pts.push(to_s(c));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, prev_col)));
        for p in &app.canvas.poly {
            painter.circle_filled(to_s(*p), 3.0, prev_col);
        }
    }
    // loose ends of open contours: red where nothing meets them, amber where another end is within the cleanup tolerance
    let cleaning = app.tools.host.is_open(patiocnc_core::tools::clean::ID);
    let (clean_tol, simplify_tol) = crate::cleanup::tolerances(app);
    if app.canvas.overlays.open_ends || cleaning {
        let ends = patiocnc_core::cleanup::loose_ends(&app.doc.data().loops, clean_tol);
        for (_, _, p, joinable) in ends.into_iter().take(4000) {
            let col = if joinable {
                Color32::from_rgb(235, 150, 20)
            } else {
                Color32::from_rgb(220, 50, 47)
            };
            painter.circle_stroke(to_s(p), 7.0, Stroke::new(2.0_f32, col));
        }
    }
    // Clean up's Simplify preview: red dots on the points that would go, green on the ones that stay
    if let Some(simplify_tol) = simplify_tol.filter(|_| cleaning) {
        let scope = crate::cleanup::simplify_scope(app);
        let total: usize = scope
            .iter()
            .map(|&i| app.doc.data().loops[i].pts.len() / 2)
            .sum();
        if total <= 60_000 {
            let mut after = app.doc.data().loops.clone();
            patiocnc_core::cleanup::simplify(&mut after, &scope, simplify_tol.max(1e-4));
            for &i in &scope {
                let kept: std::collections::HashSet<(i64, i64)> =
                    after[i].pts.chunks(2).map(|c| (c[0], c[1])).collect();
                for c in app.doc.data().loops[i].pts.chunks(2) {
                    let q = to_s([c[0] as f64 / 1000.0, c[1] as f64 / 1000.0]);
                    if kept.contains(&(c[0], c[1])) {
                        painter.circle_filled(q, 3.0, Color32::from_rgb(40, 160, 90));
                    } else {
                        painter.circle_filled(q, 2.0, Color32::from_rgb(220, 50, 47));
                    }
                }
            }
        }
    }
    paint_alignment(ui, app, painter, &view, keys.free());
    // the snap marker: the object snap point the active gesture or the placing tool actually used in this frame, nothing else
    let marker = app.canvas.snap_hit.get();
    if let Some(m) = marker {
        let c = to_s(m.p);
        let st = Stroke::new(2.0_f32, th.shape_selected());
        match m.kind {
            crate::osnap::Kind::Corner | crate::osnap::Kind::Stock => {
                painter.rect_stroke(
                    Rect::from_center_size(c, Vec2::splat(11.0)),
                    0.0,
                    st,
                    egui::StrokeKind::Middle,
                );
            }
            crate::osnap::Kind::Midpoint => {
                painter.add(egui::Shape::closed_line(
                    vec![
                        c + Vec2::new(0.0, -6.0),
                        c + Vec2::new(6.0, 5.0),
                        c + Vec2::new(-6.0, 5.0),
                    ],
                    st,
                ));
            }
            crate::osnap::Kind::Centre => {
                painter.circle_stroke(c, 6.0, st);
                painter.circle_filled(c, 1.5, th.shape_selected());
            }
            crate::osnap::Kind::Crossing => {
                painter.line_segment([c + Vec2::new(-6.0, -6.0), c + Vec2::new(6.0, 6.0)], st);
                painter.line_segment([c + Vec2::new(-6.0, 6.0), c + Vec2::new(6.0, -6.0)], st);
            }
        }
        painter.text(
            c + Vec2::new(10.0, 10.0),
            egui::Align2::LEFT_TOP,
            m.kind.label(),
            egui::FontId::proportional(11.0),
            th.shape_selected(),
        );
    }
    if app.canvas.mode == Mode::Measure {
        paint_measure(app, painter, &view, hover_target.map(|t| t.p));
    }
    if app.canvas.mode == Mode::Trim {
        if let Some(w) = hover_w {
            match trim_hover(app, w, 8.0 / app.canvas.scale as f64) {
                Some(TrimHover::Trim(_, plan)) => {
                    painter.add(egui::Shape::line(
                        plan.remove.iter().map(|q| to_s(*q)).collect(),
                        Stroke::new(4.0_f32, Color32::from_rgb(220, 50, 47)),
                    ));
                }
                Some(TrimHover::Extend(_, plan)) => {
                    painter.line_segment(
                        [to_s(plan.from), to_s(plan.to)],
                        Stroke::new(3.0_f32, Color32::from_rgb(40, 160, 90)),
                    );
                    painter.circle_filled(to_s(plan.to), 4.0, Color32::from_rgb(40, 160, 90));
                }
                Some(TrimHover::Nothing) => {
                    let m = if app.canvas.shapes.trim_extend {
                        "nothing to run on to"
                    } else {
                        "nothing crosses here"
                    };
                    painter.text(
                        to_s(w) + Vec2::new(12.0, 14.0),
                        egui::Align2::LEFT_TOP,
                        m,
                        egui::FontId::proportional(12.0),
                        th.hud(),
                    );
                }
                None => {}
            }
        }
    }
    if let Some(h) = hover_w {
        // the point a tool would use (the end of a drawing drag, the placing tool's point), else the pointer itself
        let target = draw_eval
            .as_ref()
            .map(|e| e.active.p)
            .or(hover_target.map(|t| t.p));
        let c = target.unwrap_or(h);
        if target.is_some() && marker.is_none() {
            painter.circle_stroke(to_s(c), 5.0, Stroke::new(1.0_f32, th.shape_selected()));
        }
        if let Some(t) = hud {
            painter.text(
                to_s(c) + Vec2::new(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                t,
                egui::FontId::monospace(12.0),
                th.hud(),
            );
        }
        painter.text(
            rect.right_bottom() + Vec2::new(-10.0, -6.0),
            egui::Align2::RIGHT_BOTTOM,
            {
                let (k, d) = (
                    crate::widgets::len_k(ui),
                    if crate::widgets::inches(ui) { 4 } else { 2 },
                );
                format!(
                    "X {:.*}  Y {:.*} {}",
                    d,
                    (c[0] - zero.0) / k,
                    d,
                    (c[1] - zero.1) / k,
                    crate::widgets::len_unit(ui)
                )
            },
            egui::FontId::monospace(12.0),
            th.hud().gamma_multiply(0.6),
        );
    }
    if app.canvas.overlays.axes {
        draw_axes(
            painter,
            &view,
            app.canvas.scale,
            (sw, sh),
            zero,
            th.dark,
            ui,
        );
    }
    let mut orect = rect;
    if app.canvas.overlays.rulers {
        let sel_bb = prep.sel_info.bbox;
        draw_rulers(
            painter,
            rect,
            &view,
            app.canvas.scale,
            zero,
            hover_w,
            sel_bb,
            th.accent(),
            ui,
        );
        orect = Rect::from_min_max(rect.min + Vec2::splat(RULER), rect.max);
    }
    orect
}

/// The bar of the Part editor, over the top of the canvas: "Editing part: Side panel (3 instances)" and *Done* (Esc does the same).
/// True when Done was pressed.
pub(super) fn part_edit_bar(ctx: &egui::Context, app: &App, rect: Rect) -> bool {
    let Some(title) = app.part_edit_title() else {
        return false;
    };
    let th = app.ui.theme;
    let mut done = false;
    egui::Area::new(egui::Id::unique("part_edit_bar"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(Pos2::new(
            rect.center().x,
            rect.top() + 66.0 + app.canvas.palette_extra,
        ))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(th.accent().gamma_multiply(0.18))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(title).strong());
                        if ui
                            .button(patiocnc_core::i18n::tr("Done"))
                            .on_hover_text(patiocnc_core::i18n::tr(
                                "Close the part and keep its changes (Esc)",
                            ))
                            .clicked()
                        {
                            done = true;
                        }
                    });
                });
        });
    done
}

/// Where a holding tab is drawn: its point on the outline and the outline's direction there.
type TabSpot = ([f64; 2], [f64; 2]);

#[derive(Clone, PartialEq, Eq)]
struct ShapesMeshKey {
    edit_ver: u64,
    sel_hash: u64,
    sel_len: usize,
    solo_op: Option<OperationId>,
    act_op: Option<OperationId>,
    hover_op: Option<OperationId>,
    hover_ops_hash: u64,
    listed_hash: u64,
    editing_nodes: Option<ObjectId>,
    scale_bits: u32,
    ppp_bits: u32,
    dark: bool,
    accent: Color32,
}

#[derive(Clone)]
struct CachedShapesMesh {
    key: ShapesMeshKey,
    base: Pos2,
    mesh: egui::Mesh,
}

fn hash_slice<T: std::hash::Hash>(items: &[T]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    items.len().hash(&mut h);
    for x in items {
        x.hash(&mut h);
    }
    h.finish()
}

fn hash_set(set: &Selection) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    set.len().hash(&mut h);
    for &x in set {
        x.hash(&mut h);
    }
    h.finish()
}

#[allow(clippy::too_many_arguments)] // Per-frame 2D shape mesh cache helper taking view, theme, and hover state
fn draw_shapes_mesh(
    painter: &egui::Painter,
    view: &View,
    app: &App,
    d: &patiocnc_core::model::ProjectData,
    th: &crate::theme::Theme,
    dark: bool,
    hover_op: Option<OperationId>,
    hover_ops: &[OperationId],
    listed: &[ObjectId],
    editing_nodes: Option<ObjectId>,
) {
    if d.loops.is_empty() {
        return;
    }
    let preview_dimming = !app.canvas.ghost.hide.is_empty()
        || (app.tools.text.open
            && app.tools.text.edit.is_some()
            && !app.tools.text.preview.is_empty());
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let base = view.w2s([0.0, 0.0]);
    let key = ShapesMeshKey {
        edit_ver: app.doc.edit_ver(),
        sel_hash: hash_set(app.doc.selection()),
        sel_len: app.doc.selection().len(),
        solo_op: app.canvas.solo_op,
        act_op: d.act,
        hover_op,
        hover_ops_hash: hash_slice(hover_ops),
        listed_hash: hash_slice(listed),
        editing_nodes,
        scale_bits: view.scale.to_bits(),
        ppp_bits: ppp.to_bits(),
        dark,
        accent: th.accent(),
    };
    let cache_id = egui::Id::unique("shapes_mesh_cache");
    let build = || {
        let mut tess = egui::epaint::Tessellator::new(
            ppp,
            egui::epaint::TessellationOptions {
                feathering: d.loops.len() <= 1000,
                ..Default::default()
            },
            [1, 1],
            vec![],
        );
        let mut mesh = egui::Mesh::default();
        let preferred = app.canvas.solo_op.or(d.act);
        let to_s = |p: [f64; 2]| view.w2s(p);
        for (i, l) in d.loops.iter().enumerate() {
            if d.shape_hidden(l) {
                continue;
            }
            let opi = d
                .ops
                .iter()
                .position(|o| Some(o.id) == preferred && d.op_cuts(o, l))
                .or_else(|| d.ops.iter().position(|o| d.op_cuts(o, l)));
            let selected = app.doc.selection().contains(&l.id);
            let layer_col = if opi.is_none() {
                d.layers
                    .iter()
                    .find(|x| x.id == d.layer_of(l))
                    .and_then(|x| x.rgb())
                    .map(|c| Color32::from_rgb(c[0], c[1], c[2]))
            } else {
                None
            };
            let col = if selected {
                th.shape_selected()
            } else {
                opi.map(|k| op_color(k, dark))
                    .or(layer_col)
                    .unwrap_or(th.shape_idle())
            };
            let faded = preview_dimming && app.dimmed_by_preview(i);
            let solo_fade = if app
                .canvas
                .solo_op
                .is_some_and(|id| !d.ops.iter().any(|o| o.id == id && d.op_cuts(o, l)))
            {
                0.12
            } else {
                1.0
            };
            let hot_op = hover_op
                .and_then(|id| d.ops.iter().position(|o| o.id == id && d.op_cuts(o, l)))
                .or_else(|| {
                    d.ops
                        .iter()
                        .position(|o| hover_ops.contains(&o.id) && d.op_cuts(o, l))
                });
            let hot = hot_op.is_some() || listed.contains(&l.id);
            let col = if let Some(k) = hot_op {
                op_color(k, dark)
            } else if hot {
                th.accent()
            } else if faded {
                col.gamma_multiply(0.3 * solo_fade)
            } else {
                col.gamma_multiply(solo_fade)
            };
            if shapes::is_point(l) {
                if let Some(b) = shapes::bbox(l) {
                    let s = to_s([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                    let st = Stroke::new(if selected { 2.5_f32 } else { 1.8_f32 }, col);
                    tess.tessellate_circle(
                        egui::epaint::CircleShape::stroke(s, 4.0, st),
                        &mut mesh,
                    );
                    tess.tessellate_path(
                        &egui::epaint::PathShape::line(
                            vec![s - Vec2::new(8.0, 0.0), s + Vec2::new(8.0, 0.0)],
                            st,
                        ),
                        &mut mesh,
                    );
                    tess.tessellate_path(
                        &egui::epaint::PathShape::line(
                            vec![s - Vec2::new(0.0, 8.0), s + Vec2::new(0.0, 8.0)],
                            st,
                        ),
                        &mut mesh,
                    );
                }
                continue;
            }
            let mut pts: Vec<Pos2> = l
                .pts
                .chunks_exact(2)
                .map(|c| to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
                .collect();
            if l.closed() {
                if let Some(f) = pts.first().copied() {
                    pts.push(f);
                }
            }
            let stroke = Stroke::new(
                if hot {
                    3.0_f32
                } else if faded {
                    1.2_f32
                } else if editing_nodes == Some(l.id) {
                    3.0_f32
                } else if selected {
                    2.5_f32
                } else {
                    1.8_f32
                },
                if editing_nodes == Some(l.id) {
                    th.accent()
                } else {
                    col
                },
            );
            tess.tessellate_path(&egui::epaint::PathShape::line(pts, stroke), &mut mesh);
        }
        mesh
    };
    if preview_dimming {
        let mesh = build();
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
        return;
    }
    let cached: std::sync::Arc<CachedShapesMesh> =
        match ctx.data(|x| x.get_temp::<std::sync::Arc<CachedShapesMesh>>(cache_id)) {
            Some(c) if c.key == key => c,
            _ => {
                let arc = std::sync::Arc::new(CachedShapesMesh {
                    key,
                    base,
                    mesh: build(),
                });
                ctx.data_mut(|x| x.insert_temp(cache_id, std::sync::Arc::clone(&arc)));
                arc
            }
        };
    if cached.mesh.is_empty() {
        return;
    }
    let mut mesh = cached.mesh.clone();
    let delta = base - cached.base;
    if delta != Vec2::ZERO {
        mesh.translate(delta);
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[derive(Clone, PartialEq, Eq)]
struct ToolpathMeshKey {
    out_ver: u64,
    scale_bits: u32,
    ppp_bits: u32,
    show_rapids: bool,
    styles_hash: u64,
}

#[derive(Clone)]
struct CachedMesh {
    key: ToolpathMeshKey,
    base: Pos2,
    mesh: egui::Mesh,
}

/// Per-operation 2D toolpath style: `(cut_stroke, rapid_stroke, optional_pen_cap)`.
type OpStyle = (Stroke, Stroke, Option<(f32, Color32)>);

fn hash_styles(op_styles: &[OpStyle]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (c, r, cap) in op_styles {
        c.width.to_bits().hash(&mut h);
        c.color.hash(&mut h);
        r.width.to_bits().hash(&mut h);
        r.color.hash(&mut h);
        cap.map(|(w, col)| (w.to_bits(), col)).hash(&mut h);
    }
    h.finish()
}

/// Simplifies a screen-space polyline by dropping intermediate vertices within `tol_px` perpendicular
/// distance of the chord between their neighbours, keeping exact endpoints.
fn simplify_screen_pts(pts: &mut Vec<Pos2>, tol_px: f32) {
    if pts.len() <= 2 {
        return;
    }
    let tol2 = tol_px * tol_px;
    let mut write = 1usize;
    for read in 1..pts.len() - 1 {
        let a = pts[write - 1];
        let b = pts[read];
        let c = pts[read + 1];
        let ac = c - a;
        let len2 = ac.length_sq();
        let keep = if len2 < 1e-6 {
            false
        } else {
            let ab = b - a;
            let t = ab.dot(ac) / len2;
            if !(0.0..=1.0).contains(&t) {
                true
            } else {
                let cross = ab.x * ac.y - ab.y * ac.x;
                (cross * cross) > tol2 * len2
            }
        };
        if keep {
            pts[write] = b;
            write += 1;
        }
    }
    // the guard above means `pts` holds at least three points, so its last is the end of the polyline
    if let Some(&end) = pts.last() {
        pts[write] = end;
        pts.truncate(write + 1);
    }
}

/// Draws 2D toolpath moves using a cached, pre-tessellated `egui::Mesh` (Step 3 of Phase 3b):
/// - Coalesces consecutive moves of one style into polylines (`PathShape`),
/// - Merges screen points closer than 0.5 px and drops sub-pixel collinear points,
/// - Tessellates once per `(out_ver, style, zoom, dpi)` and translates the cached mesh on pan.
#[allow(clippy::too_many_arguments)] // Per-frame 2D toolpath mesh cache helper taking view, moves, and styles
fn draw_toolpath_runs(
    painter: &egui::Painter,
    view: &View,
    out_ver: u64,
    part_idx: usize,
    moves: &[patiocnc_core::toolpath::Move],
    shift: [f64; 2],
    show_rapids: bool,
    op_styles: &[OpStyle],
) {
    if moves.is_empty() || op_styles.is_empty() {
        return;
    }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let key = ToolpathMeshKey {
        out_ver,
        scale_bits: view.scale.to_bits(),
        ppp_bits: ppp.to_bits(),
        show_rapids,
        styles_hash: hash_styles(op_styles),
    };
    let base = view.w2s(shift);
    let cache_id = egui::Id::unique(("toolpath_mesh_cache", part_idx));
    let cached: std::sync::Arc<CachedMesh> = match ctx
        .data(|d| d.get_temp::<std::sync::Arc<CachedMesh>>(cache_id))
    {
        Some(c) if c.key == key => c,
        _ => {
            let mut tess = egui::epaint::Tessellator::new(
                ppp,
                egui::epaint::TessellationOptions {
                    feathering: moves.len() <= 20_000,
                    ..Default::default()
                },
                [1, 1],
                vec![],
            );
            let mut mesh = egui::Mesh::default();
            let mut cur_stroke: Option<Stroke> = None;
            let mut pts: Vec<Pos2> = Vec::new();
            let mut last_world: Option<[f64; 2]> = None;
            let mut last_pushed = Pos2::ZERO;
            let mut pending_end: Option<Pos2> = None;
            // On very dense multi-pass toolpaths (>20k moves), skip exact XY-duplicate polylines
            // (e.g. repeated Z passes at identical screen coordinates) so cached meshes stay compact.
            let dedup_passes = moves.len() > 20_000;
            let mut seen_runs: std::collections::HashSet<u64> = Default::default();

            let mut flush = |tess: &mut egui::epaint::Tessellator,
                             mesh: &mut egui::Mesh,
                             cur_stroke: &mut Option<Stroke>,
                             pts: &mut Vec<Pos2>,
                             pending_end: &mut Option<Pos2>,
                             last_world: &mut Option<[f64; 2]>| {
                if let Some(end) = pending_end.take() {
                    if pts.len() == 1 || (pts.last().is_some_and(|p| p.distance_sq(end) > 1e-4)) {
                        pts.push(end);
                    }
                }
                if let Some(stroke) = cur_stroke.take() {
                    if pts.len() >= 2 {
                        simplify_screen_pts(pts, 0.25);
                        let draw = if dedup_passes {
                            use std::hash::{Hash, Hasher};
                            let mut h = std::collections::hash_map::DefaultHasher::new();
                            stroke.width.to_bits().hash(&mut h);
                            stroke.color.hash(&mut h);
                            pts.len().hash(&mut h);
                            for p in pts.iter() {
                                ((p.x * 4.0).round() as i32).hash(&mut h);
                                ((p.y * 4.0).round() as i32).hash(&mut h);
                            }
                            seen_runs.insert(h.finish())
                        } else {
                            true
                        };
                        if draw {
                            let path = egui::epaint::PathShape::line(std::mem::take(pts), stroke);
                            tess.tessellate_path(&path, mesh);
                        } else {
                            pts.clear();
                        }
                    } else {
                        pts.clear();
                    }
                } else {
                    pts.clear();
                }
                *last_world = None;
            };

            for m in moves {
                if !m.cut && !show_rapids {
                    if cur_stroke.is_some() {
                        flush(
                            &mut tess,
                            &mut mesh,
                            &mut cur_stroke,
                            &mut pts,
                            &mut pending_end,
                            &mut last_world,
                        );
                    }
                    continue;
                }
                if m.from[0] == m.to[0] && m.from[1] == m.to[1] {
                    if dedup_passes && cur_stroke.is_some() {
                        flush(
                            &mut tess,
                            &mut mesh,
                            &mut cur_stroke,
                            &mut pts,
                            &mut pending_end,
                            &mut last_world,
                        );
                    }
                    continue;
                }
                let Some(&(cut_stroke, rapid_stroke, pen_cap)) = op_styles.get(m.op) else {
                    continue;
                };
                let stroke = if m.cut { cut_stroke } else { rapid_stroke };
                let b = view.w2s([m.to[0] + shift[0], m.to[1] + shift[1]]);
                let contiguous = cur_stroke == Some(stroke)
                    && last_world.is_some_and(|w| {
                        (w[0] - m.from[0]).abs() <= 1e-6 && (w[1] - m.from[1]).abs() <= 1e-6
                    });
                if !contiguous {
                    if cur_stroke.is_some() {
                        flush(
                            &mut tess,
                            &mut mesh,
                            &mut cur_stroke,
                            &mut pts,
                            &mut pending_end,
                            &mut last_world,
                        );
                    }
                    let a = view.w2s([m.from[0] + shift[0], m.from[1] + shift[1]]);
                    cur_stroke = Some(stroke);
                    pts.push(a);
                    last_pushed = a;
                }
                // Merge intermediate points closer than 0.5 px in screen space (`0.5^2 = 0.25`).
                if last_pushed.distance_sq(b) >= 0.25 {
                    pts.push(b);
                    last_pushed = b;
                    pending_end = None;
                } else {
                    pending_end = Some(b);
                }
                last_world = Some([m.to[0], m.to[1]]);
                if m.cut {
                    if let Some((r, c)) = pen_cap {
                        tess.tessellate_circle(
                            egui::epaint::CircleShape::filled(b, r, c),
                            &mut mesh,
                        );
                    }
                }
            }
            if cur_stroke.is_some() {
                flush(
                    &mut tess,
                    &mut mesh,
                    &mut cur_stroke,
                    &mut pts,
                    &mut pending_end,
                    &mut last_world,
                );
            }
            let arc = std::sync::Arc::new(CachedMesh { key, base, mesh });
            ctx.data_mut(|d| d.insert_temp(cache_id, std::sync::Arc::clone(&arc)));
            arc
        }
    };
    if cached.mesh.is_empty() {
        return;
    }
    let mut mesh = cached.mesh.clone();
    let delta = base - cached.base;
    if delta != Vec2::ZERO {
        mesh.translate(delta);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// While a new toolpath is worked out after an edit, a badge at the bottom right of the drawing says which operations are updating: their
/// previous paths are drawn grey meanwhile. It shows after a quarter of a second, so a quick update does not flash it.
fn updating_badge(
    painter: &egui::Painter,
    tp: &Toolpaths,
    stale_ops: Option<&BTreeSet<usize>>,
    rect: Rect,
    accent: Color32,
) {
    // paused in Design: nothing is updating
    if tp.jobs.gen_job.is_none() {
        return;
    }
    let key = egui::Id::unique("stale_since");
    let ctx = painter.ctx();
    let stale = stale_ops.filter(|s| !s.is_empty());
    let Some(stale) = stale else {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return;
    };
    let now = ctx.input(|i| i.time);
    let since: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
    // On-screen updating badge spinner animation and 250 ms reveal delay.
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    if now - since < 0.25 {
        return;
    }
    let names: Vec<String> = stale
        .iter()
        .filter_map(|&k| tp.state.out_from.as_ref().and_then(|d| d.ops.get(k)))
        .map(patiocnc_core::objects::operation_name)
        .collect();
    let text = if names.len() == 1 {
        patiocnc_core::i18n::tr_f(
            "Updating toolpath: {op} (grey until it is ready)",
            &[("op", &names[0])],
        )
    } else {
        patiocnc_core::i18n::tr_nf(
            names.len() as u64,
            "Updating toolpath: {n} operation (grey until it is ready)",
            "Updating toolpath: {n} operations (grey until they are ready)",
            &[],
        )
    };
    let dots = ["◐", "◓", "◑", "◒"][((now * 6.0) as usize) % 4];
    let g = painter.layout_no_wrap(
        format!("{dots}  {text}"),
        egui::FontId::proportional(12.0),
        accent,
    );
    let at = egui::pos2(
        rect.right() - g.size().x - 18.0,
        rect.bottom() - g.size().y - 64.0,
    );
    let r = Rect::from_min_size(at, g.size()).expand2(Vec2::new(8.0, 5.0));
    painter.rect(
        r,
        6.0,
        ctx.global_style().visuals.window_fill,
        Stroke::new(1.0_f32, accent.gamma_multiply(0.6)),
        egui::StrokeKind::Middle,
    );
    painter.galley(at, g, accent);
}
