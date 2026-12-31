//! compat(L-PROJ-05): the groups of a PutiaCNC project (`ug`, made with its Ctrl+G) become groups when it opens (decision G22). No
//! shape, operation, tab or lock is lost and what is cut stays the same; a group that cannot be made comes in as loose shapes, with
//! one note for the file.
use super::group_cuts::{grid, keeps_program, program, shape_kinds, shapes_cut, Rng};
use patiocnc_core::commands::{groups, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::{validate_and_normalize, Note};
use patiocnc_core::selection::Selection;
use patiocnc_core::{load_project_with_report, parts, save_project, shapes};
use std::collections::{BTreeMap, BTreeSet};

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

/// The group number of each grouped shape, by its id.
type Marks = BTreeMap<u64, i64>;

fn marks(groups: &[&[u64]]) -> Marks {
    let numbered = groups.iter().zip(5..);
    numbered
        .flat_map(|(g, n)| g.iter().map(move |id| (*id, n)))
        .collect()
}

/// `d` as PutiaCNC would have written it, with these groups.
fn putia(d: &ProjectData, marks: &Marks) -> serde_json::Value {
    let file = ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut v = serde_json::to_value(file).unwrap();
    (v["app"], v["v"]) = ("putia-cnc".into(), 2.into());
    let data = v["data"].as_object_mut().unwrap();
    let mark = |loops: &mut serde_json::Value| {
        for l in loops.as_array_mut().into_iter().flatten() {
            if let Some(ug) = l["id"].as_u64().and_then(|id| marks.get(&id)) {
                l["ug"] = (*ug).into();
            }
        }
    };
    mark(&mut data["loops"]);
    for p in (data.get_mut("parts").and_then(|p| p.as_array_mut()))
        .into_iter()
        .flatten()
    {
        mark(&mut p["loops"]);
    }
    v
}

/// Opens it and returns how many groups stayed loose. Saved and opened again it is the same, with nothing to say.
fn open(d: &ProjectData, marks: &Marks) -> (ProjectData, usize) {
    let (f, notes) = load_project_with_report(&putia(d, marks).to_string()).unwrap();
    let text = save_project(&f).unwrap();
    let (again, repeated) = load_project_with_report(&text).unwrap();
    assert!(again.data == f.data && repeated.is_empty());
    let loose = match notes[..] {
        [] => 0,
        [Note::LooseGroups(n)] => n,
        _ => panic!("{notes:?}"),
    };
    (f.data, loose)
}

const UNITS: [Units; 2] = [Units::Metric, Units::Imperial];

fn same_program(a: &ProjectData, b: &ProjectData, what: &str) {
    for u in UNITS {
        assert!(program(a, u) == program(b, u), "{what} {u:?}");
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

/// Every shape by id, without where it is, what marks its group and its lock ([`protected`]).
fn kept(d: &ProjectData) -> BTreeMap<ObjectId, LoopData> {
    let hidden = holds(d, |i| i.hide);
    let inner = d.parts.iter().flat_map(|p| &p.loops);
    (d.loops.iter().chain(inner))
        .map(|l| {
            let mut l = l.clone();
            l.hide |= hidden.contains(&l.id);
            l.lock = false;
            (l.grp, l.arr, l.start) = (None, None, None);
            l.pts = Default::default();
            (l.id, l)
        })
        .collect()
}

fn tabs(d: &ProjectData) -> usize {
    let own = d.ops.iter().flat_map(|o| &o.p.tab_pts).map(Vec::len);
    own.sum::<usize>() + d.parts.iter().map(|p| p.tabs.len()).sum::<usize>()
}

/// What is cut, whatever the order: each outline with its operations.
fn cut(d: &ProjectData) -> Vec<(Vec<i64>, Vec<i64>)> {
    let e = patiocnc_core::expand::cutting(d);
    let ops = |l: &LoopData| l.ops.iter().map(|o| o.get()).collect();
    let mut all: Vec<_> = e.loops.iter().map(|l| (l.pts.to_vec(), ops(l))).collect();
    all.sort();
    all
}

fn nothing_lost(d: &ProjectData, new: &ProjectData, what: &str) {
    assert_eq!(kept(new), kept(d), "{what}");
    assert!(protected(new).is_superset(&protected(d)), "{what}");
    assert_eq!(tabs(new), tabs(d), "{what}");
    assert_eq!(new.arrays, d.arrays, "{what}");
    assert!(new.ops.iter().map(|o| o.id).eq(d.ops.iter().map(|o| o.id)));
    assert!(cut(new) == cut(d), "{what}");
}

#[test]
fn every_operation_kind_keeps_its_program() {
    for kind in shape_kinds() {
        let d = grid(kind);
        for groups in [
            &[&[1, 5][..]][..],
            &[&[2, 4, 6], &[1, 9]],
            &[&[1, 4, 7], &[2, 5, 9], &[3, 8]],
        ] {
            let (new, loose) = open(&d, &marks(groups));
            assert_eq!((loose, new.parts.len()), (0, groups.len()), "{kind:?}");
            assert!(new.parts.iter().all(|p| p.whole), "marked as a group");
            assert_eq!(shapes_cut(&new), shapes_cut(&d), "{kind:?} {groups:?}");
            nothing_lost(&d, &new, "grid");
            assert!(keeps_program(&d, &new), "{kind:?} {groups:?}");
        }
    }
}

/// Groups with everything PutiaCNC can put in one: starts, tabs, eyes, locks, layers, live arrays and Parts with groups in them.
#[test]
fn random_projects_lose_nothing_and_cut_the_same() {
    let (mut made, mut left, mut nested, mut arrays, mut same) = (0, 0, 0, 0, 0);
    let seeds = 300;
    for seed in 0..seeds {
        let mut rng = Rng(seed);
        let mut d = grid([OpKind::Outside, OpKind::Online][seed as usize % 2]);
        let op = d.ops[0].id;
        d.ops[0].p.tabs = seed % 5 != 0;
        d.ops[0].p.depth = d.stock.t;
        let other = LayerId::from_wire(4);
        d.layers = vec![Layer {
            id: other,
            name: "Other".into(),
            color: String::new(),
            hidden: rng.below(2) == 0,
            locked: rng.below(2) == 0,
        }];
        let mut anchored = vec![];
        for i in 0..9 {
            let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
            let mut size = || 24.0 + rng.below(1000) as f64 / 1000.0;
            let (w, h) = (size(), size());
            let mut l = shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op));
            l.id = id(i as u64 + 1);
            l.start = shapes::fraction_at(&l, [x + w / 2.0, y]).map(|(f, _)| f);
            l.hide = rng.below(4) == 0;
            l.lock = rng.below(4) == 0;
            l.lay = (rng.below(4) == 0).then_some(other);
            l.name = ["", "", "Edge"][rng.below(3)].into();
            d.loops[i] = l;
            if rng.below(2) == 0 {
                let at = [x + w, y + h / 2.0];
                anchored.extend(shapes::tab_anchor(&d.loops, d.loops[i].id, at));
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
        if rng.below(3) > 0 {
            d.loops
                .iter_mut()
                .for_each(|l| (l.lock, l.lay) = (false, None));
            let sel: Selection = (1..=9).filter(|_| rng.below(2) == 0).map(id).collect();
            if let Some(i) = parts::make_part(&mut d, &sel, "Part").filter(|_| seed % 3 == 0) {
                let j = parts::duplicate_instance(&mut d, i, 300.0, 0.0).unwrap();
                parts::rotate_instances(&mut d, &[j].into(), [0.0, 0.0], 30.0);
            }
        }
        d.groups = vec![import(1, "drawing.svg")];
        let mut marks = Marks::new();
        let array = d.arrays.first().map(|g| g.id);
        for l in &mut d.loops {
            let ug = [None, Some(3), Some(8)][rng.below(3)];
            marks.extend(ug.map(|ug| (l.id.get(), ug)));
            l.grp = (rng.below(3) == 0).then_some(1);
            l.arr = array.filter(|_| ug == Some(3));
        }
        for l in d.parts.iter().flat_map(|p| &p.loops) {
            marks.extend((rng.below(2) == 0).then_some((l.id.get(), 3)));
        }
        validate_and_normalize(&mut d);
        let (new, loose) = open(&d, &marks);
        nothing_lost(&d, &new, &format!("seed {seed}"));
        assert!(new.groups.is_empty());
        same += usize::from(UNITS.iter().all(|u| program(&d, *u) == program(&new, *u)));
        made += new.parts.len() - d.parts.len();
        left += loose;
        nested += usize::from(new.parts.iter().any(|p| !p.children.is_empty()));
        arrays += usize::from(new.instances.iter().any(|i| i.arr.is_some()));
    }
    // the cases this is about do occur. Where the program is another one, the last digit of a start or tab is, or the order in a Part
    // that is placed twice
    println!("{made} made, {left} loose, {nested} nested, {arrays} on an array, {same} of {seeds} the same program");
    assert!(made > 300 && nested > 30 && arrays > 10);
    assert!(same as u64 > seeds * 9 / 10, "{same}");
}

#[test]
fn eyes_and_locks_stay() {
    let mut d = grid(OpKind::Online);
    let locked = LayerId::from_wire(4);
    d.layers = vec![Layer {
        id: locked,
        name: "Fixed".into(),
        color: String::new(),
        hidden: false,
        locked: true,
    }];
    d.loops[0].lock = true;
    for i in [2, 3, 4] {
        d.loops[i].hide = true;
    }
    d.loops[6].lay = Some(locked);
    let (new, loose) = open(&d, &marks(&[&[1, 2], &[3, 4], &[5, 6], &[7, 8]]));
    assert_eq!(loose, 0);
    nothing_lost(&d, &new, "eyes and locks");
    let flags: Vec<_> = new.instances.iter().map(|i| (i.hide, i.lock)).collect();
    // hidden when all of it is, locked when some of it is; what its layer locks is locked by that alone
    assert_eq!(
        flags,
        [(false, true), (true, false), (false, false), (false, false)]
    );
    same_program(&d, &new, "hidden shapes are cut");
    // the layer's lock holds for the group, and is the only one to take away
    let mut doc = Document::new(
        ProjectFile {
            data: new,
            ..shapes::blank_project()
        },
        String::new(),
    );
    let i = doc.data().instances[3].id;
    let ungroup = |doc: &mut Document| groups::ungroup(doc, &[i].into());
    assert!(ungroup(&mut doc).is_err());
    let unlock = |d: &mut ProjectData| d.layers.iter_mut().for_each(|l| l.locked = false);
    scripted::run(&mut doc, None, unlock).unwrap();
    ungroup(&mut doc).unwrap();
}

fn import(n: i64, name: &str) -> ShapeGroup {
    ShapeGroup {
        id: n,
        name: name.into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    }
}

fn text(n: i64) -> ShapeGroup {
    let spec = serde_json::json!({"content": "Hi", "font": "Hack", "size": 5.0, "spacing": 0.0, "align": "Left"});
    ShapeGroup {
        text: Some(serde_json::from_value(spec).unwrap()),
        ..import(n, "Text: Hi")
    }
}

#[test]
fn imported_drawings_are_shapes_and_their_lock_stays() {
    let mut d = grid(OpKind::Online);
    d.groups = vec![import(1, "a.svg"), import(2, "b.svg"), text(3)];
    d.groups[1].locked = true;
    for (l, g) in d.loops.iter_mut().zip([1, 1, 2, 2, 3, 3]) {
        l.grp = Some(g);
    }
    parts::make_part(&mut d, &[id(1)].into(), "Part").unwrap();
    d.parts[0].groups[0].locked = true;
    let (new, _) = open(&d, &Marks::new());
    assert_eq!(new.groups, [text(3)]);
    let ids =
        |v: &[LoopData]| -> Vec<u64> { v.iter().filter(|l| l.lock).map(|l| l.id.get()).collect() };
    assert_eq!(ids(&new.loops), [3, 4]);
    assert_eq!(ids(&new.parts[0].loops), [1]);
    assert!(new.parts[0].groups.is_empty());
    let grp: Vec<Option<i64>> = new.loops.iter().map(|l| l.grp).collect();
    assert_eq!(grp[..5], [None, None, None, Some(3), Some(3)]);
    same_program(&d, &new, "import groups");
}

/// The project with shapes 1 and 5 repeated by a live array.
fn arrayed(kind: OpKind) -> ProjectData {
    let mut d = grid(kind);
    d.arrays = vec![GridArray {
        id: 6,
        cols: 3,
        rows: 2,
        sx: 200.0,
        sy: 200.0,
        ..GridArray::default()
    }];
    for i in [0, 4] {
        d.loops[i].arr = Some(6);
    }
    d
}

/// What Edit > Group refuses comes in as loose shapes, and the other groups of the file are made.
#[test]
fn a_group_that_cannot_be_made_is_loose_shapes() {
    let own = arrayed(OpKind::Online);
    let cases = [
        ("some shapes on an array", own.clone(), vec![1, 5, 6]),
        ("an inlay on an array", arrayed(OpKind::Inlay), vec![1, 5]),
    ];
    for (what, d, group) in cases {
        let (new, loose) = open(&d, &marks(&[&group, &[3, 4]]));
        assert_eq!((loose, new.parts.len()), (1, 1), "{what}");
        assert_eq!(new.groups, d.groups, "{what}");
        nothing_lost(&d, &new, what);
        same_program(&d, &new, what);
    }
    // whole, both go into their group
    let (new, loose) = open(&own, &marks(&[&[1, 5]]));
    assert_eq!((loose, new.instances[0].arr), (0, Some(6)));
    assert_eq!(shapes_cut(&new), shapes_cut(&own));
    assert_eq!(
        Note::LooseGroups(2).to_string(),
        "2 groups of this PutiaCNC project could not be made here, so their shapes are loose now. They are cut as before."
    );
}

#[test]
fn a_text_is_whole_in_its_group() {
    let mut d = grid(OpKind::Online);
    d.groups = vec![text(7)];
    for i in [0, 4] {
        d.loops[i].grp = Some(7);
    }
    // with a letter that was not marked, which PutiaCNC selected with the group too
    for group in [&[1, 5, 6][..], &[1, 6]] {
        let (new, loose) = open(&d, &marks(&[group]));
        assert_eq!((loose, new.parts[0].loops.len()), (0, 3));
        assert_eq!(new.parts[0].groups.len(), 1);
        assert!(new.groups.is_empty());
        nothing_lost(&d, &new, "text");
        same_program(&d, &new, "text");
    }
}

#[test]
fn a_group_in_a_part_is_a_group_in_it() {
    let mut d = grid(OpKind::Online);
    let i = parts::make_part(&mut d, &(1..=6).map(id).collect(), "Panel").unwrap();
    // placed once, in between the others; and all of the Part, which is a group already
    let (new, loose) = open(&d, &marks(&[&[2, 4]]));
    assert_eq!((loose, new.parts[0].children.len()), (0, 1));
    assert_eq!(shapes_cut(&new), shapes_cut(&d));
    let (new, loose) = open(&d, &marks(&[&[1, 2, 3, 4, 5, 6]]));
    assert_eq!((loose, new.parts.len()), (0, 1));
    // a lock on the Part does not leave the shapes loose
    d.instances[0].lock = true;
    let (new, loose) = open(&d, &marks(&[&[2, 4]]));
    assert_eq!((loose, new.parts[0].children.len()), (0, 1));
    d.instances[0].lock = false;
    // placed twice, turned and mirrored
    let j = parts::duplicate_instance(&mut d, i, 300.0, 0.0).unwrap();
    parts::rotate_instances(&mut d, &[j].into(), [300.0, 0.0], 33.3);
    parts::mirror_instances(&mut d, &[j].into(), true);
    let (new, loose) = open(&d, &marks(&[&[2, 4]]));
    assert_eq!((loose, new.parts[0].children.len()), (0, 1));
    nothing_lost(&d, &new, "two copies");
}

/// A Part that nothing places is dropped on loading. The groups are not mixed up by that.
#[test]
fn a_part_that_is_not_placed_does_not_move_the_marks() {
    let mut d = grid(OpKind::Online);
    parts::make_part(&mut d, &(1..=3).map(id).collect(), "Gone").unwrap();
    parts::make_part(&mut d, &(4..=7).map(id).collect(), "Panel").unwrap();
    d.instances.remove(0);
    let (new, loose) = open(&d, &marks(&[&[1, 2], &[4, 6]]));
    assert_eq!((loose, new.parts.len()), (0, 2));
    let inner: Vec<u64> = new.parts[1].loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(inner, [4, 6]);
}

/// compat(L-PROJ-01), compat(L-PROJ-03): the other rules for PutiaCNC files hold for what goes into a group.
#[test]
fn air_cuts_and_old_tabs_reach_grouped_shapes() {
    let mut d = grid(OpKind::Outside);
    let tab = TabPt {
        s: id(1),
        u: 0.5,
        v: 0.0,
    };
    (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (true, Some(vec![tab]));
    let mut v = putia(&d, &marks(&[&[1, 2]]));
    v["data"]["job"]["air"] = true.into();
    let list = v["data"]["ops"][0]["p"]["tabPts"].as_array_mut().unwrap();
    list.push(serde_json::json!({"l": 3, "u": 0.5, "v": 0.0}));
    let (f, notes) = load_project_with_report(&v.to_string()).unwrap();
    assert!(matches!(notes[..], [Note::OldTabs(_)]));
    assert_eq!((f.data.parts.len(), tabs(&f.data)), (1, 1));
    d.ops[0].p.air = true;
    same_program(&d, &f.data, "air cut");
}

/// Tabs on an open shape or of an operation with its tabs off are not lost.
#[test]
fn tabs_that_do_nothing_are_kept() {
    let mut d = grid(OpKind::Outside);
    let mut line = shapes::new_poly(&[[5.0, 5.0], [20.0, 9.0]], false, None).unwrap();
    (line.id, line.ops) = (id(20), d.loops[0].ops.clone());
    d.loops.push(line);
    let tab = |s: u64| TabPt {
        s: id(s),
        u: 0.5,
        v: 0.0,
    };
    (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (false, Some(vec![tab(1), tab(20), tab(3)]));
    validate_and_normalize(&mut d);
    let (new, loose) = open(&d, &marks(&[&[1, 20]]));
    assert_eq!((loose, tabs(&new)), (0, 3));
    assert_eq!(new.parts[0].tabs.len(), 2);
}

/// Coordinates no drawing has: opened without a panic, and without a change.
#[test]
fn hostile_coordinates_open() {
    let mut d = grid(OpKind::Online);
    d.loops[0].pts = Points::new(vec![i64::MAX, i64::MIN, 0, 0, i64::MIN, i64::MAX]);
    let (new, _) = open(&d, &marks(&[&[1, 2]]));
    assert!(cut(&new) == cut(&d));
    let mut d = grid(OpKind::Online);
    d.loops[0].pts = Default::default();
    d.loops[1].start = Some(f64::MAX);
    load_project_with_report(&putia(&d, &marks(&[&[1, 2]])).to_string()).unwrap();
}

/// Many groups, many Parts with a group, and many tabs on long outlines open in seconds, not minutes with the window frozen.
#[test]
fn large_projects_open_quickly() {
    let square = |n: u64| {
        let (x, y) = ((n % 100) as f64 * 3.0, (n / 100) as f64 * 3.0);
        let mut l = shapes::new_rect([x, y], [x + 2.0, y + 2.0], 0.0, None);
        l.id = id(n);
        l
    };
    let mut many = shapes::blank_project().data;
    many.loops = (1..=4000).map(square).collect();
    let of_many: Marks = (1..=4000).map(|n| (n, n as i64 % 1000)).collect();
    let mut inner = shapes::blank_project().data;
    let mut of_inner = Marks::new();
    for k in 1..=1000 {
        let base = 10 * k;
        inner.parts.push(PartDef {
            id: id(base),
            name: format!("Part {k}"),
            loops: (1..=3).map(|i| square(base + i)).collect(),
            ..PartDef::default()
        });
        inner.instances.push(PartInstance {
            id: id(base + 5),
            part: id(base),
            ..PartInstance::default()
        });
        of_inner.extend([(base + 1, 1), (base + 2, 1)]);
    }
    let mut long = grid(OpKind::Outside);
    let op = long.ops[0].id;
    let outline = |n: u64, x: f64| {
        let at = |k: u32| {
            let a = std::f64::consts::TAU * f64::from(k) / 9000.0;
            let r = 80.0 + f64::from(k % 2) * 0.05;
            [x + r * a.cos(), 100.0 + r * a.sin()]
        };
        let pts: Vec<[f64; 2]> = (0..9000).map(at).collect();
        let mut l = shapes::new_poly(&pts, true, Some(op)).unwrap();
        l.id = id(n);
        l
    };
    long.loops = vec![outline(1, 100.0), outline(2, 300.0)];
    long.ops[0].p.tabs = true;
    let tab = |k: usize| {
        let l = &long.loops[k % 2];
        let at = |n: usize| l.pts[2 * (9 * k) + n] as f64 / shapes::S;
        shapes::tab_anchor(&long.loops, l.id, [at(0), at(1)])
    };
    long.ops[0].p.tab_pts = (0..1000).map(tab).collect();
    for (what, d, marks, made) in [
        ("groups", many, of_many, 1000),
        ("Parts", inner, of_inner, 2000),
        ("tabs", long, marks(&[&[1, 2]]), 1),
    ] {
        let text = putia(&d, &marks).to_string();
        let start = std::time::Instant::now();
        let (f, notes) = load_project_with_report(&text).unwrap();
        let took = start.elapsed();
        println!("{what}: {took:?}");
        assert_eq!((&notes[..], f.data.parts.len()), (&[][..], made), "{what}");
        assert_eq!(tabs(&f.data), tabs(&d));
        assert!(took.as_secs() < 20, "{what}: {took:?}");
    }
}
