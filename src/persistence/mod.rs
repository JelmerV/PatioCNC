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
    /// This many groups inside groups led back into themselves or to a group that is not in the file, and were taken out.
    BrokenGroups(usize),
    /// These groups were only reached through such a reference. They were put on the drawing, not cut, so nothing is lost.
    LostGroups(Vec<String>),
    /// These groups of an older version could not be read as Parts without a change to the program or to what belongs together, so
    /// their shapes are still loose shapes with the old group mark.
    OldGroups(Vec<String>),
    /// These linked features in Parts were kept with settings that do not make their outlines. They are plain shapes now, as drawn.
    OldFeatures(Vec<String>),
    /// These linked inlays in Parts have a plug whose settings do not give its place. They are as drawn, but make no program.
    OldPlugs(Vec<String>),
    /// The plugs of these operations had a piece of stock of their own that no project can have as a sheet.
    LostBlanks(Vec<String>),
    /// The plugs of these operations do not lie wholly on the sheet that was their piece of stock.
    PlugsOffSheets(Vec<String>),
    /// These operations have shapes beside the stock of a project whose plugs now have sheets: they are no longer cut from it.
    BesideSheets(Vec<String>),
    /// These linked features in Parts cannot be made now and are not cut.
    HeldFeatures(Vec<String>),
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::OldTabs(ops) => f.write_str(&compat::old_tab_text(ops)),
            Note::BrokenGroups(n) => f.write_str(&i18n::tr_n(
                *n as u64,
                "{n} group inside another could not be placed and was taken out: it held itself or was missing from the file.",
                "{n} groups inside others could not be placed and were taken out: they held themselves or were missing from the file.",
            )),
            Note::LostGroups(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A group had lost its place in the drawing: {names}. It is now in the middle of the stock and is not cut.",
                "{n} groups had lost their place in the drawing: {names}. They are now in the middle of the stock and are not cut.",
                &[("names", &names.join(", "))],
            )),
            Note::OldGroups(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A group could not become a Part and stays as it was: {names}. Converting it could change what is cut or separate shapes that belong together.",
                "{n} groups could not become Parts and stay as they were: {names}. Converting them could change what is cut or separate shapes that belong together.",
                &[("names", &first_names(names))],
            )),
            Note::OldFeatures(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A linked feature in a part no longer follows its source: {names}. An older version saved it with settings that would draw it in another place or shape. Its outlines are as they were in the file.",
                "{n} linked features in parts no longer follow their sources: {names}. An older version saved them with settings that would draw them in another place or shape. Their outlines are as they were in the file.",
                &[("names", &first_names(names))],
            )),
            Note::OldPlugs(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "The plug of a linked inlay in a part was placed by an older version, and its settings do not give that place: {names}. It is drawn as in the file, but makes no program until you choose another place under 'Cut from' in its plug operation: that places the plug again.",
                "The plugs of {n} linked inlays in parts were placed by an older version, and their settings do not give that place: {names}. They are drawn as in the file, but make no program until you choose another place under 'Cut from' in their plug operations: that places the plugs again.",
                &[("names", &first_names(names))],
            )),
            Note::LostBlanks(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "The separate piece of a plug cannot be read as a sheet: {names}. The plug has no sheet of its own now and can be cut together with the pocket: choose a sheet under 'Cut from' in its operation first.",
                "The separate pieces of {n} plugs cannot be read as sheets: {names}. These plugs have no sheets of their own now and can be cut together with the pockets: choose a sheet under 'Cut from' in their operations first.",
                &[("names", &first_names(names))],
            )),
            Note::PlugsOffSheets(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A plug does not lie wholly on its sheet: {names}. Move it onto the sheet before you cut it.",
                "{n} plugs do not lie wholly on their sheets: {names}. Move them onto the sheets before you cut them.",
                &[("names", &first_names(names))],
            )),
            Note::BesideSheets(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "The separate piece of the plug is now a sheet. In a project with several sheets, what lies beside them is not cut, and an operation has shapes there: {names}. Move them onto a sheet to cut them.",
                "The separate piece of the plug is now a sheet. In a project with several sheets, what lies beside them is not cut, and {n} operations have shapes there: {names}. Move them onto a sheet to cut them.",
                &[("names", &first_names(names))],
            )),
            Note::HeldFeatures(names) => f.write_str(&i18n::tr_nf(
                names.len() as u64,
                "A linked feature in a part does not fit its source or settings: {names}. It is drawn as in the file and makes no program. Once that is corrected it is drawn again, possibly in another place, so check it then.",
                "{n} linked features in parts do not fit their sources or settings: {names}. They are drawn as in the file and make no program. Once that is corrected they are drawn again, possibly in another place, so check them then.",
                &[("names", &first_names(names))],
            )),
        }
    }
}

