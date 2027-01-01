//! Project files in and out: the one loader that reads a project file's text into the current format ([`load_project_with_report`]),
//! with the notes it reports about what it had to change on the way ([`Note`]); and the save adapter ([`save_to`], [`to_wire`]) that
//! writes the current format, named after the file and carrying the tools its operations use. `crate::load_project` is the loader
//! without the notes.
//!
//! The rules that read older shapes of the file are in [`compat`]; the [compatibility policy](../../docs/legacy.md) lists them. The
//! [persistence plan](../../docs/plans/persistence.md) moves the rest of the loader's historical rules here slice by slice.

pub mod compat;

use crate::model::{native, ProjectData, ProjectFile};
use crate::{i18n, ids, legacy, opkind, persist, shapes};
use std::path::Path;

/// What loading changed in a project that the person should be told about. The text is its `Display`, worded for the person (the
/// CLI prints it after `note: `, the app shows it as a warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The manual tabs of these operations (their labels, in file order) were anchored by shape index, as versions before stable
    /// shape ids wrote them. Those anchors cannot be read: an operation left without a manual tab gets evenly spaced tabs instead.
    OldTabs(Vec<String>),
    /// This many placed groups led back into themselves or to a group that is not in the file, and were taken out.
    BrokenGroups(usize),
    /// These groups are in the file but nothing places them. They were put on the drawing, not cut, so nothing is lost.
    LostGroups(Vec<String>),
    /// This many groups of a PutiaCNC project could not be made here. Their shapes are loose.
    LooseGroups(usize),
    /// The plugs of these operations had a piece of stock of their own that no project can have as a sheet.
    LostBlanks(Vec<String>),
    /// The plugs of these operations do not lie wholly on the sheet that was their piece of stock.
    PlugsOffSheets(Vec<String>),
    /// These operations have shapes beside the stock of a project whose plugs now have sheets: they are no longer cut from it.
    BesideSheets(Vec<String>),
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::OldTabs(ops) => f.write_str(&compat::old_tab_text(ops)),
            Note::BrokenGroups(n) => f.write_str(&i18n::tr_n(
                *n as u64,
                "{n} group could not be placed and was taken out: it held itself or was missing from the file.",
                "{n} groups could not be placed and were taken out: they held themselves or were missing from the file.",
            )),
            Note::LostGroups(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A group had lost its place in the drawing: {names}. It is now in the middle of the stock and is not cut.",
                "{n} groups had lost their place in the drawing: {names}. They are now in the middle of the stock and are not cut.",
                &[("names", &names.join(", "))],
            )),
            Note::LooseGroups(n) => f.write_str(&i18n::tr_n(
                *n as u64,
                "{n} group of this PutiaCNC project could not be made here, so its shapes are loose now. They are cut as before.",
                "{n} groups of this PutiaCNC project could not be made here, so their shapes are loose now. They are cut as before.",
            )),
            Note::LostBlanks(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "The separate piece of a plug cannot be read as a sheet: {names}. The plug has no sheet of its own now and can be cut together with the pocket: choose a sheet under 'Cut from' in its operation first.",
                "The separate pieces of {n} plugs cannot be read as sheets: {names}. These plugs have no sheets of their own now and can be cut together with the pockets: choose a sheet under 'Cut from' in their operations first.",
                &[("names", &names.join(", "))],
            )),
            Note::PlugsOffSheets(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A plug does not lie wholly on its sheet: {names}. Move it onto the sheet before you cut it.",
                "{n} plugs do not lie wholly on their sheets: {names}. Move them onto the sheets before you cut them.",
                &[("names", &names.join(", "))],
            )),
            Note::BesideSheets(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "The separate piece of the plug is now a sheet. In a project with several sheets, what lies beside them is not cut, and an operation has shapes there: {names}. Move them onto a sheet to cut them.",
                "The separate piece of the plug is now a sheet. In a project with several sheets, what lies beside them is not cut, and {n} operations have shapes there: {names}. Move them onto a sheet to cut them.",
                &[("names", &names.join(", "))],
            )),
        }
    }
}

