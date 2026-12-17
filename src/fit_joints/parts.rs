//! Closed shapes grouped into parts, and the keys that find a part's segments again after it moved, turned or was copied.
//!
//! A part is an outer shape with the shapes inside it (holes, mortises), as slotfit builds them: shapes are nested by
//! containment, an even depth is a part's outline and an odd depth a hole of the part around it (a part inside a hole of
//! another is a part again). Parts and their holes are ordered top to bottom, then left to right.
use super::segments::{Contour, Segment};
use crate::fingerprint::Fp;
use crate::model::LoopData;

/// Parts are ordered by the centre Y of their bounding box rounded down to this (mm), highest first, then by min X.
const ROW_MM: f64 = 10.0;
/// Keys round end points to this (µm), as slotfit (0.01 mm).
const KEY_POINT_UM: i64 = 10;
/// Keys round the part's size to this (µm), as slotfit (0.1 mm).
const KEY_SIZE_UM: i64 = 100;
/// The point that tells whether a shape lies inside another is this far inside it (mm).
const INSIDE_NUDGE_MM: f64 = 1e-3;

/// An outer shape with its holes.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The outline first (counter-clockwise, material inside), then the holes in reading order.
    pub contours: Vec<Contour>,
    /// The quarter turns (0–3, counter-clockwise) that bring the part into its canonical frame for keys: more than one
    /// when the part looks the same turned.
    pub turns: Vec<u8>,
    /// The outline's lower-left corner and size (µm) after 0 to 3 quarter turns: what every key of the part starts from,
    /// kept so that a key does not read the whole outline again.
    frames: [Frame; 4],
}

/// A lower-left corner and a size (µm).
type Frame = ([i64; 2], [i64; 2]);

impl Part {
    pub fn outline(&self) -> &Contour {
        &self.contours[0]
    }
    /// Bounding box of the outline (µm).
    pub fn bbox(&self) -> [i64; 4] {
        self.contours[0].bbox()
    }
}

/// The parts of the closed shapes among `loops` (open paths and drill points are left out).
pub fn build(loops: &[LoopData], parallel_tolerance_deg: f64) -> Vec<Part> {
    let cs: Vec<Contour> = loops
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Contour::read(l, i, parallel_tolerance_deg))
        .collect();
    let polys: Vec<Vec<[f64; 2]>> = cs.iter().map(|c| c.points_mm()).collect();
    let boxes: Vec<[i64; 4]> = cs.iter().map(|c| c.bbox()).collect();
    // largest first, so each shape's parent is placed before it
    let mut order: Vec<usize> = (0..cs.len()).collect();
    order.sort_by(|&a, &b| cs[b].area_mm2.total_cmp(&cs[a].area_mm2).then(a.cmp(&b)));
    let mut parent: Vec<Option<usize>> = vec![None; cs.len()];
    let mut depth: Vec<usize> = vec![0; cs.len()];
    for (k, &i) in order.iter().enumerate() {
        let p = inside_point(&polys[i]);
        let mut best: Option<usize> = None;
        for &j in &order[..k] {
            let [x0, y0, x1, y1] = boxes[j];
            let [a0, b0, a1, b1] = boxes[i];
            if cs[j].area_mm2 <= cs[i].area_mm2 || a0 < x0 || b0 < y0 || a1 > x1 || b1 > y1 {
                continue;
            }
            if contains(&polys[j], p) && best.is_none_or(|b| cs[j].area_mm2 < cs[b].area_mm2) {
                best = Some(j);
            }
        }
        parent[i] = best;
        depth[i] = best.map_or(0, |b| depth[b] + 1);
    }
    let mut cs: Vec<Option<Contour>> = cs.into_iter().map(Some).collect();
    let mut parts: Vec<Part> = vec![];
    for &i in &order {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        let Some(outer) = cs[i].take() else { continue };
        let mut holes: Vec<Contour> = order
            .iter()
            .filter(|&&h| depth[h] % 2 == 1 && parent[h] == Some(i))
            .filter_map(|&h| cs[h].take())
            .map(|mut c| {
                c.hole = true;
                c
            })
            .collect();
        holes.sort_by(|a, b| reading_order(a.bbox(), b.bbox()).then(a.source.cmp(&b.source)));
        let mut contours = vec![outer];
        contours.extend(holes);
        let frames = [0u8, 1, 2, 3].map(|t| frame(&contours[0], t));
        let turns = canonical_turns(&contours, &frames);
        parts.push(Part {
            contours,
            turns,
            frames,
        });
    }
    parts.sort_by(|a, b| {
        reading_order(a.bbox(), b.bbox()).then(a.contours[0].source.cmp(&b.contours[0].source))
    });
    parts
}

/// Top to bottom (centre Y rounded down to `ROW_MM`, highest first), then left to right.
fn reading_order(a: [i64; 4], b: [i64; 4]) -> std::cmp::Ordering {
    let row = |q: [i64; 4]| {
        let cy = (q[1] + q[3]) as f64 / 2.0 / crate::shapes::S;
        (cy / ROW_MM + 1e-9).floor() as i64
    };
    row(b).cmp(&row(a)).then(a[0].cmp(&b[0]))
}

