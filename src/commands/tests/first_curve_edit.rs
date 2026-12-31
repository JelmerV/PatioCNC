//! The first edit of a rounded rectangle, circle or ellipse of an older project makes a curve of it in the same step. The curve has
//! other points and begins at another place, so the chosen start is another part of the way round: the places of the start and of the
//! manual tabs must stay all the same, as when the shape was converted before the edit (contract 6 of `docs/plans/all-curves.md`).
use super::curve_nodes::{one_step, put_tabs, shape, tab_places};
use super::*;
use crate::commands::curves::{self, CurveCommandError};
use crate::commands::{drawing, groups};
use crate::curve::primitive::PrimitiveValue as Value;
use crate::curve::{Contour, NodeType, SegType};
use crate::opkind::OpKind;
use crate::tools::{to_curve, ShapeTool, ToolContext};
use crate::Units;
use std::collections::BTreeSet;

type Pt = [f64; 2];

/// An older shape, its chosen start and its manual tab, both on its left.
struct Older {
    l: LoopData,
    start: Pt,
    tab: Pt,
    /// An edit of its rightmost node leaves its left alone. A circle is two arcs, which both end there.
    apart: bool,
}

fn older() -> [Older; 3] {
    let round = |l: LoopData, c: Pt, r: Pt| {
        let at = |deg: f64| {
            let (s, c1) = deg.to_radians().sin_cos();
            [c[0] + r[0] * c1, c[1] + r[1] * s]
        };
        Older {
            l,
            start: at(205.0),
            tab: at(155.0),
            apart: r[0] != r[1],
        }
    };
    [
        Older {
            l: shapes::new_rect([20.0, 30.0], [120.0, 90.0], 9.0, None),
            start: [20.0, 61.64],
            tab: [20.0, 48.0],
            apart: true,
        },
        round(
            shapes::new_circle([70.0, 60.0], 40.0, None),
            [70.0, 60.0],
            [40.0; 2],
        ),
        round(
            shapes::new_ellipse([20.0, 30.0], [120.0, 90.0], None),
            [70.0, 60.0],
            [50.0, 30.0],
        ),
    ]
}

