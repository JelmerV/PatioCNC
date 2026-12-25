//! A command on one copy of a group changes no other outline, and names each linked feature that it takes from its source: random Parts
//! with linked features, placed once to four times (moved by parts of an inch, turned, mirrored, nested, some not cut) and edited in
//! the group editor in between, then broken into shapes, deleted,
//! set not to be cut, made unique, turned, mirrored or moved,
//! or something else is drawn in it.
use super::group_order::{grid, sequence, Rng};
use patiocnc_core::commands::{delete_selection, parts as commands, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, check_cutting, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::sheets;
use patiocnc_core::{load_project_with_report, parts, save_project, why};
use std::collections::{BTreeMap, BTreeSet};

fn document(data: ProjectData) -> Document {
    let blank = shapes::blank_project();
    Document::new(ProjectFile { data, ..blank }, String::new())
}

fn programs(d: &ProjectData) -> Vec<Result<Vec<String>, String>> {
    ([Units::Metric, Units::Imperial].into_iter())
        .map(|u| {
            let parts = sheets::generate(d, u)?;
            Ok(parts.iter().map(|p| p.out.lines.join("\n")).collect())
        })
        .collect()
}

/// Every outline as it is cut, by operation; a plug's from its lowest point, as its operation works on the area inside.
fn outlines(d: &ProjectData) -> Vec<(Vec<OperationId>, Vec<i64>)> {
    let plugs: Vec<OperationId> = (d.ops.iter().filter(|o| o.p.kind == OpKind::Plug))
        .map(|o| o.id)
        .collect();
    let mut all: Vec<_> = (sequence(d).into_iter())
        .filter(|l| !l.ops.is_empty())
        .map(|l| {
            let mut p: Vec<[i64; 2]> = l.pts.chunks(2).map(|p| [p[0], p[1]]).collect();
            if l.ops.iter().all(|o| plugs.contains(o)) {
                let k = (0..p.len()).min_by_key(|&k| p[k]).unwrap_or(0);
                p.rotate_left(k);
            }
            (l.ops.to_vec(), p.concat())
        })
        .collect();
    all.sort();
    all
}

/// `d` with every feature a plain drawing: what its outlines alone give.
fn plain(d: &ProjectData) -> ProjectData {
    let mut d = d.clone();
    let inner = d.parts.iter_mut().flat_map(|p| &mut p.groups);
    (d.groups.iter_mut().chain(inner)).for_each(|g| g.linked = None);
    d
}

/// Equal but for the highest id given out, which undo does not take back.
fn same(a: &ProjectData, b: &ProjectData) -> bool {
    let mut a = a.clone();
    a.sid = b.sid;
    a == *b
}

/// The names of the linked features on the drawing (none) and in each definition.
fn features(d: &ProjectData) -> BTreeMap<ObjectId, BTreeSet<String>> {
    let of = |groups: &[ShapeGroup]| -> BTreeSet<String> {
        let linked = groups.iter().filter(|g| g.linked.is_some());
        linked.map(|g| g.name.clone()).collect()
    };
    (d.parts.iter().map(|p| (p.id, of(&p.groups))))
        .chain([(ObjectId::NONE, of(&d.groups))])
        .collect()
}

fn put(rng: &mut Rng, d: &mut ProjectData, inlays: bool, named: &mut usize) {
    let closed = |l: &&LoopData| l.closed() && l.grp.is_none();
    let c: Vec<(ObjectId, [f64; 4])> = (d.loops.iter().filter(closed))
        .map(|l| (l.id, shapes::bbox(l).unwrap()))
        .collect();
    let ((source, _), (tile, b)) = (c[rng.below(c.len())], c[rng.below(c.len())]);
    let fill = |pattern, rotation_deg| Feature::Tile {
        fill: TileFill {
            boundary: source,
            keep_outs: vec![],
            pattern,
            offset_mm: [1.0, 0.5],
            rotation_deg,
            edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
        },
    };
    let turned = [0.0, 20.0][rng.below(2)];
    let f = match rng.below(if inlays { 6 } else { 5 }) {
        0 => Feature::Offset {
            offset: LinkedOffset {
                source,
                distance_mm: 0.5 + rng.below(2000) as f64 / 1000.0,
                side: [OffsetSide::Outside, OffsetSide::Inside][rng.below(2)],
            },
        },
        1 => Feature::Fillet {
            source,
            radius_mm: 1.3,
            corners: (rng.below(2) == 0).then(|| [0, 1].into_iter().collect()),
            point_count: None,
        },
        2 => fill(
            Pattern::Preset {
                shape: Preset::Diamond,
                size_mm: 7.0,
                coverage: 0.7,
            },
            turned,
        ),
        3 | 4 if tile != source => fill(
            Pattern::Custom {
                shapes: vec![tile],
                origin_mm: [b[0] + 2.0, b[1] + 1.5],
                size_mm: [b[2] - b[0] + 0.7, b[3] - b[1] + 1.1],
            },
            turned,
        ),
        5 => {
            let was = d.ops.len();
            for l in d.loops.iter_mut().filter(|l| l.id == source) {
                l.ops.clear();
            }
            if linked::add_inlay(d, &[source].into_iter().collect(), None).is_ok() {
                if rng.below(2) == 0 {
                    let (pocket, plug) = (d.ops[was].id, d.ops[was + 1].id);
                    shapes::put_plug_on_sheet(
                        d,
                        pocket,
                        plug,
                        &patiocnc_core::sheets::PlugPlace::BesidePocket,
                    )
                    .unwrap();
                }
                name(d, named);
            }
            return;
        }
        _ => return,
    };
    if let Ok(made) = linked::put(d, None, f, None) {
        shapes::assign_to_op(&mut d.loops, &made, OperationId::from_wire(1));
        name(d, named);
    }
}

/// A name of its own for the feature just made.
fn name(d: &mut ProjectData, named: &mut usize) {
    if let Some(g) = d.groups.iter_mut().rev().find(|g| g.linked.is_some()) {
        g.name = format!("F{named}.");
        *named += 1;
    }
}

fn start(rng: &mut Rng) -> ProjectData {
    let mut d = grid([OpKind::Online, OpKind::Outside, OpKind::Pocket][rng.below(3)]);
    for l in &mut d.loops {
        if rng.below(2) == 0 {
            let b = shapes::bbox(l).unwrap();
            let n = 3 + rng.below(4);
            let pts: Vec<[f64; 2]> = (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    let r = 5.0 + rng.below(3000) as f64 / 1000.0;
                    [b[0] + 8.0 + r * a.cos(), b[1] + 8.0 + r * a.sin()]
                })
                .collect();
            l.pts = shapes::new_poly(&pts, true, None).unwrap().pts;
            (l.rc, l.start) = (None, None);
        }
        shapes::translate(l, rng.below(3000) as f64 / 1000.0, 0.037);
    }
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    d
}

