//! What the project asks for: every operation's outlines on the stock, in mm. Live arrays, Parts and layers are placed here again
//! from the project file alone, without `expand`, `arrays` or `parts`.
use patiocnc_core::curve::{Contour, Seg};
use patiocnc_core::model::{GridArray, LoopData, OpParams, PartInstance, ProjectData};
use patiocnc_core::opkind::OpKind;

pub type P2 = [f64; 2];

/// One operation's shapes as they lie on the stock.
#[derive(Clone, Debug, Default)]
pub struct Shapes {
    pub closed: Vec<Vec<P2>>,
    pub open: Vec<Vec<P2>>,
    /// Drill points.
    pub points: Vec<P2>,
}

/// Distance between a curve and the chords it is read as, mm.
const CHORD: f64 = 0.0005;

fn flatten(c: &Contour) -> Vec<P2> {
    let mut out = vec![c.start];
    let mut from = c.start;
    for s in &c.segs {
        let to = s.to();
        match *s {
            Seg::Line { .. } => out.push(to),
            Seg::Arc { bulge, .. } => {
                // the sweep is four times the angle whose tangent is the bulge
                let sweep = 4.0 * bulge.atan();
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let r = dx.hypot(dy) / (2.0 * (sweep / 2.0).sin().abs());
                let k = 1.0 / (2.0 * (sweep / 2.0).tan());
                let ctr = [
                    (from[0] + to[0]) / 2.0 - dy * k,
                    (from[1] + to[1]) / 2.0 + dx * k,
                ];
                let a0 = (from[1] - ctr[1]).atan2(from[0] - ctr[0]);
                let step = 2.0 * (1.0 - (CHORD / r).min(1.0)).acos();
                let n = (sweep.abs() / step.max(1e-3)).ceil().max(2.0) as usize;
                for i in 1..n {
                    let a = a0 + sweep * i as f64 / n as f64;
                    out.push([ctr[0] + r * a.cos(), ctr[1] + r * a.sin()]);
                }
                out.push(to);
            }
            Seg::Cubic { c1, c2, .. } => {
                for i in 1..=200 {
                    let t = i as f64 / 200.0;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    out.push(
                        [0, 1].map(|k| w[0] * from[k] + w[1] * c1[k] + w[2] * c2[k] + w[3] * to[k]),
                    );
                }
            }
        }
        from = to;
    }
    out
}

fn outline(l: &LoopData) -> Vec<P2> {
    match l.native() {
        Some(n) => flatten(n.contour()),
        None => l
            .pts
            .chunks_exact(2)
            .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
            .collect(),
    }
}

/// A placement: `p -> [a*x + c*y + e, b*x + d*y + f]`.
#[derive(Clone, Copy, Debug)]
struct Put([f64; 6]);
impl Put {
    const HERE: Put = Put([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn at(&self, p: P2) -> P2 {
        let m = &self.0;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }
    fn of(i: &PartInstance) -> Put {
        let (s, c) = i.rot_deg.to_radians().sin_cos();
        let m = if i.mirror { -1.0 } else { 1.0 };
        Put([m * c, m * s, -s, c, i.x, i.y])
    }
    /// `self` first, then `o`.
    fn then(&self, o: &Put) -> Put {
        let e = o.at([self.0[4], self.0[5]]);
        let (a, b) = (&self.0, &o.0);
        Put([
            b[0] * a[0] + b[2] * a[1],
            b[1] * a[0] + b[3] * a[1],
            b[0] * a[2] + b[2] * a[3],
            b[1] * a[2] + b[3] * a[3],
            e[0],
            e[1],
        ])
    }
}

/// Every copy of a live array but the first, about the box of its originals.
fn cells(g: &GridArray, b: [f64; 4]) -> Vec<Put> {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let pitch = if g.centres {
        [g.sx, g.sy]
    } else {
        [w + g.sx, h + g.sy]
    };
    let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let mut out = vec![];
    for r in 0..g.rows {
        for c in 0..g.cols {
            if r + c == 0 {
                continue;
            }
            let (oc, or) = (c % 2 == 1, r % 2 == 1);
            let fx = (oc && g.mir_col_x) ^ (or && g.mir_row_x);
            let fy = (oc && g.mir_col_y) ^ (or && g.mir_row_y);
            let dx = c as f64 * pitch[0] * if g.rev_x { -1.0 } else { 1.0 }
                + if or { g.row_shift } else { 0.0 };
            let dy = r as f64 * pitch[1] * if g.rev_y { -1.0 } else { 1.0 }
                + if oc { g.col_shift } else { 0.0 };
            let (sx, sy) = (if fx { -1.0 } else { 1.0 }, if fy { -1.0 } else { 1.0 });
            out.push(Put([
                sx,
                0.0,
                0.0,
                sy,
                if fx { 2.0 * cx } else { 0.0 } + dx,
                if fy { 2.0 * cy } else { 0.0 } + dy,
            ]));
        }
    }
    out
}

pub fn bounds<'a>(pts: impl IntoIterator<Item = &'a P2>) -> Option<[f64; 4]> {
    pts.into_iter().fold(None, |b: Option<[f64; 4]>, p| {
        Some(b.map_or([p[0], p[1], p[0], p[1]], |b| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        }))
    })
}

