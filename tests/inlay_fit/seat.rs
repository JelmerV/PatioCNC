//! The plug turned over and lowered into the pocket until wood meets wood, and what is then seen: how high it stands above the
//! seat it was designed for, where it touches first, the widest gap between pocket and plug at the surface, and the room under it.
//!
//! Both blanks are asked for their height at the same points, so nothing is interpolated. The plug goes straight down at the
//! place it was drawn for; it is not shaken sideways into a better seat.
use super::surface::{seg_dist, Blank, P2};
use crate::toolpath_hunt::field::holds;
use std::collections::VecDeque;

/// How far below the surface the gap is looked at, mm: what is still seen after the plug is sanded flush.
const SKIN: f64 = 0.01;
/// A place counts as found when it is known this closely, mm.
const FINE: f64 = 0.0005;

/// A pocket, its plug and how they belong together.
pub struct Pair<'a> {
    pub pocket: &'a Blank,
    pub plug: &'a Blank,
    /// The drawn shapes of the pocket on its blank (a shape in a shape is an island).
    pub outline: &'a [Vec<P2>],
    /// A point of the pocket's drawing lies at `mirror - x`, `y + shift` on the plug's blank: the plug is drawn mirrored, and then
    /// turned by `turn` (the cosine and sine) about the blank's zero.
    pub mirror: f64,
    pub shift: f64,
    pub turn: P2,
    /// How far the top of the plug's blank is meant to go below the pocket's surface, mm.
    pub seat: f64,
    /// Distance between the sample points, mm.
    pub cell: f64,
}

/// What the seated pair shows. Lengths in mm, places in the pocket's coordinates.
#[derive(Clone, Debug)]
pub struct Fit {
    /// The plug's body came free of its blank (a plug that is still held by the waste cannot be turned over).
    pub free: bool,
    /// How far the plug stops above its seat (negative: it sinks below it).
    pub proud: f64,
    /// Where it touches first, and the height of that place (0 is the pocket's surface).
    pub touch: [f64; 3],
    /// The widest gap between the pocket's edge and the plug, just under the surface, and where on the drawn line.
    pub gap: f64,
    pub gap_at: P2,
    /// How far the pocket is cut outside the drawn line at the surface, and where.
    pub over: f64,
    pub over_at: P2,
    /// How far the pocket's edge stays inside the drawn line at the surface, and where.
    pub short: f64,
    pub short_at: P2,
    /// The highest room under the plug, where, and all of it in mm³.
    pub hollow: f64,
    pub hollow_at: P2,
    pub volume: f64,
    /// The lowest the plug would have to be to sit on its seat: the height it has in the pocket's frame when seated.
    pub level: f64,
}

