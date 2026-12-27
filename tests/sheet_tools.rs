//! The tools and what they made read the sheet it lies on ([plan](../docs/plans/sheets.md), MS4): each tool on sheet 2 gives what it gives
//! on a one-sheet project of that board, moved; a new thickness makes again only what lies on that sheet; a set moved to a sheet of
//! another thickness is made for it, and one over two thicknesses stays as it was.
use patiocnc_core::commands::fit_joints::fit_selection;
use patiocnc_core::commands::fit_joints::FitParams;
use patiocnc_core::commands::{self, generate as gen, project, regen, sheets as cmd, tools as run};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::model::{Generated, LoopData, Machine, Operation, ProjectData, Sheet, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::surface::{self, SurfaceSpec};
use patiocnc_core::tools::{
    align, boxes, fingers, fit_joints, nest, ShapeTool, ToolContext, ToolPlan, REGISTRY,
};
use patiocnc_core::{parts, shapes, sheets};

/// The corner of the second sheet.
pub(crate) const AT: [f64; 2] = [900.0, 40.0];

pub(crate) fn board(w: f64, h: f64, t: f64) -> Stock {
    Stock {
        w,
        h,
        t,
        ..shapes::blank_project().data.stock
    }
}

pub(crate) fn blank(stock: Stock) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    d.stock = stock;
    d.machine = Some(Machine::default());
    d
}

/// Puts `loops` and a second sheet for them with its corner at [`AT`] beside a sheet of 800 × 600 × 18 mm with a drawing of its own.
pub(crate) fn beside_another(stock: Stock, loops: &[LoopData]) -> ProjectData {
    let mut d = blank(board(800.0, 600.0, 18.0));
    d.loops
        .push(shapes::new_rect([20.0, 30.0], [90.0, 130.0], 0.0, None));
    ids::normalize(&mut d);
    d.sheets.push(Sheet {
        id: ObjectId::NONE,
        x: AT[0],
        y: AT[1],
        stock,
        clamps: None,
    });
    ids::normalize(&mut d);
    for l in loops {
        let mut l = l.clone();
        l.id = ObjectId::NONE;
        shapes::translate(&mut l, AT[0], AT[1]);
        d.loops.push(l);
    }
    ids::normalize(&mut d);
    d
}

pub(crate) fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

pub(crate) fn second(d: &ProjectData) -> ObjectId {
    d.sheets[0].id
}

