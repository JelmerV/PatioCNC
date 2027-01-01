//! A unit of shapes as the outline nester sees it: its outlines, and the holes that other parts may go into.
use crate::model::{LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::{clip, nest, shapes};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

/// Whole micrometres: a hair of rounding does not make a shape stick out.
const HAIR: i64 = 10;

/// The operations that cut something, by their place in the operation list: they run in that order.
type Ops = BTreeSet<usize>;

/// The parts that may go into the holes of others: for each set of operations the two smallest, by the long side of their box, with
/// the unit each is (two, so that there is one left beside any unit itself).
#[derive(Default)]
pub(super) struct Guests(BTreeMap<Ops, Vec<(f64, usize)>>);

impl Guests {
    pub(super) fn new(d: &ProjectData, units: &[Vec<LoopData>], boxes: &[[f64; 4]]) -> Guests {
        let mut out = Guests::default();
        for (k, (ls, b)) in units.iter().zip(boxes).enumerate() {
            let ops = ls.iter().flat_map(|l| cut_by(d, l)).collect();
            let of = out.0.entry(ops).or_default();
            of.push(((b[2] - b[0]).max(b[3] - b[1]), k));
            of.sort_by(|a, b| a.0.total_cmp(&b.0));
            of.truncate(2);
        }
        out
    }

    /// The operations of those, but for unit `but`, that a hole of the box `b` (mm) may have room for: a part is at least as long as its
    /// box, however it turns.
    fn that_fit(&self, b: [f64; 4], but: Option<usize>) -> impl Iterator<Item = &Ops> {
        let across = (b[2] - b[0]).hypot(b[3] - b[1]);
        self.0
            .iter()
            .filter(move |(_, of)| {
                of.iter()
                    .any(|(long, k)| Some(*k) != but && *long <= across)
            })
            .map(|(ops, _)| ops)
    }
}

fn cut_by<'a>(d: &'a ProjectData, l: &'a LoopData) -> impl Iterator<Item = usize> + 'a {
    let cuts = move |(_, o): &(usize, &Operation)| d.op_cuts(o, l);
    d.ops.iter().enumerate().filter(cuts).map(|(k, _)| k)
}

/// Whether an operation cuts by the area its shapes enclose together, so that a shape inside another one is a hole.
fn by_area(o: &Operation) -> bool {
    match o.p.kind {
        OpKind::Online | OpKind::Drill | OpKind::Bore => false,
        OpKind::Draw => o.p.hatch.is_some(),
        kind => !kind.cuts_model(),
    }
}

/// Whether it takes away (or draws over) all of that area, and not only its edge.
pub(super) fn clears(o: &Operation) -> bool {
    by_area(o) && !matches!(o.p.kind, OpKind::Outside | OpKind::Inside | OpKind::Chamfer)
}

/// A closed shape of a unit.
pub(super) struct Shape {
    /// Its points, mm.
    poly: nest::Poly,
    /// The area it encloses, and the box around that, in the drawing's units. Empty for a line there and back.
    region: Vec<clip::Path>,
    bbox: [i64; 4],
    /// Whether its outline does not cross itself.
    simple: bool,
    /// `region` a hair wider.
    wider: OnceCell<Vec<clip::Path>>,
    /// That in mm.
    wider_mm: OnceCell<Vec<nest::Poly>>,
    /// `region` a hair narrower, and that in mm.
    narrower: OnceCell<(Vec<clip::Path>, Vec<nest::Poly>)>,
    /// The points of each time it was drawn, with the operations that cut it. An operation cuts equal points once; a copy that begins
    /// elsewhere, or lies a hair off, cancels the first one out.
    copies: Vec<(Vec<i64>, Ops)>,
}

impl Shape {
    /// Shape `l`; `None` for an open one, or one that encloses nothing.
    pub(super) fn closed(d: &ProjectData, l: &LoopData) -> Option<Shape> {
        let s = (l.closed() && l.pts.len() >= 6).then(|| Shape::new(d, l));
        s.filter(|s| !s.region.is_empty())
    }

    /// The area it encloses, square units of the drawing.
    pub(super) fn area(&self) -> f64 {
        self.region.iter().map(|p| clip::area(p)).sum::<f64>().abs()
    }

    fn new(d: &ProjectData, l: &LoopData) -> Shape {
        let path = l.path();
        let region = clip::simplify_even_odd(std::slice::from_ref(&path));
        let none = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
        let whole = clip::area(&path).abs();
        Shape {
            poly: shapes::points(l),
            bbox: region.iter().flatten().fold(none, |b, q| {
                [
                    b[0].min(q[0]),
                    b[1].min(q[1]),
                    b[2].max(q[0]),
                    b[3].max(q[1]),
                ]
            }),
            simple: matches!(&region[..], [r] if (clip::area(r) - whole).abs() <= 1e-3 * whole),
            region,
            wider: OnceCell::new(),
            wider_mm: OnceCell::new(),
            narrower: OnceCell::new(),
            copies: vec![(l.pts.to_vec(), cut_by(d, l).collect())],
        }
    }

    /// Its outlines for the nester: as drawn, or the pieces an outline that crosses itself encloses.
    fn outlines(&self) -> Vec<nest::Poly> {
        if self.simple {
            return vec![self.poly.clone()];
        }
        let mm = |p: &clip::Path| p.iter().map(|q| q.map(|v| v as f64 / 1000.0)).collect();
        let outer = self.region.iter().filter(|p| clip::area(p) > 0.0);
        outer.map(mm).collect()
    }

    pub(super) fn draw_again(&mut self, other: Shape) {
        for (points, ops) in other.copies {
            match self.copies.iter_mut().find(|(q, _)| *q == points) {
                Some((_, all)) => all.extend(ops),
                None => self.copies.push((points, ops)),
            }
        }
    }

    /// How often operation `o` cuts it.
    fn times(&self, o: usize) -> usize {
        self.copies
            .iter()
            .filter(|(_, ops)| ops.contains(&o))
            .count()
    }

    /// The shape a hair wider, so that what lies on its edge is in it.
    fn wider(&self) -> &[clip::Path] {
        self.wider
            .get_or_init(|| clip::offset(&self.region, HAIR as f64, 1.0))
    }

    /// Whether all of `o` lies in (or on) this shape.
    pub(super) fn encloses(&self, o: &Shape) -> bool {
        let (a, b) = (self.bbox, o.bbox);
        b[0] >= a[0] - HAIR
            && b[1] >= a[1] - HAIR
            && b[2] <= a[2] + HAIR
            && b[3] <= a[3] + HAIR
            && clip::boolean(clip::BoolKind::Difference, &o.region, self.wider()).is_empty()
    }

    /// Whether all of an open line lies in (or on) this shape.
    pub(super) fn holds(&self, line: &[[f64; 2]]) -> bool {
        if !self.is_near(line) {
            return false;
        }
        let edge = (self.wider_mm).get_or_init(|| in_mm(self.wider()));
        let sides = |p: [f64; 2]| edge.iter().filter(|q| encircles(q, p)).count();
        line.first().is_some_and(|p| sides(*p) % 2 == 1) && !edge.iter().any(|q| crosses(q, line))
    }

    /// The shape a hair narrower, so that what only touches its edge is not in it.
    fn narrower(&self) -> &(Vec<clip::Path>, Vec<nest::Poly>) {
        self.narrower.get_or_init(|| {
            let region = clip::offset(&self.region, -HAIR as f64, 1.0);
            let mm = in_mm(&region);
            (region, mm)
        })
    }

    /// Whether some of `o` lies in it, and more than its edge.
    pub(super) fn has_some_of(&self, o: &Shape) -> bool {
        self.meets(o)
            && !clip::boolean(clip::BoolKind::Intersect, &self.narrower().0, &o.region).is_empty()
    }

    /// Whether some of a line lies in it, and more than its edge.
    pub(super) fn has_some_of_line(&self, line: &[[f64; 2]]) -> bool {
        self.is_near(line) && {
            let edge = &self.narrower().1;
            let sides = |p: [f64; 2]| edge.iter().filter(|q| encircles(q, p)).count();
            line.first().is_some_and(|p| sides(*p) % 2 == 1)
                || edge.iter().any(|q| crosses(q, line))
        }
    }

    /// How much of `o` lies in it, square units of the drawing.
    pub(super) fn area_of(&self, o: &Shape) -> f64 {
        let common = clip::boolean(clip::BoolKind::Intersect, &self.region, &o.region);
        common.iter().map(|p| clip::area(p)).sum::<f64>().abs()
    }

    /// How much of a line lies in it, mm.
    pub(super) fn length_of(&self, line: &[[f64; 2]]) -> f64 {
        let q = &self.poly;
        let in_it = |s: &[[f64; 2]]| {
            let (a, by) = (s[0], [s[1][0] - s[0][0], s[1][1] - s[0][1]]);
            let at = |t: f64| [a[0] + t * by[0], a[1] + t * by[1]];
            // from one edge of the outline to the next
            let mut cuts: Vec<f64> = (0..q.len())
                .filter_map(|i| {
                    let (c, e) = (q[i], q[(i + 1) % q.len()]);
                    let along = [e[0] - c[0], e[1] - c[1]];
                    let across = by[0] * along[1] - by[1] * along[0];
                    let t = ((c[0] - a[0]) * along[1] - (c[1] - a[1]) * along[0]) / across;
                    (across != 0.0 && t > 0.0 && t < 1.0).then_some(t)
                })
                .chain([0.0, 1.0])
                .collect();
            cuts.sort_by(f64::total_cmp);
            let inside = cuts
                .windows(2)
                .filter(|c| encircles(q, at((c[0] + c[1]) / 2.0)));
            inside.map(|c| c[1] - c[0]).sum::<f64>() * by[0].hypot(by[1])
        };
        line.windows(2).map(in_it).sum()
    }

    /// Whether the two have some area in common.
    fn meets(&self, o: &Shape) -> bool {
        let (a, b) = (self.bbox, o.bbox);
        b[0] < a[2] && a[0] < b[2] && b[1] < a[3] && a[1] < b[3] && {
            !clip::boolean(clip::BoolKind::Intersect, &self.region, &o.region).is_empty()
        }
    }

    /// Whether a line comes inside it, or on its edge.
    pub(super) fn is_entered_by(&self, line: &[[f64; 2]]) -> bool {
        self.is_near(line)
            && (line.first().is_some_and(|p| encircles(&self.poly, *p))
                || crosses(&self.poly, line))
    }

    /// Whether the box around a line and the one around this shape meet. Most do not, and that is soon seen.
    fn is_near(&self, line: &[[f64; 2]]) -> bool {
        (0..2).all(|i| {
            let (from, to) = (self.bbox[i] - HAIR, self.bbox[i + 2] + HAIR);
            let (from, to) = (from as f64 / 1000.0, to as f64 / 1000.0);
            line.iter().any(|p| p[i] <= to) && line.iter().any(|p| p[i] >= from)
        })
    }
}

fn in_mm(region: &[clip::Path]) -> Vec<nest::Poly> {
    let mm = |p: &clip::Path| p.iter().map(|q| q.map(|v| v as f64 / 1000.0)).collect();
    region.iter().map(mm).collect()
}

/// Whether point `p` is inside the outline `q`.
fn encircles(q: &[[f64; 2]], p: [f64; 2]) -> bool {
    let over = |i: &usize| {
        let (a, b) = (q[*i], q[(*i + 1) % q.len()]);
        (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
    };
    (0..q.len()).filter(over).count() % 2 == 1
}

/// Whether a line touches or crosses the outline `q`.
fn crosses(q: &[[f64; 2]], line: &[[f64; 2]]) -> bool {
    let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let apart = |a: [f64; 2], b: [f64; 2], c: [f64; 2], e: [f64; 2]| {
        (0..2).any(|k| a[k].max(b[k]) < c[k].min(e[k]) || c[k].max(e[k]) < a[k].min(b[k]))
    };
    line.windows(2).any(|s| {
        (0..q.len()).any(|i| {
            let (c, e) = (q[i], q[(i + 1) % q.len()]);
            !apart(s[0], s[1], c, e)
                && side(s[0], s[1], c) * side(s[0], s[1], e) <= 0.0
                && side(c, e, s[0]) * side(c, e, s[1]) <= 0.0
        })
    })
}

/// The convex outline around points: it turns with them, where a box would not.
fn hull(mut ps: nest::Poly) -> nest::Poly {
    ps.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    ps.dedup();
    if ps.len() < 3 {
        return ps;
    }
    let half = |it: &mut dyn Iterator<Item = &[f64; 2]>| {
        let mut out: nest::Poly = vec![];
        for &q in it {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        out
    };
    let mut out = half(&mut ps.iter());
    out.extend(half(&mut ps.iter().rev()));
    out
}

/// Whether other parts may go into a hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Free,
    /// It is not cut out, or something else is cut in it.
    No,
    /// It is cut out, but a part that could go into it would be cut on the wrong side of its line, or after the hole has come loose.
    NotForThese,
}

/// How many of the shapes `around` shape `k` of `closed`, and that one itself, operation `o` cuts.
fn rings(closed: &[Shape], around: &[usize], k: usize, o: usize) -> usize {
    let around = around.iter().chain([&k]);
    around.map(|&j| closed[j].times(o)).sum()
}

/// The operations that cut shape `k` of `closed`, a hole inside the shapes `around`, right out of a sheet `t` mm thick.
pub(super) fn cut_out_by(
    d: &ProjectData,
    closed: &[Shape],
    around: &[usize],
    k: usize,
    t: f64,
) -> Vec<usize> {
    let cuts_out = |(n, o): &(usize, &Operation)| {
        !o.p.air
            && o.p.effective_depth(t) >= t - 1e-6
            && closed[k].times(*n) % 2 == 1
            && match o.p.kind {
                OpKind::Inside => true,
                OpKind::Outside => rings(closed, around, k, *n).is_multiple_of(2),
                _ => false,
            }
    };
    let cutting = d.ops.iter().enumerate().filter(cuts_out);
    cutting.map(|(n, _)| n).collect()
}

/// Whether there is room in shape `k` of `closed`, a hole inside the shapes `around`.
fn room(
    d: &ProjectData,
    t: f64,
    closed: &[Shape],
    around: &[usize],
    k: usize,
    guests: &Guests,
    unit: Option<usize>,
) -> Room {
    let hole = &closed[k];
    // how many of the shapes an operation cuts have the room in this hole inside them
    let rings = |o: usize| rings(closed, around, k, o);
    let cleared = d.ops.iter().enumerate().any(|(n, o)| match o.p.kind {
        OpKind::Bore => rings(n) > 0,
        _ => clears(o) && rings(n) % 2 == 1,
    });
    let through = cut_out_by(d, closed, around, k, t);
    if !hole.simple || cleared || through.is_empty() {
        return Room::No;
    }
    // without tabs what is in the hole lies loose from here on
    let loose = through.iter().copied().find(|&n| !d.ops[n].p.tabs);
    let mm = hole.bbox.map(|v| v as f64 / 1000.0);
    let wrong = guests
        .that_fit(mm, unit)
        .flatten()
        .any(|&g| by_area(&d.ops[g]) && rings(g) % 2 == 1 || loose.is_some_and(|n| n < g));
    if wrong {
        Room::NotForThese
    } else {
        Room::Free
    }
}

/// A unit as the outline nester sees it, and whether one of its holes is cut out but not for the parts there are. A closed shape that
/// lies wholly inside others of the unit is a hole or an island by how many those are (odd: a hole; even: an island in a hole); every
/// other shape is an outline, one that sticks out of another included. Only a hole cut right through can take another part: with an
/// Inside profile, or an Outside one that cuts the outline around the hole as well (it cuts what lies inside a shape as its hole).
/// An operation cuts all its shapes as one drawing, so a part in a hole would be cut on the wrong side of its line when that operation
/// also cuts an odd number of the shapes around the hole. An open shape, or one that encloses nothing, stands in as the convex outline
/// around it. `t`: the thickness of the sheet. `guests`: the parts that could go into a hole (`None`: none may); `unit`: which of those
/// this one is itself.
pub(super) fn part_of_unit(
    d: &ProjectData,
    t: f64,
    ls: &[LoopData],
    guests: Option<&Guests>,
    unit: Option<usize>,
) -> (nest::Part, bool) {
    let mut part = nest::Part::default();
    let mut refused = false;
    let mut closed: Vec<Shape> = vec![];
    let mut open: Vec<nest::Poly> = vec![];
    for l in ls {
        let Some(s) = Shape::closed(d, l) else {
            open.push(shapes::points(l));
            continue;
        };
        match closed.iter_mut().find(|t| t.encloses(&s) && s.encloses(t)) {
            Some(twin) => twin.draw_again(s),
            None => closed.push(s),
        }
    }
    for (k, s) in closed.iter().enumerate() {
        let around: Vec<usize> = (0..closed.len())
            .filter(|&j| j != k && closed[j].encloses(s))
            .collect();
        if around.is_empty() {
            part.outline.extend(s.outlines());
        }
        let Some(guests) = guests.filter(|_| around.len() % 2 == 1) else {
            continue;
        };
        match room(d, t, &closed, &around, k, guests, unit) {
            Room::Free => {}
            Room::No => continue,
            Room::NotForThese => {
                refused = true;
                continue;
            }
        }
        part.holes.push(s.poly.clone());
        // whatever else is drawn in the hole, or over its edge, stays clear of the parts that go into it
        for (j, other) in closed.iter().enumerate() {
            if j != k && !around.contains(&j) && other.meets(s) {
                part.islands.extend(other.outlines());
            }
        }
        let in_it = open.iter().filter(|l| s.is_entered_by(l));
        part.islands.extend(in_it.map(|l| hull(l.clone())));
    }
    part.outline.extend(open.into_iter().map(hull));
    (part, refused)
}
