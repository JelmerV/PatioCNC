//! Linked features and generated sets inside groups (G13): one that is in a group with everything it follows is made, cut and refused
//! there as it is on the drawing, and nothing takes it apart. Old groups with them: `old_groups`.
mod inlays;
mod sets;

use super::group_order::{grid, sequence};
use patiocnc_core::commands::{modify, parts as commands, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, check_cutting, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::sheets;
use patiocnc_core::{cut_order, load_project_with_report, parts, save_project, why};

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

fn ids(all: &[u64]) -> Selection {
    all.iter().map(|&n| id(n)).collect()
}

fn doc(d: &ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d.clone();
    let doc = Document::new(f, String::new());
    assert!(doc.data() == d, "opening it changes it");
    doc
}

/// The program of the stock and of every plug's blank, or why there is none.
fn programs(d: &ProjectData) -> Vec<Result<Vec<String>, String>> {
    ([Units::Metric, Units::Imperial].into_iter())
        .map(|u| {
            let parts = sheets::generate(d, u)?;
            Ok(parts.iter().map(|p| p.out.lines.join("\n")).collect())
        })
        .collect()
}

fn cut_the_same(a: &ProjectData, b: &ProjectData, what: &str) {
    assert!(sequence(a) == sequence(b), "{what}: other shapes");
    let (a, b) = (programs(a), programs(b));
    assert!(
        a.iter().all(Result::is_ok),
        "{what}: {:?}",
        a[0].as_ref().err()
    );
    assert!(a == b, "{what}: the program changed");
}

fn edit<R>(doc: &mut Document, f: impl FnOnce(&mut ProjectData) -> R) -> R {
    scripted::run(doc, None, f).expect("a valid batch").value
}

/// Makes a group of `sel` that keeps the cutting order.
fn group(doc: &mut Document, sel: &Selection) -> ObjectId {
    assert_eq!(why::make_part(doc.data(), sel), None);
    edit(doc, |d| {
        let order = cut_order::explicit(d);
        let made = parts::make_part(d, sel, "Group");
        cut_order::record(d, order);
        made.unwrap()
    })
}

/// Undo takes the last step back exactly, and redo brings it again.
fn there_and_back(doc: &mut Document, before: &ProjectData) {
    let after = doc.data().clone();
    let content = |d: &ProjectData| ProjectData {
        sid: 0,
        act: None,
        ..d.clone()
    };
    doc.undo(Scope::All).unwrap();
    assert_eq!(content(doc.data()), content(before));
    doc.redo(Scope::All).unwrap();
    assert_eq!(content(doc.data()), content(&after));
}

fn offset(source: u64, distance_mm: f64) -> Feature {
    Feature::Offset {
        offset: LinkedOffset {
            source: id(source),
            distance_mm,
            side: OffsetSide::Outside,
        },
    }
}

fn fillet(source: u64, corners: &[usize]) -> Feature {
    Feature::Fillet {
        source: id(source),
        radius_mm: 4.0,
        corners: Some(corners.iter().copied().collect()),
        point_count: Some(4),
    }
}

fn tile(boundary: u64, pattern: Pattern) -> Feature {
    Feature::Tile {
        fill: TileFill {
            boundary: id(boundary),
            keep_outs: vec![],
            pattern,
            offset_mm: [1.0, 0.5],
            rotation_deg: 20.0,
            edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
        },
    }
}

const TILES: Pattern = Pattern::Preset {
    shape: Preset::Diamond,
    size_mm: 9.0,
    coverage: 0.7,
};

/// Adds a feature whose result operation 1 cuts, and returns the result's first shape.
fn add(d: &mut ProjectData, f: Feature) -> u64 {
    let made = linked::put(d, None, f, None).unwrap();
    shapes::assign_to_op(&mut d.loops, &made, OperationId::from_wire(1));
    made.first().unwrap().get()
}

/// The grid with some of its odd-sized shapes, none on the stock's grid of whole millimetres.
fn base() -> ProjectData {
    let mut d = grid(OpKind::Online);
    for (k, l) in d.loops.iter_mut().enumerate() {
        shapes::translate(l, 0.111 * k as f64, 0.037);
    }
    (d.stock.w, d.stock.h) = (300.0, 300.0);
    d
}

/// The inlay on shapes 1 and 5: its plug on a blank of its own, or beside the pocket, its pocket by the shapes' link or their layer.
fn inlay(blank: bool, by_layer: bool) -> ProjectData {
    let mut d = base();
    let pocketed = ids(&[1, 5]);
    for l in d.loops.iter_mut().filter(|l| pocketed.contains(&l.id)) {
        l.ops.clear();
        l.lay = by_layer.then_some(LayerId::from_wire(4));
    }
    d.layers.push(Layer {
        id: LayerId::from_wire(4),
        name: "Inlay".into(),
        color: String::new(),
        hidden: false,
        locked: false,
    });
    let lay = by_layer.then_some(LayerId::from_wire(4));
    let plug = linked::add_inlay(&mut d, &pocketed, lay).unwrap();
    let (pocket, op) = (d.ops[1].id, d.ops[2].id);
    if by_layer {
        d.ops[1].p.layers = vec![LayerId::from_wire(4)];
        for l in d.loops.iter_mut().filter(|l| pocketed.contains(&l.id)) {
            l.ops.clear();
        }
        assert!(d.loops.iter().any(|l| plug.contains(&l.id) && l.lay == lay));
    }
    if !blank {
        shapes::put_plug_on_sheet(
            &mut d,
            pocket,
            op,
            &patiocnc_core::sheets::PlugPlace::BesidePocket,
        )
        .unwrap();
        // out of the way of the grid
        for g in &mut d.groups {
            if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
                *center_mm = [120.0, 60.0];
            }
        }
        d.loops.retain(|l| !matches!(l.id.get(), 3 | 6));
    }
    let file = ProjectFile {
        data: d,
        ..shapes::blank_project()
    };
    // the outlines follow the last settings
    Document::new(file, String::new()).data().clone()
}

