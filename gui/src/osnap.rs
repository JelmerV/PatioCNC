//! Object snap: the pointer jumps to the corners, midpoints, centres and crossings of the drawing
//! (and the corners, edge midpoints and centre of the stock) when it comes within a few pixels of one.
//!
//! A native curve shape (CV2d) offers the points of its contour (`Contour::snap_points_near`): its nodes, the centres,
//! midpoints and quadrant points of its arcs and the midpoints of its other segments, never a vertex or chord middle of
//! its flattened points. Crossings are those of the curves and the lines as they are drawn ([`CrossingsNear`]), where Trim cuts too.
use patiocnc_core::curve::{CrossingsNear, Seg};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes::{self, S};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Corner,
    Midpoint,
    Centre,
    Crossing,
    Stock,
    /// A node of a shape with a curve in it: drawn and ranked as a corner.
    Node,
    /// Where an arc of a curve is furthest left, right, up or down: drawn and ranked as a midpoint.
    Quadrant,
    /// Anywhere on an outline ([`edge`], [`edge_across`]): only for the Measure tool, and only where there is no other snap point.
    Edge,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Corner => tr("Corner"),
            Kind::Midpoint => tr("Midpoint"),
            Kind::Centre => tr("Centre"),
            Kind::Crossing => tr("Crossing"),
            Kind::Stock => tr("Stock"),
            Kind::Node => tr("Node"),
            Kind::Quadrant => tr("Quadrant"),
            Kind::Edge => tr("Edge"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub p: [f64; 2],
    pub kind: Kind,
}

fn pts(l: &LoopData) -> Vec<[f64; 2]> {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
        .collect()
}

/// The snap points of one shape near `p` (within `tol`; legacy shapes give all theirs and the caller keeps the near
/// ones). Round shapes (circles, ellipses, rounded rectangles) are sampled as many short segments, so only their centre
/// and the middle of each side count, not every sample. A curve gives the points of its contour.
fn points_of(l: &LoopData, p: [f64; 2], tol: f64, out: &mut Vec<Hit>) {
    use patiocnc_core::curve::SnapKind;
    if let Some(n) = l.native() {
        // where straight lines meet is a corner, as on a polyline
        let node = match n.contour().only_lines() {
            true => Kind::Corner,
            false => Kind::Node,
        };
        out.extend(
            n.contour()
                .snap_points_near(p, tol)
                .into_iter()
                .map(|s| Hit {
                    p: s.p,
                    kind: match s.kind {
                        SnapKind::Node => node,
                        SnapKind::Centre => Kind::Centre,
                        SnapKind::Midpoint => Kind::Midpoint,
                        SnapKind::Quadrant => Kind::Quadrant,
                    },
                }),
        );
        if let Some(p) = n.primitive() {
            // the middle of a rectangle and the corners its sides would meet in, as a legacy one gives them
            out.extend(p.outer_corners().into_iter().map(|p| Hit {
                p,
                kind: Kind::Corner,
            }));
            if n.contour().circle().is_none() {
                out.push(Hit {
                    p: p.centre(),
                    kind: Kind::Centre,
                });
            }
        }
        return;
    }
    let Some(b) = shapes::bbox(l) else { return };
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    if l.pt.is_some() {
        out.push(Hit {
            p: c,
            kind: Kind::Centre,
        });
        return;
    }
    let round = shapes::is_round(l) || shapes::corner_radius(l).is_some_and(|r| r > 1e-9);
    if round {
        out.push(Hit {
            p: c,
            kind: Kind::Centre,
        });
        for p in [[c[0], b[1]], [c[0], b[3]], [b[0], c[1]], [b[2], c[1]]] {
            out.push(Hit {
                p,
                kind: Kind::Midpoint,
            });
        }
        if shapes::drawn_as(l) != Some(shapes::DrawnAs::Ellipse) {
            for p in [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]] {
                out.push(Hit {
                    p,
                    kind: Kind::Corner,
                });
            }
        }
        return;
    }
    let v = pts(l);
    let n = v.len();
    for (i, p) in v.iter().enumerate() {
        // a vertex on a smooth curve (a sampled circle, say) is not a corner: it must turn the path by 25 degrees or more
        let prev = if i > 0 {
            Some(v[i - 1])
        } else if l.closed() && n > 2 {
            Some(v[n - 1])
        } else {
            None
        };
        let next = if i + 1 < n {
            Some(v[i + 1])
        } else if l.closed() && n > 2 {
            Some(v[0])
        } else {
            None
        };
        let sharp = match (prev, next) {
            (Some(a), Some(c)) => {
                let (u, w) = ([p[0] - a[0], p[1] - a[1]], [c[0] - p[0], c[1] - p[1]]);
                let turn = (u[0] * w[1] - u[1] * w[0])
                    .atan2(u[0] * w[0] + u[1] * w[1])
                    .abs();
                turn >= 25.0_f64.to_radians()
            }
            _ => true, // the ends of an open path
        };
        if sharp {
            out.push(Hit {
                p: *p,
                kind: Kind::Corner,
            });
        }
        // the middle of a segment only when it is long enough to tell apart from its ends
        if let Some(q) = next {
            if (q[0] - p[0]).hypot(q[1] - p[1]) >= 3.0 * tol {
                out.push(Hit {
                    p: [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
                    kind: Kind::Midpoint,
                });
            }
        }
    }
    if l.closed() && n > 2 {
        out.push(Hit {
            p: c,
            kind: Kind::Centre,
        });
    }
}

