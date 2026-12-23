//! One expansion: the project as it is cut and as it is drawn, with the copies of live arrays and the shapes of placed Part
//! instances, and of the groups nested in them (`nesting`), made from their originals.
//!
//! Cutting and drawing have opposite rules for `skip` and `hide`, so there are two entry points over one shared core (the cells of
//! an array, the placement of an instance, `parts::shape_world` for winding, start points and shape metadata):
//! - [`for_cutting`] (the generator, the checks, the pieces, the setup sheet, the cache keys): a skipped instance, and every array
//!   copy of one, makes no shape and no tab; a hidden instance, shape or layer is cut as usual. A project with no live array, no
//!   instance, no Part and no operation by layer comes back borrowed and unchanged, and the result has none left (a shape on an
//!   operation's layers is linked to it, and the operation's `layers` emptied), so expanding twice is expanding once. The shapes
//!   come in the cutting order (`cut_order`).
//!   A project with flipped flute paths comes back as a copy too, with the flips resolved to its shapes (`flute::project`).
//! - [`for_display`] (the 2D canvas): the synthetic shapes only, a skipped instance included and marked (`ShapeRef::skipped`), a
//!   hidden instance, shape or layer left out.
//!
//! Every synthetic shape gets an id at or above [`EXPANDED_ID`], derived from where it came from (the instance, the array cell and
//! the original shape; for a nested group the whole path of instances), so adding or skipping an instance never changes another
//! shape's id and the per-operation cache keys stay.
//! The canvas carries these as `SyntheticId` alongside geometry and provenance. Only the temporary cutting projection
//! encodes them in loop and tab IDs for existing consumers.
use crate::arrays::{self, Cell};
use crate::cut_order::{Order, Slot};
use crate::ids::{ObjectId, OperationId};
use crate::model::{GridArray, LoopData, PartInstance, ProjectData};
use crate::nesting::{Defs, Level};
use crate::parts;
use crate::shapes::{self, linked::Feature};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

pub use crate::ids::EXPANDED_ID;

/// Identity of one generated shape, in the range reserved for expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SyntheticId(u64);

impl SyntheticId {
    pub const fn get(self) -> u64 {
        self.0
    }

    fn cutting_id(self) -> ObjectId {
        ObjectId::from_wire(self.get())
    }
}

/// Where a shape of an expansion came from: the original shape's id (a top-level shape, or a shape of a Part), the instance it was
/// placed by, the live-array cell `(array, column, row)` that copied it, and whether it is not cut (its instance, or a group it is
/// nested in, is skipped).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeRef {
    pub shape: ObjectId,
    /// The top-level instance: what a click on the shape selects.
    pub instance: Option<ObjectId>,
    /// The instance that places the shape's own group: `instance`, or one nested in it.
    pub within: Option<ObjectId>,
    pub cell: Option<CellId>,
    pub skipped: bool,
}

/// The project as it is cut, and one [`ShapeRef`] per shape of it.
pub struct Expanded<'a> {
    pub data: Cow<'a, ProjectData>,
    pub provenance: Vec<ShapeRef>,
}

impl AsRef<ProjectData> for Expanded<'_> {
    fn as_ref(&self) -> &ProjectData {
        self.data.as_ref()
    }
}

/// The synthetic shapes the canvas draws besides the drawing's own: array copies and the shapes of placed instances, with where
/// each came from.
#[derive(Debug, Clone, Default)]
pub struct DisplayExpanded {
    pub shapes: Vec<ExpandedShape>,
}

/// One synthetic shape. The geometry's project ID is unassigned and picks use the source IDs.
#[derive(Debug, Clone)]
pub struct ExpandedShape {
    pub id: SyntheticId,
    pub geometry: LoopData,
    pub source: ShapeRef,
}

