//! Two edits in one gesture: Tab goes from one field to the next with the keyboard still in the window, so what is typed in both is one
//! undo step. Every pair of edits, in both orders, must do what the two do as steps of their own.
use super::curve_nodes::{op, put_tabs, shape};
use super::*;
use crate::commands::{curves, generate, groups, modify};
use crate::curve::primitive::PrimitiveValue as Value;
use crate::curve::Pt;
use crate::shapes::{Drawing, DrawnAs};
use std::collections::BTreeSet;

type Frame = fn(&mut Document, &Selection, f64);

fn value(d: &mut Document, sel: &Selection, v: Value) {
    curves::set_primitive_value(d, sel, v, true).expect("a frame");
}

fn loose(d: &Document, sel: &Selection) -> Vec<LoopData> {
    let all = d.data().loops.iter();
    all.filter(|l| sel.contains(&l.id)).cloned().collect()
}

fn bar(d: &mut Document, sel: &Selection, to: impl Fn([f64; 4]) -> [f64; 4]) {
    let old = crate::parts::selection_bbox(d.data(), sel).expect("a box");
    if sel
        .iter()
        .all(|id| d.data().loops.iter().any(|l| l.id == *id))
    {
        let fit = Some((old, to(old)));
        let e = modify::BarEdit {
            fit,
            ..Default::default()
        };
        modify::selection_bar_frame(d, sel, e).expect("a frame");
    } else {
        // as the fields do for a group
        let now = d.data().clone();
        let r = groups::resize_drag(d, &now, sel, old, to(old));
        assert!(r.is_ok());
    }
}

/// The edits: a frame that takes the value somewhere else first (`Some`), then the one it ends at.
const EDITS: [(&str, Option<f64>, f64, Frame); 15] = [
    ("own width", Some(5.0), 90.0, |d, s, v| {
        value(d, s, Value::Width(v))
    }),
    ("own height", Some(3.0), 50.0, |d, s, v| {
        value(d, s, Value::Height(v))
    }),
    ("radius", Some(0.0), 7.0, |d, s, v| {
        value(d, s, Value::Radius(v))
    }),
    ("corners", Some(3.0), 8.0, |d, s, v| {
        value(d, s, Value::Corners(v as u32))
    }),
    ("ratio", Some(0.1), 0.7, |d, s, v| {
        value(d, s, Value::Ratio(Some(v)))
    }),
    ("bar X", None, 30.0, |d, s, v| {
        bar(d, s, |b| [v, b[1], v + b[2] - b[0], b[3]])
    }),
    ("bar width", None, 77.0, |d, s, v| {
        bar(d, s, |b| [b[0], b[1], b[0] + v, b[3]])
    }),
    ("move", None, 12.0, |d, s, v| {
        drag_selection(d, s, v, -v).map(drop).expect("a frame")
    }),
    ("turn", None, 90.0, |d, s, v| {
        modify::rotate_frame(d, s, [50.0, 40.0], v)
            .map(drop)
            .expect("a frame")
    }),
    ("start", Some(0.1), 0.35, |d, s, v| {
        for l in loose(d, s) {
            generate::drag_start(d, l.id, shapes::places::round(&l, v), true).expect("a frame");
        }
    }),
    ("tab", Some(0.6), 0.85, |d, s, v| {
        for l in loose(d, s) {
            let to = shapes::places::point_round(&l, v).expect("a point");
            crate::commands::run_continuous(d, None, |d| {
                let at = shapes::tab_anchor(&d.loops, l.id, to).expect("anchors");
                let tabs = d.ops[1].p.tab_pts.iter_mut().flatten();
                tabs.filter(|t| t.s == l.id).for_each(|t| *t = at);
            })
            .expect("a frame");
        }
    }),
    ("name", None, 0.0, |d, s, _| {
        let name = Some((s.iter().copied().collect(), "Lid".into()));
        let e = modify::BarEdit {
            name,
            ..Default::default()
        };
        modify::selection_bar_frame(d, s, e).expect("a frame");
    }),
    // frames of a drag start from what the outline was at the press: one frame each here
    ("node", None, 4.0, |d, s, v| {
        for l in loose(d, s) {
            let c = l.native().expect("a curve").contour().clone();
            let c = c.with_nodes_moved(&BTreeSet::from([1]), [v, v]);
            curves::set_contour(d, l.id, c.expect("moves"), true).expect("a frame");
        }
    }),
    ("node handles and bend", None, 4.0, |d, s, v| {
        for l in loose(d, s) {
            let c = l.native().expect("a curve").contour().clone();
            let line = |s: &crate::curve::Seg| matches!(s, crate::curve::Seg::Line { .. });
            let i = c.segs.iter().position(line).expect("a side");
            let c = c.with_seg_bent(i, 0.4, [v, -0.5 * v]).expect("bends");
            let i = c
                .segs
                .iter()
                .position(|s| matches!(s, crate::curve::Seg::Cubic { .. }));
            let c = c.with_handle_polar(
                i.expect("a curve"),
                crate::curve::Handle::Start,
                Some(v),
                None,
            );
            curves::set_contour(d, l.id, c.expect("types"), true).expect("a frame");
        }
    }),
    ("node twice", None, 4.0, |d, s, v| {
        for l in loose(d, s) {
            let c = l.native().expect("a curve").contour().clone();
            for k in [-30.0, v] {
                let c = c.with_nodes_moved(&BTreeSet::from([0]), [k, k]);
                if let Ok(c) = c {
                    curves::set_contour(d, l.id, c, true).expect("a frame");
                }
            }
        }
    }),
];