/// The snap point nearest to `p` within `tol` mm, ignoring the shapes listed in `skip`
/// (the ones being moved or edited). `sheets` are the boxes of the sheets.
#[cfg(test)]
pub fn find(
    loops: &[LoopData],
    skip: &[usize],
    sheets: &[[f64; 4]],
    p: [f64; 2],
    tol: f64,
) -> Option<Hit> {
    find_in(
        loops
            .iter()
            .enumerate()
            .filter(|(i, _)| !skip.contains(i))
            .map(|(_, l)| l),
        sheets,
        p,
        tol,
    )
}

/// Whether `l` can have a snap point within `tol` of the box `b`: its own box is near, or it is a curve, whose arcs can have
/// their centres outside it.
pub fn reaches(l: &LoopData, b: [f64; 4], tol: f64) -> bool {
    l.cv.is_some()
        || shapes::bbox(l).is_some_and(|s| {
            s[0] - tol <= b[2] && b[0] <= s[2] + tol && s[1] - tol <= b[3] && b[1] <= s[3] + tol
        })
}

/// The snap point near `p` among `loops` (the shapes that may be snapped to) and the sheets.
pub fn find_in<'a>(
    loops: impl Iterator<Item = &'a LoopData>,
    sheets: &[[f64; 4]],
    p: [f64; 2],
    tol: f64,
) -> Option<Hit> {
    let near = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    let mut cand: Vec<Hit> = Vec::new();
    for r in sheets {
        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        let middles = [[cx, r[1]], [r[2], cy], [cx, r[3]], [r[0], cy], [cx, cy]];
        let points = sheet_corners(*r).into_iter().chain(middles);
        cand.extend(points.map(|p| Hit {
            p,
            kind: Kind::Stock,
        }));
    }
    // segments close enough to the pointer, for crossings
    let mut crossings = CrossingsNear::new(p, tol);
    for l in loops {
        let Some(b) = shapes::bbox(l) else { continue };
        if p[0] < b[0] - tol || p[0] > b[2] + tol || p[1] < b[1] - tol || p[1] > b[3] + tol {
            // the pointer is outside this shape's box: a crossing cannot be near, nor any point of a polyline or a round
            // shape (all in its box); the centre of a curve's arc can be
            if l.cv.is_none() {
                continue;
            }
            let mut c = Vec::new();
            points_of(l, p, tol, &mut c);
            cand.extend(c.into_iter().filter(|h| near(h.p) <= tol));
            continue;
        }
        points_of(l, p, tol, &mut cand);
        if l.pt.is_some() {
            continue;
        }
        match l.native() {
            Some(n) => crossings.add_contour(n.contour()),
            None => segments(&pts(l), l.closed())
                .for_each(|(a, to)| crossings.add(a, &Seg::Line { to })),
        }
    }
    cand.extend(crossings.points().into_iter().map(|p| Hit {
        p,
        kind: Kind::Crossing,
    }));
    // nearest wins; on a tie (within a hair) corners beat crossings beat centres beat midpoints
    let rank = |k: Kind| match k {
        Kind::Corner | Kind::Node => 0,
        Kind::Stock => 1,
        Kind::Crossing => 2,
        Kind::Centre => 3,
        Kind::Midpoint | Kind::Quadrant => 4,
        Kind::Edge => 5,
    };
    cand.into_iter()
        .filter(|h| near(h.p) <= tol)
        .min_by(|a, b| {
            let (da, db) = (near(a.p), near(b.p));
            if (da - db).abs() < tol * 0.05 {
                rank(a.kind).cmp(&rank(b.kind))
            } else {
                da.total_cmp(&db)
            }
        })
}

