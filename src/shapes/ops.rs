//! Holding tabs, reference repair, shape deletion, group copying, and operation assignment/lifecycle.

use crate::i18n::tr;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::*;
use crate::opkind::OpKind;
use crate::selection::Selection;

use super::edit::{mirror_x, translate};
use super::query::{bbox, bbox_many, nearest_on_loop};
use super::S;

/// Anchors a point on the shape whose id is `id` as a tab (position relative to the shape's bounding box).
pub fn tab_anchor(loops: &[LoopData], id: ObjectId, p: [f64; 2]) -> Option<TabPt> {
    let b = bbox(loops.iter().find(|l| l.id == id)?)?;
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    Some(TabPt {
        s: id,
        u: if w > 1e-9 { (p[0] - b[0]) / w } else { 0.5 },
        v: if h > 1e-9 { (p[1] - b[1]) / h } else { 0.5 },
    })
}

/// Where a tab sits now: the point on its shape's outline (and the outline direction there).
/// `None` when the shape is gone, is not a closed shape of operation `op`, or has no outline.
pub fn tab_resolve(loops: &[LoopData], op: OperationId, t: &TabPt) -> Option<([f64; 2], [f64; 2])> {
    let l = loops
        .iter()
        .find(|l| l.id == t.s)
        .filter(|l| l.uses_operation(op) && l.closed())?;
    let b = bbox(l)?;
    let target = [b[0] + t.u * (b[2] - b[0]), b[1] + t.v * (b[3] - b[1])];
    nearest_on_loop(l, target).map(|(q, _, tang)| (q, tang))
}

/// Where the manual tabs on the shapes with the ids in `sel` sit now: (operation index, tab index, point).
/// Take this before rotating, so the tabs can follow the shapes.
pub fn tab_positions(
    loops: &[LoopData],
    ops: &[Operation],
    sel: &Selection,
) -> Vec<(usize, usize, [f64; 2])> {
    let mut v = vec![];
    for (oi, o) in ops.iter().enumerate() {
        let Some(tp) = &o.p.tab_pts else { continue };
        for (ti, t) in tp.iter().enumerate() {
            if !sel.contains(&t.s) {
                continue;
            }
            if let Some((p, _)) = tab_resolve(loops, o.id, t) {
                v.push((oi, ti, p));
            }
        }
    }
    v
}

/// Makes every reference inside a project point at something that exists: a shape of an operation that is gone belongs to none, hidden
/// and active operations that are gone are forgotten, and tabs on shapes that are gone are dropped. Run on load and by structural
/// commands, not after undo and redo (`Document::step` replays the recorded changes; the journal refuses a step that would dangle).
/// Generator records that no longer hold are dropped (`model::generated::repair`): the set is detached.
pub fn repair_refs(d: &mut ProjectData) {
    let ids: Vec<OperationId> = d.ops.iter().map(|o| o.id).collect();
    for l in &mut d.loops {
        l.ops.retain(|id| id.get() != 0 && ids.contains(id));
        l.ops.sort_unstable();
        l.ops.dedup();
    }
    d.hidden_ops.retain(|h| ids.contains(h));
    if d.act.is_some_and(|id| !ids.contains(&id)) {
        d.act = ids.first().copied();
    }
    let live: std::collections::HashMap<ObjectId, &LoopData> =
        d.loops.iter().map(|l| (l.id, l)).collect();
    for o in d.ops.iter_mut() {
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        v.retain(|t| t.s.is_real() && live.get(&t.s).is_some_and(|l| l.uses_operation(o.id)));
    }
    crate::parts::repair_refs(d, &ids);
    crate::arrays::prune(d);
    repair_layer_refs(d);
    crate::model::generated::repair(d);
}

/// Layer references point at layers that exist: a shape (top-level or in a Part) on a layer that is gone is on the first layer, an
/// operation stops cutting a layer that is gone, and the active layer falls back to the first one. A shape on a missing layer already
/// counted as on the first layer; without this a later layer that got the same id (`add_layer` takes the highest id + 1) would take
/// those shapes and be cut by those operations.
fn repair_layer_refs(d: &mut ProjectData) {
    let live: Vec<LayerId> = std::iter::once(LayerId::FIRST)
        .chain(d.layers.iter().map(|l| l.id))
        .collect();
    for l in d
        .loops
        .iter_mut()
        .chain(d.parts.iter_mut().flat_map(|p| p.loops.iter_mut()))
    {
        if l.lay.is_some_and(|id| !live.contains(&id)) {
            l.lay = None;
        }
    }
    for o in &mut d.ops {
        o.p.layers.retain(|id| live.contains(id));
    }
    if !live.contains(&d.active_layer) {
        d.active_layer = LayerId::FIRST;
    }
}

