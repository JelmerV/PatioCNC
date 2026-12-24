//! Jobs drawn from a seed: what a person would really set up, over every kind of operation and every option that shapes a toolpath.
use patiocnc_core::curve::{Contour, Seg};
use patiocnc_core::flute::{Curve, Flute, Profile, Wave};
use patiocnc_core::ids::{LayerId, OperationId};
use patiocnc_core::model::{
    Clamp, CustomFeeds, GridArray, Hatch, Layer, LoopData, Machine, OpParams, Operation,
    PartInstance, ProjectData, Relief, Tool, Units,
};
use patiocnc_core::modes::CutDir;
use patiocnc_core::opkind::OpKind as K;
use patiocnc_core::post::{Dialect, PropValue};
use patiocnc_core::{arrays, ids, parts, shapes};

/// xorshift64*: the same jobs on every computer.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// From `a` to `b` in steps of `s`: people type round numbers.
    pub fn f(&mut self, a: f64, b: f64, s: f64) -> f64 {
        ((a + (b - a) * self.unit()) / s).round() * s
    }
    pub fn i(&mut self, a: usize, b: usize) -> usize {
        a + (self.next() % (b - a + 1) as u64) as usize
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.i(0, v.len() - 1)]
    }
}

pub struct Job {
    pub data: ProjectData,
    pub units: Units,
}

pub const KINDS: [K; 14] = [
    K::Outside,
    K::Inside,
    K::Online,
    K::Pocket,
    K::VCarve,
    K::Drill,
    K::Bore,
    K::Chamfer,
    K::Inlay,
    K::Plug,
    K::Relief,
    K::Photo,
    K::Draw,
    K::Flute,
];

#[allow(clippy::too_many_arguments)]
fn tool(
    id: &str,
    shape: &str,
    dia: f64,
    angle: f64,
    pd: f64,
    feed: f64,
    plunge: f64,
    so: f64,
) -> Tool {
    let mut t = shapes::blank_project().data.tools[0].clone();
    t.id = id.into();
    t.name = format!("{id} {shape}");
    t.shape = shape.into();
    (t.dia, t.angle, t.pd, t.feed, t.plunge, t.so) = (dia, angle, pd, feed, plunge, so);
    t.rpm = 18000.0;
    (t.tip, t.arc, t.concave) = (0.0, 0.0, false);
    t
}

/// A workshop's tool box: the starter library's sizes and a few unusual ones.
pub fn toolbox() -> Vec<Tool> {
    let mut v = vec![
        tool("f6", "flat", 6.0, 60.0, 3.0, 3000.0, 800.0, 40.0),
        tool("f635", "flat", 6.35, 60.0, 3.0, 3000.0, 800.0, 40.0),
        tool("f3175", "flat", 3.175, 60.0, 1.5, 1800.0, 600.0, 40.0),
        tool("f3", "flat", 3.0, 60.0, 1.5, 1600.0, 500.0, 45.0),
        tool("f2", "flat", 2.0, 60.0, 1.0, 1000.0, 300.0, 40.0),
        tool("f1", "flat", 1.0, 60.0, 0.5, 500.0, 150.0, 40.0),
        tool("f8", "flat", 8.0, 60.0, 4.0, 3500.0, 900.0, 50.0),
        tool("b3", "ball", 3.0, 60.0, 1.0, 1300.0, 400.0, 15.0),
        tool("b6", "ball", 6.0, 60.0, 2.0, 2400.0, 600.0, 15.0),
        tool("n6", "bull", 6.0, 60.0, 2.0, 2400.0, 600.0, 35.0),
        tool("v60", "vbit", 6.35, 60.0, 2.0, 1800.0, 600.0, 40.0),
        tool("v90", "vbit", 12.7, 90.0, 3.0, 1800.0, 600.0, 40.0),
        tool("v30", "vbit", 6.0, 30.0, 2.0, 1200.0, 400.0, 40.0),
        tool("e30", "engrave", 3.175, 30.0, 0.5, 800.0, 250.0, 40.0),
        tool("t10", "taper", 6.0, 10.0, 2.0, 1200.0, 400.0, 15.0),
        tool("r10", "arc", 10.0, 60.0, 3.0, 2000.0, 600.0, 40.0),
        tool("c10", "arc", 10.0, 60.0, 3.0, 2000.0, 600.0, 40.0),
        tool("p05", "pen", 0.5, 60.0, 1.0, 3000.0, 1000.0, 40.0),
    ];
    v[13].tip = 0.1;
    v[14].tip = 0.5;
    v[15].arc = 3.0;
    v[16].arc = 5.0;
    v[16].concave = true;
    v
}

