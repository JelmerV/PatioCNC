//! A set that is made again together with what a person can add to it: what is drawn again after it, or another set that is made again in
//! the same step. Each shape is followed once in a step: its tabs and start are where they are on the set alone, which says the same, and a
//! step that moves the set to another sheet ends as two do.
use super::*;
use patiocnc_core::model::ShapeGroup;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::shapes::{CornerKind, LinkedOffset, OffsetSide};
use patiocnc_core::text::{relay_group, RelayFont};
use patiocnc_core::text::{shape_path, Align, Flow};

pub(super) fn linked(doc: &mut Document, f: Feature) -> ObjectId {
    let made = commands::linked::put(doc, None, f, None).unwrap().value;
    *made.expect("a feature").iter().next().unwrap()
}

fn fillet(source: ObjectId) -> Feature {
    Feature::Fillet {
        source,
        radius_mm: 1.0,
        corners: None,
    }
}

pub(super) fn offset(source: ObjectId) -> Feature {
    let offset = LinkedOffset {
        source,
        distance_mm: 2.0,
        side: OffsetSide::Outside,
    };
    Feature::Offset { offset }
}

fn tile(boundary: ObjectId) -> Feature {
    let fill = TileFill {
        boundary,
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Diamond,
            size_mm: 30.0,
            coverage: 0.7,
        },
        offset_mm: [1.0, 0.5],
        rotation_deg: 0.0,
        edges: EdgeTreatment::Trim { min_area_mm2: 4.0 },
    };
    Feature::Tile { fill }
}

/// Letters along the plate `on`.
pub(super) fn text(doc: &mut Document, on: ObjectId) {
    commands::scripted::run(doc, None, |d| {
        let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        let mut letter = rect(0.0, 0.0, 1.0, 1.0);
        letter.grp = Some(gid);
        d.loops.push(letter);
        let (face, font) = patiocnc_core::linetext::fonts()[0];
        let path = shape_path(&d.loops, &d.groups, on).unwrap();
        let spec = serde_json::json!({
            "content": "HELLO", "font": font, "size": 5.0, "spacing": 0.0, "align": Align::Left,
            "flow": Flow::Shape, "path": path, "path_src": on
        });
        d.groups.push(ShapeGroup {
            id: gid,
            name: "Text: HELLO".into(),
            locked: false,
            text: Some(serde_json::from_value(spec).unwrap()),
            linked: None,
            generated: None,
        });
        ids::normalize(d);
        relay_group(d, gid, RelayFont::Line { id: face }, "HELLO", None).unwrap();
    })
    .unwrap();
}

/// Tabs and a start on the shape `id`, which an operation of its own cuts.
fn marked(doc: &mut Document, id: ObjectId) {
    commands::add_operation(doc, &[id].into(), OpKind::Outside).unwrap();
    commands::scripted::run(doc, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        let on = |k: usize| places::round(l, (k as f64 + 0.3) / 7.0).unwrap();
        let tabs = (0..7).map(|k| TabPt {
            s: id,
            place: on(k),
        });
        let (tabs, start) = (tabs.collect(), on(3));
        l.start = Some(start);
        let p = &mut d.ops.last_mut().unwrap().p;
        (p.tabs, p.tab_pts) = (true, Some(tabs));
    })
    .unwrap();
}