pub(crate) fn plan(
    doc: &Document,
    t: &dyn ShapeTool,
    set: &[(&str, FieldValue)],
    on: ObjectId,
) -> ToolPlan {
    let mut v = Values::defaults(t.descriptor().fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    t.plan(&ToolContext::of(doc).with_sheet(on), &v).unwrap()
}

pub(crate) fn fingers_right() -> [(&'static str, FieldValue); 1] {
    [(fingers::RIGHT, FieldValue::Choice(fingers::TABS))]
}

/// Runs the tool on the shapes `sel` of `doc` with sheet `on` active; returns its notes.
pub(crate) fn work(
    doc: &mut Document,
    t: &dyn ShapeTool,
    set: &[(&str, FieldValue)],
    sel: Selection,
    on: ObjectId,
) -> Vec<String> {
    doc.set_selection(sel);
    let p = plan(doc, t, set, on);
    run::commit(doc, &p).unwrap();
    p.notes.iter().map(|n| n.text.clone()).collect()
}

/// What `l` is, seen from the corner `at`: its outline and how its fingers were cut.
type Seen = (Vec<i64>, bool, Option<f64>);
fn seen(l: &LoopData, at: [f64; 2]) -> Seen {
    let mut l = l.clone();
    shapes::translate(&mut l, -at[0], -at[1]);
    (l.pts.clone(), l.c != 0, l.fj.as_ref().map(|f| f.depth))
}

/// The drawn shapes on the second sheet or beyond it, seen from its corner.
fn on_second(d: &ProjectData) -> Vec<Seen> {
    let there = |l: &&LoopData| shapes::bbox(l).is_some_and(|b| b[0] >= AT[0] - 50.0);
    d.loops.iter().filter(there).map(|l| seen(l, AT)).collect()
}

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> LoopData {
    shapes::new_rect([x, y], [x + w, y + h], 0.0, None)
}

/// Two boards drawn for 3 mm, each with four slots from its edge, that slot into each other.
fn slotted() -> Vec<LoopData> {
    let one = |x: f64| {
        let mut p = vec![[x, 100.0], [x, 40.0], [x + 160.0, 40.0], [x + 160.0, 100.0]];
        for k in (0..4).rev() {
            let c = x + 27.5 + 35.0 * k as f64;
            p.extend([
                [c + 1.5, 100.0],
                [c + 1.5, 70.0],
                [c - 1.5, 70.0],
                [c - 1.5, 100.0],
            ]);
        }
        shapes::new_poly(&p, true, None).unwrap()
    };
    vec![one(30.0), one(210.0)]
}

/// A tool, and what is set in its form.
type Case = (&'static dyn ShapeTool, Vec<(&'static str, FieldValue)>);

#[test]
fn every_tool_gives_on_sheet_2_what_it_gives_on_that_board_alone() {
    // with room for the plates of a box: without it they go beside the sheets, where one board alone lets them run off
    let stock = board(1500.0, 1000.0, 6.0);
    let content: Vec<LoopData> = slotted()
        .into_iter()
        .chain([
            rect(20.0, 150.0, 90.0, 70.0),
            rect(60.0, 180.0, 120.0, 90.0),
        ])
        .collect();
    let tos = [align::STOCK, align::EACH_OTHER];
    let hows = [
        align::LEFT,
        align::CENTER_X,
        align::RIGHT,
        align::TOP,
        align::CENTER_Y,
        align::BOTTOM,
        align::CENTER,
        align::SPREAD_X,
        align::SPREAD_Y,
    ];
    let mut cases: Vec<Case> = vec![];
    for t in REGISTRY {
        match t.descriptor().id {
            // boxes, and by the outlines
            nest::ID => {
                for real in [false, true] {
                    cases.push((*t, vec![(nest::OUTLINES, FieldValue::Bool(real))]));
                }
            }
            align::ID => {
                for to in tos {
                    for how in hows {
                        let c = FieldValue::Choice;
                        cases.push((*t, vec![(align::TO, c(to)), (align::HOW, c(how))]));
                    }
                }
            }
            fingers::ID => cases.push((*t, fingers_right().to_vec())),
            _ => cases.push((*t, vec![])),
        }
    }
    let mut changed = 0;
    for (t, set) in cases {
        let mut alone = blank(stock.clone());
        alone.loops = content.clone();
        ids::normalize(&mut alone);
        let mut alone = doc(alone);
        let mut two = doc(beside_another(stock.clone(), &content));
        let all: Selection = alone.data().loops.iter().map(|l| l.id).collect();
        let there: Selection = two.data().loops[1..].iter().map(|l| l.id).collect();
        let on = second(two.data());
        let first = two.data().loops[0].clone();
        let a = work(&mut alone, t, &set, all, ObjectId::NONE);
        let b = work(&mut two, t, &set, there, on);
        let name = t.descriptor().id;
        assert_eq!(a, b, "{name:?} {set:?}: the notes");
        let want: Vec<Seen> = (alone.data().loops.iter())
            .map(|l| seen(l, [0.0; 2]))
            .collect();
        assert_eq!(on_second(two.data()), want, "{name:?} {set:?}");
        assert_eq!(
            two.data().loops[0],
            first,
            "{name:?}: sheet 1 is left alone"
        );
        changed += usize::from(
            want.len() != content.len()
                || want
                    != content
                        .iter()
                        .map(|l| seen(l, [0.0; 2]))
                        .collect::<Vec<_>>(),
        );
    }
    assert!(changed >= 12, "most tools changed something: {changed}");
}

#[test]
fn surfacing_takes_the_active_sheet_and_can_give_it_the_whole_work_area() {
    let spec = |d: &ProjectData, sheet| SurfaceSpec {
        sheet,
        ..surface::defaults(surface::suggest_tool(&d.tools).unwrap(), false)
    };
    let mut two = doc(beside_another(board(500.0, 400.0, 6.0), &[]));
    let on = second(two.data());
    let s = spec(two.data(), on);
    let r = two
        .data()
        .tools
        .iter()
        .find(|t| t.id == s.tool)
        .unwrap()
        .dia
        / 2.0;
    let cut = |d: &ProjectData| shapes::bbox(d.loops.last().unwrap()).unwrap();
    gen::add_surfacing(&mut two, &s, false)
        .unwrap()
        .value
        .unwrap();
    let [x, y] = AT;
    assert_eq!(
        cut(two.data()),
        [x - r, y - r, x + 500.0 + r, y + 400.0 + r]
    );
    two.undo(Scope::All).unwrap();
    let area = two.data().machine.clone().unwrap();
    gen::add_surfacing(&mut two, &s, true)
        .unwrap()
        .value
        .unwrap();
    let d = two.data();
    assert_eq!(
        (d.stock.w, d.stock.h),
        (800.0, 600.0),
        "sheet 1 keeps its size"
    );
    let sheet = &d.sheets[0];
    assert_eq!(
        (sheet.stock.w, sheet.stock.h, sheet.stock.t),
        (area.x, area.y, 6.0)
    );
    assert_eq!(
        cut(d),
        [
            sheet.x - r,
            sheet.y - r,
            sheet.x + area.x + r,
            sheet.y + area.y + r
        ]
    );
    let gone = spec(d, ObjectId::from_wire(9999));
    assert!(gen::add_surfacing(&mut two, &gone, false)
        .unwrap()
        .value
        .is_err());
}

/// A sheet of 18 mm and one of 6 mm, each with a finger-jointed board and a fitted set, and a box on the second.
pub(crate) fn made() -> Document {
    let mut d = beside_another(board(1400.0, 600.0, 6.0), &[rect(20.0, 20.0, 90.0, 70.0)]);
    for (x, y) in [(150.0, 200.0), (AT[0] + 150.0, AT[1] + 20.0)] {
        for mut l in slotted() {
            shapes::translate(&mut l, x - 30.0, y - 40.0);
            d.loops.push(l);
        }
    }
    ids::normalize(&mut d);
    let id = |d: &ProjectData, k: usize| d.loops[k].id;
    let (a, b) = (id(&d, 0), id(&d, 1));
    let slots: Vec<Selection> = [2, 4].map(|k| [id(&d, k), id(&d, k + 1)].into()).to_vec();
    let mut doc = doc(d);
    let on = second(doc.data());
    let f = fingers_right();
    work(
        &mut doc,
        &fingers::FINGERS,
        &f,
        [a, b].into(),
        ObjectId::NONE,
    );
    for s in slots {
        work(&mut doc, &fit_joints::FIT_JOINTS, &[], s, ObjectId::NONE);
    }
    let small = [
        (boxes::WIDTH, FieldValue::Length(90.0)),
        (boxes::DEPTH, FieldValue::Length(80.0)),
        (boxes::HEIGHT, FieldValue::Length(90.0)),
    ];
    let none = Selection::new();
    work(&mut doc, &boxes::BOX, &small, none, on);
    doc
}

/// How thick what the generators made is made for: the finger cuts in the order of the drawing, the fitted sets, the box.
pub(crate) fn made_for(d: &ProjectData) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut cuts: Vec<(f64, f64)> = (d.loops.iter())
        .filter_map(|l| Some((shapes::bbox(l)?[0], l.fj.as_ref()?.depth)))
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let of = |f: fn(&Generated) -> Option<f64>| {
        (d.groups.iter())
            .filter_map(|g| f(g.generated.as_ref()?))
            .collect()
    };
    (
        cuts.into_iter().map(|c| c.1).collect(),
        of(|g| match g {
            Generated::FitJoints(r) => Some(r.t),
            _ => None,
        }),
        of(|g| match g {
            Generated::Box(r) => Some(r.t),
            _ => None,
        }),
    )
}

