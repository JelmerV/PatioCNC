//! The robin feeder's dimensions and shapes, in the frame of the feeder: X to the right as you look the robin in the face, Y from
//! the front panel to the back one, Z up from its lowest point, all in mm.
//!
//! Every part is cut from one face of one board. So the parts meet in tenons that go right through the panels, never in grooves, and
//! the two panels are the same but for their carving. The roof is a right angle: the edge of one wing butts squarely against the
//! underside of the other and nothing needs a bevel. `a = (x + z) / √2` is the distance across the right wing's plane and
//! `b = (z − x) / √2` the one along it; the left wing is the mirror image.
use patiocnc_core::curve::Contour;
use std::f64::consts::SQRT_2;

pub type Pt = [f64; 2];

/// The board, and the cutter that every inside corner has to take.
pub const BOARD: Pt = [800.0, 400.0];
pub const T: f64 = 12.0;
pub const CUTTER: f64 = 6.0;
/// Between the inner faces of the two panels: the length of the tray and the wings without their tenons.
pub const LONG: f64 = 190.0;
/// How much wider a mortise is than its tenon.
pub const PLAY: f64 = 0.3;

/// The inner planes of the wings meet at this height above the middle of the tray.
pub const APEX: f64 = 205.0;
/// `b` of the lower and the upper edge of a wing's tenon; the eave is at `b` = 0.
pub const WING_TENON: Pt = [42.0, 64.0];
/// How far the right wing reaches past the left one at the ridge.
pub const DRIP: f64 = 4.0;

/// The tray: its top, half its width, and the two feet (tenons) on each end.
pub const TRAY_TOP: f64 = 44.0;
pub const TRAY_HALF: f64 = 88.0;
pub const FOOT_AT: f64 = 27.0;
pub const FOOT: f64 = 30.0;
/// How far the middle toe sticks out of the panel.
pub const TOE: f64 = 12.0;

/// The beam under the ridge, on its edge: its lower and upper side, and how far its front end, the beak, sticks out.
pub const BEAM: Pt = [180.7, 198.7];
pub const BEAK: f64 = 26.0;
pub const CORD: Pt = [0.0, 258.0];
pub const EYE: Pt = [26.0, 214.0];
pub const EYE_WIDE: f64 = 13.0;
/// How deep the breast is, and the width of the rim that stays round the beak.
pub const POCKET: f64 = 2.5;
pub const COLLAR: f64 = 3.2;

/// The point of the front view at `a` across the right wing's plane and `b` along it; `side` −1 for the left wing.
pub fn on_wing(side: f64, a: f64, b: f64) -> Pt {
    [side * (a - b) / SQRT_2, (a + b) / SQRT_2]
}
/// The inner face of a wing.
pub fn inner() -> f64 {
    APEX / SQRT_2
}