/// Projects with a feature, and everything that belongs to it.
fn features() -> Vec<(&'static str, ProjectData)> {
    let mut all = vec![];
    let mut with = |name, make: &dyn Fn(&mut ProjectData)| {
        let mut d = base();
        make(&mut d);
        all.push((name, d));
    };
    with("offset", &|d| {
        add(d, offset(1, 3.0));
    });
    with("fillet", &|d| {
        add(d, fillet(2, &[0, 3]));
    });
    with("tiles", &|d| {
        add(d, tile(5, TILES));
    });
    with("custom tiles", &|d| {
        let master = d.loops[2].clone();
        let b = shapes::bbox(&master).unwrap();
        let mut small = shapes::new_rect([b[0], b[1]], [b[0] + 4.0, b[1] + 3.0], 0.0, None);
        small.id = id(3);
        d.loops[2] = small;
        let pattern = Pattern::Custom {
            shapes: vec![id(3)],
            origin_mm: [b[0] + 2.0, b[1] + 1.5],
            size_mm: [6.0, 5.0],
        };
        add(d, tile(5, pattern));
    });
    with("chain", &|d| {
        let round = add(d, fillet(1, &[1, 2]));
        add(d, offset(round, 2.0));
    });
    all.push(("inlay on a blank", inlay(true, false)));
    all.push(("inlay beside", inlay(false, false)));
    all.push(("inlay by layer on a blank", inlay(true, true)));
    all.push(("inlay by layer beside", inlay(false, true)));
    all
}

/// The results of the features and every shape they are made from.
fn whole(d: &ProjectData) -> Selection {
    let linked = d.groups.iter().filter(|g| g.linked.is_some());
    linked
        .flat_map(|g| {
            let own = d.loops.iter().filter(|l| l.grp == Some(g.id)).map(|l| l.id);
            own.chain(linked::sources_of(d, g.id)).collect::<Vec<_>>()
        })
        .collect()
}

/// Reshapes and moves the first source of the features, on the drawing or in a group, by whole steps of its grid.
fn change_source(d: &mut ProjectData, source: ObjectId) {
    let inner = d.parts.iter_mut().flat_map(|p| &mut p.loops);
    let l = (d.loops.iter_mut().chain(inner)).find(|l| l.id == source);
    let l = l.unwrap();
    // a rectangle stretched and moved keeps its four points
    let right = l.pts.chunks(2).map(|p| p[0]).max().unwrap();
    for p in l.pts.chunks_mut(2) {
        p[1] += 1250;
        p[0] += if p[0] == right { 3377 } else { 0 };
    }
    (l.rc, l.start) = (None, None);
}

