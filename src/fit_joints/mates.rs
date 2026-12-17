//! Confidence and mates (slotfit §5.7).
//!
//! **Mates** join features of one thickness group on different parts: two slots that cross (a cross-lap), a tab edge and
//! the row of mortises its tabs go into, two finger edges that close into each other, a tab and the notch it stands in
//! (not in slotfit, which has no such pairing: a box with one tab an edge would have no joints). They are recorded only
//! when the match is unambiguous. slotfit asks that each of the two features has exactly one candidate, the other; designs made of
//! identical copies (the two ends of a box, the strips of an egg-crate) then never get a mate, since every copy is a
//! candidate. Here the candidates of a feature form a group with those of its partners, and a group is unambiguous when
//! it splits into two sides where every feature of one side is a candidate of every feature of the other (on another
//! part): whichever copy goes where, each feature of the smaller side meets one of the other side, so the whole group
//! is one joint and each feature is mated with every feature of the other side. The sides need not be of equal size:
//! with part of a design selected (six of the seven strips of an egg-crate) some features of the larger side stay
//! open, and they are joints of that design all the same, so they must not start switched off. A pair with one candidate each is the smallest
//! such group. A candidate on a copy of the feature's own part (same size and segment counts) is only taken when the
//! feature has no candidate on another kind of part: the strips of an egg-crate cross the other strips, not each other.
//!
//! **Confidence** is slotfit's sum: how close the measure is to its group, square walls, an open slot or a regular finger
//! pitch, a mate, at most 1; times 0.4 for a short wall or a slot or mortise in a tiny part (slotfit applies the penalty
//! to the unclamped sum, so a penalised feature with every bonus lands on the 0.5 threshold and is on). Existing corner
//! reliefs and position links (slotfit's other bonuses) are not detected here. A feature without a mate starts switched
//! off whatever its confidence (the maintainer's decision, 2026-12-17; slotfit goes by confidence alone).
use super::detect::runs::{canonical_dir, tabs_fit_row, ROW_TOL_MM};
use super::detect::{parallel, Draft, FeatureKind};
use super::measures::Ring;
use super::parts::Part;
use super::segments::{cross, dot, mm, sub, P};
use super::thickness::ThicknessGroup;
use super::Settings;
use std::collections::{BTreeSet, VecDeque};

/// Cross-lap slots have equal widths within this (mm).
const SLOT_WIDTH_TOL_MM: f64 = 0.05;
/// The depths of cross-lap slots add up to the height of each part along its slot within this (mm).
const SLOT_DEPTH_TOL_MM: f64 = 0.5;
/// The steps of mated finger edges coincide within this (mm).
const FINGER_TOL_MM: f64 = 0.2;
/// Copies of a part: sizes within this (mm) and areas within this share.
const TWIN_SIZE_MM: f64 = 0.2;
const TWIN_AREA: f64 = 0.01;

const BASE: f64 = 0.5;
const MEASURE_WEIGHT: f64 = 0.3;
const SQUARE_BONUS: f64 = 0.15;
const SQUARE_DEG: f64 = 0.1;
const OPEN_OR_REGULAR_BONUS: f64 = 0.10;
const REGULAR_PITCH_MM: f64 = 0.05;
const MATE_BONUS: f64 = 0.20;
const PENALTY: f64 = 0.4;
const SMALL_PART: f64 = 3.0;

/// How two sides of a joint meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MateKind {
    /// Slots that cross, each taking the other part.
    CrossLap,
    /// A tab edge (side 0) and the mortises of the rows its tabs go into (side 1).
    TabRow,
    /// Finger edges that close into each other.
    Fingers,
    /// A tab (or a tab edge) and the notch it stands in, on the edge of another part: the corner joints of a box whose
    /// edges hold too few fingers for a finger edge.
    TabNotch,
}

