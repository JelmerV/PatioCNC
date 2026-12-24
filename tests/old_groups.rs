//! compat(L-PROJ-05): the groups of older versions become Parts when a project opens (`persistence::compat`, plan step GL3b). The
//! program stays the same byte for byte, nothing the file holds is lost, and a group for which that is not possible stays as it was
//! and is named in the load report.
mod speed;

use super::cache::golden_machine;
use super::group_order::{grid, program, sequence, shape_kinds, Rng};
use patiocnc_core::commands::scripted;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::{validate_and_normalize, Note};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
use patiocnc_core::{
    expand, load_project_with_report, machines, nesting, objects, parts, save_project, shapes,
};
use std::collections::{BTreeMap, BTreeSet};

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

fn file(d: ProjectData) -> ProjectFile {
    let mut f = shapes::blank_project();
    f.data = d;
    f
}

/// Opens `d` from a file. Saving and opening it again changes nothing any more, nor does making it a document.
fn open(d: &ProjectData) -> (ProjectData, Vec<Note>) {
    let (f, notes) = load_project_with_report(&save_project(&file(d.clone())).unwrap()).unwrap();
    let text = save_project(&f).unwrap();
    let (again, repeated) = load_project_with_report(&text).unwrap();
    assert_eq!(again.data, f.data);
    assert_eq!(save_project(&again).unwrap(), text);
    let left = |n: &Vec<Note>| -> Vec<Note> {
        let old = |n: &&Note| matches!(n, Note::OldGroups(_));
        n.iter().filter(old).cloned().collect()
    };
    assert_eq!(repeated, left(&notes));
    let doc = Document::new(f.clone(), String::new());
    assert_eq!(*doc.data(), f.data);
    (f.data, notes)
}

fn mark(d: &mut ProjectData, ug: i64, ids: &[u64]) {
    for l in d.loops.iter_mut().filter(|l| ids.contains(&l.id.get())) {
        l.ug = Some(ug);
    }
}

fn same_program(a: &ProjectData, b: &ProjectData, what: &str) {
    for units in [Units::Metric, Units::Imperial] {
        assert!(
            program(a, units) == program(b, units),
            "{what} {units:?}: the program changed"
        );
    }
}

/// The shapes directly in the Parts of the instances that have `flag`.
fn holds(d: &ProjectData, flag: impl Fn(&PartInstance) -> bool) -> BTreeSet<ObjectId> {
    let all = (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children));
    let parts: BTreeSet<ObjectId> = all.filter(|i| flag(i)).map(|i| i.part).collect();
    (d.parts.iter().filter(|p| parts.contains(&p.id)))
        .flat_map(|p| p.loops.iter().map(|l| l.id))
        .collect()
}

/// The shapes locked by themselves or by the instance that holds them.
fn protected(d: &ProjectData) -> BTreeSet<ObjectId> {
    let own = (d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops))).filter(|l| l.lock);
    own.map(|l| l.id).chain(holds(d, |i| i.lock)).collect()
}

/// Every shape of the file by id, without where it is, what marks its group and its lock (`protected`). It is hidden when an
/// instance of its Part is.
fn kept(d: &ProjectData) -> BTreeMap<ObjectId, LoopData> {
    let hidden = holds(d, |i| i.hide);
    let inner = d.parts.iter().flat_map(|p| &p.loops);
    (d.loops.iter().chain(inner))
        .map(|l| {
            let mut l = l.clone();
            l.hide |= hidden.contains(&l.id);
            l.lock = false;
            (l.grp, l.ug, l.arr, l.start, l.cv) = (None, None, None, None, None);
            l.pts.clear();
            (l.id, l)
        })
        .collect()
}

fn tabs(d: &ProjectData) -> usize {
    let own: usize = (d.ops.iter().flat_map(|o| &o.p.tab_pts))
        .map(Vec::len)
        .sum();
    own + d.parts.iter().map(|p| p.tabs.len()).sum::<usize>()
}

#[test]
fn every_operation_kind_keeps_its_program() {
    for kind in shape_kinds() {
        let plain = grid(kind);
        // the program does not depend on the marks
        let units = [Units::Metric, Units::Imperial];
        let was = units.map(|u| program(&plain, u));
        assert!(was.iter().all(|p| p.as_ref().unwrap().0.contains("G1 ")));
        for groups in [
            vec![vec![1, 5]],
            vec![vec![2, 4, 6], vec![1, 9]],
            vec![vec![1, 4, 7], vec![2, 5, 9], vec![3, 8]],
        ] {
            let mut d = plain.clone();
            for (k, g) in groups.iter().enumerate() {
                mark(&mut d, 5 + k as i64, g);
            }
            let (new, notes) = open(&d);
            assert_eq!(notes, [], "{kind:?} {groups:?}");
            assert_eq!(new.parts.len(), groups.len());
            assert!(new.loops.iter().all(|l| l.ug.is_none()));
            assert_eq!(sequence(&new), sequence(&d), "{kind:?} {groups:?}");
            assert_eq!(kept(&new), kept(&d));
            assert!(
                was == units.map(|u| program(&new, u)),
                "{kind:?} {groups:?}"
            );
        }
    }
}