/// The id of a synthetic shape: the top bit is [`EXPANDED_ID`]'s, so it can never be taken for a drawn shape, and the rest is a hash
/// of where it came from, so the same project expands to the same ids. (`inst` is 0 for an array copy of a top-level shape, `arr` 0
/// for a shape of an instance that is not an array copy.)
pub fn expanded_id(inst: u64, arr: i64, col: u32, row: u32, src: u64) -> SyntheticId {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for part in [inst, arr as u64, col as u64, row as u64, src] {
        for b in part.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    SyntheticId(EXPANDED_ID | (h & (EXPANDED_ID - 1)))
}

/// An id not handed out yet in this expansion (a hash collision moves to the next value).
fn unique(seen: &mut HashSet<SyntheticId>, mut id: SyntheticId) -> SyntheticId {
    while !seen.insert(id) {
        id = SyntheticId(EXPANDED_ID | (id.get().wrapping_add(1) & (EXPANDED_ID - 1)));
    }
    id
}

/// Nothing to expand: no live array, no instance, no Part.
fn plain(d: &ProjectData) -> bool {
    d.arrays.is_empty()
        && d.instances.is_empty()
        && d.parts.is_empty()
        && !d.loops.iter().any(|l| l.arr.is_some())
        && !by_layer(d)
}

/// Whether an operation cuts by layer (`OpParams.layers`).
fn by_layer(d: &ProjectData) -> bool {
    d.ops.iter().any(|o| !o.p.layers.is_empty())
}

/// The joint bounding box of a live array's originals on the stock: its shapes and its instances. The pitch and the mirror centre
/// of the cells come from it.
pub fn originals_bbox(d: &ProjectData, g: &GridArray) -> Option<[f64; 4]> {
    originals_bbox_in(d, &Defs::new(d), g)
}

/// [`originals_bbox`] with the definitions of `d` at hand, for a pass over many arrays.
fn originals_bbox_in(d: &ProjectData, defs: &Defs, g: &GridArray) -> Option<[f64; 4]> {
    let shapes = shapes::bbox_many(d.loops.iter().filter(|l| l.arr == Some(g.id)));
    let insts = d
        .instances
        .iter()
        .filter(|i| i.arr == Some(g.id))
        .filter_map(|i| parts::part_bbox_in(defs, i));
    shapes.into_iter().chain(insts).reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })
}

/// The copies of every live array's top-level originals, cell by cell, laid out about the joint box of all its originals.
pub fn shape_copies(d: &ProjectData) -> Vec<arrays::Copy> {
    if d.arrays.is_empty() {
        return vec![];
    }
    let defs = Defs::new(d);
    d.arrays
        .iter()
        .flat_map(|g| match originals_bbox_in(d, &defs, g) {
            Some(b) => arrays::place_at(&d.loops, &arrays::originals(d, g.id), g, b),
            None => vec![],
        })
        .collect()
}

/// An instance as cell `cell` of a live array whose originals' box centre is `c` places it: the cell's flips composed with the
/// instance's own placement (kept in one encoding), then the cell's move.
pub fn place_in_cell(inst: &PartInstance, cell: &Cell, c: [f64; 2]) -> PartInstance {
    let mut v = inst.clone();
    if cell.flip_x {
        parts::mirror_placement(&mut v, true, c[0]);
    }
    if cell.flip_y {
        parts::mirror_placement(&mut v, false, c[1]);
    }
    v.x += cell.dx;
    v.y += cell.dy;
    v.arr = None;
    v
}

/// An array copy's cell: the array's id, its column and its row.
pub type CellId = (i64, u32, u32);

/// Every placement of a top-level instance: the instances themselves, then the array copies of instances, array by array and cell
/// by cell, each with the cell it came from. A copy of a skipped instance is skipped.
pub fn placements(d: &ProjectData) -> Vec<(PartInstance, Option<CellId>)> {
    placements_in(d, &Defs::new(d))
}

fn placements_in(d: &ProjectData, defs: &Defs) -> Vec<(PartInstance, Option<CellId>)> {
    let mut out: Vec<_> = d.instances.iter().map(|i| (i.clone(), None)).collect();
    for g in &d.arrays {
        let origs: Vec<&PartInstance> =
            d.instances.iter().filter(|i| i.arr == Some(g.id)).collect();
        if origs.is_empty() {
            continue;
        }
        let Some(b) = originals_bbox_in(d, defs, g) else {
            continue;
        };
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        for cell in arrays::cells(g, b) {
            for i in &origs {
                out.push((place_in_cell(i, &cell, c), Some((g.id, cell.col, cell.row))));
            }
        }
    }
    out
}

