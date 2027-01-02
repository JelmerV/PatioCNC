//! An operation places all its tabs one way. Switched from even tabs to tabs placed by hand while a group is open, what is outside
//! the group keeps its tabs where they were cut.
use super::*;
use patiocnc_core::commands::panel::{apply, Intent};
use patiocnc_core::commands::parts as part_commands;
use patiocnc_core::ids::OperationId;
use patiocnc_core::{generate, parts};

fn op() -> OperationId {
    OperationId::from_wire(1).unwrap()
}

/// Nine shapes, 1 to 9, with even tabs: rectangles and triangles, some with a start point, and when `round` circles and rectangles
/// with round corners.
fn tabbed(kind: OpKind, round: bool) -> Document {
    let mut d = grid(kind);
    let p = &mut d.ops[0].p;
    (p.tabs, p.tab_w, p.tab_h, p.tab_n) = (true, Some(3.0), Some(0.5), Some(3.0));
    for (k, l) in d.loops.iter_mut().enumerate() {
        let b = shapes::bbox(l).unwrap();
        let (x, y) = (b[0], b[1]);
        let new = match k % 4 {
            0 => continue,
            1 if round => shapes::new_circle([x + 12.0, y + 11.0], 21.0, Some(op())),
            2 if round => shapes::new_rect([x, y], [x + 27.0, y + 19.0], 4.0, Some(op())),
            _ => {
                let pts = [[x, y], [x + 24.0, y + 3.0], [x + 9.0, y + 26.0]];
                shapes::new_poly(&pts, true, Some(op())).unwrap()
            }
        };
        *l = LoopData { id: l.id, ..new };
        l.start = shapes::places::round(l, 0.4).filter(|_| k % 3 == 0);
    }
    document(d)
}

fn group(doc: &mut Document, sel: &Selection) -> ObjectId {
    one(&done(groups::group(doc, sel)))
}

fn linked(doc: &mut Document, at: ObjectId, to: [f64; 2]) -> ObjectId {
    let sel = Selection::from([at]);
    one(&done(groups::duplicate_linked(doc, &sel, to)))
}

/// What the switch in the panel of the operation does: tabs to move by hand, spread along the outlines.
fn by_hand(session: &mut Document) {
    let d = session.data();
    let spread = shapes::auto_tabs(&d.loops, op(), 3);
    apply(session, &Intent::PartTabs(op(), Some(3))).unwrap();
    scripted::run(session, None, |d| {
        let o = d.ops.iter_mut().find(|o| o.id == op());
        o.unwrap().p.tab_pts = Some(spread.clone());
    })
    .unwrap();
}

/// And back: evenly spaced ones.
fn evenly(session: &mut Document) {
    apply(session, &Intent::PartTabs(op(), None)).unwrap();
    scripted::run(session, None, |d| d.ops[0].p.tab_pts = None).unwrap();
}

/// Switches the tabs in the group placed as `at` and closes it. The notes of that.
fn switched(doc: &mut Document, at: ObjectId) -> String {
    let mut session = doc.session(parts::edit_session(doc.data(), at).unwrap());
    by_hand(&mut session);
    let sub = session.data().clone();
    part_commands::commit_session(doc, at, "G", &sub).unwrap();
    doc.take_follow_note().unwrap_or_default()
}

/// The project without the group placed as `at`.
fn without(d: &ProjectData, at: ObjectId) -> ProjectData {
    let mut d = d.clone();
    d.instances.retain(|i| i.id != at);
    d
}

/// Where the ramp up onto a tab ends or the one down from it begins (mm), in the order the tool gets there.
fn tabs(d: &ProjectData) -> Vec<[f64; 2]> {
    let on_tab = |p: &[f64; 3]| (p[2] + 0.5).abs() < 1e-6;
    let moves = generate(d, Units::Metric).unwrap().moves;
    (moves.iter().filter(|m| m.cut && m.pass > 0))
        .filter_map(|m| match (on_tab(&m.from), on_tab(&m.to)) {
            (false, true) => Some(m.to),
            (true, false) => Some(m.from),
            _ => None,
        })
        .map(|[x, y, _]| [x, y])
        .collect()
}