/// A joint: every feature of one side mates with every feature of the other side on another part.
#[derive(Clone, Debug, PartialEq)]
pub struct Mate {
    pub kind: MateKind,
    /// Indices into the features, sorted; side 0 holds the first feature of the joint.
    pub sides: [Vec<usize>; 2],
}

/// Unsigned angle between two unit directions (radians).
fn angle(a: P, b: P) -> f64 {
    cross(a, b).abs().atan2(dot(a, b))
}

/// What tells copies of one part: the numbers of segments of its shapes, its size either way round and its area.
struct Likeness {
    segs: Vec<usize>,
    dims: [f64; 2],
    area: f64,
}

impl Likeness {
    fn of(p: &Part) -> Likeness {
        let [x0, y0, x1, y1] = p.bbox();
        let (w, h) = (mm([x1 - x0, 0])[0], mm([y1 - y0, 0])[0]);
        Likeness {
            segs: p.contours.iter().map(|c| c.segs.len()).collect(),
            dims: [w.min(h), w.max(h)],
            area: p.outline().area_mm2,
        }
    }

    /// Copies of one part (within the drawing's noise): the same shapes with the same numbers of segments, the same
    /// size either way round, about the same area.
    fn twins(&self, q: &Likeness) -> bool {
        self.segs == q.segs
            && (self.dims[0] - q.dims[0]).abs() <= TWIN_SIZE_MM
            && (self.dims[1] - q.dims[1]).abs() <= TWIN_SIZE_MM
            && (self.area - q.area).abs() <= TWIN_AREA * self.area.max(q.area)
    }
}

/// The joints among candidate pairs of nodes (each node on part `part_of[node]`): the groups that split into two
/// sides, every node a candidate of every node of the other side on another part. Candidates between copies of one part
/// are dropped when either node has a candidate on another kind of part.
fn joints(part_of: &[usize], pairs: &[(usize, usize)], parts: &[Part]) -> Vec<[Vec<usize>; 2]> {
    let n = part_of.len();
    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for &(a, b) in pairs {
        adj[a].insert(b);
        adj[b].insert(a);
    }
    // read once per node: the candidates of a design of copies are many, and each pair is asked twice
    let like: Vec<Likeness> = part_of.iter().map(|&p| Likeness::of(&parts[p])).collect();
    let twin = |a: usize, b: usize| like[a].twins(&like[b]);
    let other: Vec<bool> = (0..n)
        .map(|a| adj[a].iter().any(|&b| !twin(a, b)))
        .collect();
    let kept: Vec<BTreeSet<usize>> = (0..n)
        .map(|a| {
            adj[a]
                .iter()
                .copied()
                .filter(|&b| !twin(a, b) || (!other[a] && !other[b]))
                .collect()
        })
        .collect();
    let mut side: Vec<Option<usize>> = vec![None; n];
    let mut out = vec![];
    for start in 0..n {
        if side[start].is_some() || kept[start].is_empty() {
            continue;
        }
        side[start] = Some(0);
        let mut queue = VecDeque::from([start]);
        let mut sides: [Vec<usize>; 2] = [vec![], vec![]];
        let mut two_sided = true;
        while let Some(u) = queue.pop_front() {
            let su = side[u].unwrap_or(0);
            sides[su].push(u);
            for &v in &kept[u] {
                match side[v] {
                    None => {
                        side[v] = Some(1 - su);
                        queue.push_back(v);
                    }
                    Some(sv) if sv == su => two_sided = false,
                    _ => {}
                }
            }
        }
        sides[0].sort_unstable();
        sides[1].sort_unstable();
        let complete = sides[0].iter().all(|&a| {
            sides[1]
                .iter()
                .all(|&b| part_of[a] == part_of[b] || kept[a].contains(&b))
        });
        // sides of unequal size are a joint too: part of a design was selected (six of the seven strips of an
        // egg-crate), and the features of the larger side that stay open are still joints of that design
        if two_sided && !sides[1].is_empty() && complete {
            out.push(sides);
        }
    }
    out
}