/// Removes the shapes whose ids are in `sel` and the manual tabs anchored to them (a tab names its shape, so there is nothing to
/// renumber); returns the removed shapes' ids. Live arrays whose originals are all gone are forgotten with them.
pub fn delete_shapes(d: &mut ProjectData, sel: &Selection) -> Vec<ObjectId> {
    // a selection names ids, so shapes sharing an id (or still at 0) must get unique ids first: otherwise removing by id
    // would take a shape nobody selected with it
    let repeat = d
        .loops
        .iter()
        .enumerate()
        .any(|(i, l)| !l.id.is_real() || d.loops[..i].iter().any(|p| p.id == l.id));
    if repeat && !sel.is_empty() {
        crate::ids::normalize(d);
    }
    let pos = crate::ids::positions(d, sel);
    let gone: Vec<ObjectId> = pos.iter().map(|&i| d.loops[i].id).collect();
    let mut groups: Vec<i64> = pos.iter().filter_map(|&i| d.loops[i].grp).collect();
    for &i in pos.iter().rev() {
        d.loops.remove(i);
    }
    // an imported drawing or a text left without shapes is forgotten with its last one
    groups.retain(|g| !d.loops.iter().any(|l| l.grp == Some(*g)));
    d.groups.retain(|g| !groups.contains(&g.id));
    tabs_drop(&mut d.ops, &gone);
    crate::arrays::prune(d);
    gone
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    use crate::shapes::*;

    fn two_rects(first_id: u64, second_id: u64) -> ProjectData {
        let mut d = blank_project().data;
        d.loops = vec![
            new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None),
            new_rect([20.0, 0.0], [30.0, 10.0], 0.0, None),
        ];
        d.loops[0].id = ObjectId::from_wire(first_id);
        d.loops[1].id = ObjectId::from_wire(second_id);
        d.sid = first_id.max(second_id);
        d
    }

    #[test]
    fn deleting_by_id_leaves_shapes_with_another_id() {
        let mut d = two_rects(7, 9);
        let gone = delete_shapes(&mut d, &[7].into_iter().map(ObjectId::from_wire).collect());
        assert_eq!(gone, vec![ObjectId::from_wire(7)]);
        assert_eq!(
            d.loops.iter().map(|l| l.id.get()).collect::<Vec<_>>(),
            vec![9],
            "the other shape stays"
        );
    }

    #[test]
    fn deleting_by_a_shared_id_removes_only_the_first_shape() {
        let mut d = two_rects(5, 5);
        let sel: Selection = [5].into_iter().map(ObjectId::from_wire).collect();
        let gone = delete_shapes(&mut d, &sel);
        assert_eq!(
            gone,
            vec![ObjectId::from_wire(5)],
            "exactly the first shape, which keeps the shared id"
        );
        assert_eq!(d.loops.len(), 1, "the second shape is left");
        assert_ne!(d.loops[0].id.get(), 5, "the survivor was given a fresh id");
        let b = bbox(&d.loops[0]).unwrap();
        assert!(
            (b[0] - 20.0).abs() < 1e-9,
            "the second rect survived: {b:?}"
        );
    }
}

/// Drops the manual tabs anchored to any of the shapes with the ids in `gone`.
pub fn tabs_drop(ops: &mut [Operation], gone: &[ObjectId]) {
    for o in ops.iter_mut() {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| !gone.contains(&t.s));
        }
    }
}

/// Copies the tabs of shape `from` to its duplicate `to`.
pub fn tabs_copy(ops: &mut [Operation], from: ObjectId, to: ObjectId) {
    for o in ops.iter_mut() {
        if let Some(v) = o.p.tab_pts.as_mut() {
            let extra: Vec<TabPt> = v
                .iter()
                .filter(|t| t.s == from)
                .map(|t| TabPt { s: to, ..*t })
                .collect();
            v.extend(extra);
        }
    }
}

/// Starting tabs for manual placement, anchored to their shapes: like `auto_tab_points`.
pub fn auto_tabs(loops: &[LoopData], op: OperationId, n: usize) -> Vec<TabPt> {
    let mut out = Vec::new();
    for l in loops
        .iter()
        .filter(|l| l.uses_operation(op) && l.closed() && l.pts.len() / 2 > 2)
    {
        for p in auto_tab_points(std::slice::from_ref(l), op, n) {
            if let Some(t) = tab_anchor(loops, l.id, p) {
                out.push(t);
            }
        }
    }
    out
}

/// Starting tabs for manual placement: `n` evenly spaced points along every closed outline of operation `op`.
pub fn auto_tab_points(loops: &[LoopData], op: OperationId, n: usize) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for l in loops
        .iter()
        .filter(|l| l.uses_operation(op) && l.closed() && l.pts.len() / 2 > 2)
    {
        let mut pts: Vec<[f64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
            .collect();
        pts.push(pts[0]);
        let mut cum = vec![0.0];
        for i in 1..pts.len() {
            let d = (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]);
            cum.push(cum[i - 1] + d);
        }
        let total = cum[cum.len() - 1];
        if total <= 0.0 || n == 0 {
            continue;
        }
        for q in 0..n {
            let s = (q as f64 + 0.5) * total / n as f64;
            let i = cum.partition_point(|&c| c < s).clamp(1, pts.len() - 1);
            let f = if cum[i] > cum[i - 1] {
                (s - cum[i - 1]) / (cum[i] - cum[i - 1])
            } else {
                0.0
            };
            out.push([
                pts[i - 1][0] + (pts[i][0] - pts[i - 1][0]) * f,
                pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * f,
            ]);
        }
    }
    out
}

pub fn default_op_params(tool: &str) -> OpParams {
    OpParams {
        kind: OpKind::Outside,
        dir: "climb".into(),
        depth: 3.0,
        ramp: true,
        tool: tool.into(),
        tabs: false,
        air: false,
        surf: false,
        rest: None,
        tab_n: Some(4.0),
        tab_w: Some(5.0),
        tab_h: Some(2.0),
        tab_pts: None,
        pass_depth: None,
        lead: None,
        cslow: None,
        corners: None,
        tool2: None,
        flat: None,
        flat_pass: None,
        flat_stock: None,
        flat_cusp: None,
        fit: None,
        piece: None,
        d_man: false,
        r_off: false,
        f_off: false,
        r_leave: None,
        r_so: None,
        f_so: None,
        d_so: None,
        f_dir: None,
        w_leave: None,
        f_pass: None,
        helix: false,
        helix_d: None,
        helix_a: None,
        adaptive: false,
        adaptive_so: None,
        troch: false,
        troch_so: None,
        pause: None,
        custom: None,
        custom2: None,
        lift: None,
        hatch: None,
        join: None,
        repeat: None,
        dwell: None,
        preset: None,
        layers: vec![],
        flute: None,
        side: None,
        overrun: None,
    }
}

/// Adds `f`'s shapes to the project and gives each a fresh id (`ids::normalize`), so shapes made at once are not left sharing id 0.
pub fn with_fresh_ids(d: &mut ProjectData, f: impl FnOnce(&mut ProjectData)) {
    f(d);
    crate::ids::normalize(d);
}

// ---------------------------------------------------------------- adding operations

