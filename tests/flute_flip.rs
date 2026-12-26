//! Flipped flute paths (`Flute.flip`): the flip moves the taper's *in* to the other end of one path, in the cut and in the cache,
//! costs nothing when unused, and follows its shape through undo, copies, arrays, Parts, deleting and loading.
use super::cache::{assert_outputs_identical, golden_machine};
use patiocnc_core::commands::{self, arrays, modify, parts as part_cmds, project};
use patiocnc_core::document::Document;
use patiocnc_core::expand;
use patiocnc_core::flute::{flips, Curve, Flute, Profile, Wave};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{GridArray, Operation, ProjectData, ProjectFile, Units};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::toolpath::{generate_cached, op_keys, Cache, Cancel};
use patiocnc_core::{generate, load_project, machines, parts, save_project, shapes};

const X0: f64 = 20.0;
const X1: f64 = 120.0;
const DEPTH: f64 = 2.0;

pub(crate) fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}
pub(crate) fn sel(ids: &[ObjectId]) -> Selection {
    ids.iter().copied().collect()
}
fn op1() -> OperationId {
    OperationId::from_wire(1).unwrap()
}

/// Three lines from X 20 to X 120 at Y 20, 40 and 60 (shapes 1, 2 and 3), cut by one flute that comes in over 30 mm and goes out
/// over 5.
pub(crate) fn project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    (d.stock.w, d.stock.h) = (280.0, 180.0);
    let ball = d.tools.iter().find(|t| t.shape == "ball").unwrap();
    let mut p = shapes::default_op_params(&ball.id);
    p.kind = OpKind::Flute;
    p.depth = DEPTH;
    p.pass_depth = Some(DEPTH);
    p.flute = Some(Flute {
        profile: Profile::Taper {
            inl: 30.0,
            out: 5.0,
            curve: Curve::Linear,
        },
        ..Flute::default()
    });
    d.ops.clear();
    d.loops.clear();
    d.ops.push(Operation {
        name: String::new(),
        id: op1(),
        p,
    });
    for (k, y) in [20.0, 40.0, 60.0].into_iter().enumerate() {
        let mut l = shapes::new_poly(&[[X0, y], [X1, y]], false, Some(op1())).unwrap();
        l.id = id(k as u64 + 1);
        d.loops.push(l);
    }
    (d.sid, d.oid) = (3, 1);
    f
}

pub(crate) fn flute_mut(d: &mut ProjectData) -> &mut Flute {
    d.ops[0].p.flute.as_mut().unwrap()
}

fn flip_list(d: &ProjectData) -> Vec<u64> {
    let f = d.ops[0].p.flute.as_ref().unwrap();
    f.flip.iter().map(|i| i.get()).collect()
}

/// Flips `ids` in the document, as the card does.
fn flip(doc: &mut Document, ids: &[ObjectId]) {
    commands::edit_operation(doc, None, op1(), false, |o| {
        o.p.flute.as_mut().unwrap().toggle_flip(ids)
    })
    .unwrap();
}

/// The horizontal lines as they are cut, bottom to top, each with whether the long taper is at its right end; a line is read
/// `DEPTH / 6` deep or so 5 mm from the end with the long taper and at its full depth 5 mm from the other.
fn cuts(d: &ProjectData) -> Vec<(i64, bool)> {
    let out = generate(d, Units::Metric).unwrap();
    // what the text says, not what the generator meant
    let text = patiocnc_core::replay::replay(&out.lines, d);
    let mut rows: std::collections::BTreeMap<(i64, i64), Vec<[f64; 3]>> = Default::default();
    for m in text.moves.iter().filter(|m| m.cut && m.to[2] <= 0.0) {
        if (m.from[1] - m.to[1]).abs() < 1e-6 && (m.from[0] - m.to[0]).abs() > 1e-6 {
            // a row is a line of 100 mm: rows side by side differ in the hundreds of X
            let x = m.from[0].min(m.to[0]);
            let col = ((x - X0) / 110.0).floor() as i64;
            let row = rows
                .entry(((m.to[1] * 1000.0).round() as i64, col))
                .or_default();
            row.extend([m.from, m.to]);
        }
    }
    rows.into_iter()
        .map(|((y, _), pts)| {
            let ends = pts
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
            // the end of the longer slope: how far from each end the full depth begins
            let deep = pts
                .iter()
                .filter(|p| p[2] < -DEPTH + 1e-6)
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
            let (left, right) = (deep.0 - ends.0, ends.1 - deep.1);
            assert!(
                ((left - 30.0).abs() < 0.01 && (right - 5.0).abs() < 0.01)
                    || ((left - 5.0).abs() < 0.01 && (right - 30.0).abs() < 0.01),
                "row {y}: tapers of {left} and {right} mm"
            );
            (y, right > left)
        })
        .collect()
}