/// The shapes of one level of an instance's placement (`nesting::Defs::levels`), with expanded ids, no groups and no live array.
/// `top` is the instance on the drawing.
fn level_shapes(
    level: &Level,
    top: ObjectId,
    cell: Option<CellId>,
    seen: &mut HashSet<SyntheticId>,
) -> Vec<ExpandedShape> {
    let place = level.place.as_ref();
    let (arr, col, row) = cell.unwrap_or((0, 0, 0));
    level
        .part
        .loops
        .iter()
        .map(|pl| {
            let mut l = parts::shape_world(place, pl);
            let id = unique(seen, expanded_id(level.key, arr, col, row, pl.id.get()));
            l.id = ObjectId::NONE;
            l.hide |= place.hide;
            l.grp = None;
            l.ug = None;
            l.arr = None;
            ExpandedShape {
                id,
                geometry: l,
                source: ShapeRef {
                    shape: pl.id,
                    instance: Some(top),
                    within: Some(place.id),
                    cell,
                    skipped: place.skip,
                },
            }
        })
        .collect()
}

/// What [`cut`] needs to put the shapes it makes in the cutting order: one slot per shape, in the order they are made.
struct Ordering {
    slots: Vec<Slot>,
    /// Each array's index, by id.
    arrays: HashMap<i64, usize>,
    /// Each instance's first place, by id, and the number of places so far.
    places: HashMap<ObjectId, usize>,
    count: usize,
}

impl Ordering {
    /// None when the project has no key: the shapes are made in the default order.
    fn new(d: &ProjectData) -> Option<Self> {
        (!d.cut_order.is_empty()).then(|| Self {
            slots: (d.loops.iter().enumerate())
                .map(|(index, l)| Slot {
                    shape: l.id,
                    place: None,
                    index,
                    cell: None,
                })
                .collect(),
            arrays: (d.arrays.iter().enumerate().rev())
                .map(|(i, g)| (g.id, i))
                .collect(),
            places: HashMap::new(),
            count: 0,
        })
    }

    fn cell(&self, (array, col, row): CellId) -> (usize, u32, u32) {
        (self.arrays.get(&array).copied().unwrap_or(0), row, col)
    }
}

