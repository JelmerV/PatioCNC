//! What the app says once an export has written its files.
use crate::app::{ExportDone, Level};
use patiocnc_core::i18n::tr_f;

/// None: one whole program was written, and there is nothing to say about it.
pub(super) fn said(done: &ExportDone) -> Option<(Level, String)> {
    if !done.split && done.names.len() < 2 && done.left_out.is_empty() {
        return None;
    }
    let names = done.names.join(", ");
    let n = done.names.len();
    let mut said = match n {
        1 => tr_f("Saved {names}.", &[("names", &names)]),
        _ if done.split => tr_f(
            "Saved {n} files: {names}. Each file is complete: check the note at its top before you start it.",
            &[("n", &n), ("names", &names)],
        ),
        _ => tr_f(
            "Saved {n} files: {names}. Each sheet has its own work zero.",
            &[("n", &n), ("names", &names)],
        ),
    };
    if !done.left_out.is_empty() {
        let sheets = done.left_out.join(", ");
        said = format!(
            "{said} {}",
            tr_f("Not exported: {sheets}.", &[("sheets", &sheets)])
        );
    }
    for warning in &done.warnings {
        said = format!("{said} {warning}");
    }
    let level = match done.warnings.is_empty() {
        true => Level::Info,
        false => Level::Warning,
    };
    Some((level, said))
}
