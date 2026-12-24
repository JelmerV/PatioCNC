//! Stable shape ids. A shape's id (`LoopData::id`) stays with it when the shape list is reordered, so a tab
//! anchored to it (`TabPt::s`) keeps pointing at the same shape.
//!
//! Real ids live in `1..EXPANDED_ID`; `EXPANDED_ID` starts the range expansion reserves for the synthetic
//! shapes it makes, so a real shape can never be mistaken for one. `ProjectData::sid` is the last id handed out
//! ([`fresh`]), never lowered by undo; [`normalize`] keeps it below `EXPANDED_ID` and at least as large as
//! every id in use.

use crate::selection::Selection;
use std::collections::HashSet;

use crate::model::ProjectData;

/// An operation identifier, stored as a bare JSON integer.
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct OperationId(i64);

impl OperationId {
    /// Operation references use zero for an absent operation.
    pub const fn from_wire(value: i64) -> Option<Self> {
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }

    pub const fn get(self) -> i64 {
        self.0
    }

    /// The id an allocation counter hands out: never zero.
    pub(crate) const fn allocated(counter: i64) -> Self {
        Self(if counter == 0 { 1 } else { counter })
    }
}

impl std::fmt::Display for OperationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl ProjectData {
    /// Reserve an operation id above the saved counter and all existing operations.
    pub fn new_operation_id(&mut self) -> OperationId {
        let highest = self.ops.iter().map(|op| op.id.get()).max().unwrap_or(0);
        self.oid = self.oid.max(highest) + 1;
        OperationId(self.oid)
    }
}

/// A drawing layer identifier, stored as a bare JSON integer.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct LayerId(i64);

impl LayerId {
    pub const FIRST: Self = Self(0);

    pub const fn from_wire(value: i64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> i64 {
        self.0
    }
}

impl std::fmt::Display for LayerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A shared shape, Part or instance identifier, stored as a bare JSON integer.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct ObjectId(u64);

impl ObjectId {
    /// Missing on input, or an unanchored manual tab.
    pub const NONE: Self = Self(0);

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    pub(crate) const fn is_real(self) -> bool {
        self.0 != 0 && self.0 < EXPANDED_ID
    }

