//! Pairs to seat: an inlay as a person sets it up, cut by the app, and a rectangle whose two programs are written out by hand.
use super::seat::{bounds, Fit, Pair};
use super::surface::{Blank, P2};
use crate::toolpath_hunt::drawing;
use patiocnc_core::document::Document;
use patiocnc_core::model::{PlugPiece, ProjectData, Tool, Units};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::toolpath::NoteCode;
use patiocnc_core::{ids, pieces, shapes};

/// A cutter with a plain name, so the program's comments name it as the project does.
pub fn tool(name: &str, shape: &str, dia: f64, angle: f64, tip: f64, pd: f64) -> Tool {
    let mut t = shapes::blank_project().data.tools[0].clone();
    t.id = name.into();
    t.name = name.into();
    t.shape = shape.into();
    (t.dia, t.angle, t.tip, t.pd) = (dia, angle, tip, pd);
    (t.feed, t.plunge, t.so, t.rpm) = (1500.0, 500.0, 40.0, 18000.0);
    (t.arc, t.concave) = (0.0, false);
    t
}
pub fn vbit(angle: f64, dia: f64, tip: f64) -> Tool {
    let name = format!("v{angle} d{dia} tip{tip}");
    tool(&name, "vbit", dia, angle, tip, 2.0)
}
pub fn mill(dia: f64) -> Tool {
    tool(&format!("flat {dia}"), "flat", dia, 0.0, 0.0, dia / 2.0)
}

/// An inlay as it is set up in the app.
#[derive(Clone, Debug)]
pub struct Job {
    pub name: String,
    /// Closed outlines, mm, anywhere: they are put on the stock with room around them. A shape in a shape is an island.
    pub shapes: Vec<Vec<P2>>,
    pub vbit: Tool,
    pub mill: Tool,
    pub depth: f64,
    /// The V-bit's pass depth typed in the operations; `None` leaves the bit's own.
    pub vpass: Option<f64>,
    /// The plug's *Room under the plug* as typed; `None` leaves the app's own.
    pub gap: Option<f64>,
    /// The thickness of a separate blank for the plug; `None` cuts it beside the pocket.
    pub blank: Option<f64>,
    pub inch: bool,
    /// Where a picture of the seated pair is cut, on the stock (the shapes lie 14 mm from its corner); `None`: through the place
    /// where the plug touches first.
    pub look: Option<(P2, P2)>,
    /// The shapes and the plug are in a group, turned by so many degrees and mirrored first or not.
    pub grouped: Option<(f64, bool)>,
}

impl Job {
    pub fn look(mut self, a: P2, b: P2) -> Job {
        self.look = Some((a, b));
        self
    }

    pub fn new(name: &str, shapes: Vec<Vec<P2>>) -> Job {
        Job {
            name: name.into(),
            shapes,
            vbit: vbit(60.0, 6.35, 0.0),
            mill: mill(3.175),
            depth: 3.0,
            vpass: None,
            gap: None,
            blank: None,
            inch: false,
            look: None,
            grouped: None,
        }
    }

