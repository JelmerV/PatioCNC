//! Candidate measures (slotfit §5.2, step 1): the gap and step measures of every part.
//!
//! A thickness feature is a place where another sheet passes through or sits in this one, which shows in two ways: a gap
//! (two facing parallel walls about a thickness apart: a slot, a mortise) and a step (an edge that steps in or out by about
//! a thickness: fingers, tabs, notches). U patterns on the outline give both; closed rectangles and stadiums inside a part
//! give gaps.
use super::parts::Part;
use super::segments::{cross, dot, sub, unit, Contour, Segment, SegmentId, P};
use super::Settings;

/// Which way a measure was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MeasureKind {
    /// The width of an opening another sheet goes into.
    Gap,
    /// The depth through which another sheet's thickness passes.
    Step,
}

/// One candidate measure.
#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub value_mm: f64,
    pub kind: MeasureKind,
    /// Index of the part in the analysed parts.
    pub part: usize,
    /// Index of the contour in the part (0 = the outline).
    pub contour: usize,
    /// Index of the segment it was taken at: the first wall of a U, or 0 for a closed shape.
    pub segment: usize,
    /// That segment's id.
    pub id: SegmentId,
}

/// Cyclic access to a contour's segments, with turns seen from the material: the material is on the left of an outline
/// (walked counter-clockwise) and on the right of a hole, so a hole's turns and sweeps change sign. A left turn is then a
/// convex corner of the material and a right turn a concave one.
pub(crate) struct Ring<'a> {
    pub c: &'a Contour,
    pub n: usize,
    side: f64,
    tol_rad: f64,
}

impl<'a> Ring<'a> {
    pub fn new(c: &'a Contour, parallel_tolerance_deg: f64) -> Ring<'a> {
        Ring {
            c,
            n: c.segs.len(),
            side: if c.hole { -1.0 } else { 1.0 },
            tol_rad: parallel_tolerance_deg.to_radians(),
        }
    }
    pub fn i(&self, k: isize) -> usize {
        k.rem_euclid(self.n as isize) as usize
    }
    pub fn seg(&self, k: isize) -> &'a Segment {
        &self.c.segs[self.i(k)]
    }
    pub fn is_line(&self, k: isize) -> bool {
        self.seg(k).is_line()
    }
    pub fn d(&self, k: isize) -> P {
        self.seg(k).dir()
    }
    /// +1 convex, -1 concave, 0 straight (within the parallel tolerance) at the vertex between segments k and k + 1.
    pub fn turn(&self, k: isize) -> i32 {
        let (a, b) = (self.seg(k).end_dir, self.seg(k + 1).start_dir);
        let c = cross(a, b);
        if c.abs().atan2(dot(a, b)) <= self.tol_rad {
            0
        } else if c * self.side > 0.0 {
            1
        } else {
            -1
        }
    }
    /// The sweep of a rigid run seen from the material (positive = convex).
    pub fn sweep(&self, k: isize) -> f64 {
        self.seg(k).sweep_rad * self.side
    }
}

/// Unsigned angle between two unit directions (radians).
fn angle_between(a: P, b: P) -> f64 {
    cross(a, b).abs().atan2(dot(a, b))
}

/// Opposite directions within the tolerance.
pub(crate) fn antiparallel(a: P, b: P, tol_deg: f64) -> bool {
    dot(a, b) < 0.0 && angle_between(a, [-b[0], -b[1]]) <= tol_deg.to_radians()
}

/// Distance between the (parallel) lines of two segments, from t's midpoint to s's line.
pub(crate) fn line_distance(s: &Segment, t: &Segment) -> f64 {
    cross(s.dir(), sub(t.midpoint(), s.a)).abs()
}

/// Two antiparallel walls joined by a middle (one segment, or three with a short chamfer at each end).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct U {
    /// Index of the first wall.
    pub first: usize,
    /// Index of the second wall.
    pub last: usize,
    pub width: f64,
    /// The shorter wall.
    pub depth: f64,
    /// A notch into the material (else a protrusion).
    pub concave: bool,
}

/// The concave U (notch) and convex U (protrusion) patterns of a contour.
pub(crate) fn u_patterns(ring: &Ring, s: &Settings) -> Vec<U> {
    let mut out = vec![];
    let n = ring.n as isize;
    if n < 3 {
        return out;
    }
    for mid in 0..n {
        for span in [1isize, 3] {
            let (a, b) = (mid - 1, mid + span);
            if span == 3
                && (n < 5
                    || [0, 2]
                        .iter()
                        .any(|&k| ring.seg(mid + k).length_mm > s.lead_in_max_mm))
            {
                continue;
            }
            if b - a >= n {
                continue;
            }
            if !(ring.is_line(a) && ring.is_line(b))
                || !antiparallel(ring.d(a), ring.d(b), s.parallel_tolerance_deg)
            {
                continue;
            }
            let turns: Vec<i32> = (a..b).map(|k| ring.turn(k)).collect();
            let sweeps: Vec<f64> = (a + 1..b)
                .filter(|&k| !ring.is_line(k))
                .map(|k| ring.sweep(k))
                .collect();
            let concave = if turns.iter().all(|&t| t <= 0)
                && sweeps.iter().all(|&w| w < 0.0)
                && (turns.iter().any(|&t| t < 0) || !sweeps.is_empty())
            {
                true
            } else if turns.iter().all(|&t| t >= 0)
                && sweeps.iter().all(|&w| w > 0.0)
                && (turns.iter().any(|&t| t > 0) || !sweeps.is_empty())
            {
                false
            } else {
                continue;
            };
            let (sa, sb) = (ring.seg(a), ring.seg(b));
            out.push(U {
                first: ring.i(a),
                last: ring.i(b),
                width: line_distance(sa, sb),
                depth: sa.length_mm.min(sb.length_mm),
                concave,
            });
        }
    }
    out
}