/// The same tabs in the same places. Where a path turns in short pieces, as round a circle, a tab placed by hand cannot be told to be
/// near every corner of it: there it may be a little further on.
fn assert_same_tabs(a: &ProjectData, b: &ProjectData, what: &str) {
    let (a, b) = (tabs(a), tabs(b));
    assert!(a.len() >= 6, "{what}: {}", a.len());
    assert_eq!(a.len(), b.len(), "{what}");
    for (a, b) in a.iter().zip(&b) {
        let off = (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(off < 0.15, "{what}: {a:?} is at {b:?}");
    }
}

#[test]
fn even_tabs_outside_the_opened_group_stay_where_they_were_cut() {
    for (kind, round) in [OpKind::Outside, OpKind::Inside, OpKind::Online]
        .into_iter()
        .flat_map(|k| [(k, false), (k, true)])
    {
        let what = format!("{kind:?} round {round}");
        let mut doc = tabbed(kind, round);
        // the operation before it ends somewhere else
        scripted::run(&mut doc, None, |d| {
            let mut first = d.ops[0].clone();
            first.id = OperationId::from_wire(2).unwrap();
            (first.p.kind, first.p.tabs) = (OpKind::Online, false);
            d.loops[8].ops.push(first.id);
            d.ops.insert(0, first);
            d.oid = 2;
        })
        .unwrap();
        // two groups beside the opened one, one of them in another
        let inner = group(&mut doc, &ids(&[2, 7]));
        let mut both = ids(&[4]);
        both.insert(inner);
        group(&mut doc, &both);
        let at = group(&mut doc, &ids(&[1, 3]));
        let before = doc.data().clone();

        let note = switched(&mut doc, at);
        assert!(note.is_empty(), "{note}");
        assert!(doc.data().ops[1].p.tab_pts.is_some());
        let (was, now) = (without(&before, at), without(doc.data(), at));
        assert_same_tabs(&was, &now, &what);
        if !round {
            assert!(programs(&was) == programs(&now), "{what}: the program");
        }
        assert_eq!(tabs(doc.data()).len(), tabs(&before).len(), "{what}");
        doc.undo(Scope::All).unwrap();
        assert!(same(doc.data(), &before), "one step");
    }
}

/// With several sheets too, where every program counts from the corner of its own sheet.
#[test]
fn even_tabs_outside_the_opened_group_stay_on_every_sheet() {
    for apart in [false, true] {
        let mut d = tabbed(OpKind::Outside, false).data().clone();
        let mut sheet = d.stock.clone();
        (sheet.w, sheet.h) = (d.stock.w.max(3000.0), d.stock.h.max(3000.0));
        let at = [d.stock.w + 40.0, 15.0];
        d.sheets.push(patiocnc_core::model::Sheet {
            id: patiocnc_core::ids::ObjectId::NONE,
            x: at[0],
            y: at[1],
            stock: sheet,
            clamps: None,
        });
        for l in d.loops.iter_mut().filter(|l| apart && l.id.get() > 5) {
            shapes::translate(l, at[0] + 60.0, at[1] + 60.0);
        }
        patiocnc_core::ids::normalize(&mut d);
        let mut doc = document(d);
        let at = group(&mut doc, &ids(&[1, 3]));
        let before = doc.data().clone();
        let note = switched(&mut doc, at);
        assert!(note.is_empty(), "{note}");
        assert!(doc.data().ops[0].p.tab_pts.is_some());
        let programs = |d: &ProjectData| {
            let made = patiocnc_core::sheets::generate(&without(d, at), Units::Metric).unwrap();
            made.into_iter().map(|s| s.out.gcode()).collect::<Vec<_>>()
        };
        let (was, now) = (programs(&before), programs(doc.data()));
        assert_eq!(was.len(), 1 + usize::from(apart));
        assert!(was == now, "apart {apart}");
    }
}

/// Linked copies have one set of tabs: moved ones cut the same, and a turned one is told of when it does not.
#[test]
fn even_tabs_of_linked_copies_outside_stay_or_it_is_said() {
    let mut told = 0;
    for turned in [false, true] {
        let mut doc = tabbed(OpKind::Outside, false);
        scripted::run(&mut doc, None, |d| {
            (d.stock.w, d.stock.h) = (400.0, 400.0);
        })
        .unwrap();
        let other = group(&mut doc, &ids(&[2, 4]));
        let copy = linked(&mut doc, other, [0.0, 170.0]);
        if turned {
            scripted::run(&mut doc, None, |d| {
                let i = d.instances.iter_mut().find(|i| i.id == copy).unwrap();
                (i.rot_deg, i.mirror) = (90.0, true);
                i.x += 150.0;
            })
            .unwrap();
        }
        let at = group(&mut doc, &ids(&[1, 3]));
        let before = doc.data().clone();
        let note = switched(&mut doc, at);
        let (was, now) = (without(&before, at), without(doc.data(), at));
        // two of the even ones can have run into each other
        assert!(tabs(&now).len() >= tabs(&was).len(), "none is lost");
        let kept = programs(&was) == programs(&now);
        let said = note.contains("the same on every linked copy");
        assert!(kept != said, "turned {turned}: {note}");
        assert!(kept || turned, "{note}");
        told += usize::from(said);
    }
    assert_eq!(told, 1);
}

/// A group in the opened one, opened itself: what is around it in both levels keeps its tabs.
#[test]
fn even_tabs_stay_around_a_group_in_the_opened_group() {
    let mut doc = tabbed(OpKind::Outside, false);
    let inner = group(&mut doc, &ids(&[2, 7]));
    let mut both = ids(&[4]);
    both.insert(inner);
    let outer = group(&mut doc, &both);
    let before = doc.data().clone();
    let mut session = doc.session(parts::edit_session(doc.data(), outer).unwrap());
    switched(&mut session, inner);
    let sub = session.data().clone();
    part_commands::commit_session(&mut doc, outer, "G", &sub).unwrap();
    let rest = |d: &ProjectData| {
        let mut d = d.clone();
        d.parts.iter_mut().for_each(|p| p.children.clear());
        d
    };
    let (was, now) = (rest(&before), rest(doc.data()));
    assert_same_tabs(&was, &now, "around");
    assert!(programs(&was) == programs(&now));
}

/// Tabs that are off, and an operation that had tabs placed by hand already.
#[test]
fn tabs_that_are_off_come_back_where_they_were() {
    let mut doc = tabbed(OpKind::Outside, false);
    let at = group(&mut doc, &ids(&[1, 3]));
    let was = without(doc.data(), at);
    scripted::run(&mut doc, None, |d| d.ops[0].p.tabs = false).unwrap();
    switched(&mut doc, at);
    scripted::run(&mut doc, None, |d| d.ops[0].p.tabs = true).unwrap();
    assert!(programs(&was) == programs(&without(doc.data(), at)));

    // by hand already: nothing outside changes
    scripted::run(&mut doc, None, |d| {
        d.ops[0].p.tab_pts.as_mut().unwrap().truncate(4)
    })
    .unwrap();
    let before = doc.data().clone();
    switched(&mut doc, at);
    assert_eq!(doc.data().ops[0].p.tab_pts, before.ops[0].p.tab_pts);
}

/// From tabs placed by hand to even ones in the editor, and by hand again later, there or outside: the old ones of the other groups do
/// not come back. Back again before Done, nothing outside changed.
#[test]
fn old_tabs_of_other_groups_do_not_come_back() {
    let start = |old: bool| {
        let mut doc = tabbed(OpKind::Outside, false);
        group(&mut doc, &ids(&[2, 4]));
        let at = group(&mut doc, &ids(&[1, 3]));
        if old {
            by_hand(&mut doc);
            // where no even tab comes
            scripted::run(&mut doc, None, |d| {
                for t in d.parts.iter_mut().flat_map(|p| &mut p.tabs) {
                    t.place.at = 0.9 * t.place.at + 0.03;
                }
            })
            .unwrap();
            let mut session = doc.session(parts::edit_session(doc.data(), at).unwrap());
            evenly(&mut session);
            let sub = session.data().clone();
            part_commands::commit_session(&mut doc, at, "G", &sub).unwrap();
            assert!(doc.data().ops[0].p.tab_pts.is_none());
        }
        (doc, at)
    };
    let even = [false, true].map(|old| programs(start(old).0.data()));
    assert!(even[0] == even[1]);
    for in_editor in [true, false] {
        let [a, b] = [false, true].map(|old| {
            let (mut doc, at) = start(old);
            match in_editor {
                true => drop(switched(&mut doc, at)),
                false => by_hand(&mut doc),
            }
            programs(doc.data())
        });
        assert!(a == b, "by hand again, in the editor {in_editor}");
    }

    let (mut doc, at) = start(false);
    by_hand(&mut doc);
    let before = doc.data().clone();
    let mut session = doc.session(parts::edit_session(doc.data(), at).unwrap());
    evenly(&mut session);
    by_hand(&mut session);
    let sub = session.data().clone();
    part_commands::commit_session(&mut doc, at, "G", &sub).unwrap();
    assert!(programs(&without(doc.data(), at)) == programs(&without(&before, at)));
}

/// Too many points to work the toolpath out for the tabs: they are spread along the outlines, and the note names the operation.
#[test]
fn tabs_that_cannot_be_looked_up_are_told_of() {
    let mut d = tabbed(OpKind::Outside, false).data().clone();
    let ring = |x: f64| {
        let at = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / 70_000.0;
            [x + 400.0 * a.cos(), 700.0 + 400.0 * a.sin()]
        };
        let pts: Vec<[f64; 2]> = (0..70_000).map(at).collect();
        shapes::new_poly(&pts, true, Some(op())).unwrap()
    };
    d.loops.extend([500.0, 1500.0, 2500.0].map(ring));
    patiocnc_core::ids::normalize(&mut d);
    let mut doc = document(d);
    let at = group(&mut doc, &ids(&[1, 3]));
    let note = switched(&mut doc, at);
    assert!(
        note.contains("Profile outside") && note.contains("could not be worked out"),
        "{note}"
    );
    let tabs = doc.data().ops[0].p.tab_pts.as_ref().unwrap();
    assert_eq!(tabs.len(), 3 * doc.data().loops.len());
}

