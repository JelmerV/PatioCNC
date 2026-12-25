//! Groups inside groups (G11): one placement rule for cutting, drawing, picking and breaking up; what the instances say holds for
//! everything in them; hostile files are refused or repaired, never followed for ever.
use patiocnc_core::commands::{self, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::nesting::{self, NestError};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::Note;
use patiocnc_core::selection::Selection;
use patiocnc_core::{
    expand, generate, load_project, load_project_with_report, parts, pick, project_for_save,
    save_project, shapes,
};
use serde_json::Value;

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

fn op(n: i64) -> OperationId {
    OperationId::from_wire(n).unwrap()
}

fn place(i: u64, part: u64, at: [f64; 2], rot_deg: f64, mirror: bool) -> PartInstance {
    PartInstance {
        id: id(i),
        part: id(part),
        x: at[0],
        y: at[1],
        rot_deg,
        mirror,
        ..PartInstance::default()
    }
}

/// An outline without any symmetry, counter-clockwise.
fn flag(n: u64) -> LoopData {
    let pts = [[0.0, 0.0], [12.0, 0.0], [12.0, 5.0], [3.0, 9.0]];
    let mut l = shapes::new_poly(&pts, true, Some(op(1))).unwrap();
    l.id = id(n);
    l.name = format!("flag {n}");
    l
}

fn def(n: u64, loops: Vec<LoopData>, children: Vec<PartInstance>) -> PartDef {
    PartDef {
        id: id(n),
        name: format!("Group {n}"),
        loops,
        children,
        ..PartDef::default()
    }
}

/// Group 10 holds 20 (mirrored) and 20 holds 30 twice, once mirrored: every shape is a flag, cut on the line.
fn project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    (d.stock.w, d.stock.h) = (300.0, 300.0);
    let mut p = shapes::default_op_params(&d.tools[0].id);
    p.kind = OpKind::Online;
    p.depth = 1.0;
    p.tabs = false;
    d.ops = vec![Operation {
        id: op(1),
        name: String::new(),
        p,
    }];
    d.oid = 1;
    d.loops = vec![flag(1)];
    d.parts = vec![
        def(
            10,
            vec![flag(11)],
            vec![place(12, 20, [40.0, 10.0], 25.0, true)],
        ),
        def(
            20,
            vec![flag(21)],
            vec![
                place(22, 30, [0.0, 30.0], 70.0, false),
                place(23, 30, [30.0, 0.0], 15.0, true),
            ],
        ),
        def(30, vec![flag(31)], vec![]),
    ];
    d.instances = vec![place(2, 10, [150.0, 120.0], 40.0, false)];
    d.sid = 100;
    f
}

fn data() -> ProjectData {
    project().data
}

fn area(l: &LoopData) -> f64 {
    let p: Vec<[f64; 2]> = (l.pts.chunks(2))
        .map(|p| [p[0] as f64 / 1000.0, p[1] as f64 / 1000.0])
        .collect();
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            (a[0] * b[1] - b[0] * a[1]) / 2.0
        })
        .sum()
}

#[test]
fn three_levels_are_placed_as_placing_one_after_the_other() {
    let d = data();
    let e = expand::cutting(&d);
    let names: Vec<&str> = e.loops.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        ["flag 1", "flag 11", "flag 21", "flag 31", "flag 31"]
    );
    let (a, b) = (&d.instances[0], &d.parts[0].children[0]);
    let chains: [&[&PartInstance]; 4] = [
        &[a],
        &[a, b],
        &[a, b, &d.parts[1].children[0]],
        &[a, b, &d.parts[1].children[1]],
    ];
    for (l, chain) in e.loops[1..].iter().zip(chains) {
        let mut want: Vec<[f64; 2]> = [[0.0, 0.0], [12.0, 0.0], [12.0, 5.0], [3.0, 9.0]]
            .into_iter()
            .map(|p| chain.iter().rev().fold(p, |p, i| parts::to_world(i, p)))
            .collect();
        // a closed outline stays counter-clockwise whatever mirrors it
        if chain.iter().filter(|i| i.mirror).count() % 2 == 1 {
            want.reverse();
        }
        assert!(area(l) > 0.0, "{}: {}", l.name, area(l));
        for (p, w) in l.pts.chunks(2).zip(want) {
            // rounded once
            let off = [p[0] as f64 / 1000.0 - w[0], p[1] as f64 / 1000.0 - w[1]];
            assert!(off[0].abs() < 5.1e-4 && off[1].abs() < 5.1e-4, "{off:?}");
        }
    }
}