fn thick(d: &ProjectData, k: usize, t: f64) -> Stock {
    Stock {
        t,
        ..sheets::all(d)[k].stock.clone()
    }
}

#[test]
fn a_new_thickness_makes_again_only_what_lies_on_that_sheet_in_one_step() {
    let start = made();
    assert_eq!(
        made_for(start.data()),
        (vec![18.0, 6.0], vec![18.0, 6.0], vec![6.0])
    );
    // sheet 2, then sheet 1, by the command and by the stock card's
    let on = second(start.data());
    for (k, t, want) in [
        (1, 9.0, (vec![18.0, 9.0], vec![18.0, 9.0], vec![9.0])),
        (0, 15.0, (vec![15.0, 6.0], vec![15.0, 6.0], vec![6.0])),
    ] {
        let mut doc = doc(start.data().clone());
        let before = doc.data().clone();
        let id = if k == 0 { ObjectId::NONE } else { on };
        let stock = thick(&before, k, t);
        let o = cmd::set_stock(&mut doc, id, stock.clone()).unwrap();
        assert_eq!(o.value.note, None);
        assert_eq!(made_for(doc.data()), want, "sheet {}", k + 1);
        assert_eq!(doc.take_follow_note(), None, "it is not made twice");
        let there = |d: &ProjectData, first: bool| -> Vec<LoopData> {
            (d.loops.iter())
                .filter(|l| (shapes::bbox(l).unwrap()[0] < 850.0) == first)
                .cloned()
                .collect()
        };
        assert_eq!(
            there(doc.data(), k != 0),
            there(&before, k != 0),
            "the other sheet"
        );
        assert_ne!(there(doc.data(), k == 0), there(&before, k == 0));
        assert_eq!(doc.history().undo_len(), 1);
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data(), &before);
        if k == 0 {
            let note = project::set_stock(&mut doc, stock, false).unwrap().value;
            assert_eq!((note, made_for(doc.data())), (None, want));
        }
    }
    // too thick for the fingers: they stay, the sheet does not, and it is said
    let mut doc = doc(start.data().clone());
    let stock = thick(start.data(), 1, 40.0);
    let note = cmd::set_stock(&mut doc, on, stock).unwrap().value.note;
    assert!(note.unwrap().contains("do not fit"));
    assert_eq!(made_for(doc.data()).0, [18.0, 6.0]);
    assert_eq!(doc.data().sheets[0].stock.t, 40.0);
}

