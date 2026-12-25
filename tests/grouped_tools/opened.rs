//! Tools in an opened group: a group that is also placed outside it is linked there too, and what they make is right on the stock.
use super::shape_tools::{all, differs, drawing, line, link};
use super::*;
use patiocnc_core::commands::join::join_paths;
use patiocnc_core::commands::linked::put;
use patiocnc_core::commands::parts::commit_session;
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};

/// The drawing of the group editor for group `at`, in a document of its own.
fn open(doc: &Document, at: ObjectId) -> Document {
    doc.session(parts::edit_session(doc.data(), at).unwrap())
}

/// Done.
fn close(doc: &mut Document, at: ObjectId, session: &Document) {
    commit_session(doc, at, "G", session.data()).unwrap();
}

fn rect(id: u64, x: f64) -> LoopData {
    LoopData {
        id: n(id),
        ..shapes::new_rect([x, 0.0], [x + 9.0, 9.0], 0.0, None)
    }
}

/// The opened group holds one that is on the drawing outside it as well, once in each: a tool in the editor leaves it alone.
#[test]
fn a_group_with_copies_outside_the_opened_one_is_linked_there() {
    for copied in [true, false] {
        // each shape twice at one place, for Clean up to find
        let loops = [rect(1, 0.0), rect(2, 0.0), rect(3, 20.0), rect(4, 20.0)];
        let mut doc = document(drawing(loops.to_vec()));
        let inner = group(&mut doc, &[n(1), n(2)]);
        if copied {
            link(&mut doc, inner);
        }
        let outer = group(&mut doc, &[inner, n(3), n(4)]);
        let before = doc.data().clone();
        let mut session = open(&doc, outer);
        for sel in [inner, n(1)] {
            select(&mut session, &[sel]);
            let refused = || refusal(&session, &fillet(1.0)).contains("linked copies");
            assert!(!copied || refused(), "{sel:?}");
        }
        session.sel_mut().clear();
        let notes = apply(&mut session, &cleaned(false));
        let said = notes.iter().any(|t| t.contains("linked copies"));
        assert_eq!(said, copied, "{notes:?}");
        close(&mut doc, outer, &session);
        let d = doc.data();
        assert_eq!(part(d, outer).loops.len(), 1);
        assert_eq!(part(d, inner).loops.len(), if copied { 2 } else { 1 });
        assert!(!copied || part(d, inner) == part(&before, inner));
    }
}

/// Clean up with nothing selected takes the whole opened group and nothing outside it, Join paths what is selected there. The project
/// is then as when the same shapes were loose and selected.
#[test]
fn clean_up_and_join_paths_in_an_opened_group_do_as_on_loose_shapes() {
    let ends = [
        line([0.0, 0.0], [40.0, 0.0], 1),
        line([40.0, 0.0], [40.0, 30.0], 2),
        // outside the group: with it the path would be closed
        line([40.0, 30.0], [0.0, 0.0], 3),
        rect(4, 60.0),
        rect(5, 60.0),
        rect(6, 60.0),
    ];
    let held = [n(1), n(2), n(4), n(5)];
    for (join, nested) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("join {join} nested {nested}");
        let run = |doc: &mut Document| match join {
            true => assert!(join_paths(doc).unwrap().value.is_some(), "{what}"),
            false => drop(apply(doc, &cleaned(false))),
        };
        let mut loose = document(drawing(ends.to_vec()));
        select(&mut loose, &held);
        run(&mut loose);
        let mut doc = document(drawing(ends.to_vec()));
        let mut top = held.to_vec();
        if nested {
            top = vec![n(1), n(4), group(&mut doc, &[n(2), n(5)])];
        }
        let at = group(&mut doc, &top);
        let mut session = open(&doc, at);
        select(&mut session, if join { &held } else { &[] });
        run(&mut session);
        let paths = |d: &ProjectData| d.loops.iter().filter(|l| !l.closed()).count();
        assert_eq!(paths(session.data()), 1, "{what}: one open path");
        close(&mut doc, at, &session);
        assert_eq!(
            differs(&all(doc.data()), &all(loose.data())),
            None,
            "{what}"
        );
        assert!(programs(doc.data()) == programs(loose.data()), "{what}");
        assert_eq!(doc.data().loops.len(), 2, "{what}: the others are loose");
    }
}

/// The angles of the edges of the tiles on the stock, each between 0 and 90 degrees.
fn angles(d: &ProjectData, field: ObjectId) -> Vec<f64> {
    let e = expand::for_cutting(d);
    let tiles = (e.data.loops.iter().zip(&e.provenance)).filter(|(_, r)| r.shape > field);
    let edges = tiles.flat_map(|(l, _)| {
        let p = shapes::points(l);
        (0..p.len()).map(move |k| (p[k], p[(k + 1) % p.len()]))
    });
    edges
        .map(|(a, b)| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees())
        .map(|a| a.rem_euclid(90.0))
        .collect()
}