type Add = fn(&mut Document, &[ObjectId]);
/// What is added to a set with these plates. Those with "tabs" in the name hold places of their own.
const ADDED: &[(&str, Add)] = &[
    ("Linked Fillet", |d, p| {
        linked(d, fillet(p[0]));
    }),
    ("Linked Fillet with tabs", |d, p| {
        let id = linked(d, fillet(p[0]));
        marked(d, id);
    }),
    ("Linked Fillet of some corners with tabs", |d, p| {
        for (k, id) in p.iter().enumerate() {
            let l = d.data().loops.iter().find(|l| l.id == *id).unwrap();
            let fits = |i: &usize| {
                let one = l.numbers_of_nodes(&[*i].into());
                let made = shapes::round_corners_at(l, CornerKind::Fillet, 1.0, Some(&one));
                made.is_some_and(|(_, done, held)| (done, held) == (1, 0))
            };
            let all = (k % 3..l.pts.count()).step_by(3).filter(fits);
            let some = l.numbers_of_nodes(&all.collect());
            let picked = Feature::Fillet {
                source: *id,
                radius_mm: 1.0,
                corners: Some(some),
            };
            let id = linked(d, picked);
            marked(d, id);
        }
    }),
    ("Linked Fillet on each", |d, p| {
        p.iter().for_each(|id| {
            linked(d, fillet(*id));
        })
    }),
    ("Linked Offset", |d, p| {
        linked(d, offset(p[0]));
    }),
    ("Linked Offset of a Linked Fillet", |d, p| {
        let id = linked(d, fillet(p[p.len() - 1]));
        linked(d, offset(id));
    }),
    ("Linked Inlay", |d, p| {
        let one = [p[0]].into();
        let made = commands::linked::add_inlay(d, &one, None).unwrap().value;
        made.expect("a plug");
    }),
    ("Tile Fill", |d, p| {
        linked(d, tile(p[0]));
    }),
    ("a text along it", |d, p| text(d, p[0])),
    ("a text along it and a Linked Fillet", |d, p| {
        text(d, p[0]);
        linked(d, fillet(p[0]));
    }),
    ("another box with tabs", |d, _| {
        let before = all(d.data());
        let size = [
            (boxes::WIDTH, 100.0),
            (boxes::DEPTH, 84.0),
            (boxes::HEIGHT, 82.0),
        ];
        let size = size.map(|(k, v)| (k, FieldValue::Length(v)));
        work(d, &boxes::BOX, &size, Selection::new(), ObjectId::NONE);
        let new: Vec<ObjectId> = all(d.data()).difference(&before).copied().collect();
        commands::scripted::run(d, None, |d| {
            let mut y = 5.0;
            for l in d.loops.iter_mut().filter(|l| new.contains(&l.id)) {
                let b = shapes::bbox(l).unwrap();
                shapes::translate(l, 400.0 - b[0], y - b[1]);
                y += b[3] - b[1] + 10.0;
            }
        })
        .unwrap();
        new.iter().for_each(|id| marked(d, *id));
        linked(d, fillet(new[0]));
    }),
    ("finger joints with tabs", |d, _| {
        let plate = vec![rect(250.0, 300.0, 90.0, 70.0)];
        let plate = commands::add_shapes(d, None, plate).unwrap().value;
        let sel = plate.into_iter().collect();
        work(d, &fingers::FINGERS, &fingers_right(), sel, ObjectId::NONE);
        let cut = *d.selection().iter().next().unwrap();
        marked(d, cut);
        linked(d, fillet(cut));
    }),
    ("another operation with tabs", |d, p| {
        marked(d, p[p.len() - 1])
    }),
];

const PLACED: [&str; 5] = [
    "loose",
    "in a group",
    "in a mirrored group",
    "in a group in a turned group",
    "in a group with a linked copy",
];

/// Groups everything but the partners, in the way of [`PLACED`]; `last` comes in the outer group.
fn placed(doc: &mut Document, how: usize, last: ObjectId) {
    if how == 0 {
        return;
    }
    let mut sel = all(doc.data());
    if how == 3 {
        sel.remove(&last);
    }
    groups::group(doc, &sel).unwrap();
    let sel = all(doc.data());
    match how {
        2 => {
            modify::mirror(doc, &sel, true).unwrap();
        }
        3 => {
            groups::group(doc, &sel).unwrap();
            let sel = all(doc.data());
            modify::rotate(doc, &sel, [EDGE / 2.0, 300.0], 180.0).unwrap();
        }
        4 => {
            groups::duplicate_linked(doc, &sel, [-250.0, 0.0]).unwrap();
        }
        _ => {}
    }
}

/// How the set comes to `t` mm, and what that says.
type Way = fn(&mut Document, f64) -> Option<String>;

/// Types these for the thickness of the first sheet in the stock card.
fn frames(doc: &mut Document, all: &[f64]) -> Option<String> {
    let stock = doc.data().stock.clone();
    for t in all.iter().copied() {
        let stock = Stock { t, ..stock.clone() };
        panel::apply(doc, &Intent::Stock(stock)).unwrap();
    }
    doc.end_continuous();
    doc.take_follow_note()
}

fn then(doc: &mut Document, t: f64, f: Move) -> Option<String> {
    thicker(doc, t);
    let sel = all(doc.data());
    f(doc, &sel);
    doc.take_follow_note()
}

