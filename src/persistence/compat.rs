//! The loader's rules for the project files of PutiaCNC: each reads something only its files have and turns it into the current
//! format, once, at import ([compatibility policy](../../docs/legacy.md)). Nothing after the loader sees the old shape, and nothing
//! writes it. Every rule is tagged `compat(L-xx)` with its row in `docs/legacy.md`. A PatioCNC file with one of these shapes is refused
//! ([`foreign`]): this program never wrote it, and reading past it could cut something else.
//!
//! The rules that read the file's text, not its data (an air cut, a job dialect, tabs, group marks), read it
//! through one [`Probe`]: the text is read once more, skipping everything but the job, the operations and the marks of the shapes.
//! What a rule cannot read refuses the file ([`Unreadable`]): read past, it would be a group, an air cut or a tab lost without a word.

mod blanks;
mod groups;
mod places;
pub(crate) use blanks::blanks_as_sheets;
pub(crate) use groups::{groups, import_groups, marked};
pub(crate) use places::places_of_tabs_and_starts;

use crate::i18n::{n_, tr_f};
use crate::model::{self, ProjectData};
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::value::RawValue;

/// A part of a project file's text that a rule here cannot read: which, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable(String);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&tr_f(
            "Part of this project cannot be read: {e}. The file is damaged or was changed by another program.",
            &[("e", &self.0)],
        ))
    }
}

impl std::error::Error for Unreadable {}

/// Reads `raw`, the value of `key`.
fn part<'a, T: Deserialize<'a>>(key: &str, raw: &'a RawValue) -> Result<T, Unreadable> {
    serde_json::from_str(raw.get()).map_err(|e| {
        // the position is one in `raw`, not in the file
        let e = e.to_string();
        let what = e.rsplit_once(" at line ").map_or(&*e, |(what, _)| what);
        Unreadable(format!("{key}: {what}"))
    })
}

/// A whole number or nothing; an error names the key.
fn group_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Option::deserialize(d).map_err(|e| serde::de::Error::custom(format_args!("loops.ug: {e}")))
}

/// What only a shape of a PutiaCNC file has.
#[derive(Deserialize, Default)]
struct Mark {
    /// The group made with its Ctrl+G: shapes with the same number belong together.
    #[serde(default, deserialize_with = "group_number")]
    ug: Option<i64>,
    /// Another name for `op`.
    #[serde(default)]
    ops: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct PartMarks<'a> {
    #[serde(default)]
    loops: Vec<Mark>,
    #[serde(default, borrow)]
    tabs: Option<&'a RawValue>,
}

/// The parts of a project file's text the text rules read. Read once per load, after the file has decoded.
pub struct Probe<'a> {
    job: Option<&'a RawValue>,
    ops: Option<&'a RawValue>,
    /// The marks of the shapes on the drawing, and of those in each Part, in the order of the file.
    loops: Vec<Mark>,
    parts: Vec<Vec<Mark>>,
    /// The manual tabs of each Part.
    part_tabs: Vec<Option<&'a RawValue>>,
}

