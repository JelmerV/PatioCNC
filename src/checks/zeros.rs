//! Whether the files of a job are zeroed the same way: an inlay plug's own piece has a program of its own, with its own Z zero.
use super::{op_name, Finding, Kind};
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::toolpath::Output;

/// The plug pieces with their Z0 in another place than the main stock's (a piece's own job has no pieces, so only the main one says it).
pub(super) fn zeros(d: &ProjectData, _: &Output) -> Vec<Finding> {
    crate::pieces::other_z_zero(d)
        .map(|k| Finding { remedy: None,
            kind: Kind::ZeroMismatch,
            op: Some(k),
            mv: None,
            at: [0.0; 3],
            count: 1,
            clamps: vec![],
            msg: tr_f(
                "{op}: its piece has another Z zero than the main stock. Zeroed in the same place, one of the two cuts too deep or in the air. Give both the same Z zero, or set Z0 again before its file.",
                &[("op", &op_name(d, k))],
            ),
        })
        .collect()
}
