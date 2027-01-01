//! Generator and import commands (Ext 2b-3): placed text, imported drawings, boxes, finger joints (their refit for a new
//! stock thickness is the `generators::fingers` generator), surfacing, the 3D model and start points. Each makes one step; the ones that add shapes select them.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::{edit_shapes, run, run_selecting, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::LayerId;
use crate::model::{LoopData, Place, ProjectData, TextSpec};
use crate::parts::lift;
use crate::{parts, shapes};

/// Place text: the letters `loops` (with `spec` and `name`) become a new placed text on `layer`, or with `edit` the text group
/// `edit` again (letters that keep their number keep their ids, so tabs and order stay). The letters become the selection.
pub fn place_text(
    doc: &mut Document,
    mut loops: Vec<LoopData>,
    spec: TextSpec,
    name: String,
    edit: Option<i64>,
    layer: Option<LayerId>,
) -> Result<Outcome<()>, EditError> {
    let along: Selection = spec.path_src.into_iter().collect();
    if edit.is_none() && lift::needs(doc.data(), &along) {
        return text_in_group(doc, loops, spec, name, layer, &along);
    }
    let edit_gid = edit;
    let o = run_selecting(
        doc,
        Some(tr("Place text")),
        |d| -> Selection {
            if let Some(gid) = edit_gid {
                let old: Vec<usize> = d
                    .loops
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.grp == Some(gid))
                    .map(|(i, _)| i)
                    .collect();
                let first_ops = old
                    .first()
                    .map(|&i| d.loops[i].ops.clone())
                    .unwrap_or_default();
                let same = old.len() == loops.len();
                for (k, l) in loops.iter_mut().enumerate() {
                    l.grp = Some(gid);
                    l.ops = if same {
                        d.loops[old[k]].ops.clone()
                    } else {
                        first_ops.clone()
                    };
                }
                let sel = if same {
                    // the same number of letters: they take each other's place, keeping their ids, so tabs and order stay as they are
                    for (k, mut l) in loops.into_iter().enumerate() {
                        l.id = d.loops[old[k]].id;
                        d.loops[old[k]] = l;
                    }
                    crate::ids::normalize(d);
                    old.iter()
                        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                        .collect()
                } else {
                    let gone: Vec<ObjectId> = old
                        .iter()
                        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                        .collect();
                    shapes::tabs_drop(&mut d.ops, &gone);
                    for &i in old.iter().rev() {
                        d.loops.remove(i);
                    }
                    let start = d.loops.len();
                    shapes::with_fresh_ids(d, |d| d.loops.extend(loops));
                    (start..d.loops.len())
                        .filter_map(|i| d.loops.get(i).map(|l| l.id))
                        .collect()
                };
                if let Some(g) = d.groups.iter_mut().find(|g| g.id == gid) {
                    g.text = Some(spec);
                    g.name = name;
                }
                sel
            } else {
                new_text(d, loops, spec, name, layer)
            }
        },
        |sel: &Selection| Some(sel.clone()),
    )?;
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Adds the letters `loops` of a new text to `d`. Returns their ids.
fn new_text(
    d: &mut ProjectData,
    mut loops: Vec<LoopData>,
    spec: TextSpec,
    name: String,
    layer: Option<LayerId>,
) -> Selection {
    let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    d.groups.push(crate::model::ShapeGroup {
        id: gid,
        name,
        locked: false,
        linked: None,
        generated: None,
        text: Some(spec),
    });
    for l in &mut loops {
        l.set_operation(None);
        l.grp = Some(gid);
        l.lay = layer;
    }
    let start = d.loops.len();
    shapes::with_fresh_ids(d, |d| d.loops.extend(loops));
    d.loops[start..].iter().map(|l| l.id).collect()
}