/// Of a set that stays on the first sheet.
const IN_PLACE: &[(&str, Way)] = &[
    ("one step", |d, t| {
        let stock = d.data().stock.clone();
        cmd::set_stock(d, ObjectId::NONE, Stock { t, ..stock }).unwrap();
        d.take_follow_note()
    }),
    ("typed in two frames", |d, t| frames(d, &[1.0, t])),
    ("typed in many frames", |d, t| {
        frames(d, &[9.0, 1.0, 25.0, 12.0, 6.0, t])
    }),
    ("typed there and back", |d, t| frames(d, &[1.0, t, 6.0])),
];
/// Of one that goes to another.
const AWAY: &[(&str, Way)] = &[
    ("Move to sheet", |d, t| {
        then(d, t, |d, s| {
            let on = second(d);
            cmd::move_to_sheet(d, s, on).unwrap();
        })
    }),
    ("moved", |d, t| then(d, t, |d, s| by(d, s, 830.0))),
    ("a drag", |d, t| {
        then(d, t, |d, s| {
            for dx in [400.0, 430.0] {
                commands::drag_selection(d, s, dx, 0.0).unwrap();
            }
            d.end_continuous();
        })
    }),
    ("rotated", |d, t| {
        then(d, t, |d, s| {
            modify::rotate(d, s, [EDGE, 250.0], 180.0).unwrap();
        })
    }),
    ("mirrored", |d, t| then(d, t, |d, s| mirrored(d, s, true))),
    ("the loose set moved without it", |d, t| {
        thicker(d, t);
        let made = d.data().groups.iter().filter(|g| g.generated.is_some());
        let made: Vec<i64> = made.map(|g| g.id).collect();
        let of = |l: &&LoopData| l.fj.is_some() || l.grp.is_some_and(|g| made.contains(&g));
        let set = d.data().loops.iter().filter(of).map(|l| l.id).collect();
        by(d, &set, 830.0);
        d.take_follow_note()
    }),
    ("moved in the opened group", |d, t| {
        thicker(d, t);
        let id = d.data().instances.first()?.id;
        let mut session = d.session(parts::edit_session(d.data(), id).unwrap());
        let sel = all(session.data());
        by(&mut session, &sel, 830.0);
        let sub = session.data().clone();
        commands::parts::commit_session(d, id, "", &sub).unwrap();
        session.take_follow_note()
    }),
];

/// How far the places are apart of the shapes of `a` that have any, when these have the same outline in `b`, whatever corner that
/// begins at.
fn apart(a: &ProjectData, b: &ProjectData, only: impl Fn(ObjectId) -> bool) -> Option<f64> {
    let far = |p: &P, q: &P| (p[0] - q[0]).hypot(p[1] - q[1]);
    let all = |a: &[P], b: &[P]| a.iter().zip(b).map(|(p, q)| far(p, q)).fold(0.0, f64::max);
    let (a, b) = (seen(a), seen(b));
    let mut most = 0.0f64;
    for x in a.chunks(3).filter(|x| only(x[0].0)) {
        if x[1].2.is_empty() && x[2].2.is_empty() {
            continue;
        }
        let y = b.chunks(3).find(|y| y[0].0 == x[0].0)?;
        let (p, mut q) = (&x[0].2, y[0].2.clone());
        let same = p.len() == q.len()
            && (0..q.len()).any(|_| {
                q.rotate_left(1);
                all(p, &q) < 0.01
            });
        if !same {
            return None;
        }
        for (x, y) in x[1..].iter().zip(&y[1..]) {
            most = most.max(if x.2.len() == y.2.len() {
                all(&x.2, &y.2)
            } else {
                f64::INFINITY
            });
        }
    }
    Some(most)
}

/// How many sets are made again, on the drawing and in groups.
fn sets(d: &ProjectData) -> usize {
    let parts = d.parts.iter().map(|p| (&p.loops, &p.groups));
    let all = parts.chain([(&d.loops, &d.groups)]);
    let of = |(loops, groups): (&Vec<LoopData>, &Vec<ShapeGroup>)| {
        let made = groups.iter().filter(|g| g.generated.is_some());
        made.count() + loops.iter().filter(|l| l.fj.is_some()).count()
    };
    all.map(of).sum()
}

/// What was said of tabs and starts: a text says itself that it follows no longer.
fn of_places(note: Option<String>) -> Vec<String> {
    let note = note.unwrap_or_default();
    let lines = note.lines().filter(|x| !x.starts_with("A text was"));
    lines.map(str::to_string).collect()
}

