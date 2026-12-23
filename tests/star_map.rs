//! The star map generator of the website (`website/gallery/star-map/`, JavaScript) writes project files itself: its published
//! example must load, cut without findings and hold text the program can edit. `tests/star-map.test.mjs` checks that the
//! example is what the generator writes today, and the sky.
use patiocnc_core::text::{relay_group, RelayFont};
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, pieces, shapes, svg, Units};

fn read(name: &str) -> String {
    let path = format!("{}/website/gallery/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn the_example_cuts_without_findings() {
    let (mut f, notes) =
        patiocnc_core::persistence::load_project_with_report(&read("star-map.project.json"))
            .unwrap();
    assert!(notes.is_empty(), "import notes: {notes:?}");
    // it brings no machine of its own (the app would add that to the person's list), so give it one with just enough travel
    assert!(f.data.machine.is_none());
    f.data.machine = Some(patiocnc_core::model::Machine {
        x: 380.0,
        y: 380.0,
        ..Default::default()
    });
    let parts = pieces::generate_parts(&f.data, Units::Metric).unwrap();
    assert_eq!(parts.len(), 2, "the board and the Moon's plug");
    let (main, _) = pieces::split(&f.data);
    for part in &parts {
        let d = part.piece.as_ref().map_or(&main, |p| &p.data);
        let bad: Vec<_> = part
            .out
            .notes
            .iter()
            .filter(|n| n.level != NoteLevel::Info)
            .collect();
        assert!(bad.is_empty(), "{bad:?}");
        let found = checks::run(d, &part.out);
        assert!(found.is_empty(), "{:?}", found.len());
    }
}

#[test]
fn the_lettering_is_where_edit_text_puts_it() {
    let mut f = patiocnc_core::load_project(&read("star-map.project.json")).unwrap();
    let font = RelayFont::Outline {
        data: include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
        index: 0,
        label: "Inter SemiBold",
    };
    let texts: Vec<(i64, String)> = f
        .data
        .groups
        .iter()
        .filter_map(|g| g.text.as_ref().map(|t| (g.id, t.content.clone())))
        .collect();
    assert_eq!(texts.len(), 6);
    for (gid, content) in texts {
        let bounds = |d: &patiocnc_core::ProjectData| {
            shapes::bbox_many(d.loops.iter().filter(|l| l.grp == Some(gid))).unwrap()
        };
        let before = bounds(&f.data);
        relay_group(&mut f.data, gid, font, &content, Some(font))
            .unwrap_or_else(|e| panic!("{content}: {e}"));
        let after = bounds(&f.data);
        for (a, b) in before.iter().zip(after) {
            assert!((a - b).abs() < 0.02, "{content}: {before:?} {after:?}");
        }
    }
}

#[test]
fn the_svg_imports_at_its_real_size() {
    let loops = svg::import(read("star-map.svg").as_bytes()).unwrap().loops;
    let b = shapes::bbox_many(loops.iter()).unwrap();
    assert!((b[2] - b[0] - 360.0).abs() < 0.1, "{b:?}");
}
