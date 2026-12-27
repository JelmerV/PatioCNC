//! The mark of a group made with *Group* (`PartDef::whole`, G19): it stays with the group, and changes nothing but what a click takes.
use super::*;
use patiocnc_core::pick::{self, Hit};
use patiocnc_core::toolpath::cache;
use patiocnc_core::{commands, parts};

fn part(d: &ProjectData, placed: ObjectId) -> &PartDef {
    let inner = d.parts.iter().flat_map(|p| &p.children);
    let i = d.instances.iter().chain(inner).find(|i| i.id == placed);
    let part = i.expect("a placement").part;
    d.parts.iter().find(|p| p.id == part).unwrap()
}

fn marks(d: &ProjectData) -> Vec<bool> {
    d.parts.iter().map(|p| p.whole).collect()
}

fn reopened(doc: &Document) -> ProjectData {
    let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
    load_project(&text).unwrap().data
}

#[test]
fn the_mark_stays_with_the_group() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    assert!(part(doc.data(), a).whole);
    let made = commands::parts::make_part(&mut doc, &ids(&[3, 4])).unwrap();
    let bracket = made.value.unwrap();
    assert!(!part(doc.data(), bracket).whole, "a Part is no group");
    doc.undo(Scope::All).unwrap();
    doc.undo(Scope::All).unwrap();
    assert!(marks(doc.data()).is_empty());
    doc.redo(Scope::All).unwrap();
    doc.redo(Scope::All).unwrap();
    assert_eq!(marks(doc.data()), [true, false]);

    let outer = one(&done(groups::group(&mut doc, &[a, bracket].into())));
    assert!(part(doc.data(), outer).whole);
    let far = [0.0, 300.0];
    let own = one(&done(groups::duplicate_independent(
        &mut doc,
        &[outer].into(),
        far,
    )));
    let far = [300.0, 0.0];
    let linked = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        far,
    )));
    done(groups::unlink(&mut doc, &[linked].into()));
    done(groups::add_to_group(&mut doc, &ids(&[5]), outer));
    done(groups::add_to_group(&mut doc, &ids(&[6]), bracket));
    done(groups::remove_from_group(&mut doc, &ids(&[2])));
    // of each of the three, itself and the group in it; the bracket stays a Part in all
    for top in [outer, own, linked] {
        let p = part(doc.data(), top);
        assert!(p.whole);
        let inner: Vec<bool> = (p.children.iter())
            .map(|c| part(doc.data(), c.id).whole)
            .collect();
        assert_eq!(inner, [true, false]);
    }
    assert_eq!(marks(&reopened(&doc)), marks(doc.data()));

    // the editor writes the group back
    let mut session = parts::edit_session(doc.data(), own).unwrap();
    let sel: Selection = session.loops.iter().map(|l| l.id).take(1).collect();
    shapes::add_operation(&mut session, &sel, OpKind::Drill);
    session
        .loops
        .push(shapes::new_circle([20.0, 320.0], 4.0, None));
    patiocnc_core::ids::normalize(&mut session);
    let before = marks(doc.data());
    assert!(
        commands::parts::commit_session(&mut doc, own, "x", &session)
            .unwrap()
            .value
    );
    assert_eq!(marks(doc.data()), before);
    // coming apart, the groups in it keep theirs
    done(groups::ungroup(&mut doc, &[outer].into()));
    assert!(part(doc.data(), a).whole && !part(doc.data(), bracket).whole);
}

/// Programs, cache keys and the file are those of the same groups without the mark; a file with a field this version does not know
/// opens as well, as a file with the mark did before it was known.
#[test]
fn the_mark_changes_no_program() {
    for kind in shape_kinds() {
        let mut doc = document(grid(kind));
        let a = one(&done(groups::group(&mut doc, &ids(&[2, 6]))));
        done(groups::group(&mut doc, &[a, ObjectId::from_wire(4)].into()));
        assert_eq!(marks(doc.data()), [true, true]);
        let mut plain = doc.data().clone();
        plain.parts.iter_mut().for_each(|p| p.whole = false);
        assert!(programs(&plain) == programs(doc.data()), "{kind:?}");
        let keys = |d: &ProjectData| {
            let e = patiocnc_core::expand::cutting(d);
            cache::op_keys(&e, d.machine.as_ref().unwrap(), Units::Metric)
        };
        assert!(keys(&plain) == keys(doc.data()), "{kind:?}");

        let file = |d: &ProjectData| {
            let blank = shapes::blank_project();
            let f = ProjectFile {
                data: d.clone(),
                ..blank
            };
            save_project(&f).unwrap()
        };
        let (with, without) = (file(doc.data()), file(&plain));
        assert_eq!(with.matches("\"whole\"").count(), 2);
        assert!(!without.contains("\"whole\""), "written when not set");
        let unknown = load_project(&with.replace("\"whole\"", "\"later\"")).unwrap();
        assert!(
            unknown.v == patiocnc_core::persistence::CURRENT_VERSION
                && unknown.data == load_project(&without).unwrap().data
        );
    }
}

#[test]
fn a_click_takes_a_marked_group_whole() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let made = commands::parts::make_part(&mut doc, &ids(&[3, 4])).unwrap();
    let bracket = made.value.unwrap();
    // what Operations takes at the lower left corner of a shape of the grid
    let click = |doc: &Document, shape: u64| -> (Hit, Option<ObjectId>) {
        let n = shape - 1;
        let at = [30.0 + (n % 3) as f64 * 50.0, 30.0 + (n / 3) as f64 * 50.0];
        let hit = pick::edge(doc.data(), at, 1.0, true, &Selection::new()).unwrap();
        assert_eq!(hit.shape, ObjectId::from_wire(shape));
        (hit, pick::whole_group(doc.data(), &hit))
    };
    assert_eq!(click(&doc, 1).1, Some(a));
    assert_eq!(click(&doc, 3).1, None, "a Part is picked by the shape");
    assert_eq!(click(&doc, 9).1, None);
    // whatever is in the group, the one on the drawing is taken
    let outer = one(&done(groups::group(&mut doc, &[a, bracket].into())));
    assert_eq!(click(&doc, 1).1, Some(outer));
    assert_eq!(click(&doc, 3).1, Some(outer));
    let far = [0.0, 300.0];
    let copy = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        far,
    )));
    let there = pick::edge(doc.data(), [30.0, 330.0], 1.0, true, &Selection::new()).unwrap();
    assert_eq!(pick::whole_group(doc.data(), &there), Some(copy));
    // a group in a Part is part of the Part
    let mut d = doc.data().clone();
    let top = part(&d, outer).id;
    d.parts.iter_mut().find(|p| p.id == top).unwrap().whole = false;
    assert_eq!(click(&document(d), 1).1, None);
}
