//! Every compatibility rule is written down once: each `compat(L-XX-NN)` marker in `src/` and `gui/src/` names a row of the tables in
//! `docs/legacy.md`, and each row's id is marked somewhere in the code ([compatibility policy](../docs/legacy.md), slice 8.7 of the
//! [persistence plan](../docs/plans/persistence.md)). A marker is `compat(` then an id of capitals, digits and dashes (`L-PROJ-01`)
//! then `)`; the lowercase placeholder `compat(L-xx)` in prose is no marker.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The marker ids in `text`, in order.
fn markers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("compat(L-") {
        let tail = &rest[i + "compat(".len()..];
        let id: String = tail
            .chars()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
            .collect();
        if tail[id.len()..].starts_with(')') && is_id(&id) {
            out.push(id);
        }
        rest = &rest[i + 1..];
    }
    out
}

/// Every `compat(L-` in `text` that is neither a marker nor the prose placeholder `compat(L-xx)`, up to its `)` or the end of the
/// line: a mistyped marker (`L-PROJ-O1`, two ids in one, a lowercase family) would otherwise be read as no marker at all, and the
/// rule it tags would need no row.
fn mistyped(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("compat(L-") {
        let here = &rest[i..];
        let end = here.find([')', '\n']).map_or(here.len(), |e| e + 1);
        let whole = here[..end].trim_end();
        if whole != "compat(L-xx)" && markers(whole).is_empty() {
            out.push(whole.to_string());
        }
        rest = &rest[i + 1..];
    }
    out
}

/// `L-`, a family of capitals, `-`, a number: `L-PUTIA-01`, `L-PROJ-04`.
fn is_id(s: &str) -> bool {
    let mut parts = s.split('-');
    parts.next() == Some("L")
        && parts
            .next()
            .is_some_and(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_uppercase()))
        && parts
            .next()
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        && parts.next().is_none()
}

/// The ids of the rows of `docs/legacy.md`'s tables: a table line whose first cell is an id.
fn rows(doc: &str) -> Vec<String> {
    doc.lines()
        .filter_map(|l| l.strip_prefix('|'))
        .filter_map(|l| l.split('|').next())
        .map(str::trim)
        .filter(|c| is_id(c))
        .map(str::to_string)
        .collect()
}

#[test]
fn every_compat_marker_has_a_row_in_legacy_md_and_every_row_a_marker() {
    let doc = std::fs::read_to_string(root().join("docs/legacy.md")).unwrap();
    let rows = rows(&doc);
    let unique: BTreeSet<&String> = rows.iter().collect();
    assert_eq!(unique.len(), rows.len(), "an id has two rows: {rows:?}");
    assert!(rows.len() >= 11, "the tables were not found: {rows:?}");

    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut typos = Vec::new();
    let mut files = Vec::new();
    rust_files(&root().join("src"), &mut files);
    rust_files(&root().join("gui/src"), &mut files);
    // the workspace's other crates (patio-verify): a compat rule there must be marked like one in core
    rust_files(&root().join("crates"), &mut files);
    assert!(
        files
            .iter()
            .any(|f| f.starts_with(root().join("crates/patio-verify/src"))),
        "patio-verify is scanned"
    );
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let rel = f.strip_prefix(root()).unwrap().display().to_string();
        for id in markers(&text) {
            found.entry(id).or_default().push(rel.clone());
        }
        typos.extend(mistyped(&text).into_iter().map(|m| format!("{m} in {rel}")));
    }
    assert!(
        typos.is_empty(),
        "not a marker (write compat(L-FAMILY-NN), one id each): {typos:?}"
    );
    let unknown: Vec<String> = found
        .iter()
        .filter(|(id, _)| !unique.contains(id))
        .map(|(id, at)| format!("{id} in {at:?}"))
        .collect();
    assert!(
        unknown.is_empty(),
        "markers without a row in docs/legacy.md: {unknown:?}"
    );
    let unmarked: Vec<&String> = rows.iter().filter(|id| !found.contains_key(*id)).collect();
    assert!(
        unmarked.is_empty(),
        "rows of docs/legacy.md no code marks with compat(<id>): {unmarked:?}"
    );
}

#[test]
fn the_marker_reader_reads_only_marker_shaped_ids() {
    assert_eq!(
        markers("// compat(L-PROJ-01): a; compat(L-xx) and compat(L-PUTIA-07) b compat(L-P-1x) compat(L-A-1"),
        ["L-PROJ-01", "L-PUTIA-07"]
    );
    // a marker that is nearly one is reported, not skipped; the placeholder and real markers are not
    assert_eq!(
        mistyped(
            "compat(L-PROJ-01) compat(L-xx) compat(L-PROJ-O1) compat(L-Proj-05)\ncompat(L-PROJ-05, L-PROJ-06) compat(L-PROJ-05 ) compat(L-A-1"
        ),
        [
            "compat(L-PROJ-O1)",
            "compat(L-Proj-05)",
            "compat(L-PROJ-05, L-PROJ-06)",
            "compat(L-PROJ-05 )",
            "compat(L-A-1"
        ]
    );
    assert_eq!(
        rows("| id | a |\n|---|---|\n| L-PUTIA-01 | x |\n| — | y |\n| L-PROJ-04 | z |"),
        ["L-PUTIA-01", "L-PROJ-04"]
    );
}
