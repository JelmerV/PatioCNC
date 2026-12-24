//! Making a Part out of loose shapes ([`make_part`]).
use super::{exact, live, shape_world};
use crate::i18n::tr_f;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::selection::Selection;
use crate::shapes::linked::{self, Frame};
use crate::shapes::{self, S};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Make Part: moves the shapes `sel` (and the text or import groups they use) into a new Part, places one instance there, and
/// returns the instance's id. The shapes keep their ids and operations; their manual tabs become the Part's tabs, and a linked
/// feature or generated set goes along with its sources. The Part's origin is the centre of the shapes' joint bounding box, rounded
/// to 1/1000 mm so the move is exact, or the drawing's origin when a curve, a start point, a tab or a feature's result cannot be kept exactly
/// from there: nothing may take it for the centre. Start points and tabs then stay where they were, nearly always to the last bit
/// (`exact`): one that is right from neither origin, or that the search has no work left for ([`exact::SEARCH_WORK`]), moves by a
/// rounding error of some 1e-14 mm, which can change the last digit the program writes. Nothing happens when the selection may not be grouped (`why::make_part`).
pub fn make_part(d: &mut ProjectData, sel: &Selection, name: &str) -> Option<ObjectId> {
    make_part_noting(d, sel, name).map(|(id, _)| id)
}

/// [`make_part`], and whether it ended a live array. A Part of originals of one live array is an original in their place, so its
/// copies go on following it. Where those would be cut otherwise, or the shapes are not all of one array, the array is flattened first
/// and its copies stay as shapes of their own ([`live::flattened`]).
pub(crate) fn make_part_noting(
    d: &mut ProjectData,
    sel: &Selection,
    name: &str,
) -> Option<(ObjectId, bool)> {
    if crate::why::make_part(d, sel).is_some() {
        return None;
    }
    shapes::bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id)))?;
    let name = if name.trim().is_empty() {
        tr_f("Part {n}", &[("n", &(d.parts.len() + 1))])
    } else {
        name.trim().to_string()
    };
    let make = |d: &mut ProjectData, arr| gathered(d, sel, name.clone(), arr);
    let of: BTreeSet<Option<i64>> = (d.loops.iter())
        .filter(|l| sel.contains(&l.id))
        .map(|l| l.arr.filter(|a| live::has_copies(d, *a)))
        .collect();
    let arrays: Vec<i64> = of.iter().copied().flatten().collect();
    if arrays.is_empty() {
        return Some((make(d, None), false));
    }
    let mut made = None;
    let flat = |before: &ProjectData, made: &mut Option<ObjectId>| {
        let mut flat = before.clone();
        for a in arrays {
            crate::arrays::flatten(&mut flat, a);
        }
        *made = Some(make(&mut flat, None));
        flat
    };
    // only when they are all of one array, no loose one among them
    let all_of = of.first().copied().flatten().filter(|_| of.len() == 1);
    let ended = if let Some(a) = all_of {
        let before = d.clone();
        let id = make(d, Some(a));
        match live::flattened(&before, d, || flat(&before, &mut made)) {
            None => return Some((id, false)),
            Some(flat) => flat,
        }
    } else {
        flat(d, &mut made)
    };
    *d = ended;
    Some((made?, true))
}

/// The shapes `sel` as a Part called `name` with one instance in their place, an original of the live array `arr`. Returns its id.
fn gathered(d: &mut ProjectData, sel: &Selection, name: String, arr: Option<i64>) -> ObjectId {
    let mut taken = Taken::default();
    // the features that are out of date already, which no origin can put right
    let broken = linked::invalid_in(d, &Frame::Drawing);
    // the manual tabs on the shapes go into the Part
    let (gone, stay): (Vec<LoopData>, Vec<LoopData>) =
        (std::mem::take(&mut d.loops).into_iter()).partition(|l| sel.contains(&l.id));
    (taken.loops, d.loops) = (gone, stay);
    let own: HashMap<ObjectId, &LoopData> = taken.loops.iter().map(|l| (l.id, l)).collect();
    for o in &mut d.ops {
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        v.retain(|t| {
            let Some(l) = own.get(&t.s) else {
                return true;
            };
            if let Some((p, along)) = tab_place(l, o.id, t) {
                taken.tabs.push(PartTabPt {
                    op: o.id,
                    s: t.s,
                    x: p[0],
                    y: p[1],
                });
                taken.along.push(along);
            }
            false
        });
    }
    // a text or import group goes with its shapes; one that other shapes still use is copied
    let used: BTreeSet<i64> = taken.loops.iter().filter_map(|l| l.grp).collect();
    let still: BTreeSet<i64> = d.loops.iter().filter_map(|l| l.grp).collect();
    let groups = (d.groups.iter().filter(|g| used.contains(&g.id)))
        .cloned()
        .collect();
    let (mut part, mut inst) = settled(d, taken, groups, &broken, &mut { exact::SEARCH_WORK });
    d.groups
        .retain(|g| !used.contains(&g.id) || still.contains(&g.id));
    part.name = name;
    part.id = crate::ids::fresh(d);
    (inst.part, inst.arr) = (part.id, arr);
    d.parts.push(part);
    inst.id = crate::ids::fresh(d);
    let id = inst.id;
    d.instances.push(inst);
    crate::arrays::prune(d);
    id
}

