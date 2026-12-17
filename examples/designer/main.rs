//! Local designer exercises. See the patio-designer skill for dimensions and review criteria.
mod preview;
mod report;
mod tray;

use patiocnc_core::{
    commands, document::Document, load_project_with_report, opkind::OpKind, persist, persistence,
    sha256, ProjectFile,
};
use serde_json::{json, Value};
use std::{fs, path::Path, process::ExitCode};

type Result<T> = std::result::Result<T, String>;

fn load(path: &str, expected: Option<&str>) -> Result<(ProjectFile, String, Vec<String>)> {
    let source = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let hash = sha256::hex(source.as_bytes());
    if expected.is_some_and(|s| s != hash) {
        return Err("source revision changed, inspect again".into());
    }
    let (file, notes) = load_project_with_report(&source)?;
    if expected.is_some() && !notes.is_empty() {
        return Err("review import warnings in PatioCNC before editing".into());
    }
    Ok((file, hash, notes.iter().map(ToString::to_string).collect()))
}

fn reduce_pass(doc: &mut Document, id: i64, mm: f64) -> Result<()> {
    let d = doc.data();
    let mut found = d.ops.iter().filter(|o| o.id.get() == id);
    let op = found.next().ok_or("no such operation")?;
    if found.next().is_some() || op.p.kind != OpKind::Outside {
        return Err("expected a unique outside profile id".into());
    }
    let mut tools = d.tools.iter().filter(|t| t.id == op.p.tool);
    let tool = tools.next().ok_or("missing tool")?;
    if tools.next().is_some() {
        return Err("ambiguous profile tool".into());
    }
    let previous = op.p.pass_depth.unwrap_or(tool.pd);
    if !(mm >= 0.1 && mm < previous && mm <= tool.pd && mm <= op.p.depth) {
        return Err(
            "use a smaller pass of at least 0.1 mm within the tool and profile depth".into(),
        );
    }
    commands::edit_operation(doc, Some("Reduce profile pass"), op.id, false, |o| {
        o.p.pass_depth = Some(mm);
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn run(args: &[String]) -> Result<Value> {
    let width = |s: &str| {
        s.parse()
            .map_err(|_| "expected a whole width in mm".to_owned())
    };
    let usage = concat!(
        "usage: inspect FILE | preview FILE NEW_DIR | verify FILE VIEW_DIR | ",
        "tray WIDTH NEW_DIR | resize FILE SHA256 WIDTH NEW_DIR | pass FILE SHA256 OP_ID MM NEW_DIR"
    );
    let (doc, dest) = match args {
        [cmd, path] if cmd == "inspect" => {
            let (file, hash, notes) = load(path, None)?;
            return report::inspect(&file.data, &hash, &notes, None);
        }
        [cmd, path, dir] if cmd == "verify" => {
            let (file, hash, _) = load(path, None)?;
            return preview::verify(Path::new(dir), &hash, &file.data);
        }
        [cmd, path, out] if cmd == "preview" => {
            let (file, hash, notes) = load(path, None)?;
            let dir = Path::new(out);
            let report = report::inspect(&file.data, &hash, &notes, Some(dir))?;
            let bytes = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
            persist::write_atomic(&dir.join("report.json"), &bytes).map_err(|e| e.to_string())?;
            return Ok(report);
        }
        [cmd, w, out] if cmd == "tray" => (tray::create(width(w)?)?, out),
        [cmd, path, hash, w, out] if cmd == "resize" => {
            let mut doc = Document::new(load(path, Some(hash))?.0, String::new());
            tray::resize(&mut doc, width(w)?)?;
            (doc, out)
        }
        [cmd, path, hash, id, pass, out] if cmd == "pass" => {
            let mut doc = Document::new(load(path, Some(hash))?.0, String::new());
            reduce_pass(
                &mut doc,
                id.parse().map_err(|_| "expected an operation id")?,
                pass.parse().map_err(|_| "expected mm per pass")?,
            )?;
            (doc, out)
        }
        _ => return Err(usage.into()),
    };
    let wire = persistence::to_wire(doc.file(), "design")?;
    let (file, notes) = load_project_with_report(&wire)?;
    if !notes.is_empty() || file.data.loops != doc.data().loops || file.data.ops != doc.data().ops {
        return Err("round trip changed operations or contours".into());
    }
    let path = Path::new(dest).join("design.patio");
    fs::create_dir(dest).map_err(|e| format!("need a new output directory: {e}"))?;
    persist::write_atomic(&path, wire.as_bytes()).map_err(|e| e.to_string())?;
    Ok(json!({"project":path,"sha256":sha256::hex(wire.as_bytes())}))
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{}", json!({"error":message}));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
