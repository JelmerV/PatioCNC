//! CV2c: SVG paths as native contours, for the curve-keeping import (the app's default since CV4b). usvg resolves the
//! file (units, styles, `use`, transforms, text to outlines) and hands over lines, quadratics and cubics in f32 pixels; it has
//! already turned every arc (path `A` commands, circles, ellipses, rounded rectangles) into cubics within 0.1 px
//! (kurbo's `Arc::to_cubic_beziers(0.1)`). So:
//!
//! - lines and cubics are kept as they are, quadratics raised exactly to cubics, each point mapped to millimetres in
//!   f64; the f32 rounding of the file's numbers and of usvg's transform is added to the bound `ce`;
//! - when the file has arcs, a cubic that is the standard cubic of a circular arc of at most a quarter turn (kurbo's
//!   construction, which cuts arcs into such pieces) becomes that arc. When the file has no cubics of its own (no
//!   C/S/Q/T path command, no text), the source was that arc, so it is exact; otherwise the source may have been the
//!   cubic, and the arc's distance from its standard cubic goes into the bound;
//! - when the file has arcs, any other cubic may be part of an ellipse or of an arc under an uneven transform, which
//!   usvg approximated. Every piece kurbo makes is an affine image of a circular arc's standard cubic, which a cubic can
//!   be tested for ([`piece_of_ellipse`], CV4b): one that is not is the file's own and exact up to rounding; one that may
//!   be gets its distance from that ellipse, at most kurbo's tolerance, doubled, times the transform's largest stretch
//!   (the reader's 0.2 mm on a page whose user unit is a millimetre, which CV2c gave every such cubic).
//!
//! A file without arcs keeps every curve exactly as written, up to f32 rounding. The bound sums what joining moves
//! (in [`Builder`]) and the largest error of any one segment (rounding, arc snap, usvg's approximation): the segments
//! are disjoint pieces of the shape, so a point is off by its own segment's error plus the moves.
use crate::curve::{arc_geom, Builder, Contour, CurveError, Seg};
use usvg::tiny_skia_path::{Path, PathSegment, Point, Transform};

use super::PX_MM;

/// kurbo's arc tolerance in usvg (the path's own units, before its transform), doubled: the most a cubic that may be a
/// piece of an ellipse is given.
const ARC_PX: f64 = 0.2;

/// Relative rounding of an f32 number read from the file, with room for usvg composing the transforms (f32 has 24
/// significant bits).
const F32_REL: f64 = 1.0 / (1u64 << 21) as f64;

/// What the source holds that usvg changed before the import sees it: of a whole file, or of one element.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Source {
    /// Some element or path command was an arc: `circle`, `ellipse`, a rounded `rect`, or `A` in path data.
    pub(super) arcs: bool,
    /// Some path command was a cubic or quadratic of the file's own (C, S, Q or T), or the file has text (glyphs).
    pub(super) cubics: bool,
}

/// Both unknown: what an unreadable source must assume.
const UNKNOWN: Source = Source {
    arcs: true,
    cubics: true,
};

/// An attribute as usvg reads it: by its local name, with no namespace or the SVG, XLink or XML one, the first in the
/// element's order (so `svg:d`, `xlink:rx` and `xml:id` count as `d`, `rx` and `id`).
fn attr<'a>(n: usvg::roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    const NS: [&str; 3] = [
        "http://www.w3.org/2000/svg",
        "http://www.w3.org/1999/xlink",
        "http://www.w3.org/XML/1998/namespace",
    ];
    n.attributes()
        .find(|a| a.name() == name && a.namespace().is_none_or(|ns| NS.contains(&ns)))
        .map(|a| a.value())
}

/// The source of a file: as a whole, and of each shape element by its id, which usvg keeps on the path it makes (an
/// Inkscape file gives every element one). A path whose id names no single shape element is judged by the whole file.
#[derive(Clone, Debug, Default)]
pub(super) struct Sources {
    pub(super) all: Source,
    /// `None` for an id that is used twice or names something other than a shape element.
    by_id: std::collections::HashMap<String, Option<Source>>,
}

