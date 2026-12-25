//! The robin feeder's dimensions and shapes, in the frame of the feeder: X to the right as you look the robin in the face, Y from
//! the front panel to the back one, Z up from its lowest point, all in mm.
//!
//! Every part is cut from one face of one board. So the parts meet in tenons that go right through the panels, never in grooves, and
//! the two panels are the same but for their carving. The roof is a right angle and its wings are the same: their upper edges reach the
//! ridge at full thickness, and the maker takes 45° off the underside of each, so the feathers of both meet in one line.
//! `a = (x + z) / √2` is the distance across the right wing's plane and `b = (z − x) / √2` the one along it; the left wing is the
//! mirror image.
//!
//! The first feeder was built from 12 mm plywood. Its outlines were cut with an 8 mm end mill, which did not fit in reliefs drawn for a
//! 6 mm one: the corners stayed round and held every shoulder 1.4 mm off its panel. So whatever is cut round the outside is drawn for
//! 8 mm here, and takes any smaller cutter too.
use patiocnc_core::curve::Contour;
use std::f64::consts::SQRT_2;

pub type Pt = [f64; 2];

/// The board, the widest cutter that fits in the outlines, and the one for the mortises and the drains.
pub const BOARD: Pt = [650.0, 640.0];
pub const T: f64 = 12.0;
pub const CUTTER: f64 = 8.0;
pub const FINE: f64 = 4.0;
/// Between the inner faces of the two panels: the length of the tray and the wings without their tenons.
pub const LONG: f64 = 190.0;
/// How much wider a mortise is than its tenon.
pub const PLAY: f64 = 0.3;

/// The inner planes of the wings meet at this height above the middle of the tray.
pub const APEX: f64 = 240.0;
/// How far the lower edge of the eave is from the middle, on the underside of the wing.
pub const EAVE_AT: f64 = 116.0;
/// `b` of the lower and the upper edge of a wing's tenon.
pub const WING_TENON: Pt = [68.0, 90.0];

/// The tray: its top, half its width, and the two feet (tenons) on each end. A ring as thick as the board on top of it makes its edge higher.
pub const TRAY_TOP: f64 = 38.0;
pub const TRAY_HALF: f64 = 88.0;
pub const FOOT_AT: f64 = 27.0;
pub const FOOT: f64 = 33.0;
/// How far the middle toe sticks out of the panel.
pub const TOE: f64 = 15.0;

/// The beam under the ridge, on its edge: its lower and upper side, and how far its front end, the beak, sticks out.
pub const BEAM: Pt = [215.7, 233.7];
pub const BEAK: f64 = 26.0;
/// The cord goes through a small hole, and its knot lies in a wider one on the outside.
pub const CORD: Pt = [0.0, 286.0];
pub const KNOT: f64 = 7.0;
pub const EYE: Pt = [26.0, 249.0];
pub const EYE_WIDE: f64 = 13.0;
/// How deep the breast is, and the width of the rim that stays round the beak.
pub const POCKET: f64 = 2.5;
pub const COLLAR: f64 = 4.0;

/// The point of the front view at `a` across the right wing's plane and `b` along it; `side` −1 for the left wing.
pub fn on_wing(side: f64, a: f64, b: f64) -> Pt {
    [side * (a - b) / SQRT_2, (a + b) / SQRT_2]
}
/// The inner face of a wing.
pub fn inner() -> f64 {
    APEX / SQRT_2
}
/// `b` of the eave.
pub fn eave() -> f64 {
    inner() - EAVE_AT * SQRT_2
}
/// How high the lowest edge of the roof hangs above the ring on the tray: the way in for a bird.
pub fn way_in() -> f64 {
    APEX - EAVE_AT - (TRAY_TOP + T)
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
/// reliefs, half circles for the cutter, are taken out of the tenon, so they stay hidden in the panel. They reach a hair below the
/// shoulder too: nothing in the corner can hold it off the panel.
fn tenon(s0: f64, s1: f64, end: Vec<Pt>) -> Vec<Pt> {
    let (r, below) = (CUTTER / 2.0 + 0.2, 0.25);
    // round (0, r − below), from the shoulder to the side of the tenon
    let from = ((r - below) / r).acos();
    let arc = |i: i32| {
        let a = from + (std::f64::consts::PI - from) * f64::from(i) / 24.0;
        (r * a.sin(), r - below - r * a.cos())
    };
    // where the relief meets the shoulder outside the tenon
    let start = |i: i32| {
        let a = -from + 2.0 * from * f64::from(i) / 4.0;
        (r * a.sin(), r - below - r * a.cos())
    };
    let all: Vec<(f64, f64)> = (0..4).map(start).chain((0..=24).map(arc)).collect();
    let mut p: Vec<Pt> = all.iter().map(|&(d, e)| [s0 + d, e]).collect();
    p.extend(end);
    p.extend(all.iter().rev().map(|&(d, e)| [s1 - d, e]));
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
        [0.0, 300.0],
        &[
            ([38.0, 300.0], [62.0, 270.0], [72.0, 232.0]),
            ([82.0, 194.0], [94.0, 160.0], [94.0, 116.0]),
            ([94.0, 46.0], [60.0, 0.0], [0.0, 0.0]),
        ],
    )
}

