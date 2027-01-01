//! GUI-side memos of the open document, keyed by `doc.edit_ver()` and `doc.selection()`. The document itself is
//! `patiocnc_core::document::Document`; these stay in `gui/` because they use `crate::memo`.

use super::App;
use patiocnc_core::expand::DisplayExpanded;
use patiocnc_core::i18n::tr_n;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Operation, ProjectData};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use std::sync::Arc;

/// Cached summary of the current selection, keyed by `(edit_ver, sel)`.
#[derive(Default, Clone)]
pub struct SelInfo {
    /// The box the handles and the commands work on: loose shapes and placed groups.
    pub bbox: Option<[f64; 4]>,
    /// The box that is shown: round every shape drawn as selected, those in groups included. The same as `bbox` while the
    /// selection can be moved.
    pub shown_bbox: Option<[f64; 4]>,
    /// The selection can be resized: the resize handles apply.
    pub handles_apply: bool,
    /// Why the groups in the selection keep their size (`why::groups::resize`), which cannot be resized then.
    pub keeps_size: Option<&'static str>,
    /// The selection can be turned: the rotate handles apply, also to groups.
    pub turns: bool,
    pub locked: bool,
    /// Why the selection cannot be moved, turned or resized as a whole (`why::movable`).
    pub fixed: Option<&'static str>,
    pub hidden: Vec<ObjectId>,
    pub obj_count: usize,
    /// How many of these are placed groups.
    pub group_count: usize,
    pub valid_sel_count: usize,
    /// When the selection is a single object, its shape ids and fallback display label.
    pub single_unit: Option<(Vec<ObjectId>, String)>,
}

impl SelInfo {
    /// What is selected, counted: shapes, groups, or objects when there are both.
    pub fn counted(&self) -> String {
        let n = self.obj_count as u64;
        if self.group_count == 0 {
            tr_n(n, "{n} shape selected.", "{n} shapes selected.")
        } else if self.group_count == self.obj_count {
            tr_n(n, "{n} group selected.", "{n} groups selected.")
        } else {
            tr_n(n, "{n} object selected.", "{n} objects selected.")
        }
    }
}