/// The corners of every mortise in a panel, without the play: the feet, the wings and the beam.
pub fn mortises(play: f64) -> Vec<(&'static str, [Pt; 4])> {
    let p = play / 2.0;
    let mut all = vec![];
    for (side, foot, wing) in [
        (1.0, "Mortise, right foot", "Mortise, right wing"),
        (-1.0, "Mortise, left foot", "Mortise, left wing"),
    ] {
        let (c, w) = (side * FOOT_AT, FOOT / 2.0 + p);
        let (z0, z1) = (TRAY_TOP - T - p, TRAY_TOP + p);
        all.push((foot, [[c - w, z0], [c + w, z0], [c + w, z1], [c - w, z1]]));
        let (a0, a1) = (inner() - p, inner() + T + p);
        let (b0, b1) = (WING_TENON[0] - p, WING_TENON[1] + p);
        let q = |a, b| on_wing(side, a, b);
        all.push((wing, [q(a0, b0), q(a1, b0), q(a1, b1), q(a0, b1)]));
    }
    let (x, z0, z1) = (T / 2.0 + p, BEAM[0] - p, BEAM[1] + p);
    all.push(("Mortise, beam", [[-x, z0], [x, z0], [x, z1], [-x, z1]]));
    all
}
/// From `p` to the nearest edge of a mortise; 0 inside one.
pub fn to_mortise(p: Pt) -> f64 {
    let far = |q: &[Pt; 4]| {
        let (mut inside, mut best) = (true, f64::INFINITY);
        let turn =
            (q[1][0] - q[0][0]) * (q[2][1] - q[1][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[1][0]);
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            inside &= (d[0] * e[1] - d[1] * e[0]) * turn >= 0.0;
            let t = ((d[0] * e[0] + d[1] * e[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
            best = best.min((e[0] - t * d[0]).hypot(e[1] - t * d[1]));
        }
        if inside {
            0.0
        } else {
            best
        }
    };
    let all = mortises(PLAY);
    all.iter().map(|m| far(&m.1)).fold(f64::INFINITY, f64::min)
}

/// A tenon on a shoulder from `s0` to `s1`, as (along the shoulder, out from it): `end` is what it looks like past the reliefs. The
/// reliefs, half circles for the cutter, are taken out of the tenon, so they stay hidden in the panel and the shoulder sits tight.
fn tenon(s0: f64, s1: f64, end: Vec<Pt>) -> Vec<Pt> {
    let r = CUTTER / 2.0 + 0.15;
    let arc = |i: i32| {
        let a = std::f64::consts::PI * f64::from(i) / 16.0;
        (r * a.sin(), r - r * a.cos())
    };
    let mut p: Vec<Pt> = (0..=16).map(arc).map(|(d, e)| [s0 + d, e]).collect();
    p.extend(end);
    p.extend((0..=16).rev().map(arc).map(|(d, e)| [s1 - d, e]));
    p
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

/// The red breast: it goes round the eyes, dips above the beak, passes between the wings and fills the chest.
pub fn breast() -> Contour {
    mirrored(
        [0.0, 226.0],
        &[
            ([7.0, 234.0], [16.0, 239.0], [27.0, 239.0]),
            ([42.0, 239.0], [49.0, 221.0], [49.0, 200.0]),
            ([49.0, 176.0], [50.0, 156.0], [54.0, 128.0]),
            ([58.0, 100.0], [32.0, 80.0], [0.0, 80.0]),
        ],
    )
}

/// The little feathers on the belly: strokes from their upper to their lower end, in rows that follow the breast.
pub fn belly() -> Vec<[Pt; 3]> {
    let mut all = vec![];
    // rows on ellipses round the middle of the breast: half width, half height, how many, how far to each side (degrees)
    for (w, h, n, reach) in [
        (64.0, 68.0, 15, 78.0),
        (73.0, 80.0, 14, 70.0),
        (77.0, 92.0, 13, 58.0),
        (76.0, 104.0, 12, 48.0),
    ] {
        for i in 0..n {
            let a = (-reach + 2.0 * reach * i as f64 / (n - 1) as f64).to_radians();
            let p = [w * a.sin(), 137.0 - h * a.cos()];
            let (dx, dz) = (0.55 * a.sin(), -a.cos());
            let l = (dx * dx + dz * dz).sqrt();
            let q = |s: f64, bow: f64| {
                [
                    p[0] + s * dx / l + bow * dz / l,
                    p[1] + s * dz / l - bow * dx / l,
                ]
            };
            let stroke = [q(-5.0, 0.0), q(0.0, 0.9 * -a.sin()), q(5.0, 0.0)];
            if stroke.iter().all(|&c| to_mortise(c) > 4.0) {
                all.push(stroke);
            }
        }
    }
    all
}

/// The branch on the back, open at the top: the stem of its right half from below, its leaves (root and tip) and its berries.
pub struct Wreath {
    pub stem: Vec<Pt>,
    pub leaves: Vec<[Pt; 2]>,
    pub berries: Vec<Pt>,
}
pub fn wreath() -> Wreath {
    let (c, r) = ([0.0, 130.0], 61.0);
    let at = |deg: f64, r: f64| {
        let a = deg.to_radians();
        [c[0] + r * a.sin(), c[1] - r * a.cos()]
    };
    let mut w = Wreath {
        stem: (0..=40)
            .map(|i| at(2.0 + 74.0 * i as f64 / 40.0, r))
            .collect(),
        leaves: vec![],
        berries: vec![],
    };
    for i in 0..5 {
        let d = 8.0 + 14.0 * f64::from(i);
        let far = 15.0 - 0.6 * f64::from(i);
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
    w.leaves.push([at(78.0, r), at(92.0, r - 2.0)]);
    w
}

/// One wing, as it lies on the sheet with its outside up: U along the roof from the end of its tenon, V up from the eave.
#[derive(Clone, Copy, PartialEq)]
pub struct Wing {
    /// Which side it hangs on: 1 right (the one that covers the edge of the other), −1 left.
    pub side: f64,
}
/// Feathers in a row, their length down the roof between two rows, and how far their tips are rounded.
pub const FEATHERS: usize = 7;
pub const FEATHER: f64 = LONG / FEATHERS as f64;
pub const ROW: f64 = 25.0;
pub const TIP: f64 = 11.5;
/// Where the wing's body starts and ends.
pub const BODY: Pt = [T, T + LONG];
pub const WING_LONG: f64 = LONG + 2.0 * T;

impl Wing {
    /// From the eave to the upper edge.
    pub fn width(self) -> f64 {
        if self.side > 0.0 {
            inner() + T + DRIP
        } else {
            inner() - 0.3
        }
    }
    /// The eave at `u`: the tips of the lowest feathers, with the notches between them as round as the cutter leaves them.
    fn eave(u: f64) -> f64 {
        const R: f64 = CUTTER / 2.0 + 0.1;
        let edge = |u: f64| {
            let f = (u - BODY[0]) / FEATHER;
            TIP * (2.0 * (f - f.floor()) - 1.0).powi(2)
        };
        let disc = |x: f64| (R * R - x * x).max(0.0).sqrt();
        let steps = |c: f64| (-31..=31).map(move |i| (c + f64::from(i) * 0.1, f64::from(i) * 0.1));
        let centre = |c: f64| {
            steps(c)
                .filter(|(x, _)| (BODY[0]..BODY[1]).contains(x))
                .map(|(x, o)| edge(x) - disc(o))
                .fold(f64::INFINITY, f64::min)
        };
        steps(u)
            .map(|(c, o)| centre(c) + disc(o))
            .filter(|v| v.is_finite())
            .fold(f64::NEG_INFINITY, f64::max)
    }
    /// Its outline: a tenon at each end, the tips of the lowest feathers below.
    pub fn outline(self) -> Vec<Pt> {
        let [l, r] = BODY;
        let [t0, t1] = WING_TENON;
        let side = tenon(t0, t1, vec![[t0, T], [t1, T]]);
        let n = FEATHERS * 28;
        let mut p: Vec<Pt> = (0..=n)
            .map(|i| l + (r - l) * i as f64 / n as f64)
            .map(|u| [u, Self::eave(u)])
            .collect();
        p.extend(side.iter().map(|&[v, e]| [r + e, v]));
        p.extend([[r, self.width()], [l, self.width()]]);
        p.extend(side.iter().rev().map(|&[v, e]| [l - e, v]));
        p
    }
}

/// The carved lines of one feather, from its tip at the origin up: the shadow under its edge, its quill and its barbs.
pub fn feather() -> Vec<(&'static str, Contour)> {
    let (h, deep) = (FEATHER / 2.0, 2.9);
    // two parabolas between the notches beside the tip, `deep` apart in the middle
    let up = |mid: f64| TIP + (2.0 * mid - 2.0 * TIP) * 2.0 / 3.0;
    let blade = |a: Pt, b: Pt, w: f64| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        let q = |s: f64, o: f64| {
            [
                a[0] + s * d[0] - o * w * d[1] / l,
                a[1] + s * d[1] + o * w * d[0] / l,
            ]
        };
        Contour::new(a)
            .cubic(q(0.3, 0.75), q(0.7, 0.6), b)
            .cubic(q(0.7, -0.6), q(0.3, -0.75), a)
    };
    let mut all = vec![
        (
            "Feather edge",
            Contour::new([-h, TIP])
                .cubic([-h / 3.0, up(0.0)], [h / 3.0, up(0.0)], [h, TIP])
                .cubic([h / 3.0, up(deep)], [-h / 3.0, up(deep)], [-h, TIP]),
        ),
        ("Quill", blade([0.0, 7.0], [0.0, 31.0], 1.6)),
    ];
    for side in [1.0, -1.0] {
        for v in [10.5, 17.0] {
            let (a, b) = ([side * 1.9, v], [side * 7.2, v + 7.0]);
            all.push(("Barb", blade(a, b, 1.3)));
        }
    }
    all.into_iter()
        .map(|(n, c)| (n, c.close().expect("a drawn line is closed")))
        .collect()
}

/// The tray's outline as (X, Y) of the feeder: round corners, and on each end two tenons that end in toes.
pub fn tray() -> Vec<Pt> {
    let r = 12.0;
    let corner = |k: f64| {
        (0..=8).map(move |i| {
            let a = f64::from(i) * 11.25_f64.to_radians();
            [k * (TRAY_HALF - r + r * a.cos()), -r + r * a.sin()]
        })
    };
    // (x, out from the end), from the left corner to the right one
    let mut end: Vec<Pt> = corner(-1.0).collect();
    for side in [-1.0, 1.0] {
        let (s0, s1) = (side * FOOT_AT - FOOT / 2.0, side * FOOT_AT + FOOT / 2.0);
        end.extend(tenon(s0, s1, toes(s0)));
    }
    end.extend(corner(1.0).collect::<Vec<_>>().into_iter().rev());
    let mut p: Vec<Pt> = end.iter().map(|&[x, e]| [x, -e]).collect();
    p.extend(end.iter().rev().map(|&[x, e]| [x, LONG + e]));
    p
}
/// Three toes, from the tenon's edge at `s0` on; the gaps between them take the cutter.
fn toes(s0: f64) -> Vec<Pt> {
    let gap = CUTTER + 0.4;
    let (w, g) = ((FOOT - 2.0 * gap) / 6.0, gap / 2.0);
    let half = |c: Pt, r: f64, up: f64| {
        (0..=16).map(move |i| {
            let a = std::f64::consts::PI * f64::from(i) / 16.0;
            [c[0] - r * a.cos(), c[1] + up * r * a.sin()]
        })
    };
    let mut p = vec![];
    for (i, long) in [TOE - 3.5, TOE, TOE - 3.5].into_iter().enumerate() {
        let x = s0 + w + i as f64 * (2.0 * w + gap);
        p.extend(half([x, T + long - w], w, 1.0));
        if i < 2 {
            p.extend(half([x + w + g, T + 0.8 + g], g, -1.0));
        }
    }
    p
}

/// The trough: the rim round it, its depth, and the four places where it is open and the rain runs out.
pub const RIM: f64 = 9.0;
pub const TROUGH: f64 = 6.0;
pub const DRAINS: Pt = [26.0, LONG - 26.0];

/// The beam seen from the robin's left, as (from the tip of the beak, up from its lower side).
pub fn beam() -> Contour {
    let (h, end) = (BEAM[1] - BEAM[0], BEAK + LONG + 2.0 * T);
    Contour::new([BEAK, h])
        .line([end, h])
        .line([end, 0.0])
        .line([BEAK, 0.0])
        .cubic([15.0, 0.0], [6.0, 2.2], [1.0, 4.4])
        .cubic([-0.4, 5.2], [-0.3, 6.6], [1.2, 7.4])
        .cubic([8.0, 11.4], [16.0, h], [BEAK, h])
        .close()
        .expect("the beam is closed")
}
