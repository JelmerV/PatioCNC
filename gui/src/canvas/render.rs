//! Pure render-only 2D canvas painting phase (takes immutable `&App`, enforcing no Document mutation): the canvas's own
//! layers (the stock and what lies on it, the shapes, the selection, what the active tool is making), with the overlays of
//! `overlays::OVERLAYS` painted between them at fixed places, one `overlays::Layer` at a time.

use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use std::collections::BTreeSet;
use std::sync::Arc;

use crate::app::{App, CanvasState, Document, Drag, Mode, View};
use crate::theme::op_color;
use eframe::egui::{self, Color32, Pos2, Rect, Response, Stroke, Ui, Vec2};
use patiocnc_core::shapes;

use super::backdrop::bd_corner;
use super::handles::handle_screen;
use super::interact::{CanvasFrame, InteractOut};
use super::overlays::{self, Layer, OverlayFrame};
use super::rulers::RULER;

/// Precomputed read-only snapshots prepared before the render phase so [`paint`] and the overlays need only `&App`: memos
/// of the document version, worked out only for an overlay that is shown.
pub(crate) struct RenderPrep {
    pub sel_info: Arc<crate::app::doc_memos::SelInfo>,
    pub part_ghosts: Option<Arc<Vec<patiocnc_core::model::LoopData>>>,
    pub stale_ops: Option<BTreeSet<usize>>,
    pub drawing_findings: Option<Arc<Vec<patiocnc_core::checks::Finding>>>,
    /// The loose ends, when their overlay is shown.
    pub loose_ends: Option<Arc<Vec<crate::app::doc_memos::Mark>>>,
    /// Simplify's preview, when its overlay is shown.
    pub simplify_dots: Option<Arc<Vec<crate::app::doc_memos::Mark>>>,
    /// The joints of the selection, when their overlay is shown.
    pub joints: Option<crate::app::doc_memos::Joints>,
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
    ui: &Ui,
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
    let hover_ops = &frame.hover_ops;
    let hover_op = frame.hover_op;

    let editing_nodes = inter.editing_nodes;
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
    let of = OverlayFrame {
        app,
        ui,
        painter,
        resp,
        frame,
        inter,
        prep,
        listed: &listed,
    };
    overlays::paint(Layer::Table, &of);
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
    overlays::paint(Layer::Stock, &of);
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
    overlays::paint(Layer::Shapes, &of);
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

    // points of the shape being edited (the point-editing session's marks)
    super::tools::paint_session(app, painter, &frame.tool_frame());

    overlays::paint(Layer::Marks, &of);

    // previews
    let prev_col = act_idx.map(|k| op_color(k, dark)).unwrap_or(th.accent());
    let mut hud: Option<String> = None;
    if let Drag::Rotate { total, .. } = &app.canvas.drag {
        hud = Some(format!("{:.1}°", total));
    }
    // what the active tool is making (the shape being dragged, the line's points), with its readout
    let preview = super::tools::Preview {
        next: hover_target.map(|t| t.p),
        draw: draw_eval.as_ref(),
        colour: prev_col,
    };
    if let Some(t) = super::tools::preview(app, ui, painter, &frame.tool_frame(), &preview) {
        hud = Some(t);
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
    overlays::paint(Layer::Guides, &of);
    super::tools::paint(app, painter, &frame.tool_frame(), hover_target.map(|t| t.p));
    // the snap marker stands for the target circle when the point snapped
    let marker = app.canvas.snap_hit.get();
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
    overlays::paint(Layer::Frame, &of);
    // the rulers take a band along the top and the left: the floating overlays go inside it
    if overlays::RULERS.shown(app) {
        Rect::from_min_max(rect.min + Vec2::splat(RULER), rect.max)
    } else {
        rect
    }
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
