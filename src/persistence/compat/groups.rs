//! compat(L-PROJ-05): see docs/legacy.md. The groups of PutiaCNC.
//!
//! - A group made with Ctrl+G (`ug`, a number on its shapes) becomes a group of this program, made by the same code as Edit > Group and
//!   at the same place. One that cannot be grouped comes in as loose shapes, which cut the same.
//! - An imported drawing (a `ShapeGroup` without a text) goes. Its shapes stay, locked when it was.
use super::Probe;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Takes out the groups of imported drawings.
pub(crate) fn import_groups(d: &mut ProjectData) {
    ungroup_imports(&mut d.groups, &mut d.loops);
    for p in &mut d.parts {
        ungroup_imports(&mut p.groups, &mut p.loops);
    }
}

fn ungroup_imports(groups: &mut Vec<ShapeGroup>, loops: &mut [LoopData]) {
    let mut locked: HashMap<i64, bool> = HashMap::new();
    for g in groups.iter().filter(|g| g.text.is_none()) {
        *locked.entry(g.id).or_default() |= g.locked;
    }
    groups.retain(|g| g.text.is_some());
    let texts: HashSet<i64> = groups.iter().map(|g| g.id).collect();
    for l in loops {
        if let Some((id, lock)) = l.grp.and_then(|g| locked.get_key_value(&g)) {
            l.lock |= lock;
            if !texts.contains(id) {
                l.grp = None;
            }
        }
    }
}

/// What was grouped in the file: the shapes of each group, and the Part they are in (none: the drawing). The shapes and Parts of `d`
/// must have their ids, and still be in the order of the file.
pub(crate) fn marked(d: &ProjectData, probe: &Probe) -> Vec<(Option<ObjectId>, Selection)> {
    let mut all = vec![];
    let mut find = |part: Option<ObjectId>, loops: &[LoopData], marks: &[super::Mark]| {
        let mut of: BTreeMap<i64, Selection> = BTreeMap::new();
        for (l, m) in loops.iter().zip(marks) {
            if let Some(ug) = m.ug {
                of.entry(ug).or_default().insert(l.id);
            }
        }
        // one shape that is left of a group is no group, and all that is in a Part is that Part
        let real = |s: &Selection| s.len() > 1 && (part.is_none() || s.len() < loops.len());
        all.extend(of.into_values().filter(real).map(|s| (part, s)));
    };
    find(None, &d.loops, &probe.loops);
    for (p, marks) in d.parts.iter().zip(&probe.parts) {
        find(Some(p.id), &p.loops, marks);
    }
    all
}

/// Makes the groups `all`, of [`marked`]. Returns how many could not be made and are loose shapes.
pub(crate) fn groups(d: &mut ProjectData, mut all: Vec<(Option<ObjectId>, Selection)>) -> usize {
    // a Part that is placed nowhere is gone by now
    let there: HashSet<ObjectId> = d.parts.iter().map(|p| p.id).collect();
    all.retain(|(part, _)| part.is_none_or(|id| there.contains(&id)));
    match all.is_empty() {
        true => 0,
        false => crate::commands::groups::group_opened(d, &all),
    }
}