/// Why an operation of this kind cannot be made with the tools in the project: Draw needs a pen, everything else a cutter.
/// `None` when the right kind of tool is there.
pub fn tool_missing(d: &ProjectData, kind: OpKind) -> Option<&'static str> {
    let pens = d.tools.iter().filter(|t| t.shape == "pen").count();
    if kind == OpKind::Draw {
        if pens == 0 {
            return Some(tr("There is no pen in the tool list. Add one in Manage tools, or switch to a library that has pens (File → Tool library)."));
        }
    } else if kind == OpKind::Bore {
        if !d.tools.iter().any(|t| kind.tool_fits(t)) {
            return Some(tr("There is no flat end mill in the tool list, and Bore needs one. Add one in Manage tools, or use Drill or Pocket."));
        }
    } else if kind == OpKind::Chamfer {
        if !d.tools.iter().any(|t| kind.tool_fits(t)) {
            return Some(tr("There is no V-bit in the tool list, and Chamfer needs one. Add one in Manage tools."));
        }
    } else if pens == d.tools.len() {
        return Some(tr("The tool list has only pens, and a pen can only draw. Use Draw for it, or switch to a library with cutters (File → Tool library)."));
    }
    None
}

/// (see add_operation below) The Profile, Pocket, V-carve, Drill, Inlay and 3D relief buttons: a new operation (inheriting the settings of the
/// last one) that references the selected shapes. Existing references stay. Returns their previous operation ids
/// so the caller can explain that the geometry is shared.
/// The tool a new Photo V-carve starts with: the V-bit or engraving bit with the narrowest angle (the finest lines).
pub fn photo_tool(tools: &[Tool]) -> Option<&Tool> {
    let cone = |t: &&Tool| ["vbit", "engrave", "taper"].contains(&t.shape.as_str());
    tools
        .iter()
        .filter(cone)
        .min_by(|a, b| a.angle.total_cmp(&b.angle))
}

pub fn add_operation(
    d: &mut ProjectData,
    sel: &Selection,
    kind: OpKind,
) -> Option<Vec<OperationId>> {
    if kind == OpKind::Inlay {
        add_inlay(d, sel);
        return None;
    }
    let p = new_op_params(d, kind);
    let id = d.new_operation_id();
    d.ops.push(Operation {
        name: String::new(),
        id,
        p,
    });
    let from = link_new_operation(d, sel, id, kind);
    if kind != OpKind::Relief && kind != OpKind::Photo {
        for i in crate::ids::positions(d, sel) {
            d.loops[i].add_operation(id);
        }
        let features = crate::parts::feature_ids(d, sel);
        for l in d
            .parts
            .iter_mut()
            .flat_map(|p| p.loops.iter_mut())
            .filter(|l| features.contains(&l.id))
        {
            l.add_operation(id);
        }
    }
    d.act = Some(id);
    Some(from)
}

/// The operations the shapes `sel` were already cut by, which a new operation `id` of `kind` joins (none for Relief and
/// Photo, which cut no shapes). What [`add_operation`] returns.
pub fn link_new_operation(
    d: &ProjectData,
    sel: &Selection,
    id: OperationId,
    kind: OpKind,
) -> Vec<OperationId> {
    if kind == OpKind::Relief || kind == OpKind::Photo {
        return Vec::new();
    }
    let picked = crate::ids::positions(d, sel);
    let features = crate::parts::feature_ids(d, sel);
    picked
        .iter()
        .filter_map(|&i| d.loops.get(i))
        .chain(
            d.parts
                .iter()
                .flat_map(|p| p.loops.iter())
                .filter(|l| features.contains(&l.id)),
        )
        .flat_map(|l| l.ops.iter().copied())
        .filter(|&o| o != id)
        .collect()
}

