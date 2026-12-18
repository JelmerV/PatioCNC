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
pub mod curve;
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
pub mod imports;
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

/// Loads a project file: [`persistence::load_project_with_report`] without its notes (see there for what loading does and refuses).
pub fn load_project(json: &str) -> Result<ProjectFile, String> {
    persistence::load_project_with_report(json).map(|(f, _)| f)
}

/// The text of `p` as it is. Its format version follows its content (CV2a): a project holding native curve geometry is always
/// written as [`model::native::NATIVE_VERSION`] (3), so no writer can stamp a version that an older PatioCNC would open and
/// misread, and a project stamped 3 without any is written as [`model::native::PLAIN_VERSION`] (2). Any other version is
/// written as it is (an old file's recovery snapshot keeps its own).
pub fn save_project(p: &ProjectFile) -> Result<String, String> {
    use model::native::{has_native, NATIVE_VERSION, PLAIN_VERSION};
    let native = has_native(&p.data);
    let v = match (native, p.v) {
        (true, v) if v < NATIVE_VERSION => NATIVE_VERSION,
        (false, v) if v >= NATIVE_VERSION => PLAIN_VERSION,
        (_, v) => v,
    };
    if v == p.v {
        return serde_json::to_string(p).map_err(|e| e.to_string());
    }
    let mut q = p.clone();
    q.v = v;
    serde_json::to_string(&q).map_err(|e| e.to_string())
}

pub mod alignment;

pub mod objects;

pub mod opkind;

pub mod opsettings;

pub mod opstate;

pub mod changes;

pub mod multiop;

pub mod why;

pub mod workflow;
pub mod workspace;

pub mod deps;

pub mod stale;

pub mod op_presets;
pub mod persist;
pub mod persistence;

pub use persistence::{load_project_with_report, project_for_save};