#[test]
fn a_feature_in_a_group_is_cut_and_changed_as_on_the_drawing() {
    for (name, d) in features() {
        assert_eq!(check_cutting(&d), Ok(()), "{name}");
        let all = whole(&d);
        for others in [vec![], vec![7, 9]] {
            let sel: Selection = all
                .iter()
                .copied()
                .chain(others.iter().map(|&n| id(n)))
                .collect();
            let (mut loose, mut held) = (doc(&d), doc(&d));
            group(&mut held, &sel);
            assert!(held.data().groups.is_empty(), "{name}: it went along");
            assert_eq!(held.data().parts[0].loops.len(), sel.len());
            cut_the_same(held.data(), &d, &format!("{name}, grouped"));
            there_and_back(&mut held, &d);

            // a source changes: the result follows in the same step
            let source = d.groups[0]
                .linked
                .as_ref()
                .unwrap()
                .sources()
                .next()
                .unwrap();
            let before = held.data().clone();
            edit(&mut loose, |d| change_source(d, source));
            edit(&mut held, |d| change_source(d, source));
            assert_ne!(sequence(loose.data()), sequence(&d));
            cut_the_same(held.data(), loose.data(), &format!("{name}, changed"));
            there_and_back(&mut held, &before);

            // the group taken apart is the drawing again, still linked
            let top = held.data().instances[0].id;
            let one = [top].into_iter().collect();
            commands::break_into_shapes(&mut held, &one).unwrap();
            cut_the_same(held.data(), loose.data(), &format!("{name}, broken up"));
            let linked = |d: &ProjectData| d.groups.iter().filter(|g| g.linked.is_some()).count();
            assert_eq!(linked(held.data()), linked(loose.data()), "{name}");
            let source = linked::sources_of(held.data(), held.data().groups[0].id)[0];
            let before = held.data().clone();
            edit(&mut held, |d| change_source(d, source));
            assert_ne!(
                sequence(held.data()),
                sequence(&before),
                "{name}: it follows"
            );
            assert_eq!(check_cutting(held.data()), Ok(()), "{name}");
        }
    }
}

/// Groups of older versions with everything a feature follows convert like any other (L-PROJ-05), to the same program.
#[test]
fn an_old_group_with_a_whole_feature_converts_and_part_of_one_stays() {
    let old = |d: &ProjectData, sel: &Selection| {
        let mut f = shapes::blank_project();
        f.data = d.clone();
        for l in f.data.loops.iter_mut().filter(|l| sel.contains(&l.id)) {
            l.ug = Some(1);
        }
        load_project_with_report(&save_project(&f).unwrap()).unwrap()
    };
    for (name, d) in features() {
        let all = whole(&d);
        let (f, notes) = old(&d, &all);
        assert!(notes.is_empty(), "{name}: {notes:?}");
        assert_eq!(f.data.parts[0].loops.len(), all.len(), "{name}");
        cut_the_same(&f.data, &d, name);
        let mut held = doc(&f.data);
        let source = d.groups[0]
            .linked
            .as_ref()
            .unwrap()
            .sources()
            .next()
            .unwrap();
        let mut loose = doc(&d);
        edit(&mut held, |d| change_source(d, source));
        edit(&mut loose, |d| change_source(d, source));
        cut_the_same(held.data(), loose.data(), name);
        for left_out in &all {
            let mut sel = all.clone();
            sel.remove(left_out);
            let (f, notes) = old(&d, &sel);
            assert_eq!(notes.len(), 1, "{name}");
            assert!(f.data.parts.is_empty(), "{name}");
            cut_the_same(&f.data, &d, name);
        }
    }
    // the pocket also cuts a shape of another group, so nothing is cut until that is put right: the group waits for it
    let mut held = doc(&inlay(true, false));
    let pocket = held.data().ops[1].id;
    group(&mut held, &ids(&[9]));
    edit(&mut held, |d| {
        d.parts[0].loops[0].set_operation(Some(pocket))
    });
    let d = held.data().clone();
    let (f, notes) = old(&d, &whole(&d));
    assert_eq!((notes.len(), f.data.parts.len()), (1, 1));
    assert!(sequence(&f.data) == sequence(&d));
    assert_eq!(check_cutting(&f.data), check_cutting(&d));
}

