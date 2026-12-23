//! The robin feeder's dimensions and shapes, in the frame of the feeder: X to the right as you look the robin in the face, Y from
//! the front panel to the back one, Z up from its lowest point, all in mm.
//!
//! The roof is a right angle, so the edge of one wing butts squarely against the underside of the other and nothing needs a bevel.
//! `A = (x + z) / √2` is the distance across the right wing's plane and `B = (z − x) / √2` the one along it; the left wing is the
//! mirror image, so both panels have the same inside and either end can be the front.
use patiocnc_core::curve::Contour;
use std::f64::consts::SQRT_2;

pub type Pt = [f64; 2];

/// Every wooden part comes from boards this thick.
pub const T: f64 = 12.0;
/// Between the inner faces of the two panels.
pub const LONG: f64 = 220.0;
/// Depth of the grooves inside the panels, and how far a wing or a pane goes into them.
pub const GROOVE: f64 = 4.0;
pub const TONGUE: f64 = 3.6;
/// Extra width of a groove for a wing, a pane, and of a mortise.
pub const WING_PLAY: f64 = 0.4;
pub const PANE: f64 = 3.0;
pub const PANE_PLAY: f64 = 0.6;
pub const TENON_PLAY: f64 = 0.3;

/// The inner planes of the wings meet at this height above the middle of the tray.
pub const APEX: f64 = 205.0;
/// `B` where a wing's tongue rests on the end of its groove, and where its eave ends.
pub const REST: f64 = 52.0;
pub const EAVE: f64 = -13.4;
/// How far the right wing reaches past the left one at the ridge.
pub const DRIP: f64 = 4.0;

/// The tray: its top, half its width, and the two feet (tenons) on each end.
pub const TRAY_TOP: f64 = 44.0;
pub const TRAY_HALF: f64 = 88.0;
pub const FOOT_AT: f64 = 25.0;
pub const FOOT: f64 = 26.0;
/// How far the middle toe sticks out of the panel.
pub const TOE: f64 = 12.0;

/// The ridge pole, whose sharpened end is the beak, and the holes for the cord.
pub const BEAK: Pt = [0.0, 190.0];
pub const POLE: f64 = 12.1;
pub const CORD: Pt = [0.0, 258.0];
/// A shallow hole round the cord's, where its knot sinks into the outside of the panel.
pub const KNOT: f64 = 9.0;

/// The lower outer corner of the right pane and the way it leans.
pub const PANE_FOOT: Pt = [31.0, 58.0];
pub const PANE_LEAN: f64 = 0.22;
pub const PANE_LONG: f64 = 86.0;

pub const EYE: Pt = [26.0, 214.0];

/// The point of the front view at `a` across the right wing's plane and `b` along it; `side` −1 for the left wing.
pub fn on_wing(side: f64, a: f64, b: f64) -> Pt {
    [side * (a - b) / SQRT_2, (a + b) / SQRT_2]
}
/// The inner face of a wing.
pub fn inner() -> f64 {
    APEX / SQRT_2
}

/// A closed outline that is its own mirror image, from the curves of its right half: `(handle, handle, end)` from `top` down.
fn mirrored(top: Pt, half: &[(Pt, Pt, Pt)]) -> Contour {
    let m = |p: Pt| [-p[0], p[1]];
    let mut c = Contour::new(top);
    for &(a, b, to) in half {
        c = c.cubic(a, b, to);
    }
    for (i, &(a, b, _)) in half.iter().enumerate().rev() {
        let to = if i == 0 { top } else { half[i - 1].2 };
        c = c.cubic(m(b), m(a), m(to));
    }
    c.close().expect("the outline is closed")
}

/// The robin: a head without a neck on a round body.
pub fn robin() -> Contour {
    mirrored(
        [0.0, 272.0],
        &[
            ([36.0, 272.0], [60.0, 243.0], [70.0, 206.0]),
            ([79.0, 172.7], [90.0, 146.0], [90.0, 106.0]),
            ([90.0, 42.0], [56.0, 0.0], [0.0, 0.0]),
        ],
    )
}

/// The red breast: it goes round the eyes, dips above the beak and fills the chest.
pub fn breast() -> Contour {
    mirrored(
        [0.0, 226.0],
        &[
            ([7.0, 234.0], [16.0, 239.0], [27.0, 239.0]),
            ([43.0, 239.0], [52.0, 221.0], [52.0, 198.0]),
            ([52.0, 178.0], [61.0, 162.0], [61.0, 139.0]),
            ([61.0, 106.0], [34.0, 84.0], [0.0, 84.0]),
        ],
    )
}

