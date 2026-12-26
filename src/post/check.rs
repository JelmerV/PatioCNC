//! `patio-gcode --check-post`: lints a post package and renders the fixed test program with it (`post::test_program`), for the
//! machine manager's "Test post" and for a post library's CI.
use super::machine::{MachinePost, MANIFEST, SCRIPT};
use super::{builtin, test_program, Dialect, Package, Post, PostCtx};
use crate::model::{Machine, Units};
use std::path::Path;
use std::sync::Arc;

/// What a check found: the package loads and writes the test program.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckReport {
    /// What was checked, the capabilities and the properties with their values, one per line.
    pub summary: Vec<String>,
    /// Notes the post raised for the test program (and about the folder).
    pub notes: Vec<String>,
    /// The test program as the post writes it.
    pub program: Vec<String>,
}

/// Checks a post: `target` is `builtin:<name>`, a machine folder (its `machine.json` and its own post, or the built-in it names, with
/// the machine's property values: [`check_machine`]), a folder holding `post.toml`, or the path of a manifest.
/// A package manifest uses its sibling `post.rhai` when present. Renders the test program in
/// `units`. The error is what does not load or render, with the file, the line and the fix.
pub fn check_post(target: &str, units: Units) -> Result<CheckReport, String> {
    let post: MachinePost = if let Some(key) = target.strip_prefix("builtin:") {
        let d = Dialect::from_key(key).ok_or_else(|| {
            format!(
                "no built-in post `{key}`: the built-ins are {}",
                Dialect::ALL.map(|d| d.key()).join(", ")
            )
        })?;
        MachinePost::Builtin(builtin(d))
    } else {
        let p = Path::new(target);
        if p.is_dir() && p.join(crate::machines::MACHINE_JSON).is_file() {
            let (m, notes) = crate::machines::read_folder(p, target)?;
            let mut r = check_machine(&m, target, units)?;
            r.notes.splice(0..0, notes);
            return Ok(r);
        } else {
            let manifest = if p.is_dir() {
                p.join(MANIFEST)
            } else {
                p.to_path_buf()
            };
            let src = std::fs::read_to_string(&manifest)
                .map_err(|e| format!("Cannot read {}: {e}", manifest.display()))?;
            let script_path = manifest.with_file_name(SCRIPT);
            let script_label = script_path.to_string_lossy();
            let script = if manifest.file_name().is_some_and(|name| name == MANIFEST) {
                match std::fs::read_to_string(&script_path) {
                    Ok(src) => Some(src),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(format!("Cannot read {script_label}: {e}")),
                }
            } else {
                None
            };
            let post = Package::load_with_script(
                &manifest.to_string_lossy(),
                &src,
                script.as_deref().map(|src| (script_label.as_ref(), src)),
            );
            MachinePost::Local(Arc::new(post.map_err(|e| e.to_string())?))
        }
    };
    report(&post, &Machine::default(), units, vec![])
}

/// Checks a machine's post (its built-in, or its own package as the machine carries it) with the machine's property values: what
/// `patio-gcode --check-post <folder>` prints for the machine's folder (`label`) and the machine manager's "Test post" shows, from this one
/// function.
pub fn check_machine(m: &Machine, label: &str, units: Units) -> Result<CheckReport, String> {
    let post = super::for_machine(m)?;
    report(
        &post,
        m,
        units,
        vec![format!(
            "machine \"{}\" ({label}): post {}",
            m.name,
            m.post.as_deref().unwrap_or_default()
        )],
    )
}

/// The manifest of a machine's post, as a file label and its text: the built-in's embedded `post.toml`, or the machine's own. `None`
/// when the machine uses its own post and carries none.
pub fn post_source(m: &Machine) -> Option<(String, String)> {
    match super::machine::choice(m.post.as_deref()) {
        super::machine::PostChoice::Builtin(d) => Some((
            format!("{}/{MANIFEST}", d.post_ref()),
            d.source().to_string(),
        )),
        super::machine::PostChoice::UnknownBuiltin(_) | super::machine::PostChoice::Invalid(_) => {
            None
        }
        super::machine::PostChoice::Local => m.post_package.as_ref().and_then(|p| {
            p.files
                .get(MANIFEST)
                .map(|t| (super::machine::manifest_label(&p.folder), t.clone()))
        }),
    }
}

