//! Generated sets in groups: a box and a text along a shape are made again there as they are on the drawing, and random edits of
//! nested groups with sets and features keep everything.
use super::super::group_order::Rng;
use super::*;
use patiocnc_core::commands::project::set_stock;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::text::{relay_group, shape_path, Align, Flow, RelayFont};
use patiocnc_core::tools::{boxes, ShapeTool, ToolContext};
use patiocnc_core::{nesting, project_for_save};

fn thickness(doc: &mut Document, t: f64) {
    let mut s = doc.data().stock.clone();
    s.t = t;
    assert_eq!(set_stock(doc, s, false).unwrap().value, None);
}

/// The grid with a small box beside it that follows the stock, and a text along shape 9; operation 1 cuts them all.
pub(super) fn sets() -> ProjectData {
    let mut doc = Document::new(
        ProjectFile {
            data: base(),
            ..shapes::blank_project()
        },
        String::new(),
    );
    let mut v = Values::defaults(boxes::BOX.descriptor().fields);
    let ctx = FieldContext::default();
    for (field, mm) in [
        (boxes::WIDTH, 120.0),
        (boxes::DEPTH, 80.0),
        (boxes::HEIGHT, 100.0),
    ] {
        v.set(field, FieldValue::Length(mm), &ctx).unwrap();
    }
    let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    patiocnc_core::commands::tools::commit(&mut doc, &plan).unwrap();
    edit(&mut doc, |d| {
        let op = OperationId::from_wire(1);
        let first = d.ops[0].id;
        d.ops.retain(|o| o.id == first);
        for l in &mut d.loops {
            l.set_operation(op);
        }
        add_text(d, 9);
    });
    doc.data().clone()
}

fn add_text(d: &mut ProjectData, source: u64) {
    let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    let mut letter = shapes::new_rect([0.0, 0.0], [1.0, 1.0], 0.0, OperationId::from_wire(1));
    letter.grp = Some(gid);
    d.loops.push(letter);
    let (face, font) = patiocnc_core::linetext::fonts()[0];
    let spec = serde_json::json!({
        "content": "HELLO", "font": font, "size": 5.0, "spacing": 0.0, "align": Align::Left,
        "flow": Flow::Shape, "path": shape_path(&d.loops, &d.groups, id(source)).unwrap(), "path_src": source
    });
    d.groups.push(ShapeGroup {
        id: gid,
        name: "Text: HELLO".into(),
        locked: false,
        text: Some(serde_json::from_value(spec).unwrap()),
        linked: None,
        generated: None,
    });
    patiocnc_core::ids::normalize(d);
    relay_group(d, gid, RelayFont::Line { id: face }, "HELLO", None).unwrap();
}

/// The shapes of the drawing's box, or of its text with the shape it follows.
pub(super) fn set(d: &ProjectData, text: bool) -> Selection {
    let g = d.groups.iter().find(|g| {
        if text {
            g.text.is_some()
        } else {
            g.generated.is_some()
        }
    });
    let g = g.unwrap();
    let source = g.text.as_ref().and_then(|t| t.path_src);
    let own = d.loops.iter().filter(|l| l.grp == Some(g.id)).map(|l| l.id);
    own.chain(source).collect()
}

/// How many sets and features there are: boxes, texts with a source, and linked features.
fn count(d: &ProjectData) -> [usize; 3] {
    let all = d
        .groups
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.groups));
    all.fold([0; 3], |[a, b, c], g| {
        let follows = g.text.as_ref().is_some_and(|t| t.path_src.is_some());
        [
            a + usize::from(g.generated.is_some()),
            b + usize::from(follows),
            c + usize::from(g.linked.is_some()),
        ]
    })
}