#[test]
fn every_checked_in_project_keeps_its_program() {
    let mut converted = 0;
    for dir in [
        "tests/data",
        "tests/fixtures/old-project",
        "tests/fixtures/putiacnc",
        "examples/projects",
    ] {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok((mut f, notes)) = load_project_with_report(&text) else {
                continue;
            };
            let at = path.display();
            assert!(
                !notes.iter().any(|n| matches!(n, Note::OldGroups(_))),
                "{at}"
            );
            // the same file without the rule
            let mut raw: ProjectFile = serde_json::from_str(&text).unwrap();
            validate_and_normalize(&mut raw.data);
            assert_eq!(kept(&f.data), kept(&raw.data), "{at}");
            assert_eq!(sequence(&f.data), sequence(&raw.data), "{at}");
            if raw.data.loops.iter().all(|l| l.ug.is_none()) {
                assert_eq!(f.data.parts, raw.data.parts, "{at}");
                continue;
            }
            converted += 1;
            assert!(!f.data.parts.is_empty(), "{at}");
            for d in [&mut f.data, &mut raw.data] {
                let post = d.machine.as_ref().and_then(|m| m.post.clone());
                if post.unwrap_or_default().is_empty() {
                    // a project from before 0.8 does not export until its machine is chosen again
                    machines::apply_to_project(d, &golden_machine());
                }
            }
            assert!(program(&raw.data, Units::Metric).unwrap().0.contains("G1 "));
            same_program(&raw.data, &f.data, &at.to_string());
        }
    }
    assert_eq!(converted, 2, "the fixtures with old groups");
}

/// Everything at once: groups in each other's way, starts and tabs at half digits, eyes, locks, layers, live arrays that mirror,
/// texts, import groups, groups inside Parts placed once or more. Whatever is converted, the program stays and nothing is lost.
#[test]
fn random_projects_keep_their_program_and_lose_nothing() {
    let (mut converted, mut left, mut nested, mut arrays) = (0, 0, 0, 0);
    for seed in 0..400 {
        let mut rng = Rng(seed);
        let mut d = grid(if seed % 2 == 0 {
            OpKind::Outside
        } else {
            OpKind::Online
        });
        let op = d.ops[0].id;
        d.ops[0].p.tabs = seed % 5 != 0;
        d.ops[0].p.depth = d.stock.t;
        d.layers = vec![Layer {
            id: LayerId::from_wire(4),
            name: "Other".into(),
            color: String::new(),
            hidden: rng.below(2) == 0,
            locked: rng.below(2) == 0,
        }];
        let mut anchored = vec![];
        for i in 0..9 {
            let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
            let (w, h) = (
                24.0 + rng.below(1000) as f64 / 1000.0,
                24.0 + rng.below(1000) as f64 / 1000.0,
            );
            let mut l = shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op));
            l.id = id(i as u64 + 1);
            // starts and tabs seldom land on the same bit in the cells of an array: some projects have none
            let bare = seed % 4 == 1;
            l.start = shapes::fraction_at(&l, [x + w / 2.0, y])
                .map(|(f, _)| f)
                .filter(|_| !bare);
            l.hide = rng.below(4) == 0;
            l.lock = rng.below(4) == 0;
            l.lay = (rng.below(4) == 0).then_some(LayerId::from_wire(4));
            l.name = ["", "", "Edge"][rng.below(3)].into();
            d.loops[i] = l;
            if rng.below(2) == 0 && !bare {
                anchored.extend(shapes::tab_anchor(
                    &d.loops,
                    d.loops[i].id,
                    [x + w, y + h / 2.0],
                ));
            }
        }
        d.ops[0].p.tab_pts = Some(anchored);
        if rng.below(3) == 0 {
            d.arrays = vec![GridArray {
                id: 1,
                cols: 2,
                rows: 2,
                sx: 200.0 + rng.below(1000) as f64 / 1000.0,
                sy: 200.0,
                mir_col_x: rng.below(2) == 0,
                mir_row_y: rng.below(2) == 0,
                ..GridArray::default()
            }];
        }
        // some shapes go into a Part that keeps its old groups
        let in_part = rng.below(3);
        if in_part > 0 {
            for l in &mut d.loops {
                l.lock = false;
                l.lay = None;
            }
            let sel: Selection = (1..=9).filter(|_| rng.below(2) == 0).map(id).collect();
            if let Some(i) = parts::make_part(&mut d, &sel, "Old part") {
                if in_part == 2 {
                    let j = parts::duplicate_instance(&mut d, i, 300.0, 0.0).unwrap();
                    let turned: Selection = [j].into_iter().collect();
                    parts::rotate_instances(&mut d, &turned, [0.0, 0.0], 30.0);
                }
            }
        }
        d.groups = vec![ShapeGroup {
            id: 1,
            name: "drawing.svg".into(),
            locked: false,
            text: None,
            linked: None,
            generated: None,
        }];
        let array = d.arrays.first().map(|g| g.id);
        for l in &mut d.loops {
            l.ug = [None, Some(3), Some(8)][rng.below(3)];
            l.grp = (rng.below(3) == 0).then_some(1);
            l.arr = array.filter(|_| l.ug == Some(3));
        }
        for l in d.parts.iter_mut().flat_map(|p| &mut p.loops) {
            l.ug = [None, Some(3)][rng.below(2)];
        }
        validate_and_normalize(&mut d);
        let (new, notes) = open(&d);
        let what = format!("seed {seed}");
        same_program(&d, &new, &what);
        assert_eq!(kept(&new), kept(&d), "{what}");
        assert!(protected(&new).is_superset(&protected(&d)), "{what}");
        assert_eq!(tabs(&new), tabs(&d), "{what}");
        assert_eq!(new.arrays, d.arrays, "{what}");
        assert!(new.groups.is_empty());
        let marks = |d: &ProjectData| -> usize {
            let count = |v: &[LoopData]| {
                let ugs: BTreeSet<i64> = v.iter().filter_map(|l| l.ug).collect();
                ugs.len()
            };
            count(&d.loops) + d.parts.iter().map(|p| count(&p.loops)).sum::<usize>()
        };
        let named = (notes.iter())
            .map(|n| match n {
                Note::OldGroups(names) => names.len(),
                _ => 0,
            })
            .sum::<usize>();
        assert_eq!(marks(&new), named, "{what}: every group left is reported");
        converted += marks(&d) - marks(&new);
        left += named;
        nested += usize::from(nesting::is_nested(&new));
        arrays += usize::from(new.instances.iter().any(|i| i.arr.is_some()));
    }
    // the cases this is about do occur
    assert!(converted > 300, "{converted} converted, {left} left");
    assert!(
        left > 10 && nested > 40 && arrays > 10,
        "{left} left, {nested} nested, {arrays} on an array"
    );
}