/// A tile's corner halfway between two steps of the grid goes the same way in a group, whose own origin adds a rounding error.
#[test]
fn a_tile_origin_on_half_a_step_rounds_as_on_the_drawing() {
    for k in 0..16 {
        let mut d = base();
        let mut small = shapes::new_rect([80.0, 10.0], [84.0, 13.0], 0.0, None);
        small.id = id(3);
        d.loops[2] = small;
        let pattern = Pattern::Custom {
            shapes: vec![id(3)],
            origin_mm: [
                82.0 + (f64::from(k) + 0.5) / 1000.0,
                11.5 + (f64::from(k) * 7.0 + 0.5) / 1000.0,
            ],
            size_mm: [6.0, 5.0],
        };
        let mut f = tile(5, pattern);
        if let Feature::Tile { fill } = &mut f {
            fill.rotation_deg = 0.0;
        }
        add(&mut d, f);
        let mut held = doc(&d);
        group(&mut held, &whole(&d));
        assert!(sequence(held.data()) == sequence(&d), "{k}");
        assert_eq!(check_cutting(held.data()), Ok(()));
    }
}

#[test]
fn a_feature_in_a_group_survives_saving() {
    for (name, d) in features() {
        let mut held = doc(&d);
        group(&mut held, &whole(&d));
        let text = save_project(held.file()).unwrap();
        let (back, notes) = load_project_with_report(&text).unwrap();
        assert!(notes.is_empty(), "{name}");
        assert_eq!(back.data, *held.data(), "{name}");
    }
}

/// A group round the group, both turned and mirrored: what a feature makes goes along rigidly.
#[test]
fn features_follow_in_nested_and_turned_groups() {
    for (name, d) in features() {
        let mut held = doc(&d);
        group(&mut held, &whole(&d));
        edit(&mut held, |d| {
            let inner = d.instances.remove(0);
            let outer = patiocnc_core::ids::fresh(d);
            let top = patiocnc_core::ids::fresh(d);
            d.parts.push(PartDef {
                id: outer,
                name: "Outer".into(),
                children: vec![PartInstance {
                    rot_deg: 90.0,
                    ..inner
                }],
                ..PartDef::default()
            });
            d.instances.push(PartInstance {
                id: top,
                part: outer,
                x: 200.0,
                y: 10.0,
                mirror: true,
                ..PartInstance::default()
            });
        });
        assert_eq!(check_cutting(held.data()), Ok(()), "{name}");
        let before = held.data().clone();
        let source = d.groups[0]
            .linked
            .as_ref()
            .unwrap()
            .sources()
            .next()
            .unwrap();
        edit(&mut held, |d| change_source(d, source));
        assert_eq!(check_cutting(held.data()), Ok(()), "{name}");
        let changed = |a: &ProjectData, b: &ProjectData| {
            let result = a.parts[0].groups[0].id;
            let of = |d: &ProjectData| -> Vec<_> {
                let l = d.parts[0].loops.iter().filter(|l| l.grp == Some(result));
                l.map(|l| l.pts.clone()).collect()
            };
            of(a) != of(b)
        };
        assert!(changed(&before, held.data()), "{name}: the result follows");
        there_and_back(&mut held, &before);
    }
}

#[test]
fn a_plug_stays_on_its_sheet_wherever_its_group_goes() {
    let d = inlay(true, false);
    let mut held = doc(&d);
    let top = group(&mut held, &whole(&d));
    let plug = |d: &ProjectData| programs(d)[0].clone().unwrap().pop().unwrap();
    let was = plug(held.data());
    let before = held.data().clone();
    edit(&mut held, |d| {
        parts::translate_selection(d, &[top].into_iter().collect(), 7.25, 3.5);
    });
    assert_ne!(sequence(held.data()), sequence(&before), "the pocket moved");
    assert!(plug(held.data()) == was, "the plug did not");
    // as on the drawing, to the last digit
    let mut loose = doc(&d);
    edit(&mut loose, |d| {
        parts::translate_selection(d, &ids(&[1, 5]), 7.25, 3.5);
    });
    cut_the_same(held.data(), loose.data(), "moved");
    there_and_back(&mut held, &before);
    // turned, the plug is the mirror image of the pocket as it lies now, still in its place
    edit(&mut held, |d| {
        let sel = [top].into_iter().collect();
        parts::rotate_instances(d, &sel, [150.0, 150.0], 90.0);
        parts::mirror_instances(d, &sel, true);
    });
    assert_eq!(check_cutting(held.data()), Ok(()));
    let jobs = sheets::jobs(held.data());
    let b = shapes::bbox_many(&jobs[1].data.loops).unwrap();
    let centre = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let p = &d.sheets[0].stock;
    assert!((centre[0] - p.w / 2.0).abs() < 0.002, "{centre:?}");
    assert!((centre[1] - p.h / 2.0).abs() < 0.002, "{centre:?}");
}

