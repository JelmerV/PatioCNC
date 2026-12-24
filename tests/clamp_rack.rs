//! The clamp rack generator of the website (`website/gallery/clamp-rack/`, JavaScript) writes project files itself: every sheet of
//! its published example must load and cut without findings. `tests/clamp-rack.test.mjs` checks the construction.
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, pieces, Units};

#[test]
fn every_sheet_cuts_without_findings() {
    let dir = format!(
        "{}/website/gallery/clamp-rack/example",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut sheets = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let (mut f, notes) = patiocnc_core::persistence::load_project_with_report(&text).unwrap();
        assert!(notes.is_empty(), "{name}: import notes: {notes:?}");
        // it brings no machine of its own (the app would add that to the person's list), so give it one that takes a whole sheet
        assert!(f.data.machine.is_none(), "{name}");
        f.data.machine = Some(patiocnc_core::model::Machine {
            x: 2400.0,
            y: 1200.0,
            ..Default::default()
        });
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
    assert_eq!(sheets, 3);
}
