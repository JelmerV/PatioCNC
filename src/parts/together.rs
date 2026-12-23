//! What stays together in a group (G13): a linked feature with all its sources, and a generated set (a box, fitted joints, a text) as
//! a whole. A command that would take part of one into a group is refused with the reason here.
use crate::i18n::n_;
use crate::model::{Generated, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::linked;
use std::collections::{HashMap, HashSet};

/// Why the loose shapes `sel` cannot go into a group of their own: they are part of what belongs together, or a relief is made from
/// one of them, whose recipe stays on the drawing.
pub(crate) fn split(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    let part = |set: &Selection| {
        let inside = set.iter().filter(|id| sel.contains(id)).count();
        inside > 0 && inside < set.len()
    };
    if linked::sets(d).iter().any(part) {
        return Some(n_(
            "A linked feature goes into a group together with everything it follows, and nothing without it: select its results and all its sources.",
        ));
    }
    // for each text or generated set, whether shapes of it are selected and whether some are not
    let mut sets: HashMap<i64, [bool; 2]> = (d.groups.iter())
        .filter(|g| g.text.is_some() || g.generated.is_some())
        .map(|g| (g.id, [false; 2]))
        .collect();
    if sets.is_empty() {
        return None;
    }
    let followed: HashSet<_> = (d.groups.iter())
        .filter_map(|g| g.text.as_ref()?.path_src)
        .collect();
    let mut there = HashSet::new();
    for l in &d.loops {
        if let Some(set) = l.grp.and_then(|g| sets.get_mut(&g)) {
            set[usize::from(!sel.contains(&l.id))] = true;
        }
        if followed.contains(&l.id) {
            there.insert(l.id);
        }
    }
    for g in &d.groups {
        if let Some(Generated::ReliefShapes(r)) = &g.generated {
            if r.sources.iter().any(|s| sel.contains(&s.shape)) {
                return Some(n_(
                    "A relief is made from one of these shapes: it would no longer follow the shape in a group.",
                ));
            }
        }
        let Some([inside, outside]) = sets.get(&g.id) else {
            continue;
        };
        if *inside && *outside {
            return Some(match g.text {
                Some(_) => n_("A text goes into a group as a whole: select all its letters."),
                None => n_("A box or a set with fitted joints goes into a group as a whole: select all its shapes."),
            });
        }
        // a text without letters stays on the drawing; a shape that is gone holds nothing back
        let source = g.text.as_ref().and_then(|t| t.path_src);
        if source.is_some_and(|s| there.contains(&s) && sel.contains(&s) != *inside) {
            return Some(n_(
                "A text along a shape goes into a group together with that shape: select both.",
            ));
        }
    }
    None
}

/// Whether `sel` holds an inlay on originals of a live array, which a group would take out of the array: refused on the shapes, so not
/// made cuttable by grouping them.
pub(crate) fn arrayed_inlay(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    if d.arrays.is_empty() {
        return None;
    }
    let inlay = |o: &&crate::model::Operation| matches!(o.p.kind, OpKind::Inlay | OpKind::Plug);
    let cut: Selection = (d.loops.iter())
        .filter(|l| l.arr.is_some() && sel.contains(&l.id))
        .filter(|l| d.ops.iter().filter(inlay).any(|o| d.op_cuts(o, l)))
        .map(|l| l.id)
        .collect();
    super::inlay_refused(d, &cut).filter(|_| !cut.is_empty())
}