#[test]
fn a_linked_copy_follows_and_an_inlay_has_one_placement() {
    for (name, d) in features() {
        let mut held = doc(&d);
        let top = group(&mut held, &whole(&d));
        let copy = edit(&mut held, |d| parts::duplicate_instance(d, top, 0.0, 130.0)).unwrap();
        let is_inlay = name.starts_with("inlay");
        assert_eq!(check_cutting(held.data()).is_err(), is_inlay, "{name}");
        assert_eq!(programs(held.data())[0].is_err(), is_inlay, "{name}");
        let one: Selection = [copy].into_iter().collect();
        if is_inlay {
            assert!(why::break_shapes(held.data(), &one).is_some());
            let before = held.data().clone();
            commands::break_into_shapes(&mut held, &one).unwrap();
            assert_eq!(*held.data(), before, "refused");
            // one that is not cut does not count
            edit(&mut held, |d| parts::set_skip(d, &one, true));
            cut_the_same(held.data(), &d, name);
            // a unique copy still shares the pocket operation, which then also cuts what this plug does not follow
            edit(&mut held, |d| parts::set_skip(d, &one, false));
            commands::make_unique(&mut held, &one).unwrap();
            let e = check_cutting(held.data()).unwrap_err();
            assert!(e.contains("outside its group"), "{e}");
        } else {
            let source = d.groups[0]
                .linked
                .as_ref()
                .unwrap()
                .sources()
                .next()
                .unwrap();
            commands::make_unique(&mut held, &one).unwrap();
            let was = held.data().parts[1].clone();
            edit(&mut held, |d| change_source(d, source));
            assert_eq!(
                held.data().parts[1],
                was,
                "{name}: a unique copy is its own"
            );
            let own = was.groups[0]
                .linked
                .as_ref()
                .unwrap()
                .sources()
                .next()
                .unwrap();
            assert_ne!(own, source);
            edit(&mut held, |d| change_source(d, own));
            let pts = |p: &PartDef| p.loops.iter().map(|l| l.pts.clone()).collect::<Vec<_>>();
            let parts = &held.data().parts;
            assert_eq!(
                pts(&parts[1]),
                pts(&parts[0]),
                "{name}: and follows its own source"
            );
            assert_eq!(check_cutting(held.data()), Ok(()), "{name}");
        }
    }
}

#[test]
fn an_inlay_in_a_live_array_is_refused_grouped_or_not() {
    let array = |d: &mut ProjectData| {
        d.arrays = vec![GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            ..GridArray::default()
        }];
    };
    for blank in [true, false] {
        let d = inlay(blank, false);
        let mut held = doc(&d);
        group(&mut held, &whole(&d));
        edit(&mut held, |d| {
            array(d);
            d.instances[0].arr = Some(1);
        });
        assert!(check_cutting(held.data()).is_err());
        assert!(programs(held.data())[0].is_err());
        // the originals of an array do not get out of it by grouping
        let mut loose = d.clone();
        array(&mut loose);
        for l in loose.loops.iter_mut().filter(|l| whole(&d).contains(&l.id)) {
            l.arr = Some(1);
        }
        assert!(programs(&loose)[0].is_err());
        assert!(why::make_part(&loose, &whole(&d)).is_some());
        assert!(parts::make_part(&mut loose, &whole(&d), "").is_none());
    }
}

#[test]
fn a_pocket_that_also_cuts_outside_the_group_is_refused() {
    let d = inlay(true, false);
    let mut held = doc(&d);
    group(&mut held, &whole(&d));
    let pocket = d.ops[1].id;
    edit(&mut held, |d| {
        shapes::assign_to_op(&mut d.loops, &ids(&[9]), Some(pocket));
    });
    let e = check_cutting(held.data()).unwrap_err();
    assert!(e.contains("outside its group"), "{e}");
}

