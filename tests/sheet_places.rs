//! Tabs and starts on a set that one step both moves and makes again for the thickness of another sheet. The move comes first: they lie where
//! they do when the set is moved over sheets of one thickness and its sheet then gets the other, and the same is said.
use crate::sheet_tools::{blank, board, doc, fingers_right, made_for, rect, slotted, work};
use patiocnc_core::commands::panel::{self, Intent};
use patiocnc_core::commands::{self, groups, modify, sheets as cmd};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{self, ObjectId};
use patiocnc_core::model::{LoopData, Place, ProjectData, Sheet, Stock, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::parts;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes::{self, places};
use patiocnc_core::tools::nest::on_sheets;
use patiocnc_core::tools::{align, boxes, fingers, fit_joints, nest};

mod combined;

type P = [f64; 2];

/// Sheets of 6 mm, 700 mm wide, one beside the first and one above it.
const EDGE: f64 = 700.0;
/// What the sets are made for after it.
const THICK: [f64; 4] = [10.0, 16.0, 18.0, 20.0];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Set {
    Box,
    Fingers,
    Fitted,
}
const SETS: [Set; 3] = [Set::Box, Set::Fingers, Set::Fitted];

/// The sizes of the boxes, by the `k` of [`held`].
const BOXES: [[f64; 3]; 4] = [
    [90.0, 80.0, 90.0],
    [120.0, 90.0, 80.0],
    [83.0, 110.0, 81.0],
    [131.0, 86.0, 95.0],
];
/// The name of the shapes that lie on the other sheets from the start: a set that is mirrored together with one goes there.
const PARTNER: &str = "partner";

/// The set, loose or in its group.
fn all(d: &ProjectData) -> Selection {
    let loose = d.loops.iter().filter(|l| l.name != PARTNER).map(|l| l.id);
    loose.chain(d.instances.iter().map(|i| i.id)).collect()
}

/// The set on the first sheet (the plates of a box in a column over its right edge, just so that they lie on it), cut by an operation
/// with manual tabs all round each shape, which begins at a chosen place. `k` says where these are.
fn held(set: Set, k: usize) -> ProjectData {
    let mut d = blank(board(EDGE, 600.0, 6.0));
    match set {
        Set::Box => {}
        Set::Fingers => d.loops.push(rect(420.0, 100.0, 90.0, 70.0)),
        Set::Fitted => d.loops.extend(slotted().into_iter().map(|mut l| {
            shapes::translate(&mut l, 250.0, 100.0);
            l
        })),
    }
    for (x, y) in [(EDGE, 0.0), (0.0, 600.0)] {
        d.sheets.push(Sheet {
            id: ObjectId::NONE,
            x,
            y,
            stock: board(900.0 - y / 3.0, 600.0 + y / 6.0, 6.0),
            clamps: None,
        });
    }
    ids::normalize(&mut d);
    let sel = all(&d);
    let mut doc = doc(d);
    let on = ObjectId::NONE;
    let [w, depth, h] = BOXES[k].map(FieldValue::Length);
    let small = [(boxes::WIDTH, w), (boxes::DEPTH, depth), (boxes::HEIGHT, h)];
    match set {
        Set::Box => work(&mut doc, &boxes::BOX, &small, sel, on),
        Set::Fingers => work(&mut doc, &fingers::FINGERS, &fingers_right(), sel, on),
        Set::Fitted => work(&mut doc, &fit_joints::FIT_JOINTS, &[], sel, on),
    };
    let sel = all(doc.data());
    commands::add_operation(&mut doc, &sel, OpKind::Outside).unwrap();
    let mut d = doc.data().clone();
    let (mut y, mut tabs) = (5.0, vec![]);
    for l in &mut d.loops {
        if set == Set::Box {
            let b = shapes::bbox(l).unwrap();
            shapes::translate(l, EDGE - 4.0 - (b[0] + b[2]) / 2.0, y - b[1]);
            y += b[3] - b[1] + 10.0;
        }
        let on = |share: f64| places::round(l, share).unwrap();
        let share = |i| (i as f64 + 0.07 + 0.13 * k as f64) / 12.0;
        tabs.extend((0..12).map(|i| TabPt {
            s: l.id,
            place: on(share(i)),
        }));
        let start = on(0.11 + 0.19 * k as f64);
        l.start = Some(start);
    }
    let p = &mut d.ops.last_mut().unwrap().p;
    (p.tabs, p.tab_pts) = (true, Some(tabs));
    for (x, y) in [(1300.0, 20.0), (600.0, 1150.0)] {
        d.loops.push(LoopData {
            name: PARTNER.into(),
            ..rect(x, y, 100.0, 40.0)
        });
    }
    ids::normalize(&mut d);
    d
}

/// Every outline, tab and start, in the groups too.
type Seen = Vec<(ObjectId, &'static str, Vec<P>)>;
fn seen(d: &ProjectData) -> Seen {
    let mut out = vec![];
    let mut shape = |l: &LoopData, tabs: Vec<Place>| {
        let at = |t: &Place| places::point_at(l, t).unwrap().0;
        out.push((l.id, "outline", shapes::points(l)));
        out.push((l.id, "tabs", tabs.iter().map(at).collect()));
        out.push((
            l.id,
            "start",
            l.start
                .iter()
                .filter_map(|_| places::start_point(l))
                .collect(),
        ));
    };
    for l in &d.loops {
        let on = d.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
        shape(l, on.filter(|t| t.s == l.id).map(|t| t.place).collect());
    }
    for p in &d.parts {
        for l in &p.loops {
            shape(
                l,
                p.tabs
                    .iter()
                    .filter(|t| t.s == l.id)
                    .map(|t| t.place)
                    .collect(),
            );
        }
    }
    out
}

fn same(a: &ProjectData, b: &ProjectData, what: &str) {
    let (a, b) = (seen(a), seen(b));
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(&b) {
        assert_eq!((x.0, x.1, x.2.len()), (y.0, y.1, y.2.len()), "{what}");
        for (p, q) in x.2.iter().zip(&y.2) {
            let off = (p[0] - q[0]).hypot(p[1] - q[1]);
            assert!(off < 0.002, "{what}: {} of {:?} {off:.3} mm off", x.1, x.0);
        }
    }
}

/// What the sets are made for.
fn thicknesses(d: &ProjectData) -> Vec<f64> {
    let (cuts, fitted, plates) = made_for(d);
    [cuts, fitted, plates].concat()
}

fn second(doc: &Document) -> ObjectId {
    doc.data().sheets[0].id
}

/// The sheets that the set is brought to get this thickness; what that says.
fn thicker(doc: &mut Document, t: f64) -> Option<String> {
    let others = doc.data().sheets.clone();
    for s in others {
        cmd::set_stock(doc, s.id, Stock { t, ..s.stock }).unwrap();
    }
    doc.take_follow_note()
}

type Move = fn(&mut Document, &Selection);

fn by(doc: &mut Document, sel: &Selection, dx: f64) {
    commands::translate_selection(doc, sel, dx, 0.0).unwrap();
}

fn nested(doc: &mut Document, sel: &Selection, groups: bool) {
    let set = [
        (on_sheets::SHEETS, FieldValue::Choice(on_sheets::THIS)),
        (on_sheets::KEEP_GROUPS, FieldValue::Bool(groups)),
        (nest::STEP, FieldValue::Choice(nest::STEP_90)),
    ];
    let on = second(doc);
    work(doc, &nest::NEST, &set, sel.clone(), on);
}

fn aligned(doc: &mut Document, sel: &Selection, how: &'static str) {
    let set = [
        (align::TO, FieldValue::Choice(align::STOCK)),
        (align::HOW, FieldValue::Choice(how)),
    ];
    let on = second(doc);
    work(doc, &align::ALIGN, &set, sel.clone(), on);
}

/// The set and the partner on the sheet beside it, or above it.
fn with_partner(d: &ProjectData, sel: &Selection, beside: bool) -> Selection {
    let partners = d.loops.iter().filter(|l| l.name == PARTNER);
    let one = partners.map(|l| l.id).nth(usize::from(!beside));
    sel.iter().copied().chain(one).collect()
}

/// Mirrors both, which then change places.
fn mirrored(doc: &mut Document, sel: &Selection, left_right: bool) {
    let both = with_partner(doc.data(), sel, left_right);
    modify::mirror(doc, &both, left_right).unwrap();
}

/// Types another X for the set in the selection bar, in two frames.
fn typed(doc: &mut Document, sel: &Selection) {
    for dx in [200.0, 230.0] {
        let b = shapes::bbox_many(doc.data().loops.iter().filter(|l| sel.contains(&l.id))).unwrap();
        let edit = modify::BarEdit {
            fit: Some((b, [b[0] + dx, b[1], b[2] + dx, b[3]])),
            ..Default::default()
        };
        modify::selection_bar_frame(doc, sel, edit).unwrap();
    }
    doc.end_continuous();
}

/// Of loose shapes: a group goes by its own fields.
const TYPED: &str = "X in the selection bar";

/// The steps that bring the set of [`held`] onto the second sheet; the short ones only the box, which lies at the edge.
const MOVES: &[(&str, bool, Move)] = &[
    ("10 mm", true, |d, s| by(d, s, 10.0)),
    ("30 mm", true, |d, s| by(d, s, 30.0)),
    ("40 mm", true, |d, s| by(d, s, 40.0)),
    ("60 mm", true, |d, s| by(d, s, 60.0)),
    ("430 mm", false, |d, s| by(d, s, 430.0)),
    ("Move to sheet", false, |d, s| {
        let on = second(d);
        cmd::move_to_sheet(d, s, on).unwrap();
    }),
    ("Align left", false, |d, s| aligned(d, s, align::LEFT)),
    ("Align center", false, |d, s| aligned(d, s, align::CENTER)),
    ("Nest", false, |d, s| nested(d, s, false)),
    ("Nest whole groups", false, |d, s| nested(d, s, true)),
    ("Rotate", false, |d, s| {
        modify::rotate(d, s, [EDGE, 250.0], 180.0).unwrap();
    }),
    ("Rotate a quarter", false, |d, s| {
        modify::rotate(d, s, [EDGE + 5.0, 5.0], -90.0).unwrap();
    }),
    ("Fit to stock", true, |d, s| {
        let both = with_partner(d.data(), s, true);
        groups::fit_to_stock(d, &both).unwrap();
    }),
    (TYPED, false, typed),
    ("Mirror left to right", false, |d, s| mirrored(d, s, true)),
    ("Mirror top to bottom", false, |d, s| mirrored(d, s, false)),
    ("a turn by the field", false, |d, s| {
        modify::rotate_frame(d, s, [EDGE, 250.0], 180.0).unwrap();
        d.end_continuous();
    }),
    ("a turn by the handle", false, |d, s| {
        let from = modify::TurnStart::of(d.data(), s);
        for deg in [70.0, 180.0] {
            modify::rotate_drag(d, s, &from, [EDGE, 250.0], deg).unwrap();
        }
        d.end_continuous();
    }),
    ("each on its own", false, |d, s| {
        commands::translate_each(d, None, &[(s.clone(), 430.0, 0.0)]).unwrap();
    }),
    ("a drag", false, |d, s| {
        for dx in [200.0, 230.0] {
            commands::drag_selection(d, s, dx, 0.0).unwrap();
        }
        d.end_continuous();
    }),
];

fn cases() -> impl Iterator<Item = (Set, usize, f64)> {
    let sizes = || (0..4).flat_map(|k| THICK.map(|t| (k, t)));
    SETS.into_iter()
        .flat_map(move |set| sizes().map(move |(k, t)| (set, k, t)))
}

#[test]
fn a_set_that_a_step_moves_to_another_thickness_keeps_its_places() {
    for set in SETS {
        for (name, short, f) in MOVES {
            // Nest puts the two shapes of a fitted set where they do not fit each other
            if *short && set != Set::Box || name.starts_with("Nest") && set == Set::Fitted {
                continue;
            }
            for (k, t) in (0..4).flat_map(|k| THICK.map(|t| (k, t))) {
                brought(set, name, *f, k, t, false);
                if set != Set::Fingers && !*short && *name != TYPED {
                    brought(set, name, *f, k, t, true);
                }
            }
        }
    }
}

fn brought(set: Set, name: &str, f: Move, k: usize, t: f64, grouped: bool) {
    let what = format!("{set:?}, {name}, to {t} mm, {k}, in a group {grouped}");
    let mut start = doc(held(set, k));
    if grouped {
        let sel = all(start.data());
        groups::group(&mut start, &sel).unwrap();
        // as it is seen from behind
        let sel = all(start.data());
        modify::mirror(&mut start, &sel, k.is_multiple_of(2)).unwrap();
    }
    let sel = all(start.data());
    let of = || doc(start.data().clone());
    let (mut want, mut one) = (of(), of());
    f(&mut want, &sel);
    assert_eq!(want.take_follow_note(), None, "{what}");
    let said = thicker(&mut want, t);
    thicker(&mut one, t);
    let before = one.data().clone();
    f(&mut one, &sel);
    if !grouped {
        assert_eq!(thicknesses(one.data()), [t], "{what}");
    }
    assert_ne!(one.data().parts == before.parts, grouped, "{what}");
    same(want.data(), one.data(), &what);
    assert_eq!(one.take_follow_note(), said, "{what}");
    one.undo(Scope::All).unwrap();
    assert_eq!(one.data(), &before, "{what}");
}

/// The copy is new in the step that makes it for the other thickness.
#[test]
fn a_copy_of_a_group_on_another_thickness_keeps_its_places() {
    for (set, t) in [Set::Box, Set::Fitted]
        .into_iter()
        .flat_map(|s| THICK.map(|t| (s, t)))
    {
        let copied = |first: bool| {
            let mut doc = doc(held(set, 1));
            if first {
                thicker(&mut doc, t);
            }
            let sel = all(doc.data());
            groups::group(&mut doc, &sel).unwrap();
            let id = doc.data().instances.iter().map(|i| i.id).collect();
            groups::duplicate_independent(&mut doc, &id, [430.0, 0.0]).unwrap();
            let said = match first {
                true => doc.take_follow_note(),
                false => thicker(&mut doc, t),
            };
            (doc.data().clone(), said)
        };
        let ((want, said), (one, now)) = (copied(false), copied(true));
        assert_eq!(one.parts.len(), 2);
        same(&want, &one, &format!("{set:?} to {t} mm"));
        assert_eq!(now, said);
    }
}

/// A sheet left of the first that grows takes the whole drawing along, as the first stays in its place: with a new thickness in the same
/// command, or typed in the same gesture.
#[test]
fn a_sheet_that_moves_as_it_gets_another_thickness_keeps_the_places_on_it() {
    for (set, t) in SETS.into_iter().flat_map(|s| THICK.map(|t| (s, t))) {
        let mut d = held(set, 2);
        d.sheets[0].x = -910.0;
        for l in &mut d.loops {
            shapes::translate(l, -910.0, 0.0);
        }
        let id = d.sheets[0].id;
        let old = d.sheets[0].stock.clone();
        let (w, thick) = (1000.0, Stock { t, ..old.clone() });
        let (wide, both) = (Stock { w, ..old }, Stock { w, ..thick.clone() });
        let set_to = |typed: bool, stocks: &[&Stock]| {
            let mut doc = doc(d.clone());
            for s in stocks.iter().map(|s| (*s).clone()) {
                match typed {
                    true => drop(panel::apply(&mut doc, &Intent::Sheet(id, s)).unwrap()),
                    false => drop(cmd::set_stock(&mut doc, id, s).unwrap()),
                }
            }
            doc.end_continuous();
            let said = doc.take_follow_note();
            (doc.data().clone(), said)
        };
        let (want, said) = set_to(false, &[&thick, &both]);
        assert!(want.sheets[0].x < -910.0, "it moved");
        for (typed, stocks) in [
            (false, vec![&both]),
            (true, vec![&thick, &both]),
            (true, vec![&wide, &both]),
        ] {
            let what = format!("{set:?} to {t} mm, typed {typed}, in {}", stocks.len());
            let (one, now) = set_to(typed, &stocks);
            same(&want, &one, &what);
            assert_eq!(now, said, "{what}");
        }
    }
}

/// The sheet that is left when the others go is the one that everything is cut from.
#[test]
fn a_set_that_comes_to_the_last_sheet_keeps_its_places() {
    for (set, k, t) in cases() {
        let what = format!("{set:?}, {k}, to {t} mm");
        let mut start = doc(held(set, k));
        let above = start.data().sheets[1].id;
        cmd::remove(&mut start, above).unwrap();
        let of = || doc(start.data().clone());
        let (mut want, mut one) = (of(), of());
        cmd::remove(&mut want, ObjectId::NONE).unwrap();
        assert_eq!(want.take_follow_note(), None, "{what}");
        let stock = want.data().stock.clone();
        cmd::set_stock(&mut want, ObjectId::NONE, Stock { t, ..stock }).unwrap();
        thicker(&mut one, t);
        let before = one.data().clone();
        cmd::remove(&mut one, ObjectId::NONE).unwrap();
        assert_eq!(thicknesses(one.data()), [t], "{what}");
        same(want.data(), one.data(), &what);
        assert_eq!(one.take_follow_note(), want.take_follow_note(), "{what}");
        one.undo(Scope::All).unwrap();
        assert_eq!(one.data(), &before, "{what}");
    }
}

/// In an opened group, which has a shape on the other sheet too, and when it is written back.
#[test]
fn a_set_that_is_mirrored_or_moved_in_an_opened_group_keeps_its_places() {
    let moves: [Move; 3] = [
        |d, s| mirrored(d, s, true),
        |d, s| by(d, s, 430.0),
        |d, s| {
            modify::rotate(d, s, [EDGE, 250.0], 180.0).unwrap();
        },
    ];
    for (set, k, t) in cases() {
        for (m, f) in moves.iter().enumerate() {
            let what = format!("{set:?}, {k}, to {t} mm, {m}");
            let mut start = doc(held(set, k));
            let sel = with_partner(start.data(), &all(start.data()), true);
            groups::group(&mut start, &sel).unwrap();
            let id = start.data().instances[0].id;
            let run = |first: bool| {
                let mut doc = doc(start.data().clone());
                if first {
                    thicker(&mut doc, t);
                }
                let before = doc.data().clone();
                let mut session = doc.session(parts::edit_session(doc.data(), id).unwrap());
                let sel = all(session.data());
                f(&mut session, &sel);
                let mut said = session.take_follow_note();
                if !first {
                    assert_eq!(said, None, "{what}");
                    said = thicker(&mut session, t);
                }
                let sub = session.data().clone();
                commands::parts::commit_session(&mut doc, id, "", &sub).unwrap();
                let after = doc.data().clone();
                doc.undo(Scope::All).unwrap();
                assert_eq!(doc.data(), &before, "{what}");
                (sub, after, said)
            };
            let (want, one) = (run(false), run(true));
            assert_eq!(thicknesses(&one.0), [t], "{what}");
            same(&want.0, &one.0, &what);
            same(&want.1, &one.1, &what);
            assert_eq!(one.2, want.2, "{what}");
        }
    }
}