    /// Retain malformed and reserved values until project normalization.
    pub const fn from_wire(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for ObjectId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The first id expansion reserves for the shapes it makes; every real shape's id is below it.
pub const EXPANDED_ID: u64 = 1 << 63;

/// The first id after `from` that is valid and not in `used`, wrapping back to 1 if the high end of the range is
/// reached (a project can never hold that many shapes).
fn next_free(from: u64, used: &HashSet<ObjectId>) -> u64 {
    let mut id = if from >= EXPANDED_ID - 1 { 1 } else { from + 1 };
    while used.contains(&ObjectId(id)) {
        id = if id >= EXPANDED_ID - 1 { 1 } else { id + 1 };
    }
    id
}

/// Every id slot of the project that draws from the shape-id counter, in a fixed order: the top-level shapes, then each Part's id
/// and its shapes, then the instances, then the instances nested in Parts, then the sheets. They all share one id space,
/// so a selection can carry a plain id.
fn id_slots(d: &mut ProjectData) -> Vec<&mut ObjectId> {
    let mut v: Vec<&mut ObjectId> = d.loops.iter_mut().map(|l| &mut l.id).collect();
    let mut nested = Vec::new();
    for p in d.parts.iter_mut() {
        v.push(&mut p.id);
        v.extend(p.loops.iter_mut().map(|l| &mut l.id));
        nested.extend(p.children.iter_mut().map(|c| &mut c.id));
    }
    v.extend(d.instances.iter_mut().map(|i| &mut i.id));
    v.extend(nested);
    v.extend(d.sheets.iter_mut().map(|s| &mut s.id));
    v
}

/// Every valid id in use: shapes, Parts, Part shapes and instances, nested ones included, and sheets.
pub fn all_ids(d: &ProjectData) -> HashSet<ObjectId> {
    let shapes = d.loops.iter().map(|l| l.id);
    let parts = d
        .parts
        .iter()
        .flat_map(|p| std::iter::once(p.id).chain(p.loops.iter().map(|l| l.id)));
    let insts = d
        .instances
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.children))
        .map(|i| i.id);
    shapes
        .chain(parts)
        .chain(insts)
        .chain(d.sheets.iter().map(|s| s.id))
        .filter(|&id| id.is_real())
        .collect()
}

fn ids_for_allocation(d: &ProjectData) -> HashSet<ObjectId> {
    let mut ids = all_ids(d);
    // Missing feature sources stay missing. A legacy shape awaiting an ID, or a new
    // shape added after deleting a source, must never acquire a dangling reference.
    ids.extend(
        d.groups
            .iter()
            .chain(d.parts.iter().flat_map(|part| &part.groups))
            .filter_map(|group| group.linked.as_ref())
            .flat_map(|feature| feature.sources())
            .filter(|id| id.is_real()),
    );
    ids
}

/// Gives every shape in `d.loops` (and every Part, Part shape and instance, which share the id space) a valid, unique id: one
/// that is 0, `>= EXPANDED_ID`, or a repeat of an id an earlier slot already has is given the next free id, in slot order (shapes,
/// then Parts with their shapes, then instances, then nested ones, then sheets); the first slot with a given valid id keeps it. Then `sid`
/// is kept below
/// `EXPANDED_ID` and at least as large as every id in use, so [`fresh`] never hands one out again. The instances of a renumbered
/// Part and the manual tabs on a renumbered Part shape follow it ([`follow_renumbered_parts`]), and so do the plugs put on a
/// renumbered sheet; a generated set's record and a
/// text's source that name a repeated shape id are dropped, not kept on the first (`model::generated::drop_ambiguous`).
/// Deterministic, and a second call changes nothing.
pub fn normalize(d: &mut ProjectData) {
    // the cutting order names what is there: a mark of something gone must not pass to a shape that gets its id now
    crate::cut_order::forget_missing(d);
    // what names an id two shapes share is dropped while both still have it: once one is renumbered the other would pass for
    // the shape that was meant
    crate::model::generated::drop_ambiguous(d);
    let before = part_ids(d);
    let sheets: Vec<ObjectId> = d.sheets.iter().map(|s| s.id).collect();
    let mut used = ids_for_allocation(d);
    // Hand out ids above everything already in the file (and above a valid `sid`), never from 1, so a repeated run sees
    // exactly the ids it made and cannot shuffle them. A corrupt `sid >= EXPANDED_ID` is discarded so the counter stays clean.
    let base_sid = if d.sid < EXPANDED_ID { d.sid } else { 0 };
    let mut next = used
        .iter()
        .map(|id| id.get())
        .max()
        .unwrap_or(0)
        .max(base_sid);
    let mut seen: HashSet<ObjectId> = HashSet::new();
    for id in id_slots(d) {
        if id.is_real() && seen.insert(*id) {
            continue;
        }
        let n = next_free(next, &used);
        *id = ObjectId(n);
        used.insert(*id);
        next = next.max(n);
    }
    d.sid = used
        .iter()
        .map(|id| id.get())
        .max()
        .unwrap_or(0)
        .max(base_sid);
    follow_renumbered_parts(d, &before);
    follow_renumbered_sheets(d, &sheets);
}

/// Points a plug's sheet at the id [`normalize`] gave that sheet; `before` are the ids of the sheets until then. An id that two sheets
/// shared stays with the one that kept it, or the first.
fn follow_renumbered_sheets(d: &mut ProjectData, before: &[ObjectId]) {
    let now: Vec<ObjectId> = d.sheets.iter().map(|s| s.id).collect();
    for o in &mut d.ops {
        let Some(old) = o.p.sheet.filter(|id| id.is_real() && !now.contains(id)) else {
            continue;
        };
        if let Some(new) = (before.iter().position(|id| *id == old)).and_then(|k| now.get(k)) {
            o.p.sheet = Some(*new);
        }
    }
}

/// The ids of every Part and of its shapes, in Part order, before [`normalize`] hands out new ones.
fn part_ids(d: &ProjectData) -> Vec<(ObjectId, Vec<ObjectId>)> {
    d.parts
        .iter()
        .map(|p| (p.id, p.loops.iter().map(|l| l.id).collect()))
        .collect()
}

/// Points the references to a Part, or to a Part shape, at the id [`normalize`] gave it: an instance follows its Part and a Part's
/// manual tab follows its shape. Only when no Part (no shape of that Part) kept the old id, so a reference that two of them shared
/// stays with the one that kept it; of two renumbered ones that shared it, the first takes it.
fn follow_renumbered_parts(d: &mut ProjectData, before: &[(ObjectId, Vec<ObjectId>)]) {
    for (k, (old, old_loops)) in before.iter().enumerate() {
        let Some(new) = d.parts.get(k).map(|p| p.id) else {
            continue;
        };
        if *old != new && !d.parts.iter().any(|p| p.id == *old) {
            let nested = d.parts.iter_mut().flat_map(|p| p.children.iter_mut());
            for i in d.instances.iter_mut().chain(nested) {
                if i.part == *old {
                    i.part = new;
                }
            }
        }
        let Some(p) = d.parts.get_mut(k) else {
            continue;
        };
        for (j, old_s) in old_loops.iter().enumerate() {
            let Some(new_s) = p.loops.get(j).map(|l| l.id) else {
                continue;
            };
            if *old_s != new_s && !p.loops.iter().any(|l| l.id == *old_s) {
                for t in p.tabs.iter_mut().filter(|t| t.s == *old_s) {
                    t.s = new_s;
                }
            }
        }
    }
}

/// Hands out one id no shape, Part, instance or sheet uses, below `EXPANDED_ID`, and records it in `d.sid`.
pub fn fresh(d: &mut ProjectData) -> ObjectId {
    Fresh::new(d).next(d)
}

/// [`fresh`] for many ids at once: what is in use is read from the project one time.
pub(crate) struct Fresh(HashSet<ObjectId>);

impl Fresh {
    pub fn new(d: &ProjectData) -> Self {
        Self(ids_for_allocation(d))
    }