/// The little feathers on the belly: strokes from their upper to their lower end, in rows that follow the breast.
pub fn belly() -> Vec<[Pt; 3]> {
    let mut all = vec![];
    // rows on ellipses round the middle of the breast: half width, half height, how many, how far to each side (degrees)
    for (w, h, n, reach) in [
        (70.0, 66.0, 15, 82.0),
        (78.0, 78.0, 14, 70.0),
        (79.0, 90.0, 13, 58.0),
        (77.0, 102.0, 12, 48.0),
    ] {
        for i in 0..n {
            let a = (-reach + 2.0 * reach * i as f64 / (n - 1) as f64).to_radians();
            let p = [w * a.sin(), 139.0 - h * a.cos()];
            let (dx, dz) = (0.55 * a.sin(), -a.cos());
            let l = (dx * dx + dz * dz).sqrt();
            let q = |s: f64, bow: f64| {
                [
                    p[0] + s * dx / l + bow * dz / l,
                    p[1] + s * dz / l - bow * dx / l,
                ]
            };
            let stroke = [q(-5.0, 0.0), q(0.0, 0.9 * -a.sin()), q(5.0, 0.0)];
            // no strokes on the feet
            let near = |c: Pt| {
                (c[0].abs() - FOOT_AT).abs() < FOOT / 2.0 + 3.0
                    && (c[1] - (TRAY_TOP - T / 2.0)).abs() < T / 2.0 + 3.0
            };
            if !stroke.iter().any(|&c| near(c)) {
                all.push(stroke);
            }
        }
    }
    all
}

/// The wreath on the back: the stem of its right half from below, its leaves (root and tip) and its berries.
pub struct Wreath {
    pub stem: Vec<Pt>,
    pub leaves: Vec<[Pt; 2]>,
    pub berries: Vec<Pt>,
}
pub fn wreath() -> Wreath {
    let (c, r) = ([0.0, 124.0], 61.0);
    let at = |deg: f64, r: f64| {
        let a = deg.to_radians();
        [c[0] + r * a.sin(), c[1] - r * a.cos()]
    };
    let mut w = Wreath {
        stem: (0..=60)
            .map(|i| at(2.0 + 126.0 * i as f64 / 60.0, r))
            .collect(),
        leaves: vec![],
        berries: vec![],
    };
    for i in 0..9 {
        let d = 8.0 + 14.0 * f64::from(i);
        let far = 15.0 - 0.45 * f64::from(i);
        if i > 0 {
            // the first would run into a foot
            w.leaves.push([at(d + 1.5, r + 1.7), at(d + 11.5, r + far)]);
        }
        w.leaves.push([at(d + 7.5, r - 1.7), at(d + 19.0, r - far)]);
        if i % 3 == 1 {
            w.berries.push(at(d + 13.0, r + 6.0));
        }
        if i % 3 == 2 {
            w.berries.push(at(d + 4.0, r - 5.5));
        }
    }
    let tip = at(131.0, r);
    w.leaves.push([tip, at(146.0, r)]);
    w
}

/// One wing, as it lies on the sheet with its outside up: U along the roof from the end of its tongue, V up from the eave.
#[derive(Clone, Copy, PartialEq)]
pub struct Wing {
    /// Which side it hangs on: 1 right (the one that slides out first), −1 left.
    pub side: f64,
}
/// Feathers in a row, their length down the roof between two rows, how far their tips are rounded and how deep they are carved.
pub const FEATHERS: usize = 8;
const ROW: f64 = 25.0;
pub const TIP: f64 = 11.5;
pub const CARVED: f64 = 2.6;
/// The wing between the panels, a little shorter than the room there.
pub const BODY: f64 = LONG - 0.8;
pub const WING_LONG: f64 = LONG + 2.0 * TONGUE;