/// The settings of a new operation of `kind` (not Inlay): the last operation's, without what belongs to it alone, with a
/// tool and depth that suit the kind.
pub fn new_op_params(d: &ProjectData, kind: OpKind) -> OpParams {
    let base = d.ops.last().map(|o| o.p.clone());
    let mut p = base
        .unwrap_or_else(|| default_op_params(d.tools.first().map(|t| t.id.as_str()).unwrap_or("")));
    p.pause = None;
    // a new operation is not the preset the last one came from
    p.preset = None;
    // nor does it cut the layers the last one cuts
    p.layers.clear();
    let base_was_draw = p.kind == OpKind::Draw;
    let base_kind = p.kind;
    p.kind = match kind {
        OpKind::Relief
        | OpKind::Photo
        | OpKind::Pocket
        | OpKind::VCarve
        | OpKind::Drill
        | OpKind::Bore
        | OpKind::Chamfer
        | OpKind::Draw
        | OpKind::Flute => kind,
        _ => {
            if p.kind.is_profile() {
                p.kind
            } else {
                OpKind::Outside
            }
        }
    };
    // a pen only draws and a cutter only cuts: the new operation starts with the right kind of tool, and without what belongs to the other
    let is_pen = |id: &str| d.tools.iter().any(|t| t.id == id && t.shape == "pen");
    if kind == OpKind::Draw {
        if !is_pen(&p.tool) {
            if let Some(t) = d.tools.iter().find(|t| t.shape == "pen") {
                p.tool = t.id.clone();
            }
        }
        p.depth = 0.0;
        p.tabs = false;
        p.lead = None;
        p.tool2 = None;
        p.custom = None;
        p.custom2 = None;
        p.pass_depth = None;
        p.air = false;
    } else if is_pen(&p.tool) || base_was_draw {
        if let Some(t) = d.tools.iter().find(|t| t.shape != "pen") {
            p.tool = t.id.clone();
        }
        p.depth = 3.0;
        p.lift = None;
    }
    // a through-cut is not carried into another kind: a pocket after an outline would cut through the board (U0 audit P0-1)
    let same_family = p.kind == base_kind || (p.kind.is_profile() && base_kind.is_profile());
    if !same_family && d.stock.t > 0.0 && p.depth >= d.stock.t - 1e-9 {
        p.depth = default_op_params("").depth.min(d.stock.t / 2.0);
        p.pass_depth = None;
    }
    if kind == OpKind::Relief {
        // a ball nose to finish, a flat end mill to rough, and the model's height as the depth
        if let Some(t) = d.tools.iter().find(|t| t.shape == "ball") {
            p.tool = t.id.clone();
        }
        p.tool2 = d
            .tools
            .iter()
            .filter(|t| t.shape == "flat")
            .min_by(|a, b| (a.dia - 6.0).abs().total_cmp(&(b.dia - 6.0).abs()))
            .map(|t| t.id.clone());
        p.pass_depth = Some(2.0);
        p.tabs = false;
        p.lead = None;
    }
    if kind == OpKind::VCarve {
        if let Some(t) = d
            .tools
            .iter()
            .find(|t| ["vbit", "engrave", "taper"].contains(&t.shape.as_str()))
        {
            p.tool = t.id.clone();
        }
    }
    if kind == OpKind::Bore {
        // a cutter that is its full diameter at the tip, and nothing that belongs to a profile or a pocket
        if !d.tools.iter().any(|t| t.id == p.tool && kind.tool_fits(t)) {
            if let Some(t) = d.tools.iter().find(|t| kind.tool_fits(t)) {
                p.tool = t.id.clone();
            }
        }
        p.tabs = false;
        p.lead = None;
        p.tool2 = None;
        p.rest = None;
        p.flat = None;
        p.helix = false;
    }
    if kind == OpKind::Chamfer {
        // a cone tool, the widest angle there is (a 90° V-bit cuts the usual 45° chamfer); a 1 mm chamfer on the outside, its overrun
        // automatic, and nothing that belongs to a profile or a pocket
        if !d.tools.iter().any(|t| t.id == p.tool && kind.tool_fits(t)) {
            if let Some(t) = d
                .tools
                .iter()
                .filter(|t| kind.tool_fits(t))
                .max_by(|a, b| a.angle.total_cmp(&b.angle))
            {
                p.tool = t.id.clone();
            }
        }
        if base_kind != OpKind::Chamfer {
            p.depth = 1.0;
            p.pass_depth = None;
            p.side = None;
            p.overrun = None;
        }
        p.tabs = false;
        p.lead = None;
        p.tool2 = None;
        p.rest = None;
        p.flat = None;
        p.helix = false;
        p.w_leave = None;
        p.corners = None;
    }
    if kind == OpKind::Flute {
        // a V-bit or a ball nose shapes a flute; the default flute tapers in and out smoothly
        let pick = d.tools.iter().find(|t| t.shape == "ball").or_else(|| {
            d.tools
                .iter()
                .find(|t| ["vbit", "engrave", "taper"].contains(&t.shape.as_str()))
        });
        if let Some(t) = pick {
            p.tool = t.id.clone();
        }
        p.tabs = false;
        p.lead = None;
        p.tool2 = None;
        p.rest = None;
        p.flat = None;
        p.helix = false;
        if p.flute.is_none() {
            p.flute = Some(crate::flute::Flute::default());
        }
    }
    if kind == OpKind::Photo {
        // the narrowest V-bit makes the finest lines; a depth that gives lines about a millimetre apart
        if let Some(t) = photo_tool(&d.tools) {
            p.tool = t.id.clone();
        }
        p.depth = 1.5;
        p.pass_depth = None;
        p.tabs = false;
        p.lead = None;
        p.tool2 = None;
        p.rest = None;
        p.flat = None;
        p.flat_pass = None;
        p.flat_stock = None;
        p.flat_cusp = None;
        p.d_man = false;
        p.r_off = false;
        p.f_off = false;
        p.f_so = None;
        p.f_dir = None;
        p.custom2 = None;
    }
    p
}

/// The Inlay button: a pocket operation for the selected shapes and a plug operation for a mirrored copy
/// of them, placed to the right of the selection.
pub fn add_inlay(d: &mut ProjectData, sel: &Selection) {
    let is_cone = |t: &&Tool| ["vbit", "engrave", "taper"].contains(&t.shape.as_str());
    let vbit = d
        .tools
        .iter()
        .find(|t| is_cone(t) && t.angle == 60.0)
        .or_else(|| d.tools.iter().find(is_cone))
        .or(d.tools.first())
        .map(|t| t.id.clone())
        .unwrap_or_default();
    let flats: Vec<&Tool> = d.tools.iter().filter(|t| t.shape == "flat").collect();
    let flat = flats
        .iter()
        .find(|t| t.dia <= 3.5)
        .or(flats.first())
        .map(|t| t.id.clone());
    let mut base = default_op_params(&vbit);
    base.kind = OpKind::Inlay;
    base.depth = 3.0;
    base.tool2 = flat;
    let mut plug = base.clone();
    plug.kind = OpKind::Plug;
    plug.fit = Some(0.05);
    let first = d.new_operation_id();
    let plug_id = d.new_operation_id();
    d.ops.push(Operation {
        name: String::new(),
        id: first,
        p: base,
    });
    d.ops.push(Operation {
        name: String::new(),
        id: plug_id,
        p: plug,
    });
    d.act = Some(first);
    let picked: Vec<usize> = crate::ids::positions(d, sel);
    for &i in &picked {
        d.loops[i].add_operation(first);
    }
    // a shape of a Part (with one instance that is cut: `why::add_operation` refuses more) gets the pocket in the Part
    for l in d
        .parts
        .iter_mut()
        .flat_map(|p| p.loops.iter_mut())
        .filter(|l| sel.contains(&l.id))
    {
        l.add_operation(first);
    }
    let pocket = pocket_shapes(d, first);
    if let Some(b) = bbox_many(pocket.iter()) {
        let (cx, w) = ((b[0] + b[2]) / 2.0, b[2] - b[0]);
        let copies: Vec<LoopData> = pocket
            .into_iter()
            .filter(|l| l.closed())
            .map(|mut l| {
                mirror_x(&mut l, cx);
                translate(&mut l, w + 10.0, 0.0);
                l.set_operation(Some(plug_id));
                l
            })
            .collect();
        with_fresh_ids(d, |d| d.loops.extend(copies));
    }
}

