//! Shapes to inlay: the ones that went wrong before, and a drawer of others for the search.
use super::pairs::{mill, vbit, Job};
use super::surface::P2;
use crate::toolpath_hunt::jobs::Rng;
use patiocnc_core::text::{text_loops, Align, TextStyle};

const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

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

/// An outline with square inside corners: an L, a T or a U whose arms are `arm` wide.
pub fn bent(kind: usize, w: f64, h: f64, arm: f64) -> Vec<P2> {
    match kind % 3 {
        0 => vec![
            [0.0, 0.0],
            [w, 0.0],
            [w, arm],
            [arm, arm],
            [arm, h],
            [0.0, h],
        ],
        1 => {
            let (a, b) = ((w - arm) / 2.0, (w + arm) / 2.0);
            vec![
                [a, 0.0],
                [b, 0.0],
                [b, h - arm],
                [w, h - arm],
                [w, h],
                [0.0, h],
                [0.0, h - arm],
                [a, h - arm],
            ]
        }
        _ => vec![
            [0.0, 0.0],
            [w, 0.0],
            [w, h],
            [w - arm, h],
            [w - arm, arm],
            [arm, arm],
            [arm, h],
            [0.0, h],
        ],
    }
}

/// Two discs of radius `r`, `apart` between their centres, joined by a neck `neck` wide.
pub fn dumbbell(r: f64, apart: f64, neck: f64) -> Vec<P2> {
    let a = (neck / 2.0 / r).asin();
    let n = 48;
    let arc = |c: f64, from: f64, to: f64| {
        (0..=n).map(move |k| {
            let t = from + (to - from) * k as f64 / n as f64;
            [c + r * t.cos(), r * t.sin()]
        })
    };
    use std::f64::consts::PI;
    arc(0.0, a, 2.0 * PI - a)
        .chain(arc(apart, PI + a, 3.0 * PI - a))
        .collect()
}

/// An ellipse, or with `wave` a wavy blob round it: smooth, with hollow and bulging parts.
pub fn blob(a: f64, b: f64, wave: f64, lobes: usize) -> Vec<P2> {
    let n = 240;
    (0..n)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / n as f64;
            let f = 1.0 + wave * (lobes as f64 * t).cos();
            [a * f * t.cos(), b * f * t.sin()]
        })
        .collect()
}

/// A word in the app's own font, capitals `size` high: every outline of every letter.
pub fn letters(text: &str, size: f64) -> Vec<Vec<P2>> {
    text_loops(
        INTER,
        0,
        text,
        TextStyle::plain(size, 0.0, Align::Left),
        [0.0, 0.0],
        None,
    )
    .expect("text")
    .iter()
    .map(|l| {
        l.pts
            .chunks(2)
            .map(|c| [c[0] as f64 / 1000.0, c[1] as f64 / 1000.0])
            .collect()
    })
    .collect()
}

/// The inlay of the app's own sample, the diamond inlay sign (website/gallery), as it is drawn there: four shapes with curves
/// and points, 2.5 mm deep.
pub fn sample_sign() -> Job {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../website/gallery/diamond-inlay-sign.project.json"
    ))
    .unwrap();
    let data = &file["data"];
    let op = data["ops"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["p"]["type"] == "inlay")
        .unwrap()["id"]
        .clone();
    let shapes: Vec<Vec<P2>> = data["loops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["op"] == op)
        .map(|l| {
            let n: Vec<f64> = l["pts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap() / 1000.0)
                .collect();
            n.chunks(2).map(|c| [c[0], c[1]]).collect()
        })
        .collect();
    assert!(!shapes.is_empty());
    let mut job = Job::new("the diamond inlay sign's inlay", shapes);
    job.depth = 2.5;
    job
}

/// The sine of half the angle of the sharpest corner of the outlines (1 when they have none): a plug that stays up leaves a
/// gap that much longer in that corner than along a wall.
pub fn sharpest(shapes: &[Vec<P2>]) -> f64 {
    let mut least = 1.0f64;
    for l in shapes {
        let n = l.len();
        for i in 0..n {
            let (a, b, c) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
            let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let turn = (u[0] * w[1] - u[1] * w[0])
                .atan2(u[0] * w[0] + u[1] * w[1])
                .abs();
            if turn > 0.26 {
                least = least.min(((std::f64::consts::PI - turn) / 2.0).sin());
            }
        }
    }
    least
}

fn turned(shapes: Vec<Vec<P2>>, deg: f64) -> Vec<Vec<P2>> {
    let (s, c) = deg.to_radians().sin_cos();
    shapes
        .into_iter()
        .map(|l| {
            l.into_iter()
                .map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c])
                .collect()
        })
        .collect()
}