/// The names for a note, cut off after the first few: a file can have thousands of groups.
fn first_names(names: &[String]) -> String {
    const SHOWN: usize = 5;
    let shown = names[..names.len().min(SHOWN)].join(", ");
    if names.len() > SHOWN {
        format!("{shown}, …")
    } else {
        shown
    }
}

/// Loads a project file and reports what the person should know about the changes loading made ([`Note`]). Keys this version does
/// not know are ignored. A project from a version before 0.8.0 keeps its machine copy as it was (not converted): its post is not a
/// reference, so it cannot export until its machine is chosen again (`machines::old_machine_note` says so; that note is a question
/// about the data, so it is not part of this report). One that has no machine copy but whose job names a dialect or line numbers
/// (those versions kept them there) gets a machine copy with no post, for the same reason: it is never read as GRBL. An operation
/// whose type names no kind refuses the file with a message that names the operation and the type; so does an operation with no
/// type, no id (0) or the id of an earlier operation, and so does a file of a newer format version than [`CURRENT_VERSION`].
pub fn load_project_with_report(json: &str) -> Result<(ProjectFile, Vec<Note>), String> {
    // the points of native shapes are derived on reading, within one budget for the whole file (CV2a)
    let read = native::with_point_budget(native::MAX_LOAD_POINTS, || {
        serde_json::from_str::<ProjectFile>(json)
    });
    let f: ProjectFile = read.map_err(|e| {
        // a newer version's file may not decode at all: say that, not that it is malformed
        if let Some(v) = newer_version_of(json) {
            return newer_version(v);
        }
        match opkind::first_unknown_type(json) {
            Some((n, kind)) => i18n::tr_f(
                "Operation {n} has an unknown type \"{kind}\".",
                &[("n", &n), ("kind", &kind)],
            ),
            None => i18n::tr_f("Not a valid project file: {e}", &[("e", &e)]),
        }
    })?;
    // compat(L-PUTIA-01): a PutiaCNC project is read as a PatioCNC one and saved as one
    if legacy::current_tag(&f.app) != "patio-cnc" {
        return Err(i18n::tr("This is not a PatioCNC project file.").into());
    }
    if u64::from(f.v) > u64::from(CURRENT_VERSION) {
        return Err(newer_version(f.v.into()));
    }
    // native geometry exists only in format 3 (CV2a): in an older-format file it was not written by PatioCNC
    if f.v < native::NATIVE_VERSION && native::has_native(&f.data) {
        return Err(i18n::tr_f(
            "This project has curved shapes but says it is format {v}, which cannot hold them.",
            &[("v", &f.v)],
        ));
    }
    // groups inside groups exist only in format 4
    if f.v < native::NESTED_VERSION && crate::nesting::is_nested(&f.data) {
        return Err(i18n::tr_f(
            "This project has groups inside groups but says it is format {v}, which cannot hold them.",
            &[("v", &f.v)],
        ));
    }
    // more than one sheet exists only in format 5
    if f.v < native::SHEETS_VERSION && !f.data.sheets.is_empty() {
        return Err(i18n::tr_f(
            "This project has several sheets but says it is format {v}, which cannot hold them.",
            &[("v", &f.v)],
        ));
    }
    crate::sheets::check(&f.data.stock, &f.data.sheets).map_err(|e| e.to_string())?;
    if let Some(n) = opkind::first_missing_type(json) {
        return Err(i18n::tr_f("Operation {n} has no type.", &[("n", &n)]));
    }
    check_operation_ids(&f.data)?;
    let mut f = f;
    f.app = "patio-cnc".into();
    // the historical shapes, translated once here (`compat`, each rule a row in docs/legacy.md): the rules that read the text read
    // it through one probe
    let probe = compat::Probe::read(json);
    compat::air_cut_onto_operations(&mut f.data, &probe);
    compat::machine_for_job_dialect(&mut f.data, &probe);
    let mut notes = repair_groups(&mut f.data);
    crate::flute::keep_named(&mut f.data);
    validate_and_normalize(&mut f.data);
    crate::nesting::check(&f.data).map_err(|e| e.to_string())?;
    // before anything asks where a linked plug goes
    notes.extend(compat::blanks_as_sheets(&mut f.data, &probe));
    // before the first refresh, which draws a feature again from its settings
    notes.extend(compat::features_in_parts(&mut f.data));
    shapes::linked::refresh(&mut f.data);
    let old_tabs = probe.old_tab_ops();
    compat::even_tabs_for_lost_anchors(&mut f.data, &old_tabs);
    if !old_tabs.is_empty() {
        notes.push(Note::OldTabs(
            old_tabs.into_iter().map(|(_, label)| label).collect(),
        ));
    }
    // last: it moves shapes, tabs and records out of the drawing, where the rules above look for them
    let left = compat::old_groups(&mut f.data);
    if !left.is_empty() {
        notes.push(Note::OldGroups(left));
    }
    Ok((f, notes))
}

