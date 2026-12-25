//! What is left keeps its place in the cutting order (G14), whatever goes and by whichever command: random drawings with groups in
//! groups, linked copies, live arrays of shapes and of groups, linked offsets, a text, flutes and start points. After each step that
//! removes something the order and the program are compared with those of the same shapes without any group or array, in the order
//! they had. `KEPT_ORDER_SEEDS` sets how many drawings, `KEPT_ORDER_FROM` the first.
use super::group_order::{program, sequence, Rng};
use patiocnc_core::commands::{self, arrays, delete_selection, groups, join, linked, parts as pc};
use patiocnc_core::document::Document;
use patiocnc_core::expand::{self, ShapeRef};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
use patiocnc_core::text::{relay_group, RelayFont};
use patiocnc_core::tools::{clean, combine, ShapeTool, ToolContext};
use patiocnc_core::{parts, shapes, trim};
use std::collections::BTreeMap;

fn document(data: ProjectData) -> Document {
    let file = ProjectFile {
        data,
        ..shapes::blank_project()
    };
    Document::new(file, String::new())
}

/// Shapes close enough to touch now and then, in random order: rectangles and circles (some with a start point) and lines that a
/// flute cuts too, and a short text. The first operation is `kind`.
fn drawing(rng: &mut Rng, kind: OpKind) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (3000.0, 3000.0);
    let (flat, ball) = (d.tools[0].clone(), {
        let ball = d.tools.iter().find(|t| t.shape == "ball");
        ball.unwrap().id.clone()
    });
    d.tools.push(Tool {
        id: "pen".into(),
        name: "pen".into(),
        shape: "pen".into(),
        dia: 0.5,
        ..flat.clone()
    });
    d.ops.clear();
    d.loops = (0..6 + rng.below(7))
        .map(|k| {
            let x = 10.0 + 14.0 * rng.below(10) as f64;
            let y = 10.0 + 14.0 * rng.below(3) as f64;
            let e = k as f64 * 0.13;
            let mut l = match rng.below(3) {
                0 => {
                    let up = 14.0 * rng.below(2) as f64;
                    return shapes::new_poly(&[[x, y], [x + 14.0, y + up]], false, None).unwrap();
                }
                1 => shapes::new_circle([x + 8.0, y + 8.0], 9.0 + e, None),
                _ => shapes::new_rect([x, y], [x + 18.0 + e, y + 17.0 - e], 0.0, None),
            };
            l.start = (rng.below(2) == 0).then_some(0.3);
            l
        })
        .collect();
    patiocnc_core::ids::normalize(&mut d);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    let open = d.loops.iter().filter(|l| !l.closed()).map(|l| l.id);
    let open: Selection = open.collect();
    shapes::add_operation(&mut d, &all, kind);
    if kind == OpKind::Draw {
        d.ops[0].p.tool = "pen".into();
    }
    (d.ops[0].p.depth, d.ops[0].p.tabs) = (0.5, false);
    if !open.is_empty() && rng.below(2) == 0 {
        shapes::add_operation(&mut d, &open, OpKind::Flute);
        let p = &mut d.ops[1].p;
        (p.tool, p.depth, p.flute) = (ball, 1.0, Some(Default::default()));
    }
    if rng.below(3) == 0 {
        let mut letter = shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, Some(d.ops[0].id));
        letter.grp = Some(1);
        d.loops.push(letter);
        let (face, font) = patiocnc_core::linetext::fonts()[0];
        let spec = serde_json::json!({
            "content": "HI", "font": font, "size": 5.0, "spacing": 0.0, "align": "Left",
        });
        d.groups.push(ShapeGroup {
            id: 1,
            name: "Text: HI".into(),
            locked: false,
            text: Some(serde_json::from_value(spec).unwrap()),
            linked: None,
            generated: None,
        });
        patiocnc_core::ids::normalize(&mut d);
        relay_group(&mut d, 1, RelayFont::Line { id: face }, "HI", None).unwrap();
    }
    d
}