pub(crate) fn turned(d: &ProjectData) -> Vec<bool> {
    cuts(d).into_iter().map(|c| c.1).collect()
}

#[test]
fn a_flip_moves_the_taper_to_the_other_end_of_that_path_only() {
    let mut f = project();
    assert_eq!(turned(&f.data), [false, false, false]);
    flute_mut(&mut f.data).flip = vec![id(2)];
    assert_eq!(turned(&f.data), [false, true, false]);
    // the same in a pattern: the depth turns round and the side offset stays where it was
    flute_mut(&mut f.data).side = Some(Wave {
        shape: Default::default(),
        amp: 2.0,
        len: 20.0,
        phase: 0.0,
    });
    let flipped = generate(&f.data, Units::Metric).unwrap();
    flute_mut(&mut f.data).flip.clear();
    let plain = generate(&f.data, Units::Metric).unwrap();
    let xy = |o: &patiocnc_core::Output| {
        let mut v: Vec<_> = o
            .moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| [m.to[0], m.to[1]].map(|v| (v * 1000.0).round() as i64))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    assert_ne!(plain.lines, flipped.lines);
    let (a, b) = (xy(&plain), xy(&flipped));
    let near = |p: &[i64; 2], v: &[[i64; 2]]| {
        v.iter()
            .any(|q| (p[0] - q[0]).abs() < 300 && (p[1] - q[1]).abs() < 300)
    };
    assert!(a.iter().all(|p| near(p, &b)) && b.iter().all(|p| near(p, &a)));
}

#[test]
fn a_flip_refreshes_the_cached_operation_and_a_new_id_does_not() {
    let (cache, never) = (Cache::new(), Cancel::never());
    let mut d = project().data;
    let run = |d: &ProjectData| {
        let before = cache.stats().prepare_runs;
        let out = generate_cached(d, Units::Metric, &cache, &never).unwrap();
        let cold = generate_cached(d, Units::Metric, &Cache::disabled(), &never).unwrap();
        assert_outputs_identical("cached and not", &cold, &out);
        (out, cache.stats().prepare_runs - before)
    };
    let machine = d.machine.clone().unwrap();
    let keys = |d: &ProjectData| op_keys(d, &machine, Units::Metric);
    let (plain, first) = run(&d);
    assert_eq!((first, run(&d).1), (1, 0));
    let key = keys(&d);

    flute_mut(&mut d).flip = vec![id(1)];
    assert_ne!(keys(&d), key, "the stale check sees the flip");
    let (one, runs) = run(&d);
    assert_eq!(runs, 1);
    assert_ne!(one.lines, plain.lines);
    // another path of the same three
    let one_key = keys(&d);
    flute_mut(&mut d).flip = vec![id(3)];
    assert_ne!(keys(&d), one_key);
    let (three, runs) = run(&d);
    assert_eq!(runs, 1);
    assert_ne!(three.lines, one.lines);
    // the same path under another id is the same cut
    let same = keys(&d);
    d.loops[2].id = id(77);
    flute_mut(&mut d).flip = vec![id(77)];
    assert_eq!(keys(&d), same);
    assert_eq!(run(&d).1, 0);
    // a flip that names nothing, and one of a path whose ends are the same, change nothing
    flute_mut(&mut d).flip = vec![id(500)];
    assert_eq!(keys(&d), key);
    flute_mut(&mut d).flip = vec![id(1)];
    flute_mut(&mut d).profile = Profile::Constant;
    let flat = keys(&d);
    flute_mut(&mut d).flip.clear();
    assert_eq!(keys(&d), flat);
}