/// Another place for one of the copies.
fn place(rng: &mut Rng, d: &mut ProjectData) {
    let k = rng.below(d.instances.len());
    let one: Selection = [d.instances[k].id].into_iter().collect();
    match rng.below(7) {
        0..=2 => {
            let step = [1.5875, 0.79375, 3.175, 0.123][rng.below(4)];
            let n = |rng: &mut Rng| step * (1 + rng.below(5)) as f64;
            let by = [n(rng), n(rng)];
            parts::translate_selection(d, &one, by[0], by[1]);
        }
        3 => drop(parts::rotate_instances(d, &one, [100.0, 90.0], 90.0)),
        4 => drop(parts::rotate_instances(d, &one, [100.0, 90.0], 33.0)),
        5 => drop(parts::mirror_instances(d, &one, rng.below(2) == 0)),
        _ => drop(parts::set_skip(d, &one, rng.below(2) == 0)),
    }
}

/// A group editor session: more features, or a source moved.
fn session(rng: &mut Rng, doc: &mut Document, inlays: bool, named: &mut usize) {
    let at = doc.data().instances[rng.below(doc.data().instances.len())].id;
    let mut session = document(parts::edit_session(doc.data(), at).unwrap());
    for _ in 0..1 + rng.below(2) {
        let _ = scripted::run(&mut session, None, |d| match rng.below(3) {
            0 => {
                let k = rng.below(d.loops.len());
                if d.loops[k].grp.is_none() {
                    shapes::translate(&mut d.loops[k], 0.1, 0.1);
                }
            }
            _ => put(rng, d, inlays, named),
        });
    }
    let sub = session.data().clone();
    let _ = commands::commit_session(doc, at, "P", &sub);
}