/// The same outlines at the same places, drawn the same way round, whatever their order: in a turned group the tiles are made row by
/// row along the group.
fn same_places(a: &ProjectData, b: &ProjectData, what: &str) {
    let centres = |d: &ProjectData| -> Vec<([f64; 2], (usize, bool))> {
        let e = expand::for_cutting(d);
        let of = |l: &LoopData| {
            let b = shapes::bbox(l).unwrap();
            let p = shapes::points(l);
            let area = (0..p.len()).map(|k| (p[k], p[(k + 1) % p.len()]));
            let area: f64 = area.map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
            let at = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            (at, (l.pts.len(), area > 0.0))
        };
        e.data.loops.iter().map(of).collect()
    };
    let (a, mut left) = (centres(a), centres(b));
    assert_eq!(a.len(), left.len(), "{what}");
    for (p, n) in a {
        let near = |(q, m): &([f64; 2], (usize, bool))| {
            *m == n && (p[0] - q[0]).hypot(p[1] - q[1]) < 0.005
        };
        let at = left.iter().position(near);
        left.remove(at.unwrap_or_else(|| panic!("{what}: nothing at {p:?}")));
    }
}

/// The direction of a fill is one on the stock, whatever the turn of the group its field is in: made from outside, made in the opened
/// group, and changed there.
#[test]
fn tiles_in_a_turned_group_have_the_direction_asked_for_on_the_stock() {
    let field = n(1);
    let feature = |rotation_deg| Feature::Tile {
        fill: TileFill {
            boundary: field,
            keep_outs: vec![],
            pattern: Pattern::Preset {
                shape: Preset::Square,
                size_mm: 9.0,
                coverage: 0.7,
            },
            offset_mm: [1.0, 0.5],
            rotation_deg,
            edges: EdgeTreatment::WholeShapes,
        },
    };
    let mut d = drawing(vec![rect(1, 0.0), rect(2, 90.0)]);
    let size = shapes::new_rect([0.0, 0.0], [60.0, 45.0], 0.0, None);
    d.loops[0].pts = size.pts;
    let asked = |d: &ProjectData, deg: f64, what: &str| {
        let found = angles(d, n(2));
        assert!(found.len() > 20, "{what}: {}", found.len());
        let far = found.iter().map(|a| (a - deg).abs()).fold(0.0, f64::max);
        assert!(far < 0.05, "{what}: {far}");
    };
    for (turn, mirror) in [
        (0.0, false),
        (90.0, false),
        (30.0, false),
        (30.0, true),
        (-77.0, true),
    ] {
        let what = format!("turned {turn} mirror {mirror}");
        let mut doc = document(d.clone());
        let at = group(&mut doc, &[field, n(2)]);
        place(&mut doc, at, ([250.0, 200.0], turn, mirror));
        let mut loose = document(doc.data().clone());
        done(groups::ungroup(&mut loose, &[at].into()));
        put(&mut loose, None, feature(20.0), None)
            .unwrap()
            .value
            .unwrap();
        asked(loose.data(), 20.0, "loose");

        let mut outside = document(doc.data().clone());
        put(&mut outside, None, feature(20.0), None)
            .unwrap()
            .value
            .unwrap();
        asked(outside.data(), 20.0, &format!("{what}, from outside"));
        same_places(outside.data(), loose.data(), &what);

        let mut session = open(&doc, at);
        put(&mut session, None, feature(20.0), None)
            .unwrap()
            .value
            .unwrap();
        asked(session.data(), 20.0, &format!("{what}, in the editor"));
        same_places(session.data(), loose.data(), &what);
        close(&mut doc, at, &session);
        asked(doc.data(), 20.0, &format!("{what}, after Done"));
        same_places(doc.data(), loose.data(), &what);

        for doc in [&mut doc, &mut outside] {
            let mut session = open(doc, at);
            let g = session.data().groups.iter().find(|g| g.linked.is_some());
            let g = g.unwrap().clone();
            let Some(Feature::Tile { fill }) = &g.linked else {
                panic!("{what}")
            };
            assert!((fill.rotation_deg - 20.0).abs() < 1e-6, "{what}: {fill:?}");
            put(&mut session, Some(g.id), feature(35.0), None)
                .unwrap()
                .value
                .unwrap();
            close(doc, at, &session);
            asked(doc.data(), 35.0, &format!("{what}, changed"));
        }
    }
}