/// Everything a feature needs goes into a group, or nothing does.
#[test]
fn a_feature_is_not_separated_from_its_sources() {
    for (name, d) in features() {
        let all = whole(&d);
        assert_eq!(why::make_part(&d, &all), None, "{name}");
        for left_out in &all {
            let mut sel = all.clone();
            sel.remove(left_out);
            let reason = why::make_part(&d, &sel);
            assert!(
                reason.is_some_and(|r| r.contains("linked feature")),
                "{name}"
            );
            let mut held = doc(&d);
            assert_eq!(commands::make_part(&mut held, &sel).unwrap().value, None);
            assert_eq!(*held.data(), d, "{name}: nothing happened");
        }
        assert_eq!(
            why::make_part(&d, &ids(&[7])),
            None,
            "{name}: another shape"
        );
    }
}

#[test]
fn tabs_on_a_result_hold_it_in_a_group_too() {
    let mut d = base();
    let made = add(&mut d, offset(1, 3.0));
    d.ops[0].p.tabs = true;
    let at = shapes::bbox(d.loops.iter().find(|l| l.id == id(made)).unwrap()).unwrap();
    let tab = shapes::tab_anchor(&d.loops, id(made), [at[0], at[1] + 9.0]).unwrap();
    d.ops[0].p.tab_pts = Some(vec![tab]);
    let mut held = doc(&d);
    group(&mut held, &whole(&d));
    assert_eq!(held.data().parts[0].tabs.len(), 1);
    assert_eq!(check_cutting(held.data()), Ok(()));
    let own = |d: &ProjectData| {
        let l = d.parts[0].loops.iter().find(|l| l.id == id(made));
        l.unwrap().pts.clone()
    };
    let was = own(held.data());
    edit(&mut held, |d| change_source(d, id(1)));
    assert_eq!(own(held.data()), was, "the tab would lose its place");
    let e = check_cutting(held.data()).unwrap_err();
    assert!(e.contains("Linked Offset"), "{e}");
}

#[test]
fn a_lost_source_leaves_the_result_and_refuses_to_cut() {
    let mut d = base();
    let made = add(&mut d, offset(1, 3.0));
    let mut held = doc(&d);
    let top = group(&mut held, &whole(&d));
    let before = held.data().clone();
    // deleted in the group's editor
    let mut sub = parts::edit_session(held.data(), top).unwrap();
    shapes::delete_shapes(&mut sub, &ids(&[1]));
    commands::commit_session(&mut held, top, "Edit", &sub).unwrap();
    let left = &held.data().parts[0];
    assert_eq!(
        left.loops.iter().map(|l| l.id).collect::<Vec<_>>(),
        [id(made)]
    );
    assert_eq!(left.loops[0].pts, before.parts[0].loops[1].pts);
    assert!(check_cutting(held.data())
        .unwrap_err()
        .contains("Linked Offset"));
    there_and_back(&mut held, &before);
    // a group that is not cut refuses nothing
    edit(&mut held, |d| {
        parts::set_skip(d, &[top].into_iter().collect(), true);
    });
    assert_eq!(check_cutting(held.data()), Ok(()));
}

/// A session shows the Part as an instance places it; one that changes nothing leaves the Part as it was to the last bit, and a
/// change reaches the features however the instance is turned.
#[test]
fn features_are_edited_in_a_turned_group() {
    for (name, d) in features() {
        for (rot_deg, mirror) in [(0.0, false), (0.0, true), (90.0, false), (37.0, true)] {
            let mut held = doc(&d);
            let top = group(&mut held, &whole(&d));
            edit(&mut held, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (rot_deg, mirror);
            });
            let what = format!("{name} {rot_deg} {mirror}");
            let before = held.data().clone();
            let sub = parts::edit_session(held.data(), top).unwrap();
            commands::commit_session(&mut held, top, "Edit", &sub).unwrap();
            assert_eq!(held.data().parts, before.parts, "{what}");
            // the session is a document of its own, whose features follow its edits
            let mut inner = held.session(sub.clone());
            let source = d.groups[0]
                .linked
                .as_ref()
                .unwrap()
                .sources()
                .next()
                .unwrap();
            edit(&mut inner, |d| {
                let l = d.loops.iter_mut().find(|l| l.id == source).unwrap();
                shapes::scale_about(l, 0.0, 0.0, 1.04, 1.04);
            });
            commands::commit_session(&mut held, top, "Edit", inner.data()).unwrap();
            assert_ne!(held.data().parts, before.parts, "{what}");
            assert_eq!(check_cutting(held.data()), Ok(()), "{what}");
            there_and_back(&mut held, &before);
        }
    }
}

