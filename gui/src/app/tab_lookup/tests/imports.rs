//! A drawing that is read from a slow disk and arrives while the tabs outside an open group are looked up.
use super::*;
use crate::app::file_work::Access;

const SQUARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#;

/// The same with a line whose ends are loose, which the import says something about.
const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><path d="M0 0L10 0L10 10" fill="none" stroke="black"/></svg>"#;

fn import(a: &mut App, dir: &std::path::Path, meanwhile: impl FnOnce(&mut App)) {
    import_svg(a, dir, SQUARE, meanwhile);
}

/// Asks for a drawing, does `meanwhile`, and lets it arrive: it waits for the lookup then.
fn import_svg(a: &mut App, dir: &std::path::Path, text: &str, meanwhile: impl FnOnce(&mut App)) {
    let svg = dir.join("square.svg");
    std::fs::write(&svg, text).unwrap();
    a.ui.file_work.inline = false;
    let (disk, wait) = std::sync::mpsc::channel::<()>();
    a.file_work(&svg, Access::Write, move || {
        let _ = wait.recv();
        Box::new(|_| {})
    });
    a.import_file(svg.to_str().unwrap());
    meanwhile(a);
    drop(disk);
    let waits = |a: &App| {
        let c = a.canvas.tab_lookup.closing.as_ref();
        c.is_some_and(|c| c.then.iter().any(Waits::is_import))
    };
    let since = Instant::now();
    while !waits(a) {
        assert!(since.elapsed() < Duration::from_secs(60));
        a.poll_file_work();
        std::thread::sleep(Duration::from_millis(2));
    }
    a.ui.file_work.inline = true;
}

/// Asked for in a group, with the group in it opened since: only that one closes. With a Save that waits as well, everything closes, and
/// the drawing is in its group before that, so also in the file.
#[test]
fn a_drawing_goes_to_the_group_it_was_asked_for_after_the_lookup() {
    let dir = temp("import");
    // no Save, one that was asked for after the drawing arrived, and one from before
    for save in [None, Some(false), Some(true)] {
        let (mut a, outer, inner) = app();
        let path = dir.join(format!("{save:?}.patio"));
        a.doc.set_path(path.display().to_string());
        let loose = a.doc.data().loops.len();
        a.enter_part_edit(outer);
        by_hand(&mut a);
        let own = a.doc.data().loops.len();
        import(&mut a, &dir, |a| {
            a.enter_part_edit(inner);
            if save == Some(true) {
                a.save();
            }
        });
        if save == Some(false) {
            a.save();
        }
        frames(&mut a);
        if save.is_some() {
            assert_eq!(a.open_groups().len(), 0);
            saved(&a);
            assert_eq!(a.doc.data().loops.len(), loose);
            a.enter_part_edit(outer);
        }
        assert_eq!(a.open_groups().len(), 1, "{save:?}");
        assert_eq!(a.doc.data().loops.len(), own + 1, "{save:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The group opened since refuses to close: the drawing goes into it, as without a lookup, and why it stays open is said with
/// what the import has to say.
#[test]
fn a_drawing_is_placed_in_a_group_that_refuses_to_close() {
    use patiocnc_core::commands::curves::add_contour;
    let dir = temp("import-refused");
    // a circle of 100 m radius turned 24 times: more curve points than fit in the project a second time
    let mut coil = patiocnc_core::curve::Contour::new([0.0, 0.0]);
    for _ in 0..24 {
        coil = coil.arc([200_000.0, 0.0], 1.0).arc([0.0, 0.0], 1.0);
    }
    let coil = coil.close().unwrap();
    for svg in [SQUARE, OPEN] {
        let (mut a, outer, _) = app();
        while add_contour(&mut a.doc, coil.clone()).is_ok() {}
        a.after_doc_edit();
        let _ = a.doc.take_refusal();
        import_svg(&mut a, &dir, svg, |a| {
            a.enter_part_edit(outer);
            by_hand(a);
            add_contour(&mut a.doc, coil.clone()).unwrap();
            a.after_doc_edit();
        });
        let own = a.doc.data().loops.len();
        frames(&mut a);
        assert_eq!(a.open_groups().len(), 1);
        assert_eq!(a.doc.data().loops.len(), own + 1);
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("The group was not changed"), "{said}");
        assert!(said.ends_with("choose Done again."), "{said}");
        assert_eq!(said.contains("1 open contour"), svg == OPEN, "{said}");
        assert_eq!(a.banner_level_now(), crate::app::Level::Error);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Another project takes the place of the one it was asked for in: it is not put there, and that is said.
#[test]
fn a_drawing_that_waits_is_not_put_into_the_next_project() {
    let dir = temp("import-new");
    let (mut a, outer, _) = app();
    import(&mut a, &dir, |a| {
        a.enter_part_edit(outer);
        by_hand(a);
    });
    a.perform(Action::New);
    frames(&mut a);
    assert!(a.doc.data().loops.is_empty());
    assert!(a.ui.error.iter().any(|e| e.contains("was not imported")));
    std::fs::remove_dir_all(&dir).unwrap();
}