impl Sources {
    #[cfg(test)]
    pub(super) fn scan(data: &[u8]) -> Sources {
        let doc = std::str::from_utf8(data).ok().and_then(|text| {
            usvg::roxmltree::Document::parse_with_options(
                text,
                usvg::roxmltree::ParsingOptions {
                    allow_dtd: true,
                    ..Default::default()
                },
            )
            .ok()
        });
        Self::scan_doc(doc.as_ref())
    }

    pub(super) fn scan_doc(doc: Option<&usvg::roxmltree::Document<'_>>) -> Sources {
        let Some(doc) = doc else {
            // unreadable as XML here (usvg may still read it): assume the worst
            return Sources {
                all: UNKNOWN,
                by_id: Default::default(),
            };
        };
        // a style sheet can round a rectangle's corners (the `rx` property): then every rectangle may have arcs
        let sheet = doc.descendants().any(|n| n.has_tag_name("style"));
        let mut out = Sources::default();
        for n in doc.descendants().filter(|n| n.is_element()) {
            let rounded = |a: &str| {
                attr(n, a).is_some_and(|v| !v.trim().trim_start_matches(['0', '.']).is_empty())
                    || attr(n, "style").is_some_and(|st| st.contains(a))
            };
            // path data has no letters but its commands (numbers use e for exponents)
            let d = attr(n, "d").unwrap_or("");
            let own = match n.tag_name().name() {
                "path" => Some(Source {
                    arcs: d.contains(['a', 'A']),
                    cubics: d.contains(['c', 'C', 's', 'S', 'q', 'Q', 't', 'T']),
                }),
                "circle" | "ellipse" => Some(Source {
                    arcs: true,
                    cubics: false,
                }),
                "rect" => Some(Source {
                    arcs: sheet || rounded("rx") || rounded("ry"),
                    cubics: false,
                }),
                "line" | "polyline" | "polygon" => Some(Source::default()),
                // glyphs are cubics or quadratics
                "text" => Some(Source {
                    arcs: false,
                    cubics: true,
                }),
                _ => None,
            };
            if let Some(o) = own {
                out.all.arcs |= o.arcs;
                out.all.cubics |= o.cubics;
            }
            if let Some(id) = attr(n, "id").filter(|id| !id.is_empty()) {
                let shape = own.filter(|_| n.tag_name().name() != "text");
                out.by_id
                    .entry(id.to_string())
                    .and_modify(|e| *e = None)
                    .or_insert(shape);
            }
        }
        out
    }

    /// The source of the path usvg made with `id`.
    pub(super) fn of(&self, id: &str) -> Source {
        self.by_id.get(id).copied().flatten().unwrap_or(self.all)
    }
}

/// One subpath read so far.
pub(super) struct Sub {
    b: Builder,
    /// The largest rounding of any one segment (mm).
    round: f64,
    /// The largest error of any one segment beyond rounding (mm): an arc snapped from a cubic the file may have meant, or
    /// a cubic that may be usvg's piece of an ellipse ([`piece_of_ellipse`]).
    model: f64,
}

/// The map from usvg's pixels (y down, `t` applied) to the import's millimetres (y up from the page's foot), in f64.
#[derive(Clone, Copy)]
pub(super) struct ToMm {
    t: [f64; 6],
    h_px: f64,
    /// The largest stretch of the map, px to px.
    pub(super) stretch: f64,
}

impl ToMm {
    pub(super) fn new(t: Transform, h_px: f64) -> ToMm {
        let t = [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from);
        // the largest singular value of [[sx, kx], [ky, sy]]
        let (a, b, c, d) = (t[0], t[1], t[2], t[3]);
        let s = a * a + b * b + c * c + d * d;
        let det = a * d - b * c;
        let stretch = ((s + (s * s - 4.0 * det * det).max(0.0).sqrt()) / 2.0).sqrt();
        ToMm { t, h_px, stretch }
    }

    fn ap(&self, p: Point) -> [f64; 2] {
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        let t = self.t;
        [
            (t[0] * x + t[2] * y + t[4]) * PX_MM,
            (self.h_px - (t[1] * x + t[3] * y + t[5])) * PX_MM,
        ]
    }