/// A grouped SVG import keeps its curves, whose coordinates are on no grid: it converts, to the same program.
#[test]
fn grouped_svg_imports_convert_with_their_curves() {
    let crafted = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 170.079 113.386">
        <rect x="10.1" y="12.3" width="40.7" height="30.9"/><rect x="70.3" y="12.3" width="40.7" height="30.9"/>
        <path d="M20.3 60.1C40.7 50.3 60.9 100.7 90.1 70.3S130 60 140.7 100.1L30.3 99.9Z"/><circle cx="140.1" cy="30.7" r="11.3"/></svg>"#;
    let mut files = vec![("crafted".to_string(), crafted.to_string())];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/brand");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().into_string().unwrap();
        if name.starts_with("patiocnc-document") && name.ends_with(".svg") {
            files.push((name, std::fs::read_to_string(e.path()).unwrap()));
        }
    }
    let (mut native, mut stayed) = (0, 0);
    for (name, svg) in files {
        for (kind, starts) in [
            (OpKind::Online, false),
            (OpKind::Pocket, false),
            (OpKind::Outside, true),
        ] {
            let mut d = grid(kind);
            let op = d.ops[0].id;
            let mut made = patiocnc_core::svg::import_with(svg.as_bytes(), true)
                .unwrap()
                .loops;
            for (l, k) in made.iter_mut().zip(20..) {
                (l.id, l.ug) = (id(k), Some(3));
                l.set_operation(Some(op));
                l.start = starts.then_some(0.37);
            }
            native += made.iter().filter(|l| l.is_native()).count();
            d.loops = made;
            d.sid = 900;
            validate_and_normalize(&mut d);
            let (new, notes) = open(&d);
            let what = format!("{name} {kind:?}");
            if starts && !notes.is_empty() {
                // a start point somewhere on a curve cannot always be placed to the last bit: then the group stays as it was
                assert_eq!(notes, [Note::OldGroups(vec!["Group 1".into()])], "{what}");
                assert!(new.parts.is_empty(), "{what}");
                same_program(&d, &new, &what);
                stayed += 1;
                continue;
            }
            assert_eq!(notes, [], "{what}");
            assert!(new.loops.is_empty() && new.parts.len() == 1, "{what}");
            // the fraction of a start may differ in its last bit, the program not
            assert!(starts || sequence(&new) == sequence(&d), "{what}");
            same_program(&d, &new, &what);
        }
    }
    println!("{native} curves, {stayed} groups with starts stayed");
    assert!(native > 10, "{native} curves");
}

#[test]
fn a_group_keeps_its_name_eye_and_lock() {
    let mut d = grid(OpKind::Online);
    mark(&mut d, 1, &[1, 2]);
    mark(&mut d, 2, &[3, 4]);
    mark(&mut d, 3, &[5, 6]);
    mark(&mut d, 4, &[7, 8]);
    d.loops[2].name = " Handle ".into();
    for i in [2, 3, 4] {
        d.loops[i].hide = true;
    }
    d.loops[0].lock = true;
    d.layers = vec![Layer {
        id: LayerId::from_wire(4),
        name: "Fixed".into(),
        color: String::new(),
        hidden: false,
        locked: true,
    }];
    d.loops[6].lay = Some(LayerId::from_wire(4));
    let rows = |d: &ProjectData| -> Vec<String> {
        (patiocnc_core::objects::rows(d).into_iter())
            .filter(|r| r.shapes.len() > 1 || r.instance)
            .map(|r| r.label)
            .collect()
    };
    let (new, notes) = open(&d);
    assert_eq!(notes, []);
    assert_eq!(rows(&new), rows(&d));
    assert_eq!(rows(&new), ["Group 1", "Handle", "Group 3", "Group 4"]);
    let hide: Vec<bool> = new.instances.iter().map(|i| i.hide).collect();
    let lock: Vec<bool> = new.instances.iter().map(|i| i.lock).collect();
    assert_eq!(
        hide,
        [false, true, false, false],
        "hidden when all of it is"
    );
    assert_eq!(
        lock,
        [true, false, false, true],
        "locked when some of it is, by the layer too"
    );
    assert!(new.parts[0].loops[0].lock);
    assert!(new.parts[2].loops[0].hide);
    // an eye is never on both
    assert!(new.parts[1].loops.iter().all(|l| !l.hide));
    let shown = |d: &ProjectData| {
        d.loops.iter().filter(|l| !d.shape_hidden(l)).count() + expand::for_display(d).shapes.len()
    };
    assert_eq!(shown(&new), shown(&d));
    same_program(&d, &new, "hidden shapes are cut");
}