fn cut(d: &ProjectData, provenance: bool) -> (Cow<'_, ProjectData>, Vec<ShapeRef>) {
    let own = |d: &ProjectData| {
        if provenance {
            d.loops
                .iter()
                .map(|l| ShapeRef {
                    shape: l.id,
                    instance: None,
                    within: None,
                    cell: None,
                    skipped: false,
                })
                .collect()
        } else {
            vec![]
        }
    };
    if plain(d) {
        return (Cow::Borrowed(d), own(d));
    }
    let mut e = d.clone();
    let mut prov = own(d);
    let mut seen = HashSet::new();
    let mut ordering = Ordering::new(d);
    let at: HashMap<ObjectId, usize> = match &ordering {
        Some(_) => (d.loops.iter().enumerate().rev())
            .map(|(i, l)| (l.id, i))
            .collect(),
        None => HashMap::new(),
    };
    for cp in shape_copies(d) {
        if let Some(o) = &mut ordering {
            o.slots.push(Slot {
                shape: cp.src,
                place: None,
                index: at.get(&cp.src).copied().unwrap_or(0),
                cell: Some(o.cell((cp.array, cp.cell.col, cp.cell.row))),
            });
        }
        let r = ShapeRef {
            shape: cp.src,
            instance: None,
            within: None,
            cell: Some((cp.array, cp.cell.col, cp.cell.row)),
            skipped: false,
        };
        let id = unique(
            &mut seen,
            expanded_id(0, cp.array, cp.cell.col, cp.cell.row, cp.src.get()),
        );
        arrays::add_copy(&mut e, cp, id.cutting_id());
        if provenance {
            prov.push(r);
        }
    }
    let defs = Defs::new(d);
    // the linked plugs in groups and the pockets that never take them by layer, as `op_cuts_by_layer` says of loose ones
    let mut plugs: HashMap<ObjectId, OperationId> = HashMap::new();
    for (inst, cell) in placements_in(d, &defs) {
        let levels = defs.levels(&inst);
        let base = ordering.as_mut().map_or(0, |o| {
            let base = *o.places.entry(inst.id).or_insert(o.count);
            if cell.is_none() {
                o.count += levels.len();
            }
            base
        });
        for (k, level) in levels.iter().enumerate() {
            // made before the skip test, so the ids handed out follow the same order as in `for_display`
            let mut made = level_shapes(level, inst.id, cell, &mut seen);
            if level.place.skip {
                continue;
            }
            for shape in &mut made {
                shape.geometry.id = shape.id.cutting_id();
            }
            for g in &level.part.groups {
                if let Some(Feature::InlayPlug { pocket, .. }) = &g.linked {
                    let own = made.iter().zip(&level.part.loops);
                    plugs.extend(
                        own.filter(|(_, l)| l.grp == Some(g.id))
                            .map(|(shape, _)| (shape.geometry.id, *pocket)),
                    );
                }
            }
            let mut by_source: HashMap<ObjectId, usize> = HashMap::new();
            if !level.part.tabs.is_empty() {
                for (i, shape) in made.iter().enumerate() {
                    by_source.entry(shape.source.shape).or_insert(i);
                }
            }
            // the Part's manual tabs, for the operations placing tabs by hand only: an operation with evenly spaced tabs stays so
            for o in e.ops.iter_mut().filter(|o| o.p.tabs) {
                let Some(v) = o.p.tab_pts.as_mut() else {
                    continue;
                };
                for t in level.part.tabs.iter().filter(|t| t.op == o.id) {
                    if let Some(&i) = by_source.get(&t.s) {
                        v.extend(parts::tab_on(&level.place, t, &made[i].geometry));
                    }
                }
            }
            for (index, shape) in made.into_iter().enumerate() {
                if let Some(o) = &mut ordering {
                    o.slots.push(Slot {
                        shape: shape.source.shape,
                        place: Some(base + k),
                        index,
                        cell: cell.map(|c| o.cell(c)),
                    });
                }
                e.loops.push(shape.geometry);
                if provenance {
                    prov.push(shape.source);
                }
            }
        }
    }
    debug_assert!(ordering.iter().all(|o| o.slots.len() == e.loops.len()));
    if let Some(o) = ordering.filter(|o| o.slots.len() == e.loops.len()) {
        let order = Order::new(d, &defs, &d.cut_order).sorted(&o.slots);
        let mut loops: Vec<Option<LoopData>> = e.loops.drain(..).map(Some).collect();
        e.loops = order.iter().filter_map(|&i| loops[i].take()).collect();
        if provenance {
            prov = order.iter().map(|&i| prov[i]).collect();
        }
    }
    // operations by layer: each shape on an operation's layers (array copies and Part shapes included, hidden layers too) is cut by
    // it, once, as if it were linked; the copy then holds the links only, so expanding it again changes nothing
    if by_layer(d) {
        for l in e.loops.iter_mut() {
            let by: Vec<OperationId> = d
                .ops
                .iter()
                .filter(|o| d.op_cuts_by_layer(o, l) && plugs.get(&l.id) != Some(&o.id))
                .map(|o| o.id)
                .collect();
            for id in by {
                l.add_operation(id);
            }
        }
        for o in e.ops.iter_mut() {
            o.p.layers.clear();
        }
    }
    for l in e.loops.iter_mut() {
        l.arr = None;
    }
    e.arrays.clear();
    e.parts.clear();
    e.instances.clear();
    e.cut_order.clear();
    (Cow::Owned(e), prov)
}

/// The project as it is cut, with where each shape came from (see the module notes).
pub fn for_cutting(d: &ProjectData) -> Expanded<'_> {
    let (mut data, provenance) = cut(d, true);
    crate::flute::project(&mut data, &provenance);
    Expanded { data, provenance }
}

