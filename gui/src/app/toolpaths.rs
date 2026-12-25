//! Toolpath generation, the programs of the sheets, background check findings, timing memos, and export jobs.

use super::part_edit::PartEditCtx;
use super::{Document, ExportDone, ExportSnapshot, SheetPart};
use crate::jobs::Job;
use crate::memo::Memo;
use patiocnc_core::model::ProjectData;
use patiocnc_core::stale::Stale;
use patiocnc_core::toolpath::{OpTime, Output, Timing};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

pub type GenResult = (
    Result<Vec<patiocnc_core::sheets::SheetOutput>, patiocnc_core::toolpath::GenError>,
    f64,
);
/// The "What this will do" lines being read, with the output version and sheet they are for.
pub type SummaryJob = ((u64, usize), Job<Vec<patiocnc_core::summary::Row>>);
pub type ChecksResult = (u64, Vec<(usize, patiocnc_core::checks::Finding)>);
pub type StaleMemo = Memo<(u64, u64), Option<Stale>>;

/// The warnings about the toolpath, each with the program it belongs to (0 the first sheet's, 1.. the others').
///
/// These were two parallel `Vec`s, `checks` and `check_parts`, with an invariant nothing enforced: every writer had to
/// remember to push to both. Five of the six sites did, the sixth (`poll_checks`) built them from one list and got it
/// right by luck of ordering; a seventh writer that pushed only to `checks` would have shifted every later warning onto
/// the wrong piece, and the only symptom would be a highlight in the wrong preview. Keeping them in one `Vec` makes the
/// pairing unrepresentable, so the invariant needs no comment to maintain.
#[derive(Debug, Default, Clone)]
pub struct Findings {
    rows: Vec<(usize, patiocnc_core::checks::Finding)>,
}

impl Findings {
    pub fn clear(&mut self) {
        self.rows.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The warnings with the program each belongs to.
    pub fn rows(&self) -> impl Iterator<Item = (usize, &patiocnc_core::checks::Finding)> {
        self.rows.iter().map(|(p, f)| (*p, f))
    }

    /// Just the warnings, in order.
    pub fn findings(&self) -> impl Iterator<Item = &patiocnc_core::checks::Finding> {
        self.rows.iter().map(|(_, f)| f)
    }

    /// The program of the warning at `i`, if there is one.
    pub fn part(&self, i: usize) -> Option<usize> {
        self.rows.get(i).map(|(p, _)| *p)
    }

    /// The warning at `i`.
    pub fn get(&self, i: usize) -> Option<&patiocnc_core::checks::Finding> {
        self.rows.get(i).map(|(_, f)| f)
    }

    pub fn push(&mut self, part: usize, finding: patiocnc_core::checks::Finding) {
        self.rows.push((part, finding));
    }

    /// Replaces every warning at once, from the list the check job produced.
    pub fn set(&mut self, rows: Vec<(usize, patiocnc_core::checks::Finding)>) {
        self.rows = rows;
    }
}

/// The toolpath that is on hand, and what it was made from.
#[derive(Default)]
pub struct ToolpathState {
    pub output: Option<Arc<Output>>,
    /// The first sheet with a program: the one of `output`.
    pub first: Option<SheetPart>,
    /// The other sheets with a program, in order. Part `n` of the views is `others[n - 1]`, and part 0 is `output`.
    pub others: Vec<SheetPart>,
    pub out_ver: u64,
    /// The "What this will do" lines of the G-code tab, with the output version and part they were made for.
    pub summary: Option<((u64, usize), Vec<patiocnc_core::summary::Row>)>,
    /// The G-code line last scrolled to, so the list scrolls only when the preview moves to another line.
    pub gcode_seen: Option<usize>,
    /// Which G-code the G-code tab shows: 0 the first sheet's, 1.. the others'.
    pub gcode_part: usize,
    pub gen_pending: bool,
    /// Per-operation toolpath cache shared across worker runs.
    pub gen_cache: patiocnc_core::toolpath::Cache,
    pub gen_error: Option<String>,
    pub gen_ms: f64,
    /// The project the toolpath being worked out was started from, and the one `output` was made from: what changed since tells which
    /// operations of the toolpath on screen are out of date (`patiocnc_core::stale`).
    pub gen_from: Option<Arc<ProjectData>>,
    pub out_from: Option<Arc<ProjectData>>,
    /// Warnings about the toolpath (collisions, gouges), computed on a background thread for `checks_ver`. They stay while a newer
    /// toolpath is made and checked, so the notices do not blink off and on; whatever counts them, marks their places or lets
    /// something go ahead because of them asks [`Toolpaths::checks_current`] first.
    pub checks: Findings,
    pub checks_ver: u64,
    /// The clamps the toolpath runs into, from the last finished check, with the operations that hit them. It stays on screen while a
    /// newer toolpath is being worked out, so the red highlights do not blink off and on with every change.
    pub clamp_hits: Vec<(usize, Vec<usize>)>,
    /// How many clamps there were for that check. `clamp_hits` names them by position, which means another clamp once one is gone.
    pub clamps_checked: usize,
}

impl ToolpathState {
    pub fn new() -> Self {
        Self {
            gen_pending: true,
            gen_cache: patiocnc_core::toolpath::Cache::new(),
            ..Self::default()
        }
    }