    /// How far f32 rounding can have moved the image of `p` (mm): relative to the terms of the map, and to the point
    /// itself times the larger of 1 and the stretch, for transforms that cancel (a rotation inside its inverse leaves
    /// entries of about 1e-7 that were rounded at the size of the factors). Not covered: a large translation that a file
    /// cancels by another (usvg composes them in f32 first, so the rounding is of the translation, not of the point):
    /// about 0.0026 mm for translations around 123 m, far outside any machine's travel (#245 review).
    fn rounding(&self, p: Point) -> f64 {
        let (x, y) = (f64::from(p.x).abs(), f64::from(p.y).abs());
        let t = self.t.map(f64::abs);
        let m = (t[0] * x + t[2] * y + t[4]).max(t[1] * x + t[3] * y + t[5]);
        (m + (x + y) * self.stretch.max(1.0)) * F32_REL * PX_MM
    }
}

/// The most [`as_arc`] lets a quarter turn read over π/2 for a handle that rounding moved (rad).
const MAX_TURN_SLACK: f64 = 0.01;

/// The circular arc the cubic from `p0` is the standard cubic of, if it is one of at most a quarter turn: its bulge, how
/// far that arc is from its exact standard cubic (mm), and `tol`, how far the given points may be off by rounding.
pub(super) fn as_arc(
    p0: [f64; 2],
    c1: [f64; 2],
    c2: [f64; 2],
    p3: [f64; 2],
    tol: f64,
) -> Option<(f64, f64, f64)> {
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let len = |a: [f64; 2]| a[0].hypot(a[1]);
    let chord = sub(p3, p0);
    let l = len(chord);
    let d0 = sub(c1, p0);
    if l <= 1e-9 || len(d0) <= 1e-9 {
        return None;
    }
    // the tangent at the start is the chord turned by −sweep/2
    let alpha = (chord[0] * d0[1] - chord[1] * d0[0]).atan2(chord[0] * d0[0] + chord[1] * d0[1]);
    let phi = -2.0 * alpha;
    // a quarter turn measured from rounded points can come out a little over (kurbo's own pieces reach π/2·(1 + 2.5e-7)):
    // allow that and the turn a handle off by `tol` makes, at most 0.01 rad, so a handle a few `tol` long cannot snap a
    // half turn (#245 review); the handle check below still decides
    let slack = std::f64::consts::FRAC_PI_2 * 1e-6 + (4.0 * tol / len(d0)).min(MAX_TURN_SLACK);
    if phi.abs() < 1e-6 || phi.abs() > std::f64::consts::FRAC_PI_2 + slack {
        return None;
    }
    let r = l / (2.0 * (phi.abs() / 2.0).sin());
    let h = 4.0 / 3.0 * (phi.abs() / 4.0).tan() * r;
    let rot = |v: [f64; 2], a: f64| {
        let (s, c) = a.sin_cos();
        [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
    };
    let u = [chord[0] / l, chord[1] / l];
    let t0 = rot(u, -phi / 2.0);
    let t1 = rot(u, phi / 2.0);
    let e1 = [p0[0] + h * t0[0], p0[1] + h * t0[1]];
    let e2 = [p3[0] - h * t1[0], p3[1] - h * t1[1]];
    if len(sub(c1, e1)) > tol || len(sub(c2, e2)) > tol {
        return None;
    }
    let bulge = (phi / 4.0).tan();
    Some((bulge, crate::curve::arc_cubic_rel_err(phi) * r, tol))
}

/// Whether the cubic `p0 c1 c2 p3` (mm, each point off by at most `r` from f32 rounding) can be a piece of an ellipse as
/// usvg makes it, and if so how far from that ellipse it can be (mm); `None` when it is the file's own cubic.
///
/// usvg turns every arc, circle, ellipse and rounded corner into cubics with kurbo (`Arc::to_cubic_beziers`), and every
/// piece kurbo makes is the image, under an affine map `A` (the ellipse's radii and turn, then the file's transforms), of
/// the standard cubic of a unit circular arc of sweep φ ≤ π/2: handles `4/3·tan(φ/4)` along the tangents. Writing the
/// arc symmetric about the x axis shows what that leaves of the cubic: with `d0 = c1 − p0`, `d1 = p3 − c2` and the chord
/// `p3 − p0`, `d0 + d1 = μ·chord` with `μ = 2/3·(1 − tan²(φ/4))`, between 0.5523 (a quarter turn) and 2/3; then
/// `A = [a b]` with `b = chord / (2 sin(φ/2))` and `a = (d0 − d1) / (2 k sin(φ/2))`, `k = 4/3·tan(φ/4)`. A cubic that
/// fails this test, beyond what rounding can explain, is no such piece. One that passes is at most `σ(A)` (the map's
/// largest stretch) times the unit arc's distance from its cubic ([`crate::curve::arc_cubic_rel_err`], which is twice
/// the exact maximum) from its ellipse; φ is read at the low end of what rounding allows (a larger sweep, a larger
/// bound), and `σ` is raised by what rounding can add to `a` and `b`. A quadratic raised to a cubic passes with φ = 0: its
/// bound is then only what rounding leaves. A chord too short for the test to tell gets the size of the region a piece's
/// cubic and arc both lie in (the arc stays inside the triangle of its chord and tangents, whose sides are at most the
/// arms over 0.55).
pub(super) fn piece_of_ellipse(
    p0: [f64; 2],
    c1: [f64; 2],
    c2: [f64; 2],
    p3: [f64; 2],
    r: f64,
) -> Option<f64> {
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let len = |a: [f64; 2]| a[0].hypot(a[1]);
    let chord = sub(p3, p0);
    let l = len(chord);
    // each control point off by `r`: the sum of the arms by 4r, the chord by 2r
    let slack = 4.0 * r + 1e-9;
    let (d0, d1) = (sub(c1, p0), sub(p3, c2));
    if l <= 8.0 * slack {
        return Some(l + 2.0 * len(d0).max(len(d1)) / 0.55 + slack);
    }
    let sum = [d0[0] + d1[0], d0[1] + d1[1]];
    let mu = (sum[0] * chord[0] + sum[1] * chord[1]) / (l * l);
    let off = (sum[0] * chord[1] - sum[1] * chord[0]).abs() / l;
    let dmu = (slack + mu.abs() * 2.0 * slack) / l;
    // the most a quarter turn can read over π/2 from kurbo's own pieces, as in [`as_arc`]
    let q_max = (std::f64::consts::FRAC_PI_2 * (1.0 + 1e-6) + MAX_TURN_SLACK) / 4.0;
    let mu_min = 2.0 / 3.0 * (1.0 - q_max.tan().powi(2));
    if off > 2.0 * slack || mu + dmu < mu_min || mu - dmu > 2.0 / 3.0 {
        return None;
    }
    // the sweep at the low end of μ, at most what a piece can have
    let q = (1.0 - 1.5 * (mu - dmu)).max(0.0).sqrt().atan().min(q_max);
    let e = crate::curve::arc_cubic_rel_err(4.0 * q);
    if e == 0.0 {
        return Some(0.0);
    }
    let (sh, k) = ((2.0 * q).sin(), 4.0 / 3.0 * q.tan());
    let a = [
        (d0[0] - d1[0]) / (2.0 * k * sh),
        (d0[1] - d1[1]) / (2.0 * k * sh),
    ];
    let b = [chord[0] / (2.0 * sh), chord[1] / (2.0 * sh)];
    // the largest singular value of [a b], raised by what rounding moves the columns
    let (s, det) = (
        a[0] * a[0] + a[1] * a[1] + b[0] * b[0] + b[1] * b[1],
        a[0] * b[1] - a[1] * b[0],
    );
    let sigma = ((s + (s * s - 4.0 * det * det).max(0.0).sqrt()) / 2.0).sqrt()
        + slack / (2.0 * k * sh)
        + slack / sh;
    Some(sigma * e)
}

/// The subpaths of `path` (in usvg's pixels, before `to`) as builders, in order: one for each MoveTo, closed by a Close.
pub(super) fn subpaths(path: &Path, to: &ToMm, src: Source) -> Vec<(Sub, bool)> {
    let mut out: Vec<(Sub, bool)> = Vec::new();
    let mut cur: Option<Sub> = None;
    let mut last = Point::zero();
    let mut first = Point::zero();
    let new = || Sub {
        b: Builder::default(),
        round: 0.0,
        model: 0.0,
    };
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                if let Some(s) = cur.take() {
                    out.push((s, false));
                }
                cur = Some(new());
                (last, first) = (p, p);
            }
            PathSegment::LineTo(p) => {
                let s = cur.get_or_insert_with(new);
                s.round = s.round.max(to.rounding(last).max(to.rounding(p)));
                s.b.push(to.ap(last), Seg::Line { to: to.ap(p) });
                last = p;
            }
            PathSegment::QuadTo(c, p) => {
                let s = cur.get_or_insert_with(new);
                let (p0, q, p3) = (to.ap(last), to.ap(c), to.ap(p));
                let r = [last, c, p]
                    .iter()
                    .map(|x| to.rounding(*x))
                    .fold(0.0, f64::max);
                s.round = s.round.max(r);
                let third = |a: [f64; 2], b: [f64; 2]| {
                    [
                        a[0] + 2.0 / 3.0 * (b[0] - a[0]),
                        a[1] + 2.0 / 3.0 * (b[1] - a[1]),
                    ]
                };
                s.b.push(
                    p0,
                    Seg::Cubic {
                        c1: third(p0, q),
                        c2: third(p3, q),
                        to: p3,
                    },
                );
                last = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let s = cur.get_or_insert_with(new);
                let r = [last, c1, c2, p]
                    .iter()
                    .map(|x| to.rounding(*x))
                    .fold(0.0, f64::max);
                let (p0, m1, m2, p3) = (to.ap(last), to.ap(c1), to.ap(c2), to.ap(p));
                let arc = src
                    .arcs
                    .then(|| as_arc(p0, m1, m2, p3, 4.0 * r + 1e-9))
                    .flatten();
                match arc {
                    Some((bulge, snap, tol)) => {
                        // the arc's ends are the rounded ones and its bulge comes from the start tangent: points off
                        // by `tol` move the arc by at most about 1.75·tol (the bulge's share is at most 0.75·tol for a
                        // quarter turn or less); the file meant the arc unless it has cubics of its own
                        s.round = s.round.max(2.0 * tol);
                        if src.cubics {
                            s.model = s.model.max(snap);
                        }
                        s.b.push(p0, Seg::Arc { to: p3, bulge });
                    }
                    None => {
                        s.round = s.round.max(r);
                        // in a file with arcs, a cubic that is a piece of an ellipse as kurbo cuts one may be usvg's:
                        // its own distance from that ellipse is the bound; any other cubic is the file's own
                        if let Some(e) = src
                            .arcs
                            .then(|| piece_of_ellipse(p0, m1, m2, p3, r))
                            .flatten()
                        {
                            // never more than kurbo's own tolerance, doubled, as the reader applied it
                            s.model = s.model.max(e.min(ARC_PX * PX_MM * to.stretch));
                        }
                        s.b.push(
                            p0,
                            Seg::Cubic {
                                c1: m1,
                                c2: m2,
                                to: p3,
                            },
                        );
                    }
                }
                last = p;
            }
            PathSegment::Close => {
                if let Some(s) = cur.take() {
                    out.push((s, true));
                }
                last = first;
            }
        }
    }
    if let Some(s) = cur.take() {
        out.push((s, false));
    }
    out
}

/// The exact circle (two half arcs, [`Contour::circle_of`]) of a closed contour whose arcs are one circle
/// ([`Contour::circle`]), and how far it can be from those arcs (mm): the largest distance of an arc's centre from the
/// circle's plus the difference of their radii.
pub(super) fn as_circle(c: &Contour) -> Option<(Contour, f64)> {
    let (centre, r) = c.circle()?;
    let off = c
        .segs
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match *s {
            Seg::Arc { to, bulge } => {
                let g = arc_geom(c.seg_from(i), to, bulge);
                Some(
                    (g.center[0] - centre[0]).hypot(g.center[1] - centre[1]) + (g.radius - r).abs(),
                )
            }
            _ => None,
        })
        .fold(0.0, f64::max);
    Some((Contour::circle_of(centre, r).ok()?, off))
}

/// The validated contour of a subpath, closed when `closed` (as its polyline was), with its bound `ce` and the part of
/// it that is more than rounding (what the import reports). [`CurveError::Empty`] when nothing drawable is left.
pub(super) fn finish(s: Sub, closed: bool) -> Result<(Contour, f64, f64), CurveError> {
    let (c, moved) = s.b.finish(closed)?;
    let approx = moved + s.model;
    Ok((c, approx + s.round, approx))
}
