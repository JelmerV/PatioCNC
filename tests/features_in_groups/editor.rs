//! Linked features made in the group editor, features held where they are by a tab, and Parts with inlays that are broken up.
use super::{id, ids, programs};
use crate::group_cuts::{grid, shapes_cut};
use patiocnc_core::commands::{parts as commands, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, check_cutting, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::sheets::PlugPlace;
use patiocnc_core::{load_project_with_report, parts, save_project, why};

fn linked_in_parts(d: &ProjectData) -> usize {
    let all = d.parts.iter().flat_map(|p| &p.groups);
    all.filter(|g| g.linked.is_some()).count()
}

/// Shapes 1 and 5 without any symmetry, off the grid.
fn drawing() -> ProjectData {
    let mut d = grid(OpKind::Online);
    for (k, l) in d.loops.iter_mut().enumerate() {
        shapes::translate(l, 0.111 * k as f64, 0.037);
        if [id(1), id(5)].contains(&l.id) {
            let b = shapes::bbox(l).unwrap();
            let at = |x: f64, y: f64| [b[0] + x, b[1] + y];
            let pts = [at(0.0, 0.0), at(12.0, 0.0), at(12.0, 5.0), at(3.0, 9.0)];
            l.pts = shapes::new_poly(&pts, true, None).unwrap().pts;
            (l.rc, l.start) = (None, None);
        }
    }
    (d.stock.w, d.stock.h) = (300.0, 300.0);
    d
}

fn document(d: ProjectData) -> Document {
    let file = ProjectFile {
        data: d,
        ..shapes::blank_project()
    };
    Document::new(file, String::new())
}

/// A Part with a tile fill whose settings are not those of its outlines any more. A tab on one of them keeps it as it is, so that it is
/// not cut. `tabs` is whether the operation places tabs now, and `by_hand` whether it has a list of its own or spaces them itself.
fn held(tabs: bool, by_hand: bool) -> Document {
    let mut d = drawing();
    let fill = TileFill {
        boundary: id(3),
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: shapes::tile_fill::Preset::Diamond,
            size_mm: 9.0,
            coverage: 0.7,
        },
        offset_mm: [1.0, 0.5],
        rotation_deg: 20.0,
        edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
    };
    let made = linked::put(&mut d, None, Feature::Tile { fill }, None).unwrap();
    let op = OperationId::from_wire(1).unwrap();
    shapes::assign_to_op(&mut d.loops, &made, Some(op));
    let mut all = ids(&[1, 3]);
    all.extend(&made);
    parts::make_part(&mut d, &all, "P").unwrap();
    let part = &mut d.parts[0];
    for g in &mut part.groups {
        if let Some(Feature::Tile { fill }) = &mut g.linked {
            fill.offset_mm = [3.0, 2.5];
        }
    }
    let result = part.loops.iter().find(|l| l.grp.is_some()).unwrap();
    let [x, y] = [result.pts[0], result.pts[1]].map(|v| v as f64 / shapes::S);
    let s = result.id;
    part.tabs.push(PartTabPt { op, s, x, y });
    (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (tabs, by_hand.then(Vec::new));
    let doc = document(d);
    assert!(check_cutting(doc.data()).is_err());
    doc
}

/// `break_into_shapes` takes the tab away when its operation spaces its tabs itself. What it held is not drawn again for that.
#[test]
fn a_feature_held_by_a_tab_keeps_its_outlines_when_its_part_is_broken_into_shapes() {
    for (tabs, by_hand) in [(false, false), (false, true), (true, true)] {
        let mut doc = held(tabs, by_hand);
        let pts = |d: &ProjectData| -> Vec<Vec<i64>> {
            let mut all: Vec<_> = shapes_cut(d).into_iter().map(|l| l.pts).collect();
            all.sort();
            all
        };
        let was = pts(doc.data());
        let one = [doc.data().instances[0].id].into();
        commands::break_into_shapes(&mut doc, &one).unwrap();
        assert!(doc.data().parts.is_empty());
        assert!(pts(doc.data()) == was, "{tabs}");
        // it is plain shapes now, by name, or still held
        let note = doc.take_follow_note();
        let named = note.is_some_and(|n| n.contains("Tile Fill"));
        assert_eq!(
            (named, check_cutting(doc.data()).is_ok()),
            (!by_hand, !by_hand)
        );
    }
}

/// The group editor draws a feature that is refused in the Part, when what held it is not there. Another edit does not bring that back.
#[test]
fn an_edit_beside_a_held_feature_leaves_its_outlines() {
    let mut doc = held(false, false);
    let tiles = |d: &ProjectData| -> Vec<Vec<i64>> {
        let all = d.parts[0].loops.iter().filter(|l| l.grp.is_some());
        all.map(|l| l.pts.clone()).collect()
    };
    let was = tiles(doc.data());
    let at = doc.data().instances[0].id;
    let mut session = document(parts::edit_session(doc.data(), at).unwrap());
    let new = shapes::new_rect([5.0, 5.0], [9.0, 8.0], 0.0, None);
    scripted::run(&mut session, None, |d| d.loops.push(new)).unwrap();
    let sub = session.data().clone();
    commands::commit_session(&mut doc, at, "P", &sub).unwrap();
    let loose = doc.data().parts[0].loops.iter().filter(|l| l.grp.is_none());
    assert_eq!(loose.count(), 3);
    assert!(tiles(doc.data()) == was);
}

/// The group editor stores what the Part itself needs: what it drew stays where it was, and nothing
/// is changed or named when the project is opened again.
#[test]
fn features_made_in_the_part_editor_open_as_they_are() {
    let offset = |_: &ProjectData| Feature::Offset {
        offset: LinkedOffset {
            source: id(1),
            distance_mm: 2.0,
            side: OffsetSide::Outside,
        },
    };
    let fillet = |_: &ProjectData| Feature::Fillet {
        source: id(1),
        radius_mm: 1.0,
        corners: Some([1].into_iter().collect()),
        point_count: Some(4),
    };
    let tile = |d: &ProjectData| {
        let b = shapes::bbox(d.loops.iter().find(|l| l.id == id(5)).unwrap()).unwrap();
        Feature::Tile {
            fill: TileFill {
                boundary: id(3),
                keep_outs: vec![],
                pattern: Pattern::Custom {
                    shapes: vec![id(5)],
                    origin_mm: [b[0] + 2.0, b[1] + 1.5],
                    size_mm: [13.0, 10.0],
                },
                offset_mm: [1.0, 0.5],
                rotation_deg: 20.0,
                edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
            },
        }
    };
    type Make<'a> = Option<&'a dyn Fn(&ProjectData) -> Feature>;
    let kinds: [(&str, Make); 5] = [
        ("offset", Some(&offset)),
        ("fillet", Some(&fillet)),
        ("tile", Some(&tile)),
        ("inlay on a blank", None),
        ("inlay beside", None),
    ];
    let mut named = 0;
    for (kind, feature) in kinds {
        for (deg, mirror) in [
            (0.0, false),
            (90.0, false),
            (33.0, false),
            (0.0, true),
            (90.0, true),
        ] {
            for copied in [false, true] {
                let mut d = drawing();
                let sel: Selection = [id(1), id(3), id(5)].into_iter().collect();
                let i = parts::make_part(&mut d, &sel, "P").unwrap();
                let one: Selection = [i].into_iter().collect();
                parts::translate_selection(&mut d, &one, 7.123, 3.3);
                parts::rotate_instances(&mut d, &one, [100.0, 90.0], deg);
                if mirror {
                    parts::mirror_instances(&mut d, &one, true);
                }
                let at = match copied {
                    true => parts::duplicate_instance(&mut d, i, 11.3, 97.7).unwrap(),
                    false => i,
                };
                let mut doc = document(d);
                let mut session = document(parts::edit_session(doc.data(), at).unwrap());
                scripted::run(&mut session, None, |d| match feature {
                    Some(f) => {
                        let f = f(d);
                        let made = linked::put(d, None, f, None).unwrap();
                        shapes::assign_to_op(&mut d.loops, &made, OperationId::from_wire(1));
                    }
                    None => {
                        let pocket: Selection = [id(1)].into_iter().collect();
                        linked::add_inlay(d, &pocket, None).unwrap();
                        if kind == "inlay beside" {
                            let (a, b) = (d.ops[1].id, d.ops[2].id);
                            shapes::put_plug_on_sheet(d, a, b, &PlugPlace::BesidePocket).unwrap();
                        }
                    }
                })
                .unwrap();
                let sub = session.data().clone();
                commands::commit_session(&mut doc, at, "P", &sub).unwrap();
                let what = format!("{kind} {deg} {mirror} {copied}");
                assert_eq!(linked_in_parts(doc.data()), 1, "{what}");
                // on the stock the result is where the editor drew it, or the note names it: a pattern or plug laid out along the
                // stock cannot always be told in the coordinates of a turned Part
                let now = parts::edit_session(doc.data(), at).unwrap();
                let moved = sub.loops.iter().filter(|l| l.grp.is_some()).any(|l| {
                    let same = |o: &LoopData| {
                        let b = [o, l].map(|l| shapes::bbox(l).unwrap());
                        (0..4).all(|k| (b[0][k] - b[1][k]).abs() < 0.01)
                    };
                    !now.loops.iter().any(same)
                });
                // and an edit of something else there, which draws the features again, leaves them where they are
                let mut again = document(now.clone());
                scripted::run(&mut again, None, |d| {
                    d.loops
                        .push(shapes::new_rect([250.0, 250.0], [260.0, 262.0], 0.0, None));
                    patiocnc_core::ids::normalize(d);
                })
                .unwrap();
                // (a plug goes to its blank for the copy that counts, which is not this one: such an inlay is not cut)
                let elsewhere = copied && kind == "inlay on a blank";
                for l in now.loops.iter().filter(|l| !elsewhere || l.grp.is_none()) {
                    let near = |o: &LoopData| {
                        let b = [o, l].map(|l| shapes::bbox(l).unwrap());
                        (0..4).all(|k| (b[0][k] - b[1][k]).abs() < 0.01)
                    };
                    let there = again.data().loops.iter().any(near);
                    assert!(there, "{what}: {:?}", shapes::bbox(l));
                }
                let note = doc.take_follow_note();
                assert_eq!(note.is_some(), moved, "{what}: {note:?}");
                let on_blank = kind == "inlay on a blank";
                let plain = (deg, mirror) == (0.0, false) && !(copied && on_blank);
                assert!(
                    !moved || !plain && !["offset", "fillet"].contains(&kind),
                    "{what}"
                );
                named += usize::from(moved);
                let text = save_project(doc.file()).unwrap();
                let (back, notes) = load_project_with_report(&text).unwrap();
                assert_eq!(notes, [], "{what}");
                assert!(back.data == *doc.data(), "{what}");
                if !(copied && feature.is_none()) {
                    assert_eq!(check_cutting(doc.data()), Ok(()), "{what}");
                }
            }
        }
    }
    assert!(named > 0);
}

/// A linked inlay whose plug is not cut is an ordinary pocket, wherever that cuts.
#[test]
fn an_inlay_without_a_plug_in_the_program_is_an_ordinary_pocket() {
    let mut d = drawing();
    let pocketed: Selection = [id(1), id(5)].into_iter().collect();
    for l in d.loops.iter_mut().filter(|l| pocketed.contains(&l.id)) {
        l.ops.clear();
    }
    linked::add_inlay(&mut d, &pocketed, None).unwrap();
    let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
    shapes::put_plug_on_sheet(&mut d, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    parts::make_part(&mut d, &[id(9)].into_iter().collect(), "P").unwrap();
    d.parts[0].loops[0].set_operation(Some(pocket));
    let d = document(d).data().clone();
    assert!(check_cutting(&d).is_err(), "with its plug it is refused");
    let mut deleted = d.clone();
    shapes::remove_operation(&mut deleted, plug);
    let mut unassigned = d.clone();
    for l in unassigned.loops.iter_mut().filter(|l| l.grp.is_some()) {
        l.ops.clear();
    }
    for d in [deleted, unassigned] {
        assert_eq!(check_cutting(&d), Ok(()));
        let made = programs(&d);
        let mut plain = d.clone();
        plain.groups.iter_mut().for_each(|g| g.linked = None);
        assert!(made[0].is_ok(), "{:?}", made[0]);
        assert!(made == programs(&plain));
    }
}

/// Two copies of a group with an inlay, neither cut: each could be broken up, but not both.
#[test]
fn several_parts_are_broken_up_all_or_not_at_all() {
    let mut d = drawing();
    let pocketed: Selection = [id(1)].into_iter().collect();
    d.loops[0].ops.clear();
    linked::add_inlay(&mut d, &pocketed, None).unwrap();
    // beside its pocket, so that each copy has its own
    let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
    shapes::put_plug_on_sheet(&mut d, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    let results = d.loops.iter().filter(|l| l.grp.is_some()).map(|l| l.id);
    let all: Selection = results.chain([id(1)]).collect();
    let a = parts::make_part(&mut d, &all, "G").unwrap();
    let b = parts::duplicate_instance(&mut d, a, 0.0, 60.0).unwrap();
    let both: Selection = [a, b].into_iter().collect();
    parts::set_skip(&mut d, &both, true);
    let mut doc = document(d);
    for one in [a, b] {
        assert_eq!(
            why::break_shapes(doc.data(), &[one].into_iter().collect()),
            None
        );
    }
    assert!(why::break_shapes(doc.data(), &both).is_some());
    let before = doc.data().clone();
    commands::break_into_shapes(&mut doc, &both).unwrap();
    assert!(*doc.data() == before);
    commands::break_into_shapes(&mut doc, &[b].into_iter().collect()).unwrap();
    assert!(doc.data().groups[0].linked.is_some());
}
