//! `Document` is the only writer of a project (`docs/architecture/document.md`). This reads
//! the Rust modules in `src/document/` and fails on any public function that hands out `&mut ProjectData` / `&mut ProjectFile`, or that takes a
//! closure over them: since Ext 2c the only writers are the typed batches `apply`, `apply_selecting` and `apply_continuous`.

fn pub_fns(src: &str) -> Vec<String> {
    // one signature per item: from `pub fn` up to the opening brace of its body (signatures may span lines)
    let mut out = vec![];
    let mut rest = src;
    while let Some(i) = rest.find("pub fn ") {
        let tail = &rest[i..];
        let end = tail.find('{').unwrap_or(tail.len());
        out.push(tail[..end].split_whitespace().collect::<Vec<_>>().join(" "));
        rest = &tail[end.min(tail.len())..];
        if end == tail.len() {
            break;
        }
    }
    out
}

fn name_of(sig: &str) -> &str {
    let s = sig.trim_start_matches("pub fn ");
    let end = s.find(['<', '(']).unwrap_or(s.len());
    &s[..end]
}

fn offending(src: &str) -> Vec<String> {
    let mut bad = vec![];
    for sig in pub_fns(src) {
        let ret = sig.split("->").nth(1).unwrap_or("");
        if ret.contains("&mut ProjectData")
            || ret.contains("&mut ProjectFile")
            || ret.contains("&'_ mut Project")
        {
            bad.push(format!("returns a mutable project: {sig}"));
        }
        let takes_closure = sig.contains("FnOnce(&mut ProjectData")
            || sig.contains("FnMut(&mut ProjectData")
            || sig.contains("Fn(&mut ProjectData")
            || sig.contains("FnOnce(&mut ProjectFile")
            || sig.contains("FnMut(&mut ProjectFile")
            || sig.contains("Fn(&mut ProjectFile");
        if takes_closure {
            bad.push(format!("takes a mutation closure: {sig}"));
        }
        // a plain `&mut ProjectData` parameter of a pub fn would be a way in as well (free functions taking it are fine:
        // they cannot reach the private `file`); a method's `&mut self` is what the narrow methods use
        if sig.contains("&mut self") && (sig.contains("&mut ProjectFile") && !sig.contains("-> ")) {
            bad.push(format!("takes a mutable project file: {sig}"));
        }
    }
    bad
}

fn check_modules(dir: &std::path::Path) {
    for entry in dir.read_dir().unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_modules(&path);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let src = std::fs::read_to_string(&path).unwrap();
            let bad = offending(&src);
            assert!(
                bad.is_empty(),
                "Document must stay the only writer ({}):\n{}",
                path.display(),
                bad.join("\n")
            );
        }
    }
}

#[test]
fn document_has_no_mutable_escape_hatch() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/document"));
    let root = dir.join("mod.rs");
    check_modules(dir);
    let src = std::fs::read_to_string(root).unwrap();
    let api = src.as_str();
    // the typed writers are there, and the closure writers of the delta adapter are gone
    let names: Vec<String> = pub_fns(api)
        .iter()
        .map(|s| name_of(s).to_string())
        .collect();
    for n in [
        "apply",
        "apply_selecting",
        "apply_continuous",
        "end_continuous",
        "cancel_continuous",
        "undo",
        "redo",
        "sync_tools",
        "sync_machine",
        "take_scratch",
        "restore_scratch",
    ] {
        assert!(names.iter().any(|x| x == n), "Document::{n} is missing");
    }
    for n in ["edit", "edit_continuous"] {
        assert!(!names.iter().any(|x| x == n), "Document::{n} is back");
    }
    assert!(
        api.contains("    file: ProjectFile,"),
        "the project field stays private"
    );
}

#[test]
fn the_lint_catches_an_accessor_and_a_closure() {
    let bad = "impl Document {\n pub fn data_mut(&mut self) -> &mut ProjectData { &mut self.file.data }\n pub fn with<R>(&mut self, f: impl FnOnce(&mut ProjectData) -> R) -> R { f(&mut self.file.data) }\n pub fn edit<R>(&mut self, label: Option<&str>, f: impl FnOnce(&mut ProjectData) -> R) -> (R, Changed) { todo!() }\n}";
    let found = offending(bad);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].contains("data_mut") && found[1].contains("with") && found[2].contains("edit")
    );
}
