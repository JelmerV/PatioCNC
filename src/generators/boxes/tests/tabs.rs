//! The manual tabs and chosen starts on the plates of a box that is made again (rule 4 of contract 7, `docs/plans/all-curves.md`).
use super::*;
use crate::commands::groups;
use crate::commands::regen::{edit_box, selected_box_at};
use crate::model::{Operation, TabPt};
use crate::selection::Selection;
use crate::shapes::places;

type P = [f64; 2];

/// A box with a divider, two operations with tabs all round every outline, and a start on each.
fn with_tabs() -> (Document, i64) {
    let (mut doc, key) = doc_with(&[(tool::DIV_W, FieldValue::Count(1))]);
    hold_tabs(&mut doc);
    (doc, key)
}

fn hold_tabs(doc: &mut Document) {
    crate::commands::scripted::run(doc, None, |d| {
        let first = d.ops[0].clone();
        let id = crate::ids::OperationId::from_wire(77);
        d.ops.push(Operation {
            id: id.expect("an id"),
            ..first
        });
        for (k, o) in d.ops.iter_mut().enumerate() {
            let mut tabs = vec![];
            for l in &mut d.loops {
                l.add_operation(o.id);
                l.start = places::round(l, 0.43);
                let at = [0.02, 0.3, 0.55, 0.81].map(|s| places::round(l, s + 0.01 * k as f64));
                tabs.extend(
                    at.into_iter()
                        .flatten()
                        .map(|place| TabPt { s: l.id, place }),
                );
            }
            (o.p.tabs, o.p.tab_pts) = (true, Some(tabs));
        }
    })
    .expect("tabs");
    doc.take_follow_note();
}