/// The shapes of `d` with fingers whose left edge is right of `x`, or left of it.
pub(crate) fn fingered(d: &ProjectData, right: bool, x: f64) -> Selection {
    (d.loops.iter())
        .filter(|l| l.fj.is_some() && (shapes::bbox(l).unwrap()[0] > x) == right)
        .map(|l| l.id)
        .collect()
}

#[test]
fn a_set_moved_to_a_sheet_of_another_thickness_is_made_for_it() {
    let start = made();
    let mv = fingered(start.data(), false, 850.0);
    let on = second(start.data());
    // by command, as a step
    let mut doc = doc(start.data().clone());
    cmd::move_to_sheet(&mut doc, &mv, on).unwrap();
    assert_eq!(
        made_for(doc.data()).0,
        [6.0, 6.0],
        "the first is on sheet 2 now"
    );
    assert_eq!(doc.history().undo_len(), 1);
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data(), start.data());
    // by a drag past the gap between the sheets and back again: one step, and it ends as it lies
    for (steps, want) in [
        (vec![400.0, 400.0, 180.0], 6.0),
        (vec![700.0, 250.0, -950.0], 18.0),
    ] {
        for dx in steps {
            commands::drag_selection(&mut doc, &mv, dx, 0.0).unwrap();
        }
        doc.end_continuous();
        let d = doc.data();
        let depth = d.loops.iter().find(|l| mv.contains(&l.id)).unwrap();
        assert_eq!(depth.fj.as_ref().unwrap().depth, want);
        assert!(doc.history().undo_len() <= 1);
        assert_eq!(doc.take_follow_note(), None);
        doc.undo(Scope::All);
        assert_eq!(doc.data().loops, start.data().loops);
    }
    // the box and the fitted set as well
    let group = |d: &ProjectData, is: fn(&Generated) -> bool, last: bool| -> Selection {
        let mut keys = (d.groups.iter()).filter(|g| g.generated.as_ref().is_some_and(is));
        let g = if last { keys.next_back() } else { keys.next() }.unwrap();
        (d.loops.iter())
            .filter(|l| l.grp == Some(g.id))
            .map(|l| l.id)
            .collect()
    };
    let b = group(doc.data(), |g| matches!(g, Generated::Box(_)), true);
    cmd::move_to_sheet(&mut doc, &b, ObjectId::NONE).unwrap();
    let f = group(doc.data(), |g| matches!(g, Generated::FitJoints(_)), false);
    cmd::move_to_sheet(&mut doc, &f, on).unwrap();
    assert_eq!(
        made_for(doc.data()),
        (vec![18.0, 6.0], vec![6.0, 6.0], vec![18.0])
    );
}