#[test]
fn cutting_drawing_picking_boxes_and_breaking_agree() {
    let d = data();
    let points = |l: &LoopData| l.pts.clone();
    let cut: Vec<_> = expand::cutting(&d)
        .loops
        .iter()
        .skip(1)
        .map(points)
        .collect();
    let display = expand::for_display(&d);
    let shown: Vec<_> = (display.shapes.iter())
        .map(|s| points(&s.geometry))
        .collect();
    assert_eq!(cut, shown);
    let ids: Vec<u64> = (display.shapes.iter()).map(|s| s.id.get()).collect();
    let cut_ids: Vec<u64> = (expand::cutting(&d).loops.iter().skip(1))
        .map(|l| l.id.get())
        .collect();
    assert_eq!(ids, cut_ids);
    for s in &display.shapes {
        assert_eq!(s.source.instance, Some(id(2)));
        let (x, y) = (s.geometry.pts[0], s.geometry.pts[1]);
        let at = [x as f64 / 1000.0, y as f64 / 1000.0];
        let hit = pick::edge(&d, at, 0.01, true, &Selection::new()).unwrap();
        assert_eq!((hit.shape, hit.instance), (s.source.shape, Some(id(2))));
    }
    let all = shapes::bbox_many(display.shapes.iter().map(|s| &s.geometry));
    assert_eq!(parts::part_bbox(&d, &d.instances[0]), all);
    let mut broken = d.clone();
    let new = parts::break_into_shapes(&mut broken, id(2));
    assert_eq!(new.len(), 4);
    let loose: Vec<_> = broken.loops.iter().skip(1).map(points).collect();
    assert_eq!(cut, loose);
    assert!(broken.parts.is_empty() && broken.instances.is_empty());
}

#[test]
fn skip_and_hide_hold_for_what_is_inside() {
    let mut d = data();
    let cut = |d: &ProjectData| expand::cutting(d).loops.len();
    let shown = |d: &ProjectData| {
        let s = expand::for_display(d).shapes;
        (s.len(), s.iter().filter(|s| s.source.skipped).count())
    };
    assert_eq!((cut(&d), shown(&d)), (5, (4, 0)));
    d.parts[1].children[0].skip = true;
    assert_eq!((cut(&d), shown(&d)), (4, (4, 1)));
    d.parts[0].children[0].skip = true;
    assert_eq!((cut(&d), shown(&d)), (2, (4, 3)));
    d.parts[0].children[0].skip = false;
    d.parts[0].children[0].hide = true;
    assert_eq!((cut(&d), shown(&d)), (4, (1, 0)), "hidden is still cut");
    // breaking the group up cuts what it cut: the group in it that is not cut stays a group
    let mut broken = d.clone();
    parts::break_into_shapes(&mut broken, id(2));
    assert_eq!(cut(&broken), 4);
    assert!(broken.instances.len() == 1 && broken.instances[0].skip);
    nesting::check(&broken).unwrap();
}

#[test]
fn a_skipped_group_is_one_part_that_is_not_cut() {
    use patiocnc_core::checks::{self, Kind};
    // how many Parts the drawing's findings say are not cut, and what they say
    let said = |d: &ProjectData| {
        let found = checks::drawing(d);
        let f = found.into_iter().find(|f| f.kind == Kind::AllSkipped);
        f.map(|f| (f.count, f.msg))
    };
    let mut d = data();
    assert_eq!(said(&d), None);
    // the groups inside the skipped one go with it: it is one Part
    d.instances.iter_mut().for_each(|i| i.skip = true);
    let (count, msg) = said(&d).expect("a finding");
    assert_eq!(count, 1);
    let one = "The group Group 10 is set not to be cut, wherever it is, so nothing in it is cut.";
    assert_eq!(msg, one);
    // one that is also placed on its own, skipped too, is a second
    let mut both = d.clone();
    let mut lone = place(900, 30, [0.0, 0.0], 0.0, false);
    lone.skip = true;
    both.instances.push(lone);
    assert_eq!(said(&both).expect("a finding").0, 2);
    // cut in that other place, it is not one
    both.instances.last_mut().expect("the lone one").skip = false;
    assert_eq!(said(&both).expect("a finding").0, 1);
    // skipped inside a group that is cut: only that one, not what it holds
    let mut inner = data();
    let outer = inner.parts.iter_mut().find(|p| p.id == id(10));
    outer.expect("the outer group").children[0].skip = true;
    let (count, msg) = said(&inner).expect("a finding");
    assert_eq!((count, msg.contains("Group 20")), (1, true), "{msg}");
}