/// Loads a project file and reports what the person should know about the changes loading made ([`Note`]). Keys this version does
/// not know are ignored. Read are PatioCNC files of [`CURRENT_VERSION`] and PutiaCNC files; every other format is refused with a message
/// that names it. An operation whose type names no kind refuses the file with a message that names the operation and the type; so does an
/// operation with no type, no id (0) or the id of an earlier operation.
///
/// A PutiaCNC project from before 0.8.0 keeps its machine copy as it was (not converted): its post is not a reference, so it cannot
/// export until its machine is chosen again (`machines::old_machine_note` says so; that note is a question about the data, so it is
/// not part of this report). One that has no machine copy but whose job names a dialect or line numbers (those versions kept them there)
/// gets a machine copy with no post, for the same reason: it is never read as GRBL.
pub fn load_project_with_report(json: &str) -> Result<(ProjectFile, Vec<Note>), String> {
    // before the rest is read: a file of another format may not decode at all
    let from = source(json)?;
    // the points of native shapes are derived on reading, within one budget for the whole file (CV2a)
    let read = native::with_point_budget(native::MAX_LOAD_POINTS, || {
        serde_json::from_str::<ProjectFile>(json)
    });
    let mut f: ProjectFile = read.map_err(|e| match opkind::first_unknown_type(json) {
        Some((n, kind)) => i18n::tr_f(
            "Operation {n} has an unknown type \"{kind}\".",
            &[("n", &n), ("kind", &kind)],
        ),
        None => i18n::tr_f("Not a valid project file: {e}", &[("e", &e)]),
    })?;
    crate::sheets::check(&f.data.stock, &f.data.sheets).map_err(|e| e.to_string())?;
    if let Some(n) = opkind::first_missing_type(json) {
        return Err(i18n::tr_f("Operation {n} has no type.", &[("n", &n)]));
    }
    check_operation_ids(&f.data)?;
    // the shapes only PutiaCNC files have, translated once here (`compat`, each rule a row in docs/legacy.md)
    let unreadable = |e: compat::Unreadable| e.to_string();
    let probe = compat::Probe::read(json).map_err(unreadable)?;
    let putia = from == Source::Putia;
    let mut groups = vec![];
    if putia {
        if let Some(what) = compat::newer_than_putia(&f.data) {
            return Err(i18n::tr_f(
                "This project says it is from PutiaCNC, but it has {what}, which PutiaCNC does not have. The file is damaged or was changed by another program.",
                &[("what", &i18n::tr_dyn(what))],
            ));
        }
        compat::air_cut_onto_operations(&mut f.data, &probe).map_err(unreadable)?;
        compat::machine_for_job_dialect(&mut f.data, &probe);
        compat::places_of_tabs_and_starts(&mut f.data, &probe).map_err(unreadable)?;
        compat::import_groups(&mut f.data);
        ids::normalize(&mut f.data);
        groups = compat::marked(&f.data, &probe);
    } else if let Some(key) = compat::foreign(&probe).map_err(unreadable)? {
        return Err(i18n::tr_f(
            "This project has a setting that PatioCNC project format {v} does not have ({key}), so it could be cut in another way than it says. The file is damaged or was changed by another program.",
            &[("v", &CURRENT_VERSION), ("key", &key)],
        ));
    }
    f.app = "patio-cnc".into();
    f.v = CURRENT_VERSION;
    let mut notes = repair_groups(&mut f.data, putia);
    crate::flute::keep_named(&mut f.data);
    validate_and_normalize(&mut f.data);
    crate::nesting::check(&f.data).map_err(|e| e.to_string())?;
    if !crate::document::places::all_there(&f.data) {
        return Err(i18n::tr(
            "A holding tab or a chosen start of this project is on a part of an outline that is not there. The file is damaged or was changed by another program.",
        )
        .into());
    }
    if putia {
        notes.extend(compat::blanks_as_sheets(&mut f.data, &probe).map_err(unreadable)?);
    }
    crate::document::places::refresh(&mut f.data, &mut Default::default());
    if putia {
        let old_tabs = probe.old_tab_ops().map_err(unreadable)?;
        compat::even_tabs_for_lost_anchors(&mut f.data, &old_tabs);
        if !old_tabs.is_empty() {
            notes.push(Note::OldTabs(
                old_tabs.into_iter().map(|(_, label)| label).collect(),
            ));
        }
        // last: it moves shapes, tabs and texts out of the drawing, where the rules above look for them
        let loose = compat::groups(&mut f.data, groups);
        if loose > 0 {
            notes.push(Note::LooseGroups(loose));
        }
    }
    Ok((f, notes))
}

/// The program a project file is from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Patio,
    Putia,
}

/// Whose file it is, by its tag and format number alone, or why it is not read.
fn source(json: &str) -> Result<Source, String> {
    #[derive(serde::Deserialize)]
    struct Head {
        app: String,
        #[serde(default)]
        v: Option<serde_json::Value>,
    }
    let head: Head = serde_json::from_str(json)
        .map_err(|e| i18n::tr_f("Not a valid project file: {e}", &[("e", &e)]))?;
    // compat(L-PUTIA-01): a PutiaCNC project is read as a PatioCNC one and saved as one
    if legacy::current_tag(&head.app) != "patio-cnc" {
        return Err(i18n::tr("This is not a PatioCNC project file.").into());
    }
    let number = head.v.as_ref().and_then(serde_json::Value::as_u64);
    let known = head.v.is_none() || number.is_some_and(|n| n <= PUTIA_VERSION);
    let v = (head.v.as_ref()).map_or(i18n::tr("none").to_string(), |v| v.to_string());
    if head.app != "patio-cnc" {
        return match known {
            true => Ok(Source::Putia),
            false => Err(i18n::tr_f(
                "This project says it is from PutiaCNC with project format {v}, which PutiaCNC never wrote. The file is damaged or was changed by another program.",
                &[("v", &v)],
            )),
        };
    }
    match number {
        Some(n) if n == u64::from(CURRENT_VERSION) => Ok(Source::Patio),
        Some(n) if n > u64::from(CURRENT_VERSION) => Err(i18n::tr_f(
            "This project was saved by a newer version of PatioCNC (project format {v}; this version reads only format {current}). Open it with that version or a newer one.",
            &[("v", &v), ("current", &CURRENT_VERSION)],
        )),
        None if head.v.is_some() => Err(i18n::tr_f(
            "This project has no valid format number ({v}). The file is damaged or was changed by another program.",
            &[("v", &v)],
        )),
        _ => Err(i18n::tr_f(
            "This project was saved by an earlier version of PatioCNC (project format {v}; this version reads only format {current}). Projects of earlier PatioCNC versions are not supported.",
            &[("v", &v), ("current", &CURRENT_VERSION)],
        )),
    }
}