/// The shapes of operation `op` as they are cut (`expand::for_cutting`), in drawing order: the top-level ones and those of the Part
/// instances that are cut, but not the copies of live arrays (an inlay has one placement).
fn pocket_shapes(d: &ProjectData, op: OperationId) -> Vec<LoopData> {
    let e = crate::expand::for_cutting(d);
    e.as_ref()
        .loops
        .iter()
        .zip(&e.provenance)
        .filter(|(l, r)| r.cell.is_none() && l.uses_operation(op))
        .map(|(l, _)| l.clone())
        .collect()
}

/// Moves an inlay's plug between "beside the pocket on the main stock" (`piece` = None) and "on a separate piece of stock".
/// The plug's shapes are made again from the pocket's closed shapes, mirrored: beside the selection (10 mm to the right) on the
/// main stock, or at the pocket's own place on the piece. The plug operation gets or loses its piece.
/// Shapes are removed and added, so indices of later shapes change; the caller fixes the selection.
pub fn put_plug_on_piece(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    piece: Option<crate::model::PlugPiece>,
) {
    if super::linked::move_plug(d, pocket_id, plug_id, &piece) {
        return;
    }
    // by place in the list: shapes made in code can still share id 0, and an unrelated shape must not go with them
    let gone_pos: Vec<usize> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| l.uses_operation(plug_id) && l.ops.len() == 1)
        .map(|(i, _)| i)
        .collect();
    let gone: Vec<u64> = gone_pos.iter().map(|&i| d.loops[i].id.get()).collect();
    for l in &mut d.loops {
        l.remove_operation(plug_id);
    }
    for &i in gone_pos.iter().rev() {
        d.loops.remove(i);
    }
    for o in &mut d.ops {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| !gone.contains(&t.s.get()));
        }
    }
    // the pocket as it is cut: its top-level shapes, or those of the one Part instance that is cut
    let pocket = pocket_shapes(d, pocket_id);
    if let Some(b) = bbox_many(pocket.iter()) {
        let (cx, w) = ((b[0] + b[2]) / 2.0, b[2] - b[0]);
        let (dx, dy) = match &piece {
            Some(pc) => (pc.x, pc.y),
            None => (w + 10.0, 0.0),
        };
        let copies: Vec<LoopData> = pocket
            .into_iter()
            .filter(|l| l.closed())
            .map(|mut l| {
                mirror_x(&mut l, cx);
                translate(&mut l, dx, dy);
                l.set_operation(Some(plug_id));
                l
            })
            .collect();
        with_fresh_ids(d, |d| d.loops.extend(copies));
    }
    if let Some(o) = d.ops.iter_mut().find(|o| o.id == plug_id) {
        o.p.piece = piece;
    }
}

/// Adds references from operation `op` to selected geometry. None clears all references. Returns how many shapes changed.
pub fn assign_to_op(loops: &mut [LoopData], sel: &Selection, op: Option<OperationId>) -> usize {
    let picked: Vec<usize> = loops
        .iter()
        .enumerate()
        .filter(|(_, l)| sel.contains(&l.id))
        .map(|(i, _)| i)
        .collect();
    let mut n = 0;
    for k in picked {
        let l = &mut loops[k];
        if let Some(id) = op {
            n += usize::from(l.add_operation(id));
        } else if !l.ops.is_empty() {
            l.ops.clear();
            n += 1;
        }
    }
    n
}

/// Hands out group numbers for copies of grouped shapes: all copies made from one group in one go share a new group,
/// so a copy of a group is a group of its own and never joins the original.
pub struct GroupCopies {
    next: i64,
    map: std::collections::HashMap<i64, i64>,
}

impl GroupCopies {
    pub fn new(loops: &[LoopData]) -> Self {
        GroupCopies {
            next: loops.iter().filter_map(|l| l.ug).max().unwrap_or(0) + 1,
            map: Default::default(),
        }
    }
    /// A group number nobody uses yet.
    pub fn fresh(&mut self) -> i64 {
        let n = self.next;
        self.next += 1;
        n
    }
    /// Call before each batch of copies (each step of an array).
    pub fn next_batch(&mut self) {
        self.map.clear();
    }
    pub fn apply(&mut self, l: &mut LoopData) {
        // a copy gets a fresh id of its own and is not an original of its original's live array
        l.id = ObjectId::NONE;
        l.arr = None;
        if let Some(g) = l.ug {
            let next = &mut self.next;
            l.ug = Some(*self.map.entry(g).or_insert_with(|| {
                let n = *next;
                *next += 1;
                n
            }));
        }
    }
}

