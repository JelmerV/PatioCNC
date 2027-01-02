//! Trim on an outline that passes one place more than once (curves everywhere AC3a): loops, figures of eight, a path back over itself and
//! nodes on one spot. Which pass a tab or a start is on is known from the edge it is on, never from where it lies.
use crate::trimmed_curves::{click, document, far, in_one_step, put, seen, Home, DERIVED, HOMES};
use patiocnc_core::commands::{curves, scripted};
use patiocnc_core::curve::{Contour, Pt};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place, Points, TabPt};
use patiocnc_core::shapes::places;

/// A place on a contour: the segment, and its parameter there.
type At = (usize, f64);

/// The points of each segment, and how far along the whole each of them is.
fn walk(c: &Contour) -> Vec<(At, Pt, f64)> {
    const STEPS: usize = 1501;
    let mut out: Vec<(At, Pt, f64)> = vec![];
    for seg in 0..c.segs.len() {
        for k in 0..=STEPS {
            let t = k as f64 / STEPS as f64;
            let p = c.eval(seg, t).unwrap();
            let s = out.last().map_or(0.0, |(_, q, s)| s + far(*q, p));
            out.push(((seg, t), p, s));
        }
    }
    out
}

/// How far along the outline `at` is, and which share of the length of its segment is before it.
fn along(w: &[(At, Pt, f64)], (seg, t): At) -> (f64, f64) {
    let own: Vec<_> = w.iter().filter(|x| x.0 .0 == seg).collect();
    let (from, to) = (own[0].2, own[own.len() - 1].2);
    let x = t * (own.len() - 1) as f64;
    let k = (x as usize).min(own.len() - 2);
    let s = own[k].2 + (x - k as f64) * (own[k + 1].2 - own[k].2);
    (s, (s - from) / (to - from))
}