#[test]
fn a_set_over_two_thicknesses_stays_as_it_was_and_says_so() {
    let mut doc = made();
    let before = made_for(doc.data());
    let plates: Vec<ObjectId> = (doc.data().loops.iter())
        .filter(|l| {
            let g = doc.data().groups.iter().find(|g| Some(g.id) == l.grp);
            g.is_some_and(|g| matches!(g.generated, Some(Generated::Box(_))))
        })
        .map(|l| l.id)
        .collect();
    let outline = doc
        .data()
        .loops
        .iter()
        .find(|l| l.id == plates[0])
        .unwrap()
        .pts
        .clone();
    // one plate to the thicker sheet
    cmd::move_to_sheet(&mut doc, &[plates[0]].into(), ObjectId::NONE).unwrap();
    let note = doc.take_follow_note().unwrap();
    assert!(
        note.contains("different thickness") && note.contains("18, 6"),
        "{note}"
    );
    assert_eq!(made_for(doc.data()), before);
    let moved = doc.data().loops.iter().find(|l| l.id == plates[0]).unwrap();
    assert_eq!(moved.pts.len(), outline.len());
    // a new thickness leaves it too, with the same note
    let (on, stock) = (second(doc.data()), thick(doc.data(), 1, 7.0));
    let note = cmd::set_stock(&mut doc, on, stock)
        .unwrap()
        .value
        .note
        .unwrap();
    assert!(note.contains("different thickness"), "{note}");
    assert_eq!(made_for(doc.data()).2, [6.0]);
    // the last plate over: all of it lies on one thickness again, and it is made for that
    let rest: Selection = plates[1..].iter().copied().collect();
    cmd::move_to_sheet(&mut doc, &rest, ObjectId::NONE).unwrap();
    assert_eq!(doc.take_follow_note(), None);
    assert_eq!(made_for(doc.data()).2, [18.0]);
}