fn sheet_corners([x0, y0, x1, y1]: [f64; 4]) -> [[f64; 2]; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The segments of a closed or open outline.
fn segments(v: &[[f64; 2]], closed: bool) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    let n = v.len();
    let m = if closed { n } else { n.saturating_sub(1) };
    (0..m).map(move |k| (v[k], v[(k + 1) % n]))
}

/// The point on an edge nearest to `p`, within `tol` mm: the outline of a shape of `loops` or the border of a sheet. A curve
/// shape gives the point on its curve, not on its flattened outline.
pub fn edge<'a>(
    loops: impl Iterator<Item = &'a LoopData>,
    sheets: &[[f64; 4]],
    p: [f64; 2],
    tol: f64,
) -> Option<Hit> {
    let mut border = vec![];
    for r in sheets {
        border.extend(segments(&sheet_corners(*r), true).map(|(a, b)| {
            // the border runs along the axes, so its nearest point is the pointer held between the ends
            let q = [0, 1].map(|i| p[i].clamp(a[i].min(b[i]), a[i].max(b[i])));
            (q, (q[0] - p[0]).hypot(q[1] - p[1]))
        }));
    }
    loops
        .filter(|l| l.pt.is_none())
        .filter_map(|l| match l.native() {
            Some(n) => n.contour().nearest(p).map(|n| (n.point, n.dist)),
            None => shapes::nearest_on_loop(l, p).map(|(q, d, _)| (q, d)),
        })
        .chain(border)
        .filter(|&(_, d)| d <= tol)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| Hit {
            p,
            kind: Kind::Edge,
        })
}

