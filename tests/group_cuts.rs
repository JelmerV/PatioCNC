//! A group cuts what its shapes cut loose: the same outlines, as deep, with the same start points and tabs. The order may be another
//! one, because a group's shapes come after the loose ones: only Draw, and ties between equally long routes, go by that. Also what the
//! other suites about groups compare with. `any_order` tries this on many random drawings.
use super::cache::golden_machine;
use patiocnc_core::commands::groups;
use patiocnc_core::document::Document;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{LoopData, Operation, ProjectData, ProjectFile, Units};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::toolpath::Note;
use patiocnc_core::{expand, generate, machines, parts, shapes, Output};
use std::collections::BTreeMap;

pub(super) fn program(d: &ProjectData, units: Units) -> Result<(String, Vec<Note>), String> {
    generate(d, units)
        .map(|o| (o.lines.join("\n"), o.notes.clone()))
        .map_err(|e| e.to_string())
}

/// The shapes as they are cut, without what grouping is meant to change: the ids and the order.
pub(super) fn shapes_cut(d: &ProjectData) -> Vec<LoopData> {
    let mut all: Vec<LoopData> = (expand::cutting(d).loops.iter().cloned())
        .map(|l| LoopData {
            id: ObjectId::NONE,
            grp: None,
            ..l
        })
        .collect();
    let start = |l: &LoopData| l.start.map_or((0, -1.0), |s| (s.node, s.at));
    all.sort_by(|a, b| {
        (&*a.pts, &a.ops, &a.name)
            .cmp(&(&*b.pts, &b.ops, &b.name))
            .then(start(a).partial_cmp(&start(b)).unwrap())
    });
    all
}

/// How the cutting of two programs differs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Work {
    /// The same lines.
    Same,
    /// The same moves, in another order or the other way along.
    Order,
    /// Cut as deep everywhere, but a cut goes in at another point of its outline.
    Entry,
    /// The first cuts this much deeper somewhere, or the second does (mm).
    Other(f64, f64),
}

/// A square of 0.5 mm.
type Square = (i64, i64);

/// How deep the tool's middle comes at each square it goes through.
fn depths(o: &Output) -> BTreeMap<Square, f64> {
    let mut out = BTreeMap::new();
    for m in o.moves.iter().filter(|m| m.cut) {
        let n = ((m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) / 0.1)
            .ceil()
            .max(1.0);
        for k in 0..=n as usize {
            let at = |c: usize| m.from[c] + (m.to[c] - m.from[c]) * k as f64 / n;
            let square = |v: f64| (v * 2.0).floor() as i64;
            let z: &mut f64 = out.entry((square(at(0)), square(at(1)))).or_insert(0.0);
            *z = z.min(at(2));
        }
    }
    out.retain(|_, z| *z < -1e-6);
    out
}

/// How much deeper `a` comes somewhere than `b` does there or right beside it.
fn deeper(a: &BTreeMap<Square, f64>, b: &BTreeMap<Square, f64>) -> f64 {
    let near = |(x, y): Square| {
        let around = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j)));
        around
            .filter_map(|k| b.get(&k))
            .copied()
            .fold(0.0, f64::min)
    };
    a.iter().map(|(k, z)| near(*k) - z).fold(0.0, f64::max)
}

/// Compares what two programs cut.
pub(super) fn work(a: &Output, b: &Output) -> Work {
    if a.lines == b.lines {
        return Work::Same;
    }
    let moves = |o: &Output| {
        let um = |p: [f64; 3]| p.map(|v| (v * 1000.0).round() as i64);
        let cuts = o.moves.iter().filter(|m| m.cut);
        let mut all: Vec<_> = cuts
            .map(|m| (um(m.from), um(m.to)))
            // straight down is where a cut goes in
            .filter(|(a, b)| a[..2] != b[..2])
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        all.sort_unstable();
        all
    };
    if moves(a) == moves(b) {
        return Work::Order;
    }
    let (x, y) = (depths(a), depths(b));
    let (lost, added) = (deeper(&x, &y), deeper(&y, &x));
    match lost.max(added) < 0.02 {
        true => Work::Entry,
        false => Work::Other(lost, added),
    }
}