/// The extent (mm) of a part's outline along a direction.
fn extent_along(part: &Part, d: P) -> f64 {
    let v: Vec<f64> = part.outline().pts.iter().map(|p| dot(mm(*p), d)).collect();
    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    hi - lo
}

fn ring<'a>(parts: &'a [Part], f: &Draft, s: &Settings) -> Ring<'a> {
    Ring::new(&parts[f.part].contours[f.contour], s.parallel_tolerance_deg)
}

/// Cross-laps: slots of equal width whose depths add up to the height of both parts along their slots.
fn cross_laps(parts: &[Part], fs: &[Draft]) -> Vec<Mate> {
    let ids: Vec<usize> = (0..fs.len())
        .filter(|&i| fs[i].kind == FeatureKind::Slot)
        .collect();
    let extent: Vec<f64> = ids
        .iter()
        .map(|&i| extent_along(&parts[fs[i].part], fs[i].axis.direction))
        .collect();
    let mut pairs = vec![];
    for (x, &i) in ids.iter().enumerate() {
        for (y, &j) in ids.iter().enumerate().skip(x + 1) {
            let (a, b) = (&fs[i], &fs[j]);
            let total = a.length_mm + b.length_mm;
            if a.part != b.part
                && a.group == b.group
                && (a.measure_mm - b.measure_mm).abs() <= SLOT_WIDTH_TOL_MM
                && (total - extent[x]).abs() <= SLOT_DEPTH_TOL_MM
                && (total - extent[y]).abs() <= SLOT_DEPTH_TOL_MM
            {
                pairs.push((x, y));
            }
        }
    }
    let part_of: Vec<usize> = ids.iter().map(|&i| fs[i].part).collect();
    joints(&part_of, &pairs, parts)
        .into_iter()
        .map(|[a, b]| Mate {
            kind: MateKind::CrossLap,
            sides: [
                a.iter().map(|&x| ids[x]).collect(),
                b.iter().map(|&x| ids[x]).collect(),
            ],
        })
        .collect()
}

/// A row of detected mortises of one part and group.
struct MortiseRow {
    part: usize,
    group: usize,
    /// The mortises (feature indices), and their centres along the row and lengths, in order along the row.
    members: Vec<usize>,
    centres: Vec<f64>,
    lengths: Vec<f64>,
}

/// The rows of the detected mortises: parallel, centres on one line along their walls.
fn mortise_rows(parts: &[Part], fs: &[Draft], s: &Settings) -> Vec<MortiseRow> {
    let ms: Vec<usize> = (0..fs.len())
        .filter(|&i| fs[i].kind == FeatureKind::Mortise)
        .collect();
    let centre = |i: usize| {
        let [x0, y0, x1, y1] = parts[fs[i].part].contours[fs[i].contour].bbox();
        mm([(x0 + x1) / 2, (y0 + y1) / 2])
    };
    let mut used = vec![false; ms.len()];
    let mut rows = vec![];
    for x in 0..ms.len() {
        if used[x] {
            continue;
        }
        let a = &fs[ms[x]];
        let (ca, da) = (centre(ms[x]), canonical_dir(a.axis.direction));
        let mut members: Vec<usize> = vec![];
        for y in x..ms.len() {
            let b = &fs[ms[y]];
            let db = canonical_dir(b.axis.direction);
            if !used[y]
                && b.part == a.part
                && b.group == a.group
                && parallel(da, db, s.parallel_tolerance_deg)
                && cross(sub(centre(ms[y]), ca), da).abs() <= ROW_TOL_MM
            {
                used[y] = true;
                members.push(ms[y]);
            }
        }
        let mut pos: Vec<(f64, f64, usize)> = members
            .iter()
            .map(|&m| (dot(centre(m), da), fs[m].length_mm, m))
            .collect();
        pos.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.2.cmp(&q.2)));
        rows.push(MortiseRow {
            part: a.part,
            group: a.group,
            members: pos.iter().map(|p| p.2).collect(),
            centres: pos.iter().map(|p| p.0).collect(),
            lengths: pos.iter().map(|p| p.1).collect(),
        });
    }
    rows
}

