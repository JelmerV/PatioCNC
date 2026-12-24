//! What a selection box takes.
use super::{placed, Placed};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::parts::shape_world;
use crate::selection::Selection;
use crate::shapes;
use std::collections::HashSet;

/// What lies inside (or, with `touch`, touches) the box `r` (mm): loose shapes and placed groups or, with `features`, the shapes of
/// those groups, whatever they are nested in. Hidden and locked things are left out: a group is judged by the shapes it shows and is
/// inside when all of those are. A live-array copy is not looked at, only its original.
pub fn in_box(d: &ProjectData, r: [f64; 4], touch: bool, features: bool) -> Selection {
    let hit = |l: &LoopData| {
        if touch {
            shapes::touches_box(l, r)
        } else {
            shapes::inside_box(l, r)
        }
    };
    let mut out: Selection = (d.loops.iter())
        .filter(|l| !d.shape_hidden(l) && !crate::locks::shape(d, l) && hit(l))
        .map(|l| l.id)
        .collect();
    let left = crate::locks::left_by_box(d);
    let left: HashSet<ObjectId> = (d.instances.iter())
        .filter(|i| left(i))
        .map(|i| i.id)
        .collect();
    let near = |pl: &Placed| {
        pl.bbox[0] <= r[2] && pl.bbox[2] >= r[0] && pl.bbox[1] <= r[3] && pl.bbox[3] >= r[1]
    };
    // a turned group's box is larger than the group, so it only tells what is surely outside
    let shown = |pl: &Placed, l: &LoopData| !d.shape_hidden(l) && hit(&shape_world(&pl.inst, l));
    for group in placed(d, &d.instances).chunk_by(|a, b| a.top == b.top) {
        let Some(top) = group.first().map(|pl| pl.top).filter(|t| !left.contains(t)) else {
            continue;
        };
        if features {
            for pl in group.iter().filter(|pl| near(pl)) {
                for l in &pl.part.loops {
                    if !out.contains(&l.id) && !d.layer_locked(d.layer_of(l)) && shown(pl, l) {
                        out.insert(l.id);
                    }
                }
            }
        } else if touch {
            if (group.iter().filter(|pl| near(pl)))
                .any(|pl| pl.part.loops.iter().any(|l| shown(pl, l)))
            {
                out.insert(top);
            }
        } else if group.iter().all(near)
            && (group.iter())
                .all(|pl| (pl.part.loops.iter()).all(|l| d.shape_hidden(l) || shown(pl, l)))
        {
            out.insert(top);
        }
    }
    out
}
