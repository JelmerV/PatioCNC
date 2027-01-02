//! What the document makes of the tabs and starts of the outlines an edit changes, and what it says of it.
use super::*;
use crate::commands::{run, run_continuous};
use crate::document::Document;
use crate::model::Operation;
use crate::shapes;

type P = [f64; 2];

/// A square of 40 mm cut by one operation, with tabs at `tabs` and its start at `start`.
fn square(tabs: &[P], start: Option<P>) -> Document {
    let mut f = shapes::blank_project();
    let op = OperationId::from_wire(1).expect("an id");
    let tool = f.data.tools[0].id.clone();
    f.data.ops.push(Operation {
        id: op,
        p: shapes::default_op_params(&tool),
        name: String::new(),
    });
    let mut l = shapes::new_poly(
        &[[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]],
        true,
        Some(op),
    )
    .expect("a shape");
    l.name = "Plate".into();
    l.start = start.and_then(|p| places::nearest(&l, p));
    f.data.loops = vec![l];
    crate::ids::normalize(&mut f.data);
    let id = f.data.loops[0].id;
    let tabs = tabs
        .iter()
        .map(|p| shapes::tab_anchor(&f.data.loops, id, *p));
    f.data.ops[0].p.tab_pts = Some(tabs.map(|t| t.expect("a tab")).collect());
    Document::new(f, String::new())
}

fn tabs(d: &Document) -> Vec<P> {
    let d = d.data();
    let list = d.ops[0].p.tab_pts.iter().flatten();
    let at = |t: &TabPt| {
        let l = d.loops.iter().find(|l| l.id == t.s)?;
        Some(places::point_at(l, &t.place)?.0)
    };
    list.map(|t| at(t).expect("on its shape")).collect()
}

fn start(d: &Document) -> Option<P> {
    places::start_point(&d.data().loops[0]).filter(|_| d.data().loops[0].start.is_some())
}

fn near(a: &[P], b: &[P]) -> bool {
    let off = |(a, b): (&P, &P)| (a[0] - b[0]).hypot(a[1] - b[1]);
    a.len() == b.len() && a.iter().zip(b).all(|x| off(x) < 0.003)
}

/// The outline gets the points `to` (mm), of which each pair of `stay` says which old one is which new one.
fn set(d: &mut ProjectData, to: &[P], stay: &[(usize, usize)]) {
    let xy = to.iter().flatten().map(|v| (v * 1000.0) as i64).collect();
    d.loops[0].pts.edited(xy, stay.iter().copied());
}

const ALL: [(usize, usize); 4] = [(0, 0), (1, 1), (2, 2), (3, 3)];

#[test]
fn a_drag_there_and_back_leaves_every_tab_and_the_start_where_they_were() {
    let at = [[10.0, 0.0], [40.0, 30.0]];
    let mut d = square(&at, Some([0.0, 12.0]));
    let before = d.data().clone();
    // the corner at (40, 40) goes to where the next one is, over it, and back; the last side has no length on the way
    for x in [30.0, 10.0, 0.0, -10.0, 0.0, 25.0, 40.0] {
        let to = [[0.0, 0.0], [40.0, 0.0], [x, 40.0], [0.0, 40.0]];
        run_continuous(&mut d, None, |d| set(d, &to, &ALL)).expect("a frame");
        let on = [40.0 + (x - 40.0) * 0.75, 30.0];
        assert!(near(&tabs(&d), &[at[0], on]), "{x}: {:?}", tabs(&d));
        assert!(near(&[start(&d).expect("a start")], &[[0.0, 12.0]]));
    }
    d.end_continuous();
    assert_eq!(d.data(), &before);
    assert_eq!(d.take_follow_note(), None);
}