#[test]
fn a_project_without_flips_is_written_and_cut_as_before() {
    let f = project();
    let json = save_project(&f).unwrap();
    assert!(!json.contains("flip") && !json.contains("turned"));
    // a project of an earlier version, whose flute has no such key
    let old = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/flute_column.project.json"
    ))
    .unwrap();
    assert!(!old.contains("flip"));
    let loaded = load_project(&old).unwrap();
    let saved = save_project(&loaded).unwrap();
    assert!(!saved.contains("flip") && !saved.contains("turned"));
    let again = load_project(&saved).unwrap();
    assert_eq!(save_project(&again).unwrap(), saved);
    // with flips the key is there and comes back
    let mut f = f;
    flute_mut(&mut f.data).flip = vec![id(2), id(3)];
    let json = save_project(&f).unwrap();
    assert!(json.contains("flip") && !json.contains("turned"));
    assert_eq!(flip_list(&load_project(&json).unwrap().data), [2, 3]);
}

#[test]
fn loading_drops_the_flips_that_name_no_one_shape() {
    let mut f = project();
    flute_mut(&mut f.data).flip = vec![id(9), id(2), id(2), id(1), id(4)];
    // shape 1 twice, one shape with no id yet, and an id that is free (4, the next to be handed out)
    let mut twin = f.data.loops[0].clone();
    shapes::translate(&mut twin, 0.0, 70.0);
    f.data.loops.push(twin.clone());
    twin.id = ObjectId::NONE;
    shapes::translate(&mut twin, 0.0, 20.0);
    f.data.loops.push(twin);
    // (and the number of a shape that has no id)
    flute_mut(&mut f.data).flip.push(ObjectId::NONE);
    let json = serde_json::to_string(&f).unwrap();
    let back = load_project(&json).unwrap();
    assert_eq!(flip_list(&back.data), [2]);
    assert_eq!(turned(&back.data), [false, true, false, false, false]);
}

#[test]
fn a_flip_is_one_step_and_undo_and_redo_carry_it() {
    let before = project();
    let mut doc = Document::new(before.clone(), String::new());
    flip(&mut doc, &[id(2), id(3)]);
    assert_eq!(turned(doc.data()), [false, true, true]);
    assert!(doc.undo(Scope::All).is_some());
    assert!(doc.data() == &before.data);
    assert!(doc.redo(Scope::All).is_some());
    assert_eq!(turned(doc.data()), [false, true, true]);
    flip(&mut doc, &[id(2)]);
    assert_eq!(flip_list(doc.data()), [3]);
}

#[test]
fn a_deleted_shape_takes_its_flip_with_it_and_undo_brings_both_back() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2), id(3)]);
    let before = doc.data().clone();
    commands::delete_selection(&mut doc, &sel(&[id(2)])).unwrap();
    assert_eq!(flip_list(doc.data()), [3]);
    // the ordinal moves with the shape: the third line is now the second
    assert_eq!(turned(doc.data()), [false, true]);
    doc.undo(Scope::All);
    assert_eq!(doc.data(), &before);
    // the same through an edit on a working copy (a combine, a cut, a clean-up)
    commands::scripted::run(&mut doc, None, |d| {
        d.loops.retain(|l| l.id != id(3));
    })
    .unwrap();
    assert_eq!(flip_list(doc.data()), [2]);
    doc.undo(Scope::All);
    assert_eq!(doc.data(), &before);
}

