//! compat(L-PROJ-06): the linked features older versions made in the Part editor open with the outlines they have in the file. They
//! follow their sources when settings for that can be read from the file, and else a note names them. The files in
//! `tests/fixtures/old-part-features` were written by the last version that made such features (sprint commit db41b5ad).
use super::group_order::{grid, sequence};
use patiocnc_core::commands::{parts as commands, project, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::Note;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, check_cutting, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::sheets;
use patiocnc_core::{load_project_with_report, parts, save_project, why};

const READ_AGAIN: &str = include_str!("fixtures/old-part-features/read-again.patio");
const MOVED_LATER: &str = include_str!("fixtures/old-part-features/moved-later.patio");
const TURNED_INLAY: &str = include_str!("fixtures/old-part-features/turned-inlay.patio");

fn programs(d: &ProjectData) -> Vec<Result<Vec<String>, String>> {
    ([Units::Metric, Units::Imperial].into_iter())
        .map(|u| {
            let parts = sheets::generate(d, u)?;
            Ok(parts.iter().map(|p| p.out.lines.join("\n")).collect())
        })
        .collect()
}

/// `d` with every feature a plain drawing: what the outlines alone give.
fn plain(d: &ProjectData) -> ProjectData {
    let mut d = d.clone();
    let inner = d.parts.iter_mut().flat_map(|p| &mut p.groups);
    d.groups
        .iter_mut()
        .chain(inner)
        .for_each(|g| g.linked = None);
    d
}

fn linked_in_parts(d: &ProjectData) -> usize {
    let all = d.parts.iter().flat_map(|p| &p.groups);
    all.filter(|g| g.linked.is_some()).count()
}

/// Opens `text` and checks that no outline moves: on opening, on an edit elsewhere, on its undo, and when it is saved and opened again.
fn open(text: &str) -> (Document, Vec<Note>) {
    let raw: ProjectFile = serde_json::from_str(text).unwrap();
    let (file, notes) = load_project_with_report(text).unwrap();
    assert!(sequence(&file.data) == sequence(&raw.data), "opened");
    let saved = save_project(&file).unwrap();
    let (again, _) = load_project_with_report(&saved).unwrap();
    assert!(again.data == file.data, "opened again");
    assert_eq!(save_project(&again).unwrap(), saved);
    let mut doc = Document::new(file, String::new());
    let before = doc.data().clone();
    assert!(before == again.data);
    scripted::run(&mut doc, None, |d| d.stock.t += 1.0).unwrap();
    assert!(sequence(doc.data()) == sequence(&raw.data), "edited");
    doc.undo(Scope::All);
    assert!(*doc.data() == before, "undone");
    (doc, notes)
}

/// The place and size of the outlines of the one linked feature in Part `name`, in the Part.
fn bbox_of(d: &ProjectData, name: &str) -> [f64; 4] {
    let part = d.parts.iter().find(|p| p.name == name).unwrap();
    let g = part.groups.iter().find(|g| g.linked.is_some()).unwrap().id;
    let own: Vec<&LoopData> = part.loops.iter().filter(|l| l.grp == Some(g)).collect();
    shapes::bbox_many(own).unwrap()
}

#[test]
fn settings_of_the_stock_are_read_as_the_parts_own() {
    let (mut doc, notes) = open(READ_AGAIN);
    assert_eq!(notes, []);
    assert_eq!(linked_in_parts(doc.data()), 2);
    let raw: ProjectFile = serde_json::from_str(READ_AGAIN).unwrap();
    let made = programs(doc.data());
    assert!(made[0].is_ok() && made == programs(&plain(&raw.data)));
    // and they follow their sources from there: every outline goes along
    let was = ["Tiles", "Fillet"].map(|n| bbox_of(doc.data(), n));
    scripted::run(&mut doc, None, |d| {
        for p in &mut d.parts {
            let sources: Vec<ObjectId> = (p.groups.iter())
                .filter_map(|g| g.linked.as_ref())
                .flat_map(|f| f.sources().collect::<Vec<_>>())
                .collect();
            for l in p.loops.iter_mut().filter(|l| sources.contains(&l.id)) {
                shapes::translate(l, 3.0, -2.0);
            }
            for f in p.groups.iter_mut().filter_map(|g| g.linked.as_mut()) {
                if let Feature::Tile { fill } = f {
                    if let Pattern::Custom { origin_mm, .. } = &mut fill.pattern {
                        *origin_mm = [origin_mm[0] + 3.0, origin_mm[1] - 2.0];
                    }
                }
            }
        }
    })
    .unwrap();
    for (n, was) in ["Tiles", "Fillet"].into_iter().zip(was) {
        let now = bbox_of(doc.data(), n);
        let by = [3.0, -2.0, 3.0, -2.0];
        assert!(
            (0..4).all(|k| (now[k] - was[k] - by[k]).abs() < 0.0015),
            "{n}: {was:?} {now:?}"
        );
    }
    assert_eq!(check_cutting(doc.data()), Ok(()));
}

#[test]
fn a_feature_with_no_settings_for_its_outlines_becomes_shapes_and_is_named() {
    let (doc, notes) = open(MOVED_LATER);
    assert_eq!(notes, [Note::OldFeatures(vec!["Tile Fill".into()])]);
    assert!(notes[0].to_string().contains("Tile Fill"));
    assert_eq!(linked_in_parts(doc.data()), 0);
    let raw: ProjectFile = serde_json::from_str(MOVED_LATER).unwrap();
    let made = programs(doc.data());
    assert!(made[0].is_ok() && made == programs(&plain(&raw.data)));
}

#[test]
fn an_inlay_with_no_settings_for_its_plug_is_refused_until_the_plug_is_placed_again() {
    let (mut doc, notes) = open(TURNED_INLAY);
    assert_eq!(notes, [Note::OldPlugs(vec!["Linked Inlay".into()])]);
    assert_eq!(linked_in_parts(doc.data()), 1);
    let reason = check_cutting(doc.data()).unwrap_err();
    assert!(reason.contains("older version"), "{reason}");
    assert_eq!(programs(doc.data())[0], Err(reason));
    // an edit of the pocket does not move the plug, and opening it again still says that it is not cut
    let plug = |d: &ProjectData| bbox_of(d, "Inlay");
    let was = plug(doc.data());
    scripted::run(&mut doc, None, |d| {
        let source = d.parts[0].loops.iter_mut().find(|l| l.grp.is_none());
        shapes::translate(source.unwrap(), 1.0, 1.0);
    })
    .unwrap();
    assert_eq!(plug(doc.data()), was);
    let text = save_project(doc.file()).unwrap();
    let (_, notes) = load_project_with_report(&text).unwrap();
    assert_eq!(notes, [Note::OldPlugs(vec!["Linked Inlay".into()])]);
    // what the reason says to do
    let d = doc.data();
    let op = |k: OpKind| d.ops.iter().find(|o| o.p.kind == k).unwrap().id;
    let (pocket, plug_op) = (op(OpKind::Inlay), op(OpKind::Plug));
    let board = patiocnc_core::sheets::plug_stock(&d.stock);
    project::put_plug_on_sheet(
        &mut doc,
        pocket,
        plug_op,
        &patiocnc_core::sheets::PlugPlace::New(board),
    )
    .unwrap();
    assert_eq!(check_cutting(doc.data()), Ok(()));
    project::put_plug_on_sheet(
        &mut doc,
        pocket,
        plug_op,
        &patiocnc_core::sheets::PlugPlace::BesidePocket,
    )
    .unwrap();
    assert_eq!(check_cutting(doc.data()), Ok(()));
    assert!(programs(doc.data())[0].is_ok());
}

/// A feature that cannot be made now is named, not cut, and not changed. That it may move once it can be made is said on opening.
#[test]
fn a_feature_that_cannot_be_made_keeps_its_outlines_and_is_named() {
    let mut raw: ProjectFile = serde_json::from_str(READ_AGAIN).unwrap();
    for f in raw.data.parts.iter_mut().flat_map(|p| &mut p.groups) {
        if let Some(Feature::Fillet { radius_mm, .. }) = &mut f.linked {
            *radius_mm = 50.0;
        }
    }
    let (doc, notes) = open(&save_project(&raw).unwrap());
    assert_eq!(notes, [Note::HeldFeatures(vec!["Linked Fillet".into()])]);
    assert_eq!(linked_in_parts(doc.data()), 2);
    assert!(check_cutting(doc.data()).is_err());
}

/// So is one whose outlines have tabs: it is not drawn again as long as they are there.
#[test]
fn a_feature_held_by_a_tab_is_not_cut_and_is_named() {
    let mut raw: ProjectFile = serde_json::from_str(MOVED_LATER).unwrap();
    let op = raw.data.ops[0].id;
    let part = &mut raw.data.parts[0];
    let result = part.loops.iter().find(|l| l.grp.is_some()).unwrap();
    let [x, y] = [result.pts[0], result.pts[1]].map(|v| v as f64 / shapes::S);
    let s = result.id;
    part.tabs.push(PartTabPt { op, s, x, y });
    let (doc, notes) = open(&save_project(&raw).unwrap());
    assert_eq!(notes, [Note::HeldFeatures(vec!["Tile Fill".into()])]);
    assert_eq!(linked_in_parts(doc.data()), 1);
    assert!(check_cutting(doc.data()).is_err());
}

/// Break into shapes takes the tab away when its operation has none. What it held back is not drawn again for that.
#[test]
fn a_feature_held_by_a_tab_keeps_its_outlines_when_its_part_is_broken_into_shapes() {
    for tabs in [false, true] {
        let mut raw: ProjectFile = serde_json::from_str(MOVED_LATER).unwrap();
        (raw.data.ops[0].p.tabs, raw.data.ops[0].p.tab_pts) = (tabs, Some(vec![]));
        let op = raw.data.ops[0].id;
        let part = &mut raw.data.parts[0];
        let result = part.loops.iter().find(|l| l.grp.is_some()).unwrap();
        let [x, y] = [result.pts[0], result.pts[1]].map(|v| v as f64 / shapes::S);
        let s = result.id;
        part.tabs.push(PartTabPt { op, s, x, y });
        let (mut doc, notes) = open(&save_project(&raw).unwrap());
        assert_eq!(notes, [Note::HeldFeatures(vec!["Tile Fill".into()])]);
        let pts = |d: &ProjectData| -> Vec<Vec<i64>> {
            let mut all: Vec<_> = sequence(d).into_iter().map(|l| l.pts).collect();
            all.sort();
            all
        };
        let was = pts(doc.data());
        let one = [doc.data().instances[0].id].into_iter().collect();
        commands::break_into_shapes(&mut doc, &one).unwrap();
        assert!(doc.data().parts.is_empty());
        assert!(pts(doc.data()) == was, "{tabs}");
        // it is plain shapes now, by name, or still held
        let note = doc.take_follow_note();
        assert_eq!(note.is_some_and(|n| n.contains("Tile Fill")), !tabs);
        assert_eq!(check_cutting(doc.data()).is_ok(), !tabs);
    }
}

/// The Part editor draws a feature that is refused in the Part, when what held it is not there. Another edit does not bring that back.
#[test]
fn an_edit_beside_a_held_feature_leaves_its_outlines() {
    let mut raw: ProjectFile = serde_json::from_str(MOVED_LATER).unwrap();
    let op = raw.data.ops[0].id;
    let part = &mut raw.data.parts[0];
    let result = part.loops.iter().find(|l| l.grp.is_some()).unwrap();
    let [x, y] = [result.pts[0], result.pts[1]].map(|v| v as f64 / shapes::S);
    let s = result.id;
    part.tabs.push(PartTabPt { op, s, x, y });
    (raw.data.ops[0].p.tabs, raw.data.ops[0].p.tab_pts) = (false, None);
    let (mut doc, _) = open(&save_project(&raw).unwrap());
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

/// The place where a Part was edited is found among many.
#[test]
fn settings_are_found_among_many_places() {
    let raw: ProjectFile = serde_json::from_str(READ_AGAIN).unwrap();
    let mut many = raw.clone();
    let at = many
        .data
        .instances
        .iter()
        .position(|i| i.rot_deg == 0.0 && !i.mirror)
        .unwrap();
    let first = many.data.instances[at].clone();
    for k in 1..60 {
        let mut i = first.clone();
        (i.id, i.rot_deg) = (id(9000 + k), 0.37 * k as f64);
        many.data.instances.push(i);
    }
    let (file, notes) = load_project_with_report(&save_project(&many).unwrap()).unwrap();
    assert_eq!((notes, linked_in_parts(&file.data)), (vec![], 2));
}

/// The Part may have been edited where any of its instances is.
#[test]
fn the_settings_are_read_from_the_instance_that_was_edited() {
    let mut raw: ProjectFile = serde_json::from_str(READ_AGAIN).unwrap();
    let mut other = raw.data.instances[0].clone();
    other.id = id(500);
    (other.x, other.y) = (other.x + 1.5, other.y + 70.0);
    raw.data.instances.insert(0, other);
    let (doc, notes) = open(&save_project(&raw).unwrap());
    assert_eq!((notes, linked_in_parts(doc.data())), (vec![], 2));
}

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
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

/// The Part editor stores what the Part itself needs: what it drew stays where it was, and nothing
/// is changed or named when the project is opened again.
#[test]
fn features_made_in_the_part_editor_now_open_as_they_are() {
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
                            shapes::put_plug_on_sheet(
                                d,
                                a,
                                b,
                                &patiocnc_core::sheets::PlugPlace::BesidePocket,
                            )
                            .unwrap();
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
    shapes::put_plug_on_sheet(
        &mut d,
        pocket,
        plug,
        &patiocnc_core::sheets::PlugPlace::BesidePocket,
    )
    .unwrap();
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
        assert!(made[0].is_ok(), "{:?}", made[0]);
        assert!(made == programs(&plain(&d)));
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
    shapes::put_plug_on_sheet(
        &mut d,
        pocket,
        plug,
        &patiocnc_core::sheets::PlugPlace::BesidePocket,
    )
    .unwrap();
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