fn polygon(ratio: Option<f64>) -> Drawing {
    Drawing::Polygon {
        centre: [60.0, 60.0],
        radius: 25.0,
        angle: std::f64::consts::FRAC_PI_2,
        corners: 6,
        ratio,
    }
}

fn rect(x: f64) -> Drawing {
    let (a, b) = ([x, 20.0], [x + 60.0, 60.0]);
    Drawing::Rect { a, b, radius: 4.0 }
}

/// `drawings`, cut by two operations, each with a tab and a chosen start, and turned.
fn ready(drawings: &[Drawing], deg: f64, grouped: bool) -> (Document, Selection) {
    let mut d = doc();
    let add = |x: &Drawing| curves::add_drawn(&mut d, x).expect("adds").value;
    let ids: Vec<ObjectId> = drawings.iter().map(add).collect();
    let sel: Selection = ids.iter().copied().collect();
    crate::commands::run(&mut d, None, |d| {
        let mut o = d.ops[0].clone();
        (o.id, o.p.tab_pts) = (op(2), None);
        d.ops.push(o);
        d.oid = 2;
        for l in d.loops.iter_mut().filter(|l| sel.contains(&l.id)) {
            shapes::rotate_about(l, 50.0, 40.0, deg);
            l.ops = vec![op1(), op(2)];
            l.start = shapes::places::round(l, 0.6);
        }
    })
    .expect("sets up");
    for id in &ids {
        for (k, f) in [(0, 0.2), (1, 0.45)] {
            let at = shapes::places::point_round(shape(&d, *id), f).expect("a point");
            put_tabs(&mut d, k, *id, &[at]);
        }
    }
    d.set_selection(sel.clone());
    if !grouped {
        return (d, sel);
    }
    let Ok(made) = groups::group(&mut d, &sel) else {
        panic!("groups");
    };
    assert!(made.changed.any());
    let sel = d.selection().clone();
    assert!(sel.iter().all(|id| !ids.contains(id)), "it is a group");
    (d, sel)
}

/// The project without its starts and tabs, and the points those are at: they go along the outline by its length, which the points in
/// between round.
fn without_places(d: &Document) -> (ProjectData, Vec<Pt>) {
    let (mut d, mut at) = (d.data().clone(), vec![]);
    let point = |l: &LoopData, p| shapes::places::point_at(l, &p).expect("a place").0;
    for l in &mut d.loops {
        at.extend(l.start.map(|s| point(l, s)));
        l.start = None;
    }
    for o in &mut d.ops {
        for t in o.p.tab_pts.take().into_iter().flatten() {
            let l = d.loops.iter().find(|l| l.id == t.s).expect("its shape");
            at.push(point(l, t.place));
        }
    }
    for p in &mut d.parts {
        for t in std::mem::take(&mut p.tabs) {
            let l = p.loops.iter().find(|l| l.id == t.s).expect("its shape");
            at.push(point(l, t.place));
        }
        for l in &mut p.loops {
            at.extend(l.start.map(|s| point(l, s)));
            l.start = None;
        }
    }
    (d, at)
}

