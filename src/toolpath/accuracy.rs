//! The job accuracy (decision CVD3) and its stage budget (CV0): the largest nominal deviation, in mm, the cut may make from the
//! designed geometry, split evenly between the source (import and design conversions, a native shape's `ce`), the motion
//! (lowering curves to points, chords of arcs on a post without arcs), the kernel (micrometre rounding and compensation) and
//! the post (rounding of the final text). It bounds the computation, not the machine: deflection, backlash, calibration,
//! runout and the controller's following error are not in it.
//!
//! A job without native shapes cuts as it always has: the accuracy only decides how their curves are read (CV3a), and
//! later how they are cut (CV3b–d).
use crate::model::ProjectData;
use serde::Serialize;

/// The job accuracy when the project does not set one (mm).
pub const DEFAULT_MM: f64 = 0.02;
/// The finest job accuracy a project may set (mm).
pub const MIN_MM: f64 = 0.005;
/// The coarsest job accuracy a project may set (mm).
pub const MAX_MM: f64 = 0.10;

/// A job accuracy within [`MIN_MM`, `MAX_MM`] and its stage shares.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Budget {
    job: f64,
}

impl Default for Budget {
    fn default() -> Self {
        Budget { job: DEFAULT_MM }
    }
}

impl Budget {
    /// The budget of `mm`, or `None` when it is not a number within [`MIN_MM`, `MAX_MM`].
    pub fn new(mm: f64) -> Option<Budget> {
        (MIN_MM..=MAX_MM)
            .contains(&mm)
            .then_some(Budget { job: mm })
    }

    /// The project's job accuracy ([`DEFAULT_MM`] when it sets none), or the value it sets when that is out of range.
    pub fn of(data: &ProjectData) -> Result<Budget, f64> {
        match data.job.acc {
            None => Ok(Budget::default()),
            Some(v) => Budget::new(v).ok_or(v),
        }
    }

    /// The job accuracy (mm).
    pub fn job(&self) -> f64 {
        self.job
    }

    /// Each stage's share (mm): a quarter of the job accuracy.
    fn share(&self) -> f64 {
        self.job / 4.0
    }

    /// What the source may be off by: a native shape's accumulated bound `ce` (mm).
    pub fn source(&self) -> f64 {
        self.share()
    }

    /// What lowering a curve to points may spend (mm): the tolerance a native shape is read at.
    pub fn motion(&self) -> f64 {
        self.share()
    }

    /// What micrometre rounding and compensation may spend (mm).
    pub fn kernel(&self) -> f64 {
        self.share()
    }

    /// What the final text's rounding may spend (mm).
    pub fn post(&self) -> f64 {
        self.share()
    }
}

/// The warning for native shapes an operation cuts whose accumulated bound `ce` is more than the job accuracy leaves for the
/// source ([`Budget::source`]): the cut can be off by that much, whatever the later stages do.
pub(super) fn curve_note(data: &ProjectData) -> Option<super::note::Note> {
    let budget = Budget::of(data).unwrap_or_default();
    let over: Vec<f64> = data
        .loops
        .iter()
        .filter(|l| data.ops.iter().any(|o| l.uses_operation(o.id)))
        .filter_map(|l| l.native()?.error_bound())
        .filter(|ce| *ce > budget.source())
        .collect();
    let worst = over.iter().copied().fold(0.0, f64::max);
    (!over.is_empty()).then(|| {
        super::note::Note::warning(crate::i18n::tr_nf(
            over.len() as u64,
            "⚠ {n} curved shape is only known within {ce} mm, more than the job accuracy leaves for the drawing ({share} mm).",
            "⚠ {n} curved shapes are only known within {ce} mm, more than the job accuracy leaves for the drawing ({share} mm).",
            &[("ce", &super::to_fixed(worst, 4)), ("share", &super::to_fixed(budget.source(), 4))],
        ))
        .code(super::note::NoteCode::CurveAccuracy)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_splits_into_the_approved_shares() {
        let b = Budget::default();
        assert_eq!(b.job(), 0.02);
        for s in [b.source(), b.motion(), b.kernel(), b.post()] {
            assert_eq!(s, 0.005);
        }
        // the default reads native shapes at the tolerance their points are derived at: the same points
        assert_eq!(b.motion(), crate::model::native::DERIVE_TOL_MM);
    }

    #[test]
    fn a_project_sets_its_accuracy_within_the_range() {
        let mut d = crate::shapes::blank_project().data;
        assert_eq!(Budget::of(&d), Ok(Budget::default()));
        for (v, ok) in [
            (0.005, true),
            (0.1, true),
            (0.04, true),
            (0.004, false),
            (0.11, false),
            (f64::NAN, false),
            (-0.02, false),
        ] {
            d.job.acc = Some(v);
            assert_eq!(Budget::of(&d).is_ok(), ok, "{v}");
        }
        d.job.acc = Some(0.04);
        assert_eq!(Budget::of(&d).map(|b| b.motion()), Ok(0.01));
    }
}