fn group(n: i64, name: &str) -> ShapeGroup {
    ShapeGroup {
        id: n,
        name: name.into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    }
}

fn text(n: i64, follows: Option<u64>) -> ShapeGroup {
    let spec = serde_json::json!({
        "content": "Hi", "font": "Hack", "size": 5.0, "spacing": 0.0, "align": "Left",
        "flow": "Shape", "path_src": follows, "path": [[1.0, 2.0], [30.0, 2.0]]
    });
    ShapeGroup {
        text: Some(serde_json::from_value(spec).unwrap()),
        ..group(n, "Text: Hi")
    }
}

#[test]
fn import_groups_go_and_their_lock_stays() {
    let mut d = grid(OpKind::Online);
    d.groups = vec![group(1, "a.svg"), group(2, "b.svg"), text(3, None)];
    d.groups[1].locked = true;
    for (l, g) in d.loops.iter_mut().zip([1, 1, 2, 2, 3, 3]) {
        l.grp = Some(g);
    }
    // one in a Part
    let i = parts::make_part(&mut d, &[id(1)].into_iter().collect(), "Part").unwrap();
    let part = parts::instance(&d, i).unwrap().part;
    let p = d.parts.iter_mut().find(|p| p.id == part).unwrap();
    assert_eq!(p.groups.len(), 1);
    p.groups[0].locked = true;
    let (new, notes) = open(&d);
    assert_eq!(notes, []);
    assert_eq!(new.groups, [text(3, None)]);
    let locked = |l: &LoopData| l.lock;
    let ids = |v: &[LoopData]| -> Vec<u64> {
        v.iter().filter(|l| locked(l)).map(|l| l.id.get()).collect()
    };
    assert_eq!(ids(&new.loops), [3, 4]);
    assert_eq!(ids(&new.parts[0].loops), [1]);
    assert!(new.parts[0].groups.is_empty());
    let grp: Vec<Option<i64>> = new.loops.iter().map(|l| l.grp).collect();
    assert_eq!(grp[..5], [None, None, None, Some(3), Some(3)]);
    same_program(&d, &new, "import groups");
}