    /// The project: the shapes, the Inlay button, the tools and the settings.
    pub fn project(&self) -> ProjectData {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        let b = bounds(&self.shapes);
        let room = 14.0;
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        d.stock.w = 2.0 * w + 10.0 + 2.0 * room;
        d.stock.h = h + 2.0 * room;
        d.stock.t = 12.0;
        d.stock.zm = "top".into(); // the replay reads depths from the program as Z
        d.tools = vec![self.vbit.clone(), self.mill.clone()];
        for s in &self.shapes {
            let pts: Vec<P2> = s
                .iter()
                .map(|p| [p[0] - b[0] + room, p[1] - b[1] + room])
                .collect();
            d.loops
                .push(shapes::new_poly(&pts, true, None).expect("a closed shape"));
        }
        ids::normalize(d);
        let sel: patiocnc_core::selection::Selection = d.loops.iter().map(|l| l.id).collect();
        assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        for o in &mut d.ops {
            o.p.tool = self.vbit.id.clone();
            o.p.tool2 = Some(self.mill.id.clone());
            o.p.depth = self.depth;
            o.p.v_pass = self.vpass;
            if o.p.kind == OpKind::Plug && self.gap.is_some() {
                o.p.fit = self.gap;
            }
        }
        if let Some(t) = self.blank {
            let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
            let piece = PlugPiece {
                t,
                ..pieces::default_piece(&d.stock)
            };
            shapes::put_plug_on_piece(d, pocket, plug, Some(piece));
        }
        if let Some((turn, mirror)) = self.grouped {
            let all = d.loops.iter().map(|l| l.id).collect();
            let at = patiocnc_core::parts::make_part(d, &all, "Inlay").expect("a group");
            let i = d.instances.iter_mut().find(|i| i.id == at).unwrap();
            (i.rot_deg, i.mirror) = (turn, mirror);
            let cut = drawing::shapes(d);
            let on_stock = if self.blank.is_some() {
                &cut[..1]
            } else {
                &cut
            };
            let all: Vec<Vec<P2>> = on_stock.iter().flat_map(|s| s.closed.clone()).collect();
            let b = bounds(&all);
            let i = d.instances.iter_mut().find(|i| i.id == at).unwrap();
            // whole thousandths, as a group is placed
            let by = |v: f64| (v * 1000.0).round() / 1000.0;
            (i.x, i.y) = (by(i.x + room - b[0]), by(i.y + room - b[1]));
            (d.stock.w, d.stock.h) = (b[2] - b[0] + 2.0 * room, b[3] - b[1] + 2.0 * room);
            // the blank stays where it was when its plug turns: put round it again
            let b = bounds(&drawing::shapes(d)[1].closed);
            if let Some(p) = &mut d.ops[1].p.piece {
                (p.x, p.y) = (b[0] - room, b[1] - room);
                (p.w, p.h) = (b[2] - b[0] + 2.0 * room, b[3] - b[1] + 2.0 * room);
            }
        }
        // as the app opens it: the plug follows its place
        Document::new(f, String::new()).data().clone()
    }
}

/// A job cut by the app, and seated.
pub struct Cut {
    pub pocket: Blank,
    /// The plug's own blank; `None` when it is cut from the pocket's.
    pub plug: Option<Blank>,
    pub outline: Vec<Vec<P2>>,
    pub mirror: f64,
    pub shift: f64,
    pub turn: P2,
    pub seat: f64,
    /// What the app said: code and sentence.
    pub notes: Vec<(NoteCode, String)>,
    /// How far up and with what gap the app says the plug will stay, when it warns that the tools cannot close it.
    pub warned: Option<[f64; 2]>,
    /// Minutes of machining, pocket and plug together.
    pub minutes: f64,
    /// The project's tools: the V-bit, then the end mill.
    pub tools: Vec<Tool>,
    /// The end mill's depth per pass (the operation's, or its own).
    pub mill_pass: f64,
}

impl Cut {
    pub fn pair(&self, cell: f64) -> Pair<'_> {
        Pair {
            pocket: &self.pocket,
            plug: self.plug.as_ref().unwrap_or(&self.pocket),
            outline: &self.outline,
            mirror: self.mirror,
            shift: self.shift,
            turn: self.turn,
            seat: self.seat,
            cell,
        }
    }
    pub fn fit(&self, cell: f64) -> Fit {
        self.pair(cell).seat()
    }
}

/// How far the top of the plug's blank is meant to go below the pocket's surface: what the settings promise, read from the
/// project. The pocket's depth (no deeper than the V-bit is wide enough for) less the room under the plug.
pub fn designed_seat(d: &ProjectData) -> f64 {
    let p = &d.ops[0].p;
    let v = d.tools.iter().find(|t| t.id == p.tool).expect("the V-bit");
    let half = (v.angle / 2.0).to_radians();
    let full = v.tip * (1.0 - half.sin()) + (v.dia / 2.0 - v.tip * half.cos()) / half.tan();
    let plug = d
        .ops
        .iter()
        .find(|o| o.p.kind == OpKind::Plug)
        .expect("the plug");
    p.depth.min(full) - plug.p.fit.unwrap_or(ROOM)
}
/// The app's own room under a plug, mm.
pub const ROOM: f64 = 0.3;

