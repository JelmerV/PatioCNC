//! GUI-side memos of the open document, keyed by `doc.edit_ver()` and `doc.selection()`. The document itself is
//! `patiocnc_core::document::Document`; these stay in `gui/` because they use `crate::memo`.

use super::App;
use patiocnc_core::document::loop_locked_ref_in;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use std::sync::Arc;

/// Cached summary of the current selection, keyed by `(edit_ver, sel)`.
#[derive(Default, Clone)]
pub struct SelInfo {
    pub bbox: Option<[f64; 4]>,
    pub handles_apply: bool,
    pub locked: bool,
    pub hidden: Vec<ObjectId>,
    pub obj_count: usize,
    pub valid_sel_count: usize,
    /// When the selection is a single object, its shape ids and fallback display label.
    pub single_unit: Option<(Vec<ObjectId>, String)>,
}

/// Key for `sel_memo`: compares `(edit_ver, sel)` by borrowing without allocating on cache hits.
#[derive(Clone, PartialEq, Eq)]
pub struct SelKey {
    pub edit_ver: u64,
    pub sel: Selection,
}

impl PartialEq<(u64, &Selection)> for SelKey {
    fn eq(&self, other: &(u64, &Selection)) -> bool {
        self.edit_ver == other.0 && &self.sel == other.1
    }
}

/// The memos themselves.
#[derive(Default)]
pub struct DocMemos {
    pub sel_memo: crate::memo::Memo<SelKey, Arc<SelInfo>>,
    pub obj_count_memo: crate::memo::Memo<u64, usize>,
    /// `checks::drawing`, keyed by `edit_ver`.
    pub drawing_checks_memo: crate::memo::Memo<u64, Arc<Vec<patiocnc_core::checks::Finding>>>,
}

fn sel_info_of(data: &ProjectData, sel: &Selection) -> SelInfo {
    if sel.is_empty() {
        return SelInfo::default();
    }
    let picked: Vec<&LoopData> = data.loops.iter().filter(|l| sel.contains(&l.id)).collect();
    // a placed Part instance moves and turns as a whole, but is not resized (its Part is edited in the Part editor)
    let insts: Vec<&patiocnc_core::model::PartInstance> = data
        .instances
        .iter()
        .filter(|i| sel.contains(&i.id))
        .collect();
    // the features of Parts (picked in Operations): selected, but they have no box of their own, and are not moved here
    let features = data
        .parts
        .iter()
        .flat_map(|p| p.loops.iter())
        .filter(|l| sel.contains(&l.id))
        .count();
    let valid_sel_count = picked.len() + insts.len() + features;
    let bbox = patiocnc_core::parts::selection_bbox(data, sel);
    let locked = picked.iter().any(|l| loop_locked_ref_in(data, l))
        || insts.iter().any(|i| i.lock)
        || patiocnc_core::shapes::linked::held(data, sel);
    let handles_apply = !locked && insts.is_empty() && picked.iter().any(|l| !shapes::is_point(l));
    let hidden: Vec<ObjectId> = picked
        .iter()
        .filter(|l| data.shape_hidden(l))
        .map(|l| l.id)
        .chain(insts.iter().filter(|i| i.hide).map(|i| i.id))
        .collect();
    let obj_count = data.unit_count_of(picked.iter().copied()) + insts.len() + features;
    let single_unit = if obj_count == 1 {
        let sel_vec: Vec<ObjectId> = sel.iter().copied().collect();
        let unit = patiocnc_core::selection::unit_of(data, &sel_vec);
        if unit.len() == sel.len() && patiocnc_core::selection::unit_count(data, sel) == 1 {
            let row = patiocnc_core::objects::rows(data)
                .into_iter()
                .find(|r| r.shapes == unit);
            let fallback = row.as_ref().map_or_else(String::new, |r| {
                if r.named {
                    String::new()
                } else {
                    r.label.clone()
                }
            });
            Some((unit, fallback))
        } else {
            None
        }
    } else {
        None
    };
    SelInfo {
        bbox,
        handles_apply,
        locked,
        hidden,
        obj_count,
        valid_sel_count,
        single_unit,
    }
}

impl App {
    /// [`App::sel_info`] where only `&self` is at hand (a canvas tool's cursor): the cached value while it is current, else one
    /// worked out now and not kept.
    pub fn sel_info_now(&self) -> Arc<SelInfo> {
        let key = (self.doc.edit_ver(), self.doc.selection());
        self.memos
            .sel_memo
            .peek_by(&key)
            .map(Arc::clone)
            .unwrap_or_else(|| Arc::new(sel_info_of(self.doc.data(), self.doc.selection())))
    }

    /// Cached properties of the current selection, recomputed only when `edit_ver` or the selection changes.
    pub fn sel_info(&mut self) -> Arc<SelInfo> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        let key = (doc.edit_ver(), doc.selection());
        Arc::clone(memos.sel_memo.get_by(
            &key,
            |(v, s)| SelKey {
                edit_ver: *v,
                sel: (*s).clone(),
            },
            || Arc::new(sel_info_of(doc.data(), doc.selection())),
        ))
    }

    /// Cached total number of objects in the drawing, keyed by `edit_ver`.
    pub fn total_object_count(&mut self) -> usize {
        let (doc, memos) = (&self.doc, &mut self.memos);
        *memos.obj_count_memo.get(doc.edit_ver(), || {
            doc.data().unit_count_of(&doc.data().loops) + doc.data().instances.len()
        })
    }

    /// What is wrong with the drawing itself (`checks::drawing`), recomputed per edit: Design shows it without a toolpath.
    pub fn drawing_findings(&mut self) -> Arc<Vec<patiocnc_core::checks::Finding>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.drawing_checks_memo.get(doc.edit_ver(), || {
            Arc::new(patiocnc_core::checks::drawing(doc.data()))
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;

    /// The selection/timing/stale memos are plain fields (no `RefCell`); the caching behaviour must be unchanged.
    #[test]
    fn sel_info_reuses_its_cache_and_recomputes_after_an_edit() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        let first_id = a.doc.data().loops[0].id;
        a.doc.set_selection([first_id].into_iter().collect());

        let first = a.sel_info();
        let again = a.sel_info();
        assert!(
            std::sync::Arc::ptr_eq(&first, &again),
            "an unchanged key must reuse the memoized Arc"
        );

        a.edit(None, |d| d.stock.w += 1.0);
        let after = a.sel_info();
        assert!(
            !std::sync::Arc::ptr_eq(&first, &after),
            "a new edit_ver must recompute"
        );
        assert_eq!(
            after.obj_count, first.obj_count,
            "the same selection, so the same answer"
        );
    }

    /// The object count is keyed on `edit_ver` alone, like `sel_info`.
    #[test]
    fn the_object_count_is_memoized_per_edit_version() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        let n = a.total_object_count();
        assert_eq!(a.total_object_count(), n);
        a.edit(None, |d| d.loops.clear());
        assert_eq!(a.total_object_count(), 0, "an edit invalidates the count");
    }
}