#[test]
fn what_lies_beside_the_sheets_keeps_the_thickness_it_was_made_for() {
    let mut doc = made();
    let park = fingered(doc.data(), true, 850.0);
    commands::translate_selection(&mut doc, &park, 0.0, 900.0).unwrap();
    assert_eq!(
        (made_for(doc.data()).0, doc.take_follow_note()),
        (vec![18.0, 6.0], None)
    );
    let stock = thick(doc.data(), 1, 8.0);
    let on = second(doc.data());
    cmd::set_stock(&mut doc, on, stock).unwrap();
    assert_eq!(
        made_for(doc.data()).0,
        [18.0, 6.0],
        "nothing says what it should be"
    );
    commands::translate_selection(&mut doc, &park, 0.0, -900.0).unwrap();
    assert_eq!(made_for(doc.data()).0, [18.0, 8.0], "back on its sheet");
    // a parked box edited in its window keeps the thickness it was made for, not that of sheet 1
    let d = doc.data();
    let g = (d.groups.iter())
        .find(|g| matches!(g.generated, Some(Generated::Box(_))))
        .unwrap()
        .id;
    let all: Selection = (d.loops.iter())
        .filter(|l| l.grp == Some(g))
        .map(|l| l.id)
        .collect();
    commands::translate_selection(&mut doc, &all, 0.0, 900.0).unwrap();
    let (key, mut v) = regen::selected_box(doc.data(), &all).unwrap();
    v.set(
        boxes::HEIGHT,
        FieldValue::Length(95.0),
        &FieldContext::default(),
    )
    .unwrap();
    assert_eq!(regen::edit_box(&mut doc, key, &v).unwrap().value, None);
    assert_eq!(made_for(doc.data()).2, [8.0]);
    // and shapes on no sheet are fitted for the active one
    let mut d = beside_another(board(700.0, 500.0, 6.0), &slotted());
    for l in &mut d.loops[1..] {
        shapes::translate(l, 0.0, 900.0);
    }
    let both: Selection = d.loops[1..].iter().map(|l| l.id).collect();
    let mut doc = self::doc(d);
    let on = second(doc.data());
    work(&mut doc, &fit_joints::FIT_JOINTS, &[], both.clone(), on);
    assert_eq!(made_for(doc.data()).1, [6.0]);
    doc.undo(Scope::All).unwrap();
    let v = Values::defaults(fit_joints::DESCRIPTOR.fields);
    let shown = |on| {
        fit_joints::found_on(doc.data(), &both, Some(&v), on)
            .unwrap()
            .marks
    };
    assert_ne!(
        shown(on),
        shown(ObjectId::NONE),
        "the window shows what OK makes"
    );
}

#[test]
fn shapes_on_sheets_of_two_thicknesses_do_not_become_one_set() {
    let mut d = beside_another(board(700.0, 500.0, 6.0), &slotted());
    shapes::translate(&mut d.loops[1], -AT[0], 100.0);
    let mut doc = doc(d);
    let before = doc.data().clone();
    let both: Selection = before.loops[1..].iter().map(|l| l.id).collect();
    let on = second(doc.data());
    doc.set_selection(both.clone());
    let p = plan(&doc, &fit_joints::FIT_JOINTS, &[], on);
    assert_eq!(p.note_ids(), [fit_joints::MIXED]);
    assert!(p.notes[0].text.contains("18, 6"), "{}", p.notes[0].text);
    let r = fit_selection(&mut doc, &both, &FitParams::default())
        .unwrap()
        .value;
    assert!(r.unwrap_err().contains("18, 6"));
    assert_eq!(doc.data(), &before);
    // a rectangle is a set by itself: each gets fingers for its own sheet
    let mut d = beside_another(board(700.0, 500.0, 6.0), &[rect(20.0, 20.0, 90.0, 70.0)]);
    d.sheets[0].stock.name = "Thin".into();
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    let mut doc = self::doc(d);
    let said = work(
        &mut doc,
        &fingers::FINGERS,
        &fingers_right(),
        all,
        ObjectId::NONE,
    );
    assert!(said[0].contains("18, 6"), "{said:?}");
    assert_eq!(made_for(doc.data()).0, [18.0, 6.0]);
}

