//! The tool in the 3D preview, where the replay is now: the cutter in its own shape and size (the profile the simulation cuts with),
//! its shank, and the holder when the machine and the tool say how big it is.
use super::{cross, dot, norm, sub, Cam, State, V3};
use crate::app::App;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use patiocnc_core::checks::{holder_of, tool_of, Part};
use patiocnc_core::model::Tool;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::sim::Sim;
use patiocnc_core::toolpath::ToolGeo;

/// The tool tip's place now: the move in progress, at the point the cutter has got to.
pub(super) struct ToolNow {
    pub op: usize,
    pub role: patiocnc_core::role::ToolRole,
    pub tip: [f64; 3],
    cut: bool,
    /// The spindle turns (before it starts, during a pause and at the end it does not).
    on: bool,
}

/// `None` before the start and once the program is over, where the preview shows the part alone.
pub(super) fn tool_now(app: &App) -> Option<ToolNow> {
    let (st, o) = (&app.ui.v3, &*app.ui.v3.rp);
    let done = st.sim.as_ref()?.done;
    if !(done > 0 || st.t > 0.0) || done >= o.moves.len() {
        return None;
    }
    let m = &o.moves[done];
    let start = if done > 0 {
        st.cum.get(done - 1).copied().unwrap_or(0.0)
    } else {
        0.0
    };
    let f = if m.dt > 1e-12 {
        ((st.t - start) / m.dt).clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some(ToolNow {
        op: m.op,
        role: m.role,
        tip: [0, 1, 2].map(|i| m.from[i] + (m.to[i] - m.from[i]) * f),
        cut: m.cut,
        on: spindle_on(st, done),
    })
}

fn spindle_on(st: &State, done: usize) -> bool {
    match st.spindle.partition_point(|&(i, _)| i < done) {
        0 => st.spindle.is_empty(),
        k => st.spindle[k - 1].1,
    }
}

/// How the surface of a stretch of the tool looks.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Finish {
    /// Cutting edges, this many.
    Flutes(u32),
    /// The plain steel of the shank, or the barrel of a pen.
    Plain,
    /// A pen's nib, in its ink.
    Ink(Color32),
}

/// A point of the outline: (radius, height above the tip), mm.
type OutlinePoint = (f32, f32);

/// The outline of a tool from the tip up, and the finish from each point to the next.
#[derive(Debug, PartialEq)]
struct Outline {
    pts: Vec<OutlinePoint>,
    finish: Vec<Finish>,
}

impl Outline {
    fn to(&mut self, r: f64, z: f64, finish: Finish) {
        self.pts.push((r as f32, z as f32));
        self.finish.push(finish);
    }

    /// A tool as long as `stick` (0 = not known: as long as such a tool usually sticks out). `pen`: it draws instead of cutting.
    fn new(t: &Tool, stick: f64, pen: bool) -> Self {
        let g = ToolGeo::new(t);
        let shank = if t.shank > 0.0 { t.shank / 2.0 } else { g.r };
        let mut o = Outline {
            pts: vec![(0.0, 0.0)],
            finish: vec![],
        };
        if pen {
            // only the width of a pen's line is known: a short nib that wide, in a barrel one can recognize
            let c = t.ink_rgb().unwrap_or(crate::toolmgr::DEFAULT_INK);
            let ink = Finish::Ink(Color32::from_rgb(c[0], c[1], c[2]));
            let barrel = if t.shank > 0.0 { shank } else { g.r.max(4.0) };
            let (nib, cone) = (t.dia.max(1.0), barrel * 2.5);
            o.to(g.r, 0.0, ink);
            o.to(g.r, nib, ink);
            o.to(barrel, nib + cone, Finish::Plain);
            o.to(barrel, stick.max(nib + cone + 30.0), Finish::Plain);
            return o;
        }
        let flutes = Finish::Flutes(t.flutes.clamp(1, 8));
        // the cutting edge, where the simulation has it
        const STEPS: usize = 12;
        for k in 1..=STEPS {
            let rho = g.r * k as f64 / STEPS as f64;
            let z = g.rise(rho);
            if z > 0.0 || k == STEPS {
                o.to(rho, z, flutes);
            }
        }
        let full = g.rise(g.r);
        let flute = if t.flute > 0.0 {
            t.flute
        } else if g.cone {
            full
        } else {
            (t.dia * 3.0).min(25.0)
        }
        .max(full);
        let len = if stick > 0.0 {
            stick
        } else {
            (flute + 15.0).max(30.0)
        };
        // in short stretches, for the twist of the flutes and for the part inside the stock
        let (from, to) = (full, flute.min(len).max(full));
        let n = ((to - from) / (t.dia * 0.15).max(0.5))
            .ceil()
            .clamp(0.0, 32.0) as usize;
        for k in 1..=n {
            o.to(g.r, from + (to - from) * k as f64 / n as f64, flutes);
        }
        if len > to {
            o.to(shank, to, Finish::Plain);
            for k in 1..=8 {
                o.to(shank, to + (len - to) * k as f64 / 8.0, Finish::Plain);
            }
        }
        o
    }
}