fn blob(r: &mut Rng, c: [f64; 2], w: f64, h: f64) -> Vec<[f64; 2]> {
    let n = r.i(5, 11);
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            let d = r.f(0.4, 1.0, 0.01);
            [c[0] + d * w / 2.0 * a.cos(), c[1] + d * h / 2.0 * a.sin()]
        })
        .collect()
}

/// A closed native curve: a slot with round ends, a drop of two cubics, or a D of a line and an arc.
fn curve(r: &mut Rng, c: [f64; 2], w: f64, h: f64) -> Option<LoopData> {
    let (l, t) = (c[0] - w / 2.0, c[1] - h / 2.0);
    let k = match r.i(0, 3) {
        0 => Contour::circle_of(c, w.min(h) / 2.0).ok()?,
        1 => {
            let q = w.min(h) / 2.0;
            let (x0, x1) = (l + q * 0.99, l + w - q * 0.99);
            Contour {
                start: [x0, c[1] - q],
                segs: vec![
                    Seg::Line { to: [x1, c[1] - q] },
                    Seg::Arc {
                        to: [x1, c[1] + q],
                        bulge: 1.0,
                    },
                    Seg::Line { to: [x0, c[1] + q] },
                    Seg::Arc {
                        to: [x0, c[1] - q],
                        bulge: 1.0,
                    },
                ],
                closed: true,
            }
        }
        2 => Contour {
            start: [c[0], t],
            segs: vec![
                Seg::Cubic {
                    c1: [l + w * 1.1, t + h * 0.1],
                    c2: [l + w * 0.95, t + h * 0.8],
                    to: [c[0], t + h],
                },
                Seg::Cubic {
                    c1: [l + w * 0.05, t + h * 0.8],
                    c2: [l - w * 0.1, t + h * 0.1],
                    to: [c[0], t],
                },
            ],
            closed: true,
        },
        _ => Contour {
            start: [l, t],
            segs: vec![
                Seg::Line {
                    to: [l + w * 0.6, t],
                },
                Seg::Arc {
                    to: [l + w * 0.6, t + h],
                    bulge: r.pick(&[0.4, -0.3, 0.7]),
                },
                Seg::Line { to: [l, t + h] },
                Seg::Line { to: [l, t] },
            ],
            closed: true,
        },
    };
    let mut l = LoopData::default();
    l.set_native(k, None).ok()?;
    Some(l)
}

/// One closed shape in the box of `w` by `h` around `c`.
fn closed(r: &mut Rng, c: [f64; 2], w: f64, h: f64) -> LoopData {
    let (a, b) = (
        [c[0] - w / 2.0, c[1] - h / 2.0],
        [c[0] + w / 2.0, c[1] + h / 2.0],
    );
    let q = w.min(h);
    match r.i(0, 9) {
        0 | 1 => Some(shapes::new_rect(a, b, 0.0, None)),
        2 => Some(shapes::new_rect(a, b, r.f(0.05, 0.4, 0.05) * q, None)),
        3 => Some(shapes::new_circle(c, q / 2.0, None)),
        4 => Some(shapes::new_ellipse(a, b, None)),
        5 => {
            let star = r.chance(0.4).then(|| r.f(0.4, 0.7, 0.05));
            let (turn, n) = (r.f(0.0, 90.0, 15.0), r.i(3, 8));
            shapes::new_polygon(c, q / 2.0, turn, n, star, None)
        }
        6 => {
            let p = blob(r, c, w, h);
            shapes::new_poly(&p, true, None)
        }
        7 => {
            // an L or a U: inside corners in the outline
            let (t, u) = (r.f(0.25, 0.5, 0.05), r.f(0.3, 0.6, 0.05));
            shapes::new_poly(
                &[
                    a,
                    [b[0], a[1]],
                    [b[0], a[1] + h * t],
                    [a[0] + w * u, a[1] + h * t],
                    [a[0] + w * u, b[1]],
                    [a[0], b[1]],
                ],
                true,
                None,
            )
        }
        _ => curve(r, c, w, h),
    }
    .unwrap_or_else(|| shapes::new_rect(a, b, 0.0, None))
}