#[test]
fn tabs_and_layer_operations_work_at_every_level() {
    let mut d = data();
    d.ops[0].p.tabs = true;
    d.ops[0].p.tab_pts = Some(vec![]);
    d.parts[2].tabs.push(PartTabPt {
        op: op(1),
        s: id(31),
        x: 6.0,
        y: 0.0,
    });
    let e = expand::cutting(&d);
    let tabs = e.ops[0].p.tab_pts.clone().unwrap();
    let on: Vec<ObjectId> = tabs.iter().map(|t| t.s).collect();
    assert_eq!(on, [e.loops[3].id, e.loops[4].id]);
    let placed = parts::placed_tabs(&d, op(1));
    assert_eq!(placed.len(), 2);
    // a tab added where the second placement shows it lands on that point of the shape
    let mut more = d.clone();
    let l = parts::feature_world_near(&d, id(31), id(2), placed[1].at).unwrap();
    assert_eq!(l.pts, e.loops[4].pts);
    assert!(parts::add_part_tab(
        &mut more,
        op(1),
        id(31),
        id(2),
        placed[1].at
    ));
    let t = more.parts[2].tabs[1];
    assert!((t.x - 6.0).hypot(t.y) < 0.002, "{t:?}");
    // an operation of a layer cuts a nested shape on it, once per place
    let mut by_layer = data();
    let lay = by_layer.add_layer("Deep");
    by_layer.parts[2].loops[0].lay = Some(lay);
    by_layer.parts[2].loops[0].ops.clear();
    by_layer.ops[0].p.layers = vec![lay];
    let e = expand::cutting(&by_layer);
    let n = e.loops.iter().filter(|l| l.uses_operation(op(1))).count();
    assert_eq!(n, 5);
}

#[test]
fn native_curves_stay_curves() {
    let mut f = project();
    let c = patiocnc_core::curve::Contour::circle_of([5.0, 5.0], 4.0).unwrap();
    f.data.parts[2].loops[0].set_native(c, None).unwrap();
    for l in &expand::cutting(&f.data).loops[3..] {
        assert!(l.is_native());
    }
    let text = save_project(&project_for_save(&f, "x")).unwrap();
    let mut back = load_project(&text).unwrap();
    assert_eq!(&back.data.parts, &f.data.parts);
    let new = parts::break_into_shapes(&mut back.data, id(2));
    let native = |i: &ObjectId| back.data.loops.iter().any(|l| l.id == *i && l.is_native());
    assert_eq!(new.iter().filter(|i| native(i)).count(), 2);
}

#[test]
fn a_shape_directly_in_an_instance_keeps_its_expanded_id() {
    let d = data();
    let ids: Vec<ObjectId> = expand::cutting(&d).loops.iter().map(|l| l.id).collect();
    assert_eq!(ids[1].get(), expand::expanded_id(2, 0, 0, 0, 11).get());
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
}

#[test]
fn nested_groups_are_saved_and_plain_projects_have_no_new_key() {
    let mut f = project();
    let text = save_project(&project_for_save(&f, "x")).unwrap();
    let back = load_project(&text).unwrap();
    assert_eq!(back.data.parts, f.data.parts);
    assert_eq!(back.data.instances, f.data.instances);
    assert_eq!(
        expand::cutting(&back.data).loops,
        expand::cutting(&f.data).loops
    );
    f.data.parts.truncate(1);
    f.data.parts[0].children.clear();
    let plain: Value = serde_json::from_str(&save_project(&f).unwrap()).unwrap();
    assert!(plain["data"].get("cut_order").is_none());
    assert!(plain["data"]["parts"][0].get("children").is_none());
}

fn load(d: ProjectData) -> Result<(ProjectFile, Vec<Note>), String> {
    let mut f = project();
    f.data = d;
    load_project_with_report(&serde_json::to_string(&f).unwrap())
}