#[derive(Default, Debug)]
struct Seen {
    commands: BTreeMap<&'static str, usize>,
    accepted: usize,
    refused: usize,
    lost: usize,
    kept: usize,
    rounded: usize,
}

/// All copies but one are deleted, which leaves the results as they are. Moved, the last copy has them rounded where it goes. Undo
/// brings back those it had, although a refresh would now make them a little otherwise.
fn move_the_last(seed: u64, doc: &mut Document, seen: &mut Seen) {
    let at = doc.data().instances.iter().find(|i| !i.skip);
    let Some(last) = at.filter(|i| i.rot_deg == 0.0 && !i.mirror).map(|i| i.id) else {
        return;
    };
    let others = doc.data().instances.iter().map(|i| i.id);
    let others: Selection = others.filter(|i| *i != last).collect();
    if !others.is_empty() {
        delete_selection(doc, &others).unwrap();
    }
    let start = doc.data().clone();
    let one: Selection = [last].into_iter().collect();
    for k in 0..4 {
        let by = 0.0137 * k as f64 + 0.79375;
        scripted::run(doc, None, |d| {
            parts::translate_selection(d, &one, by, -by);
        })
        .unwrap();
    }
    seen.rounded += usize::from(doc.data().parts != start.parts);
    for _ in 0..4 {
        assert!(doc.undo(Scope::All).is_some(), "{seed}: not undone");
    }
    assert!(same(doc.data(), &start), "{seed}: undone otherwise");
}