/// The shapes of one drawing for an operation of `kind` with a tool of diameter `dia`, in the box `b`.
fn shapes_for(r: &mut Rng, kind: K, dia: f64, b: [f64; 4]) -> Vec<LoopData> {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    if kind == K::Drill {
        let n = r.i(1, 6);
        return (0..n)
            .map(|_| {
                let p = [r.f(b[0], b[2], 0.5), r.f(b[1], b[3], 0.5)];
                shapes::new_point(p, None)
            })
            .collect();
    }
    if kind == K::Bore {
        let q = r.f(1.05, 5.0, 0.05) * dia;
        let q = q.min(w.min(h));
        if r.chance(0.5) {
            if let Some(l) = shapes::circle_shape(c, q / 2.0) {
                return vec![l];
            }
        }
        return vec![shapes::new_circle(c, q / 2.0, None)];
    }
    let open_ok = matches!(kind, K::Online | K::Draw | K::Flute);
    if open_ok && r.chance(0.5) {
        let n = r.i(2, 6);
        let p: Vec<[f64; 2]> = (0..n)
            .map(|_| [r.f(b[0], b[2], 0.1), r.f(b[1], b[3], 0.1)])
            .collect();
        return shapes::new_poly(&p, false, None).into_iter().collect();
    }
    match r.i(0, 9) {
        // an island, and sometimes a hole in the island
        0..=2 => {
            let mut v = vec![closed(r, c, w, h)];
            let k = r.f(0.25, 0.55, 0.01);
            v.push(closed(r, c, w * k, h * k));
            if r.chance(0.4) {
                v.push(closed(r, c, w * k * 0.4, h * k * 0.4));
            }
            v
        }
        // two shapes with a thin wall between them
        3 | 4 => {
            let wall = r.pick(&[0.3, 0.8, 1.5, 3.0, 5.0, 7.0]);
            let q = (w - wall) / 2.0;
            vec![
                shapes::new_rect([b[0], b[1]], [b[0] + q, b[3]], 0.0, None),
                shapes::new_rect([b[0] + q + wall, b[1]], [b[2], b[3]], 0.0, None),
            ]
        }
        // smaller than, or as big as, the tool
        5 => {
            let q = r.pick(&[0.6, 0.98, 1.0, 1.02, 1.3, 1.9]) * dia;
            let long = q * r.pick(&[1.0, 1.0, 3.0]);
            vec![closed(r, c, q.min(w), long.min(h))]
        }
        // a slot
        6 => {
            let q = (r.pick(&[0.9, 1.0, 1.05, 1.5, 2.1]) * dia).min(h);
            vec![shapes::new_rect(
                [b[0], c[1] - q / 2.0],
                [b[2], c[1] + q / 2.0],
                if r.chance(0.4) { q / 2.0 } else { 0.0 },
                None,
            )]
        }
        _ => vec![closed(r, c, w, h)],
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[(v >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// A small height map: a dome, steps with straight walls, or hills.
fn relief(r: &mut Rng, b: [f64; 4], zmax: f64, picture: bool) -> Relief {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let res = r.pick(&[0.5, 0.8]);
    let (nx, ny) = (
        ((w / res) as usize).clamp(8, 90),
        ((h / res) as usize).clamp(8, 90),
    );
    let (kind, a, q) = (r.i(0, 3), r.f(0.05, 0.2, 0.01), r.f(0.0, 3.0, 0.1));
    let mut v = vec![];
    for j in 0..ny {
        for i in 0..nx {
            let (x, y) = (
                2.0 * (i as f64 + 0.5) / nx as f64 - 1.0,
                2.0 * (j as f64 + 0.5) / ny as f64 - 1.0,
            );
            let z: f64 = match kind {
                0 => (1.0 - x * x - y * y).max(0.0).sqrt(),
                1 => {
                    if x.abs().max(y.abs()) < 0.35 {
                        1.0
                    } else if x.abs().max(y.abs()) < 0.7 {
                        0.5
                    } else {
                        0.0
                    }
                }
                2 => 0.5 + 0.5 * (i as f64 * a + q).sin() * (j as f64 * a * 1.3).cos(),
                _ => (x + 1.0) / 2.0,
            };
            v.extend(((z.clamp(0.0, 1.0) * 65535.0) as u16).to_le_bytes());
        }
    }
    Relief {
        name: "hills".into(),
        nx,
        ny,
        res,
        zmax,
        hm: base64(&v).into(),
        x: b[0],
        y: b[1],
        scale: 1.0,
        edge: picture,
    }
}

fn wave(amp: f64, len: f64) -> Wave {
    Wave {
        shape: Default::default(),
        amp,
        len,
        phase: 0.0,
    }
}

/// The tools of an operation and every setting its card has.
fn params(r: &mut Rng, kind: K, t: f64) -> OpParams {
    let flats = ["f6", "f635", "f3175", "f3", "f2", "f8"];
    let mut p = shapes::default_op_params("f6");
    p.kind = kind;
    p.dir = r.pick(&CutDir::ALL.map(CutDir::wire)).into();
    p.ramp = r.chance(0.6);
    p.tabs = false;
    p.tool = match kind {
        K::Outside | K::Inside => r.pick(&[
            "f6", "f635", "f3175", "f3", "f2", "f1", "f8", "b3", "b6", "n6",
        ]),
        K::Online => r.pick(&[
            "f6", "f3175", "f2", "b3", "b6", "v60", "v90", "e30", "r10", "c10", "n6",
        ]),
        K::Pocket => r.pick(&["f6", "f635", "f3175", "f3", "f2", "f8", "b6", "b3", "n6"]),
        K::VCarve => r.pick(&["v60", "v90", "v30", "e30", "t10"]),
        K::Drill => r.pick(&["f6", "f3175", "f3", "f2", "b3", "v90", "e30"]),
        K::Bore => r.pick(&flats),
        K::Chamfer => r.pick(&["v60", "v90", "v30", "e30"]),
        K::Inlay | K::Plug => r.pick(&["v60", "v30", "v90"]),
        K::Relief => r.pick(&["b3", "b6"]),
        K::Photo => r.pick(&["v60", "v90", "v30", "e30"]),
        K::Draw => "p05",
        K::Flute => r.pick(&["b6", "b3", "v60", "v90", "f3"]),
    }
    .into();
    p.depth = match kind {
        K::VCarve => r.f(1.0, 6.0, 0.5),
        K::Inlay | K::Plug => r.f(1.0, 4.0, 0.5),
        K::Chamfer => r.pick(&[0.3, 0.5, 1.0, 1.5]),
        K::Photo => r.f(0.5, 2.0, 0.25),
        K::Draw => r.pick(&[0.0, 0.2]),
        K::Flute => r.f(0.5, 5.0, 0.5),
        _ => r.f(0.5, t, 0.5),
    }
    .min(t);
    let through = matches!(
        kind,
        K::Outside | K::Inside | K::Online | K::Pocket | K::Drill | K::Bore
    ) && r.chance(0.4);
    if through {
        p.through = true;
        p.through_offset = r.pick(&[None, None, Some(0.2), Some(0.5), Some(-0.3)]);
    }
    if r.chance(0.3) {
        p.pass_depth = Some(r.pick(&[0.5, 1.0, 2.0, 5.0]));
    }
    if r.chance(0.12) {
        p.custom = Some(CustomFeeds {
            rpm: r.chance(0.5).then_some(12000.0),
            feed: r.chance(0.6).then_some(900.0),
            plunge: r.chance(0.6).then_some(120.0),
            so: r.chance(0.4).then_some(30.0),
        });
    }
    if r.chance(0.08) {
        p.pause = Some(r.pick(&["", "Move the clamp"]).into());
    }
    p.air = r.chance(0.03);
    if matches!(kind, K::Outside | K::Inside | K::Pocket) {
        if r.chance(0.25) {
            p.corners = Some(r.pick(&["dogbone", "tbone"]).into());
        }
        if r.chance(0.3) && !p.tool.starts_with('n') {
            p.w_leave = Some(r.pick(&[0.1, 0.2, 0.5]));
            p.f_pass = r.pick(&[None, None, Some(0.0), Some(1.0), Some(4.0)]);
        }
        if r.chance(0.25) {
            p.helix = true;
            p.helix_d = r.pick(&[None, None, Some(50.0), Some(80.0), Some(150.0)]);
            p.helix_a = r.pick(&[None, None, Some(1.0), Some(10.0)]);
        }
        if r.chance(0.2) {
            p.cslow = Some(r.pick(&[30.0, 60.0]));
        }
    }
    if matches!(kind, K::Outside | K::Inside) && r.chance(0.35) {
        p.lead = Some(r.pick(&[1.0, 2.0, 3.0, 5.0]));
    }
    if kind.is_profile() && r.chance(if through { 0.6 } else { 0.2 }) {
        p.tabs = true;
        p.tab_n = Some(r.i(1, 6) as f64);
        p.tab_w = Some(r.pick(&[3.0, 5.0, 8.0]));
        p.tab_h = Some(r.pick(&[1.0, 2.0, 3.0]));
    }
    match kind {
        K::Pocket => {
            if p.tool.starts_with('f') && r.chance(0.35) {
                p.rest = Some(r.pick(&["f3", "f2", "f1"]).into());
            }
            match r.i(0, 5) {
                0 => {
                    p.adaptive = true;
                    p.adaptive_so = r.pick(&[None, Some(8.0), Some(25.0)]);
                }
                1 => {
                    p.troch = true;
                    p.troch_so = r.pick(&[None, Some(10.0), Some(35.0)]);
                }
                _ => {}
            }
        }
        K::VCarve => {
            if r.chance(0.5) {
                p.flat = Some(r.f(0.5, 3.0, 0.5));
                if r.chance(0.7) {
                    p.tool2 = Some(r.pick(&["f6", "f3", "f2"]).into());
                    p.flat_pass = r.pick(&[None, None, Some(0.8)]);
                    p.flat_stock = r.pick(&[None, None, Some(0.3)]);
                }
            }
        }
        K::Inlay | K::Plug => {
            p.tool2 = Some(r.pick(&["f3175", "f3", "f2", "f6"]).into());
            p.fit = r.pick(&[None, Some(0.0), Some(0.1)]);
        }
        K::Chamfer => {
            p.side = r.chance(0.5).then(|| "inside".into());
            p.overrun = r.pick(&[None, None, Some(0.0), Some(0.5), Some(2.0)]);
        }
        K::Relief => {
            p.tool2 = Some(r.pick(&["f6", "f3", "f3175"]).into());
            p.r_off = r.chance(0.15);
            p.f_off = !p.r_off && r.chance(0.15);
            p.r_leave = r.pick(&[None, Some(0.0), Some(0.6)]);
            p.f_dir = r.pick(&[None, Some("y"), Some("xy")]).map(Into::into);
            if p.tool == "b6" && r.chance(0.4) {
                p.rest = Some("b3".into());
            }
            p.pass_depth = r.pick(&[None, Some(2.0), Some(1.0)]);
            p.through = false;
        }
        K::Photo => p.f_dir = r.pick(&[None, Some("y"), Some("xy")]).map(Into::into),
        K::Draw => {
            p.pass_depth = None;
            p.lift = r.pick(&[None, Some(1.0)]);
            p.repeat = r.pick(&[None, None, Some(2)]);
            p.join = r.pick(&[None, None, Some(1.0)]);
            p.hatch = r.chance(0.4).then(|| Hatch {
                angle: r.pick(&[0.0, 30.0, 45.0]),
                gap: Some(r.pick(&[1.0, 2.0])),
                cross: r.chance(0.3),
                outline: true,
            });
        }
        K::Flute => {
            let profile = match r.i(0, 3) {
                0 | 1 => Profile::Constant,
                2 => Profile::Ramp {
                    start: r.pick(&[0.0, 0.5]),
                    curve: Curve::Linear,
                },
                _ => Profile::Taper {
                    inl: 10.0,
                    out: 5.0,
                    curve: Curve::Round,
                },
            };
            let mut f = Flute {
                profile,
                ..Flute::default()
            };
            if r.chance(0.3) {
                f.side = Some(wave(1.5, 12.0));
            }
            if r.chance(0.2) {
                f.rise = Some(wave(1.0, 10.0));
            }
            f.alt = r.chance(0.3);
            p.flute = Some(f);
        }
        _ => {}
    }
    p
}

fn machine(r: &mut Rng) -> Machine {
    let post = r.pick(&Dialect::ALL);
    let mut m = Machine {
        post: Some(post.post_ref()),
        ..Machine::default()
    };
    if r.chance(0.4) {
        patiocnc_core::machines::set_prop(&mut m, "arcs", PropValue::Bool(r.chance(0.7)));
    }
    if r.chance(0.15) {
        patiocnc_core::machines::set_prop(&mut m, "line_numbers", PropValue::Bool(true));
    }
    m.safe = Some(r.pick(&[2.0, 5.0, 5.0, 10.0]));
    if r.chance(0.2) {
        m.rpm_max = Some(15000.0);
        m.feed_max = Some(1500.0);
        m.plunge_max = Some(350.0);
    }
    m
}

/// Adds the operation `kind` with its shapes in the box `b` of the stock.
fn add(r: &mut Rng, d: &mut ProjectData, kind: K, b: [f64; 4]) {
    let id = d.new_operation_id();
    let mut p = params(r, kind, d.stock.t);
    if kind.cuts_model() {
        d.relief = Some(relief(r, b, d.stock.t * 0.6, kind == K::Photo));
        d.ops.push(Operation {
            id,
            name: String::new(),
            p,
        });
        return;
    }
    let dia = d
        .tools
        .iter()
        .find(|t| t.id == p.tool)
        .map_or(3.0, |t| t.dia);
    let mut v = shapes_for(r, kind, dia, b);
    let first = d.loops.len();
    let on_layer = r.chance(0.12) && kind != K::Drill;
    for l in &mut v {
        if on_layer {
            l.lay = Some(LayerId::from_wire(id.get() + 10));
            l.set_operation(None);
        } else {
            l.set_operation(Some(id));
        }
    }
    if on_layer {
        d.layers.push(Layer {
            id: LayerId::from_wire(id.get() + 10),
            name: "cut".into(),
            color: String::new(),
            hidden: false,
            locked: false,
        });
        p.layers = vec![LayerId::from_wire(id.get() + 10)];
    }
    d.ops.push(Operation {
        id,
        name: String::new(),
        p,
    });
    d.loops.extend(v);
    ids::normalize(d);
    copies(r, d, first, b);
}

/// Sometimes the new shapes become a Part with more than one copy, or a live array.
fn copies(r: &mut Rng, d: &mut ProjectData, first: usize, b: [f64; 4]) {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    if d.loops.len() == first {
        return;
    }
    if r.chance(0.15) {
        let sel = d.loops[first..].iter().map(|l| l.id).collect();
        if let Some(part) = parts::make_part(d, &sel, "part") {
            if let Some(one) = d.instances.iter().find(|i| i.part == part).cloned() {
                let turn = r.pick(&[0.0, 30.0, 90.0, 180.0]);
                if let Some(i) = d.instances.iter_mut().find(|i| i.part == part) {
                    i.rot_deg = r.pick(&[0.0, turn]);
                    i.mirror = r.chance(0.3);
                }
                let mut two = PartInstance {
                    rot_deg: turn,
                    mirror: r.chance(0.5),
                    ..one
                };
                two.id = Default::default();
                two.y += h + 12.0;
                two.skip = r.chance(0.1);
                if two.y + h / 2.0 < d.stock.h {
                    d.instances.push(two);
                }
                ids::normalize(d);
            }
        }
    } else if r.chance(0.12) {
        let src: Vec<usize> = (first..d.loops.len()).collect();
        let room = |have: f64, need: f64| (have / need).floor().clamp(1.0, 3.0) as u32;
        let g = GridArray {
            cols: room(d.stock.w - b[0], w + 10.0),
            rows: room(d.stock.h - b[1], h + 10.0),
            sx: 10.0,
            sy: 10.0,
            mir_col_x: r.chance(0.3),
            mir_row_y: r.chance(0.3),
            ..GridArray::default()
        };
        if g.cols * g.rows > 1 {
            arrays::create(d, &src, g);
        }
    }
}

/// The job of a seed. The kinds take turns, so any run of fourteen seeds has them all.
pub fn job(seed: u64) -> Job {
    let mut r = Rng::new(seed);
    let r = &mut r;
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into();
    d.stock.w = r.f(50.0, 130.0, 5.0);
    d.stock.h = r.f(50.0, 110.0, 5.0);
    d.stock.t = r.pick(&[3.0, 6.0, 9.0, 12.0, 18.0]);
    d.stock.zr = r.pick(&["ll", "ll", "lr", "ul", "ur", "c"]).into();
    if r.chance(0.25) {
        d.stock.zm = "h".into();
        d.stock.zh = r.pick(&[0.0, 0.0, d.stock.t / 2.0]);
    }
    d.tools = toolbox();
    for t in &mut d.tools {
        if r.chance(0.15) {
            t.plunge = (t.plunge / 3.0).round();
        }
        if r.chance(0.1) {
            t.flute = (t.dia * 3.5).round();
        }
    }
    let m = machine(r);
    d.job.safe = m.safe.unwrap_or(5.0);
    d.machine = Some(m);
    let kind = KINDS[seed as usize % KINDS.len()];
    let (w, h) = (d.stock.w, d.stock.h);
    let pad: f64 = r.pick(&[12.0, 12.0, 8.0, 4.0]);
    // the first operation gets the left half, a second one the right half or the same place
    let n = r.pick(&[1, 1, 2, 3]);
    let split = if n == 1 && r.chance(0.5) {
        w
    } else {
        w / 2.0 + 4.0
    };
    let one = [pad, pad, split - pad.min(10.0), h - pad];
    let sub = |r: &mut Rng, b: [f64; 4]| {
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let (kw, kh) = (r.f(0.4, 1.0, 0.05), r.f(0.4, 1.0, 0.05));
        [
            b[0],
            b[1],
            b[0] + (w * kw).max(8.0),
            b[1] + (h * kh).max(8.0),
        ]
    };
    let b = sub(r, one);
    add(r, &mut d, kind, b);
    for i in 1..n {
        let k = r.pick(&[
            K::Outside,
            K::Pocket,
            K::Inside,
            K::Drill,
            K::VCarve,
            K::Online,
            K::Chamfer,
        ]);
        let c = if i == 1 && r.chance(0.7) {
            let right = [split + pad, pad, w - pad, h - pad];
            if right[2] - right[0] < 8.0 {
                break;
            }
            sub(r, right)
        } else {
            b
        };
        add(r, &mut d, k, c);
    }
    for _ in 0..r.pick(&[0, 0, 1, 2]) {
        d.clamps.push(Clamp {
            x: r.pick(&[-15.0, w - 8.0]),
            y: r.f(0.0, h, 5.0),
            w: 23.0,
            h: 15.0,
            height: r.pick(&[4.0, 12.0, 20.0]),
        });
    }
    ids::normalize(&mut d);
    Job {
        data: d,
        units: if r.chance(0.3) {
            Units::Imperial
        } else {
            Units::Metric
        },
    }
}

/// A plain project with one operation on the given shapes, for the examples and the proofs.
pub fn plain(kind: K, tool: &str, depth: f64, shapes: Vec<LoopData>) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into();
    (d.stock.w, d.stock.h, d.stock.t) = (80.0, 60.0, 12.0);
    d.tools = toolbox();
    d.machine = Some(Machine {
        post: Some(Dialect::Grbl.post_ref()),
        safe: Some(5.0),
        ..Machine::default()
    });
    d.job.safe = 5.0;
    let id = d.new_operation_id();
    let mut p = patiocnc_core::shapes::default_op_params(tool);
    (p.kind, p.depth, p.ramp) = (kind, depth, false);
    d.ops.push(Operation {
        id,
        name: String::new(),
        p,
    });
    d.loops = shapes;
    for l in &mut d.loops {
        l.set_operation(Some(id));
    }
    ids::normalize(&mut d);
    d
}

#[allow(dead_code)]
pub fn op(n: i64) -> Option<OperationId> {
    OperationId::from_wire(n)
}
