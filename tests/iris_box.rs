//! The iris box generator of the website (`website/gallery/iris-box/`, JavaScript) writes project files itself: every sheet of its
//! published example must load and cut without findings. `tests/iris-box.test.mjs` checks the mechanism.
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, pieces, Units};

#[test]
fn every_sheet_cuts_without_findings() {
    let dir = format!(
        "{}/website/gallery/iris-box/example",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut sheets = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        // it names no machine, so this is the default one: every sheet must fit its 300 x 200 mm
        let (f, notes) = patiocnc_core::persistence::load_project_with_report(&text).unwrap();
        assert!(notes.is_empty(), "{name}: import notes: {notes:?}");
        let parts = pieces::generate_parts(&f.data, Units::Metric).unwrap();
        assert_eq!(parts.len(), 1, "{name}");
        let out = &parts[0].out;
        let bad: Vec<_> = out
            .notes
            .iter()
            .filter(|n| n.level != NoteLevel::Info)
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:?}");
        let found = checks::run(&f.data, out);
        assert!(found.is_empty(), "{name}: {} findings", found.len());
        sheets += 1;
    }
    assert_eq!(sheets, 6);
}