/// Tab edges and rows of mortises in another part that their tabs fit (count, widths and spacing within 0.2 mm).
fn tab_rows(parts: &[Part], fs: &[Draft], s: &Settings) -> Vec<Mate> {
    let tabs: Vec<usize> = (0..fs.len())
        .filter(|&i| fs[i].kind == FeatureKind::Tab && !fs[i].roles.outer.is_empty())
        .collect();
    let rows = mortise_rows(parts, fs, s);
    let mut pairs = vec![];
    for (x, &t) in tabs.iter().enumerate() {
        let f = &fs[t];
        let r = ring(parts, f, s);
        let d = r.d(f.roles.outer[0] as isize);
        let mut centres: Vec<f64> = f
            .roles
            .outer
            .iter()
            .map(|&k| dot(r.seg(k as isize).midpoint(), d))
            .collect();
        centres.sort_by(f64::total_cmp);
        let widths: Vec<f64> = f
            .roles
            .outer
            .iter()
            .map(|&k| r.seg(k as isize).length_mm)
            .collect();
        for (y, row) in rows.iter().enumerate() {
            if row.part != f.part
                && row.group == f.group
                && tabs_fit_row(&centres, &widths, &row.centres, &row.lengths)
            {
                pairs.push((x, tabs.len() + y));
            }
        }
    }
    let part_of: Vec<usize> = tabs
        .iter()
        .map(|&t| fs[t].part)
        .chain(rows.iter().map(|r| r.part))
        .collect();
    let members = |nodes: &[usize]| {
        let mut v: Vec<usize> = nodes
            .iter()
            .flat_map(|&x| match x.checked_sub(tabs.len()) {
                Some(r) => rows[r].members.clone(),
                None => vec![tabs[x]],
            })
            .collect();
        v.sort_unstable();
        v
    };
    joints(&part_of, &pairs, parts)
        .into_iter()
        .map(|[a, b]| Mate {
            kind: MateKind::TabRow,
            sides: [members(&a), members(&b)],
        })
        .collect()
}

/// A finger edge read along its edge: the positions of its steps from the middle of the edge, and which pieces between
/// and beyond them are fingers.
fn finger_signature(parts: &[Part], f: &Draft, s: &Settings) -> (Vec<f64>, Vec<bool>) {
    let r = ring(parts, f, s);
    let Some(&o) = f.roles.outer.first() else {
        return (vec![], vec![]);
    };
    let d = r.d(o as isize);
    let at = |p: P| dot(p, d);
    let mut pieces: Vec<usize> = f
        .roles
        .outer
        .iter()
        .chain(&f.roles.inner)
        .copied()
        .collect();
    pieces.sort_by(|&a, &b| {
        at(r.seg(a as isize).midpoint()).total_cmp(&at(r.seg(b as isize).midpoint()))
    });
    let ends: Vec<f64> = pieces
        .iter()
        .flat_map(|&k| [at(r.seg(k as isize).a), at(r.seg(k as isize).b)])
        .collect();
    let lo = ends.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mid = (lo + hi) / 2.0;
    let mut steps: Vec<f64> = f
        .roles
        .connectors
        .iter()
        .map(|&k| at(r.seg(k as isize).midpoint()) - mid)
        .collect();
    steps.sort_by(f64::total_cmp);
    let fingers = pieces.iter().map(|k| f.roles.outer.contains(k)).collect();
    (steps, fingers)
}