fn run(seed: u64, seen: &mut Seen) {
    let mut rng = Rng(seed * 7919 + 13);
    let mut named = 0;
    let inlays = rng.below(4) == 0;
    let mut doc = document(start(&mut rng));
    let all: Selection = (0..2 + rng.below(2))
        .map(|_| doc.data().loops[rng.below(9)].id)
        .collect();
    let first = scripted::run(&mut doc, None, |d| parts::make_part(d, &all, "P")).unwrap();
    let mut top = first.value.unwrap();
    if rng.below(2) == 0 {
        scripted::run(&mut doc, None, |d| place(&mut rng, d)).unwrap();
    }
    session(&mut rng, &mut doc, inlays, &mut named);
    if rng.below(3) == 0 {
        // in a group of its own, once or twice, placed in there at an angle
        let _ = scripted::run(&mut doc, None, |d| {
            let other = d.loops[rng.below(d.loops.len())].id;
            let Some(outer) = parts::make_part(d, &[other].into_iter().collect(), "Outer") else {
                return;
            };
            let k = d.instances.iter().position(|i| i.id == top).unwrap();
            let mut child = d.instances.remove(k);
            let part = d.instances.iter().find(|i| i.id == outer).unwrap().part;
            let p = d.parts.iter_mut().find(|p| p.id == part).unwrap();
            child.arr = None;
            if rng.below(2) == 0 {
                let mut more = child.clone();
                more.id = ObjectId::from_wire(7000);
                (more.x, more.rot_deg) = (more.x + 40.79375, 90.0);
                p.children.push(more);
            }
            p.children.push(child);
            top = outer;
        });
    }
    for n in 0..rng.below(4) {
        let far = [101.0, 90.5 + 1.5875 * n as f64, 77.7][rng.below(3)];
        let more = |d: &mut ProjectData| parts::duplicate_instance(d, top, far, 60.0 * n as f64);
        scripted::run(&mut doc, None, more).unwrap();
        for _ in 0..rng.below(3) {
            scripted::run(&mut doc, None, |d| place(&mut rng, d)).unwrap();
        }
        if rng.below(3) == 0 {
            session(&mut rng, &mut doc, inlays, &mut named);
        }
    }
    // a feature held by a tab on it, which goes with `break_into_shapes` when its operation has no tabs
    if rng.below(6) == 0 {
        let _ = scripted::run(&mut doc, None, |d| {
            let op = d.ops[0].id;
            let held = |l: &&LoopData| l.grp.is_some() && !l.ops.is_empty();
            for p in &mut d.parts {
                if let Some(l) = p.loops.iter().find(held) {
                    let [x, y] = [l.pts[0], l.pts[1]].map(|v| v as f64 / shapes::S);
                    p.tabs.push(PartTabPt { op, s: l.id, x, y });
                }
            }
        });
        // a source moves meanwhile
        session(&mut rng, &mut doc, false, &mut named);
    }
    if rng.below(2) == 0 {
        let (file, _) = load_project_with_report(&save_project(doc.file()).unwrap()).unwrap();
        let (a, b) = (&file.data, doc.data());
        assert!(outlines(a) == outlines(b), "{seed}: opened otherwise");
        assert_eq!(features(a), features(b), "{seed}: opened otherwise");
        doc = Document::new(file, String::new());
    }
    doc.take_follow_note();
    let before = doc.data().clone();
    let chosen = before.instances[rng.below(before.instances.len())].clone();
    let one: Selection = [chosen.id].into_iter().collect();
    // the same project with only that done which the command says
    let mut wanted = before.clone();
    let of = |i: &&mut PartInstance| i.id == chosen.id;
    let all = [
        "break", "break", "delete", "skip", "unique", "turn", "mirror", "move", "edit",
    ];
    let mut what = all[rng.below(9)];
    if before.instances.len() == 1 && ["turn", "mirror", "move"].contains(&what) {
        // the only copy has its results rounded where it goes, as on the drawing
        what = "break";
    }
    let mut done = true;
    match what {
        "break" => {
            wanted.instances.iter_mut().find(of).unwrap().skip = false;
            let refused = why::break_shapes(&before, &one).is_some();
            let made = commands::break_into_shapes(&mut doc, &one).unwrap().value;
            done = !made.is_empty();
            assert!(!refused || !done);
        }
        "delete" => {
            wanted.instances.retain(|i| i.id != chosen.id);
            delete_selection(&mut doc, &one).unwrap();
        }
        "skip" => {
            wanted.instances.iter_mut().find(of).unwrap().skip = !chosen.skip;
            commands::set_skip(&mut doc, &one, !chosen.skip).unwrap();
        }
        "edit" => {
            // a shape that nothing follows or cuts, drawn in the group editor
            let mut session = document(parts::edit_session(&before, chosen.id).unwrap());
            let new = shapes::new_rect([5.0, 5.0], [9.0, 8.0], 0.0, None);
            scripted::run(&mut session, None, |d| d.loops.push(new)).unwrap();
            let sub = session.data().clone();
            commands::commit_session(&mut doc, chosen.id, "P", &sub).unwrap();
        }
        "turn" | "mirror" | "move" => {
            let go = |d: &mut ProjectData| match what {
                "turn" => drop(parts::rotate_instances(d, &one, [100.0, 90.0], 90.0)),
                "mirror" => drop(parts::mirror_instances(d, &one, true)),
                _ => parts::translate_selection(d, &one, 1.5875, 0.79375),
            };
            go(&mut wanted);
            scripted::run(&mut doc, None, go).unwrap();
        }
        _ => {
            done = commands::make_unique(&mut doc, &one)
                .unwrap()
                .value
                .is_some();
        }
    }
    let note = doc.take_follow_note().unwrap_or_default();
    *seen.commands.entry(what).or_default() += 1;
    if !done {
        assert!(*doc.data() == before, "{seed} {what}: did half of it");
        assert!(!note.is_empty() || why::break_shapes(&before, &one).is_some());
        seen.refused += 1;
        return;
    }
    let after = doc.data().clone();
    // the plug of an inlay goes to its blank for the copy that counts. Where it is an outline of one that was not cut, or cut twice,
    // there was no program with it before, or there is none now
    let programless = check_cutting(&before).is_err() || check_cutting(&after).is_err();
    let programless = programless || inlays && !["break", "unique", "edit"].contains(&what);
    let of = |d: &ProjectData| {
        let mut all = outlines(d);
        let plug = |o: &OperationId| (d.ops.iter()).any(|p| p.id == *o && p.p.kind == OpKind::Plug);
        all.retain(|(ops, _)| !(programless && ops.iter().any(plug)));
        all
    };
    assert!(
        of(&wanted) == of(&after),
        "{seed} {what}: other outlines, note {note:?}"
    );
    // each feature is linked where it was, and on the drawing when it was broken, or it is named
    let (was, is) = (features(&before), features(&after));
    let all: BTreeSet<&String> = was.values().flatten().collect();
    for (part, names) in &was {
        let Some(now) = is.get(part) else { continue };
        for n in names {
            assert!(
                now.contains(n) || note.contains(n.as_str()),
                "{seed} {what}: {n} unlinked"
            );
            seen.lost += usize::from(!now.contains(n));
            seen.kept += usize::from(now.contains(n));
        }
    }
    if what == "break" && before.parts.iter().all(|p| p.children.is_empty()) {
        for n in &was[&chosen.part] {
            let linked = is[&ObjectId::NONE].contains(n);
            assert!(linked || note.contains(n.as_str()), "{seed}: {n} unlinked");
            seen.lost += usize::from(!linked);
            seen.kept += usize::from(linked);
        }
    }
    for n in note
        .split([' ', ','])
        .filter(|n| n.starts_with('F') && n.ends_with('.'))
    {
        assert!(all.iter().any(|a| *a == n), "{seed}: names {n}");
    }
    if check_cutting(&before).is_ok() {
        // a second copy of an inlay that is cut again is refused with the reason
        let twice = what == "skip" && chosen.skip && inlays;
        // and a feature that was wrong in a copy that was not cut, just as when that copy is only set to be cut
        let hidden = what == "break" && chosen.skip && {
            let mut shown = document(before.clone());
            commands::set_skip(&mut shown, &one, false).unwrap();
            check_cutting(shown.data()).is_err()
        };
        assert!(
            check_cutting(&after).is_ok() || twice || hidden,
            "{seed} {what}"
        );
        // copies of the same shapes can change places in the cutting order, when one that is not the first is broken
        let order = |d: &ProjectData| -> Vec<Vec<i64>> {
            let cut = sequence(d).into_iter().filter(|l| !l.ops.is_empty());
            cut.map(|l| l.pts).collect()
        };
        if check_cutting(&after).is_ok() && order(&wanted) == order(&after) {
            assert!(
                programs(&plain(&wanted)) == programs(&after),
                "{seed} {what}: another program"
            );
            seen.accepted += 1;
        }
    }
    let saved = save_project(doc.file()).unwrap();
    let (again, _) = load_project_with_report(&saved).unwrap();
    assert!(
        outlines(&again.data) == outlines(&after),
        "{seed} {what}: opened otherwise"
    );
    assert_eq!(
        features(&again.data),
        features(&after),
        "{seed} {what}: opened otherwise"
    );
    doc.undo(Scope::All).unwrap();
    assert!(same(doc.data(), &before), "{seed} {what}: undone otherwise");
    doc.redo(Scope::All).unwrap();
    assert!(same(doc.data(), &after), "{seed} {what}: redone otherwise");
    doc.undo(Scope::All).unwrap();
    if !inlays {
        move_the_last(seed, &mut doc, seen);
    }
}