/// A point just inside a counter-clockwise polygon: the middle of its longest edge, nudged to the inside (the left).
fn inside_point(v: &[[f64; 2]]) -> [f64; 2] {
    let n = v.len();
    let k = (0..n)
        .max_by(|&a, &b| {
            let la = (v[(a + 1) % n][0] - v[a][0]).hypot(v[(a + 1) % n][1] - v[a][1]);
            let lb = (v[(b + 1) % n][0] - v[b][0]).hypot(v[(b + 1) % n][1] - v[b][1]);
            la.total_cmp(&lb).then(b.cmp(&a))
        })
        .unwrap_or(0);
    let (a, b) = (v[k], v[(k + 1) % n]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-12);
    [
        (a[0] + b[0]) / 2.0 - dy / l * INSIDE_NUDGE_MM,
        (a[1] + b[1]) / 2.0 + dx / l * INSIDE_NUDGE_MM,
    ]
}

/// Even-odd point in polygon.
fn contains(v: &[[f64; 2]], p: [f64; 2]) -> bool {
    let n = v.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// A point turned `turns` quarter turns counter-clockwise about the origin. Exact: the points are integers.
fn turned(p: [i64; 2], turns: u8) -> [i64; 2] {
    match turns % 4 {
        0 => p,
        1 => [-p[1], p[0]],
        2 => [-p[0], -p[1]],
        _ => [p[1], -p[0]],
    }
}

/// Rounds a non-negative µm value to a step, halves up.
fn round_to(v: i64, step: i64) -> i64 {
    (v + step / 2).div_euclid(step)
}

/// The outline's lower-left corner and size (µm) after `turns` quarter turns.
fn frame(outline: &Contour, turns: u8) -> Frame {
    let pts: Vec<[i64; 2]> = outline.pts.iter().map(|p| turned(*p, turns)).collect();
    let [x0, y0, x1, y1] = super::segments::bbox(&pts);
    ([x0, y0], [x1 - x0, y1 - y0])
}

/// Points turned and taken relative to the lower-left corner, rounded for keys, sorted.
fn key_points(pts: &[[i64; 2]], turns: u8, ll: [i64; 2]) -> Vec<[i64; 2]> {
    let mut v: Vec<[i64; 2]> = pts
        .iter()
        .map(|p| {
            let q = turned(*p, turns);
            [
                round_to(q[0] - ll[0], KEY_POINT_UM),
                round_to(q[1] - ll[1], KEY_POINT_UM),
            ]
        })
        .collect();
    v.sort_unstable();
    v
}

/// The quarter turns whose view of the part (size and every point, rounded as for keys) is the smallest. A turned copy of
/// the part has the same views, in another order, so its canonical frame is the same.
fn canonical_turns(contours: &[Contour], frames: &[Frame; 4]) -> Vec<u8> {
    let all: Vec<[i64; 2]> = contours
        .iter()
        .flat_map(|c| c.pts.iter().copied())
        .collect();
    let views: Vec<([i64; 2], Vec<[i64; 2]>)> = (0..4u8)
        .map(|t| {
            let (ll, size) = frames[t as usize];
            let size = [
                round_to(size[0], KEY_SIZE_UM),
                round_to(size[1], KEY_SIZE_UM),
            ];
            (size, key_points(&all, t, ll))
        })
        .collect();
    let Some(best) = views.iter().min() else {
        return vec![0];
    };
    (0..4u8).filter(|&t| &views[t as usize] == best).collect()
}

/// A stable key for something on a part: a hash of `kind`, the part's size and the given points (µm), all in the part's
/// canonical frame, relative to its lower-left corner and rounded (as slotfit's keys, §5.6). The same thing on a moved,
/// turned (by quarter turns) or copied part has the same key. When the part looks the same turned, the smallest key of
/// those turns is used, so things that a symmetry swaps share a key, as identical parts do.
pub fn key(part: &Part, kind: &str, points: &[[i64; 2]]) -> u64 {
    key_in(&part.turns, |t| part.frames[(t % 4) as usize], kind, points)
}

/// [`key`] with the frames read from the outline on every call, as it was before they were kept: the tests compare.
#[cfg(test)]
pub(crate) fn key_from_outline(part: &Part, kind: &str, points: &[[i64; 2]]) -> u64 {
    key_in(&part.turns, |t| frame(part.outline(), t), kind, points)
}

fn key_in(turns: &[u8], frame_of: impl Fn(u8) -> Frame, kind: &str, points: &[[i64; 2]]) -> u64 {
    turns
        .iter()
        .map(|&t| {
            let (ll, size) = frame_of(t);
            let mut f = Fp::default();
            f.bytes(kind.as_bytes());
            f.u64(round_to(size[0], KEY_SIZE_UM) as u64);
            f.u64(round_to(size[1], KEY_SIZE_UM) as u64);
            let pts = key_points(points, t, ll);
            f.u64(pts.len() as u64);
            for p in pts {
                f.u64(p[0] as u64);
                f.u64(p[1] as u64);
            }
            f.finish()
        })
        .min()
        .unwrap_or(0)
}

/// The key of one segment (kind `edge`, its two end points). A rigid run all the way round (a round hole) has no ends of
/// its own, only the canonical start, which a turn moves: it is keyed by all its points.
pub fn segment_key(part: &Part, contour: &Contour, seg: &Segment) -> u64 {
    if seg.edges >= contour.pts.len() {
        key(part, "edge", &contour.pts)
    } else {
        key(part, "edge", &contour.ends(seg))
    }
}

/// The key of a whole part: its size and every point of its shapes. Identical parts share it, however they stand.
pub fn part_key(part: &Part) -> u64 {
    let all: Vec<[i64; 2]> = part
        .contours
        .iter()
        .flat_map(|c| c.pts.iter().copied())
        .collect();
    key(part, "part", &all)
}