/// The mirror, shift and turn that put the pocket's outline on the plug's, whichever way that one lies: tried from every corner of
/// the first outline, both ways round. Its corners must fit within 0.002 mm (both are drawn in whole thousandths).
fn onto(outline: &[Vec<P2>], plug: &[Vec<P2>], origin: P2) -> (f64, f64, P2) {
    let p: Vec<P2> = outline[0].iter().map(|q| [-q[0], q[1]]).collect();
    let q: Vec<P2> = (plug[0].iter())
        .map(|q| [q[0] - origin[0], q[1] - origin[1]])
        .collect();
    let n = p.len();
    assert_eq!(n, q.len(), "the plug has other corners");
    let mid = |v: &[P2]| [0, 1].map(|k| v.iter().map(|q| q[k]).sum::<f64>() / n as f64);
    let (mp, mq) = (mid(&p), mid(&q));
    let mut best = (f64::MAX, [1.0, 0.0]);
    for from in 0..n {
        for back in [false, true] {
            let at = |i: usize| q[(if back { n - i } else { i } + from) % n];
            let (mut c, mut s) = (0.0, 0.0);
            for (i, u) in p.iter().enumerate() {
                let (u, v) = ([u[0] - mp[0], u[1] - mp[1]], at(i));
                let v = [v[0] - mq[0], v[1] - mq[1]];
                c += u[0] * v[0] + u[1] * v[1];
                s += u[0] * v[1] - u[1] * v[0];
            }
            let long = c.hypot(s).max(1e-12);
            let (c, s) = (c / long, s / long);
            let off = p.iter().enumerate().map(|(i, u)| {
                let (x, y, v) = (u[0] - mp[0], u[1] - mp[1], at(i));
                (mq[0] + x * c - y * s - v[0]).hypot(mq[1] + x * s + y * c - v[1])
            });
            let off = off.fold(0.0, f64::max);
            if off < best.0 {
                best = (off, [c, s]);
            }
        }
    }
    let (off, [c, s]) = best;
    assert!(off < 0.002, "the plug is no mirror image: {off}");
    // where the middle comes from, turned back
    let back = [mq[0] * c + mq[1] * s, mq[1] * c - mq[0] * s];
    (back[0] - mp[0], back[1] - mp[1], [c, s])
}

/// Generates the job's programs and replays them. `Err`: the app refuses the job, with its words.
pub fn cut(job: &Job) -> Result<Cut, String> {
    let data = job.project();
    let units = if job.inch {
        Units::Imperial
    } else {
        Units::Metric
    };
    let parts = pieces::generate_parts(&data, units)?;
    // DUMP=<folder> keeps the programs, to read the line a verdict names
    if let Ok(dir) = std::env::var("DUMP") {
        let name: String = job
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        for (k, part) in parts.iter().enumerate() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(format!("{dir}/{name}.{k}.nc"), part.out.lines.join("\n"));
        }
    }
    let all = drawing::shapes(&data);
    let (outline, drawn_plug) = (all[0].closed.clone(), all[1].closed.clone());
    let (a, b) = (bounds(&outline), bounds(&drawn_plug));
    let stock = &data.stock;
    let pocket = Blank::replay(
        &parts[0].out.lines,
        &data.tools,
        [stock.w, stock.h],
        stock.t,
    );
    // a separate blank has its own corner as zero
    let (plug, origin) = match (&data.ops[1].p.piece, parts.get(1)) {
        (Some(pc), Some(part)) => {
            let pc = pc.effective(stock);
            (
                Some(Blank::replay(
                    &part.out.lines,
                    &data.tools,
                    [pc.w, pc.h],
                    pc.t,
                )),
                [pc.x, pc.y],
            )
        }
        _ => (None, [0.0, 0.0]),
    };
    let (mirror, shift, turn) = match job.grouped {
        None => (b[0] - origin[0] + a[2], b[1] - origin[1] - a[1], [1.0, 0.0]),
        Some(_) => onto(&outline, &drawn_plug, origin),
    };
    Ok(Cut {
        seat: designed_seat(&data),
        mirror,
        shift,
        turn,
        notes: parts
            .iter()
            .flat_map(|p| &p.out.notes)
            .map(|n| (n.code, n.text.clone()))
            .collect(),
        warned: {
            // a crease the rounded tip cannot finish, in the pocket or in the plug: they are in different places and the
            // highest holds the plug. Too little room under it comes on top (the tip's fillet, the floor's ridges).
            let said = |name: &str| -> Option<f64> {
                let (mut crease, mut room): (Option<f64>, Option<f64>) = (None, None);
                for n in parts.iter().flat_map(|p| &p.out.notes) {
                    if !matches!(n.code, NoteCode::InlayTipRadius | NoteCode::InlayRoom) {
                        continue;
                    }
                    let values = &n.context().values;
                    let Some(v) = values.iter().find(|v| v.name == name).map(|v| v.value) else {
                        continue;
                    };
                    if values.iter().any(|v| v.name == "tip") {
                        crease = Some(crease.map_or(v, |c| c.max(v)));
                    } else {
                        room = Some(room.unwrap_or(0.0) + v);
                    }
                }
                match (crease, room) {
                    (None, None) => None,
                    (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
                }
            };
            said("proud").map(|p| [p, said("gap").unwrap_or(0.0)])
        },
        minutes: parts.iter().map(|p| p.out.time_min).sum(),
        mill_pass: data.ops[0].p.pass_depth.unwrap_or(data.tools[1].pd),
        tools: data.tools.clone(),
        outline,
        pocket,
        plug,
    })
}