#[test]
fn a_box_and_a_text_in_a_group_are_made_again_as_on_the_drawing() {
    let d = sets();
    assert_eq!(count(&d), [1, 1, 0]);
    let text = set(&d, true);
    let source = id(9);
    for sel in [
        set(&d, false),
        text.clone(),
        set(&d, false).union(&text).copied().collect(),
    ] {
        let (mut loose, mut held) = (doc(&d), doc(&d));
        let top = group(&mut held, &sel);
        cut_the_same(held.data(), &d, "grouped");
        assert_eq!(count(held.data()), [1, 1, 0]);
        for doc in [&mut loose, &mut held] {
            let before = doc.data().clone();
            thickness(doc, 9.0);
            assert_ne!(sequence(doc.data()), sequence(&before));
            there_and_back(doc, &before);
            let before = doc.data().clone();
            edit(doc, |d| change_source(d, source));
            assert_ne!(sequence(doc.data()), sequence(&before));
            there_and_back(doc, &before);
        }
        cut_the_same(held.data(), loose.data(), "changed");
        // taken apart they are the sets they were, and follow on the drawing
        commands::break_into_shapes(&mut held, &[top].into_iter().collect()).unwrap();
        assert_eq!(count(held.data()), [1, 1, 0]);
        cut_the_same(held.data(), loose.data(), "broken up");
        for doc in [&mut loose, &mut held] {
            thickness(doc, 12.0);
        }
        cut_the_same(held.data(), loose.data(), "made again");
    }
}

#[test]
fn a_set_is_not_taken_apart() {
    let d = sets();
    for (text, word) in [(false, "box"), (true, "text")] {
        let all = set(&d, text);
        assert_eq!(why::make_part(&d, &all), None);
        for left_out in &all {
            let mut sel = all.clone();
            sel.remove(left_out);
            let reason = why::make_part(&d, &sel);
            assert!(reason.is_some_and(|r| r.contains(word)), "{reason:?}");
            assert_eq!(parts::make_part(&mut d.clone(), &sel, ""), None);
        }
    }
    // the shape a text follows does not go without it
    assert!(why::make_part(&d, &ids(&[9])).is_some());
}