#[test]
fn a_part_is_made_for_the_sheets_its_copies_lie_on() {
    let d = beside_another(board(700.0, 500.0, 6.0), &[rect(20.0, 20.0, 90.0, 70.0)]);
    let id = d.loops[1].id;
    let mut doc = doc(d);
    let on = second(doc.data());
    work(
        &mut doc,
        &fingers::FINGERS,
        &fingers_right(),
        [id].into(),
        on,
    );
    let mut d = doc.data().clone();
    let set: Selection = fingered(&d, true, 850.0);
    parts::make_part(&mut d, &set, "Side").unwrap();
    ids::normalize(&mut d);
    let depth = |d: &ProjectData| {
        d.parts[0]
            .loops
            .iter()
            .find_map(|l| l.fj.as_ref())
            .unwrap()
            .depth
    };
    let mut doc = self::doc(d.clone());
    let one: Selection = [d.instances[0].id].into();
    cmd::move_to_sheet(&mut doc, &one, ObjectId::NONE).unwrap();
    assert_eq!(depth(doc.data()), 18.0, "the only copy moved");
    // with a second copy left behind nothing fits both
    let mut i = d.instances[0].clone();
    i.id = ObjectId::NONE;
    i.y += 200.0;
    d.instances.push(i);
    ids::normalize(&mut d);
    let mut doc = self::doc(d);
    cmd::move_to_sheet(&mut doc, &one, ObjectId::NONE).unwrap();
    assert_eq!(depth(doc.data()), 6.0);
    assert!(doc
        .take_follow_note()
        .unwrap()
        .contains("different thickness"));
}

#[test]
fn a_box_without_room_on_its_sheet_lies_beside_all_of_them() {
    // a third sheet just right of the second, where the plates would go
    let mut d = beside_another(board(300.0, 200.0, 6.0), &[rect(20.0, 20.0, 250.0, 70.0)]);
    let next = Sheet {
        id: ObjectId::NONE,
        x: AT[0] + 350.0,
        ..d.sheets[0].clone()
    };
    d.sheets.push(next);
    ids::normalize(&mut d);
    let n = d.loops.len();
    let mut doc = doc(d);
    let on = second(doc.data());
    doc.set_selection(Selection::new());
    let p = plan(&doc, &boxes::BOX, &[], on);
    assert!(p.note_ids().contains(&boxes::BESIDE), "{:?}", p.note_ids());
    run::commit(&mut doc, &p).unwrap();
    let d = doc.data();
    assert_eq!(made_for(d).2, [6.0], "for the active sheet");
    let places = sheets::Places::new(d);
    assert!(d.loops.len() > n);
    for l in &d.loops[n..] {
        assert_eq!(places.touched(shapes::bbox(l).unwrap()), 0);
    }
}

#[test]
fn the_form_knows_the_thickness_and_material_of_every_sheet_an_operation_cuts() {
    let mut d = beside_another(board(500.0, 400.0, 6.0), &[rect(20.0, 20.0, 60.0, 60.0)]);
    (d.stock.cut, d.sheets[0].stock.cut) = ("softwood".into(), "plywood".into());
    for (k, on) in [&[0usize, 1][..], &[1], &[]].into_iter().enumerate() {
        let id = OperationId::from_wire(k as i64 + 1).unwrap();
        let mut p = shapes::default_op_params(&d.tools[0].id);
        (p.kind, p.depth) = (OpKind::Pocket, 5.0);
        d.ops.push(Operation {
            id,
            name: String::new(),
            p,
        });
        for &i in on {
            d.loops[i].ops.push(id);
        }
    }
    d.oid = 3;
    let cuts = sheets::Cuts::new(&d);
    assert_eq!(
        [0, 1, 2].map(|k| cuts.thicknesses(&d, k)),
        [vec![18.0, 6.0], vec![6.0], vec![18.0]]
    );
    assert_eq!(cuts.materials(&d, 0), ["softwood", "plywood"]);
    assert_eq!(cuts.materials(&d, 1), ["plywood"]);
    // a new operation does not take over a depth that goes through the sheet the last one cuts
    d.ops.pop();
    d.ops[1].p.depth = 6.0;
    let p = shapes::new_op_params(&d, &Default::default(), OpKind::Outside);
    assert!(p.depth <= 3.0, "{}", p.depth);
}