/// How far along it is at each place where it crosses itself.
fn crossings(w: &[(At, Pt, f64)]) -> Vec<f64> {
    let side = |a: Pt, b: Pt, p: Pt| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let mut out = vec![];
    for i in 1..w.len() {
        let (a, b) = (w[i - 1].1, w[i].1);
        for j in i + 2..w.len() {
            let (c, d) = (w[j - 1].1, w[j].1);
            let (s, t) = (side(c, d, a), side(c, d, b));
            let (u, v) = (side(a, b, c), side(a, b, d));
            // (two parts of one straight line do not cross)
            let well = s.abs().max(t.abs()).min(u.abs().max(v.abs())) > 1e-9;
            if well && s * t < 0.0 && u * v < 0.0 {
                out.push(w[i - 1].2 + s / (s - t) * far(a, b));
                out.push(w[j - 1].2 + u / (u - v) * far(c, d));
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// Which of `tabs` a click at `at` takes away: what is between the same two cuts as the click.
fn taken(c: &Contour, cuts: &[f64], tabs: &[At], at: At) -> Vec<bool> {
    let w = walk(c);
    let part = |at: At| {
        let s = along(&w, at).0;
        let k = cuts.iter().filter(|c| **c < s).count();
        // (the first part of a closed one is the rest of the last)
        if c.closed {
            k % cuts.len()
        } else {
            k
        }
    };
    tabs.iter().map(|t| part(*t) == part(at)).collect()
}

/// A tab at each of `tabs` of loose shape `id`, in turn of either operation, and the start at tab `start`.
fn mark(doc: &mut Document, id: ObjectId, c: &Contour, tabs: &[At], start: Option<usize>) {
    let w = walk(c);
    scripted::run(doc, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        let place = |at: &At| Place::new(l.numbers().at(at.0), along(&w, *at).1);
        let all: Vec<Place> = tabs.iter().map(place).collect();
        l.start = start.map(|k| all[k]);
        for (k, place) in all.into_iter().enumerate() {
            let of = k % d.ops.len();
            let tabs = d.ops[of].p.tab_pts.get_or_insert_default();
            tabs.push(TabPt { s: id, place });
        }
    })
    .unwrap();
    doc.take_follow_note();
}

/// Where each tab lies and which way the outline goes there, on the shapes `which`.
fn where_they_are(doc: &Document, which: impl Fn(&LoopData) -> bool) -> Vec<(Pt, Pt)> {
    let x = patiocnc_core::expand::cutting(doc.data());
    let of = |t: &TabPt| {
        let l = x.loops.iter().find(|l| l.id == t.s).filter(|l| which(l))?;
        places::point_at(l, &t.place)
    };
    let tabs = x.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
    tabs.filter_map(of).collect()
}

/// At one place and on the same pass.
fn same(a: &(Pt, Pt), b: &(Pt, Pt)) -> bool {
    let (p, q) = (a.1, b.1);
    let turn = (p[0] * q[0] + p[1] * q[1]) / (p[0].hypot(p[1]) * q[0].hypot(q[1]));
    far(a.0, b.0) < DERIVED && turn > 0.9
}

/// Where `p` is when the points `from` are at `to`: moved, turned, and mirrored when they are.
fn along_with(from: &[Pt], to: &[Pt], p: Pt) -> Pt {
    // (two of them that lie well apart)
    let off = |k: &usize| far(from[0], from[*k]);
    let k = (1..from.len()).max_by(|j, k| off(j).total_cmp(&off(k)));
    let k = k.unwrap();
    let (a, b, x, y) = (from[0], from[k], to[0], to[k]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let on = |p: Pt| {
        let e = [p[0] - a[0], p[1] - a[1]];
        let of = [e[0] * d[0] + e[1] * d[1], e[1] * d[0] - e[0] * d[1]];
        of.map(|v| v / far(a, b).powi(2))
    };
    let put = |[u, v]: Pt| {
        let d = [y[0] - x[0], y[1] - x[1]];
        [x[0] + u * d[0] - v * d[1], x[1] + u * d[1] + v * d[0]]
    };
    let off = |by: f64| {
        let is = |(p, q): (&Pt, &Pt)| far(put([on(*p)[0], by * on(*p)[1]]), *q);
        from.iter().zip(to).map(is).fold(0.0, f64::max)
    };
    let by = if off(1.0) < off(-1.0) { 1.0 } else { -1.0 };
    assert!(off(by) < DERIVED, "{}", off(by));
    put([on(p)[0], by * on(p)[1]])
}

/// Clicks at `at` on `c`, which `walls` cross, and checks that the tabs of which `gone` is not true are where they were, on the pass they
/// were on, that the others are gone with the right message, and the start too. Every tab is the start in turn.
fn check(
    what: &str,
    c: &Contour,
    (tabs, gone): (&[At], &[bool]),
    at: At,
    (home, walls, polyline): (Home, &[Contour], bool),
) {
    for start in 0..if c.closed { tabs.len() } else { 1 } {
        let what = format!("{what} {home:?}, polyline {polyline}, click {at:?}, start {start}");
        let (mut doc, ids) = document(std::slice::from_ref(c));
        let id = ids[0];
        if polyline {
            let sel = [id].into_iter().collect();
            curves::convert_to_polylines(&mut doc, &sel).unwrap();
        }
        mark(&mut doc, id, c, tabs, c.closed.then_some(start));
        put(&mut doc, id, home);
        let all = |_: &LoopData| true;
        // (those of the operations in turn)
        let turn = (0..tabs.len()).step_by(2).chain((1..tabs.len()).step_by(2));
        let was: Vec<_> = where_they_are(&doc, all).into_iter().zip(turn).collect();
        assert_eq!(was.len(), tabs.len(), "{what}");
        // (a mirrored one goes the other way round: where it is, the tabs say)
        let from: Vec<Pt> = (was.iter())
            .map(|x| c.eval(tabs[x.1].0, tabs[x.1].1).unwrap())
            .collect();
        let to: Vec<Pt> = was.iter().map(|x| x.0 .0).collect();
        let lies = |p: Pt| along_with(&from, &to, p);
        let p = lies(c.eval(at.0, at.1).unwrap());
        for w in walls {
            let w = Contour::new(lies(w.start)).line(lies(w.end()));
            curves::add_contour(&mut doc, w).unwrap();
        }
        doc.take_follow_note();
        // (a picked corner is the number of its node)
        let nodes = |doc: &Document| -> Vec<(u32, Pt)> {
            let d = doc.data();
            let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
            let l = all.into_iter().find(|l| l.id == id).unwrap();
            let c = l.outline().unwrap();
            let of = |k: usize| (k < c.segs.len()).then(|| c.segs[k].to());
            let at = |k: usize| if k == 0 { Some(c.start) } else { of(k - 1) };
            (0..c.node_count())
                .map(|k| (l.numbers().at(k), at(k).unwrap()))
                .collect()
        };
        let before = nodes(&doc);
        in_one_step(&mut doc, |doc| click(doc, id, p).expect("is trimmed"));
        if home == Home::Loose {
            for (n, p) in nodes(&doc) {
                let (was, same) = (before.iter().find(|x| x.0 == n), |x: &(u32, Pt)| x.1 == p);
                let stays = before.iter().any(same);
                assert_eq!(was.is_some(), stays, "{what}: node {n} at {p:?}");
                assert!(was.is_none_or(same), "{what}: node {n} at {p:?}, {was:?}");
            }
        }
        let now = where_they_are(&doc, all);
        let stay: Vec<_> = was.iter().filter(|x| !gone[x.1]).collect();
        for (t, k) in &stay {
            let there = now.iter().filter(|x| same(x, t)).count();
            // (on a very small loop another one can be as near)
            let wanted = stay.iter().filter(|x| same(&x.0, t)).count();
            assert_eq!(there, wanted, "{what}: tab {k} at {t:.3?} of {now:.3?}");
        }
        assert_eq!(now.len(), stay.len(), "{what}: {now:.3?}");
        let said = doc.take_follow_note().unwrap_or_default();
        let count = tabs.len() - stay.len();
        let wanted = match count {
            0 => !said.contains("tab"),
            1 => said.contains("1 holding tab went"),
            _ => said.contains(&format!("{count} holding tabs went")),
        };
        assert!(wanted, "{what}: {count}, {said}");
        // the start, on what is closed still
        let of = |s: &(LoopData, _)| Some(places::point_at(&s.0, &s.0.start?).unwrap());
        let starts: Vec<_> = seen(doc.data()).iter().filter_map(of).collect();
        let round = seen(doc.data()).iter().any(|s| s.0.closed());
        let wanted = was.iter().find(|x| x.1 == start).unwrap();
        if c.closed && round && !gone[start] {
            assert!(
                starts.len() == 1 && same(&starts[0], &wanted.0),
                "{what}: start {starts:.3?}, not {wanted:.3?}"
            );
        } else {
            assert!(starts.is_empty(), "{what}: start {starts:.3?}");
            assert_eq!(said.contains("start"), c.closed, "{what}: {said}");
        }
    }
}

/// One cubic from (0, 0) to (60, 0), closed by a line or not.
fn cubic(a: Pt, b: Pt, closed: bool) -> Contour {
    let c = Contour::new([0.0, 0.0]).cubic(a, b, [60.0, 0.0]);
    match closed {
        true => c.line([0.0, 0.0]).close().unwrap(),
        false => c,
    }
}

/// Two cubics, or four lines, that cross in the middle.
fn eight(lines: bool) -> Contour {
    let c = Contour::new([0.0, 0.0]);
    let c = match lines {
        true => (c.line([60.0, 40.0]).line([60.0, 0.0]))
            .line([0.0, 40.0])
            .line([0.0, 0.0]),
        false => c.cubic([20.0, 60.0], [60.0, -60.0], [80.0, 0.0]).cubic(
            [60.0, 60.0],
            [20.0, -60.0],
            [0.0, 0.0],
        ),
    };
    c.close().unwrap()
}

#[test]
fn the_tabs_and_the_start_of_a_loop_stay_on_their_own_pass() {
    let on = |ts: &[f64]| ts.iter().map(|t| (0, *t)).collect::<Vec<At>>();
    let first = ([90.0, 60.0], [-30.0, 60.0]);
    let second = ([100.0, 70.0], [-10.0, 70.0]);
    for closed in [false, true] {
        for ((a, b), tabs) in [
            (first, on(&[0.05, 0.1, 0.15, 0.85, 0.9, 0.95])),
            (second, on(&[0.1, 0.35, 0.5, 0.65, 0.85, 0.95])),
        ] {
            let c = cubic(a, b, closed);
            let cuts = crossings(&walk(&c));
            assert_eq!(cuts.len(), 2);
            for at in on(&[0.5, 0.03, 0.97]) {
                let gone = taken(&c, &cuts, &tabs, at);
                for home in HOMES {
                    check("loop", &c, (&tabs, &gone), at, (home, &[], false));
                }
            }
        }
    }
}

#[test]
fn a_figure_of_eight_keeps_what_is_on_the_other_half() {
    for lines in [false, true] {
        let c = eight(lines);
        let cuts = crossings(&walk(&c));
        assert_eq!(cuts.len(), 2, "lines {lines}");
        let segs = c.segs.len();
        let tabs: Vec<At> = (0..segs).flat_map(|k| [(k, 0.2), (k, 0.77)]).collect();
        for at in [(0, 0.1), (0, 0.9)] {
            let gone = taken(&c, &cuts, &tabs, at);
            assert!(gone.contains(&true) && gone.contains(&false));
            for home in [Home::Loose, Home::Turned] {
                check("eight", &c, (&tabs, &gone), at, (home, &[], false));
                if lines {
                    check("eight", &c, (&tabs, &gone), at, (home, &[], true));
                }
            }
        }
    }
}

/// A tab on each pass, as near to where they cross as can be: each stays, though they lie on one spot.
#[test]
fn two_tabs_where_an_outline_crosses_itself_both_stay() {
    let c = cubic([100.0, 70.0], [-10.0, 70.0], false);
    let w = walk(&c);
    let cuts = crossings(&w);
    let t = |s: f64| {
        let k = w.iter().position(|x| x.2 >= s).unwrap();
        let ((a, _, from), (b, _, to)) = (w[k - 1], w[k]);
        (0, a.1 + (b.1 - a.1) * (s - from) / (to - from))
    };
    // (a line cuts off the end of the second leg)
    let wall = Contour::new([40.0, 5.0]).line([80.0, 5.0]);
    let tabs = [t(cuts[0]), (0, 0.5), t(cuts[1]), (0, 0.97)];
    let at = [tabs[0], tabs[2]].map(|t| c.eval(0, t.1).unwrap());
    assert!(far(at[0], at[1]) < 1e-3, "{at:?}");
    let gone = [false; 4];
    for home in [Home::Loose, Home::Turned] {
        let walls = std::slice::from_ref(&wall);
        check(
            "one spot",
            &c,
            (&tabs, &gone),
            (0, 0.995),
            (home, walls, false),
        );
    }
}

/// A loop of hardly more than 0.1 mm goes at a click, and a smaller one, which is no cut, stays when a line cuts off the end of a leg.
#[test]
fn a_tiny_loop_keeps_the_tabs_on_both_legs_apart() {
    let wall = [Contour::new([40.0, 5.0]).line([80.0, 5.0])];
    let tabs: Vec<At> = [0.1, 0.49, 0.498, 0.502, 0.51, 0.9]
        .map(|t| (0, t))
        .to_vec();
    for closed in [false, true] {
        let c = |by: f64| cubic([60.0 + by, 60.0], [-by, 60.0], closed);
        let long = |c: &Contour| {
            let cuts = crossings(&walk(c));
            assert_eq!(cuts.len(), 2);
            cuts[1] - cuts[0]
        };
        let (large, small) = (c(0.05), c(0.03));
        assert!(long(&large) < 0.12 && long(&small) < 0.1);
        let gone = taken(&large, &crossings(&walk(&large)), &tabs, (0, 0.5));
        for home in [Home::Loose, Home::Turned] {
            check("goes", &large, (&tabs, &gone), (0, 0.5), (home, &[], false));
            if !closed {
                let how = (home, &wall[..], false);
                check("stays", &small, (&tabs, &[false; 6]), (0, 0.995), how);
            }
        }
    }
}

/// Nodes on one spot, on spots that round to one, and edges there and back: a wall cuts off an end, and the rest stays.
#[test]
fn nodes_on_one_spot_and_edges_back_keep_their_tabs() {
    let to = |c: Contour| c.line([90.0, 0.0]);
    let start = Contour::new([0.0, 0.0]).line([40.0, 0.0]);
    let wall = [Contour::new([75.0, -20.0]).line([75.0, 20.0])];
    let round = start.clone().cubic([80.0, 50.0], [0.0, 50.0], [40.0, 0.0]);
    let near = (start.clone()).cubic([80.0, 50.0], [0.0, 50.0], [40.0, 4e-7]);
    let back = start.clone().line([40.0, 30.0]).line([40.0, 0.0]);
    let over = start.line([20.0, 0.0]);
    for (what, c) in [
        ("on one spot", to(round)),
        ("on spots that round to one", to(near)),
        ("there and back", to(back)),
        ("back over itself", to(over)),
    ] {
        let segs = c.segs.len();
        let mut tabs: Vec<At> = (0..segs - 1).flat_map(|k| [(k, 0.3), (k, 0.8)]).collect();
        tabs.extend([(segs - 1, 0.1), (segs - 1, 0.95)]);
        let mut gone = vec![false; tabs.len()];
        *gone.last_mut().unwrap() = true;
        let at = (segs - 1, 0.9);
        for home in [Home::Loose, Home::Turned] {
            check(what, &c, (&tabs, &gone), at, (home, &wall, false));
            if c.segs
                .iter()
                .all(|s| matches!(s, patiocnc_core::curve::Seg::Line { .. }))
            {
                check(what, &c, (&tabs, &gone), at, (home, &wall, true));
            }
        }
    }
}

/// A closed outline there and back along one line is refused for what it is.
#[test]
fn a_closed_line_without_area_is_refused_with_the_reason() {
    use patiocnc_core::{shapes::new_poly, trim::plan_trim};
    let wall = new_poly(&[[20.0, -5.0], [20.0, 5.0]], false, None).unwrap();
    for pts in [
        vec![[0.0, 0.0], [50.0, 0.0]],
        vec![[0.0, 0.0], [50.0, 0.0], [100.0, 0.0]],
        vec![[0.0, 0.0], [100.0, 0.0], [100.0, 0.0], [0.0, 0.0]],
        vec![[1.0, 2.0], [101.0, 72.0], [51.0, 37.0]],
    ] {
        let mut l = new_poly(&pts, false, None).unwrap();
        l.c = 1;
        let plan = plan_trim(&l, &[l.clone(), wall.clone()], 0, [10.0, 0.0]);
        let said = format!("{:?}", plan.map(|p| p.remove));
        assert!(said.contains("has no area"), "{pts:?}: {said}");
    }
}

/// Points drawn twice in a polyline: the edge between them has no length, and a tab on it lies where another part of the outline crosses.
/// It stays at its own node, which the next edge goes on from.
#[test]
fn a_tab_between_two_points_on_one_spot_stays_on_its_pass() {
    use patiocnc_core::shapes::new_poly;
    // (the third point again, on the line from the second last to the last one)
    let pts = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 0.0],
        [80.0, 40.0],
        [40.0, 40.0],
        [40.0, -40.0],
    ];
    let (mut doc, _) = document(&[Contour::new([70.0, 50.0]).line([70.0, 20.0])]);
    // (drawing one leaves such a point out; a file can have it)
    let mut l = new_poly(&pts, false, None).unwrap();
    l.pts = Points::new(pts.iter().flatten().map(|v| (v * 1000.0) as i64).collect());
    let made = patiocnc_core::commands::add_shapes(&mut doc, None, vec![l]);
    let id = made.unwrap().value[0];
    scripted::run(&mut doc, None, |d| {
        let op = d.ops[0].id;
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        l.ops = vec![op];
        // on the first line, on the edge without length, and on the way down
        let places =
            [(0, 0.5), (1, 0.5), (4, 0.25)].map(|(k, at)| Place::new(l.numbers().at(k), at));
        let tabs = places.map(|place| TabPt { s: id, place });
        d.ops[0].p.tab_pts = Some(tabs.to_vec());
    })
    .unwrap();
    // the part between the wall and the corner goes, and the other one goes on through the spot
    in_one_step(&mut doc, |doc| click(doc, id, [75.0, 40.0]).unwrap());
    let now = where_they_are(&doc, |_| true);
    let near = |p: Pt| {
        now.iter()
            .filter(|t| far(t.0, p) < DERIVED)
            .collect::<Vec<_>>()
    };
    assert_eq!(now.len(), 3, "{now:?}");
    assert_eq!(near([20.0, 0.0]).len(), 1);
    assert_eq!(near([40.0, 20.0]).len(), 1);
    let [spot] = near([40.0, 0.0])[..] else {
        panic!("{now:?}")
    };
    assert!(
        spot.1[0] > 0.5,
        "on the way up, not on the line down: {spot:?}"
    );
}
