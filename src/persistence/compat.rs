//! The loader's rules for older shapes of a project file: each reads something only historical files have and turns it into the
//! current format, once, at import ([compatibility policy](../../docs/legacy.md)). Nothing after the loader sees the old shape, and
//! nothing writes it. Every rule is tagged `compat(L-xx)` with its row in `docs/legacy.md`.
//!
//! The rules that read the file's text, not its data (a job dialect, tab anchors by shape index), read it through one [`Probe`]:
//! the text is read once more, skipping everything but `data.job` and `data.ops`, and each rule parses only its own part.

mod blanks;
mod groups;
pub(crate) use blanks::blanks_as_sheets;
pub(crate) use groups::old_groups;

use crate::i18n::tr_f;
use crate::model::{self, ProjectData};
use serde::Deserialize;
use serde_json::value::RawValue;

/// The parts of a project file's text the text rules read: `data.job` and `data.ops`, as they are in the file. Read once per load,
/// after the file has loaded (so the text is a project: the probe itself cannot fail then; on other text both parts are empty).
pub struct Probe<'a> {
    job: Option<&'a RawValue>,
    ops: Option<&'a RawValue>,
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
        }
        let d = serde_json::from_str::<File>(json).ok().and_then(|f| f.data);
        Probe {
            job: d.as_ref().and_then(|d| d.job),
            ops: d.as_ref().and_then(|d| d.ops),
        }
    }

    /// Whether the job of the file names a dialect or line numbers (`job.post`, `job.numbered`), as versions before 0.8.0 kept
    /// them there. Parsed from `data.job` alone, with the rule's own types: a `null` value names nothing. A job whose old keys
    /// cannot be read (a key given twice, or a job written as a list, which the model reads as defaults) names one too, so the project
    /// fails closed (no post, no export) instead of being read as GRBL.
    pub fn job_names_a_dialect(&self) -> bool {
        use serde::de::IgnoredAny;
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

/// compat(L-PROJ-06): see docs/legacy.md. The linked features in Parts get settings that make their outlines in the Part's own
/// coordinates, or none: older versions kept the settings for the stock and never drew such a feature again. No outline changes.
pub(crate) fn features_in_parts(d: &mut ProjectData) -> Vec<super::Note> {
    use super::Note;
    let held = crate::shapes::linked::import_held(d);
    [
        (Note::OldFeatures as fn(_) -> _, held.unlinked),
        (Note::OldPlugs, held.plugs),
        (Note::HeldFeatures, held.waiting),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(note, names)| note(names))
    .collect()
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
