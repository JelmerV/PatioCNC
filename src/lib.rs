// Style lints that do not suit this code: geometry loops index several arrays by one counter (clearer than zips), and drawing/toolpath helpers take many plain parameters. Rewriting them would only risk changing the G-code.
// Shapes keep their points flat (x, y, x, y ...), so `chunks_exact(2)` is the natural way to read them; newer clippy suggests `as_chunks`.
#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
#![allow(
    clippy::needless_range_loop,
    clippy::field_reassign_with_default,
    clippy::explicit_counter_loop,
    clippy::manual_clamp,
    clippy::while_let_loop,
    clippy::neg_cmp_op_on_partial_ord
)]
#![deny(clippy::unwrap_used, clippy::expect_used)]
pub mod arcs;
pub mod arrays;
pub mod backdrop;
pub mod backup;
pub mod bitmap;
pub mod checks;
pub mod cleanup;
pub mod clip;
pub mod commands;
pub mod crosscheck;
pub mod document;
pub mod drawing_export;
pub mod dxf;
pub mod expand;
pub mod feeds;
pub mod fingerprint;
pub mod fit_joints;
pub mod flute;
pub mod gcodelink;
pub mod generators;
pub mod grblsettings;
pub mod history;
pub mod i18n;
pub mod i18n_tools;
pub mod ids;
pub mod joints;
pub mod legacy;
pub mod linetext;
pub mod machines;
pub mod model;
pub mod modes;
pub mod motion;
pub mod moves;
pub mod nest;
pub mod number;
pub mod parts;
pub mod path_cues;
pub mod photo;
pub mod pieces;
pub mod post;
pub mod program;
pub mod relief;
pub mod reliefshapes;
pub mod replay;
pub mod rest;
pub mod role;
pub mod sample;
pub mod selection;
pub mod settings;
pub mod setup;
pub mod setupsheet;
pub mod sha256;
pub mod shapes;
pub mod sim;
pub mod split;
pub mod summary;
pub mod surface;
pub mod svg;
pub mod text;
pub mod toollib;
pub mod toolnum;
pub mod tools;
pub mod verify;
// Only `unwrap_used` is exempted: `expect_used` is enforced here too, because a panic in the G-code pipeline costs the
// user their program.
#[allow(clippy::unwrap_used)]
pub mod toolpath;
pub mod trim;

pub use model::{ProjectData, ProjectFile, Units};
pub use toolpath::{generate, generate_with, Output};

/// Load a project file. Keys this version does not know are ignored. A project from a version before 0.8.0 keeps its machine copy as
/// it was (not converted): its post is not a reference, so it cannot export until its machine is chosen again
/// (`machines::old_machine_note` says so). One that has no machine copy but whose job names a dialect or line numbers (those versions
/// kept them there) gets a machine copy with no post, for the same reason: it is never read as GRBL. An operation whose type names no
/// kind refuses the file with a message that names the operation and the type; so does an operation with no type, no id (0) or the id
/// of an earlier operation.
pub fn load_project(json: &str) -> Result<ProjectFile, String> {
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
    // Manual tabs anchored by shape index (before stable shape ids) cannot be read and are dropped above. An operation left with an
    // empty manual list would cut its part free although it asks for tabs, and the note saying so would be gone after one save, so it
    // gets evenly spaced tabs instead (`machines::old_tab_note` tells the person to check them).
    for (i, _) in machines::old_tab_ops(json) {
        if let Some(o) = f
            .data
            .ops
            .get_mut(i)
            .filter(|o| o.p.tab_pts.as_ref().is_some_and(Vec::is_empty))
        {
            o.p.tab_pts = None;
        }
    }
    Ok(f)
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

pub fn save_project(p: &ProjectFile) -> Result<String, String> {
    serde_json::to_string(p).map_err(|e| e.to_string())
}

/// The project as it is written to a file named `stem`: its name follows the file name, and its tool list keeps only the tools an
/// operation references, through any of `tool`, `tool2` (inlay/plug flat, V-carve clearing mill, relief roughing) or `rest`
/// (pocket rest tool, relief detail tool). Dropping a referenced tool would change the program the file makes on another computer.
pub fn project_for_save(p: &ProjectFile, stem: &str) -> ProjectFile {
    let mut out = p.clone();
    out.name = stem.to_string();
    let used: std::collections::BTreeSet<&str> =
        p.data.ops.iter().flat_map(|o| o.p.tool_refs()).collect();
    out.data.tools.retain(|t| used.contains(t.id.as_str()));
    out
}

pub mod alignment;

pub mod objects;

pub mod opkind;

pub mod opsettings;

pub mod changes;

pub mod multiop;

pub mod why;

pub mod workflow;
pub mod workspace;

pub mod deps;

pub mod stale;

pub mod op_presets;
pub mod persist;