/// Whether the stock hides the point `p` from the camera.
fn hidden(sim: &Sim, cam: &Cam, p: V3) -> bool {
    let d = if cam.ortho {
        cam.f.map(|v| -v)
    } else {
        norm(sub(cam.eye, p))
    };
    let (w, h, bottom) = (sim.w as f32, sim.h as f32, -sim.t as f32);
    let cell = sim.cell as f32;
    // up to the top of the stock, or out of its side
    let mut end = if p[2] >= 0.0 {
        return false;
    } else if d[2] > 1e-4 {
        -p[2] / d[2]
    } else {
        f32::INFINITY
    };
    for (at, dir, size) in [(p[0], d[0], w), (p[1], d[1], h)] {
        if dir.abs() > 1e-6 {
            end = end.min(((if dir > 0.0 { size } else { 0.0 }) - at) / dir);
        } else if at < 0.0 || at > size {
            return false;
        }
    }
    if !end.is_finite() {
        return false;
    }
    let step = (end / 64.0).max(cell);
    // the first cell is left out: the cutter touches the wall it has just made
    let mut s = cell * 1.5;
    while s < end {
        let q = [p[0] + d[0] * s, p[1] + d[1] * s, p[2] + d[2] * s];
        s += step;
        // beside the stock there is nothing (inside it but off the grid it is uncut)
        if q[0] < 0.0 || q[0] > w || q[1] < 0.0 || q[1] > h {
            continue;
        }
        let (ix, iy) = (
            ((q[0] - sim.ox as f32) / cell).round(),
            ((q[1] - sim.oy as f32) / cell).round(),
        );
        let top = if ix < 0.0 || iy < 0.0 || ix >= sim.nx as f32 || iy >= sim.ny as f32 {
            0.0
        } else {
            sim.at(ix as usize, iy as usize)
        };
        if q[2] > bottom && q[2] < top {
            return true;
        }
    }
    false
}

/// How the tool is painted: its operation's colour, faded or not.
struct Look {
    tint: Color32,
    alpha: f32,
}

const SIDES: usize = 48;
/// What is left of the tool's opacity where it is inside the stock: enough to see where the tip is.
const GHOST: f32 = 0.35;

fn mix(a: V3, b: V3, k: f32) -> V3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

fn rgb(c: Color32) -> V3 {
    [c.r() as f32, c.g() as f32, c.b() as f32]
}