fn apart(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The older shape in a document with nothing else to cut, with its tab in operation 1.
fn put(o: &Older) -> (Document, ObjectId) {
    let mut d = doc();
    let mut l = o.l.clone();
    l.ops = vec![op1()];
    l.start = shapes::fraction_at(&l, o.start).map(|f| f.0);
    let id = modify::add_shape(&mut d, l).expect("adds").value;
    put_tabs(&mut d, 0, id, &[o.tab]);
    d.set_selection([id].into());
    (d, id)
}

/// The places of the chosen start and of the tab, while there is one.
fn places(d: &Document, id: ObjectId) -> [Option<Pt>; 2] {
    let l = shape(d, id);
    let start = l.start.and_then(|f| shapes::point_at_fraction(l, f));
    [start, tab_places(d, 0, id).first().copied()]
}

/// The start and the tab are where `want` has them. An older outline is up to 0.02 mm from its curve.
#[track_caller]
fn same(got: [Option<Pt>; 2], want: [Option<Pt>; 2], said: &str) {
    for (what, got, want) in [("start", got[0], want[0]), ("tab", got[1], want[1])] {
        match (got, want) {
            (Some(a), Some(b)) => assert!(apart(a, b) < 0.03, "{said}: {what} {a:?}, not {b:?}"),
            (a, b) => assert_eq!(a, b, "{said}: {what}"),
        }
    }
}

fn curve(d: &Document, id: ObjectId) -> Contour {
    let l = curves::shape_to_edit(d, id).expect("can be a curve");
    l.native().expect("a curve").contour().clone()
}

/// The rightmost node, the lower one of two.
fn right(c: &Contour) -> BTreeSet<usize> {
    let far = |k: &usize| c.node(*k).map_or(f64::MIN, |p| p[0] - p[1] * 1e-3);
    let k = (0..c.segs.len()).max_by(|a, b| far(a).total_cmp(&far(b)));
    k.into_iter().collect()
}

fn convert(d: &mut Document, id: ObjectId) {
    let r = curves::convert_to_curves(d, &[id].into(), None).expect("converts");
    assert_eq!(r.value.shapes, 1);
}

/// [`put`], converted in a step before the edit: what an edit does to that is what it must do to the older shape.
fn converted(o: &Older) -> (Document, ObjectId) {
    let (mut d, id) = put(o);
    let was = places(&d, id);
    one_step(&mut d, |d| convert(d, id));
    same(places(&d, id), was, "convert");
    (d, id)
}

fn typed(d: &mut Document, id: ObjectId, v: Value) {
    let n = curves::set_primitive_value(d, &[id].into(), v, false).expect("sets");
    assert_eq!(n.value, 1);
}

type Edit = fn(&mut Document, ObjectId) -> Result<(), CurveCommandError>;

/// Edits at the rightmost node.
const EDITS: &[(&str, Edit)] = &[
    ("node move", |d, id| {
        let c = curve(d, id);
        let c = c.with_nodes_moved(&right(&c), [40.0, 0.0])?;
        curves::set_contour(d, id, c, false).map(|_| ())
    }),
    ("bend", |d, id| {
        let c = curve(d, id);
        let n = *right(&c).first().expect("a node");
        curves::set_contour(d, id, c.with_seg_bent(n, 0.5, [9.0, 4.0])?, true).map(|_| ())?;
        d.end_continuous();
        Ok(())
    }),
    ("handles pulled out", |d, id| {
        let c = curve(d, id);
        let bare = (0..c.node_count()).find(|&n| c.is_bare(n));
        let Some(n) = bare else {
            return Err(crate::curve::CurveError::NoHandle.into());
        };
        let p = c.node(n).expect("a node");
        let c = c.with_handles_pulled(n, crate::curve::Handle::Start, [p[0] + 9.0, p[1] + 4.0])?;
        curves::set_contour(d, id, c, false).map(|_| ())
    }),
    ("delete", |d, id| {
        let n = right(&curve(d, id));
        curves::delete_nodes(d, id, &n, false).map(|_| ())
    }),
    ("delete and refit", |d, id| {
        let n = right(&curve(d, id));
        curves::delete_nodes(d, id, &n, true).map(|_| ())
    }),
    ("to lines", |d, id| {
        let n = right(&curve(d, id));
        curves::set_seg_kinds(d, id, &n, SegType::Line).map(|_| ())
    }),
    ("to curves", |d, id| {
        let n = right(&curve(d, id));
        curves::set_seg_kinds(d, id, &n, SegType::Cubic).map(|_| ())
    }),
    ("node type", |d, id| {
        let n = right(&curve(d, id));
        curves::set_node_types(d, id, &n, NodeType::Smooth)?;
        curves::set_node_types(d, id, &n, NodeType::Corner).map(|_| ())
    }),
    ("open", |d, id| {
        let c = curve(d, id).with_closed(false)?;
        curves::set_contour(d, id, c, false).map(|_| ())
    }),
    ("break", |d, id| {
        let n = right(&curve(d, id));
        curves::break_at_node(d, id, *n.first().expect("a node")).map(|_| ())
    }),
    ("delete segment", |d, id| {
        let n = right(&curve(d, id));
        curves::delete_segment(d, id, *n.first().expect("a node")).map(|_| ())
    }),
];

#[test]
fn the_first_edit_of_an_older_shape_does_to_start_and_tab_what_it_does_after_converting_it() {
    for (k, o) in older().iter().enumerate() {
        let mut done = vec![];
        for (name, edit) in EDITS {
            let said = format!("{name} of shape {k}");
            let ((mut d, id), (mut want, own)) = (put(o), converted(o));
            let was = places(&d, id);
            same(was, [Some(o.start), Some(o.tab)], &said);
            let loops = d.data().loops.clone();
            assert_eq!(edit(&mut d, id), edit(&mut want, own), "{said}");
            if d.data().loops == loops {
                continue;
            }
            done.push(*name);
            let l = shape(&d, id);
            assert!(l.is_native(), "{said}");
            assert_eq!(l.pts, shape(&want, own).pts, "{said}");
            same(places(&d, id), places(&want, own), &said);
            if o.apart {
                same(
                    places(&d, id),
                    [was[0].filter(|_| l.closed()), was[1]],
                    &said,
                );
            }
        }
        let least: &[&str] = match k {
            1 => &["node move", "to curves", "open", "break"],
            _ => &["node move", "delete", "delete and refit", "open", "break"],
        };
        assert!(
            least.iter().all(|n| done.contains(n)),
            "shape {k}: {done:?}"
        );
        assert!(
            done.iter().any(|n| n.starts_with("to ")),
            "shape {k}: {done:?}"
        );
    }
}

#[test]
fn a_value_typed_for_an_older_shape_does_what_it_does_after_converting_it() {
    let values: [&[Value]; 3] = [
        &[
            Value::Width(160.0),
            Value::Height(75.0),
            Value::Radius(25.0),
        ],
        &[Value::Width(120.0)],
        &[Value::Width(160.0), Value::Height(75.0)],
    ];
    for (o, values) in older().iter().zip(values) {
        for v in values {
            let said = format!("{v:?}");
            let (mut before, id) = converted(o);
            typed(&mut before, id, *v);
            let want = places(&before, id);
            assert!(want.iter().all(Option::is_some));
            let (mut d, id) = put(o);
            one_step(&mut d, |d| typed(d, id, *v));
            same(places(&d, id), want, &said);
            // several shapes at once, on the drawing and in a group, which has their tabs then
            for grouped in [false, true] {
                let (mut d, id) = put(o);
                let l = o.l.clone();
                let other = modify::add_shape(&mut d, l).expect("adds").value;
                let mut sel = Selection::from([id, other]);
                if grouped {
                    groups::group(&mut d, &sel).expect("groups");
                    sel = d.selection().clone();
                }
                let n = curves::set_primitive_value(&mut d, &sel, *v, false);
                assert_eq!(n.expect("sets").value, 2);
                if grouped {
                    groups::ungroup(&mut d, &sel).expect("ungroups");
                }
                let mut with = d.data().loops.iter().filter(|l| l.start.is_some());
                let id = with.next().expect("the shape").id;
                assert!(shape(&d, id).primitive().is_some());
                same(places(&d, id), want, &format!("{said}, grouped: {grouped}"));
            }
        }
    }
    // the width leaves the left side of the rectangle where it is
    let [o, ..] = older();
    let (mut d, id) = put(&o);
    typed(&mut d, id, Value::Width(160.0));
    same(places(&d, id), [Some(o.start), Some(o.tab)], "typed width");
}

#[test]
fn a_drag_of_an_older_shape_counts_every_frame_from_where_it_began() {
    for o in older() {
        let (mut d, id) = put(&o);
        let (was, before) = (places(&d, id), d.data().clone());
        let (mut other, own) = converted(&o);
        let c = curve(&d, id);
        let node = right(&c);
        for esc in [true, false] {
            for by in [3.0, 40.0, -15.0, 0.0, 25.0] {
                let c = c.with_nodes_moved(&node, [by, 0.0]).expect("moves");
                curves::set_contour(&mut d, id, c.clone(), true).expect("sets");
                curves::set_contour(&mut other, own, c, true).expect("sets");
                same(places(&d, id), places(&other, own), "a frame");
                if o.apart {
                    same(places(&d, id), was, "a frame");
                }
                if by == 0.0 {
                    assert_eq!(d.data().loops, before.loops, "there and back");
                    assert_eq!(d.data().ops, before.ops, "there and back");
                }
            }
            if esc {
                d.cancel_continuous();
                other.cancel_continuous();
                assert_eq!(d.data().loops, before.loops, "Esc");
                assert_eq!(d.data().ops, before.ops, "Esc");
            }
        }
        d.end_continuous();
        same(places(&d, id), places(&other, own), "the drag");
        // a value dragged in the inspector
        let (mut d, id) = put(&o);
        for w in [130.0, 90.0, 160.0] {
            let n = curves::set_primitive_value(&mut d, &[id].into(), Value::Width(w), true);
            assert_eq!(n.expect("sets").value, 1);
        }
        d.end_continuous();
        let (mut at_once, id) = converted(&o);
        typed(&mut at_once, id, Value::Width(160.0));
        same(places(&d, id), places(&at_once, id), "a dragged value");
    }
}

/// The edits that keep or make a polyline, and turning a curve round, leave the places too.
#[test]
fn the_other_edits_of_an_older_shape_move_no_start_and_no_tab() {
    for o in older() {
        let (mut d, id) = put(&o);
        let was = places(&d, id);
        convert(&mut d, id);
        curves::reverse_curves(&mut d, &[id].into()).expect("reverses");
        same(places(&d, id), was, "reverse");
        curves::convert_to_paths(&mut d, &[id].into()).expect("converts");
        same(places(&d, id), was, "path");
        curves::convert_to_polylines(&mut d, &[id].into()).expect("converts");
        same(places(&d, id), was, "polyline");
        // the tool
        let (mut d, id) = put(&o);
        let values = crate::settings::Values::defaults(to_curve::DESCRIPTOR.fields);
        let plan = to_curve::TO_CURVE.plan(&ToolContext::of(&d), &values);
        crate::commands::tools::commit(&mut d, &plan.expect("plans")).expect("converts");
        assert!(shape(&d, id).primitive().is_some());
        same(places(&d, id), was, "tool");
        // a point of the outline moved with the point editor, and a start that comes with the shape is not taken for a chosen one
        let (mut d, id) = put(&o);
        let far = (0..o.l.pts.len() / 2).max_by_key(|k| o.l.pts[2 * k]);
        let far = far.expect("points");
        let move_it = |l: &mut LoopData| {
            (l.pts.moving()[2 * far], l.start) = (l.pts.moving()[2 * far] + 400, Some(0.3))
        };
        drawing::edit_points(&mut d, id, false, move_it).expect("edits");
        same(places(&d, id), was, "point");
    }
}

/// The first place the program goes to above the stock.
fn first_rapid(d: &Document) -> Pt {
    let g = crate::generate(d.data(), Units::Metric)
        .expect("generates")
        .gcode();
    let word = |l: &str, w: char| {
        let mut words = l.split_whitespace();
        words.find_map(|t| t.strip_prefix(w)?.parse::<f64>().ok())
    };
    let mut rapids = g.lines().filter(|l| l.starts_with("G0"));
    let at = rapids.find_map(|l| word(l, 'X').zip(word(l, 'Y')));
    let (x, y) = at.expect("a first rapid move");
    [x, y]
}

#[test]
fn the_program_begins_where_it_began_after_the_first_edit() {
    for o in older().iter().filter(|o| o.apart) {
        let mut p = shapes::blank_project();
        p.data.loops.clear();
        (p.data.stock.w, p.data.stock.h) = (300.0, 200.0);
        let mut d = Document::new(p, String::new());
        let mut l = o.l.clone();
        l.start = shapes::fraction_at(&l, o.start).map(|f| f.0);
        let id = modify::add_shape(&mut d, l).expect("adds").value;
        crate::commands::add_operation(&mut d, &[id].into(), OpKind::Outside).expect("cuts");
        let was = first_rapid(&d);
        for (name, edit) in EDITS
            .iter()
            .filter(|e| ["node move", "delete"].contains(&e.0))
        {
            let mut d = Document::new(d.file().clone(), String::new());
            edit(&mut d, id).expect("edits");
            let now = first_rapid(&d);
            assert!(apart(was, now) < 0.05, "{name}: {now:?}, not {was:?}");
        }
    }
}
