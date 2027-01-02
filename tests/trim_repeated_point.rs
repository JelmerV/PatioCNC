//! Closed polylines that say their first point again at the end or at the start, as a drawing of another program or an older project can
//! (curves everywhere AC3a): Trim, Delete segment and Break leave the tabs and the start where they are, as on the same outline without.
use crate::trimmed_curves::{click, document, far, in_one_step, seen, Home, DERIVED};
use patiocnc_core::commands::{self, curves, modify, parts::make_part, scripted};
use patiocnc_core::curve::Pt;
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place, Points, TabPt};
use patiocnc_core::parts;
use patiocnc_core::shapes::{new_poly, places};

/// A place on an outline: the edge, and the share of its length.
type At = (usize, f64);

#[derive(Clone, Copy, Debug)]
enum Edit {
    /// A click of Trim at this tab.
    Trim(usize),
    /// The segment that this tab is on.
    Delete(usize),
    /// At the node that is nearest to this tab.
    Break(usize),
}

/// Of a shape whether it is closed, its start and its tabs.
type Shape = (bool, Option<Pt>, Vec<Pt>);
/// What is there after an edit, and what was said.
type After = (Vec<Shape>, String);

/// The closed polyline through `pts`, those that say a point again too, which a drawing tool leaves out.
fn polyline(pts: &[Pt]) -> LoopData {
    let mut l = new_poly(pts, true, None).unwrap();
    let all = pts.iter().flatten().map(|v| (v * 1000.0) as i64);
    l.pts = Points::new(all.collect());
    l
}

/// Adds `l` with a tab at each of `tabs`, in turn of either operation, and its start at one of them.
fn add(doc: &mut Document, l: LoopData, tabs: &[At], start: usize) -> ObjectId {
    let id = commands::add_shapes(doc, None, vec![l]).unwrap().value[0];
    scripted::run(doc, None, |d| {
        let ops: Vec<_> = d.ops.iter().map(|o| o.id).collect();
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        l.ops = ops;
        let all: Vec<Place> = (tabs.iter())
            .map(|(k, at)| Place::new(l.numbers().at(*k), *at))
            .collect();
        l.start = Some(all[start]);
        for (k, place) in all.into_iter().enumerate() {
            let of = k % d.ops.len();
            let tabs = d.ops[of].p.tab_pts.get_or_insert_default();
            tabs.push(TabPt { s: id, place });
        }
    })
    .unwrap();
    doc.take_follow_note();
    id
}

/// Where tab `k` lies on the stock.
fn tab(doc: &Document, k: usize) -> Pt {
    let x = patiocnc_core::expand::cutting(doc.data());
    let of = x.ops.len();
    let t = x.ops[k % of].p.tab_pts.as_ref().unwrap()[k / of];
    let l = x.loops.iter().find(|l| l.id == t.s).unwrap();
    places::point_at(l, &t.place).unwrap().0
}

/// Does `f` on the drawing, or in the open group, and says what was said there.
fn inside(doc: &mut Document, home: Home, f: impl Fn(&mut Document)) -> String {
    if home == Home::Loose {
        f(doc);
        return doc.take_follow_note().unwrap_or_default();
    }
    let of = doc.data().instances[0].id;
    let mut file = patiocnc_core::shapes::blank_project();
    file.data = parts::edit_session(doc.data(), of).unwrap();
    let mut open = Document::new(file, String::new());
    f(&mut open);
    let said = open.take_follow_note().unwrap_or_default();
    commands::parts::commit_session(doc, of, "x", open.data()).unwrap();
    said + doc.take_follow_note().unwrap_or_default().as_str()
}

/// What `edit` leaves of the closed outline `l` with these tabs, which a line crosses at x = 50, loose or with that line in a
/// group that was turned and mirrored.
fn after(l: &LoopData, (tabs, start): (&[At], usize), edit: Edit, home: Home) -> After {
    let (mut doc, _) = document(&[]);
    let id = add(&mut doc, l.clone(), tabs, start);
    let wall = new_poly(&[[50.0, -20.0], [50.0, 130.0]], false, None).unwrap();
    let wall = commands::add_shapes(&mut doc, None, vec![wall]).unwrap();
    if home != Home::Loose {
        let both = [id, wall.value[0]].into_iter().collect();
        let made = make_part(&mut doc, &both).unwrap().value.unwrap();
        let made = [made].into_iter().collect();
        modify::mirror(&mut doc, &made, true).unwrap();
        modify::rotate(&mut doc, &made, [60.0, 50.0], 33.0).unwrap();
    }
    doc.take_follow_note();
    let (Edit::Trim(k) | Edit::Delete(k) | Edit::Break(k)) = edit;
    let at = tab(&doc, k);
    let said = if let Edit::Trim(_) = edit {
        in_one_step(&mut doc, |doc| click(doc, id, at).unwrap());
        doc.take_follow_note().unwrap_or_default()
    } else {
        inside(&mut doc, home, |doc| {
            // (the outline of a mirrored group runs the other way, from where it began or from the node beside it)
            let l = curves::shape_to_edit(doc, id).unwrap();
            let c = l.native().unwrap().contour();
            let off = |k: &usize| far(c.node(*k).unwrap(), at);
            let node = (0..c.node_count()).min_by(|a, b| off(a).total_cmp(&off(b)));
            let done = match edit {
                Edit::Break(_) => curves::break_at_node(doc, id, node.unwrap()),
                _ => curves::delete_segment(doc, id, c.nearest(at).unwrap().seg),
            };
            done.unwrap();
        })
    };
    let shape = |(l, tabs): (LoopData, Vec<(_, Pt)>)| {
        let tabs = tabs.into_iter().map(|t| t.1).collect();
        (l.closed(), places::start_point(&l), tabs)
    };
    let all = seen(doc.data()).into_iter().map(shape).collect();
    (all, said)
}

