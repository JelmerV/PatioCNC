//! `Document` is the only writer of a project (`docs/architecture/document.md`). This reads
//! `src/document.rs` and fails on any public function that hands out `&mut ProjectData` / `&mut ProjectFile`, or that takes a
//! closure over them other than `edit` and `edit_continuous`.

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
        if takes_closure && !matches!(name_of(&sig), "edit" | "edit_continuous") {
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

#[test]
fn document_has_no_mutable_escape_hatch() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/document.rs"))
        .expect("src/document.rs");
    // only what comes before the tests is the API
    let api = src.split("#[cfg(test)]").next().unwrap_or(&src);
    let bad = offending(api);
    assert!(
        bad.is_empty(),
        "Document must stay the only writer:\n{}",
        bad.join("\n")
    );
    // the two writers are there
    let names: Vec<String> = pub_fns(api)
        .iter()
        .map(|s| name_of(s).to_string())
        .collect();
    for n in [
        "edit",
        "edit_continuous",
        "end_continuous",
        "undo",
        "redo",
        "sync_tools",
        "sync_machine",
        "take_scratch",
        "restore_scratch",
    ] {
        assert!(names.iter().any(|x| x == n), "Document::{n} is missing");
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
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("data_mut") && found[1].contains("with"));
}