fn some(rng: &mut Rng, from: &[ObjectId], most: usize) -> Selection {
    if from.is_empty() {
        return Selection::new();
    }
    let n = 1 + rng.below(most);
    (0..n).map(|_| from[rng.below(from.len())]).collect()
}

/// A shape as it is cut. Its id there comes from every instance it is reached through, so it tells apart two copies of a group nested
/// in two copies of another, whose [`ShapeRef`]s are equal.
type Cut = (ShapeRef, ObjectId);

fn refs(d: &ProjectData) -> Vec<Cut> {
    let e = expand::for_cutting(d);
    let ids = e.data.loops.iter().map(|l| l.id);
    e.provenance.iter().copied().zip(ids).collect()
}

/// The shapes of `now` as loose shapes, in the order `was` had them.
fn plain(now: &ProjectData, was: &[Cut]) -> ProjectData {
    let e = expand::for_cutting(now);
    let mut left: Vec<_> = e.provenance.iter().zip(&e.data.loops).collect();
    let mut d = now.clone();
    d.loops = (was.iter())
        .filter_map(|r| {
            let at = left.iter().position(|(q, l)| (**q, l.id) == *r)?;
            let mut l = left.remove(at).1.clone();
            (l.id, l.grp, l.arr) = (ObjectId::NONE, None, None);
            Some(l)
        })
        .collect();
    assert!(left.is_empty());
    (d.instances, d.parts, d.arrays) = Default::default();
    (d.groups, d.cut_order) = Default::default();
    patiocnc_core::ids::normalize(&mut d);
    d
}

/// Whether a linked offset of `d` has lost the closed shape it is made from: such a project is refused until the person looks at it.
fn source_lost(d: &ProjectData) -> bool {
    let shapes: Vec<ObjectId> = (d.loops.iter())
        .chain(d.parts.iter().flat_map(|p| &p.loops))
        .filter(|l| l.closed())
        .map(|l| l.id)
        .collect();
    let groups = (d.groups.iter()).chain(d.parts.iter().flat_map(|p| &p.groups));
    (groups.filter_map(|g| g.linked.as_ref())).any(|f| f.sources().any(|id| !shapes.contains(&id)))
}

/// Whether `a` and `b` cut the same shapes in another order.
fn reordered(a: &ProjectData, b: &ProjectData) -> bool {
    let of = |d| -> Vec<_> { sequence(d).into_iter().map(|l| (l.ops, l.pts)).collect() };
    let (a, b) = (of(a), of(b));
    let (mut x, mut y) = (a.clone(), b.clone());
    x.sort();
    y.sort();
    // an array spaced by gaps comes out otherwise when what it repeats changes
    x == y && a != b
}

/// One step that makes something. False when it is none of those.
fn build(rng: &mut Rng, doc: &mut Document, step: usize) -> bool {
    let d = doc.data().clone();
    let loose: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let tops: Vec<ObjectId> = d.instances.iter().map(|i| i.id).collect();
    let all: Vec<ObjectId> = loose.iter().chain(&tops).copied().collect();
    let by = [rng.below(9) as f64, 100.0 + 57.0 * step as f64];
    let few = expand::cutting(&d).loops.len() < 50;
    match rng.below(12) {
        0..=3 => drop(groups::group(doc, &some(rng, &all, 4))),
        4 | 5 if few => drop(groups::duplicate_linked(doc, &some(rng, &tops, 1), by)),
        6 | 7 if few && d.arrays.len() < 2 => {
            let grid = GridArray {
                cols: 1,
                rows: 2 + rng.below(2) as u32,
                sy: 600.0 * (1 + d.arrays.len()) as f64,
                sx: 1.0,
                ..GridArray::default()
            };
            let of = if rng.below(2) == 0 { &loose } else { &tops };
            drop(groups::array(doc, &some(rng, of, 2), grid));
        }
        8 => {
            let Some(&source) = some(rng, &loose, 1).iter().next() else {
                return true;
            };
            let offset = LinkedOffset {
                source,
                distance_mm: 2.0,
                side: OffsetSide::Outside,
            };
            let made = linked::put(doc, None, Feature::Offset { offset }, None).unwrap();
            if let Ok(made) = made.value {
                let op = d.ops[0].id;
                commands::edit_shapes(doc, None, &made, false, |l| l.ops = vec![op]).unwrap();
            }
        }
        9 => {
            let before = doc.data().clone();
            doc.take_follow_note();
            pc::make_unique(doc, &some(rng, &tops, 1)).unwrap();
            told(&before, doc, "make unique");
        }
        10 => {
            let gone = some(rng, &tops, 1);
            let before = doc.data().clone();
            doc.take_follow_note();
            pc::break_into_shapes(doc, &gone).unwrap();
            told(&before, doc, "break");
        }
        11 => {
            if let Some(a) = d.arrays.first() {
                arrays::flatten(doc, a.id).unwrap();
            }
        }
        _ => {}
    }
    true
}