/// The same shapes with the same tabs and starts, and the same said.
fn alike(a: &After, b: &After) -> bool {
    let near = |a: &[Pt], b: &[Pt]| {
        a.len() == b.len() && a.iter().zip(b).all(|(p, q)| far(*p, *q) < DERIVED)
    };
    let shape = |(a, b): (&Shape, &Shape)| {
        a.0 == b.0 && near(a.1.as_slice(), b.1.as_slice()) && near(&a.2, &b.2)
    };
    a.1 == b.1 && a.0.len() == b.0.len() && a.0.iter().zip(&b.0).all(shape)
}

/// Each edit of the outline through `pts`, with its first point `before` more times before it and `behind` more times at its end, with two
/// tabs on every side and one at the point that is repeated, which is on each of those in turn.
fn as_without(pts: &[Pt], before: usize, behind: usize) {
    as_without_but(pts, before, behind, 0.0);
}

/// [`as_without`], where the points at the end are `off` (mm) beside the first.
fn as_without_but(pts: &[Pt], before: usize, behind: usize, off: f64) {
    let n = pts.len();
    let first = |count: usize| std::iter::repeat_n(pts[0], count);
    let last = [pts[0][0] + off, pts[0][1]];
    let more: Vec<Pt> = first(before)
        .chain(pts.iter().copied())
        .chain(std::iter::repeat_n(last, behind))
        .collect();
    let (plain, more) = (polyline(pts), polyline(&more));
    let sides: Vec<At> = (0..n).flat_map(|k| [(k, 0.3), (k, 0.7)]).collect();
    // (the edges without length, and the first point itself)
    let on_it = (0..before)
        .chain(before + n..before + n + behind)
        .map(|k| (k, 0.5))
        .chain([(before, 0.0)]);
    for (turn, spot) in on_it.enumerate() {
        let tabs: Vec<At> = sides.iter().copied().chain([(0, 0.0)]).collect();
        let there: Vec<At> = (sides.iter().map(|(k, at)| (k + before, *at)))
            .chain([spot])
            .collect();
        for home in [Home::Loose, Home::Turned] {
            let edits = (0..sides.len()).map(Edit::Trim);
            let nodes = (0..n).flat_map(|k| [Edit::Delete(2 * k), Edit::Break(2 * k)]);
            for (i, edit) in edits.chain(nodes).enumerate() {
                // (on the last side, at the point that is repeated, and one of the others)
                for start in [2 * n - 1, 2 * n, (i + turn) % (2 * n)] {
                    let a = after(&plain, (&tabs, start), edit, home);
                    let b = after(&more, (&there, start), edit, home);
                    assert!(
                        alike(&a, &b),
                        "{pts:?}, {before} before and {behind} behind, a tab on {spot:?}, {edit:?}, start {start}, {home:?}:\n{a:.3?}\n{b:.3?}"
                    );
                }
            }
        }
    }
}

const RECTANGLE: [Pt; 4] = [[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]];

#[test]
fn a_closing_point_that_repeats_the_first_changes_nothing() {
    as_without(&RECTANGLE, 0, 1);
}

#[test]
fn more_of_them_and_outlines_the_other_way_round_change_nothing() {
    let turned: Vec<Pt> = RECTANGLE.iter().rev().copied().collect();
    as_without(&turned, 0, 2);
    as_without(&[[0.0, 10.0], [170.0, 0.0], [90.0, 95.0]], 0, 3);
}

#[test]
fn points_repeated_at_the_start_change_nothing() {
    as_without(&RECTANGLE, 1, 0);
    as_without(&[[90.0, 95.0], [170.0, 0.0], [0.0, 10.0]], 2, 1);
}

/// One step of the grid beside the first point it is a point of its own, and the side after it is as short as that.
#[test]
fn a_closing_point_beside_the_first_keeps_all_as_well() {
    as_without_but(&RECTANGLE, 0, 1, 0.001);
    as_without_but(&RECTANGLE, 0, 2, 0.001);
}

/// A drawing file with such an outline, without "keep curves": what is not cut away stays where it was.
#[test]
fn an_imported_outline_keeps_the_tabs_on_its_last_side() {
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n5\n70\n1\n");
    for [x, y] in RECTANGLE.iter().chain([&RECTANGLE[0]]) {
        dxf += &format!("10\n{x}\n20\n{y}\n");
    }
    dxf += "0\nENDSEC\n0\nEOF\n";
    let made = patiocnc_core::dxf::import_with(dxf.as_bytes(), false).unwrap();
    let l = &made.loops[0];
    assert_eq!((l.pts.count(), l.closed()), (5, true));
    let tabs = [(3, 0.7), (3, 0.3), (2, 0.9), (0, 0.1), (0, 0.6)];
    let (all, said) = after(l, (&tabs, 0), Edit::Trim(4), Home::Loose);
    let mut there: Vec<Pt> = all.into_iter().flat_map(|s| s.2).collect();
    there.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let wanted = [[0.0, 30.0], [0.0, 70.0], [20.0, 0.0], [20.0, 100.0]];
    assert_eq!(there.len(), wanted.len(), "{there:?}");
    for (p, q) in there.iter().zip(wanted) {
        assert!(far(*p, q) < DERIVED, "{there:?}");
    }
    assert!(said.contains("1 holding tab went"), "{said}");
}