/// The project as it is cut, without provenance: what the generator and the cache keys read.
pub fn cutting(d: &ProjectData) -> Cow<'_, ProjectData> {
    if crate::flute::any_flips(d) {
        // a flipped path is found by the shape it came from
        return for_cutting(d).data;
    }
    cut(d, false).0
}

/// The synthetic shapes the canvas draws (see the module notes): array copies of visible shapes, and the visible shapes of every
/// instance that is not hidden, skipped ones marked.
pub fn for_display(d: &ProjectData) -> DisplayExpanded {
    let mut out = DisplayExpanded::default();
    if plain(d) {
        return out;
    }
    let mut seen = HashSet::new();
    for cp in shape_copies(d) {
        let id = unique(
            &mut seen,
            expanded_id(0, cp.array, cp.cell.col, cp.cell.row, cp.src.get()),
        );
        if d.shape_hidden(&cp.shape) {
            continue;
        }
        let mut l = cp.shape;
        l.id = ObjectId::NONE;
        out.shapes.push(ExpandedShape {
            id,
            geometry: l,
            source: ShapeRef {
                shape: cp.src,
                instance: None,
                within: None,
                cell: Some((cp.array, cp.cell.col, cp.cell.row)),
                skipped: false,
            },
        });
    }
    let defs = Defs::new(d);
    for (inst, cell) in placements_in(d, &defs) {
        for level in defs.levels(&inst) {
            let made = level_shapes(&level, inst.id, cell, &mut seen);
            if level.place.hide {
                continue;
            }
            out.shapes
                .extend(made.into_iter().filter(|s| !d.shape_hidden(&s.geometry)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GridArray, TabPt};
    use crate::opkind::OpKind;
    use crate::shapes::{add_operation, blank_project, new_rect};
    use std::collections::BTreeSet;

    #[test]
    fn synthetic_id_collision_wraps_within_the_reserved_range() {
        let last = SyntheticId(u64::MAX);
        let first = SyntheticId(EXPANDED_ID);
        let mut seen = HashSet::from([last, first]);
        assert_eq!(unique(&mut seen, last).get(), EXPANDED_ID + 1);
    }
    /// A Part of two rectangles (a profile with two manual tabs on the outer one, a pocket on the inner), placed three times: as
    /// made, turned 90° and mirrored; and a plain circle outside the Part in the profile.
    fn project() -> (
        ProjectData,
        crate::ids::OperationId,
        crate::ids::OperationId,
    ) {
        let mut d = blank_project().data;
        d.stock.w = 300.0;
        d.loops
            .push(new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None));
        d.loops
            .push(new_rect([20.0, 15.0], [30.0, 25.0], 0.0, None));
        d.loops.push(shapes::new_circle([200.0, 100.0], 5.0, None));
        crate::ids::normalize(&mut d);
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        add_operation(
            &mut d,
            &crate::selection::Selection::from([a, c]),
            OpKind::Outside,
        );
        let prof = crate::ids::OperationId::from_wire(d.oid).unwrap();
        add_operation(
            &mut d,
            &crate::selection::Selection::from([b]),
            OpKind::Pocket,
        );
        let pocket = crate::ids::OperationId::from_wire(d.oid).unwrap();
        let o = d.ops.iter_mut().find(|o| o.id == prof).unwrap();
        o.p.tabs = true;
        o.p.tab_pts = Some(vec![
            TabPt {
                s: a,
                u: 0.5,
                v: 0.0,
            },
            TabPt {
                s: a,
                u: 1.0,
                v: 0.5,
            },
            TabPt {
                s: c,
                u: 0.0,
                v: 0.5,
            },
        ]);
        let i0 =
            parts::make_part(&mut d, &crate::selection::Selection::from([a, b]), "Panel").unwrap();
        let i1 = parts::duplicate_instance(&mut d, i0, 70.0, 0.0).unwrap();
        d.instances.iter_mut().find(|i| i.id == i1).unwrap().rot_deg = 90.0;
        let i2 = parts::duplicate_instance(&mut d, i0, 140.0, 0.0).unwrap();
        d.instances.iter_mut().find(|i| i.id == i2).unwrap().mirror = true;
        (d, prof, pocket)
    }

    #[test]
    fn cutting_places_every_instance_with_its_tabs_and_ids_above_the_reserved_mark() {
        let (d, prof, pocket) = project();
        let e = for_cutting(&d);
        let x = e.as_ref();
        assert!(x.parts.is_empty() && x.instances.is_empty() && x.arrays.is_empty());
        assert_eq!(
            x.loops.len(),
            1 + 3 * 2,
            "the circle and two shapes per instance"
        );
        assert_eq!(e.provenance.len(), x.loops.len());
        assert!(x.loops[1..]
            .iter()
            .all(|l| l.id.get() >= EXPANDED_ID && l.grp.is_none() && l.ug.is_none()));
        assert_eq!(x.loops.iter().filter(|l| l.uses_operation(prof)).count(), 4);
        assert_eq!(
            x.loops.iter().filter(|l| l.uses_operation(pocket)).count(),
            3
        );
        // the circle's own tab and two per instance
        let tabs = x
            .ops
            .iter()
            .find(|o| o.id == prof)
            .unwrap()
            .p
            .tab_pts
            .clone()
            .unwrap();
        assert_eq!(tabs.len(), 1 + 3 * 2);
        for t in &tabs {
            assert!(
                x.loops.iter().any(|l| l.id == t.s),
                "every tab is on a shape"
            );
        }
        // the turned instance's outer rectangle stands upright
        let turned = &x.loops[3];
        let b = shapes::bbox(turned).unwrap();
        assert!(
            ((b[2] - b[0]) - 20.0).abs() < 1e-6 && ((b[3] - b[1]) - 40.0).abs() < 1e-6,
            "{b:?}"
        );
        // an expanded id never reaches a saved file
        let saved = crate::save_project(&crate::model::ProjectFile {
            app: "patio-cnc".into(),
            v: 1,
            name: String::new(),
            data: x.clone(),
        })
        .unwrap();
        let back = crate::load_project(&saved).unwrap();
        assert!(crate::ids::all_ids(&back.data)
            .iter()
            .all(|&id| id < ObjectId::from_wire(EXPANDED_ID)));
        assert!(back.data.loops.iter().all(|l| l.id.get() < EXPANDED_ID));
    }

    #[test]
    fn expanding_twice_is_expanding_once_and_a_plain_project_is_borrowed() {
        let (d, _, _) = project();
        let once = cutting(&d).into_owned();
        assert!(matches!(cutting(&once), Cow::Borrowed(_)));
        let plain = blank_project().data;
        assert!(matches!(cutting(&plain), Cow::Borrowed(_)));
        assert!(for_display(&plain).shapes.is_empty());
        // the same project expands to the same ids
        assert_eq!(
            cutting(&d).loops.iter().map(|l| l.id).collect::<Vec<_>>(),
            once.loops.iter().map(|l| l.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn skipped_instances_are_drawn_not_cut_and_hidden_ones_are_cut_not_drawn() {
        let (mut d, prof, _) = project();
        let (i0, i1) = (d.instances[0].id, d.instances[1].id);
        d.instances[0].skip = true;
        d.instances[1].hide = true;
        let e = for_cutting(&d);
        let x = e.as_ref();
        assert_eq!(
            x.loops.len(),
            1 + 2 * 2,
            "the skipped instance makes no shape"
        );
        assert!(!e.provenance.iter().any(|r| r.instance == Some(i0)));
        assert!(
            e.provenance.iter().any(|r| r.instance == Some(i1)),
            "the hidden instance is cut"
        );
        assert_eq!(
            x.ops
                .iter()
                .find(|o| o.id == prof)
                .unwrap()
                .p
                .tab_pts
                .as_ref()
                .unwrap()
                .len(),
            1 + 2 * 2,
            "and has no tabs"
        );
        let s = for_display(&d);
        assert_eq!(s.shapes.len(), 2 * 2, "the hidden instance is not drawn");
        let refs = || s.shapes.iter().map(|s| &s.source);
        assert!(
            refs().filter(|r| r.instance == Some(i0)).all(|r| r.skipped)
                && refs().any(|r| r.instance == Some(i0))
        );
        assert!(!refs().any(|r| r.instance == Some(i1)));
        // the shapes both make are the same, point for point, start for start
        for shape in s.shapes.iter().filter(|s| !s.source.skipped) {
            let l = &shape.geometry;
            let k = e
                .provenance
                .iter()
                .position(|q| *q == shape.source)
                .unwrap();
            assert_eq!(
                (&x.loops[k].pts, x.loops[k].start, x.loops[k].id.get()),
                (&l.pts, l.start, shape.id.get())
            );
        }
    }

    #[test]
    fn an_operation_cuts_every_shape_on_its_layers_once_hidden_layers_and_part_shapes_included() {
        let (mut d, prof, pocket) = project();
        d.layers.push(crate::model::Layer {
            id: crate::ids::LayerId::from_wire(7),
            name: "Cut out".into(),
            color: String::new(),
            hidden: true,
            locked: false,
        });
        // a new shape on the layer, linked to nothing; the circle on it and linked to the profile; the Part's inner rectangle on it
        let mut extra = new_rect([250.0, 10.0], [280.0, 40.0], 0.0, None);
        extra.id = ObjectId::from_wire(d.sid + 1);
        d.sid += 1;
        extra.lay = Some(crate::ids::LayerId::from_wire(7));
        d.loops.push(extra);
        let circle = 0; // the Part took the rectangles: the circle is the only top-level shape left
        d.loops[circle].lay = Some(crate::ids::LayerId::from_wire(7));
        let inner = d.parts[0]
            .loops
            .iter()
            .position(|l| l.uses_operation(pocket))
            .unwrap();
        d.parts[0].loops[inner].lay = Some(crate::ids::LayerId::from_wire(7));
        let before = cutting(&d)
            .loops
            .iter()
            .filter(|l| l.uses_operation(prof))
            .count();
        d.ops.iter_mut().find(|o| o.id == prof).unwrap().p.layers =
            vec![crate::ids::LayerId::from_wire(7)];
        let x = cutting(&d);
        // the profile now also cuts the new shape and the three placed inner rectangles; the circle stays one shape, linked once
        assert_eq!(
            x.loops.iter().filter(|l| l.uses_operation(prof)).count(),
            before + 1 + 3
        );
        assert!(x
            .loops
            .iter()
            .all(|l| l.ops.iter().filter(|&&o| o == prof).count() <= 1));
        assert!(
            x.ops.iter().all(|o| o.p.layers.is_empty()),
            "the expansion holds links only"
        );
        assert!(
            matches!(cutting(&x), Cow::Borrowed(_)),
            "expanding twice is expanding once"
        );
        // the project itself is not changed, and says who cuts what
        assert!(!d.loops.last().unwrap().uses_operation(prof));
        assert_eq!(d.cut_by(d.loops.last().unwrap()), vec![prof]);
        assert_eq!(d.cut_by(&d.loops[circle]), vec![prof]);
        assert_eq!(d.cut_by(&d.parts[0].loops[inner]), vec![prof, pocket]);
        assert_eq!(
            d.ops_cutting_layer(crate::ids::LayerId::from_wire(7)).len(),
            1
        );
        // deleting the layer moves its shapes to the first layer and the profile stops cutting it
        let mut gone = d.clone();
        assert!(
            gone.remove_layer(crate::ids::LayerId::from_wire(7))
                && !gone.remove_layer(crate::ids::LayerId::FIRST)
        );
        assert!(
            gone.ops.iter().all(|o| o.p.layers.is_empty())
                && gone.parts[0].loops[inner].lay.is_none()
        );
        assert!(gone.cut_by(gone.loops.last().unwrap()).is_empty());
        // a plain project with an operation by layer is expanded too (nothing else would add the links)
        let mut p = blank_project().data;
        p.loops.push(new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None));
        crate::ids::normalize(&mut p);
        add_operation(&mut p, &BTreeSet::new(), OpKind::Outside);
        p.ops[0].p.layers = vec![crate::ids::LayerId::FIRST];
        assert!(
            cutting(&p).loops[0].uses_operation(p.ops[0].id),
            "layer 0 is the first layer"
        );
    }

    #[test]
    fn an_operation_with_evenly_spaced_tabs_never_gets_the_part_tabs() {
        let (mut d, prof, _) = project();
        d.ops.iter_mut().find(|o| o.id == prof).unwrap().p.tab_pts = None;
        let x = cutting(&d);
        assert!(
            x.ops
                .iter()
                .find(|o| o.id == prof)
                .unwrap()
                .p
                .tab_pts
                .is_none(),
            "auto tab mode stays"
        );
        d.ops.iter_mut().find(|o| o.id == prof).unwrap().p.tabs = false;
        d.ops.iter_mut().find(|o| o.id == prof).unwrap().p.tab_pts = Some(vec![]);
        let x = cutting(&d);
        assert!(
            x.ops
                .iter()
                .find(|o| o.id == prof)
                .unwrap()
                .p
                .tab_pts
                .as_ref()
                .unwrap()
                .is_empty(),
            "tabs off: none added"
        );
    }

    #[test]
    fn a_live_grid_of_an_instance_is_the_same_as_instances_placed_by_hand() {
        let (mut d, _, _) = project();
        d.instances.truncate(1);
        let i0 = d.instances[0].id;
        d.instances[0].arr = Some(1);
        d.arrays.push(GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            sx: 10.0,
            sy: 0.0,
            mir_col_x: true,
            ..GridArray::default()
        });
        let by_grid = cutting(&d).into_owned();
        // the same by hand: one copy 40 + 10 mm along, mirrored about the centre of the original first
        let mut e = d.clone();
        e.arrays.clear();
        e.instances[0].arr = None;
        let b = parts::part_bbox(&e, &e.instances[0]).unwrap();
        let cx = (b[0] + b[2]) / 2.0;
        let mut copy = e.instances[0].clone();
        parts::mirror_placement(&mut copy, true, cx);
        copy.x += 50.0;
        copy.id = ObjectId::NONE;
        e.instances.push(copy);
        crate::ids::normalize(&mut e);
        let by_hand = cutting(&e).into_owned();
        let pts = |x: &ProjectData| {
            x.loops
                .iter()
                .map(|l| (l.pts.clone(), l.start))
                .collect::<Vec<_>>()
        };
        assert_eq!(pts(&by_grid), pts(&by_hand));
        assert!(d.instances.iter().any(|i| i.id == i0));
        // a mixed grid of a shape and an instance lays both out about their joint box
        let mut m = d.clone();
        m.loops[0].arr = Some(1);
        let x = cutting(&m);
        assert_eq!(
            x.loops.len(),
            2 + 2 * 2,
            "the circle and its copy, the instance and its copy"
        );
        let jb = originals_bbox(&m, &m.arrays[0]).unwrap();
        let ib = parts::part_bbox(&m, &m.instances[0]).unwrap();
        assert!(
            jb[0] <= ib[0] && jb[2] >= 205.0 - 1e-9,
            "the joint box spans the instance and the circle: {jb:?}"
        );
    }

    #[test]
    fn ids_of_other_shapes_stay_when_an_instance_is_added_or_skipped() {
        let (mut d, _, _) = project();
        let ids = |d: &ProjectData| {
            for_cutting(d)
                .as_ref()
                .loops
                .iter()
                .zip(for_cutting(d).provenance)
                .map(|(l, r)| (r, l.id))
                .collect::<Vec<_>>()
        };
        let before = ids(&d);
        let i0 = d.instances[0].id;
        parts::duplicate_instance(&mut d, i0, 0.0, 60.0);
        d.instances[1].skip = true;
        let after = ids(&d);
        for (r, id) in &after {
            if let Some((_, was)) = before.iter().find(|(q, _)| q == r) {
                assert_eq!(id, was);
            }
        }
    }
}