/// The note says that the order changed when it did, and only then.
fn told(before: &ProjectData, doc: &mut Document, what: &str) {
    let note = doc.take_follow_note().unwrap_or_default();
    assert_eq!(
        note.matches("another order").count(),
        usize::from(reordered(before, doc.data())),
        "{what}: {note}"
    );
}

/// One step that removes something, by its name.
fn remove(rng: &mut Rng, doc: &mut Document) -> &'static str {
    let d = doc.data().clone();
    let loose: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let tops: Vec<ObjectId> = d.instances.iter().map(|i| i.id).collect();
    let all: Vec<ObjectId> = loose.iter().chain(&tops).copied().collect();
    let tool = |doc: &mut Document, tool: &dyn ShapeTool, v: Values| {
        if let Ok(p) = tool.plan(&ToolContext::of(doc), &v) {
            let _ = commands::tools::commit(doc, &p);
        }
    };
    let fields = FieldContext::default();
    match rng.below(10) {
        0 => {
            delete_selection(doc, &some(rng, &tops, 2)).unwrap();
            "delete groups"
        }
        1 | 2 => {
            delete_selection(doc, &some(rng, &loose, 3)).unwrap();
            "delete shapes"
        }
        3 => {
            delete_selection(doc, &some(rng, &all, 4)).unwrap();
            "delete both"
        }
        4 => {
            doc.set_selection(some(rng, &loose, 5));
            let mut v = Values::defaults(clean::DESCRIPTOR.fields);
            v.set(clean::TOLERANCE, FieldValue::Length(0.05), &fields)
                .unwrap();
            tool(doc, &clean::CLEAN, v);
            "clean up"
        }
        5 => {
            doc.set_selection(some(rng, &loose, 4));
            let how = [combine::UNION, combine::SUBTRACT, combine::EXCLUDE][rng.below(3)];
            let mut v = Values::defaults(combine::DESCRIPTOR.fields);
            v.set(combine::OP, FieldValue::Choice(how), &fields)
                .unwrap();
            tool(doc, &combine::COMBINE, v);
            "combine"
        }
        6 => {
            let open = d.loops.iter().filter(|l| !l.closed()).map(|l| l.id);
            doc.set_selection(open.collect());
            let _ = join::join_paths(doc);
            "join"
        }
        7 => {
            if let Some(l) = d.loops.get(rng.below(d.loops.len().max(1))) {
                let at = [0, 1].map(|k| l.pts[k] as f64 / shapes::S + rng.below(12) as f64);
                let t = d.loops.iter().position(|q| q.id == l.id).unwrap();
                if let Some(p) = trim::plan_trim(&d.loops, t, at) {
                    let _ = commands::trim::trim(doc, l.id, trim::trimmed_shapes(l, &p));
                }
            }
            "trim"
        }
        _ => {
            let Some(&top) = some(rng, &tops, 1).iter().next() else {
                return "nothing";
            };
            let mut inner = document(parts::edit_session(&d, top).unwrap());
            let inside: Vec<ObjectId> = (inner.data().loops.iter().map(|l| l.id))
                .chain(inner.data().instances.iter().map(|i| i.id))
                .collect();
            delete_selection(&mut inner, &some(rng, &inside, 2)).unwrap();
            if inner.data().loops.is_empty() && inner.data().instances.is_empty() {
                return "nothing";
            }
            pc::commit_session(doc, top, "Edit", inner.data()).unwrap();
            "delete in the editor"
        }
    }
}

