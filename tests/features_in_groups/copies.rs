//! Commands that copy shapes, and a linked inlay (G16): its plug is made for one pocket. A copy with a second plug, or with a pocket
//! the plug cannot be made for, is refused with the reason, and copies of the pocket alone take the plug along.
use super::*;
use patiocnc_core::arrays;
use patiocnc_core::commands::arrays::{copy_grid, copy_steps, create_for, Step};

const FOLLOWS: &str = "Copy only the outlines of the pocket";
const GROUPED: &str = "the group cannot be there twice";
const LOST: &str = "it would not fit on its sheet";

fn grid_of(cols: u32) -> GridArray {
    GridArray {
        id: 0,
        cols,
        rows: 1,
        sx: 230.0,
        sy: 5.0,
        centres: false,
        row_shift: 0.0,
        col_shift: 0.0,
        mir_col_x: false,
        mir_col_y: false,
        mir_row_x: false,
        mir_row_y: false,
        rev_x: false,
        rev_y: false,
    }
}

type Copy = fn(&mut Document, &Selection);

/// The commands that put copies next to the original, and Duplicate as it was before the group commands.
const BESIDE: [(&str, Copy); 5] = [
    ("Array and copy did nothing", |doc, sel| {
        copy_grid(doc, sel, &grid_of(2)).unwrap();
    }),
    ("Array and copy did nothing", |doc, sel| {
        create_for(doc, sel, grid_of(2), true).unwrap();
    }),
    ("Mirror-copy left to right did nothing", |doc, sel| {
        modify::mirror_copy(doc, sel, true, 230.0).unwrap();
    }),
    ("Mirror-copy top to bottom did nothing", |doc, sel| {
        modify::mirror_copy(doc, sel, false, 230.0).unwrap();
    }),
    ("Duplicate did nothing", |doc, sel| {
        modify::duplicate(doc, sel).unwrap();
    }),
];

fn steps(doc: &mut Document, sel: &Selection, all: &[Step]) {
    copy_steps(doc, sel, all, [400.0, 400.0], [100.0, 60.0]).unwrap();
}

/// The inlay of `super::inlay` with room for copies: a large stock, and with `blank` a blank of `size` for the plug.
fn roomy(blank: Option<f64>, by_layer: bool) -> ProjectData {
    let mut d = inlay(blank.is_some(), by_layer);
    (d.stock.w, d.stock.h) = (3000.0, 3000.0);
    let kept = ids(&[1, 5]);
    d.loops
        .retain(|l| kept.contains(&l.id) || l.grp.is_some() || l.id == id(2));
    if let Some(size) = blank {
        // clear of the larger stock
        d.sheets[0].x = d.stock.w + 50.0;
        (d.sheets[0].stock.w, d.sheets[0].stock.h) = (size, size);
        for g in &mut d.groups {
            if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
                *center_mm = [size / 2.0; 2];
            }
        }
    }
    let mut f = shapes::blank_project();
    f.data = d;
    let d = Document::new(f, String::new()).data().clone();
    assert_eq!(check_cutting(&d), Ok(()));
    d
}

fn plug(d: &ProjectData) -> Selection {
    let set = d.groups.iter().find(|g| g.linked.is_some()).unwrap().id;
    (d.loops.iter().filter(|l| l.grp == Some(set)))
        .map(|l| l.id)
        .collect()
}

/// How many outlines the pocket and the plug operation cut.
fn cut(d: &ProjectData) -> [usize; 2] {
    let d = patiocnc_core::expand::for_cutting(d).data;
    [1, 2].map(|k| d.loops.iter().filter(|l| d.op_cuts(&d.ops[k], l)).count())
}

fn refuses(d: &ProjectData, sel: &Selection, name: &str, reason: &str, copy: Copy) {
    let mut doc = doc(d);
    copy(&mut doc, sel);
    assert!(doc.data() == d, "{name}: something was copied");
    let said = doc.take_follow_note().unwrap_or_default();
    assert!(
        said.starts_with(name) && said.contains(reason),
        "{name}: {said}"
    );
    assert!(
        !doc.can_undo(Scope::All),
        "{name}: a step that does nothing"
    );
}

/// All the ways to have an inlay: the plug beside its pocket or on a blank with room for more, its operations direct or by layer.
fn all_inlays() -> impl Iterator<Item = ProjectData> {
    [None, Some(2500.0)]
        .into_iter()
        .flat_map(|blank| [false, true].map(|by_layer| roomy(blank, by_layer)))
}