/// A turned group taken apart leaves the letters of a text where they were, also when the shape it follows was rounded there.
#[test]
fn breaking_a_turned_group_moves_no_letter() {
    let d = sets();
    for turn in [90.0, 33.0] {
        let mut held = doc(&d);
        let top = group(&mut held, &set(&d, true));
        edit(&mut held, |d| d.instances[0].rot_deg = turn);
        let before = held.data().clone();
        commands::break_into_shapes(&mut held, &[top].into_iter().collect()).unwrap();
        assert_eq!(shapes_of(held.data()), shapes_of(&before), "{turn}");
        // an edit of something else is no reason to set the text again
        edit(&mut held, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
        let letters = |d: &ProjectData| -> Vec<_> {
            let g = d.groups.iter().find(|g| g.text.is_some()).unwrap();
            let own = d.loops.iter().filter(|l| l.grp == Some(g.id));
            own.map(|l| l.pts.clone()).collect()
        };
        let was = letters(held.data());
        let all = shapes_of(&before);
        assert!(was.iter().all(|l| all.contains(l)), "{turn}");
        let g = held
            .data()
            .groups
            .iter()
            .find(|g| g.text.is_some())
            .unwrap();
        assert!(g.text.as_ref().unwrap().path_src.is_some(), "{turn}");
        assert_eq!(held.take_follow_note(), None, "{turn}");
    }
}

/// Groups of whole sets and features, in each other, turned, mirrored, copied, made unique, taken apart, changed and saved.
#[test]
fn random_nested_groups_keep_their_sets_and_features() {
    let (mut most, mut depth) = ([0; 3], 0);
    for seed in 0..120 {
        let mut rng = Rng(seed);
        let mut d = sets();
        add(&mut d, offset(1, 3.0));
        let round = add(&mut d, fillet(2, &[0, 2]));
        add(&mut d, offset(round, 1.5));
        add(&mut d, tile(5, TILES));
        let units = [
            ids(&[1, 2]),
            set(&d, false),
            set(&d, true),
            whole(&d),
            ids(&[7]),
        ];
        let start = d.clone();
        let mut held = doc(&d);
        for unit in units.iter().filter(|u| u.len() != 2) {
            if rng.below(3) > 0 {
                group(&mut held, unit);
            }
        }
        cut_the_same(held.data(), &start, "grouped");
        for _ in 0..8 {
            let d = held.data();
            if d.instances.is_empty() {
                break;
            }
            let i = d.instances[rng.below(d.instances.len())].id;
            let one: Selection = [i].into_iter().collect();
            let before = d.clone();
            let what = rng.below(8);
            let (x, y) = (rng.below(90) as f64 / 7.0, rng.below(90) as f64);
            let turn = [90.0, 45.0, 13.7][rng.below(3)];
            match what {
                0 => {
                    commands::break_into_shapes(&mut held, &one).unwrap();
                    let (now, was) = (shapes_of(held.data()), shapes_of(&before));
                    assert_eq!(now.len(), was.len());
                    let near = |a: &[i64], b: &[i64]| {
                        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 5)
                    };
                    assert!(
                        now.iter().all(|a| was.iter().any(|b| near(a, b))),
                        "seed {seed}"
                    );
                }
                1 => {
                    commands::make_unique(&mut held, &one).unwrap();
                    assert_eq!(shapes_of(held.data()), shapes_of(&before), "seed {seed}");
                }
                2 => {
                    edit(&mut held, |d| parts::duplicate_instance(d, i, x, y));
                }
                3 => {
                    edit(&mut held, |d| {
                        parts::mirror_instances(d, &one, true);
                    });
                }
                4 => {
                    edit(&mut held, |d| {
                        parts::rotate_instances(d, &one, [x, y], turn);
                    });
                }
                5 => thickness(&mut held, [9.0, 12.0, 15.0][rng.below(3)]),
                6 => {
                    // into a new group with another one
                    edit(&mut held, |d| {
                        let outer = patiocnc_core::ids::fresh(d);
                        let top = patiocnc_core::ids::fresh(d);
                        let children = std::mem::take(&mut d.instances);
                        d.parts.push(PartDef {
                            id: outer,
                            name: "Outer".into(),
                            children,
                            ..PartDef::default()
                        });
                        d.instances.push(PartInstance {
                            id: top,
                            part: outer,
                            ..PartInstance::default()
                        });
                    });
                    depth += 1;
                }
                _ => {
                    let sources: Vec<_> = (d.parts.iter())
                        .flat_map(|p| p.groups.iter().filter_map(|g| g.linked.as_ref()))
                        .filter_map(|f| f.sources().next())
                        .collect();
                    if sources.is_empty() {
                        continue;
                    }
                    let source = sources[rng.below(sources.len())];
                    edit(&mut held, |d| {
                        let l = (d.parts.iter_mut().flat_map(|p| &mut p.loops))
                            .find(|l| l.id == source);
                        shapes::translate(l.unwrap(), x, y / 9.0);
                    });
                }
            }
            let d = held.data();
            nesting::check(d).unwrap();
            assert_eq!(check_cutting(d), Ok(()), "seed {seed}, {what}");
            let (was, now) = (count(&before), count(d));
            if what != 0 {
                assert!(
                    (0..3).all(|k| now[k] >= was[k]),
                    "seed {seed}, {what}: {was:?} {now:?}"
                );
            }
            (0..3).for_each(|k| most[k] = most[k].max(now[k]));
            // a saved file is what is there, and making it a document again changes nothing
            let text = save_project(&project_for_save(held.file(), "x")).unwrap();
            let (back, notes) = load_project_with_report(&text).unwrap();
            assert!(notes.is_empty(), "seed {seed}: {notes:?}");
            assert!(back.data.parts == d.parts, "seed {seed}, {what}");
            let again = Document::new(back, String::new());
            assert!(again.data().parts == d.parts, "seed {seed}, {what}");
            assert!(sequence(again.data()) == sequence(d), "seed {seed}, {what}");
        }
        let end = held.data().clone();
        let content = |d: &ProjectData| ProjectData {
            sid: 0,
            act: None,
            ..d.clone()
        };
        let mut steps = 0;
        while held.undo(Scope::All).is_some() {
            steps += 1;
        }
        assert!(
            content(held.data()) == content(&start),
            "seed {seed}: undone"
        );
        for _ in 0..steps {
            held.redo(Scope::All).unwrap();
        }
        assert!(content(held.data()) == content(&end), "seed {seed}: redone");
    }
    assert!(
        most.iter().all(|&n| n > 1) && depth > 20,
        "{most:?} {depth}"
    );
}

/// The shapes as they are cut, in any order.
fn shapes_of(d: &ProjectData) -> Vec<Vec<i64>> {
    let mut all: Vec<_> = sequence(d).into_iter().map(|l| l.pts).collect();
    all.sort();
    all
}