/// Edges that close into each other among the features `ids`: their steps coincide (from the middle of each edge, read
/// the same way or the other way round) and each raised piece of one stands where the other has a lowered one. `pair`
/// says which kinds may meet.
fn closing(
    parts: &[Part],
    fs: &[Draft],
    s: &Settings,
    ids: &[usize],
    pair: impl Fn(FeatureKind, FeatureKind) -> bool,
    kind: MateKind,
) -> Vec<Mate> {
    let sigs: Vec<(Vec<f64>, Vec<bool>)> = ids
        .iter()
        .map(|&i| finger_signature(parts, &fs[i], s))
        .collect();
    let mut pairs = vec![];
    for x in 0..ids.len() {
        for y in x + 1..ids.len() {
            let (a, b) = (&fs[ids[x]], &fs[ids[y]]);
            let ((sa, pa), (sb, pb)) = (&sigs[x], &sigs[y]);
            if a.part == b.part
                || a.group != b.group
                || !pair(a.kind, b.kind)
                || sa.len() != sb.len()
                || pa.len() != pb.len()
            {
                continue;
            }
            let same = sa
                .iter()
                .zip(sb)
                .all(|(p, q)| (p - q).abs() <= FINGER_TOL_MM)
                && pa.iter().zip(pb).all(|(p, q)| p != q);
            let reversed = sa
                .iter()
                .zip(sb.iter().rev())
                .all(|(p, q)| (p + q).abs() <= FINGER_TOL_MM)
                && pa.iter().zip(pb.iter().rev()).all(|(p, q)| p != q);
            if same || reversed {
                pairs.push((x, y));
            }
        }
    }
    let part_of: Vec<usize> = ids.iter().map(|&i| fs[i].part).collect();
    joints(&part_of, &pairs, parts)
        .into_iter()
        .map(|[a, b]| Mate {
            kind,
            sides: [
                a.iter().map(|&x| ids[x]).collect(),
                b.iter().map(|&x| ids[x]).collect(),
            ],
        })
        .collect()
}

/// Finger edges that close into each other.
fn fingers(parts: &[Part], fs: &[Draft], s: &Settings) -> Vec<Mate> {
    let ids: Vec<usize> = (0..fs.len())
        .filter(|&i| fs[i].kind == FeatureKind::FingerEdge)
        .collect();
    closing(parts, fs, s, &ids, |_, _| true, MateKind::Fingers)
}

/// Tabs and the notches they stand in: an edge with a tab and an edge of another part with a notch where the tab is, as
/// finger edges close, one a tab and the other a notch.
fn tab_notches(parts: &[Part], fs: &[Draft], s: &Settings) -> Vec<Mate> {
    let ids: Vec<usize> = (0..fs.len())
        .filter(|&i| matches!(fs[i].kind, FeatureKind::Tab | FeatureKind::Notch))
        .collect();
    closing(parts, fs, s, &ids, |a, b| a != b, MateKind::TabNotch)
}

/// The joints among the features, ordered by kind, then by their first feature.
pub(crate) fn find(parts: &[Part], fs: &[Draft], s: &Settings) -> Vec<Mate> {
    let mut out = cross_laps(parts, fs);
    out.extend(tab_rows(parts, fs, s));
    out.extend(fingers(parts, fs, s));
    out.extend(tab_notches(parts, fs, s));
    out.sort_by(|a, b| (a.kind, &a.sides).cmp(&(b.kind, &b.sides)));
    out
}

/// Each feature's mates: the features of the other side of its joints, on other parts.
pub(crate) fn of_each(fs: &[Draft], mates: &[Mate]) -> Vec<Vec<usize>> {
    let mut out: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); fs.len()];
    for m in mates {
        for &a in &m.sides[0] {
            for &b in &m.sides[1] {
                if fs[a].part != fs[b].part {
                    out[a].insert(b);
                    out[b].insert(a);
                }
            }
        }
    }
    out.into_iter().map(|v| v.into_iter().collect()).collect()
}