/// Frames that make the outline with other nodes each time are counted from the first one.
#[test]
fn every_frame_of_a_gesture_counts_from_where_it_began() {
    let mut d = square(&[[10.0, 0.0]], Some([30.0, 0.0]));
    for x in [35.0, 20.0, 5.0, 30.0] {
        let to = [[0.0, 0.0], [x, 0.0], [40.0, 40.0], [0.0, 40.0]];
        run_continuous(&mut d, None, |d| {
            set(d, &to, &[(0, 0), (2, 2), (3, 3)]);
        })
        .expect("a frame");
    }
    d.end_continuous();
    let mut once = square(&[[10.0, 0.0]], Some([30.0, 0.0]));
    let to = [[0.0, 0.0], [30.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
    run(&mut once, None, |d| {
        set(d, &to, &[(0, 0), (2, 2), (3, 3)]);
    })
    .expect("an edit");
    assert!(near(&tabs(&d), &tabs(&once)));
    assert!(near(
        &[start(&d).expect("a start")],
        &[start(&once).expect("a start")]
    ));
    d.undo(crate::history::Scope::Drawing);
    assert!(near(&tabs(&d), &[[10.0, 0.0]]));
    assert!(near(&[start(&d).expect("a start")], &[[30.0, 0.0]]));
}

#[test]
fn a_part_cut_away_takes_its_tabs_and_the_start_and_says_so() {
    let mut d = square(
        &[[10.0, 0.0], [40.0, 10.0], [40.0, 30.0]],
        Some([20.0, 40.0]),
    );
    run(&mut d, None, |d| {
        set(
            d,
            &[[40.0, 40.0], [0.0, 40.0], [0.0, 0.0], [40.0, 0.0]],
            &[(2, 0), (3, 1), (0, 2), (1, 3)],
        );
        d.loops[0].c = 0;
    })
    .expect("opens");
    assert!(near(&tabs(&d), &[[10.0, 0.0]]));
    assert_eq!(start(&d), None);
    let said = d.take_follow_note().expect("says it");
    assert!(said.starts_with("2 holding tabs went with"), "{said}");
    assert!(said.contains("The start is automatic again"), "{said}");
    d.undo(crate::history::Scope::Drawing);
    assert_eq!(tabs(&d).len(), 3);
    assert!(start(&d).is_some());
}

#[test]
fn an_outline_made_anew_says_how_many_tabs_moved_on_which_shape() {
    let mut d = square(&[[10.0, 0.0], [40.0, 10.0]], Some([20.0, 40.0]));
    run(&mut d, None, |d| {
        set(d, &[[100.0, 3.0], [130.0, 9.0], [111.0, 45.0]], &[]);
    })
    .expect("replaces");
    assert_eq!(tabs(&d).len(), 2);
    let said = d.take_follow_note().expect("says it");
    assert!(
        said.starts_with("2 holding tabs of \"Plate\" moved"),
        "{said}"
    );
    assert!(said.contains("The chosen start moved"), "{said}");
}

/// The two sides that go leave nothing in their place: their tabs come to the corner that is left, and are one tab.
#[test]
fn tabs_that_come_to_one_place_become_one() {
    let mut d = square(&[[40.0, 10.0], [20.0, 40.0], [10.0, 0.0]], None);
    run(&mut d, None, |d| {
        let to = [[0.0, 0.0], [40.0, 0.0], [40.0, 0.0], [20.0, 30.0]];
        set(d, &to, &[(0, 0), (1, 1), (3, 2)]);
    })
    .expect("collapses");
    assert!(
        near(&tabs(&d), &[[40.0, 0.0], [10.0, 0.0]]),
        "{:?}",
        tabs(&d)
    );
    let said = d.take_follow_note().expect("says it");
    assert!(
        said.starts_with("2 holding tabs of \"Plate\" moved"),
        "{said}"
    );
    assert!(
        said.ends_with("Tabs that came to the same place became one."),
        "{said}"
    );
}

/// The tabs of a shape in a group are moved, and spoken of, while the group is open; closing it says nothing again.
#[test]
fn an_edit_in_an_opened_group_is_said_there_only() {
    use crate::commands::{groups, parts};
    let mut d = square(&[[10.0, 0.0], [40.0, 10.0]], Some([20.0, 40.0]));
    let other = shapes::new_circle([80.0, 20.0], 5.0, None);
    crate::commands::modify::add_shape(&mut d, other).expect("adds");
    let all = d.data().loops.iter().map(|l| l.id).collect();
    assert!(groups::group(&mut d, &all).is_ok());
    assert_eq!(d.take_follow_note(), None);
    let inst = d.data().instances[0].id;
    let mut file = d.file().clone();
    file.data = crate::parts::edit_session(d.data(), inst).expect("opens");
    let mut inside = Document::new(file, String::new());
    run(&mut inside, None, |d| {
        set(d, &[[100.0, 3.0], [130.0, 9.0], [111.0, 45.0]], &[]);
    })
    .expect("replaces");
    let (now, on) = (tabs(&inside), start(&inside));
    let said = inside.take_follow_note().expect("says it");
    assert!(said.contains("moved along"), "{said}");
    let done = parts::commit_session(&mut d, inst, "x", inside.data()).expect("writes");
    assert!(done.value);
    assert_eq!(d.take_follow_note(), None);
    let p = &d.data().parts[0];
    assert_eq!(p.tabs.len(), now.len());
    assert_eq!(p.loops[0].start.is_some(), on.is_some());
}

/// A shape that is deleted takes its tabs with it without a word: it is what was asked for.
#[test]
fn deleting_a_shape_says_nothing_of_its_tabs() {
    let mut d = square(&[[40.0, 10.0]], Some([10.0, 0.0]));
    let id = d.data().loops[0].id;
    crate::commands::delete_selection(&mut d, &[id].into_iter().collect()).expect("deletes");
    assert!(d.data().loops.is_empty());
    assert_eq!(d.take_follow_note(), None);
}

#[test]
#[should_panic(expected = "not on their shapes")]
fn an_edit_that_puts_a_tab_on_an_edge_that_is_not_there_is_a_fault() {
    let mut d = square(&[[40.0, 10.0]], None);
    let _ = run(&mut d, None, |d| {
        let t = d.ops[0].p.tab_pts.iter_mut().flatten().next();
        t.expect("a tab").place = Place::new(9, 0.5);
    });
}

#[test]
fn a_fillet_of_an_opened_file_still_knows_the_nodes_it_was_made_from() {
    let round = |d: &mut Document, mm: f64| {
        run(d, None, |d| {
            let made = shapes::round_corners(&d.loops[0], shapes::CornerKind::Fillet, mm);
            d.loops[0] = made.expect("corners").0;
        })
        .expect("a fillet");
    };
    let mut d = square(&[[13.0, 0.0], [40.0, 27.0]], Some([0.0, 12.0]));
    round(&mut d, 5.0);
    // and one in the middle of a corner
    run(&mut d, None, |d| {
        let id = d.loops[0].id;
        let tab = shapes::tab_anchor(&d.loops, id, [38.536, 38.536]).expect("a tab");
        d.ops[0].p.tab_pts.get_or_insert_default().push(tab);
    })
    .expect("a tab");
    let text = serde_json::to_string(d.file()).expect("saves");
    let mut opened = Document::new(serde_json::from_str(&text).expect("opens"), String::new());
    for radius in [2.0, 9.0] {
        round(&mut d, radius);
        round(&mut opened, radius);
        assert_eq!(opened.data(), d.data());
        assert_eq!(opened.take_follow_note(), d.take_follow_note());
    }
    assert!(near(&tabs(&d)[..2], &[[13.0, 0.0], [40.0, 27.0]]));
}

/// Another outline with as many nodes has the same numbers for them, and none of them is one it had: every tab moves along it.
#[test]
fn an_outline_drawn_anew_has_no_edge_of_the_old_one() {
    let mut d = square(&[[10.0, 0.0], [40.0, 30.0]], Some([0.0, 12.0]));
    let mut l = d.data().loops[0].clone();
    let far = [[210.0, 5.0], [260.0, 60.0], [190.0, 90.0], [150.0, 20.0]];
    l.pts = shapes::new_poly(&far, true, None).expect("a shape").pts;
    crate::commands::drawing::replace_shape(&mut d, l).expect("replaced");
    assert_eq!(tabs(&d).len(), 2);
    let note = d.take_follow_note().expect("a note");
    assert!(note.contains("2 holding tabs of \"Plate\" moved"), "{note}");
    assert!(note.contains("start moved"), "{note}");
}

/// What the app then does: it never puts one elsewhere without a word.
#[test]
fn a_tab_and_a_start_on_an_edge_that_is_not_there_are_put_back_with_a_message() {
    let d = square(&[[40.0, 10.0], [10.0, 0.0]], Some([30.0, 0.0]));
    let off = Place::new(9, 0.5);
    let (mut l, mut o) = (d.data().loops[0].clone(), d.data().ops[0].clone());
    l.start = Some(off);
    o.p.tab_pts.as_mut().expect("tabs")[0].place = off;
    let replaced = |l: LoopData| Change::Shape(ListEdit::Replace { id: l.id, value: l });
    let op = ListEdit::Replace { id: o.id, value: o };
    let mut changes = vec![replaced(l), Change::Operation(Box::new(op))];
    let told = mend(d.data(), &mut changes);
    assert_eq!(told.moved, [("Plate".to_string(), 1)]);
    assert_eq!(told.start, Some(true));
    assert!(told.note().is_some());
    let mut after = d.data().clone();
    crate::document::edit::apply(&mut after, changes).expect("an edit");
    assert!(all_there(&after));
}

/// A frame that mirrors a shape and makes it again with other nodes: the tab and the start go along with the mirror first.
#[test]
fn a_shape_that_is_mirrored_and_made_again_in_one_frame_or_step_keeps_its_places() {
    for (gesture, earlier) in [(false, false), (true, false), (true, true)] {
        let mut d = square(&[[40.0, 10.0]], Some([30.0, 0.0]));
        if earlier {
            // made with other nodes before, in the same gesture
            let to = [
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 40.0],
                [20.0, 40.0],
                [0.0, 40.0],
            ];
            run_continuous(&mut d, None, |d| set(d, &to, &ALL[..3])).expect("a frame");
        }
        let was = d.data().loops[0].clone();
        let (mut half, mut ops) = (vec![was.clone()], d.data().ops.clone());
        let sel = [was.id].into();
        shapes::mirror_selection_about(&mut half, &mut ops, &sel, true, [100.0, 0.0]);
        let half = half.remove(0);
        // it goes round as the mirrored one does, and keeps the number of one corner
        let mut new = half.clone();
        let to = [
            [200.0, 0.0],
            [200.0, 40.0],
            [180.0, 42.0],
            [160.0, 40.0],
            [160.0, 0.0],
        ];
        let xy = to.iter().flatten().map(|v| (v * 1000.0) as i64).collect();
        new.pts.edited(xy, [(half.pts.count() - 1, 0)]);
        let op = ops.remove(0);
        let changes = vec![
            Change::Shape(ListEdit::Replace {
                id: was.id,
                value: new,
            }),
            Change::Operation(Box::new(ListEdit::Replace {
                id: op.id,
                value: op,
            })),
        ];
        let from = vec![half];
        let remade = Remade { from, gone: vec![] };
        d.remaking(remade, |d| match gesture {
            true => d.apply_continuous(None, changes),
            false => d.apply(None, changes),
        })
        .expect("an edit");
        d.end_continuous();
        let what = format!("{gesture} {earlier}");
        assert!(near(&tabs(&d), &[[160.0, 10.0]]), "{what}: {:?}", tabs(&d));
        let start = start(&d).expect("a start");
        assert!(near(&[start], &[[170.0, 0.0]]), "{what}: {start:?}");
    }
}

/// Frames that move a shape and then one that draws it anew, with a corner cut off: no node is the same one, so where it lies says which
/// edges go on. That is where the frames before left it.
#[test]
fn a_shape_that_is_drawn_anew_after_it_moved_in_a_gesture_keeps_its_places() {
    for moves in [
        &[][..],
        &[200.0],
        &[200.0, 30.0],
        &[200.0, 30.0, -230.0],
        &[7.0, 0.0],
    ] {
        let mut d = square(&[[40.0, 10.0], [25.0, 40.0]], Some([0.0, 12.0]));
        for dx in moves {
            run_continuous(&mut d, None, |d| {
                shapes::translate(&mut d.loops[0], *dx, 0.0)
            })
            .expect("a frame");
        }
        let x: f64 = moves.iter().sum();
        let to = [
            [0.0, 0.0],
            [32.0, 0.0],
            [40.0, 8.0],
            [40.0, 40.0],
            [0.0, 40.0],
        ];
        let to = to.map(|p| [p[0] + x, p[1]]);
        run_continuous(&mut d, None, |d| {
            d.loops[0].pts = shapes::new_poly(&to, true, None).expect("a shape").pts;
        })
        .expect("a frame");
        d.end_continuous();
        let want = [[40.0 + x, 10.0], [25.0 + x, 40.0]];
        assert!(near(&tabs(&d), &want), "{moves:?}: {:?}", tabs(&d));
        let start = start(&d).expect("a start");
        assert!(near(&[start], &[[x, 12.0]]), "{moves:?}: {start:?}");
    }
}

/// A shape with a chosen start goes, and another one changes in the same step. Loose and in a group the same is said: that the start is
/// automatic again, unless the one that changed has a start.
#[test]
fn a_start_that_goes_beside_a_changed_shape_is_said_alike_in_a_group() {
    for has_start in [false, true] {
        let said = [false, true].map(|grouped| {
            let mut d = square(&[], Some([20.0, 40.0]));
            let points = [[60.0, 0.0], [90.0, 0.0], [90.0, 40.0], [60.0, 40.0]];
            let mut other = shapes::new_poly(&points, true, None).expect("a shape");
            other.start = Some(places::nearest(&other, [75.0, 40.0]).expect("on it"));
            other.start = other.start.filter(|_| has_start);
            crate::commands::modify::add_shape(&mut d, other).expect("adds");
            if grouped {
                let all = d.data().loops.iter().map(|l| l.id).collect();
                assert!(crate::commands::groups::group(&mut d, &all).is_ok());
            }
            d.take_follow_note();
            run(&mut d, None, |d| {
                let all = match grouped {
                    true => &mut d.parts[0].loops,
                    false => &mut d.loops,
                };
                all.remove(0);
                let longer = [60000, 0, 95000, 0, 95000, 40000, 60000, 40000];
                all[0].pts.edited(longer.to_vec(), ALL);
            })
            .expect("changes");
            d.take_follow_note()
        });
        assert_eq!(said[0], said[1], "{has_start}");
        let automatic = |s: &String| s.contains("The start is automatic again");
        assert_eq!(said[0].as_ref().is_some_and(automatic), !has_start);
    }
}
