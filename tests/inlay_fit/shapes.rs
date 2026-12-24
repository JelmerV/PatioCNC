//! Shapes to inlay: the ones that went wrong before, and a drawer of others for the search.
use super::pairs::{mill, vbit, Job};
use super::surface::P2;

pub fn rect(w: f64, h: f64) -> Vec<P2> {
    vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
}

/// A regular polygon of `n` corners with its corners on a circle of radius `r` round `c`, the first at `turn` degrees.
pub fn polygon(c: P2, r: f64, n: usize, turn: f64) -> Vec<P2> {
    (0..n)
        .map(|k| {
            let a = (turn + 360.0 * k as f64 / n as f64).to_radians();
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// A circle as the app reads a curve: chords no further than 0.002 mm from it.
pub fn circle(c: P2, r: f64) -> Vec<P2> {
    let n = (std::f64::consts::PI / (1.0 - 0.002 / r).acos()).ceil() as usize;
    polygon(c, r, n.max(24), 0.0)
}

/// A star with `n` points: sharp corners outside, blunt ones inside.
pub fn star(c: P2, outer: f64, inner: f64, n: usize) -> Vec<P2> {
    (0..2 * n)
        .map(|k| {
            let a = (90.0 + 180.0 * k as f64 / n as f64).to_radians();
            let r = if k % 2 == 0 { outer } else { inner };
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// What the toolpath hunt found (W5, W6, W9), each in its smallest form, with the app's defaults: 60 degree bit, 1/8 inch end
/// mill, 3 mm deep.
pub fn known() -> Vec<Job> {
    let diagonal = ([12.9, 12.9], [20.0, 20.0]);
    let mut v = vec![
        Job::new("stroke 5 mm wide", vec![rect(40.0, 5.0)]).look([17.0, 12.5], [17.0, 20.5]),
        Job::new("stroke 6.6 mm wide", vec![rect(40.0, 6.6)]).look([17.3, 12.5], [17.3, 22.1]),
        Job::new("square 20 mm", vec![rect(20.0, 20.0)]).look(diagonal.0, diagonal.1),
        Job::new("triangle 24 mm", vec![polygon([0.0, 0.0], 14.0, 3, 90.0)])
            .look([26.124, 36.5], [26.124, 26.0]),
        Job::new(
            "plug with a 2.5 mm hole",
            vec![circle([0.0, 0.0], 12.0), circle([0.0, 0.0], 1.25)],
        )
        .look([21.0, 26.0], [31.0, 26.0]),
        Job::new(
            "plug with a 12 mm hole",
            vec![circle([0.0, 0.0], 14.0), circle([0.0, 0.0], 6.0)],
        )
        .look([13.0, 28.0], [43.0, 28.0]),
    ];
    let mut tipped =
        Job::new("square 20 mm, 0.25 mm tip", vec![rect(20.0, 20.0)]).look(diagonal.0, diagonal.1);
    tipped.vbit = vbit(60.0, 6.35, 0.25);
    v.push(tipped);
    let mut blunt = Job::new(
        "stroke 5 mm wide, 20 degree bit 0.1 mm tip",
        vec![rect(40.0, 5.0)],
    )
    .look([17.0, 12.5], [17.0, 20.5]);
    blunt.vbit = vbit(20.0, 3.175, 0.1);
    blunt.mill = mill(2.0);
    v.push(blunt);
    v
}
