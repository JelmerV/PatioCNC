//! One state per operation (workspace plan U3b, `docs/plans/workspace-layout.md`, "Operation states"): Updating, Error, Warning,
//! Nothing to cut or Up to date, shown with a sign and a word on the operation's row and in the inspector header.
//!
//! The state is decided in two steps so that no diagnostic model is kept here:
//! - [`OpSignals`] is the small boundary: what is known about one operation (out of date, refused, how many findings are errors and
//!   how many only warn, why nothing is cut). Any source feeds it through its public fields or [`OpSignals::add`]; today
//!   [`signals`] fills it from the stale set (`stale::stale_ops`) and the checks' findings (`checks::Finding`), matching the
//!   operations of the toolpath on screen to the current ones by id. The typed generation
//!   diagnostics of R4.1 can feed the same fields later (an error per refusal, a warning per note, [`Nothing::NoToolpath`]) without
//!   this module learning their types.
//! - [`OpSignals::state`] applies the precedence table: first match wins, Updating > Error > Warning > Nothing to cut > Up to date.
//!
//! Hidden in the view (the eye) is not a state: it never changes what is cut and is not an input here.
use std::collections::BTreeSet;

use crate::checks::{Finding, Kind};
use crate::i18n::{n_, tr};
use crate::model::ProjectData;

/// Why an operation cuts nothing. Ordered from the most fundamental: when more than one applies, the first is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Nothing {
    /// The operation has no shapes (`checks::Kind::EmptyOperation`; in the cutting view, so shapes that are all on skipped instances
    /// count as none too).
    NoShapes,
    /// Every shape of the operation is on a skipped Part instance ([`all_skipped`]). `checks::Kind::AllSkipped` is said per Part, not
    /// per operation, so it does not feed this.
    AllSkipped,
    /// The generator made no toolpath for it. The generator's own words for why stay with its diagnostics and are shown beside.
    NoToolpath,
}

impl Nothing {
    /// The reason in words, untranslated (a key for `tr`).
    pub const fn label_key(self) -> &'static str {
        match self {
            Nothing::NoShapes => n_("No shapes"),
            Nothing::AllSkipped => n_("Every shape is skipped"),
            Nothing::NoToolpath => n_("No toolpath came out"),
        }
    }

    /// The reason in words, translated.
    pub fn label(self) -> &'static str {
        tr(self.label_key())
    }
}

/// The state of one operation; see [`OpSignals::state`] for which one applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpState {
    /// Its inputs changed and the new toolpath is not there yet: the old path is shown greyed and its findings are not current.
    Updating,
    /// Findings that are errors (a collision with a clamp), or generation refused it (`count` of them, a refusal counting one).
    Error { count: usize },
    /// Other findings (`count` of them).
    Warning { count: usize },
    /// Nothing is cut, and why.
    NothingToCut { reason: Nothing },
    /// None of the above.
    UpToDate,
}

impl OpState {
    /// The word shown beside the sign, untranslated (a key for `tr`).
    pub const fn label_key(self) -> &'static str {
        match self {
            OpState::Updating => n_("Updating"),
            OpState::Error { .. } => n_("Error"),
            OpState::Warning { .. } => n_("Warning"),
            OpState::NothingToCut { .. } => n_("Nothing to cut"),
            OpState::UpToDate => n_("Up to date"),
        }
    }

    /// The word shown beside the sign, translated.
    pub fn label(self) -> &'static str {
        tr(self.label_key())
    }
}

/// How serious one input to [`OpSignals::add`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    /// Blocks export, or generation refused the operation.
    Error,
    /// Only warns.
    Warning,
    /// The operation cuts nothing, for this reason.
    Nothing(Nothing),
}

/// What is known about one operation, the input of its [`OpState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpSignals {
    /// Its toolpath is out of date (in `stale::stale_ops`).
    pub stale: bool,
    /// Generation refused it.
    pub refused: bool,
    /// Findings about it that are errors.
    pub errors: usize,
    /// Other findings about it.
    pub warnings: usize,
    /// Why it cuts nothing, if it does not.
    pub nothing: Option<Nothing>,
}