/// [`place_text`] for a new text along shape `along` of a group: the letters go beside the shape into the group, so that the text
/// follows it there. Nothing changes when the group cannot be changed from outside.
fn text_in_group(
    doc: &mut Document,
    loops: Vec<LoopData>,
    spec: TextSpec,
    name: String,
    layer: Option<LayerId>,
    along: &Selection,
) -> Result<Outcome<()>, EditError> {
    let selected = doc.selection().clone();
    let mut working = doc.data().clone();
    let tool = |d: &mut ProjectData, along: &Selection| {
        let ids = new_text(d, loops, spec, name, layer);
        let from = |id: &ObjectId| (*id, along.iter().copied().collect());
        let made = ids.iter().map(from).collect();
        Ok((ids, made))
    };
    let ids = match lift::through(&mut working, along, tool, &selected) {
        Ok((ids, _)) => ids,
        Err(_) => return run(doc, None, |_| ()),
    };
    let o = run_selecting(
        doc,
        Some(tr("Place text")),
        |d| {
            *d = working;
            ids
        },
        |sel: &Selection| Some(sel.clone()),
    )?;
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Adds the shapes of an imported drawing to `d`, moved by `by` and in no operation. Returns
/// their ids.
pub(super) fn add_drawing(
    d: &mut ProjectData,
    imp: crate::svg::Imported,
    by: [f64; 2],
) -> Selection {
    let start = d.loops.len();
    // the layers of the file: a layer of the project with the same name takes the shapes, otherwise a new one is made
    // (with the file's colour, and hidden or locked as the file has it); shapes on no layer go on the active one
    let ids: Vec<LayerId> = imp
        .layers
        .iter()
        .map(|il| {
            if let Some(l) = d.all_layers().into_iter().find(|l| l.name == il.name) {
                return l.id;
            }
            let id = d.add_layer(&il.name);
            if let Some(l) = d.layer_mut(id) {
                if let Some(c) = il.color {
                    l.color = crate::model::hex_rgb(c);
                }
                l.hidden = il.hidden;
                l.locked = il.locked;
            }
            id
        })
        .collect();
    let active = crate::document::new_shape_layer_in(d);
    for mut l in imp.loops {
        shapes::translate(&mut l, by[0], by[1]);
        l.set_operation(None);
        l.grp = None;
        l.lay = match l.lay.and_then(|n| ids.get((n.get() - 1) as usize).copied()) {
            Some(LayerId::FIRST) => None,
            Some(id) => Some(id),
            None => active,
        };
        l.id = crate::ids::fresh(d);
        d.loops.push(l);
    }
    d.loops[start..].iter().map(|l| l.id).collect()
}

/// Finger joints: each shape at position `i` in `made` is replaced by its finger-jointed shapes; they become the selection.
pub fn finger_joints(
    doc: &mut Document,
    made: Vec<(usize, Vec<LoopData>)>,
) -> Result<Outcome<()>, EditError> {
    let o = run_selecting(
        doc,
        Some(tr("Finger joints")),
        |d| -> Selection {
            let removed = super::removable(made.iter().map(|(i, _)| *i), d.loops.len());
            let new: Vec<_> = made.into_iter().flat_map(|(_, ls)| ls).collect();
            let gone: Vec<ObjectId> = removed
                .iter()
                .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                .collect();
            for &i in removed.iter().rev() {
                d.loops.remove(i);
            }
            shapes::tabs_drop(&mut d.ops, &gone);
            let start = d.loops.len();
            d.loops.extend(new);
            crate::ids::normalize(d);
            d.loops[start..].iter().map(|l| l.id).collect()
        },
        |sel: &Selection| Some(sel.clone()),
    )?;
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// What [`add_box`] did about the outside cut it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxCut {
    /// None was asked for.
    NotAsked,
    /// The cutter list has only pens: no outside cut.
    NoTool,
    /// One outside cut round every plate.
    Added,
}

/// Add box: the plates `made` join the drawing (and the selection); with `cut_depth` one outside cut that deep goes round
/// every plate.
pub fn add_box(
    doc: &mut Document,
    made: Vec<LoopData>,
    cut_depth: Option<f64>,
) -> Result<Outcome<BoxCut>, EditError> {
    let o = run_selecting(
        doc,
        Some(tr("Add box")),
        |d| {
            let start = d.loops.len();
            d.loops.extend(made);
            crate::ids::normalize(d);
            let sel: Selection = d.loops[start..].iter().map(|l| l.id).collect();
            let cut = match cut_depth {
                None => BoxCut::NotAsked,
                Some(depth) => outside_cut(d, &sel, depth),
            };
            (sel, cut)
        },
        |(sel, _): &(Selection, _)| Some(sel.clone()),
    )?;
    let (_, cut) = o.value;
    Ok(Outcome {
        value: cut,
        changed: o.changed,
        revision: o.revision,
    })
}

/// One outside cut `depth` mm deep round the shapes `sel`, as [`add_box`] adds it (shared with the Box tool's plan,
/// `crate::tools::boxes`): none when the tool list has only pens.
pub(crate) fn outside_cut(d: &mut ProjectData, sel: &Selection, depth: f64) -> BoxCut {
    use crate::opkind::OpKind;
    if shapes::tool_missing(d, OpKind::Outside).is_some() {
        return BoxCut::NoTool;
    }
    shapes::add_operation(d, sel, OpKind::Outside);
    if let Some(o) = d.ops.last_mut() {
        crate::flute::unflipped(&mut o.p);
        o.p.kind = OpKind::Outside;
        o.p.depth = depth;
    }
    BoxCut::Added
}

/// Surface the stock, or the sheet `spec` names: a surfacing operation as `spec` asks; with `fill_area` it first takes the machine's whole area.
/// Nothing changes when it cannot be added (the reason comes back). Otherwise what the larger sheet takes in comes back, if anything.
pub fn add_surfacing(
    doc: &mut Document,
    spec: &crate::surface::SurfaceSpec,
    fill_area: bool,
) -> Result<Outcome<Result<Option<String>, String>>, EditError> {
    let (r, changes) = super::derived(doc.data(), |d| {
        let mut takes = None;
        if fill_area {
            if let Some(m) = d.machine.clone() {
                // other sheets make room with what lies on them; as no thickness changes, no set is made again (no `Document::remaking`)
                let e = crate::sheets::layout::set_size(d, spec.sheet, m.x, m.y)
                    .map_err(|e| e.to_string())?;
                takes = crate::sheets::taken_in(d, e.started.len(), e.relief_started);
            }
        }
        crate::surface::add_surfacing(d, spec).map(|_| takes)
    });
    let changes = if r.is_ok() { changes } else { Vec::new() };
    let changed = doc.apply(Some(tr("Surface the stock")), changes)?;
    Ok(Outcome {
        value: r,
        changed,
        revision: doc.edit_ver(),
    })
}

/// Convert text to outlines: the letters of text group `gid` stay as plain shapes; the group goes.
pub fn text_to_outlines(doc: &mut Document, gid: i64) -> Result<Outcome<()>, EditError> {
    run(doc, Some(tr("Convert text to outlines")), |d| {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(gid)) {
            l.grp = None;
        }
        d.groups.retain(|g| g.id != gid);
    })
}