#[test]
fn a_plug_is_not_copied_beside_its_original() {
    for d in all_inlays() {
        let plug = plug(&d);
        let whole: Selection = plug.iter().copied().chain(ids(&[1, 5])).collect();
        let more: Selection = whole.iter().copied().chain([id(2)]).collect();
        let part: Selection = plug.iter().copied().take(1).chain([id(2)]).collect();
        for sel in [&whole, &plug, &more, &part] {
            assert!(why::groups::duplicate_independent(&d, sel).is_some());
            let said = why::array(&d, sel, why::Copies::Grid).unwrap();
            assert!(said.contains(FOLLOWS));
            assert_eq!(why::mirror_copy(&d, sel), Some(said));
            for (name, copy) in BESIDE {
                refuses(&d, sel, name, FOLLOWS, copy);
            }
        }
        // a group with the inlay in it, alone and with a loose shape
        let mut doc = doc(&d);
        let g = group(&mut doc, &whole);
        let d = doc.data().clone();
        for sel in [[g].into(), Selection::from([g, id(2)])] {
            assert!(why::mirror_copy(&d, &sel).unwrap().contains(GROUPED));
            for (name, copy) in &BESIDE[1..] {
                refuses(&d, &sel, name, GROUPED, *copy);
            }
        }
        // and in the group while it is open
        let opened = parts::edit_session(&d, g).unwrap();
        let sel: Selection = (opened.loops.iter().filter(|l| l.grp.is_some()))
            .map(|l| l.id)
            .collect();
        assert!(why::mirror_copy(&opened, &sel).unwrap().contains(FOLLOWS));
    }
}

#[test]
fn copies_of_a_pocket_take_the_plug_along() {
    for d in all_inlays() {
        let pocket = ids(&[1, 5]);
        for (name, copy) in BESIDE {
            let mut doc = doc(&d);
            copy(&mut doc, &pocket);
            assert_eq!(doc.take_follow_note(), None, "{name}");
            // Duplicate leaves its copies in the same place, where two pockets are one
            if !name.starts_with("Duplicate") {
                assert_eq!(cut(doc.data()), [4, 4], "{name}");
            }
        }
    }
}

#[test]
fn copies_round_a_circle_or_along_a_path_have_a_plug_each() {
    for d in all_inlays() {
        let plug = plug(&d);
        let pocket = ids(&[1, 5]);
        let whole: Selection = plug.iter().copied().chain(pocket.clone()).collect();
        for all in [
            vec![Step::Shift(0.0, 250.0)],
            vec![Step::Shift(0.0, 250.0), Step::Shift(0.0, 500.0)],
            vec![Step::Turn(90.0), Step::Turn(180.0)],
            vec![Step::Place(0.0, 400.0, 30.0)],
        ] {
            for sel in [&whole, &pocket] {
                assert_eq!(why::array(&d, sel, why::Copies::Steps), None);
                let mut doc = doc(&d);
                steps(&mut doc, sel, &all);
                assert_eq!(doc.take_follow_note(), None, "{all:?}");
                assert_eq!(cut(doc.data()), [2 * (1 + all.len()); 2], "{all:?}");
                assert_eq!(check_cutting(doc.data()), Ok(()), "{all:?}");
            }
        }
        refuses(
            &d,
            &plug,
            "Array and copy did nothing",
            FOLLOWS,
            |doc, sel| steps(doc, sel, &[Step::Shift(0.0, 250.0)]),
        );
    }
}

#[test]
fn a_pocket_is_not_copied_when_its_plug_could_not_be_made() {
    for by_layer in [false, true] {
        // the blank holds the plug of the original and no more
        let small = roomy(Some(100.0), by_layer);
        let pocket = ids(&[1, 5]);
        let whole: Selection = plug(&small).into_iter().chain(pocket.clone()).collect();
        for (name, copy) in &BESIDE[..4] {
            refuses(&small, &pocket, name, LOST, *copy);
        }
        for sel in [&pocket, &whole] {
            refuses(
                &small,
                sel,
                "Array and copy did nothing",
                LOST,
                |doc, sel| steps(doc, sel, &[Step::Shift(0.0, 250.0)]),
            );
        }
        // what the pocket does not cut is copied as always
        let mut doc = doc(&small);
        copy_grid(&mut doc, &ids(&[2]), &grid_of(3)).unwrap();
        assert_eq!(doc.data().loops.len(), small.loops.len() + 2);
    }
}

#[test]
fn an_update_or_an_array_of_other_shapes_is_not_refused() {
    let d = roomy(None, false);
    let mut doc = doc(&d);
    create_for(&mut doc, &ids(&[2]), grid_of(2), false).unwrap();
    let id = doc.data().arrays[0].id;
    patiocnc_core::commands::arrays::update(&mut doc, id, grid_of(3), true).unwrap();
    assert_eq!(doc.data().loops.len(), d.loops.len() + 2);
    assert_eq!(arrays::originals(doc.data(), id), []);
    assert_eq!(cut(doc.data()), [2, 2]);
}