/// Where the horizontal (`held` 1) or vertical (`held` 0) line through `p` crosses an edge, within `tol` mm of `p`. An edge that
/// lies along the line is not crossed. With a curve shape it is found on its points, which are within 0.005 mm of the curve.
pub fn edge_across<'a>(
    loops: impl Iterator<Item = &'a LoopData>,
    sheets: &[[f64; 4]],
    p: [f64; 2],
    held: usize,
    tol: f64,
) -> Option<Hit> {
    let free = 1 - held;
    let mut best: Option<f64> = None;
    let mut cross = |v: &[[f64; 2]], closed: bool| {
        for (a, b) in segments(v, closed) {
            let (da, db) = (a[held] - p[held], b[held] - p[held]);
            if da * db > 0.0 || (da - db).abs() < 1e-12 {
                continue;
            }
            let at = a[free] + (b[free] - a[free]) * da / (da - db);
            let d = (at - p[free]).abs();
            if d <= tol && best.is_none_or(|b| d < (b - p[free]).abs()) {
                best = Some(at);
            }
        }
    };
    for r in sheets {
        cross(&sheet_corners(*r), true);
    }
    for l in loops.filter(|l| l.pt.is_none()) {
        cross(&pts(l), l.closed());
    }
    best.map(|at| {
        let mut q = p;
        q[free] = at;
        Hit {
            p: q,
            kind: Kind::Edge,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes::{new_ellipse, new_poly, new_rect};

    const ST: &[[f64; 4]] = &[[0.0, 0.0, 200.0, 150.0]];

    #[test]
    fn corners_midpoints_and_centres() {
        let r = new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None);
        let l = vec![r];
        let h = find(&l, &[], ST, [10.3, 10.2], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Corner, [10.0, 10.0]));
        let h = find(&l, &[], ST, [30.2, 9.8], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Midpoint, [30.0, 10.0]));
        let h = find(&l, &[], ST, [30.4, 20.3], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Centre, [30.0, 20.0]));
        assert!(
            find(&l, &[], ST, [30.0, 25.0], 1.0).is_none(),
            "nothing near"
        );
    }

    #[test]
    fn an_edge_is_found_along_outlines_and_the_stock() {
        let l = [new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None)];
        let at = |p| edge(l.iter(), ST, p, 1.0).map(|h| (h.kind, h.p));
        assert_eq!(at([20.0, 10.4]), Some((Kind::Edge, [20.0, 10.0])));
        assert_eq!(at([70.0, 0.3]), Some((Kind::Edge, [70.0, 0.0])), "stock");
        assert_eq!(at([200.5, 150.7]), Some((Kind::Edge, [200.0, 150.0])));
        assert_eq!(at([20.0, 12.0]), None, "too far");
        // the drawing tools' snap has nothing there
        assert!(find(&l, &[], ST, [20.0, 10.4], 1.0).is_none());
        // an open line has no edge from its end back to its start; a drill point has none at all
        let open = new_poly(&[[60.0, 60.0], [90.0, 60.0], [90.0, 90.0]], false, None).unwrap();
        assert!(edge([open].iter(), ST, [75.0, 75.0], 1.0).is_none());
        let point = patiocnc_core::shapes::new_point([60.0, 60.0], None);
        assert!(edge([point].iter(), ST, [60.2, 60.0], 1.0).is_none());
    }

    #[test]
    fn a_held_line_ends_where_it_crosses_an_edge() {
        // a slanted line: at y = 20 it is at x = 30
        let l = [new_poly(&[[10.0, 0.0], [50.0, 40.0]], false, None).unwrap()];
        let at = |p, held| edge_across(l.iter(), ST, p, held, 1.0).map(|h| (h.kind, h.p));
        assert_eq!(at([30.7, 20.0], 1), Some((Kind::Edge, [30.0, 20.0])));
        assert_eq!(at([30.0, 19.4], 0), Some((Kind::Edge, [30.0, 20.0])));
        assert_eq!(at([32.0, 20.0], 1), None, "too far along the line");
        assert_eq!(at([199.5, 70.0], 1), Some((Kind::Edge, [200.0, 70.0])));
        // along the stock's bottom edge there is no crossing until its corner
        assert_eq!(at([100.0, 0.0], 1), None);
    }

    #[test]
    fn circles_snap_to_centre_and_quadrants_only() {
        let c = new_ellipse([0.0, 0.0], [40.0, 40.0], None);
        let l = vec![c];
        let h = find(&l, &[], ST, [20.2, 19.8], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Centre, [20.0, 20.0]));
        let h = find(&l, &[], ST, [20.2, 0.1], 1.0).unwrap();
        assert_eq!(h.kind, Kind::Midpoint);
        // a random spot on the rim has no snap point
        let a = 0.7_f64;
        assert!(find(
            &l,
            &[],
            ST,
            [20.0 + 20.0 * a.cos(), 20.0 + 20.0 * a.sin()],
            1.0
        )
        .is_none());
    }

    /// A rectangle or ellipse drawn as a curve offers the places the old one does (curves everywhere AC2a).
    #[test]
    fn a_native_shape_snaps_where_the_legacy_one_does() {
        use patiocnc_core::shapes::Drawing;
        let (a, b) = ([10.0, 10.0], [50.0, 30.0]);
        for (native, legacy) in [
            (
                Drawing::Rect { a, b, radius: 0.0 },
                new_rect(a, b, 0.0, None),
            ),
            (
                Drawing::Rect { a, b, radius: 6.0 },
                new_rect(a, b, 6.0, None),
            ),
            (Drawing::Ellipse { a, b }, new_ellipse(a, b, None)),
        ] {
            let native = [native.shape().unwrap()];
            let legacy = [legacy];
            let xs = [10.0, 30.0, 50.0];
            for p in xs.iter().flat_map(|x| [10.0, 20.0, 30.0].map(|y| [*x, y])) {
                let near = [p[0] + 0.3, p[1] - 0.2];
                let is = |l| find(l, &[], ST, near, 1.0).map(|h| h.p);
                let (new, old) = (is(&native), is(&legacy));
                let same = |(n, o): (&[f64; 2], &[f64; 2])| (n[0] - o[0]).hypot(n[1] - o[1]) < 1e-6;
                assert_eq!(new.is_some(), old.is_some(), "at {p:?}");
                assert!(new.iter().zip(&old).all(same), "at {p:?}: {new:?} {old:?}");
            }
        }
    }

    #[test]
    fn smooth_vertices_of_a_sampled_curve_are_not_corners() {
        // a 72-sided "circle" that is not flagged as round (an imported one, say)
        let p: Vec<[f64; 2]> = (0..72)
            .map(|k| {
                let t = k as f64 * std::f64::consts::TAU / 72.0;
                [50.0 + 20.0 * t.cos(), 50.0 + 20.0 * t.sin()]
            })
            .collect();
        let l = vec![new_poly(&p, true, None).unwrap()];
        assert!(
            find(&l, &[], ST, [70.0, 50.0], 1.0).is_none(),
            "{:?}",
            find(&l, &[], ST, [70.0, 50.0], 1.0)
        );
        // its centre still works
        assert_eq!(
            find(&l, &[], ST, [50.3, 50.2], 1.0).unwrap().kind,
            Kind::Centre
        );
        // a hexagon's corners do
        let hx: Vec<[f64; 2]> = (0..6)
            .map(|k| {
                let t = k as f64 * std::f64::consts::TAU / 6.0;
                [100.0 + 20.0 * t.cos(), 100.0 + 20.0 * t.sin()]
            })
            .collect();
        let l = vec![new_poly(&hx, true, None).unwrap()];
        assert_eq!(
            find(&l, &[], ST, [120.2, 100.1], 1.0).unwrap().kind,
            Kind::Corner
        );
    }

    #[test]
    fn crossings_and_skipping() {
        let a = new_poly(&[[0.0, 50.0], [100.0, 50.0]], false, None).unwrap();
        let b = new_poly(&[[40.0, 0.0], [60.0, 90.0]], false, None).unwrap();
        let l = vec![a, b];
        let h = find(&l, &[], ST, [51.3, 50.3], 1.0).unwrap();
        assert_eq!(h.kind, Kind::Crossing);
        assert!(
            (h.p[0] - (40.0 + 20.0 * 50.0 / 90.0)).abs() < 1e-6 && (h.p[1] - 50.0).abs() < 1e-6,
            "{:?}",
            h.p
        );
        // the moving shape is ignored
        assert!(find(&l, &[0], ST, [51.3, 50.3], 1.0).is_none());
    }

    #[test]
    fn a_curve_that_crosses_or_touches_itself_or_another_has_a_point_there() {
        use patiocnc_core::curve::Contour;
        let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let curve = |c: Contour| {
            let mut l = LoopData::default();
            l.set_native(c, None).unwrap();
            l
        };
        // a loop, the same left and right of x = 50
        let own = curve(Contour::new([20.0, 20.0]).cubic([100.0, 90.0], [0.0, 90.0], [80.0, 20.0]));
        let top = curve(Contour::circle_of([50.0, 110.0], 20.0).unwrap());
        let side = new_poly(&[[30.0, 90.0], [90.0, 90.0]], false, None).unwrap();
        let hit = |p| find(&[own.clone(), top.clone(), side.clone()], &[], &[], p, 2.0);
        // (the quadrant of the circle is there too, and a crossing comes first)
        let h = hit([50.3, 90.4]).unwrap();
        assert_eq!(h.kind, Kind::Crossing);
        assert!(dist(h.p, [50.0, 90.0]) < 1e-6, "{:?}", h.p);
        let c = own.native().unwrap().contour().clone();
        let y = (0..=900).map(|k| c.eval(0, f64::from(k) / 2000.0).unwrap());
        let y = y.min_by(|a, b| (a[0] - 50.0).abs().total_cmp(&(b[0] - 50.0).abs()));
        let h = hit([50.3, y.unwrap()[1]]).unwrap();
        assert_eq!(h.kind, Kind::Crossing);
        assert!((h.p[0] - 50.0).abs() < 1e-9, "{:?}", h.p);
    }

    #[test]
    fn outside_its_box_a_polyline_has_no_snap_point_and_an_arc_its_centre() {
        let l = vec![new_rect([10.0, 10.0], [50.0, 30.0], 0.0, None)];
        assert!(!reaches(&l[0], [52.0, 10.0, 60.0, 20.0], 1.0));
        assert!(reaches(&l[0], [50.5, 10.0, 60.0, 20.0], 1.0));
        // just outside the box but within reach of its corner
        let h = find(&l, &[], ST, [50.6, 30.6], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Corner, [50.0, 30.0]));
        // a shallow arc: its centre is far below its box
        let mut arc = LoopData::default();
        arc.set_native(
            patiocnc_core::curve::Contour::new([60.0, 100.0]).arc([80.0, 100.0], -0.2),
            None,
        )
        .expect("an arc");
        let n = arc.native().expect("a curve");
        let centre = (n.contour().snap_points_near([70.0, 100.0], 1e3).into_iter())
            .find(|s| s.kind == patiocnc_core::curve::SnapKind::Centre)
            .expect("its centre")
            .p;
        let b = shapes::bbox(&arc).expect("a box");
        assert!(
            centre[1] < b[1] - 5.0 || centre[1] > b[3] + 5.0,
            "{centre:?}"
        );
        assert!(reaches(&arc, [0.0, 0.0, 1.0, 1.0], 1.0));
        let h = find(&[arc], &[], ST, centre, 1.0).unwrap();
        assert_eq!(h.kind, Kind::Centre);
    }

    /// A drawn rectangle offers its corners, the middles of its sides and its centre, called as on a legacy one.
    #[test]
    fn a_drawn_rectangle_has_the_snap_points_of_a_legacy_one() {
        let (a, b, radius) = ([10.0, 10.0], [50.0, 30.0], 0.0);
        let drawn = shapes::Drawing::Rect { a, b, radius }.shape();
        let drawn = [drawn.expect("draws")];
        let legacy = [new_rect(a, b, radius, None)];
        for p in [[50.3, 30.2], [10.2, 9.9], [30.4, 10.1], [30.1, 20.2]] {
            let of = |l: &[LoopData]| find(l, &[], ST, p, 1.0).map(|h| (h.kind, h.p));
            assert!(of(&legacy).is_some(), "{p:?}");
            assert_eq!(of(&drawn), of(&legacy), "{p:?}");
        }
    }

    #[test]
    fn stock_corners_centre_and_edge_middles() {
        let h = find(&[], &[], ST, [199.5, 0.4], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Stock, [200.0, 0.0]));
        let h = find(&[], &[], ST, [100.3, 75.2], 1.0).unwrap();
        assert_eq!((h.kind, h.p), (Kind::Stock, [100.0, 75.0]));
    }
}