/// The shapes of a Part go with its last instance, and their flips with them.
#[test]
fn a_deleted_part_takes_the_flips_of_its_shapes_with_it() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2), id(3)]);
    let first = part_cmds::make_part(&mut doc, &sel(&[id(2)]))
        .unwrap()
        .value
        .unwrap();
    let second = *modify::duplicate(&mut doc, &sel(&[first]))
        .unwrap()
        .value
        .first()
        .unwrap();
    commands::delete_selection(&mut doc, &sel(&[first])).unwrap();
    assert_eq!(flip_list(doc.data()), [2, 3], "one instance is left");
    let before = doc.data().clone();
    commands::delete_selection(&mut doc, &sel(&[second])).unwrap();
    assert!(doc.data().parts.is_empty());
    assert_eq!(flip_list(doc.data()), [3]);
    doc.undo(Scope::All);
    assert_eq!(doc.data(), &before);
}

/// Trimming a line where another begins joins the two: the long taper stays at the end where it was, flipped or not.
#[test]
fn a_path_joined_by_a_trim_keeps_its_ends() {
    use patiocnc_core::trim;
    for (flipped, long_end) in [(false, [20.0, 20.0]), (true, [70.0, 90.0])] {
        let mut f = project();
        f.data.loops.truncate(2);
        // the second line starts on the first one, at X 70, and goes up
        let mut up = shapes::new_poly(&[[70.0, 20.0], [70.0, 90.0]], false, Some(op1())).unwrap();
        up.id = id(2);
        f.data.loops[1] = up;
        if flipped {
            flute_mut(&mut f.data).flip = vec![id(1), id(2)];
        }
        let mut doc = Document::new(f, String::new());
        let plan = trim::plan_trim(&doc.data().loops, 0, [100.0, 20.0]).unwrap();
        let pieces = trim::trimmed_shapes(&doc.data().loops[0], &plan);
        commands::trim::trim(&mut doc, id(1), pieces).unwrap();
        assert_eq!(doc.data().loops.len(), 1);
        // how deep it is cut 10 mm in from each end, as the program is read back: a third of the way down the long taper
        let out = generate(doc.data(), Units::Metric).unwrap();
        let text = patiocnc_core::replay::replay(&out.lines, doc.data());
        let deepest = |p: [f64; 2]| {
            text.moves
                .iter()
                .filter(|m| m.cut)
                .flat_map(|m| {
                    let (a, b) = (m.from, m.to);
                    (0..=200).map(move |k| {
                        let t = k as f64 / 200.0;
                        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
                    })
                })
                .filter(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.4)
                .map(|q| -q[2])
                .fold(0.0, f64::max)
        };
        let (a, b) = (deepest([30.0, 20.0]), deepest([70.0, 80.0]));
        let (long, short) = if long_end == [20.0, 20.0] {
            (a, b)
        } else {
            (b, a)
        };
        assert!((long - DEPTH / 3.0).abs() < 0.06, "{flipped}: {long}");
        assert!((short - DEPTH).abs() < 0.01, "{flipped}: {short}");
    }
}

#[test]
fn a_copied_shape_is_flipped_as_its_original() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2)]);
    let made = modify::duplicate(&mut doc, &sel(&[id(1), id(2)]))
        .unwrap()
        .value;
    commands::translate_selection(&mut doc, &made, 0.0, 70.0).unwrap();
    assert_eq!(turned(doc.data()), [false, true, false, false, true]);
    doc.undo(Scope::All);
    doc.undo(Scope::All);
    assert_eq!(flip_list(doc.data()), [2]);

    // top to bottom, 10 mm above: the lines at 40 and 60 come back at 110 and 90, their points in the same order
    modify::mirror_copy(&mut doc, &sel(&[id(2), id(3)]), false, 30.0).unwrap();
    assert_eq!(
        cuts(doc.data()),
        [
            (20_000, false),
            (40_000, true),
            (60_000, false),
            (90_000, false),
            (110_000, true)
        ]
    );
    doc.undo(Scope::All);

    let shift = [arrays::Step::Shift(0.0, 70.0)];
    arrays::copy_steps(&mut doc, &sel(&[id(1), id(2)]), &shift, [0.0; 2], [0.0; 2]).unwrap();
    assert_eq!(turned(doc.data()), [false, true, false, false, true]);
}