impl Pair<'_> {
    /// The same place on the plug's blank.
    pub fn on_plug(&self, p: P2) -> P2 {
        let (x, y, [c, s]) = (self.mirror - p[0], p[1] + self.shift, self.turn);
        [x * c - y * s, x * s + y * c]
    }

    /// Pocket surface plus plug height at `p`: the plug's blank top cannot come lower than this here. `None` without plug wood.
    fn meet(&self, p: P2) -> Option<f64> {
        let q = self.plug.top(self.on_plug(p));
        (q > -self.plug.thick + 0.005).then(|| self.pocket.top(p) + q)
    }

    /// Lowers the plug and measures.
    pub fn seat(&self) -> Fit {
        let h = self.cell;
        let b = bounds(self.outline);
        let reach = 10.0;
        let (x0, y0) = (b[0] - reach, b[1] - reach);
        let (nx, ny) = (
            ((b[2] - b[0] + 2.0 * reach) / h).ceil() as usize + 1,
            ((b[3] - b[1] + 2.0 * reach) / h).ceil() as usize + 1,
        );
        let at = |k: usize| [x0 + (k % nx) as f64 * h, y0 + (k / nx) as f64 * h];
        // the plug's wood at every sample, and which of it hangs together with the part inside the drawn shapes
        let plug: Vec<f64> = (0..nx * ny)
            .map(|k| self.plug.top(self.on_plug(at(k))))
            .collect();
        let wood = |k: usize| plug[k] > -self.plug.thick + 0.005;
        let mut body = vec![false; nx * ny];
        let mut queue: VecDeque<usize> = (0..nx * ny)
            .filter(|&k| wood(k) && holds(self.outline, at(k)))
            .collect();
        for &k in &queue {
            body[k] = true;
        }
        let mut free = !queue.is_empty();
        while let Some(k) = queue.pop_front() {
            let (i, j) = (k % nx, k / nx);
            // wood this far from the drawing is the blank, not the plug
            let edge = (2.0 / h) as usize;
            if i < edge || j < edge || i + edge >= nx || j + edge >= ny {
                free = false;
                if i == 0 || j == 0 || i + 1 == nx || j + 1 == ny {
                    continue;
                }
            }
            for n in [k - 1, k + 1, k - nx, k + nx] {
                if wood(n) && !body[n] {
                    body[n] = true;
                    queue.push_back(n);
                }
            }
        }
        // the lowest the plug's top can come: first over the samples, then closer around the best of them
        let mut best: Vec<(f64, usize)> = (0..nx * ny)
            .filter(|&k| body[k])
            .map(|k| (self.pocket.top(at(k)) + plug[k], k))
            .collect();
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top = best.first().map_or(0.0, |b| b.0);
        let (mut level, mut touch) = (f64::NEG_INFINITY, [0.0, 0.0]);
        for &(v, k) in best.iter().take(400).filter(|b| b.0 > top - 0.5) {
            let (v, p) = self.climb(at(k), v, h);
            if v > level {
                (level, touch) = (v, p);
            }
        }
        // the corners of the drawing, where a ridge or a crease ends
        for p in self.outline.iter().flatten() {
            if let Some(v) = self.meet(*p) {
                let (v, p) = self.climb(*p, v, h / 4.0);
                if v > level {
                    (level, touch) = (v, p);
                }
            }
        }
        if !level.is_finite() {
            level = 0.0;
        }
        let mut fit = Fit {
            free,
            proud: level + self.seat,
            touch: [touch[0], touch[1], self.pocket.top(touch)],
            gap: 0.0,
            gap_at: touch,
            over: 0.0,
            over_at: touch,
            short: 0.0,
            short_at: touch,
            hollow: 0.0,
            hollow_at: touch,
            volume: 0.0,
            level,
        };
        // the room under the plug, inside the pocket
        for k in (0..nx * ny).filter(|&k| body[k]) {
            let z = self.pocket.top(at(k));
            if z < -SKIN {
                let room = level - plug[k] - z;
                fit.volume += room.max(0.0) * h * h;
                if room > fit.hollow {
                    (fit.hollow, fit.hollow_at) = (room, at(k));
                }
            }
        }
        self.edge(&mut fit);
        fit
    }

    /// Walks uphill from `p` in ever smaller steps: the highest meeting point near it.
    fn climb(&self, mut p: P2, mut v: f64, mut step: f64) -> (f64, P2) {
        while step > FINE {
            let mut moved = false;
            for (dx, dy) in [
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.0, 1.0),
                (0.0, -1.0),
                (0.7, 0.7),
                (-0.7, 0.7),
                (0.7, -0.7),
                (-0.7, -0.7),
            ] {
                let q = [p[0] + dx * step, p[1] + dy * step];
                if let Some(w) = self.meet(q) {
                    if w > v + 1e-9 {
                        (v, p, moved) = (w, q, true);
                    }
                }
            }
            if !moved {
                step *= 0.5;
            }
        }
        (v, p)
    }

    /// The gap at the surface, looked for along the drawn lines: from each place on a line inwards, where the pocket opens and
    /// where the plug begins.
    fn edge(&self, fit: &mut Fit) {
        let level = fit.level;
        // open: the pocket is cut here; filled: the plug's wood reaches down to the skin
        let open = |p: P2| self.pocket.top(p) < -SKIN;
        let filled = |p: P2| {
            let q = self.plug.top(self.on_plug(p));
            q > -self.plug.thick + 0.005 && level - q <= -SKIN
        };
        let mut probe = |p: P2, n: P2| {
            let along = |s: f64| [p[0] + s * n[0], p[1] + s * n[1]];
            // outside the line nothing may be cut: how far the cut runs on from the line (wood that stands again further out is
            // another wall of the pocket, a thin one)
            let mut s = -0.002;
            if open(along(s)) {
                while s > -0.6 && open(along(s - 0.01)) {
                    s -= 0.01;
                }
                let (mut lo, mut hi) = (s - 0.01, s);
                while hi - lo > FINE {
                    let m = 0.5 * (lo + hi);
                    if open(along(m)) {
                        hi = m;
                    } else {
                        lo = m;
                    }
                }
                if -hi > fit.over {
                    (fit.over, fit.over_at) = (-hi, p);
                }
            }
            // inwards: where the pocket opens
            let (step, far) = (0.004, 3.0);
            let mut s = 0.0;
            while s < far && !open(along(s)) {
                s += step;
                // out through the other side of the drawing: a sliver thinner than the skin a cut must go under to count,
                // near a sharp point. The pocket is short of the line there by no more than the sliver is wide.
                if !holds(self.outline, along(s)) {
                    if s > fit.short {
                        (fit.short, fit.short_at) = (s, p);
                    }
                    return;
                }
            }
            if s >= far {
                if far > fit.short {
                    (fit.short, fit.short_at) = (far, p);
                }
                return;
            }
            let a = if s > 0.0 {
                refine(s - step, s, |m| open(along(m)))
            } else {
                0.0
            };
            // how far that edge is from the drawn line, whichever line is nearest: along the middle of a sharp point the
            // pocket opens a long way from the point and still next to both lines
            let edge = along(a);
            let from_line = self
                .outline
                .iter()
                .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
                .map(|(u, v)| seg_dist(edge, u, v))
                .fold(a, f64::min);
            if from_line > fit.short {
                (fit.short, fit.short_at) = (from_line, p);
            }
            // from that edge to the nearest wood of the plug, whichever way it lies: at a corner the plug's corner is the
            // nearest. A way that leaves the pocket before it meets the plug says nothing, unless they all do: then there is
            // no plug here, and the gap is as wide as the pocket.
            let e = along(a + 2.0 * FINE);
            let (mut near, mut across) = (far, 0.0_f64);
            let mut met = false;
            for k in -10..=10 {
                let t = (7.5 * k as f64).to_radians();
                let d = [
                    n[0] * t.cos() - n[1] * t.sin(),
                    n[0] * t.sin() + n[1] * t.cos(),
                ];
                let ray = |s: f64| [e[0] + s * d[0], e[1] + s * d[1]];
                let mut s = 0.0;
                while s < near && !filled(ray(s)) && open(ray(s)) {
                    s += step;
                }
                if s >= near {
                    continue;
                }
                if filled(ray(s)) {
                    met = true;
                    near = if s > 0.0 {
                        refine(s - step, s, |m| filled(ray(m)))
                    } else {
                        0.0
                    };
                } else {
                    across = across.max(s);
                }
            }
            if !met {
                near = across;
            }
            if near > fit.gap {
                (fit.gap, fit.gap_at) = (near, p);
            }
        };
        for l in self.outline {
            let n = l.len();
            for i in 0..n {
                let (a, b, c) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
                let (Some(n0), Some(n1)) = (self.inward(a, b), self.inward(b, c)) else {
                    continue;
                };
                // the corner itself, along the line that halves it
                let m = [n0[0] + n1[0], n0[1] + n1[1]];
                let len = m[0].hypot(m[1]);
                if len > 1e-6 {
                    probe(b, [m[0] / len, m[1] / len]);
                }
                // and along the edge to the next corner
                let d = (c[0] - b[0]).hypot(c[1] - b[1]);
                let parts = (d / 0.25).ceil().max(1.0) as usize;
                for k in 0..parts {
                    let t = (k as f64 + 0.5) / parts as f64;
                    probe([b[0] + t * (c[0] - b[0]), b[1] + t * (c[1] - b[1])], n1);
                }
            }
        }
    }

    /// The unit normal of the drawn edge `a`-`b` that points into the shape.
    fn inward(&self, a: P2, b: P2) -> Option<P2> {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let len = x.hypot(y);
        if len < 1e-9 {
            return None;
        }
        let n = [-y / len, x / len];
        let m = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        let e = (0.25 * len).min(0.002);
        Some(if holds(self.outline, [m[0] + e * n[0], m[1] + e * n[1]]) {
            n
        } else {
            [-n[0], -n[1]]
        })
    }

    /// The heights along the line from `a` to `b` for a picture: distance, the pocket's surface and the underside of the seated
    /// plug (`None` where the plug has no wood).
    pub fn section(&self, fit: &Fit, a: P2, b: P2, n: usize) -> Vec<(f64, f64, Option<f64>)> {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                let q = self.plug.top(self.on_plug(p));
                (
                    t * len,
                    self.pocket.top(p),
                    (q > -self.plug.thick + 0.005).then_some(fit.level - q),
                )
            })
            .collect()
    }
}

/// Where `is` turns true between `lo` (false) and `hi` (true).
fn refine(mut lo: f64, mut hi: f64, is: impl Fn(f64) -> bool) -> f64 {
    while hi - lo > FINE {
        let m = 0.5 * (lo + hi);
        if is(m) {
            hi = m;
        } else {
            lo = m;
        }
    }
    hi
}

/// The box around outlines.
pub fn bounds(outline: &[Vec<P2>]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in outline.iter().flatten() {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    b
}