/// The names of the groups that were left, when `d` opens with nothing else to say.
fn left(d: &ProjectData) -> Vec<String> {
    let (new, notes) = open(d);
    assert_eq!(kept(&new), kept(d));
    assert_eq!(tabs(&new), tabs(d));
    same_program(d, &new, "left");
    match notes.as_slice() {
        [] => vec![],
        [Note::OldGroups(names)] => names.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_belongs_together_is_not_taken_apart() {
    let mut base = grid(OpKind::Online);
    mark(&mut base, 1, &[1, 2]);
    mark(&mut base, 2, &[3, 4]);
    let with = |groups: Vec<ShapeGroup>, of: &[(u64, i64)]| {
        let mut d = base.clone();
        d.groups = groups;
        for (l, g) in of {
            d.loops.iter_mut().find(|x| x.id == id(*l)).unwrap().grp = Some(*g);
        }
        d
    };
    let none: [&str; 0] = [];
    assert_eq!(left(&base), none);
    // a text whole in the group goes along; one with a letter outside does not
    let whole = with(vec![text(7, None)], &[(1, 7), (2, 7)]);
    assert_eq!(left(&whole), none);
    let new = open(&whole).0;
    assert_eq!(new.parts[0].name, "Text: Hi");
    assert_eq!(new.parts[0].groups.len(), 1);
    assert!(new.groups.is_empty());
    assert_eq!(
        left(&with(vec![text(7, None)], &[(1, 7), (5, 7)])),
        ["Group 1"]
    );
    // a text along a shape, with it, without it, and the shape without the text
    let along = with(vec![text(7, Some(2))], &[(1, 7)]);
    assert_eq!(left(&along), none);
    let p = &open(&along).0.parts[0];
    let spec = p.groups[0].text.as_ref().unwrap();
    assert_eq!(spec.path_src, Some(id(2)));
    assert_eq!(left(&with(vec![text(7, Some(5))], &[(1, 7)])), ["Group 1"]);
    assert_eq!(left(&with(vec![text(7, Some(3))], &[(6, 7)])), ["Group 2"]);
    // a text without letters names its shape too
    assert_eq!(left(&with(vec![text(7, Some(3))], &[])), ["Group 2"]);
    let split = with(vec![text(7, Some(3))], &[(6, 7)]);
    assert_eq!(open(&split).0.parts[0].loops[0].id, id(1));
    assert_eq!(
        left(&with(vec![text(7, Some(3))], &[(1, 7)])),
        ["Group 1", "Group 2"]
    );
    // a relief made from a shape
    let mut relief = group(7, "Relief");
    relief.generated = Some(Generated::ReliefShapes(
        serde_json::from_value(serde_json::json!({
            "v": 1, "sources": [{"shape": 4, "height": 3.0, "profile": "flat"}]
        }))
        .unwrap(),
    ));
    let d = with(vec![relief.clone()], &[]);
    // the one that is left keeps its number, in the object list too: "Group 1" is a Part now
    assert_eq!(left(&d), ["Group 2"]);
    let labels: Vec<String> = (patiocnc_core::objects::rows(&open(&d).0).into_iter())
        .filter(|r| r.shapes.len() > 1 || r.instance)
        .map(|r| r.label)
        .collect();
    assert_eq!(labels, ["Group 2", "Group 1"]);
    assert_eq!(open(&d).0.groups, [relief]);
    assert_eq!(
        open(&d).0.loops.iter().filter(|l| l.ug == Some(2)).count(),
        2
    );
}

#[test]
fn a_box_goes_whole_or_stays() {
    let mut d = grid(OpKind::Online);
    let mut made = group(7, "Box");
    made.generated = Some(Generated::Box(
        serde_json::from_value(serde_json::json!({
            "v": 1, "settings": {}, "plates": [
                {"panel": 0, "outline": 1}, {"panel": 1, "outline": 2}
            ]
        }))
        .unwrap(),
    ));
    d.groups = vec![made.clone()];
    d.loops[0].grp = Some(7);
    d.loops[1].grp = Some(7);
    mark(&mut d, 1, &[1, 2, 3]);
    assert!(left(&d).is_empty());
    assert_eq!(open(&d).0.parts[0].groups, [made.clone()]);
    d.loops[1].ug = None;
    assert_eq!(left(&d), ["Group 1"]);
    assert_eq!(open(&d).0.groups, [made]);
}

#[test]
fn a_linked_feature_goes_into_a_group_with_its_sources_or_stays() {
    let mut d = grid(OpKind::Online);
    let offset = LinkedOffset {
        source: id(1),
        distance_mm: 3.0,
        side: OffsetSide::Outside,
    };
    let made = shapes::linked::put(&mut d, None, Feature::Offset { offset }, None).unwrap();
    let result = made.first().unwrap().get();
    let op = d.ops[0].id;
    let cut = (d.loops.iter_mut()).find(|l| l.id.get() == result);
    cut.unwrap().add_operation(op);
    for (members, count) in [
        (vec![1, 2], 1),
        (vec![result, 2], 1),
        (vec![1, result], 0),
        (vec![1, 2, result], 0),
        (vec![2, 3], 0),
    ] {
        let mut d = d.clone();
        mark(&mut d, 1, &members);
        assert_eq!(left(&d).len(), count, "{members:?}");
        let new = open(&d).0;
        let groups: Vec<_> = (new.groups.iter())
            .chain(new.parts.iter().flat_map(|p| &p.groups))
            .cloned()
            .collect();
        assert_eq!(groups, d.groups, "still linked");
        assert_eq!(
            new.groups.is_empty(),
            members.contains(&result) && count == 0
        );
        assert!(program(&new, Units::Metric).is_ok(), "and still cut");
        same_program(&d, &new, &format!("{members:?}"));
    }
}

fn arrayed(kind: OpKind, members: &[u64]) -> ProjectData {
    let mut d = grid(kind);
    d.arrays = vec![GridArray {
        id: 6,
        cols: 3,
        rows: 2,
        sx: 200.0,
        sy: 200.0,
        ..GridArray::default()
    }];
    for l in d.loops.iter_mut().filter(|l| members.contains(&l.id.get())) {
        l.arr = Some(6);
    }
    d
}

#[test]
fn a_live_array_follows_its_group() {
    // shapes 1 and 5 are the originals; a group of both is one original
    let mut d = arrayed(OpKind::Online, &[1, 5]);
    mark(&mut d, 1, &[1, 5]);
    assert!(left(&d).is_empty());
    let (new, _) = open(&d);
    assert_eq!(new.arrays, d.arrays);
    assert_eq!(new.instances[0].arr, Some(6));
    assert_eq!(sequence(&new), sequence(&d));
    assert_eq!(expand::cutting(&new).loops.len(), 9 + 5 * 2);
    // only some of the group's shapes are repeated: as an original the instance would repeat all of them
    let mut d = arrayed(OpKind::Online, &[1, 5]);
    mark(&mut d, 1, &[1, 5, 6]);
    assert_eq!(left(&d), ["Group 1"]);
    // more than the comparison may cost: opened as it is
    let mut d = arrayed(OpKind::Online, &[1, 5]);
    (d.arrays[0].cols, d.arrays[0].rows) = (100, 100);
    d.arrays.push(GridArray {
        id: 7,
        ..d.arrays[0].clone()
    });
    for k in 10..40 {
        let mut l = d.loops[0].clone();
        (l.id, l.arr) = (id(k), Some(7));
        d.loops.push(l);
    }
    mark(&mut d, 1, &[1, 5]);
    let (f, notes) = load_project_with_report(&save_project(&file(d.clone())).unwrap()).unwrap();
    assert_eq!(notes, [Note::OldGroups(vec!["Group 1".into()])]);
    assert_eq!(f.data.loops, d.loops);
}

#[test]
fn an_inlay_is_refused_after_opening_when_it_was_before() {
    for kind in [OpKind::Inlay, OpKind::Plug] {
        let mut d = arrayed(kind, &[1, 5]);
        mark(&mut d, 1, &[1, 5]);
        let refused = program(&d, Units::Metric).unwrap_err();
        assert_eq!(left(&d), ["Group 1"]);
        assert_eq!(
            program(&open(&d).0, Units::Metric).unwrap_err(),
            refused,
            "{kind:?}"
        );
        // the same by layer
        let mut d = arrayed(kind, &[1, 5]);
        mark(&mut d, 1, &[1, 5]);
        d.ops[0].p.layers = vec![LayerId::FIRST];
        d.loops.iter_mut().for_each(|l| l.ops.clear());
        assert_eq!(left(&d), ["Group 1"]);
        // an array of one cell repeats nothing
        let mut d = arrayed(kind, &[1, 5]);
        (d.arrays[0].cols, d.arrays[0].rows) = (1, 1);
        mark(&mut d, 1, &[1, 5]);
        assert!(program(&d, Units::Metric).is_ok());
        assert!(left(&d).is_empty());
    }
}

/// Shapes 1 to 6 in a Part, those in `members` still marked as a group there.
fn in_part(members: &[u64], copies: usize) -> ProjectData {
    let mut d = grid(OpKind::Online);
    let i = parts::make_part(&mut d, &(1..=6).map(id).collect(), "Panel").unwrap();
    for k in 1..copies {
        let at = 300.0 * k as f64;
        let j = parts::duplicate_instance(&mut d, i, at, 0.0).unwrap();
        let turned: Selection = [j].into_iter().collect();
        parts::rotate_instances(&mut d, &turned, [at, 0.0], 33.3);
        parts::mirror_instances(&mut d, &turned, true);
    }
    for l in &mut d.parts[0].loops {
        l.ug = members.contains(&l.id.get()).then_some(1);
    }
    d
}

#[test]
fn a_group_in_a_part_becomes_a_group_inside_it() {
    let version = |d: &ProjectData| {
        let text = save_project(&file(open(d).0)).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()["v"].clone()
    };
    // all of the Part: it is the group already, and the file stays readable for older versions
    let d = in_part(&[1, 2, 3, 4, 5, 6], 2);
    assert!(left(&d).is_empty());
    let new = open(&d).0;
    assert_eq!((new.parts.len(), version(&d)), (1, 2.into()));
    assert!(new.parts[0].loops.iter().all(|l| l.ug.is_none()));
    // some of it, in between the others: the key keeps the order of a Part that is placed once
    let d = in_part(&[2, 4], 1);
    assert!(left(&d).is_empty());
    let new = open(&d).0;
    assert_eq!((new.parts.len(), version(&d)), (2, 4.into()));
    assert_eq!(new.parts[0].children.len(), 1);
    assert_eq!(sequence(&new), sequence(&d));
    // the key has no words for a second copy, whose order would change: left, unless they are the last anyway
    assert_eq!(left(&in_part(&[2, 4], 2)), ["Group 1"]);
    let d = in_part(&[5, 6], 3);
    assert!(left(&d).is_empty());
    assert_eq!(open(&d).0.parts[0].children.len(), 1);
    assert_eq!(sequence(&open(&d).0), sequence(&d));
}

#[test]
fn tabs_that_are_off_or_on_no_outline_are_not_lost() {
    let mut d = grid(OpKind::Outside);
    let op = d.ops[0].id;
    let mut line = shapes::new_poly(&[[5.0, 5.0], [20.0, 9.0]], false, Some(op)).unwrap();
    line.id = id(20);
    d.loops.push(line);
    d.ops[0].p.tabs = false;
    let tab = |s: u64| TabPt {
        s: id(s),
        u: 0.5,
        v: 0.0,
    };
    d.ops[0].p.tab_pts = Some(vec![tab(1), tab(20), tab(3)]);
    mark(&mut d, 1, &[1, 20]);
    validate_and_normalize(&mut d);
    assert_eq!(tabs(&d), 3);
    assert!(left(&d).is_empty());
    let mut new = open(&d).0;
    assert_eq!(new.parts[0].tabs.len(), 2);
    for d in [&mut d, &mut new] {
        d.ops[0].p.tabs = true;
    }
    same_program(&d, &new, "tabs switched on later");
}

/// Tabs the loader could not read become evenly spaced ones (L-PROJ-03) before the readable ones move into a Part: the other way
/// round an operation with both would lose the manual tabs its groups have.
#[test]
fn old_tab_anchors_beside_readable_ones() {
    let mut d = grid(OpKind::Outside);
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_pts = Some(vec![TabPt {
        s: id(1),
        u: 0.5,
        v: 0.0,
    }]);
    let mut v = serde_json::to_value(file(d.clone())).unwrap();
    let list = v["data"]["ops"][0]["p"]["tabPts"].as_array_mut().unwrap();
    list.push(serde_json::json!({"l": 3, "u": 0.5, "v": 0.0}));
    let without = load_project_with_report(&v.to_string()).unwrap().0.data;
    assert_eq!(tabs(&without), 1);
    v["data"]["loops"][0]["ug"] = 1.into();
    let (f, notes) = load_project_with_report(&v.to_string()).unwrap();
    assert!(matches!(notes.as_slice(), [Note::OldTabs(_)]));
    assert_eq!(f.data.parts.len(), 1);
    same_program(&without, &f.data, "mixed anchors");
}

#[test]
fn undo_right_after_opening_gives_the_opened_project_back() {
    let mut d = grid(OpKind::Online);
    mark(&mut d, 1, &[2, 4]);
    mark(&mut d, 2, &[1, 9]);
    let text = save_project(&file(d.clone())).unwrap();
    let mut doc = Document::new(
        load_project_with_report(&text).unwrap().0,
        "old.patio".into(),
    );
    let opened = doc.data().clone();
    assert!(!doc.dirty());
    assert!(doc.undo(Scope::All).is_none(), "opening is not a step");
    assert_eq!(*doc.data(), opened);
    let i = opened.instances[0].id;
    scripted::run(&mut doc, None, |d| {
        parts::break_into_shapes(d, i);
    })
    .unwrap();
    assert_ne!(*doc.data(), opened);
    assert_eq!(sequence(doc.data()), sequence(&d));
    doc.undo(Scope::All).unwrap();
    // only the id counter stays where it is
    let mut back = doc.data().clone();
    back.sid = opened.sid;
    assert_eq!(back, opened);
    same_program(&d, doc.data(), "after undo");
}

#[test]
fn the_note_names_the_groups() {
    let names = |n: usize| (1..=n).map(|k| format!("Group {k}")).collect();
    let one = Note::OldGroups(names(1)).to_string();
    assert_eq!(one, "A group could not become a Part and stays as it was: Group 1. Converting it could change what is cut or separate shapes that belong together.");
    let many = Note::OldGroups(names(900)).to_string();
    assert!(many.starts_with(
        "900 groups could not become Parts and stay as they were: Group 1, Group 2, Group 3, Group 4, Group 5, …. "
    ));
}

/// Coordinates no drawing has: opened as they are, without a panic.
#[test]
fn hostile_coordinates_are_left_alone() {
    let mut d = grid(OpKind::Online);
    d.loops[0].pts = vec![i64::MAX, i64::MIN, 0, 0, i64::MIN, i64::MAX];
    mark(&mut d, 1, &[1, 2]);
    let text = serde_json::to_string(&file(d)).unwrap();
    let (f, notes) = load_project_with_report(&text).unwrap();
    assert_eq!(notes, [Note::OldGroups(vec!["Group 1".into()])]);
    assert!(f.data.parts.is_empty());
    let mut d = grid(OpKind::Online);
    d.loops[0].pts.clear();
    d.loops[1].start = Some(f64::MAX);
    mark(&mut d, 1, &[1, 2]);
    let text = serde_json::to_string(&file(d)).unwrap();
    load_project_with_report(&text).unwrap();
}

/// How many shapes the canvas draws.
fn drawn(d: &ProjectData) -> usize {
    let own = d.loops.iter().filter(|l| !d.shape_hidden(l)).count();
    own + expand::for_display(d).shapes.len()
}

/// What the eye of a row, and "Show all", do.
fn show(d: &mut ProjectData, all: bool) {
    let top = d.loops.iter().map(|l| l.id);
    let mut ids: Vec<ObjectId> = top.chain(d.instances.iter().map(|i| i.id)).collect();
    if !all {
        let hidden = |r: &patiocnc_core::objects::Row| r.hidden;
        let rows = patiocnc_core::objects::rows(d).into_iter().filter(hidden);
        ids = rows.flat_map(|r| r.shapes).collect();
    }
    objects::set_hidden(d, &ids, false);
}

#[test]
fn a_hidden_group_can_be_shown_again() {
    let mut d = grid(OpKind::Online);
    mark(&mut d, 1, &[1, 2, 3]);
    objects::set_hidden(&mut d, &[id(1), id(2), id(3)], true);
    let (new, notes) = open(&d);
    assert_eq!(notes, []);
    assert_eq!((drawn(&d), drawn(&new)), (6, 6));
    assert_eq!(expand::cutting(&new).loops.len(), 9, "still cut");
    for all in [false, true] {
        let mut shown = new.clone();
        show(&mut shown, all);
        assert_eq!(drawn(&shown), 9);
        same_program(&d, &shown, "shown");
    }
    // breaking it up leaves what Ungroup left: hidden shapes, each with its own eye
    let mut broken = new.clone();
    parts::break_into_shapes(&mut broken, new.instances[0].id);
    assert_eq!(drawn(&broken), 6);
    show(&mut broken, true);
    assert_eq!(drawn(&broken), 9);
    // one of three hidden: the group is not, and the shape stays so
    d.loops[1].hide = false;
    d.loops[2].hide = false;
    let new = open(&d).0;
    assert!(!new.instances[0].hide && new.parts[0].loops[0].hide);
    assert_eq!(drawn(&new), 8);
}

#[test]
fn a_locked_group_can_be_unlocked_and_is_protected_until_then() {
    let locked = |d: &ProjectData| protected(d).len();
    let held = |d: &ProjectData| {
        let i: Selection = [d.instances[0].id].into_iter().collect();
        patiocnc_core::document::sel_locked_in(d, &i)
    };
    let unlocked = |d: &ProjectData| {
        let mut d = d.clone();
        let i = d.instances[0].id;
        assert!(objects::set_locked(&mut d, &[i], false));
        assert!(!held(&d));
        d
    };
    let mut d = grid(OpKind::Online);
    mark(&mut d, 1, &[1, 2, 3]);
    let plain = d.clone();
    objects::set_locked(&mut d, &[id(1), id(2), id(3)], true);
    // the same by the lock of an import group
    let mut import = plain.clone();
    import.groups = vec![group(7, "a.svg")];
    import.groups[0].locked = true;
    import.loops[..3].iter_mut().for_each(|l| l.grp = Some(7));
    for d in [&d, &import] {
        let new = open(d).0;
        assert!(held(&new));
        let mut free = unlocked(&new);
        assert_eq!(locked(&free), 0);
        parts::break_into_shapes(&mut free, new.instances[0].id);
        assert_eq!((free.loops.len(), locked(&free)), (9, 0));
        // broken up while it is locked, its shapes are, as after Ungroup
        let mut broken = new.clone();
        parts::break_into_shapes(&mut broken, new.instances[0].id);
        assert_eq!(locked(&broken), 3);
    }
    // by the layer only: no shape gets a lock, and the group cannot be moved
    let mut d = plain;
    d.layers = vec![Layer {
        id: LayerId::from_wire(4),
        name: "Fixed".into(),
        color: String::new(),
        hidden: false,
        locked: true,
    }];
    d.loops[..3]
        .iter_mut()
        .for_each(|l| l.lay = Some(LayerId::from_wire(4)));
    let new = open(&d).0;
    assert!(held(&new));
    // its row alone does not free it: the layer goes on holding it, as it held the old group
    let mut free = new.clone();
    assert!(objects::set_locked(
        &mut free,
        &[new.instances[0].id],
        false
    ));
    assert!(held(&free));
    free.layers[0].locked = false;
    assert!(!held(&free));
    assert_eq!(locked(&free), 0);
}

#[test]
fn one_locked_shape_keeps_its_group_in_place() {
    use patiocnc_core::document::sel_locked_in;
    let mut d = grid(OpKind::Online);
    mark(&mut d, 1, &[1, 2, 3]);
    d.loops[1].lock = true;
    let group: Selection = [1, 2, 3].into_iter().map(id).collect();
    assert!(sel_locked_in(&d, &group), "as an old group");
    let mut new = open(&d).0;
    let i = new.instances[0].id;
    let group: Selection = [i].into_iter().collect();
    assert!(sel_locked_in(&new, &group));
    let moved = |d: &ProjectData| {
        let mut to = d.clone();
        parts::translate_selection(&mut to, &group, 5.0, 0.0);
        to.instances[0].x - d.instances[0].x
    };
    assert_eq!(moved(&new), 0.0);
    // the row unlocks the group, and the one shape keeps its lock
    assert!(objects::set_locked(&mut new, &[i], false));
    assert!(!sel_locked_in(&new, &group));
    assert!((moved(&new) - 5.0).abs() < 1e-9);
    assert_eq!(protected(&new), BTreeSet::from([id(2)]));
    parts::break_into_shapes(&mut new, i);
    assert_eq!(protected(&new).len(), 1);
}

#[test]
fn a_hidden_and_locked_group_in_a_part_can_be_shown_and_unlocked() {
    let mut d = in_part(&[5, 6], 2);
    for l in d.parts[0].loops.iter_mut().filter(|l| l.ug.is_some()) {
        (l.hide, l.lock) = (true, true);
    }
    let mut new = open(&d).0;
    let child = new.parts[0].children[0].clone();
    assert!(child.hide && child.lock);
    assert!(new.parts[1].loops.iter().all(|l| !l.hide && !l.lock));
    assert_eq!((drawn(&d), drawn(&new)), (3 + 8, 3 + 8));
    // broken out, its shapes have their own eye
    let mut broken = new.clone();
    let top = new.instances[0].id;
    parts::break_into_shapes(&mut broken, top);
    assert_eq!(drawn(&broken), 3 + 8);
    show(&mut broken, true);
    assert_eq!(drawn(&broken), 3 + 8 + 2);
    assert!(objects::set_hidden(&mut new, &[child.id], false));
    assert!(objects::set_locked(&mut new, &[child.id], false));
    assert_eq!(drawn(&new), 3 + 12);
    assert_eq!(protected(&new).len(), 0);
}

/// A tab that a repeated cell would put a rounding error away keeps its group loose: nothing else differs in these.
#[test]
fn a_tab_that_moves_in_a_live_array_keeps_its_group() {
    let mut stayed = 0;
    for k in 0..40 {
        let mut d = arrayed(OpKind::Outside, &[1, 5]);
        (d.arrays[0].mir_col_x, d.arrays[0].mir_row_y) = (true, true);
        d.arrays[0].sx = 200.0 + f64::from(k) * 0.137;
        d.ops[0].p.tabs = true;
        let (w, h) = (24.0 + f64::from(k) * 0.061, 24.001 + f64::from(k) * 0.038);
        let mut l = shapes::new_rect([30.0, 30.0], [30.0 + w, 30.0 + h], 0.0, Some(d.ops[0].id));
        (l.id, l.arr) = (id(1), Some(6));
        d.loops[0] = l;
        mark(&mut d, 1, &[1, 5]);
        assert!(left(&d).is_empty(), "without a tab it converts");
        let tab = shapes::tab_anchor(&d.loops, id(1), [30.0 + w, 30.0 + h / 2.0]).unwrap();
        d.ops[0].p.tab_pts = Some(vec![tab]);
        stayed += left(&d).len();
    }
    assert!((1..40).contains(&stayed), "{stayed}");
}
