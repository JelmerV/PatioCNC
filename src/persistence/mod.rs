//! Project files in: the one loader that reads a project file's text into the current format ([`load_project_with_report`]), and
//! the notes it reports about what it had to change on the way ([`Note`]). `crate::load_project` is this loader without the notes.
//!
//! The rules that read older shapes of the file are in [`compat`]; the [compatibility policy](../../docs/legacy.md) lists them. The
//! [persistence plan](../../docs/plans/persistence.md) moves the rest of the loader's historical rules here slice by slice.

pub mod compat;

use crate::model::{ProjectData, ProjectFile};
use crate::{i18n, ids, legacy, model, opkind, shapes};

/// What loading changed in a project that the person should be told about. The text is its `Display`, worded for the person (the
/// CLI prints it after `note: `, the app shows it as a warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The manual tabs of these operations (their labels, in file order) were anchored by shape index, as versions before stable
    /// shape ids wrote them. Those anchors cannot be read: an operation left without a manual tab gets evenly spaced tabs instead.
    OldTabs(Vec<String>),
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::OldTabs(ops) => f.write_str(&compat::old_tab_text(ops)),
        }
    }
}

/// Loads a project file and reports what the person should know about the changes loading made ([`Note`]). Keys this version does
/// not know are ignored. A project from a version before 0.8.0 keeps its machine copy as it was (not converted): its post is not a
/// reference, so it cannot export until its machine is chosen again (`machines::old_machine_note` says so; that note is a question
/// about the data, so it is not part of this report). One that has no machine copy but whose job names a dialect or line numbers
/// (those versions kept them there) gets a machine copy with no post, for the same reason: it is never read as GRBL. An operation
/// whose type names no kind refuses the file with a message that names the operation and the type; so does an operation with no
/// type, no id (0) or the id of an earlier operation.
pub fn load_project_with_report(json: &str) -> Result<(ProjectFile, Vec<Note>), String> {
    let f: ProjectFile =
        serde_json::from_str(json).map_err(|e| match opkind::first_unknown_type(json) {
            Some((n, kind)) => i18n::tr_f(
                "Operation {n} has an unknown type \"{kind}\".",
                &[("n", &n), ("kind", &kind)],
            ),
            None => i18n::tr_f("Not a valid project file: {e}", &[("e", &e)]),
        })?;
    // compat(L-PUTIA-01): a PutiaCNC project is read as a PatioCNC one and saved as one
    if legacy::current_tag(&f.app) != "patio-cnc" {
        return Err(i18n::tr("This is not a PatioCNC project file.").into());
    }
    if let Some(n) = opkind::first_missing_type(json) {
        return Err(i18n::tr_f("Operation {n} has no type.", &[("n", &n)]));
    }
    check_operation_ids(&f.data)?;
    let mut f = f;
    f.app = "patio-cnc".into();
    // the project-wide air-cut switch of older projects goes onto each operation: dropping it would cut what was meant as an air cut
    if f.data.job.air {
        for o in f.data.ops.iter_mut() {
            o.p.air = true;
        }
        f.data.job.air = false;
    }
    if f.data.machine.is_none() && job_names_a_dialect(json) {
        f.data.machine = Some(model::Machine {
            post: None,
            ..model::Machine::default()
        });
    }
    ids::normalize(&mut f.data);
    shapes::repair_refs(&mut f.data);
    shapes::linked::refresh(&mut f.data);
    let mut notes = Vec::new();
    let old_tabs = compat::old_tab_ops(json);
    compat::even_tabs_for_lost_anchors(&mut f.data, &old_tabs);
    if !old_tabs.is_empty() {
        notes.push(Note::OldTabs(
            old_tabs.into_iter().map(|(_, label)| label).collect(),
        ));
    }
    Ok((f, notes))
}

/// Refuses a project whose operations do not each have their own id: an id of 0 links no shape, and two operations with one id
/// would both cut every shape linked to it. Operation ids are not renumbered on load (a shape names its operations by id, so
/// renumbering could hand a shape to the wrong operation); the file is refused with a message that names the operation instead.
fn check_operation_ids(d: &ProjectData) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for (i, o) in d.ops.iter().enumerate() {
        let n = i + 1;
        if o.id.get() == 0 {
            return Err(i18n::tr_f("Operation {n} has no id.", &[("n", &n)]));
        }
        if !seen.insert(o.id) {
            return Err(i18n::tr_f(
                "Operation {n} has the id {id}, which an earlier operation has too.",
                &[("n", &n), ("id", &o.id)],
            ));
        }
    }
    Ok(())
}

/// Whether the project's job has `post` or `numbered`, the dialect and the line numbers of versions before 0.8.0 (read with
/// `IgnoredAny`, so nothing else of the project is kept).
fn job_names_a_dialect(json: &str) -> bool {
    use serde::de::IgnoredAny;
    #[derive(serde::Deserialize)]
    struct File {
        data: Data,
    }
    #[derive(serde::Deserialize)]
    struct Data {
        #[serde(default)]
        job: Option<Job>,
    }
    #[derive(serde::Deserialize)]
    struct Job {
        post: Option<IgnoredAny>,
        numbered: Option<IgnoredAny>,
    }
    serde_json::from_str::<File>(json)
        .ok()
        .and_then(|f| f.data.job)
        .is_some_and(|j| j.post.is_some() || j.numbered.is_some())
}
