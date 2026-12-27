//! Why an action cannot run now: the reasons its button, menu entry and key give.
use super::{Action, ActionId, App, Group};
use patiocnc_core::drawing_export;
use patiocnc_core::i18n::tr;

impl App {
    /// Whether `a` does nothing now, as Undo: something is dragged on the drawing, and would go on with what the action changed.
    pub(super) fn waits_for_drag(&self, a: &Action) -> bool {
        use Group::{Draw, Edit, Generate, Modify, Operations};
        let edits = matches!(a.group, Edit | Draw | Modify | Generate | Operations);
        self.canvas.dragging() && (edits || a.id == ActionId::Arrange)
    }
}

pub(super) fn ok(_: &App) -> Option<String> {
    None
}
pub(super) fn some(r: Option<&'static str>) -> Option<String> {
    r.map(|k| tr(k).to_string())
}
pub(super) fn sel_why(a: &App) -> Option<String> {
    // a placed Part instance counts as something selected too
    let d = a.doc.data();
    if d.instances
        .iter()
        .any(|i| a.doc.selection().contains(&i.id))
    {
        return None;
    }
    some(patiocnc_core::why::selection(d, a.doc.selection()))
}
pub(super) fn delete_why(a: &App) -> Option<String> {
    sel_why(a).or_else(|| {
        some(patiocnc_core::workflow::delete_why(
            a.ui.step,
            a.lists_operations(),
        ))
    })
}
pub(super) fn inst_why(a: &App) -> Option<String> {
    some(patiocnc_core::why::instances(
        a.doc.data(),
        a.doc.selection(),
    ))
}
pub(super) fn free_why(a: &App) -> Option<String> {
    if a.doc.selection().is_empty() {
        return Some(tr("Select a shape first").into());
    }
    some(patiocnc_core::why::movable(a.doc.data(), a.doc.selection()))
}
/// Copies of the selection: something, and no shape of a Part without the Part.
pub(super) fn copy_why(a: &App) -> Option<String> {
    if a.doc.selection().is_empty() {
        return Some(tr("Select a shape first").into());
    }
    some(patiocnc_core::why::group_shape(
        a.doc.data(),
        a.doc.selection(),
    ))
}
pub(super) fn mirror_copy_why(a: &App) -> Option<String> {
    some(patiocnc_core::why::mirror_copy(
        a.doc.data(),
        a.doc.selection(),
    ))
}
pub(super) fn export_why(a: &App) -> Option<String> {
    let can = a.tp.state.output.is_some() || (!a.doc.data().ops.is_empty() && a.gen_stale());
    some(patiocnc_core::why::toolpath(
        can,
        false,
        a.tp.state.gen_error.as_deref(),
    ))
    .or_else(|| {
        some(crate::reliefgen::out_of_date(
            &a.ctx,
            a.doc.edit_ver(),
            a.doc.data(),
        ))
    })
}
/// What the Export button does: the plug pieces get files of their own.
pub(super) fn export_tip(a: &App) -> String {
    if a.tp.state.pieces.is_empty() {
        tr("Save the G-code to a file").into()
    } else {
        tr("Save the G-code to files: one for the main stock and one for each plug piece").into()
    }
}
pub(super) fn drawing_export_why(a: &App) -> Option<String> {
    (!drawing_export::can_export(a.doc.data(), None))
        .then(|| tr("There are no visible contours to export").into())
}
pub(super) fn selection_export_why(a: &App) -> Option<String> {
    let (d, sel) = (a.doc.data(), a.doc.selection());
    if !drawing_export::can_export(d, Some(sel)) {
        return Some(tr("Select a shape first").into());
    }
    some(patiocnc_core::why::group_shape(d, sel))
}
pub(super) fn sheet_why(a: &App) -> Option<String> {
    if a.setup_sheet_pending() {
        return Some(tr("Preparing setup sheet…").into());
    }
    // The click can start generation before the idle delay in Design.
    if a.gen_deferred() && !a.doc.data().ops.is_empty() {
        return None;
    }
    some(patiocnc_core::why::toolpath(
        a.tp.state.output.is_some(),
        a.gen_stale(),
        a.tp.state.gen_error.as_deref(),
    ))
}