#[test]
fn hostile_files_are_repaired_with_a_note_or_refused() {
    // a circle: the reference that closes it goes
    let mut d = data();
    d.parts[2].children = vec![place(33, 10, [0.0; 2], 0.0, false)];
    let (f, notes) = load(d).unwrap();
    assert_eq!(notes, [Note::BrokenGroups(1)]);
    assert_eq!(f.data.parts, data().parts);
    // itself and nothing
    let mut d = data();
    d.parts[2].children = vec![
        place(33, 30, [0.0; 2], 0.0, false),
        place(34, 77, [0.0; 2], 0.0, false),
    ];
    let (f, notes) = load(d).unwrap();
    assert_eq!(notes, [Note::BrokenGroups(2)]);
    assert_eq!(f.data.parts, data().parts);
    // shapes only a broken reference reached: 40 and 50 hold each other, off the drawing
    let mut d = data();
    d.parts.push(def(
        40,
        vec![flag(41)],
        vec![place(42, 50, [0.0; 2], 0.0, false)],
    ));
    d.parts.push(def(
        50,
        vec![flag(51)],
        vec![place(52, 40, [0.0; 2], 0.0, false)],
    ));
    let before = expand::cutting(&data()).loops.len();
    let (f, notes) = load(d).unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1], Note::LostGroups(vec!["Group 40".into()]));
    assert!(notes[1].to_string().contains("Group 40"));
    assert_eq!(f.data.parts.len(), 5);
    assert_eq!(expand::cutting(&f.data).loops.len(), before, "not cut");
    // the repaired project is stable
    let text = save_project(&project_for_save(&f, "x")).unwrap();
    let (again, notes) = load_project_with_report(&text).unwrap();
    assert!(notes.is_empty());
    assert_eq!(again.data.parts, f.data.parts);
    assert_eq!(again.data.instances, f.data.instances);
    // the one placement on the drawing leads nowhere: the whole tree under it is still there, and said to be
    let mut d = data();
    let tree = d.instances[0].part;
    let name = (d.parts.iter().find(|p| p.id == tree).unwrap())
        .name
        .clone();
    for i in d.instances.iter_mut().filter(|i| i.part == tree) {
        i.part = id(77);
    }
    let gone = d.instances.iter().filter(|i| i.part == id(77)).count();
    let (f, notes) = load(d).unwrap();
    assert_eq!(
        notes,
        [
            Note::BrokenGroups(gone),
            Note::LostGroups(vec![name.clone()])
        ]
    );
    assert_eq!(f.data.parts, data().parts);
    // without groups in groups too, and when nothing places the group at all
    let mut d = data();
    d.parts.retain(|p| p.children.is_empty());
    d.parts.truncate(1);
    d.instances.clear();
    let lost = d.parts[0].name.clone();
    let (f, notes) = load(d).unwrap();
    assert_eq!(notes, [Note::LostGroups(vec![lost])]);
    assert_eq!((f.data.parts.len(), f.data.instances.len()), (1, 1));
    // ids shared by nested and top-level instances, zero and reserved ones
    let mut d = data();
    d.parts[0].children[0].id = id(2);
    d.parts[1].children[0].id = ObjectId::NONE;
    d.parts[1].children[1].id = id(expand::EXPANDED_ID + 5);
    let (f, notes) = load(d).unwrap();
    assert!(notes.is_empty());
    let count = 1
        + 1
        + f.data
            .parts
            .iter()
            .map(|p| 1 + p.loops.len() + p.children.len())
            .sum::<usize>();
    assert_eq!(patiocnc_core::ids::all_ids(&f.data).len(), count);
    assert_eq!(f.data.instances[0].id, id(2), "the top-level one keeps it");
    // too far away, too deep, too many
    let mut d = data();
    d.parts[1].children[0].x = 1e300;
    assert_eq!(load(d).unwrap_err(), NestError::OutOfRange.to_string());
    for (levels, times, want) in [(65, 1, NestError::TooDeep), (64, 2, NestError::TooMany)] {
        assert_eq!(load(tower(levels, times)).unwrap_err(), want.to_string());
    }
    assert!(load(tower(64, 1)).is_ok());
}

/// `levels` groups inside each other, each holding the next one `times` times.
fn tower(levels: u64, times: u64) -> ProjectData {
    let mut d = data();
    d.parts = (0..levels)
        .map(|k| {
            let held = if k + 1 < levels { times } else { 0 };
            let children = (0..held)
                .map(|t| place(2000 + 10 * k + t, 1001 + k, [1.0, 0.0], 0.0, false))
                .collect();
            def(1000 + k, vec![flag(4000 + k)], children)
        })
        .collect();
    d.instances = vec![place(2, 1000, [50.0, 50.0], 0.0, false)];
    d.sid = 9000;
    d
}

