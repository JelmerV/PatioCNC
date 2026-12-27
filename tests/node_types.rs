//! Node types (curves everywhere AC1b) are part of a drawing and nothing of its geometry: setting them on a cut drawing changes
//! no program, no operation's key and no linked feature, marks nothing out of date, and still is a step, saved and undone.
use patiocnc_core::commands::{self, curves};
use patiocnc_core::curve::{Contour, JoinEnds, NodeType};
use patiocnc_core::document::Document;
use patiocnc_core::drawing_export::{encode, Format};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::{generate, load_project, machines, save_project, stale, toolpath, Units};
use std::collections::BTreeSet;

/// A closed outline of a line, an arc and three cubics, 40 by 50 mm times `k`: its nodes can be of every type.
fn leaf(x: f64, k: f64) -> Contour {
    let at = |u: f64, v: f64| [x + k * u, 30.0 + k * v];
    Contour::new(at(0.0, 0.0))
        .line(at(30.0, 0.0))
        .arc(at(40.0, 20.0), 0.5)
        .cubic(at(38.0, 32.0), at(30.0, 50.0), at(20.0, 50.0))
        .cubic(at(10.0, 50.0), at(4.0, 40.0), at(2.0, 30.0))
        .cubic(at(0.0, 20.0), at(0.0, 10.0), at(0.0, 0.0))
        .close()
        .expect("closes")
}

/// Three leaves, one cut outside with tabs, one pocketed and a small one V-carved, and a linked offset of the first.
fn design() -> (Document, Vec<ObjectId>) {
    let mut d = Document::new(shapes::blank_project(), String::new());
    let mut ids = vec![];
    for (k, (kind, size)) in [
        (OpKind::Outside, 1.0),
        (OpKind::Pocket, 1.0),
        (OpKind::VCarve, 0.2),
    ]
    .into_iter()
    .enumerate()
    {
        let id = curves::add_contour(&mut d, leaf(10.0 + 60.0 * k as f64, size))
            .expect("adds")
            .value;
        commands::add_operation(&mut d, &Selection::from([id]), kind).expect("an operation");
        ids.push(id);
    }
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source: ids[0],
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    commands::linked::put(&mut d, None, offset, None)
        .expect("applies")
        .value
        .expect("a linked offset");
    (d, ids)
}

fn keys(d: &ProjectData) -> Vec<toolpath::OpKey> {
    let mut m = d.machine_or_default().into_owned();
    machines::normalize(&mut m);
    toolpath::op_keys(d, &m, Units::Metric)
}

fn program(d: &ProjectData, units: Units) -> String {
    generate(d, units).expect("generates").gcode()
}

/// The drawing without the types of its nodes.
fn plain(d: &ProjectData) -> ProjectData {
    let mut d = d.clone();
    for l in &mut d.loops {
        if let Some((c, ce)) = l.native().map(|n| (n.contour().clone(), n.error_bound())) {
            l.set_native(c.with_types(vec![]).expect("none"), ce)
                .expect("sets");
        }
    }
    d
}

#[test]
fn a_type_alone_changes_the_file_and_nothing_that_is_cut() {
    let (mut d, ids) = design();
    let before = d.data().clone();
    let programs = [Units::Metric, Units::Imperial].map(|u| program(&before, u));
    let steps = d.history().undo_len();
    // corners move no point; node 4 of the leaf is in line already, so smooth moves none either
    for &id in &ids {
        for (n, t) in [
            (3, NodeType::Corner),
            (2, NodeType::Corner),
            (4, NodeType::Smooth),
        ] {
            curves::set_node_types(&mut d, id, &BTreeSet::from([n]), t).expect("sets");
        }
    }
    assert!(d.history().undo_len() > steps);
    let after = d.data().clone();
    assert_ne!(before.loops, after.loops);
    assert_ne!(save_project(d.file()).unwrap(), {
        d.undo(Scope::All).expect("undo");
        save_project(d.file()).unwrap()
    });
    while d.history().undo_len() > steps {
        d.undo(Scope::All).expect("undo");
    }
    assert_eq!(d.data().loops, before.loops);

    // nothing else in the drawing moved: the linked offset is the same, and only the types differ
    assert_eq!(plain(&after).loops, before.loops);
    assert_eq!(after.groups, before.groups);
    assert_eq!(keys(&before), keys(&after));
    assert!(stale::stale_ops(&before, &after).is_empty());
    for (units, was) in [Units::Metric, Units::Imperial].into_iter().zip(&programs) {
        assert!(program(&after, units) == *was, "another program");
    }
}

