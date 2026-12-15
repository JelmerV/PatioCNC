//! Generator and import commands (Ext 2b-3): placed text, imported drawings, boxes, finger joints and their refit,
//! surfacing, the 3D model and start points. Each makes one step; the ones that add shapes select them.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::{edit_shapes, run, run_selecting, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::LayerId;
use crate::model::{LoopData, ProjectData, TextSpec};
use crate::{joints, parts, shapes};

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
                let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
                d.groups.push(crate::model::ShapeGroup {
                    id: gid,
                    name,
                    locked: false,
                    linked: None,
                    text: Some(spec),
                });
                for l in &mut loops {
                    l.set_operation(None);
                    l.grp = Some(gid);
                    l.lay = layer;
                }
                let start = d.loops.len();
                shapes::with_fresh_ids(d, |d| d.loops.extend(loops));
                (start..d.loops.len())
                    .filter_map(|i| d.loops.get(i).map(|l| l.id))
                    .collect()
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

/// Import a drawing: its shapes, moved by `(ox, oy)`, become group `gid` named `gname`; the file's layers map onto the
/// project's by name (a missing one is made, with the file's colour and state). The shapes become the selection.
pub fn place_import(
    doc: &mut Document,
    imp: crate::svg::Imported,
    gid: i64,
    gname: String,
    ox: f64,
    oy: f64,
) -> Result<Outcome<()>, EditError> {
    let label = crate::i18n::tr_f("Import {name}", &[("name", &gname)]);
    let o = run_selecting(
        doc,
        Some(&label),
        |d| -> Selection {
            let start = d.loops.len();
            d.groups.push(crate::model::ShapeGroup {
                id: gid,
                name: gname,
                locked: false,
                linked: None,
                text: None,
            });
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
                shapes::translate(&mut l, ox, oy);
                l.set_operation(None);
                l.grp = Some(gid);
                l.lay = match l.lay.and_then(|n| ids.get((n.get() - 1) as usize).copied()) {
                    Some(LayerId::FIRST) => None,
                    Some(id) => Some(id),
                    None => active,
                };
                l.id = crate::ids::fresh(d);
                d.loops.push(l);
            }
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
        o.p.kind = OpKind::Outside;
        o.p.depth = depth;
    }
    BoxCut::Added
}

/// Surface the stock: a surfacing operation as `spec` asks; with `fill_area` the stock first takes the machine's whole area.
/// Nothing changes when it cannot be added (the reason comes back).
pub fn add_surfacing(
    doc: &mut Document,
    spec: &crate::surface::SurfaceSpec,
    fill_area: bool,
) -> Result<Outcome<Result<(), String>>, EditError> {
    let (r, changes) = super::derived(doc.data(), |d| {
        if fill_area {
            if let Some(m) = d.machine.clone() {
                d.stock.w = m.x;
                d.stock.h = m.y;
            }
        }
        crate::surface::add_surfacing(d, spec).map(|_| ())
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

/// Edit > Group: the selected objects become one group, which becomes the selection.
pub fn group(doc: &mut Document, sel: &Selection) -> Result<Outcome<()>, EditError> {
    let o = run_selecting(doc, None, |d| crate::selection::group(d, sel), Clone::clone)?;
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Edit > Ungroup: the groups in the selection fall apart.
pub fn ungroup(doc: &mut Document, sel: &Selection) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| crate::selection::ungroup(d, sel))
}

/// Deletes the (now empty) shape group `id`.
pub fn delete_group(doc: &mut Document, id: i64) -> Result<Outcome<()>, EditError> {
    run(doc, None, |d| d.groups.retain(|x| x.id != id))
}

/// One frame of dragging the start of top-level shape `id` to fraction `f` of its outline.
pub fn drag_start(
    doc: &mut Document,
    id: ObjectId,
    f: Option<f64>,
    continuous: bool,
) -> Result<Outcome<()>, EditError> {
    edit_shapes(doc, None, &Selection::from([id]), continuous, |l| {
        l.start = f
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
        .and_then(|(part, f)| d.parts.iter().find(|p| p.id == part).map(|p| (p, f)))
        .map(|(p, f)| {
            let mut value = p.clone();
            for l in value.loops.iter_mut().filter(|l| l.id == shape) {
                l.start = Some(f);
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

/// Cuts the fingers again for thickness `t` in every set of shapes made by the Fingers tool for another thickness. Shapes
/// changed since (resized, turned, edited) forget their fingers. Returns a note when the fingers do not fit `t`.
pub fn refit_fingers(d: &mut ProjectData, t: f64) -> Option<String> {
    let mut ids: Vec<i64> = d
        .loops
        .iter()
        .filter_map(|l| {
            l.fj.as_ref()
                .filter(|s| (s.depth - t).abs() > 1e-9)
                .map(|s| s.id)
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut msg = None;
    for id in ids {
        let idx: Vec<usize> = (0..d.loops.len())
            .filter(|&i| d.loops[i].fj.as_ref().is_some_and(|s| s.id == id))
            .collect();
        let group: Vec<&LoopData> = idx.iter().map(|&i| &d.loops[i]).collect();
        match joints::refit(&group, t) {
            joints::Refit::Done(ls) if ls.len() == idx.len() => {
                for (&i, l) in idx.iter().zip(ls) {
                    let (sid, ops) = (d.loops[i].id, d.loops[i].ops.clone());
                    d.loops[i] = LoopData { id: sid, ops, ..l };
                }
            }
            joints::Refit::Done(_) | joints::Refit::Stale => {
                for &i in &idx {
                    d.loops[i].fj = None;
                }
            }
            joints::Refit::Unfit => {
                msg = Some(crate::i18n::tr_f(
                    "The fingers do not fit a material {t} mm thick: they stay as they were.",
                    &[("t", &t)],
                ));
            }
        }
    }
    msg
}