/// Where every tab and start is, in the drawing and in its groups.
fn places_of(d: &ProjectData) -> Vec<(ObjectId, Vec<P>)> {
    let mut out = vec![];
    let mut put = |l: &LoopData, tabs: Vec<crate::model::Place>| {
        let all = tabs.into_iter().chain(l.start);
        let at = all.map(|p| places::point_at(l, &p).expect("on its shape").0);
        out.push((l.id, at.collect()));
    };
    for l in &d.loops {
        let tabs = d.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
        put(l, tabs.filter(|t| t.s == l.id).map(|t| t.place).collect());
    }
    for p in &d.parts {
        for l in &p.loops {
            let tabs = p.tabs.iter().filter(|t| t.s == l.id);
            put(l, tabs.map(|t| t.place).collect());
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

fn same(a: &[(ObjectId, Vec<P>)], b: &[(ObjectId, Vec<P>)], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (a, b) in a.iter().zip(b) {
        assert_eq!((a.0, a.1.len()), (b.0, b.1.len()), "{what}");
        for (p, q) in a.1.iter().zip(&b.1) {
            let off = (p[0] - q[0]).hypot(p[1] - q[1]);
            assert!(off < 0.01, "{what}: {off} mm off");
        }
    }
}

const EDITS: [(&str, &str, FieldValue, FieldValue); 5] = [
    (
        "width",
        tool::WIDTH,
        FieldValue::Length(131.0),
        FieldValue::Length(120.0),
    ),
    (
        "height",
        tool::HEIGHT,
        FieldValue::Length(108.0),
        FieldValue::Length(100.0),
    ),
    (
        "clearance",
        tool::CLEARANCE,
        FieldValue::Length(0.3),
        FieldValue::Length(0.1),
    ),
    (
        "dogbones",
        tool::DOGBONE,
        FieldValue::Bool(true),
        FieldValue::Bool(false),
    ),
    (
        "lid",
        tool::LID,
        FieldValue::Bool(true),
        FieldValue::Bool(false),
    ),
];

#[test]
fn an_edit_of_a_box_there_and_back_leaves_every_tab_where_it_was() {
    let (mut doc, key) = with_tabs();
    let first = doc.data().clone();
    let count = |v: &[(ObjectId, Vec<P>)]| v.iter().map(|x| x.1.len()).sum::<usize>();
    for (name, field, to, back) in EDITS {
        edit(&mut doc, key, &[(field, back.clone())]);
        let was = places_of(doc.data());
        edit(&mut doc, key, &[(field, to)]);
        assert_eq!(count(&places_of(doc.data())), count(&was), "{name}");
        edit(&mut doc, key, &[(field, back)]);
        same(&places_of(doc.data()), &was, name);
        assert_eq!(doc.take_follow_note(), None, "{name}");
    }
    // (a thinner box has more slots, and those that go again take their tabs along)
    let slot = |d: &ProjectData, id: &ObjectId| {
        let rec = record(d, key).expect("a box");
        rec.plates.iter().any(|p| p.holes.contains(id))
    };
    for t in [9.0, 6.0, 4.0] {
        let was = places_of(doc.data());
        for t in [t, 12.0] {
            assert_eq!(thickness(&mut doc, t), None);
        }
        let now = places_of(doc.data());
        let walls = |v: &[(ObjectId, Vec<P>)]| -> Vec<_> {
            let own = v
                .iter()
                .filter(|x| !slot(doc.data(), &x.0) && !slot(&first, &x.0));
            own.cloned().collect()
        };
        same(&walls(&now), &walls(&was), "thickness");
    }
    let last = doc.data().clone();
    let mut n = 0;
    while doc.undo(Scope::All).is_some() && doc.data().loops[0].start.is_some() {
        n += 1;
    }
    for _ in 0..=n {
        doc.redo(Scope::All);
    }
    assert_eq!(doc.data(), &last);
}

/// The box in a group that is mirrored and turned, and then in one with a linked copy, which follows the thickness.
#[test]
fn a_box_in_a_group_keeps_them_too() {
    let (mut doc, _) = with_tabs();
    let all: Selection = doc.data().loops.iter().map(|l| l.id).collect();
    groups::group(&mut doc, &all).expect("a group");
    let one = doc.selection().clone();
    crate::commands::modify::mirror(&mut doc, &one, true).expect("mirrored");
    crate::commands::modify::rotate(&mut doc, &one, [50.0, 60.0], 30.0).expect("turned");
    let was = places_of(doc.data());
    assert!(was.iter().all(|x| x.1.len() == 9), "{was:?}");
    doc.take_follow_note();
    for (name, field, to, back) in EDITS {
        let mut set = |x: FieldValue| {
            doc.set_selection(one.clone());
            let (at, mut v) = selected_box_at(&ToolContext::of(&doc)).expect("the box");
            v.set(field, x, &FieldContext::default()).expect("a value");
            edit_box(&mut doc, at, &v).expect("edited");
            places_of(doc.data())
        };
        let was = set(back.clone());
        assert_ne!(set(to), was, "{name}");
        same(&set(back), &was, name);
        assert_eq!(doc.take_follow_note(), None, "{name}");
    }
    groups::duplicate_linked(&mut doc, &one, [0.0, 300.0]).expect("a copy");
    let was = places_of(doc.data());
    assert_eq!(thickness(&mut doc, 11.0), None);
    assert_ne!(places_of(doc.data()), was);
    assert_eq!(thickness(&mut doc, 12.0), None);
    same(&places_of(doc.data()), &was, "thickness");
    assert_eq!(doc.take_follow_note(), None);
}

/// Slots that go with another thickness take their tabs with them, which is said once: by a step, at the end of a drag of the value in
/// the stock card, and after the box was opened as another group's neighbour.
#[test]
fn slots_that_go_with_another_thickness_say_so() {
    use crate::commands::panel::{apply, Intent};
    let stock = |doc: &Document, t: f64| crate::model::Stock {
        t,
        ..doc.data().stock.clone()
    };
    type Way<'a> = &'a dyn Fn(&mut Document);
    let ways: [(&str, Way); 4] = [
        ("step", &|doc| {
            set_stock(doc, stock(doc, 12.0), false).expect("set");
        }),
        ("drag", &|doc| {
            for t in [5.0, 7.0, 9.0, 12.0, 11.0] {
                let o = set_stock(doc, stock(doc, t), true).expect("set");
                assert_eq!(o.value, None);
            }
        }),
        ("card", &|doc| {
            for t in [5.0, 9.0, 12.0] {
                apply(doc, &Intent::Stock(stock(doc, t))).expect("set");
            }
        }),
        ("opened group", &|doc| {
            let id = doc.data().instances[0].id;
            let mut sub = crate::parts::edit_session(doc.data(), id).expect("opens");
            sub.stock = stock(doc, 12.0);
            crate::commands::parts::commit_session(doc, id, "Other", &sub).expect("closes");
        }),
    ];
    for (name, way) in ways {
        let (mut doc, _) = doc_with(&[(tool::DIV_W, FieldValue::Count(1))]);
        assert_eq!(thickness(&mut doc, 4.0), None);
        let other =
            [0.0, 50.0].map(|x| crate::shapes::new_rect([x, 400.0], [x + 30.0, 420.0], 0.0, None));
        let other = crate::commands::add_shapes(&mut doc, None, other.into()).expect("shapes");
        groups::group(&mut doc, &other.value.into_iter().collect()).expect("a group");
        hold_tabs(&mut doc);
        let slots = doc.data().loops.len();
        way(&mut doc);
        doc.end_continuous();
        // each had four tabs of either operation, and a start
        let gone = 8 * (slots - doc.data().loops.len());
        assert!(gone > 0, "{name}");
        let note = doc.take_follow_note().expect("a note");
        let said = format!("{gone} holding tabs went");
        assert!(note.contains(&said), "{name}: {note}");
        assert!(note.contains("start is automatic again"), "{name}: {note}");
        assert_eq!(note.matches("holding tab").count(), 1, "{name}: {note}");
    }
}

/// How far a tab at `p` of the plate `l` is on along the sides it can be on: those its fingers, as deep as `deep`, go in from.
fn on_sides(l: &LoopData, p: P, deep: f64) -> [Option<f64>; 4] {
    let b = crate::shapes::bbox(l).expect("a plate");
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (x, y) = (p[0] - b[0], p[1] - b[1]);
    let on = |off: f64, along: f64| (off <= deep + 0.01).then_some(along);
    [
        on(y, x / w),
        on(w - x, y / h),
        on(h - y, x / w),
        on(x, y / h),
    ]
}

/// A tab stays on its side of a plate, about as far along it, whatever becomes of the fingers, also when a finger comes farther to a
/// corner than the plate does there (the default box of the form in another thickness).
#[test]
fn a_tab_stays_on_its_side_of_a_plate_with_other_fingers() {
    let sizes = [
        [120.0, 80.0, 50.0],
        [200.0, 120.0, 80.0],
        [160.0, 100.0, 70.0],
        [300.0, 200.0, 100.0],
    ];
    let mut wrong = vec![];
    for [w, d, h] in sizes {
        for (finger, t) in [(10.0, 12.0), (10.0, 5.0), (15.0, 9.0), (20.0, 3.0)] {
            let (mut doc, key) = doc_with(&[
                (tool::WIDTH, FieldValue::Length(w)),
                (tool::DEPTH, FieldValue::Length(d)),
                (tool::HEIGHT, FieldValue::Length(h)),
                (tool::FINGER, FieldValue::Length(finger)),
            ]);
            assert_eq!(thickness(&mut doc, t), None);
            crate::commands::scripted::run(&mut doc, None, |d| {
                for l in &d.loops {
                    let at = (0..40).filter_map(|k| places::round(l, (k as f64 + 0.37) / 40.0));
                    let at = at.map(|place| TabPt { s: l.id, place });
                    let p = &mut d.ops[0].p;
                    p.tab_pts.get_or_insert_default().extend(at);
                    p.tabs = true;
                }
            })
            .expect("tabs");
            let was = (doc.data().clone(), places_of(doc.data()));
            let mut look = |doc: &mut Document, now_t: f64, now_f: f64, what: String| {
                assert_eq!(doc.take_follow_note(), None, "{what}");
                for ((id, was_at), (_, now_at)) in was.1.iter().zip(places_of(doc.data())) {
                    let of = |d: &ProjectData| d.loops.iter().find(|l| l.id == *id).cloned();
                    let (a, b) = (of(&was.0).expect("it"), of(doc.data()).expect("it"));
                    let b_box = crate::shapes::bbox(&b).expect("a plate");
                    for (p, q) in was_at.iter().zip(&now_at) {
                        let (on, now) = (on_sides(&a, *p, t), on_sides(&b, *q, now_t));
                        let long = [b_box[2] - b_box[0], b_box[3] - b_box[1]];
                        let off =
                            (0..4).filter_map(|k| Some((on[k]? - now[k]?).abs() * long[k % 2]));
                        let off = off.fold(f64::INFINITY, f64::min);
                        if off > finger.max(now_f) + t.max(now_t) {
                            wrong.push(format!("{what}: {p:?} came to {q:?}, {off:.1} mm"));
                        }
                    }
                }
            };
            for to in [3.0, 6.0, 9.0, 12.0] {
                let mut doc = Document::new(doc.file().clone(), String::new());
                assert_eq!(thickness(&mut doc, to), None);
                let what = format!("{w}x{d}x{h} finger {finger}, {t} to {to} mm");
                look(&mut doc, to, finger, what);
            }
            for to in [8.0, 12.0, 20.0] {
                let mut doc = Document::new(doc.file().clone(), String::new());
                edit(&mut doc, key, &[(tool::FINGER, FieldValue::Length(to))]);
                let what = format!("{w}x{d}x{h} {t} mm, finger {finger} to {to}");
                look(&mut doc, t, to, what);
            }
        }
    }
    let n = wrong.len();
    assert!(n == 0, "{n} tabs: {}", wrong[..n.min(9)].join("\n"));
}

/// Every frame of a drag counts from where it began, also when the fingers only changed in the middle of it.
#[test]
fn a_drag_of_the_thickness_there_and_back_leaves_every_tab_where_it_was() {
    for [w, finger, t, by] in [
        [120.0, 12.0, 6.0, 3.0],
        [300.0, 15.0, 9.0, 3.0],
        [250.0, 18.0, 12.0, 3.0],
        // through thicknesses at which other fingers fit
        [120.0, 10.0, 12.0, 9.0],
        [100.0, 10.0, 9.0, 6.0],
        [160.0, 8.0, 12.0, 8.0],
    ] {
        let (mut doc, _) = doc_with(&[
            (tool::WIDTH, FieldValue::Length(w)),
            (tool::FINGER, FieldValue::Length(finger)),
        ]);
        assert_eq!(thickness(&mut doc, t), None);
        hold_tabs(&mut doc);
        let was = places_of(doc.data());
        let down = (1..=30).map(|k| t - by / 30.0 * k as f64);
        let up = (1..=60).map(|k| t - by + by / 30.0 * k as f64);
        for to in down.chain(up).chain([t]) {
            let to = crate::model::Stock {
                t: to,
                ..doc.data().stock.clone()
            };
            set_stock(&mut doc, to, true).expect("set");
        }
        doc.end_continuous();
        same(&places_of(doc.data()), &was, &format!("{w} at {t}"));
        assert_eq!(doc.take_follow_note(), None);
    }
}