/// Takes the references out of a loaded file's nested groups that cannot be followed, and says so. The current-format stage would
/// do it too, but silently, and would drop what only they reached.
fn repair_groups(d: &mut ProjectData) -> Vec<Note> {
    if !crate::nesting::is_nested(d) {
        return vec![];
    }
    // first, so that a reference means the same Part before and after ids are made unique
    ids::normalize(d);
    let cut = crate::nesting::repair(d);
    if cut == 0 {
        return vec![];
    }
    let mut notes = vec![Note::BrokenGroups(cut)];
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

/// The newest project format version this PatioCNC reads and writes (`ProjectFile::v`), decision M14: a file save stamps the
/// lowest version that holds the project ([`project_for_save`]: 5 with several sheets, 4 with groups inside groups, 3 with native curve geometry, CV2a,
/// otherwise 2), a file of an
/// older version (0, a file without `v`, or 1) is read as it always was, and a file of a newer version is refused, because this
/// version cannot know what that one changed. Raise it with a change of format that older versions must not read.
pub const CURRENT_VERSION: u32 = crate::model::native::SHEETS_VERSION;

/// The refusal of a file whose version `v` is newer than [`CURRENT_VERSION`].
fn newer_version(v: u64) -> String {
    i18n::tr_f(
        "This project was saved by a newer version of PatioCNC (project format {v}; this version reads formats up to {current}). Open it with that version or a newer one.",
        &[("v", &v), ("current", &CURRENT_VERSION)],
    )
}

/// The version of a PatioCNC project file's text that did not decode, when it is newer than [`CURRENT_VERSION`]: read on its own (a
/// PatioCNC or PutiaCNC `app` tag and a whole-number `v`), so a newer file is refused as newer whatever else changed in it.
fn newer_version_of(json: &str) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct Head {
        app: String,
        v: u64,
    }
    serde_json::from_str::<Head>(json)
        .ok()
        .filter(|h| legacy::current_tag(&h.app) == "patio-cnc")
        .map(|h| h.v)
        .filter(|&v| v > u64::from(CURRENT_VERSION))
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

/// The project as it is written to a file named `stem`: in the lowest format version that holds it (M14, CV2a), its name follows
/// the file name, and its tool list keeps only the tools an operation references, through any of `tool`, `tool2` (inlay/plug flat,
/// V-carve clearing mill, relief roughing) or `rest` (pocket rest tool, relief detail tool). Dropping a referenced tool would change
/// the program the file makes on another computer (#100).
pub fn project_for_save(p: &ProjectFile, stem: &str) -> ProjectFile {
    let mut out = p.clone();
    out.name = stem.to_string();
    // the lowest format that holds it: 2 unless it has native geometry (CV2a), groups inside groups or several sheets
    out.v = crate::model::native::format_version(&out.data);
    // a typed edit can leave a cutting order that no longer says anything: such a project is written without the key
    crate::cut_order::tidy(&mut out.data);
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
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = to_wire(p, &stem)?;
    persist::write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())
}