#[test]
fn what_got_past_the_loader_is_neither_followed_nor_cut() {
    let bomb = tower(64, 2);
    assert_eq!(
        expand::cutting(&bomb).loops.len(),
        2,
        "the children are left out"
    );
    assert_eq!(expand::for_display(&bomb).shapes.len(), 1);
    let e = generate(&bomb, Units::Metric).unwrap_err().to_string();
    assert!(e.contains(&NestError::TooMany.to_string()), "{e}");
}

#[test]
fn an_edit_that_could_not_be_expanded_is_refused() {
    let mut doc = Document::new(project(), String::new());
    let before = doc.data().clone();
    // a definition with a child of its own ancestor
    let put = |child: PartInstance| {
        move |d: &mut ProjectData| {
            // written straight into the graph, past what repairs references
            d.parts[2].children.push(child.clone());
        }
    };
    use patiocnc_core::document::edit::{self, Change, ListEdit};
    let mut held = before.parts[2].clone();
    held.children = vec![place(90, 10, [0.0; 2], 0.0, false)];
    let change = Change::Part(ListEdit::Replace {
        id: held.id,
        value: held,
    });
    let e = doc.apply(None, vec![change.clone()]).unwrap_err();
    assert_eq!(e.to_string(), NestError::Cycle.to_string());
    let mut copy = before.clone();
    assert!(edit::apply(&mut copy, vec![change]).is_err());
    assert_eq!((doc.data(), &copy), (&before, &before));
    // through a command the reference is taken out again, so nothing changes
    let _ = scripted::run(&mut doc, None, put(place(90, 10, [0.0; 2], 0.0, false)));
    nesting::check(doc.data()).unwrap();
    assert_eq!(doc.data().parts, before.parts);
}

#[test]
fn editing_a_group_keeps_the_groups_in_it() {
    let mut d = data();
    let mut s = parts::edit_session(&d, id(2)).unwrap();
    assert_eq!(s.loops.len(), 1);
    let ghosts = parts::session_ghosts(&d, id(2), &s);
    assert_eq!(ghosts.len(), 1, "only the rest of the drawing is around it");
    assert_eq!(s.instances.len(), d.parts[0].children.len());
    s.loops.clear();
    let children = d.parts[0].children.clone();
    assert!(parts::commit_session(&mut d, id(2), &s));
    assert_eq!(d.parts[0].children, children);
    assert_eq!(expand::cutting(&d).loops.len(), 4);
    // a group without shapes and groups goes, also where it is nested
    let mut d = data();
    d.instances.push(place(3, 30, [20.0, 200.0], 0.0, false));
    let mut s = parts::edit_session(&d, id(3)).unwrap();
    s.loops.clear();
    assert!(parts::commit_session(&mut d, id(3), &s));
    assert_eq!(d.parts.len(), 2);
    nesting::check(&d).unwrap();
}

#[test]
fn deleting_counting_and_assigning_see_the_groups_inside() {
    let d = data();
    let top: Selection = [id(2)].into_iter().collect();
    // deleting the instance takes the definitions only it reached; one placed elsewhere stays with what it holds
    let mut doc = Document::new(project(), String::new());
    commands::delete_selection(&mut doc, &top).unwrap();
    assert!(doc.data().parts.is_empty());
    let mut f = project();
    f.data
        .instances
        .push(place(3, 20, [20.0, 200.0], 0.0, false));
    let mut doc = Document::new(f, String::new());
    commands::delete_selection(&mut doc, &top).unwrap();
    let left: Vec<ObjectId> = doc.data().parts.iter().map(|p| p.id).collect();
    assert_eq!(left, [id(20), id(30)]);
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data().parts.len(), 3);

    let features = parts::feature_ids(&d, &top);
    assert_eq!(features, [id(11), id(21), id(31)].into_iter().collect());
    assert_eq!(parts::feature_instances(&d, id(31)), Some(2));
    assert_eq!(parts::feature_instance(&d, id(31), None), Some(id(2)));
    assert_eq!(patiocnc_core::deps::instance_impact(&d, &top).len(), 3);
    let rows = patiocnc_core::objects::rows(&d);
    let row = rows.iter().find(|r| r.shapes == [id(2)]).unwrap();
    assert_eq!(row.ops, [op(1)]);
    // an inlay in a group that is placed twice has no one placement, however deep
    let one: Selection = [id(31)].into_iter().collect();
    assert!(parts::inlay_refused(&d, &one).is_some());
    let one: Selection = [id(21)].into_iter().collect();
    assert!(parts::inlay_refused(&d, &one).is_none());
}