    /// Where the programs of all sheets leave the tabs of operation `k`, in the drawing of `d`: each program counts from the corner of
    /// its own sheet.
    pub fn tab_marks(&self, d: &ProjectData, k: usize) -> Vec<[f64; 2]> {
        let sheets = patiocnc_core::sheets::all(d);
        (self.first.iter().chain(&self.others))
            .filter_map(|part| Some((part, sheets.get(part.index)?)))
            .flat_map(|(part, on)| {
                let marks = part.output.tab_marks.iter().filter(|m| m.op == k);
                marks.map(|m| [m.mid[0] + on.x, m.mid[1] + on.y])
            })
            .collect()
    }

    /// Part `n` of the views: the sheets with a program, in order.
    pub fn part(&self, n: usize) -> Option<&SheetPart> {
        match n.checked_sub(1) {
            Some(i) => self.others.get(i),
            None => self.first.as_ref(),
        }
    }

    /// How many parts there are to choose from.
    pub fn parts(&self) -> usize {
        usize::from(self.output.is_some()) + self.others.len()
    }

    /// The sentence of the warning at `i`, with the sheet it is about when the project has several.
    pub fn warning_text(&self, i: usize) -> String {
        let Some((part, f)) = self.checks.rows().nth(i) else {
            return String::new();
        };
        match self.part_names().get(part) {
            Some(name) if self.of_several() => format!("{name}: {}", f.msg),
            _ => f.msg.clone(),
        }
    }

    /// The project the toolpath was made from has several sheets, whether or not each is cut.
    pub fn of_several(&self) -> bool {
        (self.out_from.as_ref()).is_some_and(|d| patiocnc_core::sheets::several(d))
    }

    /// What the sheets of the parts are called, in order ("Sheet 1", "Plug").
    pub fn part_names(&self) -> Vec<String> {
        let Some(d) = &self.out_from else {
            return vec![];
        };
        (self.first.iter().chain(&self.others))
            .map(|p| patiocnc_core::sheets::label(d, p.index))
            .collect()
    }
}

/// The workers working out the toolpath and its warnings.
#[derive(Default)]
pub struct ToolpathJobs {
    /// The edit version and time from which the Design tab has been idle.
    pub design_idle: Option<(u64, f64)>,
    /// Cancellation flag for the currently running generation worker, if any.
    pub gen_cancel: Option<patiocnc_core::toolpath::Cancel>,
    /// The toolpath being worked out on a worker thread (a newer edit cancels the old worker and starts at once), with when it started.
    pub gen_job: Option<Job<GenResult>>,
    pub gen_started: Option<Instant>,
    pub checks_job: Option<Job<ChecksResult>>,
    /// The "What this will do" lines being read from a new program beside the window (a big program takes seconds), with the output
    /// version and part they are for.
    pub summary_job: Option<SummaryJob>,
}

/// What G-code export took a picture of, and the export running from it.
#[derive(Default)]
pub struct ExportJobs {
    pub export_snap: Option<ExportSnapshot>,
    pub export_job: Option<Job<Result<ExportDone, patiocnc_core::toolpath::GenError>>>,
    /// Stops the running export before it writes anything (the Cancel button of its progress card).
    pub export_cancel: Option<patiocnc_core::toolpath::Cancel>,
    /// How far the running export has got, as the worker reports it.
    pub export_progress: std::sync::Arc<ExportProgress>,
}

/// How far a G-code export has got: making the files of a split (step `done` of `total`), then writing them.
#[derive(Default)]
pub struct ExportProgress {
    state: std::sync::Mutex<(usize, usize, bool)>,
}

impl ExportProgress {
    fn lock(&self) -> std::sync::MutexGuard<'_, (usize, usize, bool)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self) -> (usize, usize, bool) {
        *self.lock()
    }