impl SelInfo {
    /// Whether the handles shown apply: the rotate handles (`rotate`) or the resize handles.
    pub fn handles(&self, rotate: bool) -> bool {
        if rotate {
            self.turns
        } else {
            self.handles_apply
        }
    }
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

/// A mark of the clean-up overlays (`canvas::overlays`): a point of the drawing (mm) and a yes or no (a loose end that can
/// be joined; a point Simplify keeps).
pub type Mark = ([f64; 2], bool);

/// Key for `simplify_memo`: the document version, the selection (Clean up works on it, or on everything) and the Simplify
/// tolerance's bits.
#[derive(Clone, PartialEq, Eq)]
pub struct SimplifyKey {
    pub edit_ver: u64,
    pub sel: Selection,
    pub tol: u64,
}

impl PartialEq<(u64, &Selection, u64)> for SimplifyKey {
    fn eq(&self, other: &(u64, &Selection, u64)) -> bool {
        self.edit_ver == other.0 && &self.sel == other.1 && self.tol == other.2
    }
}

/// Key for `joints_memo`: the document version, the selection, and the Fit joints tool's values (their fingerprint)
/// while it is open.
#[derive(Clone, PartialEq, Eq)]
pub struct JointsKey {
    pub edit_ver: u64,
    pub sel: Selection,
    pub values: Option<u64>,
    /// The active sheet, which shapes on no sheet are fitted for.
    pub sheet: ObjectId,
}

impl PartialEq<(u64, &Selection, Option<u64>, ObjectId)> for JointsKey {
    fn eq(&self, other: &(u64, &Selection, Option<u64>, ObjectId)) -> bool {
        self.edit_ver == other.0
            && &self.sel == other.1
            && self.values == other.2
            && self.sheet == other.3
    }
}

/// The features of the selection (`tools::fit_joints::found`), for the joints overlay and the Fit joints tool.
pub type Joints = Arc<Option<patiocnc_core::tools::fit_joints::Found>>;

/// The memos themselves.
#[derive(Default)]
pub struct DocMemos {
    pub sel_memo: crate::memo::Memo<SelKey, Arc<SelInfo>>,
    pub obj_count_memo: crate::memo::Memo<u64, usize>,
    /// `expand::for_display`, keyed by `edit_ver`.
    pub placed_memo: crate::memo::Memo<u64, Arc<DisplayExpanded>>,
    /// The triangles made from it on the canvas.
    pub placed_mesh: crate::canvas::placed::Kept,
    /// The shapes of placed Parts to snap to, keyed by `edit_ver` and the instances left out.
    pub snap_memo: crate::memo::Memo<SelKey, Arc<Vec<LoopData>>>,
    /// `checks::drawing`, keyed by `edit_ver`.
    pub drawing_checks_memo: crate::memo::Memo<u64, Arc<Vec<patiocnc_core::checks::Finding>>>,
    /// With a group open, keyed by the group's `edit_ver`: the whole job, and `checks::drawing` of it.
    pub open_job_memo: crate::memo::Memo<u64, Arc<ProjectData>>,
    pub open_job_checks_memo: crate::memo::Memo<u64, Arc<Vec<patiocnc_core::checks::Finding>>>,
    /// The loose ends of open contours, keyed by `edit_ver` and the join tolerance's bits.
    pub loose_ends_memo: crate::memo::Memo<(u64, u64), Arc<Vec<Mark>>>,
    /// Simplify's preview: every point of the shapes it may change, and whether it stays.
    pub simplify_memo: crate::memo::Memo<SimplifyKey, Arc<Vec<Mark>>>,
    /// The joints of the selection: found again per edit, selection or change in the Fit joints tool.
    pub joints_memo: crate::memo::Memo<JointsKey, Joints>,
    /// `toolpath::flute_lines`, keyed by `edit_ver`.
    pub flute_paths_memo: crate::memo::Memo<u64, Arc<Vec<patiocnc_core::toolpath::FluteLines>>>,
    /// What is not cut because it lies on none of several sheets, keyed by `edit_ver`.
    pub waiting_memo: crate::memo::Memo<u64, Arc<crate::canvas::sheets::Waiting>>,
    /// Whether a second sheet fits under what lies beside the only one, keyed by `edit_ver`.
    pub sheet_here_memo: crate::memo::Memo<u64, bool>,
    /// The rows of the list of sheets, keyed by `edit_ver`.
    pub sheet_rows_memo: crate::memo::Memo<(u64, &'static str), Arc<Vec<crate::panels::SheetRow>>>,
    /// Which sheets every shape is cut from, keyed by `edit_ver`.
    pub boards_memo: crate::memo::Memo<u64, Arc<patiocnc_core::sheets::Boards>>,
    /// The sheets each operation cuts from, keyed by `edit_ver` and the active sheet.
    pub cuts_memo: crate::memo::Memo<(u64, ObjectId), Arc<patiocnc_core::sheets::Cuts>>,
    /// The state of each operation (`opstate::states`), keyed by what it is made from: [`OpStatesKey`].
    pub op_states_memo: crate::memo::Memo<OpStatesKey, Arc<Vec<patiocnc_core::opstate::OpState>>>,
}

/// Key for `op_states_memo`: the document version, the version of the toolpath on screen and of its warnings, whether a newer
/// toolpath is on its way and whether making the last one failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OpStatesKey {
    pub edit_ver: u64,
    pub out_ver: u64,
    pub checks_ver: u64,
    pub pending: bool,
    pub failed: bool,
    /// The warnings of the toolpath on screen are still being worked out: a worker is on them, or a newer toolpath will get them.
    pub checking: bool,
}

/// More loose ends than this are not marked.
const MAX_LOOSE_ENDS: usize = 4000;
/// Simplify's preview is left out when the shapes it may change have more points than this.
const MAX_SIMPLIFY_POINTS: usize = 60_000;
/// Flute paths that would take more points than this in all are not drawn before their toolpath.
const MAX_FLUTE_POINTS: usize = 60_000;

fn loose_ends_of(doc: &patiocnc_core::document::Document, tol: f64) -> Vec<Mark> {
    // of the whole drawing, whatever is selected
    let none = Selection::new();
    let ctx = patiocnc_core::tools::ToolContext {
        selection: &none,
        ..patiocnc_core::tools::ToolContext::of(doc)
    };
    let ends = crate::cleanup::reach(&ctx, |c| {
        patiocnc_core::cleanup::loose_ends(&c.data.loops, tol)
    });
    ends.into_iter()
        .take(MAX_LOOSE_ENDS)
        .map(|(_, _, p, joinable)| (p, joinable))
        .collect()
}

fn simplify_marks_of(doc: &patiocnc_core::document::Document, tol: f64) -> Vec<Mark> {
    let ctx = patiocnc_core::tools::ToolContext::of(doc);
    crate::cleanup::reach(&ctx, |ctx| simplify_marks_in(ctx, tol))
}

fn simplify_marks_in(ctx: &patiocnc_core::tools::ToolContext, tol: f64) -> Vec<Mark> {
    use patiocnc_core::tools::clean;
    let data = ctx.data;
    let scope = clean::simplify_scope(data, &clean::scope(ctx));
    let total: usize = scope.iter().map(|&i| data.loops[i].pts.len() / 2).sum();
    if total > MAX_SIMPLIFY_POINTS {
        return Vec::new();
    }
    let mut after = data.loops.clone();
    patiocnc_core::cleanup::simplify(&mut after, &scope, tol.max(1e-4));
    let mut out = Vec::with_capacity(total);
    for &i in &scope {
        let kept: std::collections::HashSet<(i64, i64)> =
            after[i].pts.chunks(2).map(|c| (c[0], c[1])).collect();
        for c in data.loops[i].pts.chunks(2) {
            out.push((
                [c[0] as f64 / shapes::S, c[1] as f64 / shapes::S],
                kept.contains(&(c[0], c[1])),
            ));
        }
    }
    out
}

fn sel_info_of(data: &ProjectData, sel: &Selection) -> SelInfo {
    if sel.is_empty() {
        return SelInfo::default();
    }
    let picked: Vec<&LoopData> = data.loops.iter().filter(|l| sel.contains(&l.id)).collect();
    let insts: Vec<&patiocnc_core::model::PartInstance> = data
        .instances
        .iter()
        .filter(|i| sel.contains(&i.id))
        .collect();
    // the shapes in groups (picked in Operations, or by their layer): selected, but not moved here
    let features = data
        .parts
        .iter()
        .flat_map(|p| p.loops.iter())
        .filter(|l| sel.contains(&l.id))
        .count();
    let valid_sel_count = picked.len() + insts.len() + features;
    let bbox = patiocnc_core::parts::selection_bbox(data, sel);
    let locked = patiocnc_core::document::sel_locked_in(data, sel);
    let sized = picked.iter().any(|l| !shapes::is_point(l));
    let fixed = patiocnc_core::why::movable(data, sel);
    let shown_bbox = match features > 0 && fixed.is_some() {
        true => patiocnc_core::parts::highlighted_bbox(data, sel),
        false => bbox,
    };
    let keeps_size = (!insts.is_empty())
        .then(|| patiocnc_core::why::groups::resize(data, sel))
        .flatten();
    let handles_apply = fixed.is_none() && keeps_size.is_none() && (sized || !insts.is_empty());
    let turns = fixed.is_none() && (sized || !insts.is_empty());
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
        shown_bbox,
        handles_apply,
        keeps_size,
        turns,
        locked,
        fixed,
        hidden,
        obj_count,
        group_count: insts.len(),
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

    /// The live array copies and the shapes of placed Parts as the canvas draws them, worked out again per edit; none without any.
    pub fn placed_shapes(&mut self) -> Option<Arc<DisplayExpanded>> {
        if self.doc.data().arrays.is_empty() && self.doc.data().instances.is_empty() {
            self.forget_placed();
            return None;
        }
        let (doc, memos) = (&self.doc, &mut self.memos);
        let d = doc.data();
        Some(Arc::clone(memos.placed_memo.get(doc.edit_ver(), || {
            Arc::new(patiocnc_core::expand::for_display(d))
        })))
    }

    /// Drops what is kept to draw and to snap to the placed Parts and array copies: with none left, or with the project closed.
    pub(crate) fn forget_placed(&mut self) {
        self.memos.placed_memo = Default::default();
        self.memos.placed_mesh = Default::default();
        self.memos.snap_memo = Default::default();
        self.canvas.snap.extra = Default::default();
    }

    /// The shapes of the visible placed Parts in the drawing's coordinates, leaving out the instances in `skip` (being moved): worked
    /// out again per edit or `skip`.
    pub fn instance_snap_shapes(&mut self, skip: &Selection) -> Arc<Vec<LoopData>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.snap_memo.get_by(
            &(doc.edit_ver(), skip),
            |(v, s)| SelKey {
                edit_ver: *v,
                sel: (*s).clone(),
            },
            || {
                let placed =
                    patiocnc_core::parts::placed_shapes(doc.data(), |i| !skip.contains(&i.id));
                let shown = placed.into_iter().map(|(_, l)| l).filter(|l| !l.hide);
                Arc::new(shown.collect())
            },
        ))
    }

    /// Cached total number of objects in the drawing, keyed by `edit_ver`.
    pub fn total_object_count(&mut self) -> usize {
        let (doc, memos) = (&self.doc, &mut self.memos);
        *memos.obj_count_memo.get(doc.edit_ver(), || {
            doc.data().unit_count_of(&doc.data().loops) + doc.data().instances.len()
        })
    }

    /// The loose ends of open contours at Clean up's join tolerance, recomputed per edit or tolerance.
    pub fn loose_end_marks(&mut self) -> Arc<Vec<Mark>> {
        let (tol, _) = crate::cleanup::tolerances(self);
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(
            memos
                .loose_ends_memo
                .get((doc.edit_ver(), tol.to_bits()), || {
                    Arc::new(loose_ends_of(doc, tol))
                }),
        )
    }

    /// What the canvas shows of the Flute operations without their toolpath, worked out again per edit.
    pub fn flute_paths(&mut self) -> Arc<Vec<patiocnc_core::toolpath::FluteLines>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.flute_paths_memo.get(doc.edit_ver(), || {
            Arc::new(patiocnc_core::toolpath::flute_lines(
                doc.data(),
                MAX_FLUTE_POINTS,
            ))
        }))
    }

    /// Simplify's preview while Clean up has it on (empty otherwise, or when the shapes have too many points), recomputed
    /// per edit, selection or tolerance.
    pub fn simplify_marks(&mut self) -> Arc<Vec<Mark>> {
        let Some(tol) = crate::cleanup::tolerances(self).1 else {
            return Arc::default();
        };
        let (doc, memos) = (&self.doc, &mut self.memos);
        let key = (doc.edit_ver(), doc.selection(), tol.to_bits());
        Arc::clone(memos.simplify_memo.get_by(
            &key,
            |(v, s, t)| SimplifyKey {
                edit_ver: *v,
                sel: (*s).clone(),
                tol: *t,
            },
            || Arc::new(simplify_marks_of(doc, tol)),
        ))
    }

    /// The joints of the selection, for the joints overlay and the Fit joints tool: those of the fitted set it is, or,
    /// while the tool is open, of its shapes with the tool's settings. Found again per edit, selection or setting, never
    /// per frame; and an edit that leaves the design and the settings alone (the set moved, turned or nudged, another
    /// shape changed) only places the marks again: core keeps the last detections and fits
    /// (`generators::fit_joints::memo`), so a drag of the selected set detects and fits nothing.
    pub fn joint_marks(&mut self) -> Joints {
        use patiocnc_core::tools::fit_joints;
        // on a selection too large to preview the tool's settings are not tried out: a fitted set shows its own, and
        // loose shapes show nothing until Apply (`toolhost::plans_on_apply_only`)
        let large = || crate::toolhost::plans_on_apply_only(self, &fit_joints::DESCRIPTOR);
        let values = if self.tools.host.is_open(fit_joints::ID) && !large() {
            self.tools.host.values_of(fit_joints::ID)
        } else {
            None
        };
        let sheet = self.active_sheet();
        let (doc, memos) = (&self.doc, &mut self.memos);
        let key = (
            doc.edit_ver(),
            doc.selection(),
            values.as_ref().map(|v| v.fingerprint()),
            sheet,
        );
        Arc::clone(memos.joints_memo.get_by(
            &key,
            |(v, s, f, on)| JointsKey {
                edit_ver: *v,
                sel: (*s).clone(),
                values: *f,
                sheet: *on,
            },
            || {
                let ctx = patiocnc_core::tools::ToolContext::of(doc).with_sheet(sheet);
                Arc::new(fit_joints::found_at(&ctx, values.as_ref()))
            },
        ))
    }

    /// The sheets each operation cuts from; the active one for an operation that cuts nothing.
    pub fn cuts(&mut self) -> Arc<patiocnc_core::sheets::Cuts> {
        let sheet = self.active_sheet();
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.cuts_memo.get((doc.edit_ver(), sheet), || {
            Arc::new(patiocnc_core::sheets::Cuts::with_active(doc.data(), sheet))
        }))
    }

    /// Which sheets every shape is cut from.
    pub fn boards(&mut self) -> Arc<patiocnc_core::sheets::Boards> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.boards_memo.get(doc.edit_ver(), || {
            Arc::new(patiocnc_core::sheets::Boards::new(doc.data()))
        }))
    }

    /// What is wrong with the drawing itself (`checks::drawing`), recomputed per edit: Design shows it without a toolpath.
    pub fn drawing_findings(&mut self) -> Arc<Vec<patiocnc_core::checks::Finding>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        Arc::clone(memos.drawing_checks_memo.get(doc.edit_ver(), || {
            Arc::new(patiocnc_core::checks::drawing(doc.data()))
        }))
    }

    /// With a group open, the whole job as closing it would leave it now (all but tabs that would have to be looked up), worked out
    /// again per edit. None otherwise: the document is the whole job.
    pub fn open_job(&mut self) -> Option<Arc<ProjectData>> {
        let (doc, memos) = (&self.doc, &mut self.memos);
        let Some(edit) = self.canvas.part_edit.as_deref() else {
            memos.open_job_memo = Default::default();
            return None;
        };
        let job = (memos.open_job_memo).get(doc.edit_ver(), || {
            Arc::new(edit.whole_job_but_tabs(doc).into_owned())
        });
        Some(Arc::clone(job))
    }

    /// The findings about the drawing for the Checks: of the whole job as it is now, whatever the toolpath is of.
    pub fn drawing_checks(&mut self) -> crate::checkui::Drawn {
        let job = self.open_job();
        let findings = match &job {
            None => self.drawing_findings(),
            Some(job) => Arc::clone(
                (self.memos.open_job_checks_memo).get(self.doc.edit_ver(), || {
                    Arc::new(patiocnc_core::checks::drawing(job))
                }),
            ),
        };
        crate::checkui::Drawn { findings, job }
    }
}