#[test]
fn random_nested_projects_survive_edits_saving_and_undo() {
    for seed in 0..200u64 {
        let mut s = seed.wrapping_mul(0x9e3779b97f4a7c15) | 1;
        let mut below = |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        };
        // definitions hold only later ones, so there is no circle
        let mut f = project();
        let n = 2 + below(4);
        f.data.parts = (0..n)
            .map(|k| {
                let held = if k + 1 < n { below(3) } else { 0 };
                let children = (0..held)
                    .map(|t| {
                        let at = [below(40) as f64 / 3.0, below(40) as f64 / 7.0];
                        let part = 1000 + k + 1 + below(n - k - 1);
                        let mirror = below(2) == 0;
                        place(2000 + 10 * k + t, part, at, below(360) as f64, mirror)
                    })
                    .collect();
                def(1000 + k, vec![flag(4000 + k)], children)
            })
            .collect();
        f.data.instances = (0..n)
            .map(|k| place(3000 + k, 1000 + k, [100.0, 100.0], below(360) as f64, false))
            .collect();
        f.data.sid = 9000;
        let mut doc = Document::new(f, String::new());
        let start = doc.data().clone();
        let mut steps = 0;
        for _ in 0..6 {
            let d = doc.data();
            if d.instances.is_empty() {
                break;
            }
            let i = d.instances[below(d.instances.len() as u64) as usize].id;
            let one: Selection = [i].into_iter().collect();
            let what = below(6);
            let before = doc.data().clone();
            scripted::run(&mut doc, None, |d| match what {
                0 => {
                    parts::break_into_shapes(d, i);
                }
                1 => {
                    parts::make_unique(d, &one);
                }
                2 => {
                    parts::duplicate_instance(d, i, 5.0, 5.0);
                }
                3 => {
                    parts::mirror_instances(d, &one, true);
                }
                4 => {
                    let order = patiocnc_core::cut_order::explicit(d);
                    let all: Selection = d.loops.iter().map(|l| l.id).take(2).collect();
                    parts::make_part(d, &all, "");
                    patiocnc_core::cut_order::record(d, order);
                }
                _ => {
                    let gone = commands::delete_changes(d, &one);
                    patiocnc_core::document::edit::apply(d, gone).unwrap();
                }
            })
            .unwrap_or_else(|e| panic!("seed {seed}, {what}: {e}"));
            steps += usize::from(*doc.data() != before);
            let d = doc.data();
            nesting::check(d).unwrap();
            if matches!(what, 0 | 1 | 4) && before.cut_order.is_empty() && what != 0 {
                assert_eq!(
                    expand::cutting(d).loops.len(),
                    expand::cutting(&before).loops.len()
                );
            }
            // what is saved is what is there, and cuts the same
            let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
            let (back, notes) = load_project_with_report(&text).unwrap();
            assert!(notes.is_empty(), "seed {seed}: {notes:?}");
            assert_eq!(back.data.parts, d.parts, "seed {seed}");
            assert_eq!(back.data.instances, d.instances, "seed {seed}");
            assert_eq!(back.data.cut_order, d.cut_order, "seed {seed}");
            assert_eq!(
                expand::cutting(&back.data).loops,
                expand::cutting(d).loops,
                "seed {seed}"
            );
        }
        let end = doc.data().clone();
        for _ in 0..steps {
            doc.undo(Scope::All).unwrap();
        }
        let content = |d: &ProjectData| {
            let (l, p) = (d.loops.clone(), d.parts.clone());
            (
                l,
                p,
                d.instances.clone(),
                d.cut_order.clone(),
                d.groups.clone(),
            )
        };
        assert_eq!(content(doc.data()), content(&start), "seed {seed}: undone");
        for _ in 0..steps {
            doc.redo(Scope::All).unwrap();
        }
        assert_eq!(content(doc.data()), content(&end), "seed {seed}: redone");
    }
}