/// A copy of a placed text's group, for the copy of its letters: same words and settings, a new number, not locked.
/// `None` when `old` is not a text (a copy of an imported drawing is just loose shapes). The copy does not follow the
/// shape the original text follows (it stands elsewhere): it keeps the outline it was set along, as a text made before Ext
/// 5g does, and no generator record.
pub fn copy_text_group(d: &mut ProjectData, old: i64) -> Option<i64> {
    let mut g = d
        .groups
        .iter()
        .find(|g| g.id == old && g.text.is_some())?
        .clone();
    if let Some(t) = g.text.as_mut() {
        t.path_src = None;
    }
    let id = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    d.groups.push(crate::model::ShapeGroup {
        id,
        locked: false,
        generated: None,
        ..g
    });
    Some(id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    Add,
    Remove,
    Replace,
}

/// Change only this operation's references to shared geometry; other operations are untouched.
pub fn edit_operation_shapes(
    d: &mut crate::model::ProjectData,
    sel: &Selection,
    op: OperationId,
    how: Membership,
) -> bool {
    if !d.ops.iter().any(|o| o.id == op) {
        return false;
    }
    let picked: std::collections::BTreeSet<usize> =
        crate::ids::positions(d, sel).into_iter().collect();
    let mut changed = false;
    for (i, l) in d.loops.iter_mut().enumerate() {
        changed |= match how {
            Membership::Add if picked.contains(&i) => l.add_operation(op),
            Membership::Remove if picked.contains(&i) => l.remove_operation(op),
            Membership::Replace if picked.contains(&i) => l.add_operation(op),
            Membership::Replace => l.remove_operation(op),
            _ => false,
        };
    }
    // the features of placed Parts: the Part shapes in `sel`, and every shape of a selected instance's Part
    let features = crate::parts::feature_ids(d, sel);
    for l in d.parts.iter_mut().flat_map(|p| p.loops.iter_mut()) {
        changed |= match how {
            Membership::Add if features.contains(&l.id) => l.add_operation(op),
            Membership::Remove if features.contains(&l.id) => l.remove_operation(op),
            Membership::Replace if features.contains(&l.id) => l.add_operation(op),
            Membership::Replace => l.remove_operation(op),
            _ => false,
        };
    }
    if changed {
        for o in d.ops.iter_mut().filter(|o| o.id == op) {
            if let Some(tabs) = &mut o.p.tab_pts {
                tabs.retain(|t| {
                    d.loops
                        .iter()
                        .any(|l| l.id == t.s && l.uses_operation(o.id))
                });
            }
        }
        for p in &mut d.parts {
            let ls = &p.loops;
            p.tabs
                .retain(|t| t.op != op || ls.iter().any(|l| l.id == t.s && l.uses_operation(op)));
        }
        d.act = Some(op);
    }
    changed
}

pub fn remove_operation(d: &mut ProjectData, id: OperationId) -> bool {
    let Some(index) = d.ops.iter().position(|o| o.id == id) else {
        return false;
    };
    d.ops.remove(index);
    for l in &mut d.loops {
        l.remove_operation(id);
    }
    d.hidden_ops.retain(|&o| o != id);
    if d.act == Some(id) {
        d.act = d.ops.get(index.saturating_sub(1)).map(|o| o.id);
    }
    true
}

/// Restrict a generated sub-job to chosen operations, dropping the tabs of the shapes that go with the removed operations.
/// The operation list stays intact so move/source-map operation numbers remain stable.
pub fn retain_operation_geometry(d: &mut ProjectData, keep: &[OperationId], keep_unassigned: bool) {
    // shapes are dropped by their place in the list: shapes made in code can still share id 0, so an id says nothing here
    let mut removed = Vec::new();
    for (i, l) in d.loops.iter_mut().enumerate() {
        let unassigned = l.ops.is_empty();
        l.ops.retain(|id| keep.contains(id));
        if l.ops.is_empty() && !(keep_unassigned && unassigned) {
            removed.push(i);
        }
    }
    for &i in removed.iter().rev() {
        d.loops.remove(i);
    }
    // tabs stay only when their shape is still there and still uses the operation
    for op in &mut d.ops {
        if let Some(tabs) = &mut op.p.tab_pts {
            tabs.retain(|t| {
                d.loops
                    .iter()
                    .any(|l| l.id == t.s && l.uses_operation(op.id))
            });
        }
    }
}

/// Where operation `id` is and where dropping it into insertion slot `slot` of the list puts it; `None` when that is
/// where it is already (or there is no such operation).
pub fn reorder_target(d: &ProjectData, id: OperationId, slot: usize) -> Option<(usize, usize)> {
    let from = d.ops.iter().position(|o| o.id == id)?;
    let slot = slot.min(d.ops.len());
    let to = slot.saturating_sub(usize::from(slot > from));
    (from != to).then_some((from, to))
}

/// Move an operation into an insertion slot in the original list. References use stable IDs.
pub fn reorder_operation(d: &mut ProjectData, id: OperationId, slot: usize) -> bool {
    let Some((from, to)) = reorder_target(d, id, slot) else {
        return false;
    };
    let op = d.ops.remove(from);
    d.ops.insert(to, op);
    true
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tab_tests {
    use super::*;
    use crate::shapes::*;

    #[test]
    fn auto_points_lie_on_the_outline_and_are_spread() {
        let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
        let pts = auto_tab_points(
            std::slice::from_ref(&l),
            OperationId::from_wire(1).unwrap(),
            4,
        );
        assert_eq!(pts.len(), 4);
        for p in &pts {
            assert!(nearest_on_loop(&l, *p).unwrap().1 < 1e-6);
        }
        assert!((pts[0][0] - pts[1][0]).abs() + (pts[0][1] - pts[1][1]).abs() > 10.0);
    }

    #[test]
    fn nearest_point_and_tangent() {
        let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
        let (q, d, t) = nearest_on_loop(&l, [40.0, -3.0]).unwrap();
        assert!((q[1]).abs() < 1e-9 && (q[0] - 40.0).abs() < 1e-9 && (d - 3.0).abs() < 1e-9);
        assert!(t[1].abs() < 1e-9);
    }
}

#[cfg(test)]
mod group_copy_tests {
    use super::*;
    use crate::shapes::*;
    #[test]
    fn selected_shapes_gain_an_operation_reference() {
        let mut a = new_rect([0.0, 0.0], [5.0, 5.0], 0.0, OperationId::from_wire(4));
        let mut b = new_rect([10.0, 0.0], [15.0, 5.0], 0.0, None);
        a.set_operation(OperationId::from_wire(4));
        a.id = ObjectId::from_wire(1);
        b.id = ObjectId::from_wire(2);
        let mut v = vec![a, b];
        let sel: Selection = [1, 2].into_iter().map(ObjectId::from_wire).collect();
        assert_eq!(assign_to_op(&mut v, &sel, OperationId::from_wire(7)), 2);
        assert!(v
            .iter()
            .all(|l| l.uses_operation(OperationId::from_wire(7).unwrap())));
        assert!(
            v[0].uses_operation(OperationId::from_wire(4).unwrap()),
            "adding keeps the previous reference"
        );
        assert_eq!(
            assign_to_op(&mut v, &sel, OperationId::from_wire(7)),
            0,
            "nothing left to add"
        );
        assert_eq!(
            assign_to_op(
                &mut v,
                &[9].into_iter().map(ObjectId::from_wire).collect(),
                OperationId::from_wire(7)
            ),
            0,
            "an unknown id is ignored"
        );
    }

    #[test]
    fn a_copied_text_gets_a_group_of_its_own() {
        let mut f = blank_project();
        let spec: crate::model::TextSpec = serde_json::from_str(
            r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#,
        )
        .unwrap();
        f.data.groups.push(crate::model::ShapeGroup {
            id: 4,
            name: "Text: ab".into(),
            locked: true,
            linked: None,
            generated: None,
            text: Some(spec),
        });
        f.data.groups.push(crate::model::ShapeGroup {
            id: 5,
            name: "file.dxf".into(),
            locked: false,
            linked: None,
            generated: None,
            text: None,
        });
        let id = copy_text_group(&mut f.data, 4).unwrap();
        assert_eq!(id, 6);
        let g = f.data.groups.iter().find(|g| g.id == 6).unwrap();
        assert!(g.text.is_some() && !g.locked && g.name == "Text: ab");
        assert!(
            copy_text_group(&mut f.data, 5).is_none(),
            "an imported drawing is not a text"
        );
        assert!(copy_text_group(&mut f.data, 99).is_none());
    }

    #[test]
    fn copies_of_a_group_make_a_new_group_each_time() {
        let mut a = new_rect([0.0, 0.0], [5.0, 5.0], 0.0, None);
        a.ug = Some(3);
        let mut b = new_rect([10.0, 0.0], [5.0, 5.0], 0.0, None);
        b.ug = Some(3);
        let loose = new_rect([20.0, 0.0], [5.0, 5.0], 0.0, None);
        let all = vec![a.clone(), b.clone(), loose.clone()];
        let mut gc = GroupCopies::new(&all);
        let (mut a1, mut b1, mut l1) = (a.clone(), b.clone(), loose.clone());
        gc.apply(&mut a1);
        gc.apply(&mut b1);
        gc.apply(&mut l1);
        assert_eq!(a1.ug, b1.ug);
        assert!(
            a1.ug.is_some() && a1.ug != Some(3),
            "the copy is a group of its own"
        );
        assert!(l1.ug.is_none());
        gc.next_batch();
        let mut a2 = a.clone();
        gc.apply(&mut a2);
        assert!(
            a2.ug != a1.ug && a2.ug != Some(3),
            "the next copy is another group"
        );
    }
}

#[cfg(test)]
mod add_operation_tests {
    use super::*;
    use crate::shapes::*;

    fn two_shapes() -> ProjectFile {
        let mut f = blank_project();
        f.data.loops.clear();
        f.data.loops.push(
            new_poly(
                &[[10.0, 10.0], [30.0, 10.0], [30.0, 20.0], [15.0, 30.0]],
                true,
                None,
            )
            .unwrap(),
        );
        f.data.loops.push(new_circle([50.0, 20.0], 5.0, None));
        // the ids follow the list order: [0] is [0].id and [1] is [1].id
        crate::ids::normalize(&mut f.data);
        f
    }

    fn ids(f: &ProjectFile) -> Selection {
        f.data.loops.iter().map(|l| l.id).collect()
    }

    #[test]
    fn a_new_operation_references_the_selected_shapes() {
        let mut f = two_shapes();
        let sel: Selection = [f.data.loops[0].id].into_iter().collect();
        let from = add_operation(&mut f.data, &sel, OpKind::Pocket).unwrap();
        assert!(from.is_empty()); // the shape had no operation before
        let op = f.data.ops.last().unwrap();
        assert_eq!(op.p.kind, OpKind::Pocket);
        assert_eq!(f.data.loops[0].first_operation(), Some(op.id));
        assert_eq!(f.data.loops[1].first_operation(), None); // the other shape is untouched
        assert_eq!(f.data.act, Some(op.id));
    }

    #[test]
    fn existing_operation_references_are_reported_when_reusing_shapes() {
        let mut f = two_shapes();
        let all: Selection = ids(&f);
        add_operation(&mut f.data, &all, OpKind::Outside);
        let first = f.data.ops[0].id;
        let from = add_operation(&mut f.data, &all, OpKind::Pocket).unwrap();
        assert_eq!(from, vec![first, first]);
        let second = f.data.ops[1].id;
        assert_ne!(first, second);
        assert!(f.data.loops.iter().all(|l| l.ops == vec![first, second]));
        assert_eq!(f.data.loops.len(), 2);
    }

    #[test]
    fn operation_ids_never_repeat() {
        let mut f = two_shapes();
        let sel: Selection = [f.data.loops[0].id].into_iter().collect();
        for _ in 0..3 {
            add_operation(&mut f.data, &sel, OpKind::Outside);
        }
        let mut ids: Vec<OperationId> = f.data.ops.iter().map(|o| o.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), f.data.ops.len());
    }

    #[test]
    fn a_relief_operation_leaves_the_shapes_alone_and_picks_a_ball_nose() {
        let mut f = two_shapes();
        let sel: Selection = [f.data.loops[0].id].into_iter().collect();
        let from = add_operation(&mut f.data, &sel, OpKind::Relief).unwrap();
        assert!(from.is_empty());
        assert_eq!(f.data.loops[0].first_operation(), None);
        let op = f.data.ops.last().unwrap();
        assert_eq!(op.p.kind, OpKind::Relief);
        assert!(
            f.data
                .tools
                .iter()
                .find(|t| t.id == op.p.tool)
                .is_some_and(|t| t.shape == "ball")
                || !f.data.tools.iter().any(|t| t.shape == "ball")
        );
        assert_eq!(op.p.pass_depth, Some(2.0));
    }

    #[test]
    fn a_bore_operation_picks_a_flat_end_mill_and_drops_what_a_profile_had() {
        let mut f = two_shapes();
        let sel: Selection = ids(&f);
        let d = &mut f.data;
        add_operation(d, &sel, OpKind::VCarve);
        let last = d.ops.last_mut().unwrap();
        (last.p.tabs, last.p.helix, last.p.lead) = (true, true, Some(2.0));
        assert!(add_operation(d, &sel, OpKind::Bore).is_some());
        let op = d.ops.last().unwrap();
        assert_eq!(op.p.kind, OpKind::Bore);
        let tool = d.tools.iter().find(|t| t.id == op.p.tool).unwrap();
        assert!(OpKind::Bore.tool_fits(tool), "{}", tool.shape);
        assert!(!op.p.tabs && !op.p.helix && op.p.lead.is_none());
        // without a cutter that is full width at its tip, the command refuses and says why
        assert!(tool_missing(d, OpKind::Bore).is_none());
        d.tools.retain(|t| !OpKind::Bore.tool_fits(t));
        assert!(tool_missing(d, OpKind::Bore).is_some_and(|m| m.contains("flat end mill")));
        assert!(tool_missing(d, OpKind::Pocket).is_none());
    }

    #[test]
    fn a_vcarve_operation_picks_a_cone_tool() {
        let mut f = two_shapes();
        let sel: Selection = [f.data.loops[0].id].into_iter().collect();
        add_operation(&mut f.data, &sel, OpKind::VCarve);
        let op = f.data.ops.last().unwrap();
        assert!(f
            .data
            .tools
            .iter()
            .find(|t| t.id == op.p.tool)
            .is_some_and(|t| ["vbit", "engrave", "taper"].contains(&t.shape.as_str())));
    }

    #[test]
    fn the_inlay_button_makes_a_pocket_and_a_mirrored_plug_beside_it() {
        let mut f = two_shapes();
        let sel: Selection = ids(&f);
        let d = &mut f.data;
        assert!(add_operation(d, &sel, OpKind::Inlay).is_none());
        assert_eq!(d.ops.len(), 2);
        assert_eq!(
            (d.ops[0].p.kind.as_str(), d.ops[1].p.kind.as_str()),
            ("inlay", "plug")
        );
        assert_eq!(d.ops[0].p.depth, 3.0);
        assert_eq!(d.ops[1].p.fit, Some(0.05));
        let vb = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
        assert!(vb.shape == "vbit" && vb.angle == 60.0);
        let fl = d
            .tools
            .iter()
            .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
            .unwrap();
        assert!(fl.shape == "flat" && fl.dia <= 3.5);
        assert_eq!(d.ops[1].p.tool2, d.ops[0].p.tool2);
        assert_eq!(d.loops.len(), 4);
        assert!(
            d.loops[0].first_operation() == Some(d.ops[0].id)
                && d.loops[1].first_operation() == Some(d.ops[0].id)
        );
        assert!(
            d.loops[2].first_operation() == Some(d.ops[1].id)
                && d.loops[3].first_operation() == Some(d.ops[1].id)
        );
        let b = bbox_many(d.loops[2..].iter()).unwrap();
        assert!(
            (b[0] - 65.0).abs() < 0.01 && (b[2] - 110.0).abs() < 0.01,
            "{b:?}"
        );
        let p = d.loops[2].path();
        assert!(
            p.iter()
                .any(|q| q[1] == 30_000 && (q[0] as f64 / 1000.0 - 105.0).abs() < 0.01),
            "{p:?}"
        );
    }

    #[test]
    fn a_tool_list_of_only_pens_or_only_cutters_cannot_make_the_other_operations() {
        let mut d = blank_project().data;
        assert!(tool_missing(&d, OpKind::Outside).is_none());
        assert!(
            tool_missing(&d, OpKind::Draw).is_some(),
            "a cutter-only list has no pen"
        );
        let mut pen = d.tools[0].clone();
        pen.shape = "pen".into();
        assert!(tool_missing(
            &{
                let mut e = d.clone();
                e.tools = vec![pen.clone()];
                e
            },
            OpKind::Pocket
        )
        .unwrap()
        .contains("only pens"));
        assert!(tool_missing(
            &{
                let mut e = d.clone();
                e.tools = vec![pen.clone()];
                e
            },
            OpKind::Draw
        )
        .is_none());
        d.tools.push(pen);
        assert!(
            tool_missing(&d, OpKind::Draw).is_none() && tool_missing(&d, OpKind::Outside).is_none()
        );
    }
}

#[cfg(test)]
mod membership_tests {
    use super::*;
    use crate::shapes::*;
    #[test]
    fn operation_shapes_can_be_added_removed_and_replaced() {
        let mut d = blank_project().data;
        d.loops = (0..3)
            .map(|_| new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None))
            .collect();
        crate::ids::normalize(&mut d);
        let (id0, id1, id2) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        add_operation(&mut d, &[id0].into_iter().collect(), OpKind::Pocket);
        let first = d.ops.last().unwrap().id;
        add_operation(&mut d, &[id1].into_iter().collect(), OpKind::Inside);
        let second = d.ops.last().unwrap().id;
        assert!(edit_operation_shapes(
            &mut d,
            &[id1, id2].into_iter().collect(),
            first,
            Membership::Add
        ));
        assert!(d.loops.iter().all(|l| l.first_operation() == Some(first)));
        assert!(edit_operation_shapes(
            &mut d,
            &[id1].into_iter().collect(),
            first,
            Membership::Remove
        ));
        assert_eq!(d.loops[1].ops, vec![second]);
        assert!(edit_operation_shapes(
            &mut d,
            &[id2].into_iter().collect(),
            first,
            Membership::Replace
        ));
        assert_eq!(
            d.loops.iter().map(|l| l.ops.clone()).collect::<Vec<_>>(),
            vec![vec![], vec![second], vec![first]]
        );
        assert!(edit_operation_shapes(
            &mut d,
            &[id2].into_iter().collect(),
            second,
            Membership::Add
        ));
        assert_eq!(d.loops[2].ops, vec![first, second]);
    }
}

#[cfg(test)]
mod reorder_tests {
    use super::*;
    #[test]
    fn insertion_slots_keep_membership_and_undo_snapshot() {
        let mut d = crate::load_project(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let original = d.clone();
        let id = d.ops[0].id;
        assert!(!reorder_operation(&mut d, id, 1));
        assert!(reorder_operation(&mut d, id, 2));
        assert_eq!(d.ops[1].id, id);
        assert_eq!(d.loops, original.loops);
        assert!(reorder_operation(&mut d, id, 0));
        assert_eq!(d, original);
        assert!(!reorder_operation(
            &mut d,
            OperationId::from_wire(-999).unwrap(),
            0
        ));
    }
}