impl App {
    /// The state of each operation of the project, in its order, worked out once per document edit and toolpath version, not per
    /// frame. From the findings about the drawing of the whole job, the toolpath on screen (the project it was made from, its stale
    /// operations and its warnings, once they are worked out for it) and why making the toolpath failed. While the warnings of the
    /// toolpath on screen are still being worked out, an operation that would be up to date is Updating instead: its tick would
    /// claim "no warnings" before anyone looked. Checks that stopped with an error are a finding of their own.
    pub fn op_states(&mut self) -> Arc<Vec<patiocnc_core::opstate::OpState>> {
        let st = &self.tp.state;
        let pending = self.tp.gen_stale();
        let key = OpStatesKey {
            edit_ver: self.doc.edit_ver(),
            out_ver: st.out_ver,
            checks_ver: st.checks_ver,
            pending,
            failed: st.gen_error.is_some(),
            checking: st.output.is_some() && st.checks_ver != st.out_ver,
        };
        if let Some(v) = self.memos.op_states_memo.peek_by(&key) {
            return Arc::clone(v);
        }
        let drawn = self.drawing_checks();
        let stale = self.stale_ops().unwrap_or_default();
        let st = &self.tp.state;
        let now = drawn.job(&self.doc);
        // the warnings are of the toolpath on screen only once they were worked out for it; the job of every sheet keeps each
        // operation in its place (`sheets::jobs`), so all warnings name the project's operations
        let findings: Vec<patiocnc_core::checks::Finding> = if st.checks_ver == st.out_ver {
            st.checks.findings().cloned().collect()
        } else {
            vec![]
        };
        use patiocnc_core::opstate::{Made, Toolpath};
        let toolpath = match st.out_from.as_deref().filter(|_| st.output.is_some()) {
            Some(data) => Toolpath::Made(Made {
                data,
                stale: &stale,
                findings: &findings,
            }),
            None if key.failed && !pending => {
                let refused = st.gen_error.as_ref().and_then(|e| e.context().operation);
                Toolpath::Failed(refused)
            }
            None => Toolpath::Pending,
        };
        let mut signals = patiocnc_core::opstate::signals(now, &drawn.findings, toolpath);
        for s in signals
            .iter_mut()
            .filter(|s| key.checking && s.state() == patiocnc_core::opstate::OpState::UpToDate)
        {
            s.stale = true;
        }
        // an operation that is not in the job yet (the open group cannot be put back as it is) waits for its toolpath
        let in_job = |o: &Operation| now.ops.iter().position(|x| x.id == o.id);
        let state = |k: usize| signals[k].state();
        let states = (self.doc.data().ops.iter())
            .map(|o| in_job(o).map_or(patiocnc_core::opstate::OpState::Updating, state))
            .collect::<Vec<_>>();
        let states = Arc::new(states);
        Arc::clone(self.memos.op_states_memo.get(key, || states))
    }

