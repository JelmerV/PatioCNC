//! Grouping keeps the program (G14): the shapes of old `ug` groups and of new groups are cut where they were, for every operation
//! kind that reads project order, in both units. Without the key (`ProjectData::cut_order`) some of these programs differ, which
//! `the_programs_here_do_depend_on_the_order` checks, so an ignored key cannot pass unnoticed.
use super::cache::golden_machine;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{LoopData, Operation, ProjectData, Units};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::toolpath::Note;
use patiocnc_core::{
    cut_order, expand, generate, load_project, machines, parts, project_for_save, save_project,
    shapes,
};
use std::collections::BTreeSet;

fn program(d: &ProjectData, units: Units) -> Result<(String, Vec<Note>), String> {
    generate(d, units)
        .map(|o| (o.lines.join("\n"), o.notes.clone()))
        .map_err(|e| e.to_string())
}

/// The shapes as they are cut, without what grouping is meant to change (ids and group marks).
fn sequence(d: &ProjectData) -> Vec<LoopData> {
    let e = expand::cutting(d);
    (e.loops.iter().cloned())
        .map(|mut l| {
            l.id = ObjectId::NONE;
            l.grp = None;
            l.ug = None;
            l
        })
        .collect()
}

/// Makes a group of `sel` that keeps the order, as the group commands and the import do.
fn group(d: &mut ProjectData, sel: &Selection) -> Option<ObjectId> {
    let order = cut_order::explicit(d);
    let made = parts::make_part(d, sel, "");
    cut_order::record(d, order);
    made
}

/// The kinds that cut shapes; Relief and Photo cut a model or a picture.
fn shape_kinds() -> impl Iterator<Item = OpKind> {
    (OpKind::ALL.into_iter()).filter(|k| !matches!(k, OpKind::Relief | OpKind::Photo))
}

/// A 3 × 3 grid of equal shapes, all in one operation of `kind`: distances tie everywhere.
fn grid(kind: OpKind) -> ProjectData {
    let mut d = shapes::blank_project().data;
    machines::apply_to_project(&mut d, &golden_machine());
    (d.stock.w, d.stock.h) = (200.0, 200.0);
    let id = OperationId::from_wire(1).unwrap();
    let mut pen = d.tools[0].clone();
    (pen.id, pen.shape) = ("pen".into(), "pen".into());
    d.tools.push(pen);
    let tool = |shape: &str| {
        let t = d.tools.iter().find(|t| t.shape == shape);
        t.unwrap_or_else(|| panic!("a {shape} tool")).id.clone()
    };
    let shape = match kind {
        OpKind::VCarve | OpKind::Inlay | OpKind::Plug | OpKind::Chamfer => "vbit",
        OpKind::Draw => "pen",
        _ => "flat",
    };
    let mut p = shapes::default_op_params(&tool(shape));
    p.kind = kind;
    p.depth = 1.0;
    p.tabs = false;
    if matches!(kind, OpKind::Inlay | OpKind::Plug) {
        p.tool2 = Some(tool("flat"));
    }
    d.ops = vec![Operation {
        name: String::new(),
        id,
        p,
    }];
    d.oid = 1;
    d.loops.clear();
    for i in 0..9 {
        let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
        let mut l = match kind {
            OpKind::Drill => shapes::new_point([x, y], Some(id)),
            OpKind::Bore => shapes::new_circle([x, y], 10.0, Some(id)),
            OpKind::Flute => shapes::new_poly(&[[x, y], [x + 25.0, y]], false, Some(id)).unwrap(),
            _ => shapes::new_rect([x, y], [x + 25.0, y + 25.0], 0.0, Some(id)),
        };
        l.id = ObjectId::from_wire(i + 1);
        d.loops.push(l);
    }
    d.sid = 9;
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    d
}

const PICKS: [&[u64]; 6] = [
    &[1],
    &[1, 5],
    &[2, 4, 6],
    &[1, 3, 5, 7, 9],
    &[1, 2, 3],
    &[4, 9],
];

fn pick(ids: &[u64]) -> Selection {
    ids.iter().map(|&i| ObjectId::from_wire(i)).collect()
}

#[test]
fn grouping_keeps_the_program_of_every_operation_kind() {
    for kind in shape_kinds() {
        let d = grid(kind);
        for units in [Units::Metric, Units::Imperial] {
            let before = program(&d, units).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert!(before.0.contains("G1 "), "{kind:?} cuts something");
            for sel in PICKS {
                let mut g = d.clone();
                group(&mut g, &pick(sel)).unwrap();
                assert_eq!(sequence(&g), sequence(&d), "{kind:?} {sel:?}");
                assert!(
                    program(&g, units).unwrap() == before,
                    "{kind:?} {units:?} {sel:?}: the program changed"
                );
            }
            // two groups in each other's way, saved and opened
            let mut g = d.clone();
            group(&mut g, &pick(&[1, 4, 7])).unwrap();
            group(&mut g, &pick(&[2, 5, 9])).unwrap();
            let mut f = shapes::blank_project();
            f.data = g;
            let text = save_project(&project_for_save(&f, "x")).unwrap();
            let back = load_project(&text).unwrap();
            assert_eq!(back.v, 2, "the key does not raise the format");
            assert_eq!(back.data.cut_order, f.data.cut_order);
            assert!(program(&back.data, units).unwrap() == before, "{kind:?}");
        }
    }
}