/// Production code asks `sheets` which stock counts. What still reads `data.stock` itself, and why it may.
#[rustfmt::skip]
const READS_THE_FIRST_STOCK: [(&str, &[&str]); 8] = [
    ("`sheets` itself, and what changes the first sheet or checks and saves a project's own stock", &[
        "src/commands/panel.rs", "src/commands/sheets.rs", "src/document/edit/validate.rs", "src/persistence/compat/blanks.rs",
        "src/persistence/mod.rs", "src/sheets/boards.rs", "src/sheets/jobs.rs", "src/sheets/layout.rs", "src/sheets/mod.rs",
        "src/sheets/plugs.rs", "src/sheets/zero.rs",
    ]),
    ("one sheet's job (`sheets::jobs`): its data has that sheet as its only stock", &[
        "gui/src/view3d.rs", "gui/src/viewcube.rs", "src/checks.rs", "src/checks/bounds.rs", "src/checks/clamps.rs",
        "src/checks/corners.rs", "src/checks/loose.rs", "src/checks/narrow.rs", "src/checks/separation.rs", "src/checks/sequence.rs",
        "src/replay.rs", "src/setupsheet.rs", "src/sim.rs", "src/split.rs", "src/stale.rs", "src/summary.rs",
        "src/toolpath/input.rs", "src/toolpath/left_out.rs", "src/toolpath/pipeline.rs", "src/toolpath/sanity.rs",
    ]),
    ("a sample or a generated project with one sheet", &[
        "src/sample.rs", "src/sample/diamond_sign.rs", "src/sample/fluted_column.rs",
    ]),
    ("one sheet is all there is, the thickness a set was made for goes first, or a relief that lies beside the sheets", &[
        "src/generators.rs", "src/generators/testgen.rs", "gui/src/reliefgen.rs",
    ]),
    ("says what the project's own stock is, beside the list of sheets; the stand-in sheet of a plug's linked copy", &[
        "src/inspect.rs", "src/shapes/linked/scope.rs",
    ]),
    ("a group that a damaged file does not place stands in the middle of the first sheet and is not cut", &["src/nesting.rs"]),
    ("drawing, importing and the panels on the active sheet (MS5)", &[
        "gui/src/app/edit.rs", "gui/src/app/import.rs", "gui/src/array.rs", "gui/src/canvas/mod.rs", "gui/src/canvas/render.rs",
        "gui/src/canvas/snap.rs", "gui/src/editcurve.rs", "gui/src/exportui.rs", "gui/src/panels/project/imports.rs",
        "gui/src/panels/project/inspector.rs", "gui/src/panels/project/navigator.rs", "gui/src/panels/status.rs",
        "gui/src/panels/stock.rs", "gui/src/text.rs",
    ]),
    ("test support: projects made for a test, a measurement or a picture", &[
        "gui/src/audit.rs", "gui/src/fitjoints.rs", "gui/src/fuzz.rs", "gui/src/perf.rs", "gui/src/perf/groups.rs",
        "gui/src/scenes.rs",
    ]),
];

#[test]
fn nothing_new_reads_the_first_sheets_stock_as_if_it_were_the_only_one() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found: Vec<String> = vec![];
    let mut dirs = vec![root.join("src"), root.join("gui/src")];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if !name.ends_with("/tests") {
                    dirs.push(path);
                }
                continue;
            }
            if !name.ends_with(".rs") || name.ends_with("tests.rs") || name.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // the tests at the end of a file may read what they like
            let lines: Vec<&str> = text.lines().collect();
            let end = (0..lines.len()).find(|&i| {
                let inline = |l: &&&str| l.contains("mod ") && l.ends_with('{');
                lines[i] == "#[test]"
                    || (lines[i] == "#[cfg(test)]" && lines.get(i + 1).filter(inline).is_some())
            });
            let code = &lines[..end.unwrap_or(lines.len())];
            let reads = |l: &str| {
                let read = ["d.stock", "data.stock", "data().stock"];
                !l.trim_start().starts_with("//") && read.iter().any(|p| l.contains(p))
            };
            if code.iter().any(|l| reads(l)) {
                found.push(name);
            }
        }
    }
    found.sort();
    let mut allowed: Vec<String> = READS_THE_FIRST_STOCK
        .iter()
        .flat_map(|(_, files)| files.iter().map(|f| f.to_string()))
        .collect();
    allowed.sort();
    assert_eq!(found, allowed, "ask `sheets::or_first`, `sheets::under` or `sheets::Cuts` for the sheet that is meant, or say here why the first is");
}