/// Where a manual tab on shape `l` sits, and the direction of the outline there. A tab that is on no outline (an open shape has
/// none that holds one) keeps the place it has in the shape's box, so it is not lost.
pub(crate) fn tab_place(
    l: &LoopData,
    op: OperationId,
    t: &TabPt,
) -> Option<([f64; 2], Option<[f64; 2]>)> {
    if let Some((p, along)) = shapes::tab_resolve(std::slice::from_ref(l), op, t) {
        return Some((p, Some(along)));
    }
    let b = shapes::bbox(l)?;
    let at = [b[0] + t.u * (b[2] - b[0]), b[1] + t.v * (b[3] - b[1])];
    Some((at, None))
}

/// The shapes and tabs of a new Part, still where they are on the drawing.
#[derive(Default)]
struct Taken {
    loops: Vec<LoopData>,
    tabs: Vec<PartTabPt>,
    /// Each tab's direction of the outline, when it is on one.
    along: Vec<Option<[f64; 2]>>,
}

/// The Part of `taken` and the instance that places it where it was: about the centre, or about the drawing's own origin, which adds
/// nothing to round, when not every curve, start point, tab and result of a linked feature comes out right from there. `broken` is the
/// features that were out of date before. A generated set, or a text along a shape, keeps the drawing's origin.
fn settled(
    d: &ProjectData,
    taken: Taken,
    groups: Vec<ShapeGroup>,
    broken: &HashSet<i64>,
    search: &mut u64,
) -> (PartDef, PartInstance) {
    let Taken { loops, tabs, along } = taken;
    let starts: Vec<Option<[f64; 2]>> = (loops.iter())
        .map(|l| l.start.and_then(|f| shapes::point_at_fraction(l, f)))
        .collect();
    let wanted: Vec<_> = (tabs.iter().zip(along))
        .map(|(t, along)| along.map(|a| ([t.x, t.y], a)))
        .collect();
    let mut whole = PartDef {
        loops,
        groups,
        tabs,
        ..PartDef::default()
    };
    whole.loops.iter_mut().for_each(|l| l.arr = None);
    // a set that is made again on its own is rounded to the 1/1000 mm grid where it is: there, as on the drawing
    let follows = (whole.groups.iter())
        .any(|g| g.generated.is_some() || g.text.as_ref().is_some_and(|t| t.path_src.is_some()));
    if let Some(b) = shapes::bbox_many(&whole.loops).filter(|_| !follows) {
        // on the µm grid, so the move is exact
        let mid = |a: f64, b: f64| ((a + b) / 2.0 * S).round() / S;
        let c = [mid(b[0], b[2]), mid(b[1], b[3])];
        let mut part = whole.clone();
        for l in &mut part.loops {
            // a native shape (CV2a) moves by its contour, or it would lose it
            shapes::translate(l, -c[0], -c[1]);
        }
        for t in &mut part.tabs {
            (t.x, t.y) = (t.x - c[0], t.y - c[1]);
        }
        // a text that follows a path keeps it beside its letters, in the Part's coordinates
        for q in (part.groups.iter_mut())
            .filter_map(|g| g.text.as_mut())
            .flat_map(|t| &mut t.path)
        {
            *q = [q[0] - c[0], q[1] - c[1]];
        }
        let inst = PartInstance {
            x: c[0],
            y: c[1],
            ..PartInstance::default()
        };
        linked::carry(
            &mut part.groups,
            &d.ops,
            &inst,
            false,
            &whole.loops,
            &part.loops,
        );
        let follows = || {
            let part = linked::view(d, &part.loops, &part.groups);
            linked::invalid_in(&part, &Frame::Group(Some(inst.clone()))).is_subset(broken)
        };
        let linked = part.groups.iter().any(|g| g.linked.is_some());
        // the contour of a curve is not on a grid (10.000000278 in an SVG file), so it can come back a rounding error away
        let curves = (part.loops.iter().zip(&whole.loops))
            .all(|(l, was)| was.native().is_none() || shape_world(&inst, l).cv == was.cv);
        if curves
            && (!linked || follows())
            && exact::settle(&inst, &mut part, &starts, &wanted, true, search)
        {
            return (part, inst);
        }
    }
    let inst = PartInstance::default();
    exact::settle(&inst, &mut whole, &starts, &wanted, false, search);
    (whole, inst)
}