    pub fn update(&self, done: usize, total: usize) {
        let mut state = self.lock();
        state.0 = done;
        state.1 = total;
    }

    // Serialize the last cancellation check with the button handler. Never
    // hold this lock while generating, repainting or writing a file.
    pub fn begin_writing(&self, cancel: &patiocnc_core::toolpath::Cancel, total: usize) -> bool {
        let mut state = self.lock();
        if cancel.is_cancelled() {
            return false;
        }
        *state = (0, total, true);
        true
    }

    pub fn cancel(&self, cancel: &patiocnc_core::toolpath::Cancel) {
        let state = self.lock();
        if !state.2 {
            cancel.cancel();
        }
    }
}

/// Toolpath outputs, generation/check/export jobs, and check results owned by [`crate::app::App`].
pub struct Toolpaths {
    pub state: ToolpathState,
    pub jobs: ToolpathJobs,
    pub stale_memo: StaleMemo,
    pub tool_numbers: Memo<u64, std::collections::HashMap<String, u16>>,
    pub timing_memo: Memo<(u64, usize), Option<Timing>>,
    pub export: ExportJobs,
}

impl Default for Toolpaths {
    fn default() -> Self {
        Self::new()
    }
}

impl Toolpaths {
    pub fn new() -> Self {
        Self {
            state: ToolpathState::new(),
            jobs: ToolpathJobs::default(),
            stale_memo: Default::default(),
            tool_numbers: Default::default(),
            timing_memo: Default::default(),
            export: ExportJobs::default(),
        }
    }

    /// True while the toolpath on hand does not match the drawing yet (a change waits, or the new toolpath is being worked out).
    pub fn gen_stale(&self) -> bool {
        self.state.gen_pending || self.jobs.gen_job.is_some()
    }

    /// True when the findings on hand are about the toolpath on hand. False while its checks run, when they could not run, and when
    /// there is no toolpath: the findings (or their absence) then say nothing about it.
    pub fn checks_current(&self) -> bool {
        self.state.output.is_some() && self.state.checks_ver == self.state.out_ver
    }

    /// Forgets every finding: there is no program they could be about.
    pub fn clear_checks(&mut self) {
        self.state.checks.clear();
        self.state.clamp_hits.clear();
        self.state.clamps_checked = 0;
        self.jobs.checks_job = None;
    }

    /// The operations that run into clamp `i` of the `count` there are now, by the last finished check. None when a clamp was added
    /// or removed since: the check's positions may then name other clamps.
    pub fn clamp_hit_by(&self, i: usize, count: usize) -> &[usize] {
        if self.state.clamps_checked != count {
            return &[];
        }
        let hit = self.state.clamp_hits.iter().find(|h| h.0 == i);
        hit.map_or(&[], |h| h.1.as_slice())
    }

    /// While a newer toolpath is on its way: the operations of the one on screen, per sheet, that the changes since have made out of date
    /// (indices into the project it was made from, like `Move::op`). `None` when the toolpath on screen is current.
    /// (`part`: the open group editor, whose document `doc` then is.)
    pub fn stale(&mut self, doc: &Document, part: Option<&PartEditCtx>) -> Option<&Stale> {
        // both checks below already returned `None`, so past this point the answer is always "there is a stale set";
        // keying the memo on that fact (as it once did) would only make the key look like it carried information.
        if !self.gen_stale() || self.state.output.is_none() {
            return None;
        }
        self.stale_memo
            .get((self.state.out_ver, doc.edit_ver()), || {
                let from = self.state.out_from.as_ref()?;
                Some(match part {
                    Some(c) => patiocnc_core::stale::by_sheet(from, &c.whole_job_but_tabs(doc)),
                    None => patiocnc_core::stale::by_sheet(from, doc.data()),
                })
            })
            .as_ref()
    }

    /// [`Self::stale`] on any sheet.
    pub fn stale_ops(
        &mut self,
        doc: &Document,
        part: Option<&PartEditCtx>,
    ) -> Option<BTreeSet<usize>> {
        self.stale(doc, part).map(Stale::all)
    }

