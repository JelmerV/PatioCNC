//! The outlines of the loose shapes as one mesh, kept while nothing they depend on changes. Those of groups and live copies: `placed`.
use crate::app::{App, View};
use crate::theme::op_color;
use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq)]
struct Key {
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
struct Cached {
    key: Key,
    base: Pos2,
    mesh: egui::Mesh,
}

pub(super) fn hash<'a, T: std::hash::Hash + 'a>(items: impl Iterator<Item = &'a T>) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    items.for_each(|x| x.hash(&mut h));
    h.finish()
}

/// What decides how the outlines are drawn, besides the drawing.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub dark: bool,
    pub hover_op: Option<OperationId>,
    pub hover_ops: &'a [OperationId],
    pub listed: &'a [ObjectId],
    pub editing_nodes: Option<ObjectId>,
}

/// An outline to draw: where it is, the operations that cut it (their places in the list) and how it stands out.
struct Outline<'a> {
    shape: &'a LoopData,
    ops: &'a [usize],
    selected: bool,
    listed: bool,
    nodes: bool,
    faded: bool,
}

pub(super) fn draw(
    painter: &egui::Painter,
    view: &View,
    app: &App,
    d: &ProjectData,
    th: &crate::theme::Theme,
    look: Look,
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
    let key = Key {
        edit_ver: app.doc.edit_ver(),
        sel_hash: hash(app.doc.selection().iter()),
        sel_len: app.doc.selection().len(),
        solo_op: app.canvas.solo_op,
        act_op: d.act,
        hover_op: look.hover_op,
        hover_ops_hash: hash(look.hover_ops.iter()),
        listed_hash: hash(look.listed.iter()),
        editing_nodes: look.editing_nodes,
        scale_bits: view.scale.to_bits(),
        ppp_bits: ppp.to_bits(),
        dark: look.dark,
        accent: th.accent(),
    };
    let build = || build(view, app, d, th, look, ppp);
    if preview_dimming {
        let mesh = build();
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
        return;
    }
    let cache_id = egui::Id::unique("shapes_mesh_cache");
    let cached = match ctx.data(|x| x.get_temp::<Arc<Cached>>(cache_id)) {
        Some(c) if c.key == key => c,
        _ => {
            let mesh = build();
            let arc = Arc::new(Cached { key, base, mesh });
            ctx.data_mut(|x| x.insert_temp(cache_id, Arc::clone(&arc)));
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

/// The operations, by their place in the list, that cut each shape, also those of the definitions of groups. It is asked of the shape
/// itself: a placed one no longer says that it is the plug of an inlay, which its pocket leaves alone.
pub(super) fn cut_by(d: &ProjectData) -> HashMap<ObjectId, Vec<usize>> {
    let parts = d.parts.iter().flat_map(|p| &p.loops);
    (d.loops.iter().chain(parts))
        .map(|l| {
            let ops = (d.ops.iter().enumerate()).filter(|(_, o)| d.op_cuts(o, l));
            (l.id, ops.map(|(k, _)| k).collect())
        })
        .collect()
}

fn build(
    view: &View,
    app: &App,
    d: &ProjectData,
    th: &crate::theme::Theme,
    look: Look,
    ppp: f32,
) -> egui::Mesh {
    let ops = cut_by(d);
    let ops = |id: ObjectId| ops.get(&id).map_or(&[][..], Vec::as_slice);
    let sel: &Selection = app.doc.selection();
    let own = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !d.shape_hidden(l));
    let own = own.map(|(i, l)| Outline {
        shape: l,
        ops: ops(l.id),
        selected: sel.contains(&l.id),
        listed: look.listed.contains(&l.id),
        nodes: look.editing_nodes == Some(l.id),
        faded: app.dimmed_by_preview(i),
    });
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
    let at = |id: OperationId| d.ops.iter().position(|o| o.id == id);
    let (preferred, solo) = (preferred.and_then(at), app.canvas.solo_op.map(at));
    let hover: Vec<usize> = (look.hover_op.into_iter())
        .chain(look.hover_ops.iter().copied())
        .filter_map(at)
        .collect();
    for o in own {
        outline(
            &mut tess,
            &mut mesh,
            view,
            d,
            th,
            look.dark,
            (preferred, solo, &hover),
            &o,
        );
    }
    mesh
}

/// The operation shown first, the only one shown (it may be gone), and those under the pointer.
type Shown<'a> = (Option<usize>, Option<Option<usize>>, &'a [usize]);

#[allow(clippy::too_many_arguments)] // where to draw and what decides the look, for one outline
fn outline(
    tess: &mut egui::epaint::Tessellator,
    mesh: &mut egui::Mesh,
    view: &View,
    d: &ProjectData,
    th: &crate::theme::Theme,
    dark: bool,
    (preferred, solo, hover): Shown,
    o: &Outline,
) {
    let l = o.shape;
    let to_s = |p: [f64; 2]| view.w2s(p);
    let first = preferred
        .filter(|k| o.ops.contains(k))
        .or(o.ops.first().copied());
    let layer = || {
        let layer = d.layers.iter().find(|x| x.id == d.layer_of(l))?;
        layer.rgb().map(|c| Color32::from_rgb(c[0], c[1], c[2]))
    };
    let col = match first {
        _ if o.selected => th.shape_selected(),
        Some(k) => op_color(k, dark),
        None => layer().unwrap_or(th.shape_idle()),
    };
    let solo_fade = match solo {
        Some(k) if !k.is_some_and(|k| o.ops.contains(&k)) => 0.12,
        _ => 1.0,
    };
    let hot_op = hover.iter().find(|k| o.ops.contains(k)).copied();
    let hot = hot_op.is_some() || o.listed;
    let col = match hot_op {
        Some(k) => op_color(k, dark),
        None if hot => th.accent(),
        None if o.faded => col.gamma_multiply(0.3 * solo_fade),
        None => col.gamma_multiply(solo_fade),
    };
    if shapes::is_point(l) {
        let Some(b) = shapes::bbox(l) else { return };
        let s = to_s([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        let st = Stroke::new(if o.selected { 2.5_f32 } else { 1.8_f32 }, col);
        for shape in point_mark(s, st) {
            tess.tessellate_shape(shape, mesh);
        }
        return;
    }
    let mut pts: Vec<Pos2> = shapes::iter_points(l).map(to_s).collect();
    if l.closed() {
        pts.extend(pts.first().copied());
    }
    let width = match () {
        () if hot || o.nodes => 3.0_f32,
        () if o.faded => 1.2,
        () if o.selected => 2.5,
        () => 1.8,
    };
    let stroke = Stroke::new(width, if o.nodes { th.accent() } else { col });
    tess.tessellate_path(&egui::epaint::PathShape::line(pts, stroke), mesh);
}

/// The mark of a drill point at `s`: a small circle with a cross through it.
pub(super) fn point_mark(s: Pos2, stroke: Stroke) -> [egui::Shape; 3] {
    let arm = |v: Vec2| egui::Shape::line_segment([s - v, s + v], stroke);
    [
        egui::Shape::circle_stroke(s, 4.0, stroke),
        arm(Vec2::new(8.0, 0.0)),
        arm(Vec2::new(0.0, 8.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plug of an inlay has the colour of its plug operation in a group too, where the pocket's operation is on it as well.
    #[test]
    fn a_grouped_plug_keeps_its_colour() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None)];
        patiocnc_core::ids::normalize(&mut d);
        let pocket = Selection::from([d.loops[0].id]);
        shapes::linked::add_inlay(&mut d, &pocket, None).unwrap();
        // both on a layer that the pocket cuts whole
        let first = patiocnc_core::ids::LayerId::FIRST;
        d.ops[0].p.layers = vec![first];
        let loose = cut_by(&d);
        let mut colours: Vec<_> = loose.values().cloned().collect();
        colours.sort();
        assert_eq!(colours, [[0], [1]]);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        patiocnc_core::parts::make_part(&mut d, &all, "G").unwrap();
        assert!(d.loops.is_empty());
        assert_eq!(cut_by(&d), loose);
    }
}