/// Takes the placed groups out of a loaded file that cannot be followed, puts the groups nothing places on the drawing, and says so.
/// The current-format stage would do it too, but silently, and would drop what only they reached: one damaged number took a whole
/// tree of groups away. A PutiaCNC file can hold a Part that nothing places (it is not on its drawing either): that one is dropped.
fn repair_groups(d: &mut ProjectData, putia: bool) -> Vec<Note> {
    if d.parts.is_empty() && d.instances.is_empty() {
        return vec![];
    }
    // first, so that a reference means the same Part before and after ids are made unique
    ids::normalize(d);
    let there: std::collections::HashSet<_> = d.parts.iter().map(|p| p.id).collect();
    let placed = d.instances.len();
    d.instances.retain(|i| there.contains(&i.part));
    let cut = placed - d.instances.len() + crate::nesting::repair(d);
    let mut notes = vec![];
    if cut > 0 {
        notes.push(Note::BrokenGroups(cut));
    } else if putia {
        return notes;
    }
    let lost = crate::nesting::place_lost(d);
    if !lost.is_empty() {
        notes.push(Note::LostGroups(lost));
    }
    notes
}

/// The current-format stage every project goes through on its way to a document, whether it was loaded (after the `compat` rules),
/// made new, recovered or opened as a sample: ids normalized (`ids::normalize`: zero, duplicate and reserved shape ids renumbered,
/// Part and tab references that follow them kept), then references repaired (`shapes::repair_refs`: links to operations, shapes and
/// Parts that are not there dropped), in that order, which the loader always had. Data it has run on is a fixed point, so
/// `Document::new` running it again on a loaded project changes nothing (P19, G12). What a file is refused for (no type, an unknown
/// type, operation ids) is decided before this, on the file.
pub fn validate_and_normalize(d: &mut ProjectData) {
    ids::normalize(d);
    shapes::repair_refs(d);
}

/// The one project format this PatioCNC reads and writes (`ProjectFile::v`, decision G21). Raise it with every change of format, and
/// save the samples and fixtures again: there is no release yet whose files must still open ([policy](../../docs/legacy.md)).
pub const CURRENT_VERSION: u32 = 8;

/// The latest format number PutiaCNC wrote. A file of its first versions has none.
const PUTIA_VERSION: u64 = 2;

/// Whether the project file `json` is one PutiaCNC saved, whatever its name (compat(L-PUTIA-01)): Save does not write into it.
pub fn is_putia(json: &str) -> bool {
    matches!(source(json), Ok(Source::Putia))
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

/// The project as it is written to a file named `stem`: its name follows
/// the file name, and its tool list keeps only the tools an operation references, through any of `tool`, `tool2` (inlay/plug flat,
/// V-carve clearing mill, relief roughing) or `rest` (pocket rest tool, relief detail tool). Dropping a referenced tool would change
/// the program the file makes on another computer (#100).
pub fn project_for_save(p: &ProjectFile, stem: &str) -> ProjectFile {
    let mut out = p.clone();
    out.name = stem.to_string();
    let used: std::collections::BTreeSet<&str> =
        p.data.ops.iter().flat_map(|o| o.p.tool_refs()).collect();
    out.data.tools.retain(|t| used.contains(t.id.as_str()));
    out
}

/// The text of `p` saved as a file named `stem` ([`project_for_save`], then `save_project`): what [`save_to`] writes.
pub fn to_wire(p: &ProjectFile, stem: &str) -> Result<String, String> {
    crate::save_project(&project_for_save(p, stem))
}

/// Saves `p` as the project file at `path`: [`to_wire`] with the file's stem (no stem: an empty name), written atomically
/// (`persist::write_atomic`, so a failed save leaves the old file whole). The error is the text to show after "Save failed: ".
pub fn save_to(path: &Path, p: &ProjectFile) -> Result<(), String> {
    save_to_checked(path, p, || true).map(|_| ())
}

/// [`save_to`], asking `should_commit` right before the old file is replaced (`persist::write_atomic_checked`). `Ok(false)`: it said no
/// and the file is as it was.
pub fn save_to_checked(
    path: &Path,
    p: &ProjectFile,
    should_commit: impl FnOnce() -> bool,
) -> Result<bool, String> {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = to_wire(p, &stem)?;
    persist::write_atomic_checked(path, text.as_bytes(), should_commit).map_err(|e| e.to_string())
}