pub(crate) fn grid() -> GridArray {
    GridArray {
        cols: 1,
        rows: 2,
        sy: 30.0,
        ..Default::default()
    }
}

#[test]
fn every_copy_of_a_live_array_is_flipped_and_stays_so_when_flattened() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2)]);
    arrays::create_for(&mut doc, &sel(&[id(2), id(3)]), grid(), false).unwrap();
    // 20, 40, 60, and the copies at 90 and 110
    let rows = [false, true, false, true, false];
    assert_eq!(turned(doc.data()), rows);
    assert_eq!(flip_list(doc.data()), [2], "one flip for all of them");
    let array = doc.data().arrays[0].id;
    let made = arrays::flatten(&mut doc, array).unwrap().value;
    assert_eq!((made.len(), doc.data().arrays.len()), (2, 0));
    assert_eq!(flip_list(doc.data()).len(), 2);
    assert_eq!(turned(doc.data()), rows);
}

#[test]
fn expanding_twice_is_expanding_once() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2)]);
    let once = expand::cutting(doc.data()).into_owned();
    assert_eq!(expand::cutting(&once).into_owned(), once);
    arrays::create_for(&mut doc, &sel(&[id(2)]), grid(), false).unwrap();
    let once = expand::cutting(doc.data()).into_owned();
    assert_eq!(flip_list(&once).len(), 2);
    assert_eq!(expand::cutting(&once).into_owned(), once);
    assert_eq!(expand::for_cutting(doc.data()).as_ref(), &once);
    // by layer, as well as by a link of its own
    let mut d = project().data;
    flute_mut(&mut d).flip = vec![id(3)];
    let linked = turned(&d);
    let layer = d.layer_of(&d.loops[0]);
    d.ops[0].p.layers = vec![layer];
    for l in &mut d.loops {
        l.set_operation(None);
    }
    assert_eq!(turned(&d), linked);
    assert_eq!(linked, [false, false, true]);
}

#[test]
fn a_flip_follows_its_path_into_a_part_and_out_again() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2)]);
    let inst = part_cmds::make_part(&mut doc, &sel(&[id(1), id(2)]))
        .unwrap()
        .value
        .unwrap();
    assert_eq!(turned(doc.data()), [false, true, false]);
    // one flip for both placements
    let second = modify::duplicate(&mut doc, &sel(&[inst])).unwrap().value;
    commands::translate_selection(&mut doc, &second, 0.0, 70.0).unwrap();
    let five = [false, true, false, false, true];
    assert_eq!(turned(doc.data()), five);
    assert_eq!(flip_list(doc.data()), [2]);
    // the card's count and what a selected instance reaches
    let f = flips(doc.data(), op1(), &second);
    assert_eq!((f.paths, f.flipped), (3, 1));
    assert_eq!(f.selected, [id(1), id(2)]);

    // of its own: the copy keeps the flip, and turning it back leaves the other instance as it is
    part_cmds::make_unique(&mut doc, &second).unwrap();
    assert_eq!(turned(doc.data()), five);
    let own = flips(doc.data(), op1(), &second).selected;
    assert!(!own.contains(&id(2)));
    flip(&mut doc, &own);
    assert_eq!(turned(doc.data()), [false, true, false, true, false]);
    doc.undo(Scope::All);

    // broken into shapes
    part_cmds::break_into_shapes(&mut doc, &second).unwrap();
    assert_eq!(turned(doc.data()), five);

    // edited in place: a flip made on another drawing's path in the group editor stays, and so does one outside the Part
    flip(&mut doc, &[id(3)]);
    let sub = parts::edit_session(doc.data(), inst).unwrap();
    let mut session = doc.session(sub);
    flip(&mut session, &[id(1)]);
    commands::translate_selection(&mut session, &sel(&[id(1)]), 0.0, 5.0).unwrap();
    commands::scripted::run(&mut session, None, |d| d.notes.push('x')).unwrap();
    let sub = session.data().clone();
    part_cmds::commit_session(&mut doc, inst, "", &sub).unwrap();
    assert_eq!(turned(doc.data()), [true, true, true, false, true]);
}