/// A program written by hand.
#[derive(Default)]
pub struct Prog(pub Vec<String>);
impl Prog {
    pub fn new() -> Prog {
        Prog(vec!["G21 G90".into()])
    }
    pub fn tool(&mut self, name: &str) -> &mut Prog {
        self.0.push("G0 Z5".into());
        self.0.push("M5".into());
        self.0.push(format!("M0 (Change tool to {name})"));
        self.0.push(format!("(Tool: {name})"));
        self.0.push("G0 Z5".into());
        self.0.push("M3 S18000".into());
        self
    }
    /// Lifts, goes over the first point, and cuts the line through the points; `[x, y, z]`.
    pub fn line(&mut self, pts: &[[f64; 3]]) -> &mut Prog {
        self.0.push("G0 Z5".into());
        self.0
            .push(format!("G0 X{:.4} Y{:.4}", pts[0][0], pts[0][1]));
        for p in pts {
            self.0
                .push(format!("G1 X{:.4} Y{:.4} Z{:.4} F600", p[0], p[1], p[2]));
        }
        self
    }
    /// Once round the rectangle `r` (x0, y0, x1, y1) grown by `out` with round corners, at height `z`.
    pub fn round(&mut self, r: [f64; 4], out: f64, z: f64) -> &mut Prog {
        let [x0, y0, x1, y1] = r;
        let mut pts = vec![];
        for (c, from) in [
            ([x1, y0], -90.0_f64),
            ([x1, y1], 0.0),
            ([x0, y1], 90.0),
            ([x0, y0], 180.0),
        ] {
            for k in 0..=45 {
                let a = (from + 2.0 * k as f64).to_radians();
                pts.push([c[0] + out * a.cos(), c[1] + out * a.sin(), z]);
            }
        }
        pts.push(pts[0]);
        self.line(&pts)
    }
    pub fn end(&mut self) -> Vec<String> {
        self.0.push("G0 Z5".into());
        self.0.push("M5".into());
        self.0.push("M2".into());
        std::mem::take(&mut self.0)
    }
}

/// The rectangle of the hand-made pair, on both blanks (they are 60 wide, so the mirrored plug lies at the same place).
pub const RECT: [f64; 4] = [10.0, 10.0, 50.0, 20.0];
pub const HAND_SIZE: [f64; 2] = [60.0, 30.0];