    pub fn next(&mut self, d: &mut ProjectData) -> ObjectId {
        let id = ObjectId(next_free(d.sid.min(EXPANDED_ID - 1), &self.0));
        d.sid = id.0;
        self.0.insert(id);
        id
    }
}

/// The indices in `d.loops`, in loop order, whose shape id is in `sel`.
pub fn positions(d: &ProjectData, sel: &Selection) -> Vec<usize> {
    if sel.is_empty() {
        return Vec::new();
    }
    d.loops
        .iter()
        .enumerate()
        .filter(|(_, l)| sel.contains(&l.id))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LoopData;

    #[test]
    fn object_ids_keep_the_full_unsigned_wire_range_until_normalization() {
        for raw in [0, 1, EXPANDED_ID - 1, EXPANDED_ID, u64::MAX] {
            let json = raw.to_string();
            let id: ObjectId = serde_json::from_str(&json).unwrap();
            assert_eq!(id.get(), raw);
            assert_eq!(serde_json::to_string(&id).unwrap(), json);
        }
        assert!(serde_json::from_str::<ObjectId>("-1").is_err());
        let shape = serde_json::to_value(LoopData::default()).unwrap();
        assert!(shape.get("id").is_none());
    }

    #[test]
    fn zero_means_an_absent_operation_and_a_real_first_layer() {
        assert_eq!(OperationId::from_wire(0), None);
        assert_eq!(LayerId::from_wire(0), LayerId::FIRST);
        assert_eq!(serde_json::to_string(&LayerId::FIRST).unwrap(), "0");
        for raw in [-3, 7] {
            let op = OperationId::from_wire(raw).unwrap();
            assert_eq!(op.get(), raw);
            assert_eq!(serde_json::to_string(&op).unwrap(), raw.to_string());
            assert_eq!(
                serde_json::from_str::<OperationId>(&raw.to_string()).unwrap(),
                op
            );
        }
    }

    #[test]
    fn operation_allocation_respects_live_ids_and_reservations() {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        d.oid = 0;
        assert_eq!(d.new_operation_id().get(), 3);
        assert_eq!(d.new_operation_id().get(), 4);
        d.oid = 100;
        assert_eq!(d.new_operation_id().get(), 101);
        assert_eq!(d.oid, 101);
    }

    fn loops(ids: &[u64]) -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        d.loops = ids
            .iter()
            .map(|&id| LoopData {
                id: ObjectId::from_wire(id),
                ..Default::default()
            })
            .collect();
        d
    }