/// The capabilities, the properties (with the machine's values) and the test program as the post writes it.
fn report(
    post: &MachinePost,
    machine: &Machine,
    units: Units,
    mut summary: Vec<String>,
) -> Result<CheckReport, String> {
    let c = post.caps();
    summary.push(format!("{}: arcs {:?} (at most {} degrees), tool change {:?}{}, tool numbers {:?}, spindle {:?}, dwell {:?}, comments {:?}, {} work offsets, .{} files, {:?} line endings",
        post.name(), c.arcs, c.max_arc_sweep, c.tool_change, if c.length_offset { " with G43 H" } else { "" }, c.tool_numbers, c.spindle, c.dwell, c.comments, c.wcs_count, post.extension(), post.line_ending()));
    for p in post.properties() {
        let set = machine
            .post_props
            .get(&p.key)
            .map(|v| format!(", the machine's: {v}"))
            .unwrap_or_default();
        summary.push(format!(
            "property {} = {}{set} ({})",
            p.key, p.default, p.title
        ));
    }
    if units == Units::Imperial && !post.writes_inches() {
        return Err(super::inch_refused(&**post, machine));
    }
    let mut prog = test_program(c);
    prog.meta.units = units;
    let r = post
        .render(
            &prog,
            &PostCtx {
                machine,
                props: &machine.post_props,
                safe_z: 5.0,
            },
        )
        .map_err(|e| e.to_string())?;
    Ok(CheckReport {
        summary,
        notes: r.notes,
        program: r.lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PostPackage;
    use std::collections::BTreeMap;

    #[test]
    fn every_built_in_checks_out() {
        for d in Dialect::ALL {
            let r = check_post(&d.post_ref(), Units::Metric).unwrap();
            assert!(
                r.summary[0].starts_with(builtin(d).name()),
                "{:?}",
                r.summary
            );
            assert!(
                r.summary
                    .iter()
                    .any(|l| l.starts_with("property line_numbers = false")),
                "{:?}",
                r.summary
            );
            assert!(
                r.program.iter().any(|l| l.starts_with("G3 ")),
                "{d:?}: the arc"
            );
            assert!(check_post(&d.post_ref(), Units::Imperial)
                .unwrap()
                .program
                .iter()
                .any(|l| l.starts_with("G20")));
        }
        assert!(check_post("builtin:fanuc", Units::Metric)
            .unwrap_err()
            .contains("grbl, grblhal, fluidnc, mach, marlin"));
    }

    /// The machine manager's "Test post" and `patio-gcode --check-post <folder>` show the same report: both are `check_machine`.
    #[test]
    fn test_post_and_check_post_are_one_function() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/machines/tx35");
        let label = dir.display().to_string();
        let (m, notes) = crate::machines::read_folder(&dir, &label).unwrap();
        assert!(notes.is_empty());
        let gui = check_machine(&m, &label, Units::Metric).unwrap();
        assert_eq!(check_post(&label, Units::Metric).unwrap(), gui);
        assert!(
            gui.summary[0].starts_with("machine \"TX-35 ATC\"")
                && gui.program.contains(&"M06T1".to_string()),
            "{:?}",
            gui
        );
        assert!(
            gui.notes
                .iter()
                .any(|n| n.contains("cannot write timed pauses")),
            "{:?}",
            gui.notes
        );
        // a built-in machine: the built-in with the machine's values
        let mut g = crate::model::Machine::default();
        g.post_props.insert(
            crate::post::LINE_NUMBERS.into(),
            crate::post::PropValue::Bool(true),
        );
        let r = check_machine(&g, "machines/m1", Units::Metric).unwrap();
        assert!(r.program[0].starts_with("N10 ") && r.summary.iter().any(|l| l == "property line_numbers = false, the machine's: true (Line numbers (N10, N20…))"), "{:?}", r.summary);
        // the source shown beside it
        let (file, text) = post_source(&m).unwrap();
        assert!(file.ends_with("tx35/post.toml") && text.contains("name = \"TX-35 ATC\""));
        assert_eq!(post_source(&g).unwrap().0, "builtin:grbl/post.toml");
        assert!(post_source(&crate::model::Machine {
            post: Some("local".into()),
            ..Default::default()
        })
        .is_none());
        // a machine whose post does not load: the error with its file and line
        let mut broken = m.clone();
        broken.post_package = Some(PostPackage::new(
            "machines/tx35",
            BTreeMap::from([(
                MANIFEST.to_string(),
                "[post]\nformat_version = 1\nname = \"X\"\n[caps]\narcs = \"spiral\"\n".to_string(),
            )]),
        ));
        assert!(check_machine(&broken, "machines/tx35", Units::Metric)
            .unwrap_err()
            .contains("machines/tx35/post.toml:5:"));
    }
}