#[test]
fn two_edits_in_one_gesture_do_what_they_do_one_after_the_other() {
    let sets: [(&str, Vec<Drawing>, f64); 5] = [
        ("rectangle", vec![rect(20.0)], 0.0),
        ("turned rectangle", vec![rect(20.0)], 30.0),
        ("two rectangles", vec![rect(20.0), rect(120.0)], 0.0),
        ("polygon", vec![polygon(None)], 0.0),
        ("star", vec![polygon(Some(0.5))], 20.0),
    ];
    for (name, drawings, deg) in &sets {
        for grouped in [false, true] {
            if grouped && drawings.len() < 2 {
                continue;
            }
            let (start, sel) = ready(drawings, *deg, grouped);
            let file = start.file().clone();
            let open = || {
                let mut d = Document::new(file.clone(), String::new());
                d.set_selection(sel.clone());
                d
            };
            for a in &EDITS {
                for b in &EDITS {
                    let same = |n: &str| a.0.starts_with(n) && b.0.starts_with(n);
                    if a.0 == b.0 || same("node") {
                        // one edit, which counts from its beginning
                        continue;
                    }
                    let said = format!("{name}, grouped {grouped}: {} then {}", a.0, b.0);
                    let mut steps = open();
                    for e in [a, b] {
                        e.3(&mut steps, &sel, e.2);
                        steps.end_continuous();
                    }
                    let mut one = open();
                    let was = one.data().clone();
                    for e in [a, b] {
                        if let Some(first) = e.1 {
                            e.3(&mut one, &sel, first);
                        }
                        e.3(&mut one, &sel, e.2);
                    }
                    one.end_continuous();
                    let ((x, a), (y, b)) = (without_places(&one), without_places(&steps));
                    assert_eq!(x.loops, y.loops, "{said}");
                    assert_eq!(x.parts, y.parts, "{said}");
                    assert_eq!(x.ops, y.ops, "{said}");
                    assert_eq!(a.len(), b.len(), "{said}");
                    let near = |(a, b): (&Pt, &Pt)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.002;
                    // where another number of corners puts them, also those of a star made of a polygon, is for the second part of AC2b
                    let count = said.contains("corners") || said.contains("ratio");
                    assert!(count || a.iter().zip(&b).all(near), "{said}: {a:?} {b:?}");
                    // one undo takes back both
                    assert!(one.history().undo_len() <= 1, "{said}");
                    if one.undo(Scope::All).is_some() {
                        assert_eq!(one.data().loops, was.loops, "{said}");
                        assert_eq!(one.data().parts, was.parts, "{said}");
                        assert_eq!(one.data().ops, was.ops, "{said}");
                    }
                }
            }
        }
    }
}

/// The four ways it went wrong: every value typed before in the same gesture was gone.
#[test]
fn every_value_typed_in_one_gesture_counts() {
    let (mut d, sel) = ready(&[rect(20.0)], 0.0, false);
    let id = *sel.first().expect("one");
    bar(&mut d, &sel, |b| [30.0, b[1], 30.0 + b[2] - b[0], b[3]]);
    value(&mut d, &sel, Value::Width(90.0));
    value(&mut d, &sel, Value::Height(50.0));
    value(&mut d, &sel, Value::Radius(7.0));
    d.end_continuous();
    let l = shape(&d, id);
    assert_eq!(shapes::corner_radius(l), Some(7.0));
    let b = shapes::bbox(l).expect("a box");
    assert_eq!([b[2] - b[0], b[3] - b[1]], [90.0, 50.0]);
    // its first corner stays where X put it
    assert_eq!([b[0], b[1]], [30.0, 20.0]);

    let (mut d, sel) = ready(&[polygon(Some(0.5))], 0.0, false);
    value(&mut d, &sel, Value::Corners(9));
    value(&mut d, &sel, Value::Ratio(Some(0.3)));
    // and back in the first field
    value(&mut d, &sel, Value::Corners(8));
    let is = shapes::drawn_as(shape(&d, *sel.first().expect("one")));
    let ratio = Some(0.3);
    assert_eq!(is, Some(DrawnAs::Polygon { corners: 8, ratio }));
}

/// While one value is dragged, a width that is too small for the radius takes nothing away for good, also after another field.
#[test]
fn a_width_dragged_down_and_up_again_gives_the_radius_back() {
    for grouped in [false, true] {
        let (mut d, sel) = ready(&[rect(20.0), rect(120.0)], 30.0, grouped);
        value(&mut d, &sel, Value::Radius(9.0));
        for w in [40.0, 6.0, 0.5, 80.0] {
            value(&mut d, &sel, Value::Width(w));
        }
        let part = d.data().parts.iter().filter(|_| grouped);
        let loops: Vec<&LoopData> = part.flat_map(|p| &p.loops).chain(&d.data().loops).collect();
        let drawn = loops.iter().filter_map(|l| l.primitive().map(|p| (l, p)));
        let found: Vec<[f64; 2]> = drawn
            .filter_map(|(l, p)| Some([shapes::corner_radius(l)?, p.extent()[0]]))
            .filter(|v| v[0] > 0.0)
            .collect();
        assert_eq!(found, [[9.0, 80.0]; 2], "grouped {grouped}");
    }
}

/// A value of some of the shapes begins again when it is typed for others too, and an outline changed in between stays.
#[test]
fn a_frame_takes_back_nothing_of_another_selection() {
    let (mut d, both) = ready(&[rect(20.0), rect(120.0)], 0.0, false);
    let [a, b] = [0, 1].map(|k| *both.iter().nth(k).expect("two"));
    let one = Selection::from([a]);
    value(&mut d, &one, Value::Radius(8.0));
    value(&mut d, &both, Value::Width(70.0));
    value(&mut d, &one, Value::Width(50.0));
    let size = |id| -> Pt { shape(&d, id).primitive().expect("drawn").extent() };
    assert_eq!([size(a), size(b)], [[50.0, 40.0], [70.0, 40.0]]);
    assert_eq!(shapes::corner_radius(shape(&d, a)), Some(8.0));
    assert_eq!(shapes::corner_radius(shape(&d, b)), Some(4.0));
}