/// A turned or mirrored group taken apart leaves the shapes and the program as they were. A feature that the drawing makes just so stays
/// linked, and an inlay always: its group stays whole when it cannot.
#[test]
fn breaking_a_turned_group_changes_no_program() {
    let (mut linked, mut refused) = (0, 0);
    for (name, d) in features() {
        for (rot_deg, mirror) in [(0.0, true), (90.0, false), (180.0, true), (33.0, false)] {
            let mut held = doc(&d);
            let top = group(&mut held, &whole(&d));
            edit(&mut held, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (rot_deg, mirror);
            });
            let before = held.data().clone();
            commands::break_into_shapes(&mut held, &[top].into_iter().collect()).unwrap();
            let what = format!("{name} {rot_deg} {mirror}");
            if *held.data() == before {
                assert!(name.starts_with("inlay"), "{what}");
                refused += 1;
                continue;
            }
            let still = held.data().groups.iter().any(|g| g.linked.is_some());
            assert!(still || !name.starts_with("inlay"), "{what}");
            linked += usize::from(still);
            assert_eq!(check_cutting(held.data()), Ok(()), "{what}");
            let programs = (programs(held.data()), programs(&before));
            assert!(programs.0[0].is_ok() && programs.0 == programs.1, "{what}");
            // what is saved is made again just so
            let text = save_project(held.file()).unwrap();
            let again = load_project_with_report(&text).unwrap().0;
            // a group of one shape that is linked no more is dropped when a project is opened
            let kept = |d: &ProjectData| {
                let pts: Vec<_> = d.loops.iter().map(|l| (l.id, l.pts.clone())).collect();
                let linked = d.groups.iter().filter(|g| g.linked.is_some());
                (pts, linked.cloned().collect::<Vec<_>>())
            };
            assert!(
                kept(&again.data) == kept(held.data()),
                "{what}: opened again"
            );
            assert!(
                crate::features_in_groups::programs(&again.data) == programs.0,
                "{what}: opened again"
            );
            there_and_back(&mut held, &before);
        }
    }
    // the other 14 lose their link
    assert_eq!((linked, refused), (18, 4), "of 36");
}

/// The shapes of a plug are listed as the drawing makes them only when nothing but the plug operation cuts them: a profile starts at
/// the first point.
#[test]
fn breaking_a_turned_inlay_whose_plug_is_cut_by_more_changes_no_program() {
    let mut broken = 0;
    for (name, d) in (features().into_iter()).filter(|f| f.0.starts_with("inlay")) {
        for (rot_deg, mirror) in [(0.0, true), (90.0, false), (180.0, false), (180.0, true)] {
            let mut held = doc(&d);
            let top = group(&mut held, &whole(&d));
            edit(&mut held, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (rot_deg, mirror);
                let (profile, plug) = (d.ops[0].id, d.ops[2].id);
                for l in (d.parts[0].loops.iter_mut()).filter(|l| l.uses_operation(plug)) {
                    l.ops.push(profile);
                }
            });
            let before = held.data().clone();
            commands::break_into_shapes(&mut held, &[top].into_iter().collect()).unwrap();
            let what = format!("{name} {rot_deg} {mirror}");
            assert!(programs(&before)[0].is_ok(), "{what}");
            assert!(programs(held.data()) == programs(&before), "{what}");
            broken += usize::from(*held.data() != before);
        }
    }
    assert!(broken > 0);
}