/// The job of one seed: a shape from the drawer, turned, with bits, depth, room, end mill, unit and blank a person might choose.
pub fn drawn(seed: u64) -> Job {
    let mut r = Rng::new(seed ^ 0x1A1A);
    let kind = r.i(0, 13);
    let (name, shapes): (&str, Vec<Vec<P2>>) = match kind {
        0 => (
            "stroke",
            vec![rect(r.f(15.0, 40.0, 1.0), r.f(1.0, 9.0, 0.1))],
        ),
        1 => (
            "polygon",
            vec![polygon(
                [0.0, 0.0],
                r.f(5.0, 16.0, 0.5),
                r.i(3, 8),
                r.f(0.0, 90.0, 1.0),
            )],
        ),
        2 => {
            let o = r.f(8.0, 16.0, 0.5);
            (
                "star",
                vec![star([0.0, 0.0], o, o * r.f(0.3, 0.7, 0.05), r.i(4, 7))],
            )
        }
        3 => ("disc", vec![circle([0.0, 0.0], r.f(1.5, 14.0, 0.25))]),
        4 => {
            let o = r.f(8.0, 15.0, 0.5);
            (
                "ring",
                vec![
                    circle([0.0, 0.0], o),
                    circle([0.0, 0.0], r.f(0.4, o - 2.0, 0.1)),
                ],
            )
        }
        5 => {
            let o = r.f(12.0, 16.0, 0.5);
            let h = r.f(6.0, o - 2.5, 0.5);
            (
                "ring with an island",
                vec![
                    circle([0.0, 0.0], o),
                    circle([0.0, 0.0], h),
                    polygon([0.0, 0.0], r.f(1.5, h - 1.5, 0.25), r.i(3, 6), 10.0),
                ],
            )
        }
        6 => {
            let (w, h) = (r.f(14.0, 30.0, 1.0), r.f(14.0, 30.0, 1.0));
            ("bent", vec![bent(r.i(0, 2), w, h, r.f(1.5, 6.0, 0.1))])
        }
        7 => {
            let rad = r.f(4.0, 8.0, 0.5);
            (
                "neck",
                vec![dumbbell(
                    rad,
                    rad * 2.0 + r.f(2.0, 12.0, 0.5),
                    r.f(0.6, 5.0, 0.1),
                )],
            )
        }
        8 => {
            let a = r.f(8.0, 18.0, 0.5);
            (
                "blob",
                vec![blob(
                    a,
                    a * r.f(0.3, 1.0, 0.05),
                    r.pick(&[0.0, 0.1, 0.2, 0.3]),
                    r.i(2, 6),
                )],
            )
        }
        9 => (
            "letters",
            letters(
                r.pick(&["Ag", "R&", "8k", "Wy", "e%", "QB", "is"]),
                r.f(8.0, 22.0, 1.0),
            ),
        ),
        10 => {
            // two shapes with a narrow wall of the pocket between them
            let (w, h, gap) = (r.f(6.0, 14.0, 0.5), r.f(8.0, 20.0, 0.5), r.f(0.3, 4.0, 0.1));
            let mut b = rect(w, h);
            b.iter_mut().for_each(|p| p[0] += w + gap);
            ("neighbours", vec![rect(w, h), b])
        }
        11 => {
            // a plug with a slot in it
            let (w, h) = (r.f(16.0, 30.0, 1.0), r.f(10.0, 20.0, 1.0));
            let (sw, sh) = (r.f(0.5, 4.0, 0.1), r.f(3.0, h - 4.0, 0.5));
            let mut slot = rect(sw, sh);
            slot.iter_mut().for_each(|p| {
                p[0] += (w - sw) / 2.0;
                p[1] += (h - sh) / 2.0;
            });
            ("slotted", vec![rect(w, h), slot])
        }
        12 => {
            // a wedge: one corner as sharp as a person draws
            let (l, half) = (r.f(15.0, 30.0, 1.0), r.f(4.0, 30.0, 1.0).to_radians());
            (
                "wedge",
                vec![vec![[0.0, 0.0], [l, -l * half.tan()], [l, l * half.tan()]]],
            )
        }
        _ => {
            let (w, h) = (r.f(10.0, 30.0, 1.0), r.f(10.0, 30.0, 1.0));
            ("rectangle", vec![rect(w, h)])
        }
    };
    let shapes = turned(
        shapes,
        if r.chance(0.5) {
            r.f(0.0, 90.0, 1.0)
        } else {
            0.0
        },
    );
    let mut job = Job::new(name, shapes);
    let (angle, dia) = r.pick(&[
        (60.0, 6.35),
        (60.0, 12.7),
        (90.0, 12.7),
        (90.0, 6.35),
        (30.0, 6.35),
        (45.0, 6.0),
        (20.0, 3.175),
    ]);
    job.vbit = vbit(angle, dia, r.pick(&[0.0, 0.0, 0.0, 0.0, 0.05, 0.1, 0.25]));
    job.vbit.pd = r.pick(&[0.5, 1.0, 2.0, 2.0, 6.0]);
    job.mill = mill(r.pick(&[1.0, 2.0, 3.175, 3.175, 6.0]));
    job.depth = r.f(1.0, 5.0, 0.5);
    job.gap = r.pick(&[
        None,
        None,
        Some(0.2),
        Some(0.3),
        Some(0.5),
        Some(1.0),
        Some(0.0),
    ]);
    job.blank = r.pick(&[None, None, Some(8.0), Some(18.0)]);
    job.inch = r.chance(0.25);
    job.name = format!(
        "{seed}: {name}, {} deg bit {} mm tip {}, pass {}, mill {}, {} deep, room {:?}, blank {:?}{}",
        job.vbit.angle,
        job.vbit.dia,
        job.vbit.tip,
        job.vbit.pd,
        job.mill.dia,
        job.depth,
        job.gap,
        job.blank,
        if job.inch { ", inch" } else { "" }
    );
    job
}