/// Every shape on the stock with the operations that cut it: the shape as drawn, and its outline where it lies.
fn placed(d: &ProjectData) -> Vec<(&LoopData, Vec<P2>)> {
    let put = |l: &LoopData, m: &Put| outline(l).into_iter().map(|p| m.at(p)).collect::<Vec<_>>();
    let part = |i: &PartInstance| d.parts.iter().find(|p| p.id == i.part);
    let mut out: Vec<(&LoopData, Vec<P2>)> =
        d.loops.iter().map(|l| (l, put(l, &Put::HERE))).collect();
    for i in d.instances.iter().filter(|i| !i.skip) {
        for l in part(i).into_iter().flat_map(|p| &p.loops) {
            out.push((l, put(l, &Put::of(i))));
        }
    }
    for g in &d.arrays {
        let mine: Vec<&LoopData> = d.loops.iter().filter(|l| l.arr == Some(g.id)).collect();
        let insts: Vec<&PartInstance> =
            d.instances.iter().filter(|i| i.arr == Some(g.id)).collect();
        let all: Vec<P2> = mine
            .iter()
            .flat_map(|l| outline(l))
            .chain(insts.iter().flat_map(|i| {
                let m = Put::of(i);
                part(i)
                    .into_iter()
                    .flat_map(|p| &p.loops)
                    .flat_map(move |l| put(l, &m))
            }))
            .collect();
        let Some(b) = bounds(&all) else { continue };
        for cell in cells(g, b) {
            for l in &mine {
                out.push((l, put(l, &cell)));
            }
            for i in insts.iter().filter(|i| !i.skip) {
                let m = Put::of(i).then(&cell);
                for l in part(i).into_iter().flat_map(|p| &p.loops) {
                    out.push((l, put(l, &m)));
                }
            }
        }
    }
    out
}

/// The shapes of every operation, in the order of the operation list.
pub fn shapes(d: &ProjectData) -> Vec<Shapes> {
    let all = placed(d);
    d.ops
        .iter()
        .map(|o| {
            let mut s = Shapes::default();
            for (l, pts) in &all {
                let layer = l.lay.unwrap_or(patiocnc_core::ids::LayerId::FIRST);
                let by_layer =
                    o.p.layers.contains(&layer) && !(o.p.kind == OpKind::Drill && l.pt.is_none());
                if !l.ops.contains(&o.id) && !by_layer {
                    continue;
                }
                if l.pt.is_some() || o.p.kind == OpKind::Drill && l.c != 0 {
                    if o.p.kind == OpKind::Drill {
                        if let Some(b) = bounds(pts) {
                            s.points.push([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                        }
                    }
                } else if l.c != 0 {
                    s.closed.push(pts.clone());
                } else {
                    s.open.push(pts.clone());
                }
            }
            s
        })
        .collect()
}

/// Depth of the deepest cut an operation asks for, below the stock's top (mm, positive).
pub fn depth(p: &OpParams, stock_t: f64) -> f64 {
    let through = p.through
        && matches!(
            p.kind,
            OpKind::Outside
                | OpKind::Inside
                | OpKind::Online
                | OpKind::Pocket
                | OpKind::Drill
                | OpKind::Bore
        );
    if through {
        stock_t + p.through_offset.unwrap_or(0.0)
    } else {
        p.depth
    }
}
