//! The lines of the 3D toolpath, from no more points than can be seen.
use super::{ToolpathStyle, WIDEST};
use eframe::egui::{self, Pos2, Stroke, Vec2};

/// A run of moves as one line on screen, without the points that lie within a quarter of a pixel of the line without them: a curve
/// written as many short moves is drawn from few points, and each point costs as much to draw as one that can be seen. The run's last
/// point is always kept.
pub(super) struct RunLine {
    path: egui::epaint::PathShape,
    /// The last point, when it is not in `path` yet.
    tail: Option<Pos2>,
    /// The directions from the last point in `path` that pass close enough to every point left out since: from the first
    /// counter-clockwise to the second. `None` = any.
    open: Option<(Vec2, Vec2)>,
    /// How far from the last point in `path` the points left out have got: a run that turns back keeps its turning point.
    reach: f32,
    /// A quarter of a pixel, in points.
    tol: f32,
}

impl RunLine {
    pub(super) fn new(ppp: f32) -> Self {
        Self {
            path: egui::epaint::PathShape::line(Vec::with_capacity(256), Stroke::NONE),
            tail: None,
            open: None,
            reach: 0.0,
            tol: 0.25 / ppp.max(0.1),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.path.points.is_empty()
    }

    /// Adds the move from `a` to `b`, where the one before it ended at `a`.
    pub(super) fn push(&mut self, a: Pos2, b: Pos2) {
        if self.is_empty() {
            self.keep(a);
        }
        if !self.fits(b) {
            if let Some(t) = self.tail {
                self.keep(t);
            }
            self.fits(b);
        }
        self.tail = Some(b);
    }

    fn keep(&mut self, p: Pos2) {
        self.path.points.push(p);
        (self.tail, self.open, self.reach) = (None, None, 0.0);
    }

    /// Whether a line from the last point in `path` to `b` passes close enough to every point left out; then `b` counts as one too.
    fn fits(&mut self, b: Pos2) -> bool {
        let Some(v) = self.path.points.last().map(|a| b - *a) else {
            return false;
        };
        let d = v.length();
        if d < self.reach {
            return false;
        }
        let cross = |p: Vec2, q: Vec2| p.x * q.y - p.y * q.x;
        if self.open.is_some_and(|(from, to)| {
            cross(from, v) < 0.0 || cross(v, to) < 0.0 || v.dot(from) < 0.0
        }) {
            return false;
        }
        self.reach = d;
        if d > self.tol {
            // the directions that pass within `tol` of `b`
            let sin = self.tol / d;
            let cos = (1.0 - sin * sin).sqrt();
            let turn = |s: f32| Vec2::new(v.x * cos - v.y * s, v.x * s + v.y * cos);
            let (mut from, mut to) = (turn(-sin), turn(sin));
            if let Some((f, t)) = self.open {
                if cross(from, f) > 0.0 {
                    from = f;
                }
                if cross(to, t) < 0.0 {
                    to = t;
                }
            }
            self.open = Some((from, to));
        }
        true
    }

    /// Ends the run: draws it for the operation and state in `key`, and starts an empty one.
    pub(super) fn flush(
        &mut self,
        key: Option<(usize, bool)>,
        style: &ToolpathStyle,
        tess: &mut egui::epaint::Tessellator,
        mesh: &mut egui::Mesh,
    ) {
        if let Some(t) = self.tail {
            self.keep(t);
        }
        if let Some((op, executed)) = key.filter(|_| self.path.points.len() >= 2) {
            let c = crate::theme::op_color(op, style.dark);
            let hot = style.hot_ops.get(op).copied().unwrap_or(false);
            let (c, wd) = if hot {
                (c, WIDEST)
            } else if executed {
                (c, 1.6_f32)
            } else {
                (c.gamma_multiply(0.35), 1.0_f32)
            };
            self.path.stroke = Stroke::new(wd, c).into();
            tess.tessellate_path(&self.path, mesh);
        }
        self.path.points.clear();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// What is drawn of a run through `points`.
    pub(in crate::view3d) fn run_of(points: &[Pos2]) -> Vec<Pos2> {
        let mut run = RunLine::new(1.0);
        for p in points.windows(2) {
            run.push(p[0], p[1]);
        }
        if let Some(t) = run.tail {
            run.keep(t);
        }
        run.path.points
    }

    /// Curves and straight stretches are drawn from few points; each point left out is within a quarter of a pixel of the line drawn, and
    /// corners, turning points and both ends stay.
    #[test]
    fn a_run_leaves_out_only_points_that_cannot_be_seen_missing() {
        let near = |p: Pos2, l: &[Pos2]| {
            l.windows(2)
                .map(|s| {
                    let d = s[1] - s[0];
                    let t = ((p - s[0]).dot(d) / d.length_sq().max(1e-9)).clamp(0.0, 1.0);
                    p.distance(s[0] + d * t)
                })
                .fold(f32::INFINITY, f32::min)
        };
        for (r, step) in [(60.0, 0.002), (60.0, 0.02), (4.0, 0.05), (900.0, 0.003)] {
            let curve: Vec<Pos2> = (0..=1000)
                .map(|i| {
                    let a = i as f32 * step;
                    Pos2::new(200.0 + r * a.cos(), 200.0 + (r + a) * a.sin())
                })
                .collect();
            let kept = run_of(&curve);
            assert!(kept.len() < 700, "r {r}: {} points", kept.len());
            assert_eq!((kept[0], kept[kept.len() - 1]), (curve[0], curve[1000]));
            for p in &curve {
                assert!(near(*p, &kept) < 0.26, "r {r}: {p:?} is off the line");
            }
        }
        let p = |x: f32, y: f32| Pos2::new(x, y);
        // there and back along one line, then round a corner
        let path = [
            p(0.0, 0.0),
            p(5.0, 0.0),
            p(9.0, 0.0),
            p(4.0, 0.0),
            p(1.0, 0.0),
            p(1.0, 6.0),
        ];
        assert_eq!(
            run_of(&path),
            [p(0.0, 0.0), p(9.0, 0.0), p(1.0, 0.0), p(1.0, 6.0)]
        );
    }
}