/// The tool as triangles on screen: the sides that face the camera, from the tip up, so what is nearer covers what is behind it
/// (the camera never looks from below).
fn body(o: &Outline, tip: V3, cam: &Cam, sim: &Sim, look: &Look, min_r: f32) -> egui::Mesh {
    let steel = rgb(Color32::from_rgb(196, 200, 208));
    let light = norm([-0.45, -0.55, 0.75]);
    let top = o.pts.last().map_or(0.0, |p| p.1);
    let mut mesh = egui::Mesh::default();
    let ring = |r: f32, z: f32| -> Vec<(V3, Option<Pos2>, bool)> {
        (0..SIDES)
            .map(|j| {
                let a = j as f32 / SIDES as f32 * std::f32::consts::TAU;
                let q = [tip[0] + r * a.cos(), tip[1] + r * a.sin(), tip[2] + z];
                (q, cam.p(q), hidden(sim, cam, q))
            })
            .collect()
    };
    // a cutter thinner than a couple of pixels is drawn that thick
    let wide = |r: f32| if r > 0.0 { r.max(min_r) } else { 0.0 };
    let twist = 0.58 / o.pts.iter().map(|p| p.0).fold(0.1, f32::max);
    let mut bands: Vec<(OutlinePoint, OutlinePoint, Finish)> = o
        .pts
        .windows(2)
        .zip(&o.finish)
        .map(|(p, f)| (p[0], p[1], *f))
        .collect();
    let end = o.pts.last().copied().unwrap_or_default();
    bands.push((end, (0.0, top), Finish::Plain));
    let mut lo = ring(0.0, 0.0);
    for (a, b, finish) in bands {
        let hi = ring(wide(b.0), b.1);
        // the outward normal: (up, -out) turned from the direction of the outline
        let (dr, dz) = (b.0 - a.0, b.1 - a.1);
        let l = (dr * dr + dz * dz).sqrt().max(1e-6);
        let (out, up) = (dz / l, -dr / l);
        let colour = |j: usize, z: f32, hid: bool| {
            let t = j as f32 / SIDES as f32 * std::f32::consts::TAU;
            let n = [out * t.cos(), out * t.sin(), up];
            let base = match finish {
                Finish::Plain => steel,
                Finish::Ink(c) => rgb(c),
                Finish::Flutes(k) => {
                    let c = mix(steel, rgb(look.tint), 0.6);
                    let turn = (t - z * twist) * k as f32 / std::f32::consts::TAU;
                    // the gullet behind each cutting edge
                    if turn.rem_euclid(1.0) < 0.35 {
                        mix(c, [0.0; 3], 0.45)
                    } else {
                        c
                    }
                }
            };
            let shine = dot(norm(sub(light, cam.f)), n).max(0.0).powi(24);
            let c = mix(
                base.map(|v| v * (0.5 + 0.55 * dot(n, light).max(0.0))),
                [255.0; 3],
                0.45 * shine,
            );
            let alpha = look.alpha * if hid { GHOST } else { 1.0 };
            Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8).gamma_multiply(alpha)
        };
        for j in 0..SIDES {
            let k = (j + 1) % SIDES;
            let quad = [
                (&lo[j], j, a.1),
                (&lo[k], k, a.1),
                (&hi[k], k, b.1),
                (&hi[j], j, b.1),
            ];
            // which way it faces, from the diagonals: a side that ends in the axis is a triangle
            let n = cross(
                sub(quad[2].0 .0, quad[0].0 .0),
                sub(quad[3].0 .0, quad[1].0 .0),
            );
            let to_eye = if cam.ortho {
                cam.f.map(|v| -v)
            } else {
                sub(cam.eye, quad[0].0 .0)
            };
            if dot(n, to_eye) <= 0.0 || quad.iter().any(|q| q.0 .1.is_none()) {
                continue;
            }
            let at = mesh.vertices.len() as u32;
            for (v, j, z) in quad {
                mesh.colored_vertex(v.1.unwrap_or_default(), colour(j, z, v.2));
            }
            mesh.add_triangle(at, at + 1, at + 2);
            mesh.add_triangle(at, at + 2, at + 3);
        }
        lo = hi;
    }
    mesh
}

/// Draws the tool at `now`, red where it runs into a clamp (`contacts`).
pub(super) fn draw(
    painter: &egui::Painter,
    cam: &Cam,
    app: &App,
    sim: &Sim,
    now: &ToolNow,
    contacts: &[(usize, Part)],
) {
    let data = app.v3_data();
    let Some(tool) = tool_of(data, now.op, now.role) else {
        return;
    };
    let pen = data
        .ops
        .get(now.op)
        .is_some_and(|o| o.p.kind == OpKind::Draw);
    let hit = |p: Part| contacts.iter().any(|(_, q)| *q == p);
    let red = Color32::from_rgb(0xe0, 0x1b, 0x24);
    let tint = if hit(Part::Cutter) {
        red
    } else {
        crate::theme::op_color(now.op, app.ui.theme.dark)
    };
    let look = Look {
        tint,
        // faded while the spindle is stopped (before it starts, during a pause)
        alpha: if now.on { 1.0 } else { 0.5 },
    };
    let tip = now.tip.map(|v| v as f32);
    // points on screen per mm at the tip
    let scale = if cam.ortho {
        cam.view.height() * 0.5 / cam.half
    } else {
        cam.focal / dot(sub(tip, cam.eye), cam.f).max(1.0)
    };
    let outline = Outline::new(tool, tool.stick, pen);
    let mesh = body(&outline, tip, cam, sim, &look, 1.5 / scale);
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
    // the tip of a cutter too small to see from here: a dot in the operation's colour, readable on every material; lighter while
    // rapiding
    if tool.dia as f32 * scale < 10.0 {
        if let Some(a) = cam.p(tip) {
            let fade = look.alpha * if now.cut { 1.0 } else { 0.6 };
            for (r, c) in [
                (5.5, Color32::from_black_alpha(130)),
                (4.5, Color32::WHITE),
                (3.0, tint),
            ] {
                painter.circle_filled(a, r, c.gamma_multiply(fade));
            }
        }
    }
    if let Some(h) = holder_of(data, now.op, now.role) {
        draw_holder(
            painter,
            cam,
            [tip[0], tip[1], tip[2] + h.stick as f32],
            h.r as f32,
            !contacts.is_empty(),
        );
    }
}

