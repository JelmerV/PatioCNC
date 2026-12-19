//! Re-export of the independent motion cross-check from [`patio_verify::crosscheck`].
pub use patio_verify::crosscheck::{Checker, Tol, ON_CIRCLE};

use crate::program::Event;
use crate::verify::ReadBack;

/// [`Checker::new`] with the failure texts in the app's language (`Checker::new` itself, in `patio-verify`, words them in English).
pub fn checker<'a>(
    events: &'a [Event],
    source: &'a [Option<usize>],
    rb: &ReadBack,
    tol: Tol,
) -> Checker<'a> {
    Checker::new_with(events, source, rb, tol, &crate::verify::CORE_I18N)
}