/// One frame of dragging the start of top-level shape `id` to the place `at` of its outline; none has the generator choose it.
pub fn drag_start(
    doc: &mut Document,
    id: ObjectId,
    at: Option<Place>,
    continuous: bool,
) -> Result<Outcome<()>, EditError> {
    edit_shapes(doc, None, &Selection::from([id]), continuous, |l| {
        l.start = at
    })
}

/// One frame of dragging the start of Part shape `shape` on instance `inst` to `w`; the start is kept in the Part.
pub fn drag_feature_start(
    doc: &mut Document,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Result<Outcome<bool>, EditError> {
    let d = doc.data();
    let changes = parts::feature_start_at(d, shape, inst, w)
        .and_then(|(part, at)| d.parts.iter().find(|p| p.id == part).map(|p| (p, at)))
        .map(|(p, at)| {
            let mut value = p.clone();
            for l in value.loops.iter_mut().filter(|l| l.id == shape) {
                l.start = Some(at);
            }
            Change::Part(ListEdit::Replace {
                id: value.id,
                value,
            })
        })
        .into_iter()
        .collect();
    let o = super::commit(doc, None, changes, true)?;
    Ok(Outcome {
        value: o.changed.any(),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Puts the start of Part shape `shape` back to automatic.
pub fn reset_feature_start(
    doc: &mut Document,
    shape: ObjectId,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| parts::reset_feature_start(d, shape))
}
