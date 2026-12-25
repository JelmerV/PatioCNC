//! Live arrays whose originals become a group or stop being one: the array stays live when that changes nothing that is cut, else it
//! is flattened, so its copies are never lost.
use crate::ids::OperationId;
use crate::model::ProjectData;

/// What is cut, in order: the outlines, by which operations, and where they start.
type Cuts = Vec<(Vec<i64>, Vec<OperationId>, Option<u64>)>;

fn cuts(d: &ProjectData) -> Cuts {
    (crate::expand::cutting(d).loops.iter())
        .map(|l| (l.pts.clone(), l.ops.clone(), l.start.map(f64::to_bits)))
        .collect()
}

/// Whether live array `id` makes copies.
pub(super) fn has_copies(d: &ProjectData, id: i64) -> bool {
    (d.arrays.iter()).any(|g| g.id == id && g.cell_count() > 1)
}

/// The project `flat` makes, the live arrays flattened before the change, when it is to be taken rather than `live`: `before` after the
/// change with its arrays kept. None, so `live` it is, when that cuts exactly what `before` does in the same order, or when it cuts
/// the same and the order changes in `flat` as well.
pub(super) fn flattened(
    before: &ProjectData,
    live: &ProjectData,
    flat: impl FnOnce() -> ProjectData,
) -> Option<ProjectData> {
    let (mut was, mut now) = (cuts(before), cuts(live));
    if now == was {
        return None;
    }
    let flat = flat();
    if cuts(&flat) == was {
        return Some(flat);
    }
    now.sort();
    was.sort();
    (now != was).then_some(flat)
}