/// Walls parallel and square within 0.1°: a width feature's walls with each other and with the edge at its mouth, a depth
/// feature's pieces with each other and its steps across them.
fn square(r: &Ring, f: &Draft) -> bool {
    let tol = SQUARE_DEG.to_radians();
    let d = |k: usize| r.d(k as isize);
    if f.kind.is_width() {
        let (Some(&a), Some(&b)) = (f.roles.walls.first(), f.roles.walls.last()) else {
            return false;
        };
        if !(r.is_line(a as isize) && r.is_line(b as isize)) {
            return false;
        }
        let db = d(b);
        if angle(d(a), [-db[0], -db[1]]) > tol {
            return false;
        }
        return f.roles.mouth.iter().all(|&m| {
            !r.is_line(m as isize) || (angle(d(m), d(a)) - std::f64::consts::FRAC_PI_2).abs() <= tol
        });
    }
    let Some(&p0) = f.roles.outer.first().or(f.roles.inner.first()) else {
        return false;
    };
    f.roles
        .connectors
        .iter()
        .all(|&c| (angle(d(c), d(p0)) - std::f64::consts::FRAC_PI_2).abs() <= tol)
        && f.roles
            .outer
            .iter()
            .chain(&f.roles.inner)
            .all(|&p| angle(d(p), d(p0)) <= tol)
}

/// The inner pieces of a finger edge (all but the two at its ends) are equally long within 0.1 mm.
fn regular_pitch(r: &Ring, f: &Draft) -> bool {
    let Some(&o) = f.roles.outer.first() else {
        return false;
    };
    let d = r.d(o as isize);
    let mut pieces: Vec<(f64, f64)> = f
        .roles
        .outer
        .iter()
        .chain(&f.roles.inner)
        .map(|&k| {
            let g = r.seg(k as isize);
            (dot(g.midpoint(), d), g.length_mm)
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    if pieces.len() <= 2 {
        return false;
    }
    let inner: Vec<f64> = pieces[1..pieces.len() - 1].iter().map(|p| p.1).collect();
    let lo = inner.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = inner.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    hi - lo <= 2.0 * REGULAR_PITCH_MM
}

/// The confidence of a feature (slotfit §5.7), clamped to 0–1.
pub(crate) fn confidence(
    parts: &[Part],
    groups: &[ThicknessGroup],
    f: &Draft,
    mated: bool,
    s: &Settings,
) -> f64 {
    let g = &groups[f.group];
    let r = ring(parts, f, s);
    let reference = if f.kind.is_width() {
        g.design_gap
    } else {
        g.design
    };
    // with no tolerance at all only an exact measure is in the group, and it is as close as can be
    let (off, tol) = (
        (f.measure_mm - reference).abs(),
        s.match_tolerance(g.design),
    );
    let close = if tol > 0.0 {
        1.0 - off / tol
    } else if off == 0.0 {
        1.0
    } else {
        0.0
    };
    let mut c = BASE + MEASURE_WEIGHT * close;
    if square(&r, f) {
        c += SQUARE_BONUS;
    }
    if (f.kind == FeatureKind::Slot && f.contour == 0)
        || (f.kind == FeatureKind::FingerEdge && regular_pitch(&r, f))
    {
        c += OPEN_OR_REGULAR_BONUS;
    }
    if mated {
        c += MATE_BONUS;
    }
    let walls = if f.roles.walls.is_empty() {
        &f.roles.connectors
    } else {
        &f.roles.walls
    };
    let shortest = walls
        .iter()
        .map(|&k| r.seg(k as isize).length_mm)
        .fold(f64::INFINITY, f64::min);
    let [x0, y0, x1, y1] = parts[f.part].bbox();
    let small = mm([(x1 - x0).min(y1 - y0), 0])[0] < SMALL_PART * g.design;
    // the bonuses cannot outweigh the penalty: a sum over 1 counts as 1, so a penalised feature is at most 0.4
    c = c.clamp(0.0, 1.0);
    if shortest < g.design / 2.0 || (f.kind.is_width() && small) {
        c *= PENALTY;
    }
    c
}