/// A lookup that is stopped is not remembered, so the next one finds the tabs. One given up on is: what it still finds comes too late.
#[test]
fn a_stopped_lookup_is_forgotten_and_one_given_up_on_stays() {
    use patiocnc_core::parts::even_tabs::Tabs;
    use patiocnc_core::toolpath::Cancel;
    let mut doc = tabbed(OpKind::Outside, false);
    let at = group(&mut doc, &ids(&[1, 3]));
    let mut session = doc.session(parts::edit_session(doc.data(), at).unwrap());
    by_hand(&mut session);
    let sub = session.data().clone();
    let done = |tabs: Tabs| {
        let mut project = doc.session(doc.data().clone());
        part_commands::commit_session_with(&mut project, at, "G", &sub, tabs).unwrap();
        let note = project.take_follow_note().unwrap_or_default();
        note.contains("could not be worked out")
    };
    for checks in [0, 1, 5, 20] {
        assert!(done(Tabs::Find(&Cancel::after_checks(checks))), "{checks}");
    }
    assert!(done(Tabs::Known));
    assert!(!done(Tabs::Find(&Cancel::never())));
    assert!(!done(Tabs::GiveUp), "found before");

    let mut other = session.data().clone();
    other.ops[0].p.tab_w = Some(2.0);
    let done = |tabs: Tabs| {
        let mut project = doc.session(doc.data().clone());
        part_commands::commit_session_with(&mut project, at, "G", &other, tabs).unwrap();
        project.take_follow_note().is_some()
    };
    assert!(done(Tabs::GiveUp));
    assert!(done(Tabs::Find(&Cancel::never())));
}