    fn ids(d: &ProjectData) -> Vec<u64> {
        d.loops.iter().map(|l| l.id.get()).collect()
    }

    #[test]
    fn zero_id_gets_a_fresh_id() {
        let mut d = loops(&[0]);
        normalize(&mut d);
        assert!(d.loops[0].id > ObjectId::NONE && d.loops[0].id < ObjectId::from_wire(EXPANDED_ID));
        assert_eq!(d.sid, d.loops[0].id.get());
    }

    #[test]
    fn expanded_id_and_max_are_clamped_below() {
        let mut d = loops(&[EXPANDED_ID, u64::MAX]);
        normalize(&mut d);
        assert!(ids(&d).iter().all(|&id| id > 0 && id < EXPANDED_ID));
        assert_ne!(d.loops[0].id, d.loops[1].id);
    }

    #[test]
    fn duplicates_keep_the_first_and_reassign_the_rest() {
        let mut d = loops(&[7, 7, 7, 9]);
        normalize(&mut d);
        let got = ids(&d);
        assert_eq!(got[0], 7, "the first shape keeps its id");
        assert_ne!(got[1], 7);
        assert_ne!(got[2], 7);
        assert_eq!(got[3], 9, "a later, distinct id is left alone");
        let mut sorted = got.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 4, "all ids are unique");
    }

    #[test]
    fn sid_above_expanded_is_clamped_and_lifted_above_ids() {
        let mut d = loops(&[3, 4]);
        d.sid = u64::MAX;
        normalize(&mut d);
        assert!(d.sid < EXPANDED_ID);
        assert!(d.sid >= 4, "sid is not below the largest id in use");
    }

    #[test]
    fn sid_is_raised_above_surviving_ids() {
        let mut d = loops(&[11, 12]);
        d.sid = 1;
        normalize(&mut d);
        assert_eq!(d.sid, 12);
    }

    #[test]
    fn normalize_is_deterministic_and_idempotent() {
        let mut a = loops(&[5, 0, 5, EXPANDED_ID, 2, 5]);
        let mut b = a.clone();
        normalize(&mut a);
        normalize(&mut b);
        assert_eq!(ids(&a), ids(&b), "same input, same order, same ids");
        let once = ids(&a);
        let sid_once = a.sid;
        normalize(&mut a);
        assert_eq!(ids(&a), once, "a second run changes nothing");
        assert_eq!(a.sid, sid_once);
    }

    #[test]
    fn fresh_ids_are_unique_and_below_expanded() {
        let mut d = loops(&[1, 2]);
        d.sid = EXPANDED_ID - 1;
        let f = fresh(&mut d);
        assert!(f > ObjectId::NONE && f < ObjectId::from_wire(EXPANDED_ID));
        assert!(!ids(&d).contains(&f.get()));

        let mut d = loops(&[]);
        let mut got = Vec::new();
        for _ in 0..5 {
            got.push(fresh(&mut d));
        }
        let mut sorted = got.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), got.len(), "fresh ids are unique");
        assert!(got
            .iter()
            .all(|&id| id > ObjectId::NONE && id < ObjectId::from_wire(EXPANDED_ID)));
    }

    #[test]
    fn a_plug_follows_its_renumbered_sheet() {
        let mut blank = crate::shapes::blank_project().data;
        blank.loops = loops(&[1]).loops;
        let all = blank.loops.iter().map(|l| l.id).collect();
        crate::shapes::add_operation(&mut blank, &all, crate::opkind::OpKind::Online);
        let sheet = |id: u64| crate::model::Sheet {
            id: ObjectId::from_wire(id),
            x: 0.0,
            y: 0.0,
            stock: blank.stock.clone(),
            clamps: None,
        };
        let on = |id: u64| {
            let mut o = blank.ops[0].clone();
            o.p.sheet = Some(ObjectId::from_wire(id));
            o
        };
        // a shape has the id of the second sheet
        let mut d = loops(&[5]);
        d.sheets = vec![sheet(4), sheet(5)];
        d.ops = vec![on(4), on(5), on(9), on(0)];
        normalize(&mut d);
        assert_ne!(d.sheets[1].id.get(), 5);
        let now: Vec<_> = d.ops.iter().map(|o| o.p.sheet).collect();
        let was = |id| Some(ObjectId::from_wire(id));
        assert_eq!(now, [was(4), Some(d.sheets[1].id), was(9), was(0)]);
    }

    #[test]
    fn references_follow_a_renumbered_part_unless_another_part_kept_the_id() {
        use crate::model::{PartDef, PartInstance, PartTabPt};
        let part = |id: u64, shape: u64| PartDef {
            id: ObjectId::from_wire(id),
            loops: vec![LoopData {
                id: ObjectId::from_wire(shape),
                ..Default::default()
            }],
            tabs: vec![PartTabPt {
                op: crate::ids::OperationId::from_wire(1).unwrap(),
                s: ObjectId::from_wire(shape),
                x: 0.0,
                y: 0.0,
            }],
            ..PartDef::default()
        };
        let inst = |id: u64, part: u64| PartInstance {
            id: ObjectId::from_wire(id),
            part: ObjectId::from_wire(part),
            ..PartInstance::default()
        };
        // two Parts with one id: the first keeps it and its instances, the second is renumbered without taking them
        let mut d = loops(&[1]);
        d.parts = vec![part(5, 6), part(5, 7)];
        d.instances = vec![inst(9, 5)];
        normalize(&mut d);
        assert_eq!(d.parts[0].id, ObjectId::from_wire(5));
        assert_ne!(d.parts[1].id.get(), 5);
        assert_eq!(d.instances[0].part, ObjectId::from_wire(5));
        // a group in a group follows its definition, unless another kept the id
        let mut d = loops(&[5]);
        d.parts = vec![part(3, 6), part(5, 7)];
        d.parts[0].children = vec![inst(8, 5)];
        d.instances = vec![inst(9, 3)];
        normalize(&mut d);
        let new = d.parts[1].id;
        assert_ne!(new.get(), 5, "a shape has that id");
        assert_eq!(d.parts[0].children[0].part, new);
        let mut d = loops(&[]);
        d.parts = vec![part(3, 6), part(5, 7), part(5, 10)];
        d.parts[0].children = vec![inst(8, 5)];
        d.instances = vec![inst(9, 3)];
        normalize(&mut d);
        assert_eq!(d.parts[0].children[0].part.get(), 5);
        // a Part shape that repeats the id of a shape in another Part is renumbered, and its tab follows it
        let mut d = loops(&[]);
        d.parts = vec![part(2, 3), part(4, 3)];
        normalize(&mut d);
        let s = d.parts[1].loops[0].id;
        assert_ne!(s.get(), 3);
        assert_eq!(
            (d.parts[0].tabs[0].s, d.parts[1].tabs[0].s),
            (ObjectId::from_wire(3), s)
        );
        let once = d.clone();
        normalize(&mut d);
        assert_eq!(d, once, "a second run changes nothing");
    }

    #[test]
    fn positions_follow_loop_order() {
        let mut d = loops(&[4, 5, 6]);
        normalize(&mut d);
        let all: Selection = ids(&d).into_iter().map(ObjectId::from_wire).collect();
        assert_eq!(positions(&d, &all), vec![0, 1, 2]);
        let some: Selection = [d.loops[2].id, d.loops[0].id].into_iter().collect();
        assert_eq!(
            positions(&d, &some),
            vec![0, 2],
            "selected ids come back in list order"
        );
        assert!(positions(&d, &Selection::new()).is_empty());
    }
}
