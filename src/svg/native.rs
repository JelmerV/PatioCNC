//! CV2c: SVG paths as native contours, for the curve-keeping import (opt-in until CV4b). usvg resolves the file (units,
//! styles, `use`, transforms, text to outlines) and hands over lines, quadratics and cubics in f32 pixels; it has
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
//!   usvg approximated: the shape's bound then includes kurbo's tolerance, doubled (kurbo says its count of pieces may
//!   slightly underestimate the error), times the transform's largest stretch. usvg applies that tolerance in the
//!   path's own units, before the viewBox and outer transforms, so on a page whose user unit is a millimetre the bound is
//!   0.2 mm.
//!
//! A file without arcs keeps every curve exactly as written, up to f32 rounding. The bound sums what joining moves
//! (in [`Builder`]) and the largest error of any one segment (rounding, arc snap, usvg's approximation): the segments
//! are disjoint pieces of the shape, so a point is off by its own segment's error plus the moves.
use crate::curve::{Builder, Contour, CurveError, Seg};
use usvg::tiny_skia_path::{Path, PathSegment, Point, Transform};

use super::PX_MM;

/// kurbo's arc tolerance in usvg (the path's own units, before its transform), doubled.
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
    pub(super) fn scan(data: &[u8]) -> Sources {
        let unknown = Sources {
            all: UNKNOWN,
            by_id: Default::default(),
        };
        let Ok(text) = std::str::from_utf8(data) else {
            // unreadable as text here (usvg may still read it): assume the worst
            return unknown;
        };
        let Ok(doc) = usvg::roxmltree::Document::parse_with_options(
            text,
            usvg::roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        ) else {
            return unknown;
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
    /// The largest error of any one segment beyond rounding: an arc snapped from a cubic the file may have meant (mm).
    model: f64,
    /// Some cubic stayed a cubic in a file with arcs.
    unsure: bool,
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
        unsure: false,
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
                        s.unsure |= src.arcs;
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

/// The validated contour of a subpath, closed when `closed` (as its polyline was), with its bound `ce` and the part of
/// it that is more than rounding (what the import reports). [`CurveError::Empty`] when nothing drawable is left.
pub(super) fn finish(s: Sub, closed: bool, to: &ToMm) -> Result<(Contour, f64, f64), CurveError> {
    let unsure = if s.unsure {
        ARC_PX * PX_MM * to.stretch
    } else {
        0.0
    };
    let (c, moved) = s.b.finish(closed)?;
    let approx = moved + s.model + unsure;
    Ok((c, approx + s.round, approx))
}