/// The short set of the normal tests: one of each thing that went wrong before and that the search found, with sharp bits,
/// so each must close to [`super::TIGHT`].
pub fn fixed() -> Vec<Job> {
    let mut v = vec![
        Job::new("stroke 6.6 mm wide", vec![rect(24.0, 6.6)]),
        Job::new("triangle", vec![polygon([0.0, 0.0], 10.0, 3, 90.0)]),
        Job::new(
            "ring with a 2.5 mm hole",
            vec![circle([0.0, 0.0], 8.0), circle([0.0, 0.0], 1.25)],
        ),
        Job::new("letter with a notch", vec![bent(2, 14.0, 12.0, 4.0)]),
        Job::new("stroke that closes before the depth", vec![rect(20.0, 2.0)]),
    ];
    let mut steep = Job::new(
        "star, 30 degree bit in steps of 0.5 mm, inch, own blank",
        vec![star([0.0, 0.0], 9.0, 4.0, 5)],
    );
    steep.vbit = vbit(30.0, 6.35, 0.0);
    steep.vpass = Some(0.5);
    steep.blank = Some(8.0);
    steep.inch = true;
    v.push(steep);
    // found by the independent review: waste in a bay of the plug, cleared by rings 0.07 mm apart, and a floor corner that a
    // wide end mill leaves standing between two walls; both asked the V-bit for more than its pass depth
    let mut bay = Job::new(
        "letter with a notch, 20 degree bit in steps of 0.5 mm",
        vec![bent(2, 14.0, 12.0, 4.0)],
    );
    bay.vbit = vbit(20.0, 3.175, 0.0);
    bay.vbit.pd = 0.5;
    v.push(bay);
    let mut corner = Job::new(
        "square, 30 degree bit in steps of 0.5 mm, 6 mm end mill",
        vec![rect(20.0, 20.0)],
    );
    corner.vbit = vbit(30.0, 6.35, 0.0);
    corner.vbit.pd = 0.5;
    corner.mill = mill(6.0);
    v.push(corner);
    // a spike of 5 degrees: the crease runs out a thousandth under the surface
    v.push(Job::new("spike of 5 degrees", vec![wedge(25.0, 2.5)]));
    v
}

/// A spike `l` long whose sides are `half` degrees from its middle line.
pub fn wedge(l: f64, half: f64) -> Vec<P2> {
    let h = l * half.to_radians().tan();
    vec![[0.0, 0.0], [l, -h], [l, h]]
}

/// A square of side `w` with a V notch `deep` into its top edge, its sides `half` degrees from its middle line: the pocket
/// gets a sharp tooth of wood, the plug a narrow slit.
pub fn notched_square(w: f64, deep: f64, half: f64) -> Vec<P2> {
    let x = deep * half.to_radians().tan();
    vec![
        [0.0, 0.0],
        [w, 0.0],
        [w, w],
        [w / 2.0 + x, w],
        [w / 2.0, w - deep],
        [w / 2.0 - x, w],
        [0.0, w],
    ]
}

/// Inlays a V-bit with a rounded tip cannot close, each for its own reason: the app must say how far, and be right.
pub fn rounded() -> Vec<Job> {
    let tip = |name: &str, shapes: Vec<Vec<P2>>| {
        let mut job = Job::new(name, shapes);
        job.vbit = vbit(60.0, 6.35, 0.25);
        job
    };
    vec![
        // the pocket's corners keep a fillet the plug's sharp edges ride on
        tip("square, 0.25 mm tip", vec![rect(20.0, 20.0)]),
        // the plug's slit keeps one, which rides on the pocket's tooth
        tip(
            "square with a notch, 0.25 mm tip",
            vec![notched_square(20.0, 6.0, 8.0)],
        ),
        // and so does the plug's groove for the thin wall between two parts of the pocket
        tip(
            "two discs 0.05 mm apart, 0.25 mm tip",
            vec![circle([0.0, 0.0], 8.0), circle([16.05, 0.0], 8.0)],
        ),
    ]
}