impl<'a> Probe<'a> {
    pub fn read(json: &'a str) -> Result<Probe<'a>, Unreadable> {
        #[derive(Deserialize)]
        struct File<'a> {
            #[serde(default, borrow)]
            data: Option<Data<'a>>,
        }
        #[derive(Deserialize)]
        struct Data<'a> {
            #[serde(default, borrow)]
            job: Option<&'a RawValue>,
            #[serde(default, borrow)]
            ops: Option<&'a RawValue>,
            #[serde(default)]
            loops: Vec<Mark>,
            #[serde(default, borrow)]
            parts: Vec<PartMarks<'a>>,
        }
        let file: File = serde_json::from_str(json).map_err(|e| Unreadable(e.to_string()))?;
        Ok(match file.data {
            Some(d) => {
                let (parts, part_tabs) = d.parts.into_iter().map(|p| (p.loops, p.tabs)).unzip();
                Probe {
                    job: d.job,
                    ops: d.ops,
                    loops: d.loops,
                    parts,
                    part_tabs,
                }
            }
            None => Probe {
                job: None,
                ops: None,
                loops: vec![],
                parts: vec![],
                part_tabs: vec![],
            },
        })
    }

    /// Whether the job of the file names a dialect or line numbers (`job.post`, `job.numbered`), as versions before 0.8.0 kept
    /// them there. Parsed from `data.job` alone, with the rule's own types: a `null` value names nothing. A job whose old keys
    /// cannot be read (a key given twice, or a job written as a list, which the model reads as defaults) names one too, so the project
    /// fails closed (no post, no export) instead of being read as GRBL.
    pub fn job_names_a_dialect(&self) -> bool {
        #[derive(Deserialize)]
        struct Job {
            post: Option<IgnoredAny>,
            numbered: Option<IgnoredAny>,
        }
        self.job
            .is_some_and(|j| match serde_json::from_str::<Job>(j.get()) {
                Ok(j) => j.post.is_some() || j.numbered.is_some(),
                Err(_) => true,
            })
    }

    /// Whether the job of the file has the old project-wide air-cut switch, on or off, or cannot be read.
    fn job_has_air(&self) -> bool {
        #[derive(Deserialize)]
        struct Job {
            air: Option<IgnoredAny>,
        }
        self.job
            .is_some_and(|j| serde_json::from_str::<Job>(j.get()).map_or(true, |j| j.air.is_some()))
    }

    /// Whether the job of the file sets the old project-wide air-cut switch (`job.air: true`). Parsed from `data.job` alone. An `air`
    /// that is not a flag, or is there twice, is unreadable: whether to cut is not to be guessed.
    pub fn job_air(&self) -> Result<bool, Unreadable> {
        #[derive(Deserialize)]
        struct Job {
            #[serde(default)]
            air: bool,
        }
        let job = self.job.map(|j| part::<Job>("job.air", j)).transpose()?;
        Ok(job.is_some_and(|j| j.air))
    }

    /// The operations whose manual tabs were anchored by shape index (`tabPts[].l` without the id `s`), as versions before stable shape
    /// ids wrote them, as `(index, label)`. Parsed from `data.ops` alone; empty when none did.
    pub fn old_tab_ops(&self) -> Result<Vec<(usize, String)>, Unreadable> {
        #[derive(Deserialize)]
        struct Op {
            #[serde(default)]
            name: String,
            #[serde(default)]
            p: Params,
        }
        #[derive(Deserialize, Default)]
        struct Params {
            /// The operation's kind, as files keep it (`p.type`): an unnamed operation is called by its kind and number.
            #[serde(default, rename = "type")]
            kind: String,
            #[serde(default, rename = "tabPts")]
            tab_pts: Option<Vec<serde_json::Map<String, serde_json::Value>>>,
        }
        let ops = self.ops.map(|o| part::<Vec<Op>>("ops", o)).transpose()?;
        let ops = ops.unwrap_or_default();
        let mut out = Vec::new();
        for (i, o) in ops.iter().enumerate() {
            let Some(pts) = &o.p.tab_pts else { continue };
            // no shape has the id 0
            let anchored = |t: &serde_json::Map<_, _>| t.get("s").is_some_and(|s| *s != 0);
            if !pts.iter().any(|t| t.contains_key("l") && !anchored(t)) {
                continue;
            }
            let label = if o.name.trim().is_empty() {
                format!("{} {}", crate::objects::op_kind_label(&o.p.kind), i + 1)
            } else {
                o.name.trim().to_string()
            };
            out.push((i, label));
        }
        Ok(out)
    }
}

/// What a PatioCNC file has that this program never writes, by its key: a key of PutiaCNC's files that would change what is cut if it
/// were ignored. None in a file this program saved.
pub(crate) fn foreign(probe: &Probe) -> Result<Option<&'static str>, Unreadable> {
    let marks = || probe.loops.iter().chain(probe.parts.iter().flatten());
    Ok(if probe.job_has_air() {
        Some("job.air")
    } else if probe.job_names_a_dialect() {
        Some("job.post")
    } else if !probe.old_tab_ops()?.is_empty() {
        Some("tabPts.l")
    } else if probe.has_blanks()? {
        Some("piece")
    } else if marks().any(|m| m.ops.is_some()) {
        Some("loops.ops")
    } else {
        marks().any(|m| m.ug.is_some()).then_some("loops.ug")
    })
}