    /// Drops any in-flight toolpath and results when a new project is opened or created.
    ///
    /// The `out_ver` bump invalidates `stale_ops` and `total_timing`, whose keys include it. It does **not** invalidate
    /// the `edit_ver`-keyed caches in [`Document`]: the new project must come in through [`Document::replace`], which keeps
    /// the edit version counting up, followed by `reset_after_load()`. A future path that swaps the project some other
    /// way would otherwise leave those caches answering for the previous project's data.
    pub fn clear_on_load(&mut self) {
        self.state.gen_pending = true;
        if let Some(cancel) = self.jobs.gen_cancel.take() {
            cancel.cancel();
        }
        self.jobs.gen_job = None;
        self.jobs.gen_started = None;
        self.jobs.design_idle = None;
        self.state.output = None;
        self.state.first = None;
        self.state.others.clear();
        self.state.gen_error = None;
        self.state.out_ver += 1;
        self.state.gen_from = None;
        self.state.out_from = None;
        self.clear_checks();
    }

    /// The generator's own warnings ("⚠ ..." notes) join the toolpath warnings, skipping any already reported by checks.
    pub fn add_setting_warnings(&mut self) {
        use patiocnc_core::toolpath::{NoteCode, NoteLevel};
        let outs = (self.state.output.iter()).chain(self.state.others.iter().map(|p| &p.output));
        let notes: Vec<(usize, Option<usize>, NoteCode, String)> = outs
            .enumerate()
            .flat_map(|(part, out)| out.notes.iter().map(move |n| (part, n)))
            .filter(|(_, n)| n.level == NoteLevel::Warning)
            .map(|(part, n)| (part, n.op, n.code, n.plain().to_string()))
            .collect();
        for (part, op, code, text) in notes {
            // the toolpath checks say "too deep" themselves (with a place to show)
            let same_as_check = code == NoteCode::DepthExceedsStock
                && self.state.checks.rows().any(|(p, f)| {
                    p == part
                        && matches!(
                            f.kind,
                            patiocnc_core::checks::Kind::Spoilboard
                                | patiocnc_core::checks::Kind::TooDeep
                        )
                        && f.op == op
                });
            if same_as_check {
                continue;
            }
            let msg = match op {
                Some(k) => patiocnc_core::i18n::tr_f(
                    "Operation {n}: {rest}",
                    &[("n", &(k + 1)), ("rest", &text)],
                ),
                None => text,
            };
            self.state.checks.push(
                part,
                patiocnc_core::checks::Finding {
                    sheet: None,
                    kind: patiocnc_core::checks::Kind::Setting,
                    op,
                    mv: None,
                    at: [0.0; 3],
                    count: 1,
                    msg,
                    clamps: vec![],
                },
            );
        }
    }

    /// Estimated time of every sheet's program together, per operation (memoized by `(out_ver, op_count)`).
    pub fn total_timing(&mut self, op_count: usize) -> Option<Timing> {
        self.state.output.as_ref()?;
        self.timing_memo
            .get((self.state.out_ver, op_count), || {
                let out = self.state.output.as_ref()?;
                let mut t = out.timing(op_count);
                for pp in &self.state.others {
                    let p = pp.output.timing(op_count);
                    if p.ops.len() > t.ops.len() {
                        t.ops.resize(p.ops.len(), OpTime::default());
                    }
                    for (a, b) in t.ops.iter_mut().zip(&p.ops) {
                        a.cut += b.cut;
                        a.travel += b.travel;
                    }
                    t.waits += p.waits;
                }
                Some(t)
            })
            .clone()
    }
}

#[cfg(test)]
mod memo_key_tests {
    use super::Findings;
    use crate::app::App;

    /// Finding 1e: `stale_ops` used to key its memo on `(out_ver, edit_ver, stale)` although `stale` was
    /// necessarily `true` by the time the memo was reached. The key is now `(out_ver, edit_ver)`; the answers
    /// must be exactly the ones the triple produced.
    #[test]
    fn the_stale_set_is_current_and_drops_to_none_once_the_toolpath_is_up_to_date() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.start_generation();
        a.finish_generation();
        assert!(a.tp.state.output.is_some(), "{:?}", a.tp.state.gen_error);
        assert!(!a.tp.gen_stale(), "a finished toolpath is current");
        assert_eq!(
            a.stale_ops(),
            None,
            "nothing is stale while the toolpath matches the drawing"
        );

