//! One state per operation (workspace plan U3b, `docs/plans/workspace-layout.md`, "Operation states"): Updating, Error, Warning,
//! Nothing to cut or Up to date, shown with a sign and a word on the operation's row and in the inspector header.
//!
//! The state is decided in two steps so that no diagnostic model is kept here:
//! - [`OpSignals`] is the small boundary: what is known about one operation (out of date, refused, how many findings block export and
//!   how many only warn, why nothing is cut). Any source feeds it through its public fields or [`OpSignals::add`]; today
//!   [`signals`] fills it from the stale set (`stale::stale_ops`) and the checks' findings (`checks::Finding`). The typed generation
//!   diagnostics of R4.1 can feed the same fields later (an error per refusal, a warning per note, [`Nothing::NoToolpath`]) without
//!   this module learning their types.
//! - [`OpSignals::state`] applies the precedence table: first match wins, Updating > Error > Warning > Nothing to cut > Up to date.
//!
//! Hidden in the view (the eye) is not a state: it never changes what is cut and is not an input here.
use std::collections::BTreeSet;

use crate::checks::{Finding, Kind};
use crate::i18n::{n_, tr};

/// Why an operation cuts nothing. Ordered from the most fundamental: when more than one applies, the first is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Nothing {
    /// The operation has no shapes (`checks::Kind::EmptyOperation`; in the cutting view, so shapes that are all on skipped instances
    /// count as none too).
    NoShapes,
    /// Every shape of the operation is skipped (`checks::Kind::AllSkipped`, when a finding names the operation).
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
    /// Findings that block export, or generation refused it (`count` of them, a refusal counting one).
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
    /// Findings about it that block export.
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

    /// Counts a finding in: an operation without shapes or with every shape skipped cuts nothing (that is its state, not a warning);
    /// any other finding is an error when `blocks`, else a warning.
    pub fn add_finding(&mut self, f: &Finding, blocks: bool) {
        self.add(match f.kind {
            Kind::EmptyOperation => Weight::Nothing(Nothing::NoShapes),
            Kind::AllSkipped => Weight::Nothing(Nothing::AllSkipped),
            _ if blocks => Weight::Error,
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

/// The signals of each of `ops` operations from what core has today: the stale set (indices, as `stale::stale_ops` gives them) and
/// the findings (drawing and toolpath checks). A finding with no operation is about the whole project and counts for none; one with
/// an index past `ops` is ignored.
///
/// `blocks` says which findings block export. Core has no such rule today: every finding is a warning the export dialog asks about
/// once (the GUI signs clamp findings, `Kind::about_clamps`, as errors there), so the caller passes its rule rather than this module
/// inventing one. What generation refused or left empty the caller adds afterwards (`refused`, [`Nothing::NoToolpath`]).
pub fn signals(
    ops: usize,
    stale: &BTreeSet<usize>,
    findings: &[Finding],
    blocks: impl Fn(&Finding) -> bool,
) -> Vec<OpSignals> {
    let mut out = vec![OpSignals::default(); ops];
    for &k in stale {
        if let Some(s) = out.get_mut(k) {
            s.stale = true;
        }
    }
    for f in findings {
        if let Some(s) = f.op.and_then(|k| out.get_mut(k)) {
            s.add_finding(f, blocks(f));
        }
    }
    out
}

/// The state of each of `ops` operations: [`signals`] then [`OpSignals::state`].
pub fn states(
    ops: usize,
    stale: &BTreeSet<usize>,
    findings: &[Finding],
    blocks: impl Fn(&Finding) -> bool,
) -> Vec<OpState> {
    signals(ops, stale, findings, blocks)
        .iter()
        .map(OpSignals::state)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(kind: Kind, op: Option<usize>) -> Finding {
        Finding {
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

    #[test]
    fn states_from_findings_and_the_stale_set() {
        let findings = [
            finding(Kind::Clamp, Some(0)),
            finding(Kind::TooDeep, Some(0)),
            finding(Kind::TooDeep, Some(1)),
            finding(Kind::EmptyOperation, Some(2)),
            finding(Kind::AllSkipped, Some(3)),
            finding(Kind::Shank, Some(4)),
            // about the whole project, or an operation that is not there: counted for none
            finding(Kind::OutsideStock, None),
            finding(Kind::AllSkipped, None),
            finding(Kind::TooDeep, Some(9)),
        ];
        let blocks = |f: &Finding| f.kind.about_clamps();
        let stale = BTreeSet::from([4, 7]);
        let got = states(6, &stale, &findings, blocks);
        assert_eq!(
            got,
            [
                OpState::Error { count: 1 },
                OpState::Warning { count: 1 },
                OpState::NothingToCut {
                    reason: Nothing::NoShapes
                },
                OpState::NothingToCut {
                    reason: Nothing::AllSkipped
                },
                OpState::Updating,
                OpState::UpToDate,
            ]
        );
        let sig = signals(6, &stale, &findings, blocks);
        assert_eq!((sig[0].errors, sig[0].warnings), (1, 1));
        assert_eq!(sig[2].warnings, 0, "an empty operation is not a warning");
        // with no rule that blocks, every finding warns
        assert_eq!(
            states(1, &BTreeSet::new(), &findings[..1], |_| false),
            [OpState::Warning { count: 1 }]
        );
    }

    #[test]
    fn what_generation_reports_is_added_afterwards() {
        let mut sig = signals(2, &BTreeSet::new(), &[], |_| false);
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