/// Whether two projects cut the same, whatever the order: or neither has a program, for the same reason.
pub(super) fn same_work(a: &ProjectData, b: &ProjectData) -> bool {
    match (generate(a, Units::Metric), generate(b, Units::Metric)) {
        (Ok(a), Ok(b)) => !matches!(work(&a, &b), Work::Other(..)),
        (Err(a), Err(b)) => a == b,
        _ => false,
    }
}

/// Whether two projects have the same program to the last byte, in mm and in inches; with a Draw operation, which goes by the order of
/// the shapes, whether they cut the same.
pub(super) fn keeps_program(a: &ProjectData, b: &ProjectData) -> bool {
    let same = |u| program(a, u) == program(b, u);
    let draws = a.ops.iter().any(|o| o.p.kind == OpKind::Draw);
    (same(Units::Metric) && same(Units::Imperial)) || (draws && same_work(a, b))
}

/// Makes a group of `sel` with the Group command, or of one shape with `parts::make_part`: the command wants two.
fn group(d: &ProjectData, sel: &Selection) -> ProjectData {
    if sel.len() == 1 {
        let mut d = d.clone();
        parts::make_part(&mut d, sel, "").unwrap();
        return d;
    }
    let file = ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut doc = Document::new(file, String::new());
    groups::group(&mut doc, sel).unwrap();
    doc.data().clone()
}

/// The kinds that cut shapes; Relief and Photo cut a model or a picture.
pub(super) fn shape_kinds() -> impl Iterator<Item = OpKind> {
    (OpKind::ALL.into_iter()).filter(|k| !matches!(k, OpKind::Relief | OpKind::Photo))
}

/// A 3 × 3 grid of equal shapes, all in one operation of `kind`: distances tie everywhere.
pub(super) fn grid(kind: OpKind) -> ProjectData {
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

pub(super) struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) % n as u64) as usize
    }
}

#[test]
fn a_group_cuts_what_its_shapes_cut_loose() {
    for kind in shape_kinds() {
        let d = grid(kind);
        let before = generate(&d, Units::Metric).unwrap();
        assert!(before.gcode().contains("G1 "), "{kind:?} cuts something");
        for sel in PICKS {
            let g = group(&d, &pick(sel));
            assert_eq!(g.instances.len(), 1);
            assert_eq!(shapes_cut(&g), shapes_cut(&d), "{kind:?} {sel:?}");
            let same = work(&before, &generate(&g, Units::Metric).unwrap());
            // the others visit places by where they are (`toolpath::order`)
            let draw = kind == OpKind::Draw && same == Work::Order;
            assert!(same == Work::Same || draw, "{kind:?} {sel:?}: {same:?}");
        }
    }
}

#[test]
fn random_groups_that_are_broken_up_give_the_shapes_back() {
    for seed in 0..300 {
        let mut rng = Rng(seed);
        let mut d = grid(OpKind::Online);
        let want = shapes_cut(&d);
        let mut made = vec![];
        for _ in 0..1 + rng.below(4) {
            let sel: Selection = (d.loops.iter().map(|l| l.id))
                .filter(|_| rng.below(3) == 0)
                .collect();
            made.extend(parts::make_part(&mut d, &sel, ""));
            assert_eq!(shapes_cut(&d), want, "seed {seed}");
        }
        while !made.is_empty() {
            let id = made.swap_remove(rng.below(made.len()));
            parts::break_into_shapes(&mut d, id);
            assert_eq!(shapes_cut(&d), want, "seed {seed}");
        }
        assert!(
            d.parts.is_empty() && d.loops.len() == want.len(),
            "seed {seed}"
        );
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
            l.start = shapes::places::nearest(l, middle);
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
                let g = group(&d, &pick(sel));
                let after = program(&g, units).unwrap();
                let diff = (before.0.lines().zip(after.0.lines())).find(|(a, b)| a != b);
                assert!(after == before, "seed {seed} {units:?} {sel:?}: {diff:?}");
            }
        }
    }
}