/// What a PutiaCNC file holds that PutiaCNC never had: curves, groups in groups, linked features, generated sets or more than one
/// sheet.
/// Such a file was not written by it.
pub(crate) fn newer_than_putia(d: &ProjectData) -> Option<&'static str> {
    let mut groups = (d.groups.iter()).chain(d.parts.iter().flat_map(|p| &p.groups));
    if model::native::has_native(d) {
        Some(n_("curves"))
    } else if crate::nesting::is_nested(d) {
        Some(n_("groups in groups"))
    } else if groups.any(|g| g.linked.is_some() || g.generated.is_some()) {
        Some(n_("linked or generated shapes"))
    } else {
        (!d.sheets.is_empty()).then_some(n_("several sheets"))
    }
}

/// compat(L-PROJ-01): see docs/legacy.md. The project-wide air-cut switch of older projects (`job.air`) goes onto each operation:
/// dropping it would cut what was meant as an air cut (P04). The model has no such switch (C01, slice 8.4): it is read from the
/// file's text alone, here, before anything reads the operations.
pub(crate) fn air_cut_onto_operations(
    d: &mut ProjectData,
    probe: &Probe,
) -> Result<(), Unreadable> {
    if probe.job_air()? {
        for o in d.ops.iter_mut() {
            o.p.air = true;
        }
    }
    Ok(())
}

/// compat(L-PROJ-02): see docs/legacy.md. A project without a machine copy whose job names a dialect or line numbers
/// ([`Probe::job_names_a_dialect`]) gets a machine copy with no post (P05): it cannot export until its machine is chosen again, and
/// it is never read as GRBL. Its old machine is not converted and no post is guessed.
pub(crate) fn machine_for_job_dialect(d: &mut ProjectData, probe: &Probe) {
    if d.machine.is_none() && probe.job_names_a_dialect() {
        d.machine = Some(model::Machine {
            post: None,
            ..model::Machine::default()
        });
    }
}

/// The operations of a project file's text whose manual tabs were anchored by shape index, as `(index, label)`
/// ([`Probe::old_tab_ops`]). Empty when none did (or the text is not a project).
pub fn old_tab_ops(json: &str) -> Vec<(usize, String)> {
    Probe::read(json)
        .and_then(|p| p.old_tab_ops())
        .unwrap_or_default()
}

/// compat(L-PROJ-03): see docs/legacy.md. Manual tabs anchored by shape index (before stable shape ids) cannot be read, and
/// `repair_refs` drops them. An operation of
/// `old` ([`old_tab_ops`]) left with an empty manual list would cut its part free although it asks for tabs, and the note saying so
/// would be gone after one save, so it gets evenly spaced tabs instead (the load report tells the person to check them). Runs after
/// `repair_refs`.
pub(crate) fn even_tabs_for_lost_anchors(d: &mut ProjectData, old: &[(usize, String)]) {
    for (i, _) in old {
        if let Some(o) = d
            .ops
            .get_mut(*i)
            .filter(|o| o.p.tab_pts.as_ref().is_some_and(Vec::is_empty))
        {
            o.p.tab_pts = None;
        }
    }
}

/// What to tell the person about a project whose manual tabs were anchored by shape index (see [`old_tab_ops`]). Those anchors cannot
/// be read: the loader drops them, and an operation left with no manual tab gets evenly spaced tabs instead, so the part is still
/// held. Names every operation that had such tabs; `None` when none did (or the text is not a project). The same text as the load
/// report's [`Note::OldTabs`](super::Note::OldTabs).
pub fn old_tab_note(json: &str) -> Option<String> {
    let names: Vec<String> = old_tab_ops(json).into_iter().map(|(_, n)| n).collect();
    (!names.is_empty()).then(|| old_tab_text(&names))
}

/// The text of the old-tabs note for the operations `names` (not empty).
pub(crate) fn old_tab_text(names: &[String]) -> String {
    let list = match names.len() {
        0 | 1 => names.first().cloned().unwrap_or_default(),
        2 => format!("{} and {}", names[0], names[1]),
        n => format!("{}, and {}", names[..n - 1].join(", "), names[n - 1]),
    };
    tr_f(
        "Manual tabs of {ops} were placed by an older version and could not be kept: evenly spaced tabs hold the part instead. Check them, or place them again.",
        &[("ops", &list)],
    )
}