#[test]
fn a_copied_operation_keeps_its_flips_and_a_new_one_has_none() {
    let mut doc = Document::new(project(), String::new());
    flip(&mut doc, &[id(2)]);
    project::duplicate_operation(&mut doc, op1()).unwrap();
    let of = |d: &ProjectData, k: usize| d.ops[k].p.flute.as_ref().unwrap().flip.clone();
    assert_eq!(of(doc.data(), 1), [id(2)]);
    doc.undo(Scope::All);
    commands::add_operation(&mut doc, &sel(&[id(1), id(2)]), OpKind::Flute).unwrap();
    assert_eq!(doc.data().ops.len(), 2);
    assert!(of(doc.data(), 1).is_empty());
    assert_eq!(of(doc.data(), 0), [id(2)]);
}

/// A drill point that a Drill shares with the flute, before, between or after its paths, by link or by layer, says nothing and moves no
/// flip: the paths are cut as they are without the point, in the one program and in the files of a split.
#[test]
fn a_drill_point_among_the_paths_moves_no_flip() {
    use patiocnc_core::split::{generate_files, Split};
    use patiocnc_core::toolpath::{Move, NoteCode, Output};
    let flute_moves = |out: &Output| -> Vec<Move> {
        let own = out.moves.iter().filter(|m| m.cut && m.op == 0);
        own.cloned().collect()
    };
    // the file of the flute without its comments, which count the operations of the whole job
    let words = |out: &Output| -> Vec<String> {
        let own = out.lines.iter().filter(|l| !l.starts_with('('));
        own.cloned().collect()
    };
    let drill = OperationId::from_wire(2);
    for by_layer in [false, true] {
        for (at, flipped) in (0..4).flat_map(|at| (1..4).map(move |n| (at, n))) {
            let mut f = project();
            let d = &mut f.data;
            flute_mut(d).flip = vec![id(flipped)];
            let mut o = d.ops[0].clone();
            o.id = drill.unwrap();
            (o.p.kind, o.p.flute) = (OpKind::Drill, None);
            d.ops.push(o);
            d.oid = 2;
            // the Drill has work of its own, so that there is one without the point as well
            let mut hole = shapes::new_point([150.0, 30.0], drill);
            hole.id = id(4);
            d.loops.push(hole);
            let without = d.clone();
            let mut point = shapes::new_point([10.0, 10.0], Some(op1()));
            point.ops.extend(drill);
            point.id = id(5);
            d.loops.insert(at, point);
            d.sid = 5;
            if by_layer {
                let layer = d.layer_of(&d.loops[0]);
                d.ops.iter_mut().for_each(|o| o.p.layers = vec![layer]);
                d.loops.iter_mut().for_each(|l| l.ops.clear());
            }
            let case = format!("point at {at}, path {flipped} flipped, by layer {by_layer}");
            let (one, plain) = (
                generate(d, Units::Metric),
                generate(&without, Units::Metric),
            );
            let (one, plain) = (one.unwrap(), plain.unwrap());
            assert!(!flute_moves(&one).is_empty());
            let files = |d: &ProjectData, how| generate_files(d, Units::Metric, how).unwrap();
            assert_eq!(flute_moves(&one), flute_moves(&plain), "{case}");
            for how in [Split::PerOperation, Split::PerTool] {
                let (with, plain) = (files(d, how), files(&without, how));
                assert_eq!(
                    flute_moves(&with[0].out),
                    flute_moves(&one),
                    "{case}, split"
                );
                if how == Split::PerOperation {
                    assert_eq!(words(&with[0].out), words(&plain[0].out), "{case}, split");
                }
                for out in with.iter().map(|f| &f.out).chain([&one]) {
                    let points =
                        |n: &&patiocnc_core::toolpath::Note| n.code == NoteCode::PointsSkipped;
                    assert_eq!(out.notes.iter().find(points), None, "{case}");
                }
            }
        }
    }
}
