//! An operation places all its tabs one way. Switched from even tabs to tabs placed by hand while a group is open, what is outside
//! the group keeps its tabs where they were cut.
use super::*;
use patiocnc_core::commands::panel::{apply, Intent};
use patiocnc_core::commands::parts as part_commands;
use patiocnc_core::ids::OperationId;
use patiocnc_core::toolpath::Move;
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
        l.start = (k % 3 == 0).then_some(0.4);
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
    scripted::run(session, None, |d| d.ops[0].p.tab_pts = Some(spread.clone())).unwrap();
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

/// Where the tool goes up onto a tab or down from one (mm), in the order it does.
fn tabs(d: &ProjectData) -> Vec<[f64; 2]> {
    let moves = generate(d, Units::Metric).unwrap().moves;
    let onto = |m: &&Move| m.cut && m.pass > 0 && m.from[..2] == m.to[..2];
    let on_tab = |z: f64| (z + 0.5).abs() < 1e-6;
    (moves.iter().filter(onto))
        .filter(|m| on_tab(m.from[2]) || on_tab(m.to[2]))
        .map(|m| [m.to[0], m.to[1]])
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
        // two groups beside the opened one, one of them in another
        let inner = group(&mut doc, &ids(&[2, 7]));
        let mut both = ids(&[4]);
        both.insert(inner);
        group(&mut doc, &both);
        let at = group(&mut doc, &ids(&[1, 3]));
        let before = doc.data().clone();

        let note = switched(&mut doc, at);
        assert!(note.is_empty(), "{note}");
        assert!(doc.data().ops[0].p.tab_pts.is_some());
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