impl OpSignals {
    /// Counts one input in; a reason for cutting nothing keeps the most fundamental one ([`Nothing`]'s order).
    pub fn add(&mut self, w: Weight) {
        match w {
            Weight::Error => self.errors += 1,
            Weight::Warning => self.warnings += 1,
            Weight::Nothing(n) => self.nothing = Some(self.nothing.map_or(n, |m| m.min(n))),
        }
    }

    /// Counts a finding in: an operation without shapes cuts nothing (that is its state, not a warning; [`signals`] tells whether its
    /// shapes are all skipped); any other finding is an error when `error`, else a warning.
    pub fn add_finding(&mut self, f: &Finding, error: bool) {
        self.add(match f.kind {
            Kind::EmptyOperation => Weight::Nothing(Nothing::NoShapes),
            _ if error => Weight::Error,
            _ => Weight::Warning,
        });
    }

    /// The state: the first that applies of Updating, Error, Warning, Nothing to cut, Up to date.
    pub fn state(&self) -> OpState {
        let errors = self.errors + usize::from(self.refused);
        if self.stale {
            OpState::Updating
        } else if errors > 0 {
            OpState::Error { count: errors }
        } else if self.warnings > 0 {
            OpState::Warning {
                count: self.warnings,
            }
        } else if let Some(reason) = self.nothing {
            OpState::NothingToCut { reason }
        } else {
            OpState::UpToDate
        }
    }
}

/// What the workspace has of the toolpath, the second input of [`signals`].
#[derive(Clone, Copy)]
pub enum Toolpath<'a> {
    /// None yet, and one is being made (or will be): every operation is out of date.
    Pending,
    /// The last generation failed and nothing newer is being made: no operation is out of date, and each one that does not cut
    /// nothing for a reason of its own is refused (an error), since the job as a whole produced no program.
    Failed,
    /// A toolpath is on screen.
    Made(Made<'a>),
}

/// The toolpath on screen: the project it was made from and what was found in it. Its indices are into `data.ops`, which differ from
/// the current project's once an operation was added, removed or moved.
#[derive(Clone, Copy)]
pub struct Made<'a> {
    /// The project the toolpath was made from.
    pub data: &'a ProjectData,
    /// Its operations an edit has made out of date: `stale::stale_ops(data, now)`.
    pub stale: &'a BTreeSet<usize>,
    /// The toolpath checks on it: `checks::run(data, output)`.
    pub findings: &'a [Finding],
}

/// The signals of each operation of `now` (in its order) from what core has today.
///
/// - `drawing`: `checks::drawing(now)`, indexed by `now`'s operations.
/// - `toolpath`: what there is of the toolpath ([`Toolpath`]). A toolpath on screen has its operations matched to `now`'s by id: an
///   operation of `now` it has not got (added since), or that it lists as stale, is out of date and takes none of its findings (they
///   are of the old result); the others take the toolpath findings that name them.
///
/// A finding with no operation is about the whole project and counts for none; one whose index names no operation is ignored. The
/// findings of the other sheets (`sheets::generate`) belong in `Made::findings` too: every sheet's job keeps every
/// operation in the same order, so their indices name the same operations.
///
/// `is_error` says which findings are errors rather than warnings. The GUI signs a collision with a clamp (`Kind::about_clamps`)
/// as an error in the warnings list, the status bar and the export dialog, and passes the same rule, so a finding has one sign
/// everywhere. No finding stops the export: the dialog asks about them once. What generation refused or left empty the caller adds afterwards (`refused`, [`Nothing::NoToolpath`]).
pub fn signals(
    now: &ProjectData,
    drawing: &[Finding],
    toolpath: Toolpath<'_>,
    is_error: impl Fn(&Finding) -> bool,
) -> Vec<OpSignals> {
    let made = match toolpath {
        Toolpath::Made(m) => Some(m),
        Toolpath::Pending | Toolpath::Failed => None,
    };
    let failed = matches!(toolpath, Toolpath::Failed);
    let mut out = vec![OpSignals::default(); now.ops.len()];
    // index in `now` -> index in the project the toolpath was made from, for each operation that is current there
    let mut current: Vec<Option<usize>> = vec![None; now.ops.len()];
    for (k, o) in now.ops.iter().enumerate() {
        let then = made.and_then(|m| {
            m.data
                .ops
                .iter()
                .position(|x| x.id == o.id)
                .filter(|j| !m.stale.contains(j))
        });
        match then {
            Some(j) => current[k] = Some(j),
            None => out[k].stale = !failed,
        }
    }
    if let Some(m) = made {
        for f in m.findings {
            let Some(j) = f.op else { continue };
            if let Some(k) = current.iter().position(|&c| c == Some(j)) {
                out[k].add_finding(f, is_error(f));
            }
        }
    }
    let mut skipped = None;
    for f in drawing {
        let Some((k, s)) = f.op.and_then(|k| Some((k, out.get_mut(k)?))) else {
            continue;
        };
        if f.kind == Kind::EmptyOperation {
            let all = skipped.get_or_insert_with(|| all_skipped(now));
            s.add(Weight::Nothing(if all.contains(&k) {
                Nothing::AllSkipped
            } else {
                Nothing::NoShapes
            }));
        } else {
            s.add_finding(f, is_error(f));
        }
    }
    if failed {
        for s in &mut out {
            s.refused = s.nothing.is_none();
        }
    }
    out
}

