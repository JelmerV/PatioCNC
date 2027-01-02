//! Live arrays whose originals become a group or stop being one: the array stays live when that changes nothing that is cut, else it
//! is flattened, so its copies are never lost.
use crate::ids::OperationId;
use crate::model::ProjectData;

/// What is cut: the outlines, by which operations, and where they start, sorted.
type Cuts = Vec<(Vec<i64>, Vec<OperationId>, Option<[u64; 2]>)>;

fn cuts(d: &ProjectData) -> Cuts {
    let mut all: Cuts = (crate::expand::cutting(d).loops.iter())
        .map(|l| {
            let start = crate::shapes::places::start_point(l);
            (
                l.pts.to_vec(),
                l.ops.clone(),
                start.map(|p| p.map(f64::to_bits)),
            )
        })
        .collect();
    all.sort_unstable();
    all
}

/// Whether live array `id` makes copies.
pub(super) fn has_copies(d: &ProjectData, id: i64) -> bool {
    (d.arrays.iter()).any(|g| g.id == id && g.cell_count() > 1)
}

/// The project `flat` makes, the live arrays flattened before the change, when it is to be taken rather than `live`: `before` after the
/// change with its arrays kept. None, so `live` it is, when that cuts exactly what `before` does.
pub(super) fn flattened(
    before: &ProjectData,
    live: &ProjectData,
    flat: impl FnOnce() -> ProjectData,
) -> Option<ProjectData> {
    (cuts(live) != cuts(before)).then(flat)
}