/// The tool holder as a short cylinder whose underside is at `base`: translucent sides, a ring at each end. Red when it is in the way.
fn draw_holder(painter: &egui::Painter, cam: &Cam, base: [f32; 3], r: f32, hit: bool) {
    const N: usize = 28;
    let height = (r * 2.0).clamp(12.0, 40.0);
    let ring = |z: f32| -> Vec<Option<Pos2>> {
        (0..N)
            .map(|i| {
                let a = i as f32 / N as f32 * std::f32::consts::TAU;
                cam.p([base[0] + r * a.cos(), base[1] + r * a.sin(), z])
            })
            .collect()
    };
    let (lo, hi) = (ring(base[2]), ring(base[2] + height));
    let (fill, edge) = if hit {
        (
            Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, 70),
            Color32::from_rgb(0xe0, 0x1b, 0x24),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(130, 135, 150, 55),
            Color32::from_rgba_unmultiplied(90, 95, 110, 210),
        )
    };
    for i in 0..N {
        let j = (i + 1) % N;
        if let (Some(a), Some(b), Some(c), Some(d)) = (lo[i], lo[j], hi[j], hi[i]) {
            painter.add(Shape::convex_polygon(vec![a, b, c, d], fill, Stroke::NONE));
        }
    }
    for pts in [&lo, &hi] {
        let v: Vec<Pos2> = pts.iter().flatten().copied().collect();
        if v.len() == N {
            painter.add(Shape::closed_line(v, Stroke::new(1.4_f32, edge)));
        }
    }
    for i in (0..N).step_by(N / 4) {
        if let (Some(a), Some(b)) = (lo[i], hi[i]) {
            painter.line_segment([a, b], Stroke::new(1.0_f32, edge));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Rect, Vec2};

    fn tool(shape: &str, dia: f64) -> Tool {
        let app = crate::perf::busy_project(1);
        let mut t = app.doc.data().tools[0].clone();
        (t.shape, t.dia, t.flutes) = (shape.into(), dia, 2);
        (t.angle, t.tip, t.flute, t.shank, t.stick) = (60.0, 0.0, 0.0, 0.0, 0.0);
        t
    }

    /// The radius of the outline at a height above the tip.
    fn radius(o: &Outline, z: f32) -> f32 {
        let i = o.pts.iter().rposition(|p| p.1 <= z).unwrap();
        let (a, b) = (o.pts[i], o.pts[(i + 1).min(o.pts.len() - 1)]);
        a.0 + (b.0 - a.0) * (z - a.1) / (b.1 - a.1).max(1e-6)
    }

    #[test]
    fn each_cutter_is_drawn_in_the_shape_it_cuts() {
        let flat = Outline::new(&tool("flat", 6.0), 0.0, false);
        assert_eq!(flat.pts[1], (3.0, 0.0), "a flat bottom to the rim");
        let ball = Outline::new(&tool("ball", 6.0), 0.0, false);
        assert!((radius(&ball, 3.0) - 3.0).abs() < 1e-3 && radius(&ball, 0.5) < 2.0);
        let v = Outline::new(&tool("vbit", 12.0), 0.0, false);
        let half = 30.0_f32.to_radians().tan();
        for z in [1.0, 4.0, 9.0] {
            assert!((radius(&v, z) - z * half).abs() < 1e-3, "V-bit at {z}");
        }
        for o in [&flat, &ball, &v] {
            assert_eq!(o.finish.len() + 1, o.pts.len());
            assert!(
                o.pts.windows(2).all(|p| p[0].1 <= p[1].1),
                "from the tip up"
            );
        }
    }

    #[test]
    fn the_flutes_shank_and_stickout_are_the_tools_own() {
        let mut t = tool("flat", 3.0);
        (t.flute, t.shank) = (12.0, 6.0);
        let o = Outline::new(&t, 42.0, false);
        assert_eq!(o.pts.last(), Some(&(3.0, 42.0)));
        let fluted = o.finish.iter().rposition(|f| *f == Finish::Flutes(2));
        assert_eq!(o.pts[fluted.unwrap() + 1], (1.5, 12.0));
        // a stick-out shorter than the flutes: no shank below the holder
        assert_eq!(Outline::new(&t, 8.0, false).pts.last(), Some(&(1.5, 8.0)));
    }

    #[test]
    fn the_stock_hides_what_is_below_its_surface_except_in_the_open() {
        let mut data = crate::perf::busy_project(1).doc.data().clone();
        (data.stock.w, data.stock.h, data.stock.t) = (60.0, 60.0, 10.0);
        let mut sim = Sim::new(&data, 10_000);
        // a pocket 8 mm deep over the right half
        for iy in 0..sim.ny {
            for ix in sim.nx / 2..sim.nx {
                sim.z[iy * sim.nx + ix] = -8.0;
            }
        }
        // seen from +x, 45 degrees up
        let st = State {
            yaw: 0.0,
            pitch: std::f32::consts::FRAC_PI_4,
            target: [30.0, 30.0, 0.0],
            ..Default::default()
        };
        let cam = Cam::new(&st, Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0)));
        assert!(
            !hidden(&sim, &cam, [45.0, 30.0, -7.9]),
            "on the pocket's floor"
        );
        assert!(!hidden(&sim, &cam, [15.0, 30.0, 1.0]), "above the stock");
        assert!(hidden(&sim, &cam, [15.0, 30.0, -7.9]), "inside the stock");
        let back = State {
            yaw: std::f32::consts::PI,
            ..st
        };
        let cam = Cam::new(&back, cam.view);
        assert!(
            hidden(&sim, &cam, [33.0, 30.0, -7.9]),
            "behind the pocket's wall"
        );
        // beside the stock, seen from the front and a little from the right: nothing stands in front of it
        let front = State {
            yaw: 0.1 - std::f32::consts::FRAC_PI_2,
            ..back
        };
        let cam = Cam::new(&front, cam.view);
        assert!(
            !hidden(&sim, &cam, [-5.0, 30.0, -7.9]),
            "beside the stock's left side"
        );
        assert!(
            hidden(&sim, &cam, [15.0, 65.0, -7.9]),
            "behind the stock's back"
        );
    }

    /// The preview draws the tool of the operation that is running, at the place the replay is at, and none once the program is over.
    #[test]
    fn the_preview_shows_the_tool_in_use_where_the_replay_is() {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.regenerate();
        crate::fuzz::settle(&mut app).unwrap();
        app.ui.step = crate::app::Step::Export;
        let ctx = egui::Context::default();
        let mut clock = 0.0;
        let mut at = |app: &mut App, t: f64| {
            app.ui.v3.t = t;
            for _ in 0..200 {
                crate::perf::frame(&ctx, app, &mut clock);
                if app.ui.v3.sim.is_some() && !app.ui.v3.catching_up {
                    break;
                }
            }
            tool_now(app)
        };
        at(&mut app, 0.0);
        let total = app.ui.v3.total;
        let mut tools = Vec::new();
        for op in 0..2 {
            let i = app
                .ui
                .v3
                .rp
                .moves
                .iter()
                .rposition(|m| m.op == op && m.cut && m.dt > 0.0);
            let (i, m) = i.map(|i| (i, app.ui.v3.rp.moves[i].clone())).unwrap();
            let t = app.ui.v3.cum[i] - m.dt / 2.0;
            let now = at(&mut app, t).expect("a tool during the program");
            assert_eq!(now.op, op);
            for k in 0..3 {
                assert!((now.tip[k] - (m.from[k] + m.to[k]) / 2.0).abs() < 1e-6);
            }
            tools.push(tool_of(app.v3_data(), now.op, now.role).unwrap().id.clone());
            let (st, look) = (
                &app.ui.v3,
                Look {
                    tint: Color32::RED,
                    alpha: 1.0,
                },
            );
            let cam = Cam::new(st, Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0)));
            let t = tool_of(app.v3_data(), now.op, now.role).unwrap();
            let tip = now.tip.map(|v| v as f32);
            let mesh = body(
                &Outline::new(t, 0.0, false),
                tip,
                &cam,
                st.sim.as_ref().unwrap(),
                &look,
                0.0,
            );
            assert!(mesh.is_valid() && !mesh.is_empty());
        }
        assert_ne!(tools[0], tools[1], "the tool change shows");
        assert!(at(&mut app, total).is_none());
    }
}