        // an edit makes the toolpath stale: the operation it touches (here: all, since the stock changed) is reported
        a.edit(None, |d| {
            d.stock.h += 1.0;
        });
        a.after_doc_edit();
        assert!(a.tp.gen_stale(), "an edit marks the toolpath pending");
        let stale = a.stale_ops().expect("a stale set");
        assert!(
            !stale.is_empty(),
            "the edit made operations out of date: {stale:?}"
        );

        // a second call with nothing changed must return the memoized answer, not a fresh computation of a changed answer
        assert_eq!(Some(a.stale_ops().unwrap()), Some(stale));
    }

    /// Finding 1f: `clear_on_load` bumps `out_ver` (its own caches) but not `edit_ver` (the `Document` caches);
    /// loading a project (`Document::replace`) is what covers the latter. This pins the contract the doc-comment describes.
    #[test]
    fn clear_on_load_invalidates_the_toolpath_caches_but_leaves_edit_ver_to_the_reset() {
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.start_generation();
        a.finish_generation();
        let (out_ver, edit_ver) = (a.tp.state.out_ver, a.doc.edit_ver());
        a.tp.clear_on_load();
        assert!(
            a.tp.state.out_ver > out_ver,
            "the toolpath-keyed caches are invalidated"
        );
        assert_eq!(
            a.doc.edit_ver(),
            edit_ver,
            "clear_on_load alone does not touch the document caches"
        );
        assert!(a.tp.state.output.is_none() && a.tp.state.gen_pending);
        // the full load path is the one that covers both: the document it replaces keeps counting up
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        assert!(
            a.doc.edit_ver() > edit_ver,
            "loading a project is what moves the document caches"
        );
    }

    /// `checks` and `check_parts` were parallel vectors, and the pairing was kept by hand: `add_setting_warnings` pushed
    /// to both, `poll_checks` rebuilt both from one list. A writer that pushed only to `checks` would leave every later
    /// warning pointing at the previous piece's number — a highlight in the wrong preview, with no test to notice.
    /// `Findings` stores the pair together, so the only thing left to get wrong is the `push` argument; this pins that
    /// the argument lands on its own finding and not on a neighbour.
    #[test]
    fn a_finding_keeps_the_piece_it_was_pushed_with() {
        let mut f = Findings::default();
        assert!(f.is_empty());
        for (i, part) in [0usize, 2, 0, 1].into_iter().enumerate() {
            f.push(
                part,
                patiocnc_core::checks::Finding {
                    sheet: None,
                    kind: patiocnc_core::checks::Kind::Spoilboard,
                    op: Some(i),
                    mv: None,
                    at: [0.0; 3],
                    count: 1,
                    msg: format!("finding {i}"),
                    clamps: vec![],
                },
            );
        }
        assert_eq!(f.len(), 4);
        // the piece follows its own finding, not the order of pushes
        assert_eq!(f.rows().map(|(p, _)| p).collect::<Vec<_>>(), [0, 2, 0, 1]);
        assert_eq!(
            f.findings().map(|x| x.msg.as_str()).collect::<Vec<_>>(),
            ["finding 0", "finding 1", "finding 2", "finding 3"]
        );
        // and the per-piece view keeps only that piece's findings, still in order
        assert_eq!(
            f.rows()
                .filter(|(p, _)| *p == 0)
                .map(|(_, x)| x.msg.as_str())
                .collect::<Vec<_>>(),
            ["finding 0", "finding 2"]
        );
        assert_eq!(
            f.rows()
                .filter(|(p, _)| *p == 2)
                .map(|(_, x)| x.msg.as_str())
                .collect::<Vec<_>>(),
            ["finding 1"]
        );
        assert!(
            f.rows().all(|(p, _)| p != 3),
            "a piece with no findings has none"
        );
        // `part` and `get` agree on which finding is which
        assert_eq!(f.part(1), Some(2));
        assert_eq!(f.get(1).map(|x| x.op), Some(Some(1)));
        assert_eq!(f.part(4), None);
        assert!(f.get(4).is_none());
        // `set` replaces the whole list, so the old pairing cannot survive it
        f.set(vec![(
            1,
            patiocnc_core::checks::Finding {
                sheet: None,
                kind: patiocnc_core::checks::Kind::Spoilboard,
                op: None,
                mv: None,
                at: [0.0; 3],
                count: 1,
                msg: "only one".into(),
                clamps: vec![],
            },
        )]);
        assert_eq!(f.rows().map(|(p, _)| p).collect::<Vec<_>>(), [1]);
        f.clear();
        assert!(f.is_empty() && f.part(0).is_none());
    }
}