/// How long Done takes the first time after the switch, which is when the tabs outside the group are looked up, and after that.
#[test]
#[ignore = "measurement: run with --profile fast --ignored --nocapture"]
fn time_of_the_switch_in_a_large_drawing() {
    use std::time::Instant;
    let star = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/website/gallery/star-map.project.json"
    );
    let star = load_project(&std::fs::read_to_string(star).unwrap()).unwrap();
    for name in ["rectangles", "circles", "in 50 groups", "star map"] {
        let mut d = tabbed(OpKind::Outside, false).data().clone();
        let old = d.loops.clone();
        if name == "star map" {
            // every closed shape of it, small ones made larger so that they hold tabs
            let closed = star
                .data
                .loops
                .iter()
                .filter(|l| l.closed() && l.pt.is_none());
            d.loops = closed.cloned().collect();
            for l in &mut d.loops {
                (l.ops, l.grp) = (vec![op()], None);
            }
        } else {
            // the toolpath of circles with tabs takes far longer
            let count = if name == "circles" { 500 } else { 5000 };
            d.loops = (0..count)
                .map(|k| {
                    let at = [(k % 100) as f64 * 40.0, (k / 100) as f64 * 40.0];
                    match name {
                        "circles" => shapes::new_circle(at, 26.0, Some(op())),
                        _ => shapes::new_rect(at, [at[0] + 25.0, at[1] + 25.0], 0.0, Some(op())),
                    }
                })
                .collect();
        }
        (d.stock.w, d.stock.h) = (5000.0, 5000.0);
        let mut first = old[0].clone();
        shapes::translate(&mut first, -200.0, -200.0);
        d.loops.insert(0, first);
        d.loops.iter_mut().for_each(|l| l.id = ObjectId::NONE);
        patiocnc_core::ids::normalize(&mut d);
        let all: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
        let points: usize = d.loops.iter().map(|l| l.pts.len() / 2).sum();
        let mut doc = document(d);
        if name == "in 50 groups" {
            for some in all[1..].chunks(100) {
                group(&mut doc, &some.iter().copied().collect());
            }
        }
        let at = {
            let mut sel = Selection::from([all[0]]);
            if name != "in 50 groups" {
                sel.insert(all[1]);
            } else {
                sel.insert(doc.data().instances[0].id);
            }
            group(&mut doc, &sel)
        };
        let mut session = doc.session(parts::edit_session(doc.data(), at).unwrap());
        let time = |session: &Document| {
            let mut project = doc.session(doc.data().clone());
            let sub = session.data().clone();
            let t = Instant::now();
            part_commands::commit_session(&mut project, at, "G", &sub).unwrap();
            (t.elapsed().as_millis(), tabs_held(project.data()))
        };
        patiocnc_core::commands::edit_shapes(&mut session, None, &ids(&[1]), false, |l| {
            shapes::translate(l, 1.0, 0.0)
        })
        .unwrap();
        let even = time(&session).0;
        by_hand(&mut session);
        let (first, held) = time(&session);
        let again = time(&session).0;
        let t = Instant::now();
        let _ = generate(doc.data(), Units::Metric);
        println!(
            "{name}: {} shapes, {points} points, {held} tabs: Done {even} ms with even tabs, {first} ms after the switch, then {again} ms; the toolpath {} ms",
            all.len(),
            t.elapsed().as_millis()
        );
    }
}

fn tabs_held(d: &ProjectData) -> usize {
    let loose = d.ops[0].p.tab_pts.as_ref().map_or(0, Vec::len);
    loose + d.parts.iter().map(|p| p.tabs.len()).sum::<usize>()
}