    /// Making the toolpath failed and no newer attempt is on its way: there is no program and nothing is known of its times.
    pub fn job_failed(&self) -> bool {
        self.tp.state.gen_error.is_some() && !self.tp.gen_stale()
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;

    /// The bar and the inspector count groups as groups, not as shapes.
    #[test]
    fn selected_groups_are_counted_as_groups() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/parts.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.edit(None, |d| {
            d.loops.push(patiocnc_core::shapes::new_rect(
                [1.0, 1.0],
                [5.0, 5.0],
                0.0,
                None,
            ));
            patiocnc_core::ids::normalize(d);
        });
        let d = a.doc.data();
        let (first, shape) = (d.instances[0].id, d.loops[0].id);
        let groups = d.instances.iter().map(|i| i.id).collect();
        let mut said = |sel| {
            a.doc.set_selection(sel);
            a.sel_info().counted()
        };
        assert_eq!(said([first].into()), "1 group selected.");
        assert_eq!(said(groups), "3 groups selected.");
        assert_eq!(said([first, shape].into()), "2 objects selected.");
        assert_eq!(said([shape].into()), "1 shape selected.");
    }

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

    /// The clean-up overlays read marks worked out once per document version, selection and tolerance, not every frame.
    #[test]
    fn the_clean_up_marks_are_memoized_per_edit_selection_and_tolerance() {
        use patiocnc_core::settings::{FieldContext, FieldValue};
        use patiocnc_core::shapes::new_poly;
        use patiocnc_core::tools::clean;
        use std::sync::Arc;
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
            d.loops.extend(new_poly(
                &[[0.0, 0.0], [10.0, 0.0001], [20.0, 0.0]],
                false,
                None,
            ));
            d.loops
                .extend(new_poly(&[[20.01, 0.0], [20.0, 30.0]], false, None));
        });
        let ends = a.loose_end_marks();
        assert_eq!(ends.len(), 4);
        // the two ends that nearly meet can be joined, the other two cannot
        assert_eq!(ends.iter().filter(|e| e.1).count(), 2, "{ends:?}");
        assert!(
            Arc::ptr_eq(&ends, &a.loose_end_marks()),
            "same key, same marks"
        );
        a.edit(None, |d| d.loops.truncate(1));
        let after = a.loose_end_marks();
        assert!(!Arc::ptr_eq(&ends, &after), "an edit works them out again");
        assert_eq!(after.len(), 2);

        // Simplify's preview: nothing while it is off; on, the middle point goes and the ends stay
        assert!(a.simplify_marks().is_empty());
        a.tools.host.open = Some(clean::ID);
        let on = FieldValue::Bool(true);
        assert!(a
            .tools
            .host
            .set(clean::ID, clean::SIMPLIFY, on, &FieldContext::default()));
        let dots = a.simplify_marks();
        let kept: Vec<bool> = dots.iter().map(|d| d.1).collect();
        assert_eq!(kept, [true, false, true]);
        assert!(Arc::ptr_eq(&dots, &a.simplify_marks()));
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id].into_iter().collect());
        assert!(
            !Arc::ptr_eq(&dots, &a.simplify_marks()),
            "the selection is Clean up's reach: a new one works them out again"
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