#[cfg(test)]
mod setting_warning_tests {
    use crate::app::App;

    /// The child process of `the_generators_warnings_join_the_list_in_any_language`.
    #[test]
    fn setting_warnings_in_one_language() {
        let Ok(code) = std::env::var("PATIOCNC_NOTES_LANG") else {
            return;
        };
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        // after the app's start, which sets the language of the preferences
        patiocnc_core::i18n::set_language(&code);
        let t = a.doc.data().stock.t;
        a.edit(None, |d| d.ops[1].p.depth = t + 2.0);
        a.regenerate();
        a.tp.state.checks.clear();
        a.tp.add_setting_warnings();
        let rows: Vec<_> =
            a.tp.state
                .checks
                .rows()
                .map(|(_, f)| (f.kind, f.op, f.msg.clone()))
                .collect();
        let deep = rows
            .iter()
            .find(|r| r.1 == Some(1))
            .unwrap_or_else(|| panic!("no warning for operation 2: {rows:?}"));
        assert_eq!(deep.0, patiocnc_core::checks::Kind::Setting);
        let want = if code == "it" {
            "Lavorazione 2: la profondità supera lo spessore del materiale."
        } else {
            "Operation 2: depth exceeds stock thickness."
        };
        assert_eq!(
            deep.2, want,
            "read from the note's op and level, whatever the language"
        );
    }

    #[test]
    fn the_generators_warnings_join_the_list_in_any_language() {
        let exe = std::env::current_exe().unwrap();
        for code in ["en", "it"] {
            let out = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "app::toolpaths::setting_warning_tests::setting_warnings_in_one_language",
                    "--nocapture",
                ])
                .env("PATIOCNC_NOTES_LANG", code)
                .env(
                    "PATIOCNC_CONFIG_DIR",
                    std::env::temp_dir().join(format!("patiocnc-notes-{code}")),
                )
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{code}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::ids::{ObjectId, OperationId};
    use patiocnc_core::model::Sheet;
    use patiocnc_core::shapes;

    /// The tabs of a shape on the second sheet are marked on that shape, whichever sheet is the first with a program.
    #[test]
    fn tabs_are_marked_where_they_are_on_every_sheet() {
        for first_too in [true, false] {
            let mut d = shapes::blank_project().data;
            d.loops.clear();
            let on_second = [d.stock.w + 100.0, 30.0];
            let mut on = vec![on_second];
            if first_too {
                on.insert(0, [0.0, 0.0]);
            }
            for [x, y] in &on {
                let (a, b) = ([x + 40.0, y + 40.0], [x + 100.0, y + 90.0]);
                d.loops.push(shapes::new_rect(a, b, 0.0, None));
            }
            d.sheets.push(Sheet {
                id: ObjectId::NONE,
                x: on_second[0],
                y: on_second[1],
                stock: d.stock.clone(),
                clamps: None,
            });
            let mut p = shapes::default_op_params(&d.tools[0].id);
            (p.tabs, p.depth) = (true, d.stock.t);
            let id = OperationId::from_wire(1).unwrap();
            let name = String::new();
            d.ops = vec![patiocnc_core::model::Operation { id, name, p }];
            d.oid = 1;
            d.loops.iter_mut().for_each(|l| l.ops = vec![id]);
            patiocnc_core::ids::normalize(&mut d);
            let made = patiocnc_core::sheets::generate(&d, patiocnc_core::Units::Metric).unwrap();
            let mut parts = made.into_iter().map(|s| SheetPart {
                index: s.index,
                data: s.data,
                output: Arc::new(s.out),
            });
            let state = ToolpathState {
                first: parts.next(),
                others: parts.collect(),
                ..ToolpathState::new()
            };
            let marks = state.tab_marks(&d, 0);
            for l in &d.loops {
                let near = |m: &&[f64; 2]| {
                    shapes::nearest_on_loop(l, **m).is_some_and(|(_, by, _)| by < 10.0)
                };
                assert_eq!(marks.iter().filter(near).count(), 4, "{marks:?}");
            }
            assert_eq!(marks.len(), 4 * d.loops.len());
        }
    }
}