/// The U patterns that are open at their mouth. In a hole, two concave Us on the same pair of walls, one at each end, are
/// the two ends of one closed long hole (a rectangle with rounded corners, say): not a slot, which opens onto an edge, and
/// not one of the closed shapes read as mortises either ([`closed_shape`]), so it gives no measure and no feature.
pub(crate) fn open_u_patterns(ring: &Ring, s: &Settings) -> Vec<U> {
    let us = u_patterns(ring, s);
    if !ring.c.hole {
        return us;
    }
    let closed = |u: &U| {
        u.concave
            && us
                .iter()
                .any(|v| v.concave && v.first == u.last && v.last == u.first)
    };
    us.iter().filter(|u| !closed(u)).copied().collect()
}

/// A protrusion stands on an edge line: the segments beyond both walls run the same way as its middle.
fn on_base_line(ring: &Ring, u: &U) -> bool {
    let (a, b) = (u.first as isize, u.last as isize);
    if !(ring.is_line(a - 1) && ring.is_line(b + 1)) {
        return false;
    }
    let chord = unit(sub(ring.seg(b - 1).b, ring.seg(a + 1).a));
    dot(ring.d(a - 1), chord) > 0.5 && dot(ring.d(b + 1), chord) > 0.5
}

/// A closed rectangle or stadium: its short side (the stadium's width), its long side, the indices of its long walls and of
/// its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClosedShape {
    pub width: f64,
    pub long: f64,
    pub walls: [usize; 2],
    pub ends: [usize; 2],
}

/// The rectangle or stadium a contour is, if it is one.
pub(crate) fn closed_shape(c: &Contour, s: &Settings) -> Option<ClosedShape> {
    let segs = &c.segs;
    if segs.len() != 4 {
        return None;
    }
    let tol = s.parallel_tolerance_deg;
    let ring = Ring::new(c, tol);
    if segs.iter().all(|g| g.is_line()) {
        if antiparallel(ring.d(0), ring.d(2), tol) && antiparallel(ring.d(1), ring.d(3), tol) {
            let w02 = line_distance(&segs[0], &segs[2]);
            let w13 = line_distance(&segs[1], &segs[3]);
            // sides 0 and 2 are w02 apart: when that is the short way they are the long walls
            return Some(if w02 <= w13 {
                ClosedShape {
                    width: w02,
                    long: w13,
                    walls: [0, 2],
                    ends: [1, 3],
                }
            } else {
                ClosedShape {
                    width: w13,
                    long: w02,
                    walls: [1, 3],
                    ends: [0, 2],
                }
            });
        }
        return None;
    }
    let lines: Vec<usize> = (0..4).filter(|&k| segs[k].is_line()).collect();
    let arcs: Vec<usize> = (0..4).filter(|&k| !segs[k].is_line()).collect();
    if lines.len() == 2
        && lines[1] - lines[0] == 2
        && antiparallel(ring.d(lines[0] as isize), ring.d(lines[1] as isize), tol)
    {
        let width = line_distance(&segs[lines[0]], &segs[lines[1]]);
        let long = segs[lines[0]].length_mm.max(segs[lines[1]].length_mm) + width;
        return Some(ClosedShape {
            width,
            long,
            walls: [lines[0], lines[1]],
            ends: [arcs[0], arcs[1]],
        });
    }
    None
}

/// Every gap and step measure of every part, from `thickness_min_mm` to `thickness_max_mm`.
///
/// A U's width is a gap measure when the U is at least as deep as it is wide (a slot), and its depth a step measure when it
/// is no deeper than wide (an edge step). A convex U's width is never a measure, and its depth is none when a wall is
/// shared with a slot (material standing between two slots) or when it does not stand on an edge line (a whole part end).
pub fn collect(parts: &[Part], s: &Settings) -> Vec<Measure> {
    let mut out = vec![];
    for (pi, part) in parts.iter().enumerate() {
        for (ci, c) in part.contours.iter().enumerate() {
            let mut push = |value_mm: f64, kind: MeasureKind, segment: usize| {
                if (s.thickness_min_mm..=s.thickness_max_mm).contains(&value_mm) {
                    out.push(Measure {
                        value_mm,
                        kind,
                        part: pi,
                        contour: ci,
                        segment,
                        id: c.segs[segment].id,
                    });
                }
            };
            if ci > 0 {
                if let Some(shape) = closed_shape(c, s) {
                    push(shape.width, MeasureKind::Gap, 0);
                    continue;
                }
            }
            let ring = Ring::new(c, s.parallel_tolerance_deg);
            let us = open_u_patterns(&ring, s);
            let slot_walls: Vec<usize> = us
                .iter()
                .filter(|u| u.concave && u.depth > u.width)
                .flat_map(|u| [u.first, u.last])
                .collect();
            for u in &us {
                if u.concave {
                    if u.depth >= u.width {
                        push(u.width, MeasureKind::Gap, u.first);
                    }
                    if u.depth <= u.width {
                        push(u.depth, MeasureKind::Step, u.first);
                    }
                } else if u.depth <= u.width
                    && !slot_walls.contains(&u.first)
                    && !slot_walls.contains(&u.last)
                    && on_base_line(&ring, u)
                {
                    push(u.depth, MeasureKind::Step, u.first);
                }
            }
        }
    }
    out
}