#[test]
fn the_programs_here_do_depend_on_the_order() {
    let changed: BTreeSet<&str> = shape_kinds()
        .filter(|&kind| {
            let d = grid(kind);
            let before = program(&d, Units::Metric).unwrap();
            PICKS.iter().any(|sel| {
                let mut g = d.clone();
                group(&mut g, &pick(sel)).unwrap();
                g.cut_order.clear();
                program(&g, Units::Metric).unwrap() != before
            })
        })
        .map(|k| k.as_str())
        .collect();
    assert!(changed.contains(OpKind::Online.as_str()), "{changed:?}");
    assert!(changed.contains(OpKind::Drill.as_str()), "{changed:?}");
}

#[test]
fn old_groups_made_parts_keep_their_program() {
    for path in [
        "tests/data/slow_inlay.json",
        "tests/fixtures/old-project/slow_inlay-v0.7.0.project.json",
    ] {
        let f = load_project(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut f = f;
        if f.data
            .machine
            .as_ref()
            .is_some_and(|m| m.post.as_deref().unwrap_or("").is_empty())
        {
            // a project from before 0.8 does not export until its machine is chosen again
            machines::apply_to_project(&mut f.data, &golden_machine());
        }
        let ugs: BTreeSet<i64> = f.data.loops.iter().filter_map(|l| l.ug).collect();
        assert!(!ugs.is_empty(), "{path} has groups");
        let mut g = f.data.clone();
        for ug in ugs {
            let sel = (g.loops.iter().filter(|l| l.ug == Some(ug)))
                .map(|l| l.id)
                .collect();
            if let Some(made) = group(&mut g, &sel) {
                let part = parts::instance(&g, made).unwrap().part;
                let p = g.parts.iter_mut().find(|p| p.id == part).unwrap();
                p.loops.iter_mut().for_each(|l| l.ug = None);
            }
        }
        assert!(!g.parts.is_empty(), "{path}");
        assert_eq!(sequence(&g), sequence(&f.data), "{path}");
        for units in [Units::Metric, Units::Imperial] {
            let before = program(&f.data, units).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert!(before.0.contains("G1 "), "{path}");
            assert!(program(&g, units).unwrap() == before, "{path}");
        }
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) % n as u64) as usize
    }
}

#[test]
fn random_groups_keep_the_order_and_breaking_them_gives_the_project_back() {
    for seed in 0..300 {
        let mut rng = Rng(seed);
        let mut d = grid(OpKind::Online);
        let start = d.clone();
        let want = sequence(&d);
        let mut made = vec![];
        for _ in 0..1 + rng.below(4) {
            let sel: Selection = (d.loops.iter().map(|l| l.id))
                .filter(|_| rng.below(3) == 0)
                .collect();
            made.extend(group(&mut d, &sel));
            assert_eq!(sequence(&d), want, "seed {seed}");
        }
        while !made.is_empty() {
            let id = made.swap_remove(rng.below(made.len()));
            parts::break_into_shapes(&mut d, id);
            assert_eq!(sequence(&d), want, "seed {seed}");
        }
        assert!(d.cut_order.is_empty() && d.parts.is_empty(), "seed {seed}");
        let points =
            |d: &ProjectData| -> Vec<Vec<i64>> { d.loops.iter().map(|l| l.pts.clone()).collect() };
        assert_eq!(points(&d), points(&start), "seed {seed}");
    }
}

/// Start points and manual tabs are measured again on the placed shape. A group is placed by whole 1/1000 mm without a turn, so
/// they come out where they were, also halfway between two of the program's digits.
#[test]
fn start_points_and_manual_tabs_keep_the_program() {
    for seed in 0..200 {
        let mut rng = Rng(seed);
        let mut d = grid(if seed % 2 == 0 {
            OpKind::Outside
        } else {
            OpKind::Online
        });
        let op = d.ops[0].id;
        d.ops[0].p.tabs = true;
        d.ops[0].p.depth = d.stock.t;
        let mut tabs = vec![];
        for (i, l) in d.loops.iter_mut().enumerate() {
            let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
            // odd sizes, so that middles fall between two digits
            let (w, h) = (
                24.0 + rng.below(1000) as f64 / 1000.0,
                24.0 + rng.below(1000) as f64 / 1000.0,
            );
            let (id, name) = (l.id, l.name.clone());
            *l = shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op));
            (l.id, l.name) = (id, name);
            let middle = [x + w / 2.0, y];
            l.start = shapes::fraction_at(l, middle).map(|(f, _)| f);
        }
        for i in 0..9 {
            let l = &d.loops[i];
            let b = shapes::bbox(l).unwrap();
            for at in [[b[2], (b[1] + b[3]) / 2.0], [(b[0] + b[2]) / 2.0, b[3]]] {
                tabs.extend(shapes::tab_anchor(&d.loops, l.id, at));
            }
        }
        d.ops[0].p.tab_pts = Some(tabs);
        for units in [Units::Metric, Units::Imperial] {
            let before = program(&d, units).unwrap();
            for sel in PICKS {
                let mut g = d.clone();
                group(&mut g, &pick(sel)).unwrap();
                let after = program(&g, units).unwrap();
                let diff = (before.0.lines().zip(after.0.lines())).find(|(a, b)| a != b);
                assert!(after == before, "seed {seed} {units:?} {sel:?}: {diff:?}");
            }
        }
    }
}