#[test]
fn a_symmetric_node_is_saved_and_opened_with_the_program_it_had() {
    let (mut d, ids) = design();
    let all = BTreeSet::from([2, 3, 4]);
    let r = curves::set_node_types(&mut d, ids[1], &all, NodeType::Symmetric).expect("sets");
    // the arc is beside node 2
    assert_eq!((r.value.set, r.value.refused.len()), (2, 1));
    let was = program(d.data(), Units::Metric);
    let text = save_project(d.file()).expect("saves");
    assert!(text.contains(r#""n":""#));
    let back = load_project(&text).expect("opens");
    assert_eq!(back.data.loops, d.data().loops);
    let c = curves::contour_of(&d, ids[1]).expect("a curve");
    assert_eq!(c.types()[3..], [NodeType::Symmetric; 2]);
    assert!(program(&back.data, Units::Metric) == was, "another program");
    assert!(
        program(&plain(&back.data), Units::Metric) == was,
        "another program"
    );
}

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }
}

/// One random edit of a random loose curve; `Err` with what was refused.
fn edit(r: &mut Rng, d: &mut Document) -> Result<(), String> {
    let results: BTreeSet<ObjectId> = (d.data().loops.iter())
        .filter(|l| shapes::linked::is_result(d.data(), l))
        .map(|l| l.id)
        .collect();
    let loose = |l: &&patiocnc_core::model::LoopData| l.is_native() && !results.contains(&l.id);
    let ids: Vec<ObjectId> = d.data().loops.iter().filter(loose).map(|l| l.id).collect();
    let (a, b) = (ids[r.below(ids.len())], ids[r.below(ids.len())]);
    let count = |id| curves::contour_of(d, id).expect("a curve").node_count();
    // one past the last now and then
    let (n, m) = (r.below(count(a) + 1), r.below(count(b) + 1));
    let how = [JoinEnds::Middle, JoinEnds::Line][r.below(2)];
    let some = BTreeSet::from([n, r.below(count(a))]);
    let refit = r.below(2) == 0;
    let t = [NodeType::Corner, NodeType::Smooth, NodeType::Symmetric][r.below(3)];
    match r.below(8) {
        0 | 1 => curves::set_node_types(d, a, &some, t).map(drop),
        2 => curves::delete_nodes(d, a, &some, refit).map(drop),
        3 => curves::delete_segment(d, a, n).map(drop),
        4 => curves::break_at_node(d, a, n).map(drop),
        5 => curves::reverse_curves(d, &Selection::from([a])).map(drop),
        6 => {
            let ends = |id, k| {
                let last = curves::contour_of(d, id).map_or(0, |c| c.segs.len());
                [0, last][k % 2]
            };
            let (p, q) = (ends(a, n), ends(b, if a == b { n + 1 } else { m }));
            curves::join_nodes(d, (a, p), (b, q), how).map(drop)
        }
        _ => {
            let c = curves::contour_of(d, a).expect("a curve");
            let Ok((c, _)) = c.split(n % c.segs.len(), 0.2 + 0.6 * r.unit()) else {
                return Err("split".into());
            };
            curves::set_contour(d, a, c, false).map(drop)
        }
    }
    .map_err(|e| e.to_string())
}