/// On the drawing an outline is what its feature makes there, point for point: after a turn, and when a file lists it from another point.
#[test]
fn a_loose_outline_is_numbered_as_its_feature_makes_it() {
    let exact = |d: &ProjectData, what: &str| {
        for g in d.groups.iter().filter(|g| g.linked.is_some()) {
            let own = d.loops.iter().filter(|l| l.grp == Some(g.id));
            let own: Vec<Vec<i64>> = own.map(|l| l.pts.clone()).collect();
            let made = g.linked.as_ref().unwrap().contours(d).unwrap();
            let made: Vec<Vec<i64>> = (made.into_iter())
                .map(|p| p.into_iter().flatten().collect())
                .collect();
            assert!(own == made, "{what}");
        }
    };
    for (name, d) in features() {
        let mut turned = doc(&d);
        let all = whole(&d);
        modify::rotate(&mut turned, &all, [100.0, 100.0], 90.0).unwrap();
        exact(turned.data(), name);
        let mut file = doc(&d).file().clone();
        let results: Vec<_> = d.groups.iter().map(|g| Some(g.id)).collect();
        for l in file
            .data
            .loops
            .iter_mut()
            .filter(|l| l.grp.is_some() && results.contains(&l.grp))
        {
            l.pts.rotate_left(2);
        }
        let back = load_project_with_report(&save_project(&file).unwrap())
            .unwrap()
            .0;
        assert!(back.data == d, "{name}: opened");
        assert!(*Document::new(file, String::new()).data() == d, "{name}");
    }
}

/// An undo of the drawing alone never leaves a result in a group behind its sources.
#[test]
fn a_drawing_undo_does_not_strand_a_plug_in_a_group() {
    let d = inlay(true, true);
    let mut held = doc(&d);
    group(&mut held, &whole(&d));
    // the source moves on the drawing side, then the pocket stops cutting it
    let settled = |doc: &Document| {
        let d = doc.data();
        let mut again = Document::new(doc.file().clone(), String::new());
        edit(&mut again, |d| d.notes.push('.'));
        assert_eq!(again.data().parts, d.parts, "a refresh changes nothing");
    };
    edit(&mut held, |d| change_source(d, id(1)));
    settled(&held);
    edit(&mut held, |d| d.ops[1].p.layers.clear());
    settled(&held);
    for _ in 0..4 {
        for scope in [Scope::Drawing, Scope::All] {
            let _ = held.undo(scope);
            settled(&held);
        }
    }
    for _ in 0..4 {
        for scope in [Scope::Drawing, Scope::All] {
            let _ = held.redo(scope);
            settled(&held);
        }
    }
}

/// Undoing the deletion of a group brings a feature back into a project that has none: not when the plug would be out of date.
#[test]
fn a_group_does_not_come_back_with_an_outdated_plug() {
    let d = inlay(true, true);
    let mut held = doc(&d);
    let top = group(&mut held, &whole(&d));
    edit(&mut held, |d| {
        parts::delete_instances(d, &[top].into_iter().collect());
    });
    edit(&mut held, |d| d.ops[1].p.layers.clear());
    let before = held.data().clone();
    assert!(held.undo(Scope::Drawing).is_none());
    assert_eq!(*held.data(), before);
    held.undo(Scope::All).unwrap();
    held.undo(Scope::All).unwrap();
    cut_the_same(held.data(), &d, "undone in order");
}

/// The windows ask which operations cut a shape, and what may be done to it, in the group that holds it. The numbers of groups are
/// their own in each.
#[test]
fn a_shape_is_looked_up_in_the_group_that_holds_it() {
    let d = inlay(true, true);
    let mut held = doc(&d);
    group(&mut held, &whole(&d));
    // a loose shape in a group with the plug's number is no plug, and neither is one in another group's definition
    edit(&mut held, |d| {
        let grp = d.parts[0].groups[0].id;
        let l = d.loops.iter_mut().find(|l| l.id == id(9)).unwrap();
        (l.grp, l.lay) = (Some(grp), Some(LayerId::from_wire(4)));
        let named = ShapeGroup {
            name: "Text".into(),
            linked: None,
            ..d.parts[0].groups[0].clone()
        };
        d.groups.push(named);
    });
    let d = held.data();
    let pocket = &d.ops[1];
    let plug = |l: &&LoopData| l.grp.is_some();
    let own = d.parts[0].loops.iter().find(plug).unwrap();
    let loose = d.loops.iter().find(plug).unwrap();
    assert_eq!(own.grp, loose.grp);
    assert!(!d.op_cuts(pocket, own) && d.op_cuts(pocket, loose));
    assert!(why::reshape(d, own).is_some() && why::reshape(d, loose).is_none());
    let source = d.parts[0].loops.iter().find(|l| l.grp.is_none()).unwrap();
    assert!(d.op_cuts(pocket, source) && why::reshape(d, source).is_none());
}