#[test]
fn what_is_left_keeps_its_order_and_its_program() {
    let from_env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let from = from_env("KEPT_ORDER_FROM").unwrap_or(1200);
    let seeds = from_env("KEPT_ORDER_SEEDS").unwrap_or(60);
    // by step: how often, of those with a key, with a live array of loose shapes besides, and with a program to compare
    let mut done: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    let mut failed = vec![];
    for seed in from..from + seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            rng.below(2);
        }
        let kind = [OpKind::Draw, OpKind::Online][rng.below(2)];
        let mut doc = document(drawing(&mut rng, kind));
        for step in 0..14 {
            if rng.below(3) > 0 {
                build(&mut rng, &mut doc, step);
                continue;
            }
            doc.take_follow_note();
            let before = doc.data().clone();
            let steps = doc.history().undo_len();
            let what = remove(&mut rng, &mut doc);
            let after = doc.data().clone();
            if after == before {
                continue;
            }
            let (was, now) = (refs(&before), refs(&after));
            let want: Vec<_> = was.iter().filter(|r| now.contains(r)).collect();
            let have: Vec<_> = now.iter().filter(|r| was.contains(r)).collect();
            // the pieces of a trimmed shape that meet again are one new path, which comes last
            let result = doc.selection().clone();
            let trimmed = |r: &&Cut| what == "trim" && result.contains(&r.0.shape);
            let others = |of: &[&Cut]| -> Vec<Cut> {
                of.iter().filter(|r| !trimmed(r)).map(|r| **r).collect()
            };
            let count = done.entry(what).or_default();
            count[0] += 1;
            if !before.cut_order.is_empty() {
                count[1] += 1;
                count[2] += usize::from(before.loops.iter().any(|l| l.arr.is_some()));
            }
            let note = doc.take_follow_note().unwrap_or_default();
            if others(&want) != others(&have) || note.contains("another order") {
                failed.push(format!("{seed}.{step} {what}: {want:?}\n{have:?}\n{note}"));
                continue;
            }
            if want == have && now.len() == have.len() && !now.is_empty() {
                let loose = plain(&after, &was);
                for units in [Units::Metric, Units::Imperial] {
                    let (a, b) = (program(&after, units), program(&loose, units));
                    if let (Ok(a), Ok(b)) = (&a, &b) {
                        count[3] += 1;
                        if a.0 != b.0 {
                            failed.push(format!("{seed}.{step} {what}: another program"));
                        }
                    }
                    if a.is_ok() != b.is_ok() && !source_lost(&after) {
                        let why = [a.err(), b.err()];
                        failed.push(format!(
                            "{seed}.{step} {what}: only one is refused: {why:?}"
                        ));
                    }
                }
            }
            // one step, there and back
            assert_eq!(doc.history().undo_len(), steps + 1, "{seed}.{step} {what}");
            doc.undo(Scope::All).unwrap();
            assert_eq!(doc.data().cut_order, before.cut_order);
            assert_eq!(doc.data().loops, before.loops);
            doc.redo(Scope::All).unwrap();
            assert_eq!(*doc.data(), after, "{seed}.{step} {what}");
        }
    }
    eprintln!("steps, with a key, with an array of loose shapes too, programs: {done:#?}");
    assert!(failed.is_empty(), "{}: {}", failed.len(), failed.join("\n"));
    if seeds >= 60 {
        let keyed: usize = done.values().map(|c| c[1]).sum();
        let arrays: usize = done.values().map(|c| c[2]).sum();
        assert!(keyed > 40 && arrays > 4, "{done:?}");
    }
}