/// What may be wrong with the hand-made pair. All zero and `true`: a pair that closes.
#[derive(Clone, Copy)]
pub struct Hand {
    /// Room under the plug, mm.
    pub glue: f64,
    /// The plug's walls further out than drawn.
    pub fat: f64,
    /// The pocket's floor less deep than asked.
    pub shallow: f64,
    /// The pocket's walls and floor cut this much deeper along the same paths: the walls come out wider than drawn.
    pub wide: f64,
    /// The V-bit goes up into the pocket's corners.
    pub creases: bool,
    /// The end mill cuts all the way round the plug.
    pub cut_free: bool,
    /// A cut along one side of the plug, on the line, this much deeper than the level that meets the pocket's surface.
    pub notch: f64,
    /// The plug drawn this far to the side of where it belongs.
    pub aside: f64,
}

impl Hand {
    pub const GOOD: Hand = Hand {
        glue: 0.3,
        fat: 0.0,
        shallow: 0.0,
        wide: 0.0,
        creases: true,
        cut_free: true,
        notch: 0.0,
        aside: 0.0,
    };

    /// The pocket: 40 x 10, 2 deep, walls at 45 degrees. A 2 mm end mill clears the floor, a 90 degree V-bit goes once round
    /// the foot of the walls and up into the four corners.
    fn pocket(&self) -> Vec<String> {
        let [x0, y0, x1, y1] = RECT;
        let depth = 2.0;
        let mut p = Prog::new();
        p.tool("flat 2");
        for k in 0..5 {
            let y = y0 + 3.0 + k as f64;
            let z = -depth + self.shallow;
            p.line(&[[x0 + 3.0, y, z], [x1 - 3.0, y, z]]);
        }
        p.tool("v90 d12 tip0");
        let z = -depth - self.wide;
        let foot = [
            [x0 + 2.0, y0 + 2.0],
            [x1 - 2.0, y0 + 2.0],
            [x1 - 2.0, y1 - 2.0],
            [x0 + 2.0, y1 - 2.0],
        ];
        let mut ring: Vec<[f64; 3]> = foot.iter().map(|q| [q[0], q[1], z]).collect();
        ring.push(ring[0]);
        p.line(&ring);
        if self.creases {
            for (c, f) in [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].iter().zip(foot) {
                p.line(&[[c[0], c[1], -self.wide], [f[0], f[1], z]]);
            }
        }
        p.end()
    }

    /// The plug, mirrored (the rectangle lies in the middle of the blank, so it is the same one): the V-bit goes once round, 1 mm
    /// outside the line and 1 mm below the level that meets the pocket's surface, and the end mill cuts the plug free.
    fn plug(&self) -> Vec<String> {
        let [x0, y0, x1, y1] = RECT;
        let r = [x0 + self.aside, y0, x1 + self.aside, y1];
        let seat = 2.0 - self.glue;
        let mut p = Prog::new();
        p.tool("v90 d12 tip0");
        p.round(r, 1.0 + self.fat, -(seat + 1.0));
        if self.notch > 0.0 {
            let x = 0.5 * (x0 + x1);
            let z = -seat - self.notch;
            p.line(&[[x - 2.0, y0, z], [x + 2.0, y0, z]]);
        }
        p.tool("flat 2");
        if self.cut_free {
            p.round(r, 2.0 + self.fat, -6.0);
        } else {
            p.line(&[[x0 - 2.0, y0 - 2.0, -6.0], [x1 + 2.0, y0 - 2.0, -6.0]]);
        }
        p.end()
    }

    /// Both blanks cut, and the plug seated.
    pub fn fit(&self) -> Fit {
        let tools = [
            tool("v90 d12 tip0", "vbit", 12.0, 90.0, 0.0, 2.0),
            mill(2.0),
        ];
        let pocket = Blank::replay(&self.pocket(), &tools, HAND_SIZE, 10.0);
        let plug = Blank::replay(&self.plug(), &tools, HAND_SIZE, 6.0);
        assert!(
            pocket.faults.is_empty() && plug.faults.is_empty(),
            "{:?} {:?}",
            pocket.faults,
            plug.faults
        );
        let [x0, y0, x1, y1] = RECT;
        Pair {
            pocket: &pocket,
            plug: &plug,
            outline: &[vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]],
            mirror: HAND_SIZE[0],
            shift: 0.0,
            turn: [1.0, 0.0],
            seat: 2.0 - self.glue,
            cell: 0.05,
        }
        .seat()
    }
}