impl Wing {
    /// `B` at its upper edge.
    pub fn top(self) -> f64 {
        if self.side > 0.0 {
            inner() + T + DRIP
        } else {
            inner() - WING_PLAY / 2.0 - 0.1
        }
    }
    /// From the eave to the upper edge.
    pub fn width(self) -> f64 {
        self.top() - EAVE
    }
    /// V of the lower end of its tongues.
    pub fn rest(self) -> f64 {
        REST - EAVE
    }
    /// The highest V that is carved: above it the other wing covers this one, or the edge needs its wood.
    pub fn carved_to(self) -> f64 {
        self.width() - if self.side > 0.0 { 7.0 } else { 3.0 }
    }
    /// The lower edge of row `k` (0 at the eave) at `u`: V, and where `u` is in its feather (−1 to 1).
    fn edge(k: usize, u: f64) -> (f64, f64) {
        let w = BODY / FEATHERS as f64;
        let shift = if k.is_multiple_of(2) { 0.0 } else { 0.5 };
        let f = (u - TONGUE - (LONG - BODY) / 2.0) / w + shift;
        let q = 2.0 * (f - f.floor()) - 1.0;
        (k as f64 * ROW + TIP * q.abs().powf(1.9), q)
    }
    /// How far below the top of the board the feathers are at this point.
    pub fn depth(self, u: f64, v: f64) -> f64 {
        if v > self.carved_to() {
            return 0.0;
        }
        let mut k = 0;
        while Self::edge(k + 1, u).0 <= v {
            k += 1;
        }
        let ((low, q), (high, _)) = (Self::edge(k, u), Self::edge(k + 1, u));
        // from its own tip it slopes in under the row above, a little lower at the sides, with barbs from the quill out
        let s = ((v - low) / (high - low)).clamp(0.0, 1.0);
        let across = q.abs() * BODY / FEATHERS as f64 / 2.0;
        let barbs = 0.5 - 0.5 * (std::f64::consts::TAU * (v - low - 0.9 * across) / 5.2).cos();
        let fade = (s * 6.0).min(1.0);
        (1.95 * s + 0.3 * q * q + 0.35 * barbs * fade).min(CARVED)
    }
    /// The eave at `u` as a 6 mm cutter can follow it: the notches between the feathers end round.
    fn eave(u: f64) -> f64 {
        const R: f64 = 3.1;
        let (l, r) = ((WING_LONG - BODY) / 2.0, (WING_LONG + BODY) / 2.0);
        let disc = |x: f64| (R * R - x * x).max(0.0).sqrt();
        let steps = |c: f64| (-31..=31).map(move |i| (c + f64::from(i) * 0.1, f64::from(i) * 0.1));
        let centre = |c: f64| {
            steps(c)
                .filter(|(x, _)| (l..r).contains(x))
                .map(|(x, o)| Self::edge(0, x).0 - disc(o))
                .fold(f64::INFINITY, f64::min)
        };
        steps(u)
            .map(|(c, o)| centre(c) + disc(o))
            .filter(|v| v.is_finite())
            .fold(f64::NEG_INFINITY, f64::max)
    }
    /// Its outline: tongues above, the tips of the lowest feathers below. The corner under a tongue has a dogbone, so the tongue
    /// goes down to the end of its groove.
    pub fn outline(self) -> Vec<Pt> {
        let (l, r) = ((WING_LONG - BODY) / 2.0, (WING_LONG + BODY) / 2.0);
        let bone = |u: f64, out: f64| {
            let (r, h) = (3.05, 3.05 / SQRT_2);
            // half a circle through the corner, from the side of the wing to under the tongue
            (0..=16).map(move |i| {
                let a = std::f64::consts::PI * (0.25 - 1.0 + f64::from(i) / 16.0);
                let (x, y) = (r * a.sin(), r * a.cos());
                [u + out * (h + x), self.rest() - h + y]
            })
        };
        let mut p = vec![];
        p.extend(bone(r, 1.0));
        p.extend([
            [WING_LONG, self.rest()],
            [WING_LONG, self.width()],
            [0.0, self.width()],
            [0.0, self.rest()],
        ]);
        p.extend(bone(l, -1.0).collect::<Vec<_>>().into_iter().rev());
        let n = FEATHERS * 28;
        p.extend((0..=n).map(|i| {
            let u = l + (r - l) * i as f64 / n as f64;
            [u, Self::eave(u)]
        }));
        p
    }
    /// The quill of every whole feather: from near its tip up to where the next row covers it.
    pub fn quills(self) -> Vec<[Pt; 2]> {
        let w = BODY / FEATHERS as f64;
        let mut all = vec![];
        for k in 0.. {
            let tip = k as f64 * ROW;
            let end = (tip + ROW + TIP - 3.0).min(self.carved_to() - 1.0);
            if end < tip + 14.0 {
                break;
            }
            let shift = if k % 2 == 0 { 0.5 } else { 1.0 };
            for i in 0..FEATHERS - k % 2 {
                let u = (WING_LONG - BODY) / 2.0 + (i as f64 + shift) * w;
                all.push([[u, tip + 4.0], [u, end]]);
            }
        }
        all
    }
}