/// Runs that found something the first ones do not: 924 and 14903 a nested group whose first copy goes (its instance has the same ID in
/// each copy, so that was taken for a move of the only one), 3614 a plug on a blank in a copy that is not cut.
#[test]
fn runs_that_found_something_stay_right() {
    let mut seen = Seen::default();
    for seed in [924, 3614, 14903] {
        run(seed, &mut seen);
    }
    assert_eq!(seen.commands.values().sum::<usize>(), 3);
}

/// `COPIES=20000` runs that many.
#[test]
fn a_command_on_one_copy_changes_no_other_outline() {
    let n = std::env::var("COPIES").ok().and_then(|n| n.parse().ok());
    let mut seen = Seen::default();
    for seed in 0..n.unwrap_or(300) {
        run(seed, &mut seen);
    }
    println!("{seen:?}");
    assert!(seen.commands.len() == 8 && seen.accepted > 50 && seen.refused > 0);
    assert!(seen.lost > 10 && seen.kept > seen.lost);
    // only a copy that was moved has them made again
    assert!(seen.rounded > 0);
}

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

/// A square with tiles, moved by 1/16 in, edited there and copied: features made for the place of the first copy.
fn tiles(turn: f64, mirror: bool, rotation_deg: f64, offset: f64) -> (Document, [ObjectId; 2]) {
    let mut d = grid(OpKind::Online);
    let pts = [[80.4, 30.1], [92.4, 30.1], [92.4, 35.1], [83.4, 39.1]];
    d.loops[1].pts = shapes::new_poly(&pts, true, None).unwrap().pts;
    d.loops[1].rc = None;
    let fill = TileFill {
        boundary: id(1),
        keep_outs: vec![],
        pattern: Pattern::Custom {
            shapes: vec![id(2)],
            origin_mm: [80.4, 30.1],
            size_mm: [13.0, 10.0],
        },
        offset_mm: [0.3, 0.2],
        rotation_deg,
        edges: EdgeTreatment::Trim { min_area_mm2: 1.0 },
    };
    let made = linked::put(&mut d, None, Feature::Tile { fill }, None).unwrap();
    shapes::assign_to_op(&mut d.loops, &made, OperationId::from_wire(1));
    let mut doc = document(d);
    let all: Selection = made.into_iter().chain([id(1), id(2)]).collect();
    let first = scripted::run(&mut doc, None, |d| {
        let i = parts::make_part(d, &all, "P").unwrap();
        parts::translate_selection(d, &[i].into_iter().collect(), 1.5875, 1.5875);
        i
    });
    let first = first.unwrap().value;
    let mut session = document(parts::edit_session(doc.data(), first).unwrap());
    scripted::run(&mut session, None, |d| {
        shapes::translate(&mut d.loops[0], 0.1, 0.1);
        let g = d.groups.iter_mut().find(|g| g.linked.is_some()).unwrap();
        if let Some(Feature::Tile { fill }) = &mut g.linked {
            fill.offset_mm = [0.4, offset];
        }
    })
    .unwrap();
    let sub = session.data().clone();
    commands::commit_session(&mut doc, first, "P", &sub).unwrap();
    let copy = scripted::run(&mut doc, None, |d| {
        let i = parts::duplicate_instance(d, first, 150.0, 150.0).unwrap();
        let one: Selection = [i].into_iter().collect();
        parts::rotate_instances(d, &one, [200.0, 200.0], turn);
        parts::mirror_instances(d, &one, mirror);
        i
    });
    let copy = copy.unwrap().value;
    doc.take_follow_note();
    (doc, [first, copy])
}

