//! The toolpath on the drawing: every operation's cuts in its colour (a pen's lines as wide as the pen), the rapid moves
//! when they are on, and each separate piece's toolpath where the piece sits. One mesh per toolpath version, style, zoom and
//! scale, moved on pan ([`draw_toolpath_runs`]). While a new toolpath is worked out, a badge says what is updating.
use super::OverlayFrame;
use crate::app::{App, Toolpaths, View};
use crate::theme::op_color;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::collections::BTreeSet;

pub(super) fn paint(f: &OverlayFrame) {
    let (app, painter, prep, view) = (f.app, f.painter, f.prep, f.frame.view);
    let th = app.ui.theme;
    let dark = th.dark;
    let hover_ops = &f.frame.hover_ops;
    // the toolpath on hand stays drawn while a new one is worked out, so it does not blink off with every change; the operations the
    // changes since have made out of date are drawn grey and thin, so they are never taken for the result (the others are still exact)
    let stale = prep.stale_ops.as_ref();
    let opacity = app.ui.prefs.toolpath_opacity.unwrap_or(0.4).clamp(0.1, 1.0);
    let fade = opacity;
    let made_ops = app.tp.made_ops(app.doc.data());
    let stale_stroke = Stroke::new(1.0_f32, th.rapid().gamma_multiply(0.45 * opacity.max(0.6)));
    if let Some(o) = &app.tp.state.output {
        // a pen draws a line as wide as the pen, in its ink colour when it has one: so the 2D view shows what the paper will get
        let pens: Vec<Option<(f64, Option<Color32>)>> = made_ops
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
    let pieces = app.tp.state.pieces.iter().zip(piece_places(app));
    for (pi, (pp, place)) in pieces.enumerate() {
        let Some((at, id)) = place else {
            continue;
        };
        let old = stale.is_some_and(|s| s.contains(&pp.job.op_index));
        let f = match app.canvas.solo_op {
            Some(solo) if solo != id => fade * 0.12,
            _ => fade,
        };
        let n_ops = pp.output.moves.iter().map(|m| m.op + 1).max().unwrap_or(0);
        let rapid = Stroke::new(1.0_f32, th.rapid().gamma_multiply(f));
        let op_styles: Vec<OpStyle> = (0..n_ops)
            .map(|op| {
                if old {
                    return (stale_stroke, stale_stroke, None);
                }
                let cut = Stroke::new(1.0_f32, op_color(op, dark).gamma_multiply(0.85 * f));
                (cut, rapid, None)
            })
            .collect();
        draw_toolpath_runs(
            painter,
            &view,
            app.tp.state.out_ver,
            pi + 1,
            &pp.output.moves,
            at,
            app.canvas.overlays.rapids,
            &op_styles,
        );
    }
}

/// Where each plug piece of the toolpath stands on the canvas and the operation that is cut from it: as that operation has it now.
/// `None` for one that is gone or is cut from the main stock since.
pub(super) fn piece_places(
    app: &App,
) -> impl Iterator<Item = Option<([f64; 2], patiocnc_core::ids::OperationId)>> + '_ {
    app.tp.state.pieces.iter().map(|pp| {
        let op = (app.doc.data().ops.iter()).find(|o| o.id == pp.job.op_id)?;
        let at = op.p.piece.as_ref()?;
        Some(([at.x, at.y], op.id))
    })
}

/// The badge of the operations whose toolpath is being worked out again.
pub(super) fn updating(f: &OverlayFrame) {
    updating_badge(
        f.painter,
        &f.app.tp,
        f.prep.stale_ops.as_ref(),
        f.frame.rect,
        f.app.ui.theme.accent(),
    );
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
