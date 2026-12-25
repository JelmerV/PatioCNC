//! The group commands (`commands::groups`): what only changes the groups cuts every shape as before, byte for byte, and group then
//! ungroup gives the project back. Copies and resizing leave the rest alone. What cannot be done is refused with a reason and changes
//! nothing.
use super::group_cuts::{grid, keeps_program, program, same_work, shape_kinds, shapes_cut, Rng};
use patiocnc_core::commands::groups::{self, Answer, Done};
use patiocnc_core::commands::scripted;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::{load_project, project_for_save, save_project, shapes};

mod copies;
mod editor;
mod features;
mod imports;
mod kept;
mod mark;
mod random;
mod refusals;
mod structure;
mod tabs;
pub(crate) use structure::with_points;

pub(super) fn document(data: ProjectData) -> Document {
    let blank = shapes::blank_project();
    Document::new(ProjectFile { data, ..blank }, String::new())
}

pub(super) fn ids(v: &[u64]) -> Selection {
    v.iter().map(|&i| ObjectId::from_wire(i)).collect()
}

/// Equal but for the highest id given out, which undo does not take back.
pub(super) fn same(a: &ProjectData, b: &ProjectData) -> bool {
    let mut a = a.clone();
    a.sid = b.sid;
    a == *b
}

/// [`same`], but for the order of the loose shapes: those that come out of a group go to the end.
pub(super) fn same_shapes(a: &ProjectData, b: &ProjectData) -> bool {
    let sorted = |d: &ProjectData| {
        let mut d = d.clone();
        d.loops.sort_by_key(|l| l.id);
        d
    };
    same(&sorted(a), &sorted(b))
}

pub(super) fn programs(
    d: &ProjectData,
) -> Vec<Result<(String, Vec<patiocnc_core::toolpath::Note>), String>> {
    [Units::Metric, Units::Imperial]
        .map(|u| program(d, u))
        .into()
}

/// What the command did; it must have been done.
pub(super) fn done(a: Answer) -> Done {
    a.unwrap_or_else(|e| panic!("refused: {e}")).value
}

/// Why the command did nothing; the project must be as it was, with no step to undo.
pub(super) fn refused(doc: &mut Document, f: impl FnOnce(&mut Document) -> Answer) -> String {
    let before = doc.data().clone();
    let rev = doc.edit_ver();
    let why = f(doc).expect_err("done, not refused").to_string();
    assert!(*doc.data() == before && doc.edit_ver() == rev, "{why}");
    assert!(why.len() > 20 && why.contains(' '), "no reason: {why}");
    why
}

pub(super) fn one(d: &Done) -> ObjectId {
    assert_eq!(d.selection.len(), 1);
    *d.selection.first().unwrap()
}