/// The red breast: it goes round the eyes, dips above the beak, passes between the wings and fills the chest.
pub fn breast() -> Contour {
    mirrored(
        [0.0, 261.0],
        &[
            ([7.0, 269.0], [16.0, 274.0], [27.0, 274.0]),
            ([42.0, 274.0], [48.0, 256.0], [48.0, 235.0]),
            ([48.0, 206.0], [51.0, 180.0], [54.0, 148.0]),
            ([57.4, 111.7], [32.0, 84.0], [0.0, 84.0]),
        ],
    )
}

/// The little feathers on the belly: strokes from their upper to their lower end. Three rows follow the lower edge of the breast at the
/// same distance from each other, the feathers of each stand between those of the row above it, and each row is shorter than the last.
pub fn belly() -> Vec<[Pt; 3]> {
    const STEP: f64 = 9.5;
    let mut all = vec![];
    // how far below the breast, and the angle of the last feather in steps
    for (d, last) in [(10.0, 8.0), (21.5, 6.5), (33.0, 5.0)] {
        for i in 0..=(2.0 * last) as i32 {
            let a = ((f64::from(i) - last) * STEP).to_radians();
            let p = [(54.0 + d) * a.sin(), 148.0 - (64.0 + d) * a.cos()];
            // they hang down, and fan out a little to the sides
            let (dx, dz) = ((a / 2.0).sin(), -(a / 2.0).cos());
            let bow = -0.9 * a.sin();
            let q = |s: f64, bow: f64| [p[0] + s * dx + bow * dz, p[1] + s * dz - bow * dx];
            all.push([q(-5.0, 0.0), q(0.0, bow), q(5.0, 0.0)]);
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
    let (c, r) = ([0.0, 140.0], 63.0);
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

/// One wing, as it lies on the sheet with its outside up: U along the roof from the end of its tenon, V up from the eave. Both are the same.
pub struct Wing;
/// Feathers in a row, and how far their tips are rounded.
pub const FEATHERS: usize = 7;
pub const FEATHER: f64 = LONG / FEATHERS as f64;
pub const TIP: f64 = 11.5;
/// How far the feathers stay from the edges of the wing.
pub const MARGIN: f64 = 3.0;
/// Where the wing's body starts and ends.
pub const BODY: Pt = [T, T + LONG];
pub const WING_LONG: f64 = LONG + 2.0 * T;

impl Wing {
    /// From the eave to the ridge, along the outside.
    pub fn width() -> f64 {
        inner() + T - eave()
    }
    /// From one row of feathers to the next: the edge of the seventh lies whole along the ridge, where the two wings meet.
    pub fn row() -> f64 {
        (Self::width() - TIP - MARGIN - 0.4) / 6.0
    }
    /// The lower and the upper edge of its tenon.
    pub fn tenon() -> Pt {
        WING_TENON.map(|b| b - eave())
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
    pub fn outline() -> Vec<Pt> {
        let [l, r] = BODY;
        let [t0, t1] = Self::tenon();
        let side = tenon(t0, t1, vec![[t0, T], [t1, T]]);
        let n = FEATHERS * 28;
        let mut p: Vec<Pt> = (0..=n)
            .map(|i| l + (r - l) * i as f64 / n as f64)
            .map(|u| [u, Self::eave(u)])
            .collect();
        p.extend(side.iter().map(|&[v, e]| [r + e, v]));
        p.extend([[r, Self::width()], [l, Self::width()]]);
        p.extend(side.iter().rev().map(|&[v, e]| [l - e, v]));
        p
    }
}

/// The carved lines of one feather, from its tip at the origin up: the shadow under its edge, its quill and its barbs.
pub fn feather() -> Vec<(&'static str, Contour)> {
    let (h, deep) = (FEATHER / 2.0, 4.4);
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
        ("Quill", blade([0.0, 6.5], [0.0, 31.5], 2.8)),
    ];
    for side in [1.0, -1.0] {
        for v in [10.5, 17.0] {
            let (a, b) = ([side * 2.4, v], [side * 8.2, v + 7.6]);
            all.push(("Barb", blade(a, b, 2.3)));
        }
    }
    all.into_iter()
        .map(|(n, c)| (n, c.close().expect("a drawn line is closed")))
        .collect()
}

/// The round corner of the tray and its ring at the end of side `k`, as (x, out from the end).
fn corner(k: f64) -> impl DoubleEndedIterator<Item = Pt> {
    let r = 12.0;
    (0..=12).map(move |i| {
        let a = f64::from(i) * 7.5_f64.to_radians();
        [k * (TRAY_HALF - r + r * a.cos()), -r + r * a.sin()]
    })
}
/// An outline as (X, Y) of the feeder from its front end, given from the left corner to the right one; the back end is the same.
fn both_ends(end: &[Pt], y0: f64, y1: f64) -> Vec<Pt> {
    let front = end.iter().map(|&[x, e]| [x, y0 - e]);
    front
        .chain(end.iter().rev().map(|&[x, e]| [x, y1 + e]))
        .collect()
}
/// The tray's outline: round corners, and on each end two tenons that end in toes.
pub fn tray() -> Vec<Pt> {
    let mut end: Vec<Pt> = corner(-1.0).collect();
    for side in [-1.0, 1.0] {
        let (s0, s1) = (side * FOOT_AT - FOOT / 2.0, side * FOOT_AT + FOOT / 2.0);
        end.extend(tenon(s0, s1, toes(s0)));
    }
    end.extend(corner(1.0).rev());
    both_ends(&end, 0.0, LONG)
}
/// The ring that is glued on the tray, a little shorter so that it never holds the panels apart.
pub fn ring() -> Vec<Pt> {
    let end: Vec<Pt> = corner(-1.0).chain(corner(1.0).rev()).collect();
    both_ends(&end, RING_PLAY, LONG - RING_PLAY)
}
pub const RING_PLAY: f64 = 0.3;
/// Three toes, from the tenon's edge at `s0` on: round tips, and between them round gaps as wide as the cutter that touch both.
fn toes(s0: f64) -> Vec<Pt> {
    const TIP: f64 = 3.1;
    const SHORTER: f64 = 3.0;
    let gap = CUTTER / 2.0 + 0.2;
    let mid = s0 + FOOT / 2.0;
    // the middles of the outer and the middle tip, and of the gap that touches both circles
    let (o, m) = ([s0 + TIP, T + TOE - SHORTER - TIP], [mid, T + TOE - TIP]);
    let (d, far) = ([m[0] - o[0], m[1] - o[1]], TIP + gap);
    let l = d[0].hypot(d[1]);
    let h = (far * far - l * l / 4.0).max(0.0).sqrt();
    let g = [
        (o[0] + m[0]) / 2.0 - h * d[1] / l,
        (o[1] + m[1]) / 2.0 + h * d[0] / l,
    ];
    let angle = |from: Pt, to: Pt| (to[1] - from[1]).atan2(to[0] - from[0]);
    let up = |a: f64| if a < 0.0 { a + TAU } else { a };
    let arc = |c: Pt, r: f64, a0: f64, a1: f64| {
        (0..=16).map(move |i| {
            let a = a0 + (a1 - a0) * f64::from(i) / 16.0;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
    };
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let mut p: Vec<Pt> = arc(o, TIP, PI, angle(o, g)).collect();
    p.extend(arc(g, gap, angle(g, o), angle(g, m)));
    p.extend(arc(m, TIP, up(angle(m, g)), FRAC_PI_2));
    let mirror: Vec<Pt> = p.iter().rev().map(|&[x, e]| [2.0 * mid - x, e]).collect();
    p.extend(mirror);
    p
}

/// The trough: the rim round it (the ring is as wide), its depth, and the four places where the rain runs out under the ring, so narrow
/// that most of the seed stays in.
pub const RIM: f64 = 9.0;
pub const TROUGH: f64 = 7.0;
pub const DRAIN: f64 = FINE + 0.4;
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
