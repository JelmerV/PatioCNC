//! The loader's rules for the project files of PutiaCNC: each reads something only its files have and turns it into the current
//! format, once, at import ([compatibility policy](../../docs/legacy.md)). Nothing after the loader sees the old shape, and nothing
//! writes it. Every rule is tagged `compat(L-xx)` with its row in `docs/legacy.md`. A PatioCNC file with one of these shapes is refused
//! ([`foreign`]): this program never wrote it, and reading past it could cut something else.
//!
//! The rules that read the file's text, not its data (an air cut, a job dialect, tab anchors by shape index, group marks), read it
//! through one [`Probe`]: the text is read once more, skipping everything but the job, the operations and the marks of the shapes.

mod groups;
pub(crate) use groups::{groups, import_groups, marked};

use crate::i18n::{n_, tr_f};
use crate::model::{self, ProjectData};
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::value::RawValue;

/// What only a shape of a PutiaCNC file has.
#[derive(Deserialize, Default)]
struct Mark {
    /// The group made with its Ctrl+G: shapes with the same number belong together.
    #[serde(default)]
    ug: Option<i64>,
    /// Another name for `op`.
    #[serde(default)]
    ops: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct PartMarks {
    #[serde(default)]
    loops: Vec<Mark>,
}

/// The parts of a project file's text the text rules read. Read once per load, after the file has loaded (so the text is a project:
/// the probe itself cannot fail then; on other text every part is empty).
pub struct Probe<'a> {
    job: Option<&'a RawValue>,
    ops: Option<&'a RawValue>,
    /// The marks of the shapes on the drawing, and of those in each Part, in the order of the file.
    loops: Vec<Mark>,
    parts: Vec<Vec<Mark>>,
}

impl<'a> Probe<'a> {
    pub fn read(json: &'a str) -> Probe<'a> {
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
            #[serde(default)]
            parts: Vec<PartMarks>,
        }
        let d = serde_json::from_str::<File>(json).ok().and_then(|f| f.data);
        match d {
            Some(d) => Probe {
                job: d.job,
                ops: d.ops,
                loops: d.loops,
                parts: d.parts.into_iter().map(|p| p.loops).collect(),
            },
            None => Probe {
                job: None,
                ops: None,
                loops: vec![],
                parts: vec![],
            },
        }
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

    /// Whether the job of the file sets the old project-wide air-cut switch (`job.air: true`). Parsed from `data.job` alone; a job
    /// whose `air` is not a flag sets nothing.
    pub fn job_air(&self) -> bool {
        #[derive(Deserialize)]
        struct Job {
            #[serde(default)]
            air: bool,
        }
        self.job
            .and_then(|j| serde_json::from_str::<Job>(j.get()).ok())
            .is_some_and(|j| j.air)
    }

    /// The operations whose manual tabs were anchored by shape index (`tabPts[].l` without `s`), as versions before stable shape
    /// ids wrote them, as `(index, label)`. Parsed from `data.ops` alone; empty when none did (or the text is not a project).
    pub fn old_tab_ops(&self) -> Vec<(usize, String)> {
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
        let Some(ops) = self
            .ops
            .and_then(|o| serde_json::from_str::<Vec<Op>>(o.get()).ok())
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, o) in ops.iter().enumerate() {
            let Some(pts) = &o.p.tab_pts else { continue };
            if !pts
                .iter()
                .any(|t| t.contains_key("l") && !t.contains_key("s"))
            {
                continue;
            }
            let label = if o.name.trim().is_empty() {
                format!("{} {}", crate::objects::op_kind_label(&o.p.kind), i + 1)
            } else {
                o.name.trim().to_string()
            };
            out.push((i, label));
        }
        out
    }
}

/// What a PatioCNC file has that this program never writes, by its key: a key of PutiaCNC's files that would change what is cut if it
/// were ignored. None in a file this program saved.
pub(crate) fn foreign(probe: &Probe) -> Option<&'static str> {
    let marks = || probe.loops.iter().chain(probe.parts.iter().flatten());
    if probe.job_has_air() {
        Some("job.air")
    } else if probe.job_names_a_dialect() {
        Some("job.post")
    } else if !probe.old_tab_ops().is_empty() {
        Some("tabPts.l")
    } else if marks().any(|m| m.ops.is_some()) {
        Some("loops.ops")
    } else {
        marks().any(|m| m.ug.is_some()).then_some("loops.ug")
    }
}

/// What a PutiaCNC file holds that PutiaCNC never had: curves, groups in groups, linked features, generated sets or a cutting order.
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
        (!d.cut_order.is_empty()).then_some(n_("a cutting order"))
    }
}

/// compat(L-PROJ-01): see docs/legacy.md. The project-wide air-cut switch of older projects (`job.air`) goes onto each operation:
/// dropping it would cut what was meant as an air cut (P04). The model has no such switch (C01, slice 8.4): it is read from the
/// file's text alone, here, before anything reads the operations.
pub(crate) fn air_cut_onto_operations(d: &mut ProjectData, probe: &Probe) {
    if probe.job_air() {
        for o in d.ops.iter_mut() {
            o.p.air = true;
        }
    }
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
    Probe::read(json).old_tab_ops()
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
