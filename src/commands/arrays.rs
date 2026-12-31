//! Array and copy commands (Ext 2b-2): live grid arrays (create, update, remove, flatten) and copies baked into the drawing
//! (a grid, round a circle, along a path). Each makes one step and returns the ids of the shapes or instances it made; the
//! caller adds them to the selection. Those that copy the selection copy all of it or, when a selected shape belongs to a Part that is
//! not selected (`why::group_shape`), nothing, and say why ([`did_nothing`]).

use crate::ids::ObjectId;
use crate::selection::Selection;
use std::collections::HashMap;

use super::{did_nothing, run, run_copies, Outcome};
use crate::arrays;
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::model::GridArray;
use crate::{shapes, why};

/// Flattens live grid array `id` into shapes of their own; returns the copies made.
pub fn flatten(doc: &mut Document, id: i64) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    run(doc, Some(tr("Flatten grid array")), |d| {
        arrays::flatten(d, id)
    })
}

/// Ends live grid array `id`, keeping only its originals.
pub fn remove(doc: &mut Document, id: i64) -> Result<Outcome<()>, EditError> {
    run(doc, Some(tr("Remove grid array")), |d| {
        arrays::remove(d, id)
    })
}

/// Gives live grid array `id` the layout `g`; with `flatten` it is flattened in the same step, and the copies come back.
pub fn update(
    doc: &mut Document,
    id: i64,
    g: GridArray,
    flatten: bool,
) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    let label = if flatten {
        tr("Flatten grid array")
    } else {
        tr("Grid array")
    };
    run(doc, Some(label), |d| {
        if let Some(slot) = d.arrays.iter_mut().find(|x| x.id == id) {
            *slot = GridArray { id, ..g };
        }
        if flatten {
            arrays::flatten(d, id)
        } else {
            vec![]
        }
    })
}

/// Makes the selected objects the originals of a new live grid array laid out as `g`; with `flatten` its copies are baked
/// into the drawing at once (Array and copy), and come back.
pub fn create_for(
    doc: &mut Document,
    sel: &Selection,
    g: GridArray,
    flatten: bool,
) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    let label = if flatten {
        tr("Array and copy")
    } else {
        tr("Grid array")
    };
    // one cell is no copy
    let how = match (flatten, g.cell_count() > 1) {
        (false, true) => Some(why::Copies::Live),
        (true, true) => Some(why::Copies::Grid),
        (_, false) => None,
    };
    let why = match how {
        Some(how) => why::array(doc.data(), sel, how),
        None => why::group_shape(doc.data(), sel),
    };
    if let Some(why) = why {
        return Ok(did_nothing(doc, label, why));
    }
    run_copies(doc, label, |d| {
        let id = arrays::create_for(d, sel, g.clone());
        if flatten {
            arrays::flatten(d, id)
        } else {
            vec![]
        }
    })
}

/// Array and copy as the grid `g`: adds copies of the loose shapes `sel` (`arrays::place`) as shapes of their own; a copied group or text
/// is a group or text of its own in each cell. Returns the new shapes.
pub fn copy_grid(
    doc: &mut Document,
    sel: &Selection,
    g: &GridArray,
) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    let label = tr("Array and copy");
    let why =
        why::in_part(doc.data(), sel).or_else(|| why::array(doc.data(), sel, why::Copies::Grid));
    if let Some(why) = why {
        return Ok(did_nothing(doc, label, why));
    }
    run_copies(doc, label, |d| {
        let src: Vec<ObjectId> = sel.iter().copied().collect();
        let mut cps = arrays::place(&d.loops, &src, g);
        let mut texts: HashMap<i64, Option<i64>> = HashMap::new();
        let mut at = None;
        for cp in cps.iter_mut() {
            if at != Some((cp.cell.col, cp.cell.row)) {
                texts.clear();
                at = Some((cp.cell.col, cp.cell.row));
            }
            shapes::as_copy(&mut cp.shape);
            cp.shape.grp = cp.shape.grp.and_then(|k| {
                *texts
                    .entry(k)
                    .or_insert_with(|| shapes::copy_text_group(d, k))
            });
        }
        arrays::push_copies(d, cps)
    })
}

/// Where one copy of a circular or along-a-path array goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Turned by this many degrees about the array's centre.
    Turn(f64),
    /// Moved by `(dx, dy)` mm.
    Shift(f64, f64),
    /// Turned by the last value about the selection's centre, then moved by `(dx, dy)` mm.
    Place(f64, f64, f64),
}

/// Array and copy round a circle or along a path: one copy of the loose shapes `sel` per step, turning about `centre`
/// (the array's) or `c0` (the selection's). Manual tabs are copied with their shapes. Returns the new shapes.
pub fn copy_steps(
    doc: &mut Document,
    sel: &Selection,
    steps: &[Step],
    centre: [f64; 2],
    c0: [f64; 2],
) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    let label = tr("Array and copy");
    let why =
        why::in_part(doc.data(), sel).or_else(|| why::array(doc.data(), sel, why::Copies::Steps));
    if let Some(why) = why {
        return Ok(did_nothing(doc, label, why));
    }
    run_copies(doc, label, |d| {
        let src = crate::ids::positions(d, sel);
        let first_new = d.loops.len();
        // a copy of a generated set's shape is a loose shape, as a duplicate of it is: in the set's group it would end the set
        let generated: Vec<i64> = d
            .groups
            .iter()
            .filter(|g| g.generated.is_some())
            .map(|g| g.id)
            .collect();
        for st in steps {
            for &i in &src {
                let Some(mut l) = d.loops.get(i).cloned() else {
                    continue;
                };
                shapes::as_copy(&mut l);
                if l.grp.is_some_and(|g| generated.contains(&g)) {
                    l.grp = None;
                }
                match *st {
                    Step::Shift(dx, dy) => shapes::translate(&mut l, dx, dy),
                    Step::Turn(th) => shapes::rotate_about(&mut l, centre[0], centre[1], th),
                    Step::Place(dx, dy, th) => {
                        if th.abs() > 1e-9 {
                            shapes::rotate_about(&mut l, c0[0], c0[1], th);
                        }
                        shapes::translate(&mut l, dx, dy)
                    }
                }
                d.loops.push(l);
            }
        }
        // the copies came in with their originals' ids: give them fresh ones, then carry their tabs over
        crate::ids::normalize(d);
        let mut made = Vec::with_capacity(d.loops.len() - first_new);
        let mut copies = Vec::with_capacity(made.capacity());
        for (b, copy) in d.loops[first_new..].iter().enumerate() {
            let from = &d.loops[src[b % src.len()]];
            shapes::tabs_to_copy(&mut d.ops, from, copy);
            copies.push((from.id, copy.id));
            made.push(copy.id);
        }
        crate::flute::copied(&mut d.ops, &copies);
        made
    })
}
