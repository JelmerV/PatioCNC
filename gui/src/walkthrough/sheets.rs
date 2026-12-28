//! A cabinet over three sheets, from an empty project to its files, by the actions the menus and buttons run.
use super::*;
use crate::app::{actions::ActionId as A, Step};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::{shapes, sheets};

/// Selects the shapes named `name`.
fn select(a: &mut App, name: &str) {
    let named = a.doc.data().loops.iter().filter(|l| l.name == name);
    let ids: Selection = named.map(|l| l.id).collect();
    assert!(!ids.is_empty(), "{name}");
    a.doc.set_selection(ids);
}

/// The names of the parts on each sheet.
fn on_sheets(a: &App) -> Vec<Vec<String>> {
    let d = a.doc.data();
    let places = sheets::Places::new(d);
    let mut on = vec![vec![]; sheets::all(d).len()];
    for l in &d.loops {
        let k = places.of(shapes::bbox(l).unwrap()).expect("on a sheet");
        on[k].push(l.name.clone());
    }
    on.iter_mut().for_each(|names| names.sort());
    on
}

#[test]
fn a_cabinet_on_three_sheets_from_an_empty_project_to_its_files() {
    let tmp = std::env::temp_dir().join(format!(
        "patiocnc-walkthrough-sheets-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.run_action(&ctx, A::New);
    frames(&mut a, &ctx, 2);
    assert!(a.doc.data().loops.is_empty() && a.doc.data().ops.is_empty());

    // 1. a board of 800 x 600 x 18 mm, and on it two sides, a top, a bottom and a back, all drawn on the one sheet
    let mut board = a.doc.data().stock.clone();
    (board.w, board.h, board.t) = (800.0, 600.0, 18.0);
    let r = patiocnc_core::commands::sheets::set_stock(&mut a.doc, ObjectId::NONE, board);
    a.command(r);
    a.edit(None, |d| {
        for (name, w, h) in [
            ("Side", 380.0, 560.0),
            ("Side", 380.0, 560.0),
            ("Top", 360.0, 380.0),
            ("Bottom", 360.0, 380.0),
            ("Back", 560.0, 380.0),
        ] {
            let mut l = shapes::new_rect([10.0, 10.0], [10.0 + w, 10.0 + h], 0.0, None);
            l.name = name.into();
            d.loops.push(l);
        }
    });
    let all: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
    a.doc.set_selection(all);
    a.ui.step = Step::Operations;
    a.run_action(&ctx, A::AddProfile);
    assert_eq!(a.doc.data().ops.len(), 1);
    a.edit(None, |d| d.ops[0].p.depth = 18.0);
    a.ui.step = Step::Design;
    frames(&mut a, &ctx, 2);

    // 2. two more sheets of the same board, the last with a name
    a.run_action(&ctx, A::AddSheet);
    a.run_action(&ctx, A::AddSheet);
    let third = a.active_sheet();
    let r = patiocnc_core::commands::sheets::rename(&mut a.doc, third, "Back");
    a.command(r);
    frames(&mut a, &ctx, 2);

    // 3. the parts go where they are cut from, and the ones of a sheet are laid beside each other
    a.set_active_sheet(ObjectId::NONE);
    for name in ["Top", "Bottom", "Back"] {
        select(&mut a, name);
        a.run_action(&ctx, A::MoveToNextSheet);
        frames(&mut a, &ctx, 1);
    }
    a.run_action(&ctx, A::MoveToNextSheet);
    frames(&mut a, &ctx, 1);
    assert_eq!(a.active_sheet(), third, "it follows what is moved");
    a.edit(None, |d| {
        for (k, dx) in [(1, 390.0), (3, 390.0)] {
            shapes::translate(&mut d.loops[k], dx, 0.0);
        }
    });
    assert_eq!(
        on_sheets(&a),
        [vec!["Side", "Side"], vec!["Bottom", "Top"], vec!["Back"]]
    );

    // 4. saved and opened again it is the same
    a.finish_dialog(DlgKind::SaveAs, tmp.join("cabinet"));
    let mut b = App::new(None);
    b.open(tmp.join("cabinet.patio").to_str().unwrap());
    let (saved, there) = (a.doc.data(), b.doc.data());
    assert!(saved.loops == there.loops && saved.sheets == there.sheets);
    assert!(saved.stock == there.stock && saved.ops == there.ops);

    // 5. each sheet has its own program, in Operations and Preview the one of the active sheet shows
    for step in [Step::Operations, Step::Export] {
        a.ui.step = step;
        a.start_generation();
        a.finish_generation();
        assert_eq!(a.tp.state.parts(), 3, "{:?}", a.tp.state.gen_error);
        for id in [ObjectId::NONE, third] {
            a.set_active_sheet(id);
            frames(&mut a, &ctx, 2);
        }
    }

    // 6. Export: a file for each sheet, with its number and name, that says what board it is for
    a.ui.export_split = patiocnc_core::split::Split::One;
    a.export_to(tmp.join("cabinet.nc"));
    while a.poll_export() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut files: Vec<_> = std::fs::read_dir(&tmp)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".nc"))
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "cabinet-sheet-1.nc",
            "cabinet-sheet-2.nc",
            "cabinet-sheet-3-back.nc"
        ]
    );
    let text = |n: &str| std::fs::read_to_string(tmp.join(n)).unwrap();
    for (k, f) in files.iter().enumerate() {
        let said = format!("sheet {}", k + 1);
        let head: String = text(f).lines().take(12).collect::<Vec<_>>().join("\n");
        assert!(head.to_lowercase().contains(&said), "{f}: {head}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