/// The state of each operation of `now`: [`signals`] then [`OpSignals::state`].
pub fn states(
    now: &ProjectData,
    drawing: &[Finding],
    toolpath: Toolpath<'_>,
    is_error: impl Fn(&Finding) -> bool,
) -> Vec<OpState> {
    signals(now, drawing, toolpath, is_error)
        .iter()
        .map(OpSignals::state)
        .collect()
}

/// The operations (indices into `d.ops`) that cut no shape only because every shape they would cut is on a skipped Part instance:
/// none in the cutting view (`expand::cutting`), some once no instance is skipped.
pub fn all_skipped(d: &ProjectData) -> BTreeSet<usize> {
    let nested = d.parts.iter().flat_map(|p| &p.children);
    if !d.instances.iter().chain(nested).any(|i| i.skip) {
        return BTreeSet::new();
    }
    let cuts = |p: &ProjectData| -> Vec<bool> {
        let e = crate::expand::cutting(p);
        p.ops
            .iter()
            .map(|o| e.loops.iter().any(|l| l.uses_operation(o.id)))
            .collect()
    };
    let mut unskipped = d.clone();
    let nested = unskipped.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in unskipped.instances.iter_mut().chain(nested) {
        i.skip = false;
    }
    let (now, without) = (cuts(d), cuts(&unskipped));
    (0..d.ops.len())
        .filter(|&k| !now[k] && without[k])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(kind: Kind, op: Option<usize>) -> Finding {
        Finding {
            sheet: None,
            kind,
            op,
            mv: None,
            at: [0.0; 3],
            count: 1,
            msg: String::new(),
            clamps: vec![],
        }
    }

    /// The signals that make each state apply, in precedence order (first wins).
    fn only(rank: usize) -> OpSignals {
        let mut s = OpSignals::default();
        match rank {
            0 => s.stale = true,
            1 => s.errors = 2,
            2 => s.warnings = 3,
            3 => s.nothing = Some(Nothing::NoShapes),
            _ => {}
        }
        s
    }

    fn rank(st: OpState) -> usize {
        match st {
            OpState::Updating => 0,
            OpState::Error { .. } => 1,
            OpState::Warning { .. } => 2,
            OpState::NothingToCut { .. } => 3,
            OpState::UpToDate => 4,
        }
    }

    fn merge(a: OpSignals, b: OpSignals) -> OpSignals {
        OpSignals {
            stale: a.stale || b.stale,
            refused: a.refused || b.refused,
            errors: a.errors + b.errors,
            warnings: a.warnings + b.warnings,
            nothing: a.nothing.or(b.nothing),
        }
    }

    #[test]
    fn each_state_alone() {
        assert_eq!(only(0).state(), OpState::Updating);
        assert_eq!(only(1).state(), OpState::Error { count: 2 });
        assert_eq!(only(2).state(), OpState::Warning { count: 3 });
        assert_eq!(
            only(3).state(),
            OpState::NothingToCut {
                reason: Nothing::NoShapes
            }
        );
        assert_eq!(only(4).state(), OpState::UpToDate);
    }

    #[test]
    fn the_first_match_wins_for_every_pair() {
        for a in 0..5 {
            for b in 0..5 {
                let st = merge(only(a), only(b)).state();
                assert_eq!(rank(st), a.min(b), "{a} with {b}: {st:?}");
            }
        }
        // and with every signal at once
        let all = (0..5).map(only).fold(OpSignals::default(), merge);
        assert_eq!(all.state(), OpState::Updating);
    }

    #[test]
    fn a_refusal_is_an_error() {
        let s = OpSignals {
            refused: true,
            warnings: 1,
            ..Default::default()
        };
        assert_eq!(s.state(), OpState::Error { count: 1 });
        let s = OpSignals {
            refused: true,
            errors: 2,
            ..Default::default()
        };
        assert_eq!(s.state(), OpState::Error { count: 3 });
        let s = OpSignals {
            refused: true,
            stale: true,
            ..Default::default()
        };
        assert_eq!(s.state(), OpState::Updating);
    }

    #[test]
    fn the_most_fundamental_reason_for_nothing_is_kept() {
        let mut s = OpSignals::default();
        s.add(Weight::Nothing(Nothing::NoToolpath));
        s.add(Weight::Nothing(Nothing::AllSkipped));
        assert_eq!(s.nothing, Some(Nothing::AllSkipped));
        s.add(Weight::Nothing(Nothing::NoShapes));
        s.add(Weight::Nothing(Nothing::NoToolpath));
        assert_eq!(
            s.state(),
            OpState::NothingToCut {
                reason: Nothing::NoShapes
            }
        );
    }

    fn project() -> ProjectData {
        crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data
    }

    /// `d` with a copy of its first operation, under a new id, at `at`.
    fn with_new_op(d: &ProjectData, at: usize) -> ProjectData {
        let mut d = d.clone();
        let mut o = d.ops[0].clone();
        o.id = d.new_operation_id();
        d.ops.insert(at, o);
        d
    }

    fn up_to_date(n: usize) -> Vec<OpState> {
        vec![OpState::UpToDate; n]
    }

    #[test]
    fn states_from_findings_and_the_stale_set() {
        let then = project();
        assert_eq!(then.ops.len(), 2);
        let mut now = with_new_op(&then, 2);
        now = with_new_op(&now, 3);
        now = with_new_op(&now, 4);
        // toolpath findings index the project the toolpath was made from; drawing findings the current one
        let cam = [
            finding(Kind::Clamp, Some(0)),
            finding(Kind::TooDeep, Some(0)),
            finding(Kind::TooDeep, Some(1)),
            // about the whole project, or an operation that is not there: counted for none
            finding(Kind::OutsideStock, None),
            finding(Kind::TooDeep, Some(9)),
        ];
        let drawing = [
            finding(Kind::OpenContour, Some(1)),
            finding(Kind::EmptyOperation, Some(2)),
            finding(Kind::AllSkipped, None),
            finding(Kind::TooDeep, Some(9)),
        ];
        let blocks = |f: &Finding| f.kind.about_clamps();
        let made = Made {
            data: &now,
            stale: &BTreeSet::from([3, 7]),
            findings: &cam,
        };
        let got = states(&now, &drawing, Toolpath::Made(made), blocks);
        assert_eq!(
            got,
            [
                OpState::Error { count: 1 },
                OpState::Warning { count: 2 },
                OpState::NothingToCut {
                    reason: Nothing::NoShapes
                },
                OpState::Updating,
                OpState::UpToDate,
            ]
        );
        let sig = signals(&now, &drawing, Toolpath::Made(made), blocks);
        assert_eq!((sig[0].errors, sig[0].warnings), (1, 1));
        assert_eq!(sig[2].warnings, 0, "an empty operation is not a warning");
        assert_eq!(
            (sig[3].errors, sig[3].warnings),
            (0, 0),
            "nothing counted for an operation that is out of date"
        );
        // with no rule that blocks, every finding warns
        assert_eq!(
            states(
                &now,
                &[],
                Toolpath::Made(Made {
                    findings: &cam[..1],
                    ..made
                }),
                |_| false
            )[0],
            OpState::Warning { count: 1 }
        );
        assert_eq!(
            states(&then, &[], Toolpath::Pending, |_| false),
            [OpState::Updating; 2],
            "no toolpath yet"
        );
    }

    #[test]
    fn operations_are_matched_by_id_not_by_place() {
        let then = project();
        let cam = [finding(Kind::TooDeep, Some(1))];
        let made = |stale| Made {
            data: &then,
            stale,
            findings: &cam,
        };
        let none = BTreeSet::new();
        assert_eq!(
            states(&then, &[], Toolpath::Made(made(&none)), |_| false),
            [OpState::UpToDate, OpState::Warning { count: 1 }]
        );
        // an operation added at the end has no toolpath yet; stale_ops names none (it lists only the old project's operations)
        let now = with_new_op(&then, 2);
        assert!(crate::stale::stale_ops(&then, &now).is_empty());
        assert_eq!(
            states(&now, &[], Toolpath::Made(made(&none)), |_| false),
            [
                OpState::UpToDate,
                OpState::Warning { count: 1 },
                OpState::Updating
            ]
        );
        // one inserted first moves the others: stale_ops names both old places, and no finding lands on the wrong row
        let now = with_new_op(&then, 0);
        let stale = crate::stale::stale_ops(&then, &now);
        assert_eq!(stale, BTreeSet::from([0, 1]));
        assert_eq!(
            states(&now, &[], Toolpath::Made(made(&stale)), |_| false),
            [OpState::Updating; 3]
        );
        // with the same toolpath current for the moved operations (as after the new one alone was generated), findings follow ids
        let made_now = Made {
            data: &with_new_op(&then, 2),
            stale: &none,
            findings: &cam,
        };
        let moved: ProjectData = {
            let mut d = made_now.data.clone();
            let n = d.ops.remove(2);
            d.ops.insert(0, n);
            d
        };
        assert_eq!(
            states(&moved, &[], Toolpath::Made(made_now), |_| false),
            [
                OpState::UpToDate,
                OpState::UpToDate,
                OpState::Warning { count: 1 }
            ]
        );
    }

    #[test]
    fn an_operation_whose_shapes_are_all_on_skipped_instances() {
        let mut d = crate::load_project(include_str!("../tests/data/parts.project.json"))
            .unwrap()
            .data;
        assert!(all_skipped(&d).is_empty(), "nothing skipped");
        for i in &mut d.instances {
            i.skip = true;
        }
        let skipped = all_skipped(&d);
        assert_eq!(skipped, (0..d.ops.len()).collect());
        let drawing = crate::checks::drawing(&d);
        assert!(drawing
            .iter()
            .any(|f| f.kind == Kind::EmptyOperation && f.op == Some(0)));
        let made = Made {
            data: &d,
            stale: &BTreeSet::new(),
            findings: &[],
        };
        assert_eq!(
            states(&d, &drawing, Toolpath::Made(made), |_| false)[0],
            OpState::NothingToCut {
                reason: Nothing::AllSkipped
            }
        );
        // an operation with no shapes at all stays "No shapes"
        let mut e = d.clone();
        let id = e.new_operation_id();
        let mut o = e.ops[0].clone();
        o.id = id;
        e.ops.push(o);
        let last = e.ops.len() - 1;
        assert!(!all_skipped(&e).contains(&last));
        assert_eq!(
            states(
                &e,
                &crate::checks::drawing(&e),
                Toolpath::Made(Made { data: &e, ..made }),
                |_| false
            )[last],
            OpState::NothingToCut {
                reason: Nothing::NoShapes
            }
        );
    }

    /// A failed generation leaves nothing in flight: no operation is Updating; each is an error unless it cuts nothing for a reason of
    /// its own (that reason is what the user fixes).
    #[test]
    fn a_failed_generation_is_an_error_except_where_nothing_is_cut() {
        let d = with_new_op(&project(), 2);
        let mut e = d.clone();
        e.loops.retain(|l| !l.uses_operation(d.ops[2].id));
        let drawing = crate::checks::drawing(&e);
        assert!(drawing
            .iter()
            .any(|f| f.kind == Kind::EmptyOperation && f.op == Some(2)));
        let got = states(&e, &drawing, Toolpath::Failed, |_| false);
        assert_eq!(
            got,
            [
                OpState::Error { count: 1 },
                OpState::Error { count: 1 },
                OpState::NothingToCut {
                    reason: Nothing::NoShapes
                }
            ]
        );
    }

    /// The findings of a sheet name the operations of the whole project: every job keeps every operation in order.
    #[test]
    fn the_jobs_of_the_sheets_keep_every_operation_in_order() {
        let mut f = crate::shapes::blank_project();
        let d = &mut f.data;
        d.loops.push(crate::shapes::new_rect(
            [30.0, 40.0],
            [50.0, 50.0],
            0.0,
            None,
        ));
        crate::ids::normalize(d);
        let sel: crate::selection::Selection = [d.loops[0].id].into_iter().collect();
        assert!(crate::shapes::add_operation(d, &sel, crate::opkind::OpKind::Inlay).is_none());
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        let board = crate::sheets::plug_stock(&d.stock);
        crate::shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::New(board))
            .unwrap();
        let d = f.data;
        let jobs = crate::sheets::jobs(&d);
        assert_eq!(jobs.len(), 2, "the fixture cuts a plug from another sheet");
        let ids = |p: &ProjectData| p.ops.iter().map(|o| o.id).collect::<Vec<_>>();
        for job in &jobs {
            assert_eq!(ids(&job.data), ids(&d));
        }
        // so a finding about the plug on its sheet lands on the plug
        let k = d.ops.iter().position(|o| o.id == plug).unwrap();
        assert!(jobs[1].has(k) && !jobs[0].has(k));
        let cam = [finding(Kind::TooDeep, Some(k))];
        let made = Made {
            data: &d,
            stale: &BTreeSet::new(),
            findings: &cam,
        };
        assert_eq!(
            states(&d, &[], Toolpath::Made(made), |_| false)[k],
            OpState::Warning { count: 1 }
        );
    }

    #[test]
    fn what_generation_reports_is_added_afterwards() {
        let d = project();
        let made = Made {
            data: &d,
            stale: &BTreeSet::new(),
            findings: &[],
        };
        let mut sig = signals(&d, &[], Toolpath::Made(made), |_| false);
        assert_eq!(
            sig.iter().map(OpSignals::state).collect::<Vec<_>>(),
            up_to_date(2)
        );
        sig[0].refused = true;
        sig[1].add(Weight::Nothing(Nothing::NoToolpath));
        let got: Vec<OpState> = sig.iter().map(OpSignals::state).collect();
        assert_eq!(
            got,
            [
                OpState::Error { count: 1 },
                OpState::NothingToCut {
                    reason: Nothing::NoToolpath
                }
            ]
        );
    }

    #[test]
    fn every_state_has_a_word() {
        for st in [
            OpState::Updating,
            OpState::Error { count: 1 },
            OpState::Warning { count: 1 },
            OpState::NothingToCut {
                reason: Nothing::NoShapes,
            },
            OpState::UpToDate,
        ] {
            assert!(!st.label_key().is_empty());
        }
        for n in [Nothing::NoShapes, Nothing::AllSkipped, Nothing::NoToolpath] {
            assert!(!n.label_key().is_empty());
        }
    }
}
