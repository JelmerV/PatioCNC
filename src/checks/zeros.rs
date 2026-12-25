//! Whether the files of a job are zeroed the same way: every sheet has a program of its own, with its own Z zero.
use super::{Finding, Kind};
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::sheets;

/// Sheet `k` when its Z0 is in another place than that of the first sheet that is cut.
pub(super) fn zeros(d: &ProjectData, k: usize, _: &ProjectData) -> Vec<Finding> {
    let all = sheets::all(d);
    let other = |i: usize| match (all.get(i), all.get(k)) {
        (Some(a), Some(b)) => !sheets::same_z_zero(a.stock, b.stock),
        _ => false,
    };
    // looked at first: which sheets are cut takes longer to find out
    if !(0..k).any(other) {
        return vec![];
    }
    let jobs = sheets::jobs(d);
    let Some(first) = jobs.iter().find(|j| j.cuts()).map(|j| j.index) else {
        return vec![];
    };
    if !other(first) {
        return vec![];
    }
    vec![Finding {
        sheet: None,
        kind: Kind::ZeroMismatch,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: 1,
        clamps: vec![],
        msg: tr_f(
            "{sheet} has another Z zero than {first}. If you zero both files in the same place, one of them cuts too deep or in the air. Give both sheets the same Z zero, or set Z0 again before this file.",
            &[
                ("sheet", &sheets::numbered(d, k)),
                ("first", &sheets::numbered(d, first)),
            ],
        ),
    }]
}