/// Which features were out of date is asked where the definition counts, not where the broken copy is: those that were not are
/// unlinked with a word when the drawing makes them otherwise.
#[test]
fn breaking_a_turned_copy_keeps_its_outlines_and_names_its_features() {
    let mut named = 0;
    for (turn, mirror) in [(0.0, false), (90.0, false), (33.0, false), (0.0, true)] {
        for k in [0, 1] {
            let (mut doc, copies) = tiles(turn, mirror, 20.0, 0.2);
            let one: Selection = [copies[k]].into_iter().collect();
            let was = (outlines(doc.data()), programs(doc.data()));
            assert!(was.1[0].is_ok(), "{:?}", was.1[0]);
            commands::break_into_shapes(&mut doc, &one).unwrap();
            let what = format!("{turn} {mirror} {k}");
            assert!(outlines(doc.data()) == was.0, "{what}");
            assert!(programs(doc.data())[0].is_ok(), "{what}");
            let linked = features(doc.data())[&ObjectId::NONE].len();
            assert_eq!(doc.take_follow_note().is_some(), linked == 0, "{what}");
            // the other copy goes on following
            assert_eq!(features(doc.data()).values().flatten().count(), 1 + linked);
            named += usize::from(linked == 0);
        }
    }
    assert!(named > 0);
}

/// Tiles turned by a hair cross the square's edges at such an angle that rounding moves a corner by more than it may. When another
/// copy counts from then on, they stay as they are and are named.
#[test]
fn tiles_that_another_copy_would_make_otherwise_are_unlinked_by_name() {
    let mut named = 0;
    for step in 0..20 {
        for skip in [false, true] {
            let (mut doc, [first, _]) = tiles(90.0, false, 0.03, 0.25 * step as f64);
            assert_eq!(check_cutting(doc.data()), Ok(()));
            let before = doc.data().clone();
            let mut wanted = before.clone();
            let one: Selection = [first].into_iter().collect();
            if skip {
                wanted.instances[0].skip = true;
                commands::set_skip(&mut doc, &one, true).unwrap();
            } else {
                wanted.instances.remove(0);
                delete_selection(&mut doc, &one).unwrap();
            }
            assert!(outlines(doc.data()) == outlines(&wanted), "{step} {skip}");
            assert_eq!(check_cutting(doc.data()), Ok(()));
            let linked = features(doc.data()).values().flatten().count();
            let note = doc.take_follow_note();
            assert_eq!(note.is_some_and(|n| n.contains("Tile Fill")), linked == 0);
            named += usize::from(linked == 0);
            doc.undo(Scope::All).unwrap();
            assert!(same(doc.data(), &before));
            assert_eq!(doc.take_follow_note(), None);
        }
    }
    assert!(named > 0);
}