/// The set of [`held`] wholly on the first sheet, with something added, and the ids of its plates.
fn start(set: Set, k: usize, add: Option<Add>, how: usize) -> (ProjectData, Vec<ObjectId>) {
    let mut doc = doc(held(set, k));
    let plates: Vec<ObjectId> = all(doc.data()).into_iter().collect();
    if let Some(add) = add {
        add(&mut doc, &plates);
    }
    let sel = all(doc.data());
    by(&mut doc, &sel, -100.0);
    let more = [rect(300.0, 20.0, 30.0, 20.0), rect(300.0, 60.0, 30.0, 20.0)];
    let more = commands::add_shapes(&mut doc, None, more.into());
    placed(&mut doc, how, more.unwrap().value[1]);
    (doc.data().clone(), plates)
}

#[test]
fn what_is_drawn_again_after_a_set_leaves_its_places_alone() {
    let run = |d: &ProjectData, f: Way, t: f64| {
        let mut doc = doc(d.clone());
        let said = f(&mut doc, t);
        (doc.data().clone(), of_places(said))
    };
    let (mut alike, mut wrong) = (0, vec![]);
    let (every, mut n) = (std::env::var_os("SHEET_PLACES_ALL").is_some(), 0);
    for (name, add) in ADDED {
        for (how, place) in PLACED.iter().enumerate() {
            // an inlay has one placement
            if *name == "Linked Inlay" && how == 4 {
                continue;
            }
            n += 1;
            for (i, (set, k, t)) in cases().enumerate() {
                // of each set one of the sixteen, another for each thing that is added
                if !every && (i + 5 * n) % 16 != 0 {
                    continue;
                }
                let (alone, plates) = start(set, k, None, how);
                let (with, _) = start(set, k, Some(*add), how);
                // (an inlay takes the plates of a box out of the set)
                let still = sets(&alone) == sets(&with);
                for (way, f) in IN_PLACE.iter().chain(AWAY) {
                    // a fillet without a corner left is a plain outline, which stays when the set goes
                    if name.contains("some corners") && way.contains("without it") {
                        continue;
                    }
                    let what = format!("{set:?} {k}, {name}, {place}, {way} to {t} mm");
                    let (now, said) = run(&with, *f, t);
                    if !name.contains("tabs") && still {
                        let (want, says) = run(&alone, *f, t);
                        // (what is added can lie beside what is mirrored)
                        if let Some(off) = apart(&want, &now, |id| plates.contains(&id)) {
                            alike += 1;
                            if off > 0.01 || said != says {
                                wrong.push(format!("{what}: {off:.3} mm, {said:?} not {says:?}"));
                            }
                        }
                    }
                    if AWAY.iter().any(|x| x.0 == *way) {
                        let mut two = doc(with.clone());
                        f(&mut two, 6.0);
                        let says = of_places(thicker(&mut two, t));
                        let off = apart(two.data(), &now, |_| true).unwrap_or(f64::INFINITY);
                        if off > 0.01 || said != says {
                            wrong.push(format!(
                                "{what} in one step: {off:.3} mm, {said:?} not {says:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    assert!(alike > 12 * n, "{alike} of {n}");
}

/// A gesture counts from where it began, whatever goes and comes back in its frames. At 1 mm a side of a box can have other fingers than
/// before and after: from then on a place there keeps its share of the side and not of its own edge, which is up to 2.8 mm from it.
#[test]
fn a_thickness_typed_in_frames_ends_as_one_step_does() {
    let [(_, one), typed @ .., (_, back)] = IN_PLACE else {
        panic!("four ways")
    };
    for (set, k, t) in cases() {
        let most = if set == Set::Box { 3.0 } else { 0.002 };
        for (how, place) in PLACED.iter().enumerate() {
            let (d, _) = start(set, k, None, how);
            let run = |f: Way| {
                let mut doc = doc(d.clone());
                let said = f(&mut doc, t);
                (doc.data().clone(), said)
            };
            let (want, says) = run(*one);
            for (way, f) in typed {
                let what = format!("{set:?} {k}, {place}, {way} to {t} mm");
                let (now, said) = run(*f);
                let off = apart(&want, &now, |_| true).expect("the same outlines");
                assert!(off < most, "{what}: {off:.3} mm off");
                assert_eq!(said, says, "{what}");
            }
            let what = format!("{set:?} {k}, {place}, {t} mm and back");
            same_again(&d, &run(*back).0, &what);
        }
    }
}