#[test]
fn random_node_edits_are_whole_steps_and_leave_a_project_that_opens() {
    let (mut made, mut refused) = (0, 0);
    for seed in 1..=10u64 {
        let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (mut d, _) = design();
        let first = d.data().clone();
        let start = d.history().undo_len();
        for step in 0..20 {
            let (before, steps) = (d.data().clone(), d.history().undo_len());
            let at = format!("seed {seed} step {step}");
            match edit(&mut r, &mut d) {
                Ok(()) => {
                    made += 1;
                    let one = d.history().undo_len() - steps;
                    assert_eq!(one, usize::from(*d.data() != before), "{at}");
                }
                Err(why) => {
                    refused += 1;
                    assert!(!why.is_empty());
                    assert!(*d.data() == before, "{at}: changed though refused: {why}");
                    assert_eq!(d.history().undo_len(), steps, "{at}");
                }
            }
            for l in d.data().loops.iter().filter(|l| l.is_native()) {
                let c = l.native().expect("native").contour();
                c.validate().expect("valid");
                for (n, t) in c.types().iter().enumerate() {
                    assert_eq!(c.node_type(n), Some(*t), "{at}");
                }
                assert!(l.closed() || l.start.is_none(), "{at}");
            }
            // a shape made here is cut by what its source was cut by
            let known = |id| before.loops.iter().any(|l| l.id == id);
            let new = d.data().loops.iter().filter(|l| !known(l.id));
            for l in new.filter(|l| !shapes::linked::is_result(d.data(), l)) {
                assert!(!l.ops.is_empty(), "{at}");
            }
            let back = load_project(&save_project(d.file()).expect("saves")).expect("opens");
            assert!(
                back.data.loops == d.data().loops,
                "{at}: read back otherwise"
            );
            assert!(back.data.ops == d.data().ops, "{at}: read back otherwise");
        }
        while d.history().undo_len() > start {
            d.undo(Scope::All).expect("undo");
        }
        assert!(d.data().loops == first.loops, "seed {seed}: undone");
        assert!(d.data().ops == first.ops, "seed {seed}: undone");
    }
    assert!(made > 60 && refused > 20, "{made} made, {refused} refused");
}

/// The types are the drawing's own: an SVG or DXF file of it is the same without them, and a placed group shows its curves with them.
#[test]
fn an_exported_drawing_is_the_same_with_and_without_types() {
    let (mut d, ids) = design();
    let all = BTreeSet::from([3, 4]);
    curves::set_node_types(&mut d, ids[1], &all, NodeType::Symmetric).expect("sets");
    curves::set_node_types(&mut d, ids[2], &all, NodeType::Corner).expect("sets");
    let sel = Selection::from([ids[1], ids[2]]);
    assert!(commands::groups::group(&mut d, &sel).is_ok());
    let typed = d.data();
    let types = |d: &ProjectData| -> Vec<Vec<NodeType>> {
        let shapes = patiocnc_core::expand::for_display(d).shapes;
        let of = |l: &patiocnc_core::model::LoopData| {
            let c = l.native().map(|n| n.contour().types().to_vec());
            c.filter(|t| !t.is_empty())
        };
        shapes.iter().filter_map(|s| of(&s.geometry)).collect()
    };
    let [a, b] = &types(typed)[..] else {
        panic!("two curves with types: {:?}", types(typed));
    };
    assert_eq!(a[3..], [NodeType::Symmetric; 2]);
    assert_eq!(b[3..], [NodeType::Corner; 2]);
    let mut bare = plain(typed);
    for l in bare.parts.iter_mut().flat_map(|p| &mut p.loops) {
        let n = l.native().expect("a curve");
        let (c, ce) = (n.contour().clone(), n.error_bound());
        l.set_native(c.with_types(vec![]).expect("none"), ce)
            .expect("sets");
    }
    assert!(types(&bare).is_empty());
    for format in [Format::Svg, Format::Dxf] {
        let file = encode(typed, None, format).expect("a file");
        assert!(Some(file) == encode(&bare, None, format), "{format:?}");
    }
    assert!(program(typed, Units::Metric) == program(&bare, Units::Metric));
}
